use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use chrono::{Datelike, Days, Months, NaiveDate, NaiveDateTime, Timelike};

use crate::clock::local_time;
use crate::domain::listen::{Listen, Outcome};
use crate::domain::track::is_lossless;
use crate::domain::track::{Track, TrackId};
use crate::library::catalog::Catalog;
use crate::library::groups::{Group, Grouping};

const MOST_LEADERS: usize = 10;
const MOST_MONTHS: usize = 24;
const MONTHS_OF_GROWTH: u32 = 12;
const BITRATES: [u32; 4] = [320, 256, 192, 128];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Period {
    Week,
    #[default]
    Month,
    Year,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Day,
    Month,
    Year,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tally {
    pub plays: u32,
    pub listened: Duration,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Totals {
    pub plays: u32,
    pub skips: u32,
    pub listened: Duration,
    pub songs: usize,
    /// Songs heard for the first time.
    pub discoveries: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Streak {
    pub current: usize,
    pub longest: usize,
}

pub struct Listening {
    pub since: Option<NaiveDate>,
    /// Plays that are only counted in all time, since nobody knows when they were.
    pub undated: u32,
    pub totals: Totals,
    pub before: Option<Totals>,
    pub streak: Streak,
    pub step: Step,
    pub timeline: Vec<(NaiveDate, Tally)>,
    /// By weekday from Monday, then by hour.
    pub week: [[Duration; 24]; 7],
    pub songs: Vec<(Arc<Track>, Tally)>,
    pub albums: Vec<(Group, Tally)>,
    pub artists: Vec<(Group, Tally)>,
    pub genres: Vec<(Group, Tally)>,
}

pub struct Collection {
    pub songs: usize,
    pub albums: usize,
    pub artists: usize,
    pub unplayed: usize,
    pub length: Duration,
    pub size: u64,
    pub growth: Vec<(NaiveDate, usize)>,
    pub decades: Vec<(String, usize)>,
    pub formats: Vec<(String, usize)>,
    pub qualities: Vec<(String, usize)>,
}

struct Dated<'a> {
    at: NaiveDateTime,
    listen: &'a Listen,
}

impl Period {
    pub const ALL: [Self; 4] = [Self::Week, Self::Month, Self::Year, Self::All];

    /// The first day of every step, and the day after the last one.
    fn edges(self, first: NaiveDate, today: NaiveDate) -> (Step, Vec<NaiveDate>) {
        let days = |count: u64| {
            let start = today - Days::new(count - 1);
            (0..=count).map(|day| start + Days::new(day)).collect()
        };
        let months = |count: u32| {
            let end = month_of(today) + Months::new(1);
            (0..=count).rev().map(move |month| end - Months::new(month))
        };
        match self {
            Self::Week => (Step::Day, days(7)),
            Self::Month => (Step::Day, days(30)),
            Self::Year => (Step::Month, months(12).collect()),
            Self::All => {
                let age = (today.year() - first.year()) * 12 + today.month0() as i32
                    - first.month0() as i32;
                let age = age.max(0) as u32 + 1;
                if age as usize <= MOST_MONTHS {
                    return (Step::Month, months(age).collect());
                }
                let years = (first.year()..=today.year() + 1)
                    .filter_map(|year| NaiveDate::from_ymd_opt(year, 1, 1));
                (Step::Year, years.collect())
            }
        }
    }

    fn before(self, start: NaiveDate) -> Option<Range<NaiveDate>> {
        let earlier = match self {
            Self::Week => start - Days::new(7),
            Self::Month => start - Days::new(30),
            Self::Year => start - Months::new(12),
            Self::All => return None,
        };
        Some(earlier..start)
    }
}

impl Tally {
    fn add(&mut self, other: Self) {
        self.plays += other.plays;
        self.listened += other.listened;
    }
}

impl From<&Listen> for Tally {
    fn from(listen: &Listen) -> Self {
        Self {
            plays: listen.is_play().into(),
            listened: listen.listened,
        }
    }
}

impl Listening {
    pub fn of(catalog: &Catalog, listens: &[Listen], period: Period, now: i64) -> Self {
        let today = local_time(now).date();
        let dated: Vec<Dated> = listens
            .iter()
            .map(|listen| Dated {
                at: local_time(listen.started),
                listen,
            })
            .collect();
        let since = dated.first().map(|first| first.at.date());
        let (step, edges) = period.edges(since.unwrap_or(today), today);
        let span = edges[0]..edges[edges.len() - 1];
        let undated = undated_plays(catalog, listens);
        let first_heard = first_heard(&dated, &undated);

        let mut timeline: Vec<_> = edges[..edges.len() - 1]
            .iter()
            .map(|&start| (start, Tally::default()))
            .collect();
        let mut week = [[Duration::ZERO; 24]; 7];
        let mut tallies: HashMap<TrackId, Tally> = HashMap::new();
        for Dated { at, listen } in within(&dated, &span) {
            let tally = Tally::from(*listen);
            let step = edges.partition_point(|edge| *edge <= at.date()) - 1;
            timeline[step].1.add(tally);
            week[at.weekday().num_days_from_monday() as usize][at.hour() as usize] +=
                listen.listened;
            if let Some(song) = listen.song {
                tallies.entry(song).or_default().add(tally);
            }
        }
        let undated_count = undated.values().map(|tally| tally.plays).sum();
        let mut totals = totals(&dated, &span, &first_heard);
        if period == Period::All {
            for (song, tally) in undated {
                totals.plays += tally.plays;
                totals.listened += tally.listened;
                tallies.entry(song).or_default().add(tally);
            }
            let skips = catalog.tracks().map(|song| song.statistics.skip_count);
            totals.skips = totals.skips.max(skips.sum());
            totals.songs = tallies.values().filter(|tally| tally.plays > 0).count();
        }
        let leading = |grouping| leading_groups(catalog, grouping, &tallies);
        Self {
            since,
            undated: undated_count,
            totals,
            before: period
                .before(span.start)
                .filter(|before| since.is_some_and(|since| since <= before.start))
                .map(|before| self::totals(&dated, &before, &first_heard)),
            streak: Streak::of(&dated, today),
            step,
            timeline,
            week,
            songs: leaders(
                tallies
                    .iter()
                    .filter_map(|(id, tally)| Some((catalog.get(*id)?.clone(), *tally))),
                |song| song.tags.title.clone(),
            ),
            albums: leading(Grouping::Album),
            artists: leading(Grouping::Artist),
            genres: leading(Grouping::Genre),
        }
    }
}

fn within<'a>(
    dated: &'a [Dated<'a>],
    span: &Range<NaiveDate>,
) -> impl Iterator<Item = &'a Dated<'a>> {
    let span = span.clone();
    dated
        .iter()
        .filter(move |listen| span.contains(&listen.at.date()))
}

