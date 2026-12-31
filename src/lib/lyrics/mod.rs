pub mod online;

use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;

use crate::library::fields::Field;
use crate::library::tags::read_fields;

static TIMESTAMP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*\[(\d+):(\d{1,2}(?:[.:]\d+)?)\]").unwrap());
static DETAIL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*\[([a-z]+):(.*)\]\s*$").unwrap());

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub start: Duration,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Lyrics {
    Timed(Vec<Line>),
    Plain(Vec<String>),
}

impl Lyrics {
    pub fn parse(text: &str) -> Option<Self> {
        let mut timed = Vec::new();
        let mut plain = Vec::new();
        let mut offset = 0.0;
        for line in text.lines() {
            if let Some(detail) = DETAIL.captures(line) {
                if &detail[1] == "offset" {
                    offset = detail[2].trim().parse().unwrap_or(0.0) / 1000.0;
                }
                continue;
            }
            let (starts, words) = without_timestamps(line);
            timed.extend(starts.into_iter().map(|start| (start, words.to_owned())));
            plain.push(words.to_owned());
        }
        if timed.is_empty() {
            let is_empty = plain.iter().all(String::is_empty);
            return (!is_empty).then_some(Self::Plain(plain));
        }
        let mut lines: Vec<Line> = timed
            .into_iter()
            .map(|(start, text)| Line {
                start: Duration::try_from_secs_f64((start - offset).max(0.0)).unwrap_or_default(),
                text,
            })
            .collect();
        lines.sort_by_key(|line| line.start);
        Some(Self::Timed(lines))
    }

    pub fn beside_or_inside(song: &Path) -> Option<Self> {
        let beside = std::fs::read_to_string(song.with_extension("lrc"));
        beside
            .ok()
            .and_then(|text| Self::parse(&text))
            .or_else(|| Self::parse(&embedded(song)?))
    }

    pub fn line_at(&self, position: Duration) -> Option<usize> {
        match self {
            Self::Timed(lines) => lines
                .partition_point(|line| line.start <= position)
                .checked_sub(1),
            Self::Plain(_) => None,
        }
    }
}

fn without_timestamps(line: &str) -> (Vec<f64>, &str) {
    let mut starts = Vec::new();
    let mut rest = line;
    while let Some(stamp) = TIMESTAMP.captures(rest) {
        let minutes: f64 = stamp[1].parse().unwrap_or(0.0);
        let seconds: f64 = stamp[2].replace(':', ".").parse().unwrap_or(0.0);
        starts.push(minutes * 60.0 + seconds);
        rest = &rest[stamp[0].len()..];
    }
    (starts, rest.trim())
}

fn embedded(song: &Path) -> Option<String> {
    read_fields(song).ok()?.remove(&Field::LYRICS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timed_lyrics_follow_the_song_even_when_lines_repeat_out_of_order() {
        let text =
            "[ar:Someone]\n[offset:500]\n[00:10.50][01:00.00]Chorus\n[00:20.00] Verse\n[00:30.00]";
        let lyrics = Lyrics::parse(text).unwrap();
        let Lyrics::Timed(lines) = &lyrics else {
            panic!("should be timed");
        };
        let words: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(words, ["Chorus", "Verse", "", "Chorus"]);
        assert_eq!(lyrics.line_at(Duration::from_secs(9)), None);
        assert_eq!(lyrics.line_at(Duration::from_secs(10)), Some(0));
        assert_eq!(lyrics.line_at(Duration::from_secs(300)), Some(3));
        assert_eq!(
            Lyrics::parse("Just words\n\nMore"),
            Some(Lyrics::Plain(vec![
                "Just words".into(),
                String::new(),
                "More".into()
            ]))
        );
        assert_eq!(Lyrics::parse("\n \n"), None);
    }
}
