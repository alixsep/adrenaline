use std::sync::Arc;

use crate::clock::DAY;
use crate::domain::text::comparison_key;
use crate::domain::track::Track;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Query {
    conditions: Vec<Condition>,
}

#[derive(Debug, Clone, PartialEq)]
struct Condition {
    negated: bool,
    test: Test,
}

#[derive(Debug, Clone, PartialEq)]
enum Test {
    Anywhere(String),
    Text(TextField, String),
    Number(NumberField, Range),
    Within(DateField, i64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum TextField {
    Title,
    Artist,
    Album,
    Genre,
    Format,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum NumberField {
    Year,
    Plays,
    Skips,
    Rating,
    Minutes,
    Bitrate,
    Bpm,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum DateField {
    Added,
    Played,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Range {
    least: f32,
    most: f32,
}

pub struct SearchText {
    pub title: String,
    pub artist: String,
    pub album: String,
}

impl SearchText {
    pub fn of(track: &Track) -> Self {
        Self {
            title: comparison_key(&track.tags.title),
            artist: comparison_key(&track.tags.artists.join(" ")),
            album: comparison_key(&track.tags.album),
        }
    }
}

impl Query {
    pub fn parse(text: &str) -> Self {
        let conditions = terms(text)
            .into_iter()
            .flat_map(|term| {
                let (negated, term) = match term.strip_prefix('-') {
                    Some(rest) if !rest.is_empty() => (true, rest),
                    _ => (false, term.as_str()),
                };
                let tests = match term
                    .split_once(':')
                    .and_then(|(field, value)| Test::parse(field, value))
                {
                    Some(test) => vec![test],
                    None => comparison_key(term)
                        .split(' ')
                        .map(|word| Test::Anywhere(word.into()))
                        .collect(),
                };
                tests
                    .into_iter()
                    .map(move |test| Condition { negated, test })
            })
            .filter(|condition| condition.test != Test::Anywhere(String::new()))
            .collect();
        Self { conditions }
    }

    pub fn matches(&self, track: &Track, text: &SearchText, now: i64) -> bool {
        self.conditions
            .iter()
            .all(|condition| condition.test.accepts(track, text, now) != condition.negated)
    }

    /// Words look for the name of a group, and filters for a song in it.
    pub fn matches_group(&self, name: &str, songs: &[Arc<Track>], now: i64) -> bool {
        self.conditions.iter().all(|condition| {
            let is_met = match &condition.test {
                Test::Anywhere(word) => name.contains(word),
                test => songs
                    .iter()
                    .any(|song| test.accepts(song, &SearchText::of(song), now)),
            };
            is_met != condition.negated
        })
    }
}

fn terms(text: &str) -> Vec<String> {
    let (mut terms, mut term, mut quoted) = (Vec::new(), String::new(), false);
    for character in text.chars() {
        match character {
            '"' => quoted = !quoted,
            character if character.is_whitespace() && !quoted => {
                terms.push(std::mem::take(&mut term))
            }
            character => term.push(character),
        }
    }
    terms.push(term);
    terms.retain(|term| !term.is_empty());
    terms
}

impl Test {
    fn parse(field: &str, value: &str) -> Option<Self> {
        let text = |field| (!value.is_empty()).then(|| Self::Text(field, comparison_key(value)));
        let number = |field| Some(Self::Number(field, Range::parse(value)?));
        match field.to_lowercase().as_str() {
            "title" => text(TextField::Title),
            "artist" => text(TextField::Artist),
            "album" => text(TextField::Album),
            "genre" => text(TextField::Genre),
            "format" => text(TextField::Format),
            "year" => number(NumberField::Year),
            "plays" => number(NumberField::Plays),
            "rating" => number(NumberField::Rating),
            "skips" => number(NumberField::Skips),
            "length" => number(NumberField::Minutes),
            "bitrate" => number(NumberField::Bitrate),
            "bpm" => number(NumberField::Bpm),
            "added" => Some(Self::Within(DateField::Added, period(value)?)),
            "played" => Some(Self::Within(DateField::Played, period(value)?)),
            _ => None,
        }
    }

    fn accepts(&self, track: &Track, text: &SearchText, now: i64) -> bool {
        match self {
            Self::Anywhere(word) => [&text.title, &text.artist, &text.album]
                .iter()
                .any(|part| part.contains(word)),
            Self::Text(TextField::Title, value) => text.title.contains(value),
            Self::Text(TextField::Artist, value) => text.artist.contains(value),
            Self::Text(TextField::Album, value) => text.album.contains(value),
            Self::Text(TextField::Genre, value) => track
                .tags
                .genres
                .iter()
                .any(|genre| comparison_key(genre).contains(value)),
            Self::Text(TextField::Format, value) => track
                .path
                .extension()
                .is_some_and(|format| format.eq_ignore_ascii_case(value)),
            Self::Number(field, range) => {
                field.of(track).is_some_and(|number| range.contains(number))
            }
            Self::Within(DateField::Added, period) => now - track.added <= *period,
            Self::Within(DateField::Played, period) => track
                .statistics
                .last_played
                .is_some_and(|played| now - played <= *period),
        }
    }
}

impl NumberField {
    fn of(self, track: &Track) -> Option<f32> {
        match self {
            Self::Year => track.tags.year.map(|year| year as f32),
            Self::Plays => Some(track.statistics.play_count as f32),
            Self::Rating => Some(track.statistics.rating.into()),
            Self::Skips => Some(track.statistics.skip_count as f32),
            Self::Minutes => Some(track.audio.duration.as_secs_f32() / 60.0),
            Self::Bitrate => Some(track.audio.bitrate as f32),
            Self::Bpm => track.tags.bpm.map(|bpm| bpm as f32),
        }
    }
}

impl Range {
    fn parse(text: &str) -> Option<Self> {
        let number = |text: &str| text.trim().parse::<f32>().ok();
        if let Some(least) = text.strip_prefix('>') {
            return Some(Self {
                least: number(least)?.next_up(),
                most: f32::INFINITY,
            });
        }
        if let Some(most) = text.strip_prefix('<') {
            return Some(Self {
                least: f32::NEG_INFINITY,
                most: number(most)?.next_down(),
            });
        }
        match text.split_once('-') {
            Some((least, most)) => Some(Self {
                least: number(least)?,
                most: number(most)?,
            }),
            None => number(text).map(|exact| Self {
                least: exact - 0.5,
                most: (exact + 0.5).next_down(),
            }),
        }
    }

    fn contains(self, number: f32) -> bool {
        (self.least..=self.most).contains(&number)
    }
}

fn period(text: &str) -> Option<i64> {
    let unit = text.chars().last()?;
    let days = match unit {
        'd' => 1,
        'w' => 7,
        'm' => 30,
        'y' => 365,
        _ => return None,
    };
    text[..text.len() - 1]
        .parse::<i64>()
        .ok()?
        .checked_mul(days * DAY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::track::Tags;

    #[test]
    fn filters_and_words_combine() {
        let track = Track {
            path: "/m/a.flac".into(),
            tags: Tags {
                title: "So Lonely".into(),
                artists: vec!["Tech N9ne".into()],
                genres: vec!["Hip-Hop".into()],
                year: Some(2015),
                bpm: Some(93),
                ..Tags::default()
            },
            added: 100 * DAY,
            ..Track::default()
        };
        let matches =
            |query: &str| Query::parse(query).matches(&track, &SearchText::of(&track), 110 * DAY);
        for query in [
            "lonely tech",
            "year:2010-2020",
            r#"artist:"tech n9ne" year:>2010"#,
            "genre:hiphop format:flac added:2w",
            "-plays:>0 plays:0",
            "year:2015 -year:>2020",
            "bpm:90-95 -bpm:>95",
        ] {
            assert!(matches(query), "{query}");
        }
        for query in [
            "year:1990-2000",
            "added:3d",
            "-lonely",
            "played:1y",
            "plays:>0",
            "year:<2015",
            "tech halo",
        ] {
            assert!(!matches(query), "{query}");
        }
    }

    #[test]
    fn a_group_is_found_by_its_name_or_by_filters_on_its_songs() {
        let song = |title: &str, year| {
            Arc::new(Track {
                tags: Tags {
                    title: title.into(),
                    year: Some(year),
                    ..Tags::default()
                },
                ..Track::default()
            })
        };
        let songs = [song("Habits", 2024), song("Houdini", 2023)];
        let matches = |query: &str| Query::parse(query).matches_group("recovery eminem", &songs, 0);
        assert!(matches("eminem year:2024") && matches("year:2023 -kamikaze"));
        assert!(!matches("habits") && !matches("year:2019") && !matches("-year:2023"));
    }
}
