use std::cmp::{Ordering, Reverse};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use super::groups::{Group, GroupId, Grouping, group};
use super::query::{Query, SearchText};
use crate::clock::seconds_now;
use crate::domain::text::Numbered;
use crate::domain::track::{Track, TrackId};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SortKey {
    Position,
    Title,
    Artist,
    Album,
    Genre,
    Year,
    Plays,
    Rating,
    Duration,
    #[default]
    Added,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Order {
    pub key: SortKey,
    pub descending: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Library,
    Group(GroupId),
    Songs(Vec<PathBuf>),
    Picked(Vec<TrackId>),
    Smart(String),
}

#[derive(Clone)]
struct Entry {
    track: Arc<Track>,
    text: Arc<SearchText>,
}

#[derive(Default)]
pub struct Catalog {
    entries: Vec<Entry>,
    positions: HashMap<TrackId, usize>,
    groups: [OnceLock<Vec<Group>>; Grouping::ALL.len()],
}

impl Catalog {
    pub fn new(tracks: Vec<Track>) -> Self {
        let entries: Vec<Entry> = tracks.into_iter().map(Entry::new).collect();
        let positions = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| (entry.track.id, index))
            .collect();
        Self {
            entries,
            positions,
            groups: Default::default(),
        }
    }

    pub fn get(&self, id: TrackId) -> Option<&Arc<Track>> {
        self.positions
            .get(&id)
            .map(|&index| &self.entries[index].track)
    }

    pub fn with_changed(&self, ids: &[TrackId], change: impl Fn(&mut Track)) -> Self {
        let mut catalog = Self {
            entries: self.entries.clone(),
            positions: self.positions.clone(),
            groups: Default::default(),
        };
        for index in ids.iter().filter_map(|id| self.positions.get(id).copied()) {
            change(Arc::make_mut(&mut catalog.entries[index].track));
        }
        catalog
    }

    pub fn tracks(&self) -> impl Iterator<Item = &Arc<Track>> {
        self.entries.iter().map(|entry| &entry.track)
    }

    pub fn groups(&self, grouping: Grouping) -> &[Group] {
        self.groups[grouping as usize].get_or_init(|| group(grouping, self.tracks()))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn select(&self, search: &str, order: Order, scope: &Scope) -> Vec<Arc<Track>> {
        let now = seconds_now();
        let search = Query::parse(search);
        let smart = match scope {
            Scope::Smart(query) => Query::parse(query),
            _ => Query::default(),
        };
        let candidates: Vec<&Entry> = match scope {
            Scope::Songs(songs) => self.found_at(songs),
            Scope::Picked(songs) => songs
                .iter()
                .filter_map(|id| Some(&self.entries[*self.positions.get(id)?]))
                .collect(),
            Scope::Group(group) => self
                .entries
                .iter()
                .filter(|entry| group.contains(&entry.track))
                .collect(),
            Scope::Library | Scope::Smart(_) => self.entries.iter().collect(),
        };
        let mut matches: Vec<&Entry> = candidates
            .into_iter()
            .filter(|entry| entry.matches(&search, now) && entry.matches(&smart, now))
            .collect();
        if order.key != SortKey::Position {
            matches.sort_by(|a, b| a.compare(b, order));
        }
        matches
            .into_iter()
            .map(|entry| entry.track.clone())
            .collect()
    }

    /// The album from this song on and then from its start, then the most played of its artists, of its genres and of everything.
    pub fn related_to(&self, song: &Track, most: usize) -> Vec<Arc<Track>> {
        let sharing = |grouping| {
            let groups = self.groups(grouping).iter();
            groups
                .filter(|group| group.tracks.iter().any(|track| track.id == song.id))
                .flat_map(|group| group.tracks.iter().cloned())
                .collect::<Vec<_>>()
        };
        let mut album = sharing(Grouping::Album);
        album.sort_by_key(|track| {
            let place = track.tags.place_on_album();
            (place < song.tags.place_on_album(), place)
        });
        let most_played = |mut songs: Vec<Arc<Track>>| {
            songs.sort_by_key(|track| Reverse(track.statistics.play_count));
            songs
        };
        let artists = most_played(sharing(Grouping::Artist));
        let genres = most_played(sharing(Grouping::Genre));
        let everything = most_played(self.tracks().cloned().collect());
        let mut seen = HashSet::from([song.id]);
        [album, artists, genres, everything]
            .into_iter()
            .flatten()
            .filter(|track| seen.insert(track.id))
            .take(most)
            .collect()
    }

    fn found_at(&self, songs: &[PathBuf]) -> Vec<&Entry> {
        let by_path: HashMap<&Path, &Entry> = self
            .entries
            .iter()
            .map(|entry| (entry.track.path.as_path(), entry))
            .collect();
        songs
            .iter()
            .filter_map(|song| by_path.get(song.as_path()).copied())
            .collect()
    }
}

impl Entry {
    fn new(track: Track) -> Self {
        Self {
            text: Arc::new(SearchText::of(&track)),
            track: Arc::new(track),
        }
    }

    fn matches(&self, query: &Query, now: i64) -> bool {
        query.matches(&self.track, &self.text, now)
    }

    fn compare(&self, other: &Self, order: Order) -> Ordering {
        let (ours, theirs) = (&self.track, &other.track);
        let directed = |ordering: Ordering| {
            if order.descending {
                ordering.reverse()
            } else {
                ordering
            }
        };
        let known_first = |a: Option<f32>, b: Option<f32>| match (a, b) {
            (Some(a), Some(b)) => directed(a.total_cmp(&b)),
            (a, b) => b.is_some().cmp(&a.is_some()),
        };
        let by_name = |a: &String, b: &String| Numbered(a).cmp(&Numbered(b));
        let by_title = || by_name(&self.text.title, &other.text.title);
        let by_album = || {
            let places = (ours.tags.place_on_album(), theirs.tags.place_on_album());
            by_name(&self.text.album, &other.text.album)
                .then_with(|| ours.tags.main_artists().cmp(theirs.tags.main_artists()))
                .then_with(|| places.0.cmp(&places.1))
        };
        match order.key {
            SortKey::Position => Ordering::Equal,
            SortKey::Title => directed(by_title()),
            SortKey::Artist => {
                directed(by_name(&self.text.artist, &other.text.artist).then_with(by_album))
            }
            SortKey::Album => directed(by_album()),
            SortKey::Genre => directed(genres(ours).cmp(genres(theirs)).then_with(by_title)),
            SortKey::Year => known_first(
                ours.tags.year.map(|y| y as f32),
                theirs.tags.year.map(|y| y as f32),
            )
            .then_with(by_album),
            SortKey::Plays => directed(
                ours.statistics
                    .play_count
                    .cmp(&theirs.statistics.play_count),
            )
            .then_with(by_title),
            SortKey::Rating => {
                directed(ours.statistics.rating.cmp(&theirs.statistics.rating)).then_with(by_title)
            }
            SortKey::Duration => directed(ours.audio.duration.cmp(&theirs.audio.duration)),
            SortKey::Added => directed(ours.added.cmp(&theirs.added)).then_with(by_title),
        }
    }
}

fn genres(track: &Track) -> impl Iterator<Item = Numbered<String>> {
    let genres = track.tags.genres.iter();
    genres.map(|genre| Numbered(genre.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::track::{Statistics, Tags};

    #[test]
    fn search_matches_every_word_across_fields_without_accents() {
        let track = |id, title: &str, artist: &str| Track {
            id,
            tags: Tags {
                title: title.into(),
                artists: vec![artist.into()],
                ..Tags::default()
            },
            ..Track::default()
        };
        let catalog = Catalog::new(vec![
            track(1, "Halo", "Beyoncé"),
            track(2, "Halo", "Someone"),
        ]);
        let by_title = Order {
            key: SortKey::Title,
            descending: false,
        };
        let found = |search| {
            let tracks = catalog.select(search, by_title, &Scope::Library);
            tracks.iter().map(|track| track.id).collect::<Vec<_>>()
        };
        assert_eq!(found("beyonce HAL"), [1]);
        assert_eq!(found("halo"), [1, 2]);
        assert!(found("halo nobody").is_empty());
    }

    #[test]
    fn related_songs_start_with_the_rest_of_the_album() {
        let track = |id, artist: &str, album: &str, genre: &str, number, plays| Track {
            id,
            tags: Tags {
                artists: vec![artist.into()],
                album: album.into(),
                genres: vec![genre.into()],
                track_number: Some(number),
                ..Tags::default()
            },
            statistics: Statistics {
                play_count: plays,
                ..Statistics::default()
            },
            ..Track::default()
        };
        let songs = vec![
            track(1, "Skillet", "Unleashed", "Rock", 1, 9),
            track(2, "Skillet", "Unleashed", "Rock", 2, 0),
            track(3, "Skillet", "Unleashed", "Rock", 3, 0),
            track(4, "Skillet", "Awake", "Rock", 1, 1),
            track(5, "Skillet", "Awake", "Rock", 2, 5),
            track(6, "Someone", "Else", "Rock", 1, 7),
            track(7, "Nobody", "Other", "Jazz", 1, 99),
        ];
        let catalog = Catalog::new(songs.clone());
        let related = |most| {
            let songs = catalog.related_to(&songs[1], most);
            songs.iter().map(|song| song.id).collect::<Vec<_>>()
        };
        assert_eq!(related(9), [3, 1, 5, 4, 6, 7]);
        assert_eq!(related(2), [3, 1]);
    }

    #[test]
    fn a_song_without_a_disc_number_stays_in_its_place_on_the_album() {
        let track = |id, disc_number, track_number| Track {
            id,
            tags: Tags {
                album: "Album".into(),
                disc_number,
                track_number: Some(track_number),
                ..Tags::default()
            },
            ..Track::default()
        };
        let catalog = Catalog::new(vec![
            track(4, Some(2), 1),
            track(3, Some(1), 3),
            track(2, None, 2),
            track(1, Some(1), 1),
        ]);
        let by_album = Order {
            key: SortKey::Album,
            descending: false,
        };
        let songs = catalog.select("", by_album, &Scope::Library);
        let order: Vec<_> = songs.iter().map(|song| song.id).collect();
        assert_eq!(order, [1, 2, 3, 4]);
    }
}
