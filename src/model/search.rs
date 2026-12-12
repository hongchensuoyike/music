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
pub fn fold(text: &str) -> String {
    text.to_lowercase()
}

/// Whether any of the song's own text fields contains `query` (already folded).
pub fn fields_match(song: &Song, query: &str) -> bool {
    fold(&song.title).contains(query)
        || fold(&song.artist).contains(query)
        || fold(&song.album).contains(query)
}
