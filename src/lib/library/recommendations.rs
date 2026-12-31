use std::cmp::Reverse;
use std::collections::HashMap;

use chrono::{Datelike, Timelike};

use super::catalog::Catalog;
use crate::clock::{DAY, local_time};
use crate::domain::listen::{Listen, Outcome};
use crate::domain::track::{Track, TrackId};

pub const HISTORY_NEEDED: i64 = 180 * DAY;

const MOST_SONGS: usize = 50;
const RECENT: i64 = 30 * DAY;
const FORGOTTEN: i64 = 60 * DAY;
const ENOUGH_TO_BE_REPEATED: u32 = 2;
const ENOUGH_TO_BE_MISSED: u32 = 3;
const HALF_LIFE_IN_DAYS: f32 = 45.0;
const HOURS_ALIKE: f32 = 3.0;
const OTHER_WEEKDAY: f32 = 0.6;
const SHARE_OF_ARTIST: f32 = 0.3;
const MOST_BY_ONE_ARTIST: usize = 5;
const SHARE_OF_PLAY_COUNT: f32 = 0.1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mix {
    /// What is usually played around this hour and weekday, and other songs of the same artists.
    ForNow,
    /// What was played again and again this month.
    OnRepeat,
    /// What was played a lot, but not for a long time.
    Rediscover,
}

impl Mix {
    pub const ALL: [Self; 3] = [Self::ForNow, Self::OnRepeat, Self::Rediscover];

    pub fn songs(self, catalog: &Catalog, listens: &[Listen], now: i64) -> Vec<TrackId> {
        let score: Box<dyn Fn(&Track) -> f32> = match self {
            Self::ForNow => {
                let taste = Taste::at(now, catalog, listens);
                Box::new(move |song| taste.score(song))
            }
            Self::OnRepeat => {
                let plays = recent_plays(listens, now);
                Box::new(move |song| match plays.get(&song.id) {
                    Some(&count) if count >= ENOUGH_TO_BE_REPEATED => count as f32,
                    _ => 0.0,
                })
            }
            Self::Rediscover => Box::new(move |song| score_as_forgotten(song, now)),
        };
        let mut songs: Vec<(f32, &Track)> = catalog
            .tracks()
            .map(|song| (score(song), song.as_ref()))
            .filter(|(score, _)| *score > 0.0)
            .collect();
        songs.sort_by(|(a, song), (b, other)| {
            let details = |song: &Track| (Reverse(song.statistics.play_count), song.id);
            b.total_cmp(a)
                .then_with(|| details(song).cmp(&details(other)))
        });
        if self == Self::ForNow {
            let mut by_artist: HashMap<Option<&String>, usize> = HashMap::new();
            songs.retain(|(_, song)| {
                let count = by_artist.entry(song.tags.artists.first()).or_default();
                *count += 1;
                *count <= MOST_BY_ONE_ARTIST
            });
        }
        songs.truncate(MOST_SONGS);
        songs.into_iter().map(|(_, song)| song.id).collect()
    }
}

fn recent_plays(listens: &[Listen], now: i64) -> HashMap<TrackId, u32> {
    let mut plays = HashMap::new();
    let recent = listens
        .iter()
        .filter(|listen| listen.is_play() && now - listen.started <= RECENT);
    for song in recent.filter_map(|listen| listen.song) {
        *plays.entry(song).or_default() += 1;
    }
    plays
}

fn score_as_forgotten(song: &Track, now: i64) -> f32 {
    let statistics = &song.statistics;
    let is_forgotten = statistics
        .last_played
        .is_none_or(|played| now - played > FORGOTTEN);
    if !is_forgotten || statistics.play_count < ENOUGH_TO_BE_MISSED {
        return 0.0;
    }
    statistics.play_count as f32 - statistics.skip_count as f32
}

struct Taste {
    songs: HashMap<TrackId, f32>,
    artists: HashMap<String, f32>,
}

impl Taste {
    fn at(now: i64, catalog: &Catalog, listens: &[Listen]) -> Self {
        let mut taste = Self {
            songs: HashMap::new(),
            artists: HashMap::new(),
        };
        for listen in listens {
            let Some(song) = listen.song.and_then(|id| catalog.get(id)) else {
                continue;
            };
            let sign = match listen.outcome {
                Outcome::Played => 1.0,
                Outcome::Skipped => -1.0,
                Outcome::BrokenOff => continue,
            };
            let weight = sign * likeness(listen.started, now);
            *taste.songs.entry(song.id).or_default() += weight;
            for artist in &song.tags.artists {
                *taste.artists.entry(artist.clone()).or_default() += weight;
            }
        }
        taste
    }

