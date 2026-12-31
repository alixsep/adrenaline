use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::domain::text::{Numbered, comparison_key};
use crate::domain::track::{Tags, Track, TrackId};

const IGNORED_ARTICLES: [&str; 5] = ["the ", "a ", "an ", "le ", "les "];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Grouping {
    Album,
    Artist,
    Genre,
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GroupId {
    grouping: Grouping,
    /// More than one when several groups are open together.
    keys: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Group {
    pub id: GroupId,
    pub title: String,
    pub artist: String,
    pub tracks: Vec<Arc<Track>>,
}

struct Membership {
    key: String,
    title: String,
    artist: String,
}

impl GroupId {
    pub fn of_artist(name: &str) -> Self {
        Self {
            grouping: Grouping::Artist,
            keys: vec![key_of(name)],
        }
    }

    pub fn includes(&self, other: &Self) -> bool {
        self.grouping == other.grouping && other.keys.iter().all(|key| self.keys.contains(key))
    }

    pub fn contains(&self, track: &Track) -> bool {
        self.grouping
            .memberships(track)
            .iter()
            .any(|membership| self.keys.contains(&membership.key))
    }
}

impl Group {
    /// Holds every song of the groups once.
    pub fn together(groups: Vec<Self>) -> Option<Self> {
        let titles: Vec<&str> = groups.iter().map(|group| group.title.as_str()).collect();
        let title = titles.join(", ");
        let mut groups = groups.into_iter();
        let mut whole = groups.next()?;
        whole.title = title;
        let mut known: HashSet<TrackId> = whole.tracks.iter().map(|track| track.id).collect();
        for group in groups {
            whole.id.keys.extend(group.id.keys);
            let new = group.tracks.into_iter();
            whole
                .tracks
                .extend(new.filter(|track| known.insert(track.id)));
        }
        Some(whole)
    }

    pub fn duration(&self) -> Duration {
        self.tracks.iter().map(|track| track.audio.duration).sum()
    }

    fn sort_key(&self) -> Numbered<String> {
        sortable(&self.title)
    }

    fn latest<T: Ord>(&self, moment: impl Fn(&Track) -> Option<T>) -> Reverse<Option<T>> {
        let moments = self.tracks.iter().filter_map(|track| moment(track));
        Reverse(moments.max())
    }
}

fn sortable(name: &str) -> Numbered<String> {
    let name = name.to_lowercase();
    let article = IGNORED_ARTICLES
        .iter()
        .find(|article| name.starts_with(**article));
    let significant = &name[article.map_or(0, |article| article.len())..];
    let key = Some(comparison_key(significant)).filter(|key| !key.is_empty());
    Numbered(key.unwrap_or(name))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AlbumOrder {
    #[default]
    Title,
    Artist,
    Year,
    Added,
    Played,
    Plays,
}

impl AlbumOrder {
    pub const ALL: [Self; 6] = [
        Self::Title,
        Self::Artist,
        Self::Year,
        Self::Added,
        Self::Played,
        Self::Plays,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Artist => "Artist",
            Self::Year => "Year",
            Self::Added => "Recently added",
            Self::Played => "Recently played",
            Self::Plays => "Most played",
        }
    }

    /// Expects albums in the order of their titles, which decides between equals.
    pub fn sort(self, albums: &mut [Group]) {
        match self {
            Self::Title => {}
            Self::Artist => albums.sort_by_cached_key(|album| sortable(&album.artist)),
            Self::Year => albums.sort_by_cached_key(|album| album.latest(|song| song.tags.year)),
            Self::Added => albums.sort_by_cached_key(|album| album.latest(|song| Some(song.added))),
            Self::Played => {
                albums.sort_by_cached_key(|album| album.latest(|song| song.statistics.last_played))
            }
            Self::Plays => albums.sort_by_cached_key(|album| {
                let plays = album.tracks.iter().map(|song| song.statistics.play_count);
                Reverse(plays.sum::<u32>())
            }),
        }
    }
}

pub fn group<'a>(
    grouping: Grouping,
    tracks: impl IntoIterator<Item = &'a Arc<Track>>,
) -> Vec<Group> {
    let mut positions: HashMap<String, usize> = HashMap::new();
    let mut groups: Vec<Group> = Vec::new();
    for track in tracks {
        for Membership { key, title, artist } in grouping.memberships(track) {
            let position = *positions.entry(key.clone()).or_insert_with(|| {
                let id = GroupId {
                    grouping,
                    keys: vec![key],
                };
                groups.push(Group {
                    id,
                    title,
                    artist,
                    tracks: Vec::new(),
                });
                groups.len() - 1
            });
            groups[position].tracks.push(track.clone());
        }
    }
    groups.sort_by_cached_key(Group::sort_key);
    groups
}

impl Grouping {
    pub const ALL: [Self; 4] = [Self::Album, Self::Artist, Self::Genre, Self::Folder];

    fn memberships(self, track: &Track) -> Vec<Membership> {
        let named = |name: &String| Membership {
            key: key_of(name),
            title: name.clone(),
            artist: String::new(),
        };
        match self {
            Self::Album => album(&track.tags).into_iter().collect(),
            Self::Artist => track.tags.artists.iter().map(named).collect(),
            Self::Genre => track.tags.genres.iter().map(named).collect(),
            Self::Folder => track
                .path
                .parent()
                .map(|folder| Membership {
                    key: folder.to_string_lossy().into_owned(),
                    title: folder
                        .file_name()
                        .unwrap_or(folder.as_os_str())
                        .to_string_lossy()
                        .into_owned(),
                    artist: String::new(),
                })
                .into_iter()
                .collect(),
        }
    }
}

fn album(tags: &Tags) -> Option<Membership> {
    let artist = tags.main_artists().join(", ");
    (!tags.album.is_empty()).then(|| Membership {
        key: format!("{}\n{}", key_of(&tags.album), key_of(&artist)),
        title: tags.album.clone(),
        artist,
    })
}

fn key_of(name: &str) -> String {
    match comparison_key(name) {
        key if key.is_empty() => name.to_lowercase(),
        key => key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn albums_stay_together_despite_guests_and_spelling() {
        let track = |album: &str, album_artist: &str, artists: &[&str]| {
            let list = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect();
            Arc::new(Track {
                tags: Tags {
                    album: album.into(),
                    artists: list(artists),
                    album_artists: if album_artist.is_empty() {
                        Vec::new()
                    } else {
                        list(&[album_artist])
                    },
                    ..Tags::default()
                },
                ..Track::default()
            })
        };
        let tracks = [
            track("Greatest Hits", "Queen", &["Queen"]),
            track("The Best Of", "Beyoncé", &["Beyoncé"]),
            track("the best of", "Beyonce", &["Beyoncé", "Guest"]),
            track("Greatest Hits", "", &["ABBA", "Guest"]),
            track("", "", &["Guest"]),
        ];
        let albums = group(Grouping::Album, &tracks);
        let summary: Vec<_> = albums
            .iter()
            .map(|album| (album.artist.as_str(), album.tracks.len()))
            .collect();
        assert_eq!(summary, [("Beyoncé", 2), ("Queen", 1), ("ABBA", 1)]);
        assert!(albums[0].id.contains(&tracks[2]) && !albums[1].id.contains(&tracks[3]));

        let artists = group(Grouping::Artist, &tracks);
        let guest = artists.iter().find(|artist| artist.title == "Guest");
        assert_eq!(guest.unwrap().tracks.len(), 3);
    }
}