/// Plays counted before listens were recorded, or brought over from another player.
fn undated_plays(catalog: &Catalog, listens: &[Listen]) -> HashMap<TrackId, Tally> {
    let mut recorded: HashMap<TrackId, u32> = HashMap::new();
    let finished = listens.iter().filter(|listen| listen.is_play());
    for song in finished.filter_map(|listen| listen.song) {
        *recorded.entry(song).or_default() += 1;
    }
    catalog
        .tracks()
        .filter_map(|song| {
            let recorded = recorded.get(&song.id).copied().unwrap_or_default();
            let plays = song.statistics.play_count.saturating_sub(recorded);
            let listened = song.audio.duration * plays;
            (plays > 0).then_some((song.id, Tally { plays, listened }))
        })
        .collect()
}

fn first_heard(
    dated: &[Dated],
    undated: &HashMap<TrackId, Tally>,
) -> HashMap<TrackId, NaiveDateTime> {
    let mut first = HashMap::new();
    for Dated { at, listen } in dated.iter().filter(|dated| dated.listen.is_play()) {
        if let Some(song) = listen.song.filter(|song| !undated.contains_key(song)) {
            first.entry(song).or_insert(*at);
        }
    }
    first
}

fn totals(
    dated: &[Dated],
    span: &Range<NaiveDate>,
    first_heard: &HashMap<TrackId, NaiveDateTime>,
) -> Totals {
    let mut totals = Totals::default();
    let mut songs = HashSet::new();
    for Dated { listen, .. } in within(dated, span) {
        totals.listened += listen.listened;
        match listen.outcome {
            Outcome::Played => {
                totals.plays += 1;
                songs.extend(listen.song);
            }
            Outcome::Skipped => totals.skips += 1,
            Outcome::BrokenOff => {}
        }
    }
    totals.songs = songs.len();
    totals.discoveries = first_heard
        .values()
        .filter(|first| span.contains(&first.date()))
        .count();
    totals
}

