//! LRC lyric parsing. A plain text file still displays; it just has no active line.

#[derive(Clone, Debug, Default)]
pub struct LyricLine {
    pub at_ms: u64,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Lyrics {
    pub lines: Vec<LyricLine>,
    pub timed: bool,
}

impl Lyrics {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Index of the last line whose timestamp has passed, if the lyrics are timed.
    pub fn index_at(&self, position_ms: u64) -> Option<usize> {
        if !self.timed || self.lines.is_empty() {
            return None;
        }
        let mut current = 0usize;
        let mut found = false;
        for (i, line) in self.lines.iter().enumerate() {
            if line.at_ms <= position_ms {
                current = i;
                found = true;
            } else {
                break;
            }
        }
        found.then_some(current)
    }
}

/// Parses a `.lrc` file. Multiple timestamps on one line each become a line.
/// Metadata tags (`[ti:]`, `[ar:]`, …) and `[offset:]` are understood.
pub fn parse(text: &str) -> Lyrics {
    let text = text.trim_start_matches('\u{feff}');
    let mut offset_ms: i64 = 0;
    let mut out: Vec<LyricLine> = Vec::new();
    let mut saw_timestamp = false;

    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        let mut rest = line;
        let mut stamps: Vec<u64> = Vec::new();
        loop {
            let Some(open) = rest.strip_prefix('[') else {
                break;
            };
            let Some(close) = open.find(']') else {
                break;
            };
            let tag = &open[..close];
            if let Some(value) = tag.strip_prefix("offset:") {
                if let Ok(ms) = value.trim().parse::<i64>() {
                    offset_ms = ms;
                }
            } else if let Some((min, sec)) = tag.split_once(':') {
                if min.chars().all(|c| c.is_ascii_digit()) && !min.is_empty() {
                    if let Some(at) = parse_time(min, sec) {
                        stamps.push(at);
                        saw_timestamp = true;
                    }
                }
            }
            // `[not a time]` is metadata; skip it and keep looking.
            rest = &open[close + 1..];
        }
        let body = rest.trim();
        if body.is_empty() {
            continue;
        }
        for at in stamps {
            let shifted = (at as i64 + offset_ms).max(0) as u64;
            out.push(LyricLine {
                at_ms: shifted,
                text: body.to_string(),
            });
        }
        if !saw_timestamp && out.is_empty() {
            // Untimed lyrics are added below in order.
        }
    }

    if saw_timestamp {
        out.sort_by_key(|l| l.at_ms);
        // Karaoke files can repeat the same text for each word; keep every timestamp,
        // the highlight moves as the song does.
        Lyrics {
            timed: true,
            lines: out,
        }
    } else {
        let lines = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .filter(|l| !(l.starts_with('[') && l.ends_with(']')))
            .map(|text| LyricLine {
                at_ms: 0,
                text: text.to_string(),
            })
            .collect();
        Lyrics {
            timed: false,
            lines,
        }
    }
}

fn parse_time(min: &str, sec: &str) -> Option<u64> {
    let minutes: u64 = min.parse().ok()?;
    let (whole, frac) = match sec.split_once('.') {
        Some((w, f)) => (w, f),
        None => (sec, ""),
    };
    let seconds: u64 = whole.parse().ok()?;
    if seconds >= 60 {
        return None;
    }
    let millis: u64 = match frac.len() {
        0 => 0,
        1 => frac.parse::<u64>().ok()? * 100,
        2 => frac.parse::<u64>().ok()? * 10,
        _ => frac[..3].parse::<u64>().ok()?,
    };
    if !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(minutes * 60_000 + seconds * 1_000 + millis)
}

/// A short timed sample used by scenes and headless tests.
pub const FIXTURE: &str = "\
[00:00.00]Aurora, a line of light
[00:12.00]across the quiet harbour
[00:27.00]we drive until the morning
[00:42.00]let the city sleep
";
/// Number of visible text lines, for the detail header.
pub fn line_count(text: &str) -> u32 {
    text.lines().filter(|l| !l.trim().is_empty()).count() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timed_lines_sort_and_offset() {
        let l = parse("[offset:100]\n[00:02.50]second\n[00:01.00]first\n[00:02.50]again");
        assert!(l.timed);
        assert_eq!(l.lines.len(), 3);
        assert_eq!(l.lines[0].text, "first");
        assert_eq!(l.lines[0].at_ms, 1_100);
        assert_eq!(l.lines[1].text, "second");
        assert_eq!(l.lines[1].at_ms, 2_600);
    }

    #[test]
    fn plain_text_stays_untimed() {
        let l = parse("[ti:Song]\nHello\nWorld");
        assert!(!l.timed);
        assert_eq!(l.lines.len(), 2);
        assert_eq!(l.index_at(10_000), None);
    }

    #[test]
    fn index_tracks_playback() {
        let l = parse("[00:00.00]a\n[00:10.00]b\n[00:20.00]c");
        assert_eq!(l.index_at(0), Some(0));
        assert_eq!(l.index_at(9_999), Some(0));
        assert_eq!(l.index_at(10_000), Some(1));
        assert_eq!(l.index_at(99_000), Some(2));
    }
}
