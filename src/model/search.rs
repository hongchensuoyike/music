//! The lyric index behind the search field.
//!
//! Titles, artists and albums are matched straight off the song, which is a handful of
//! strings; lyrics are the only text big enough to be worth folding once and keeping. The
//! index is derived from whatever `.lrc` files sit in the cache: it is rebuilt when the list
//! changes and never written to disk, so a lost or stale index costs nothing but a rebuild.
//!
//! Chinese has no spaces, so matching is a plain substring test on folded text: that is what
//! a trigram FTS would give as well, and it keeps one behaviour for every language.

use std::path::Path;

use super::lyrics;
use super::song::Song;

/// One lyric line that matched, with what the list needs to show it.
#[derive(Clone, Debug)]
pub struct LyricHit {
    pub text: String,
}

#[derive(Debug, Default)]
struct Entry {
    id: String,
    /// Folded text and its hit, line by line.
    lines: Vec<(String, LyricHit)>,
}

#[derive(Debug, Default)]
pub struct SearchIndex {
    entries: Vec<Entry>,
    /// How many songs were indexed from a cached `.lrc`.
    pub songs: usize,
}

impl SearchIndex {
    pub fn rebuild(&mut self, songs: &[Song], cache_root: &Path) {
        self.entries = songs
            .iter()
            .map(|song| {
                let mut entry = Entry {
                    id: song.id.clone(),
                    lines: Vec::new(),
                };
                if song.has_lyrics() {
                    if let Ok(bytes) = std::fs::read(song.lyrics_path_in(cache_root)) {
                        let parsed = lyrics::parse(&String::from_utf8_lossy(&bytes));
                        for line in &parsed.lines {
                            entry.lines.push((
                                fold(&line.text),
                                LyricHit {
                                    text: line.text.clone(),
                                },
                            ));
                        }
                    }
                }
                entry
            })
            .collect();
        self.songs = self.entries.iter().filter(|e| !e.lines.is_empty()).count();
    }

    /// Indexes lines without reading a file, for scenes and tests that have no cache.
    pub fn set_lines(&mut self, id: &str, lines: &[String]) {
        self.entries.retain(|entry| entry.id != id);
        let entry = Entry {
            id: id.to_string(),
            lines: lines
                .iter()
                .map(|line| (fold(line), LyricHit { text: line.clone() }))
                .collect(),
        };
        if !entry.lines.is_empty() {
            self.songs += 1;
        }
        self.entries.push(entry);
    }

    /// The first cached lyric line of `id` that contains `query`, already folded.
    pub fn lyric(&self, id: &str, query: &str) -> Option<&LyricHit> {
        let entry = self.entries.iter().find(|entry| entry.id == id)?;
        entry
            .lines
            .iter()
            .find(|(text, _)| text.contains(query))
            .map(|(_, hit)| hit)
    }
}

/// The one transformation both sides of a match go through.
///
/// One character at a time, rather than `str::to_lowercase` (which also picks the Greek final
/// sigma from context): folding a character on its own keeps every folded byte attributable to
/// the character it came from, whether or not the lowercase form is longer than the capital, so
/// a hit in the folded text always maps back onto the bytes of the text a row shows.
pub fn fold(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).collect()
}

/// The byte ranges of `query` inside `text`, both folded the way the list matches them, so a
/// row can paint the words that made it a hit.
///
/// Lowercasing can change a character's UTF-8 length (a capital `İ` folds to `i` plus a
/// combining dot), so the folded text is built one character at a time while remembering the
/// source bytes of each folded run: a hit lands on `text`'s own character boundaries even when
/// its folded bytes cover more than one code point. Hits are non-overlapping and in order.
pub fn marks(text: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    let query = fold(query.trim());
    if query.is_empty() {
        return Vec::new();
    }
    // Each character's folded bytes, and the source bytes they were folded from.
    let mut runs: Vec<(usize, usize, usize, usize)> = Vec::with_capacity(text.len());
    let mut folded = String::with_capacity(text.len());
    for (at, ch) in text.char_indices() {
        let start = folded.len();
        folded.extend(ch.to_lowercase());
        if folded.len() > start {
            runs.push((start, folded.len(), at, at + ch.len_utf8()));
        }
    }
    let mut marks = Vec::new();
    let mut from = 0;
    while let Some(found) = folded[from..].find(&query) {
        let at = from + found;
        let end = at + query.len();
        let first = run_at(&runs, at);
        let last = run_at(&runs, end - 1);
        if let (Some(first), Some(last)) = (first, last) {
            marks.push(first.2..last.3);
        }
        from = end;
    }
    marks
}

/// The folded run holding byte `at`.
fn run_at(
    runs: &[(usize, usize, usize, usize)],
    at: usize,
) -> Option<&(usize, usize, usize, usize)> {
    let index = runs.partition_point(|run| run.1 <= at);
    runs.get(index).filter(|run| run.0 <= at)
}

/// Whether any of the song's own text fields contains `query` (already folded).
pub fn fields_match(song: &Song, query: &str) -> bool {
    fold(&song.title).contains(query)
        || fold(&song.artist).contains(query)
        || fold(&song.album).contains(query)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `text` shows under each mark `query` leaves.
    fn marked<'t>(text: &'t str, query: &str) -> Vec<&'t str> {
        marks(text, query)
            .into_iter()
            .map(|range| &text[range])
            .collect()
    }

    #[test]
    fn marks_find_every_occurrence_whatever_the_case() {
        assert_eq!(marked("Harbor Lights", "harbor"), ["Harbor"]);
        assert_eq!(marked("Harbor Lights", "  HAR  "), ["Har"]);
        assert_eq!(marked("la la la", "la"), ["la", "la", "la"]);
        assert_eq!(marked("Harbor Lights", "lights"), ["Lights"]);
        assert!(marked("Harbor Lights", "moon").is_empty());
        assert!(marked("Harbor Lights", "   ").is_empty());
    }

    #[test]
    fn marks_stay_on_the_texts_own_character_boundaries() {
        // Chinese has no case and no spaces, so a query is a plain substring.
        assert_eq!(marked("夜里的港口", "港口"), ["港口"]);
        assert_eq!(marked("夜里的港口", "夜里"), ["夜里"]);

        // A capital İ folds to two code points; the mark still covers the one character.
        assert_eq!(marked("İstanbul", "i̇stanbul"), ["İstanbul"]);
        assert_eq!(marked("İstanbul", "i"), ["İ"]);
        assert_eq!(marked("İstanbul", "stanbul"), ["stanbul"]);
    }

    #[test]
    fn marks_do_not_overlap() {
        // A query that also matches inside an earlier hit is marked once.
        assert_eq!(marked("aaa", "aa"), ["aa"]);
    }
}