fn leaders<T>(
    entries: impl Iterator<Item = (T, Tally)>,
    name: impl Fn(&T) -> String,
) -> Vec<(T, Tally)> {
    let mut entries: Vec<_> = entries.filter(|(_, tally)| tally.plays > 0).collect();
    entries
        .sort_by_cached_key(|(entry, tally)| (Reverse((tally.plays, tally.listened)), name(entry)));
    entries.truncate(MOST_LEADERS);
    entries
}

fn leading_groups(
    catalog: &Catalog,
    grouping: Grouping,
    tallies: &HashMap<TrackId, Tally>,
) -> Vec<(Group, Tally)> {
    let groups = catalog.groups(grouping).iter().map(|group| {
        let mut sum = Tally::default();
        for tally in group.tracks.iter().filter_map(|song| tallies.get(&song.id)) {
            sum.add(*tally);
        }
        (group, sum)
    });
    leaders(groups, |group| group.title.clone())
        .into_iter()
        .map(|(group, tally)| (group.clone(), tally))
        .collect()
}

impl Streak {
    fn of(dated: &[Dated], today: NaiveDate) -> Self {
        let finished = dated.iter().filter(|dated| dated.listen.is_play());
        let days: BTreeSet<NaiveDate> = finished.map(|dated| dated.at.date()).collect();
        let (mut streak, mut run, mut last) = (Self::default(), 0, None);
        for day in days {
            run = if last == day.pred_opt() { run + 1 } else { 1 };
            streak.longest = streak.longest.max(run);
            last = Some(day);
        }
        if last.is_some_and(|last| today - last <= chrono::Duration::days(1)) {
            streak.current = run;
        }
        streak
    }
}

impl Collection {
    pub fn of(catalog: &Catalog, now: i64) -> Self {
        let this_month = month_of(local_time(now).date());
        let mut growth: BTreeMap<NaiveDate, usize> = (0..MONTHS_OF_GROWTH)
            .map(|month| (this_month - Months::new(month), 0))
            .collect();
        let mut decades = BTreeMap::new();
        let mut formats: HashMap<String, usize> = HashMap::new();
        let mut qualities = BTreeMap::new();
        for song in catalog.tracks() {
            if let Some(added) = growth.get_mut(&month_of(local_time(song.added).date())) {
                *added += 1;
            }
            if let Some(year) = song.tags.year {
                *decades.entry(year / 10 * 10).or_default() += 1;
            }
            let format = song.path.extension().unwrap_or_default();
            let format = format.to_string_lossy().to_uppercase();
            *formats.entry(format).or_default() += 1;
            *qualities.entry(quality_of(song)).or_default() += 1;
        }
        let mut formats: Vec<_> = formats.into_iter().collect();
        formats.sort_by(|(a, more), (b, less)| less.cmp(more).then_with(|| a.cmp(b)));
        Self {
            songs: catalog.len(),
            albums: catalog.groups(Grouping::Album).len(),
            artists: catalog.groups(Grouping::Artist).len(),
            unplayed: catalog
                .tracks()
                .filter(|song| song.statistics.play_count == 0)
                .count(),
            length: catalog.tracks().map(|song| song.audio.duration).sum(),
            size: catalog.tracks().map(|song| song.file_size).sum(),
            growth: growth.into_iter().collect(),
            decades: named(decades, |decade| format!("{decade}s")),
            formats,
            qualities: named(qualities, quality_name),
        }
    }
}

fn named<K>(counts: BTreeMap<K, usize>, name: impl Fn(K) -> String) -> Vec<(String, usize)> {
    counts
        .into_iter()
        .map(|(key, count)| (name(key), count))
        .collect()
}

/// The place of its quality among all, the best first.
fn quality_of(song: &Track) -> usize {
    match is_lossless(&song.path) {
        true => 0,
        false => 1 + BITRATES.partition_point(|bitrate| *bitrate > song.audio.bitrate),
    }
}

fn quality_name(place: usize) -> String {
    match place.checked_sub(1).map(|place| BITRATES.get(place)) {
        None => "Lossless".into(),
        Some(Some(bitrate)) => format!("{bitrate}+ kbps"),
        Some(None) => "Lower".into(),
    }
}