    fn score(&self, song: &Track) -> f32 {
        let own = self.songs.get(&song.id).copied().unwrap_or_default();
        let artists = song.tags.artists.iter();
        let artist = artists
            .filter_map(|artist| self.artists.get(artist).copied())
            .fold(0.0, f32::max)
            .ln_1p();
        let statistics = &song.statistics;
        let familiarity = (statistics.play_count as f32 - statistics.skip_count as f32)
            .max(0.0)
            .ln_1p();
        own + artist * SHARE_OF_ARTIST + familiarity * SHARE_OF_PLAY_COUNT
    }
}

fn likeness(moment: i64, now: i64) -> f32 {
    let (then, today) = (local_time(moment), local_time(now));
    let apart = then.hour().abs_diff(today.hour());
    let hours = 1.0 - apart.min(24 - apart) as f32 / HOURS_ALIKE;
    let weekday = match then.weekday() == today.weekday() {
        true => 1.0,
        false => OTHER_WEEKDAY,
    };
    let days = (now - moment).max(0) as f32 / DAY as f32;
    hours.max(0.0) * weekday * 0.5f32.powf(days / HALF_LIFE_IN_DAYS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::track::{Statistics, Tags};
    use std::time::Duration;

    const NOW: i64 = 1_790_000_000;
    const HOUR: i64 = 60 * 60;

    fn song(id: TrackId, artist: &str, plays: u32, last_played: Option<i64>) -> Track {
        Track {
            id,
            tags: Tags {
                artists: vec![artist.into()],
                ..Tags::default()
            },
            statistics: Statistics {
                play_count: plays,
                last_played,
                ..Statistics::default()
            },
            ..Track::default()
        }
    }

    fn listen(song: TrackId, before: i64, outcome: Outcome) -> Listen {
        Listen {
            song: Some(song),
            started: NOW - before,
            listened: Duration::from_secs(200),
            outcome,
        }
    }

    #[test]
    fn the_hour_decides_what_is_offered_now() {
        let catalog = Catalog::new(vec![
            song(1, "Evening", 0, None),
            song(2, "Morning", 0, None),
            song(3, "Evening", 0, None),
            song(4, "Disliked", 0, None),
            song(5, "Evening", 0, None),
            song(6, "Evening", 0, None),
            song(7, "Evening", 0, None),
            song(8, "Evening", 0, None),
        ]);
        let listens = [
            listen(1, 7 * DAY, Outcome::Played),
            listen(2, 7 * DAY + 12 * HOUR, Outcome::Played),
            listen(4, 7 * DAY, Outcome::Skipped),
        ];
        assert_eq!(Mix::ForNow.songs(&catalog, &listens, NOW), [1, 3, 5, 6, 7]);
    }

    #[test]
    fn play_counts_without_dates_are_enough_to_start_with() {
        let catalog = Catalog::new(vec![song(1, "A", 0, None), song(2, "B", 9, None)]);
        assert_eq!(Mix::ForNow.songs(&catalog, &[], NOW), [2]);
        assert_eq!(Mix::Rediscover.songs(&catalog, &[], NOW), [2]);
    }

    #[test]
    fn repeated_and_forgotten_songs_do_not_overlap() {
        let catalog = Catalog::new(vec![
            song(1, "A", 9, Some(NOW - DAY)),
            song(2, "A", 5, Some(NOW - 90 * DAY)),
            song(3, "A", 1, Some(NOW - 90 * DAY)),
        ]);
        let listens = [
            listen(1, DAY, Outcome::Played),
            listen(1, 2 * DAY, Outcome::Played),
            listen(2, 90 * DAY, Outcome::Played),
            listen(3, 3 * DAY, Outcome::Played),
        ];
        assert_eq!(Mix::OnRepeat.songs(&catalog, &listens, NOW), [1]);
        assert_eq!(Mix::Rediscover.songs(&catalog, &listens, NOW), [2]);
    }
}