fn month_of(date: NaiveDate) -> NaiveDate {
    date.with_day(1).unwrap_or(date)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::track::{AudioProperties, Statistics, Tags};
    use chrono::{Local, TimeZone};

    fn moment(year: i32, month: u32, day: u32, hour: u32) -> i64 {
        let at = Local.with_ymd_and_hms(year, month, day, hour, 0, 0);
        at.earliest().unwrap().timestamp()
    }

    fn song(id: TrackId, artist: &str, plays: u32) -> Track {
        Track {
            id,
            tags: Tags {
                title: format!("Song {id}"),
                artists: vec![artist.into()],
                ..Tags::default()
            },
            audio: AudioProperties {
                duration: Duration::from_secs(200),
                ..AudioProperties::default()
            },
            statistics: Statistics {
                play_count: plays,
                ..Statistics::default()
            },
            ..Track::default()
        }
    }

    fn listen(song: TrackId, started: i64, seconds: u64) -> Listen {
        Listen {
            song: Some(song),
            started,
            listened: Duration::from_secs(seconds),
            outcome: match seconds {
                100.. => Outcome::Played,
                10.. => Outcome::BrokenOff,
                _ => Outcome::Skipped,
            },
        }
    }

    #[test]
    fn listens_count_in_their_own_period_and_undated_plays_only_in_all_time() {
        let catalog = Catalog::new(vec![song(1, "A", 12), song(2, "B", 1), song(3, "B", 1)]);
        let listens = [
            listen(1, moment(2026, 12, 11, 9), 200),
            listen(3, moment(2026, 12, 16, 9), 200),
            listen(1, moment(2026, 12, 22, 23), 200),
            listen(2, moment(2026, 12, 23, 0), 100),
            listen(3, moment(2026, 12, 24, 21), 5),
            listen(2, moment(2026, 12, 24, 21), 60),
        ];
        let now = moment(2026, 12, 24, 22);
        let of = |period| Listening::of(&catalog, &listens, period, now);

        let week = of(Period::Week);
        let expected = Totals {
            plays: 2,
            skips: 1,
            listened: Duration::from_secs(365),
            songs: 2,
            discoveries: 1,
        };
        assert_eq!(week.totals, expected);
        assert_eq!(week.before.unwrap().plays, 2);
        let plays: Vec<u32> = week.timeline.iter().map(|(_, tally)| tally.plays).collect();
        assert_eq!(plays, [0, 0, 0, 0, 1, 1, 0]);
        assert_eq!(week.week[1][23], Duration::from_secs(200));
        assert_eq!((week.streak.current, week.streak.longest), (2, 2));

        assert_eq!(of(Period::Month).before, None);

        let all = of(Period::All);
        assert_eq!((all.totals.plays, all.totals.songs), (14, 3));
        assert_eq!(all.undated, 10);
        assert_eq!(all.totals.listened, Duration::from_secs(765 + 10 * 200));
        let artists: Vec<_> = all
            .artists
            .iter()
            .map(|(artist, tally)| (artist.title.as_str(), tally.plays))
            .collect();
        assert_eq!(artists, [("A", 12), ("B", 2)]);
    }

    #[test]
    fn a_long_history_is_shown_by_year() {
        let edges = |first, today| Period::All.edges(first, today);
        let day = |year, month, day| NaiveDate::from_ymd_opt(year, month, day).unwrap();
        let (step, months) = edges(day(2025, 11, 30), day(2026, 1, 31));
        assert_eq!((step, months.len()), (Step::Month, 4));
        assert_eq!(months[3], day(2026, 2, 1));
        let (step, years) = edges(day(2020, 5, 1), day(2026, 1, 31));
        assert_eq!((step, years.len()), (Step::Year, 8));
    }

    #[test]
    fn songs_are_sorted_into_qualities() {
        let quality = |path: &str, bitrate| {
            quality_name(quality_of(&Track {
                path: path.into(),
                audio: AudioProperties {
                    bitrate,
                    ..AudioProperties::default()
                },
                ..Track::default()
            }))
        };
        assert_eq!(quality("/a.flac", 900), "Lossless");
        assert_eq!(quality("/a.mp3", 320), "320+ kbps");
        assert_eq!(quality("/a.mp3", 245), "192+ kbps");
        assert_eq!(quality("/a.mp3", 64), "Lower");
    }
}
