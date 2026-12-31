use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use super::checks::{Rules, is_compilation};
use super::covers::{Cover, same_pictures};
use crate::domain::text::{comparison_key, name_key, spelling_key};
use crate::domain::track::{Tags, Track, TrackId};
use crate::editing::draft::SongEdit;
use crate::library::fields::{Field, joined};
use crate::library::tags::TagEdit;

const SHORTEST_NAME_WITH_TYPOS: usize = 8;
const COMPILATION: &str = "Various Artists";

type Songs = Vec<Arc<Track>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum About {
    Artist,
    Genre,
    AlbumTitle,
    AlbumArtist,
    Year,
    SharedCover,
}

/// Songs with the same number have the same cover.
type Pictures = HashMap<TrackId, usize>;

/// Songs that belong together but say different things in one field.
#[derive(Debug, Clone)]
pub struct Disagreement {
    pub about: About,
    pub subject: String,
    pub options: Vec<Choice>,
    pub without: Songs,
}

#[derive(Debug, Clone)]
pub struct Choice {
    pub value: String,
    pub songs: Songs,
}

impl Disagreement {
    pub fn is_about_filenames(&self) -> bool {
        matches!(
            self.about,
            About::Artist | About::AlbumTitle | About::SharedCover
        )
    }

    pub fn songs(&self) -> impl Iterator<Item = &Arc<Track>> {
        self.options.iter().flat_map(|option| &option.songs)
    }

    /// The options that songs already have, without what is only suggested.
    pub fn present(&self) -> impl Iterator<Item = &Choice> {
        self.options
            .iter()
            .filter(|option| !option.songs.is_empty())
    }

    /// Names the subject and every option, so a new option is asked about again.
    pub fn description(&self) -> String {
        let mut values: Vec<&str> = self.present().map(|o| o.value.as_str()).collect();
        values.sort_unstable();
        let values = values.join(" / ");
        match self.about {
            About::Artist | About::Genre | About::AlbumTitle => values,
            About::SharedCover => format!("Same cover: {values}"),
            About::AlbumArtist | About::Year => format!("{}: {values}", self.subject),
        }
    }

    pub fn settle_on(&self, chosen: &str) -> Vec<SongEdit> {
        let mut seen: HashSet<TrackId> = HashSet::new();
        self.options
            .iter()
            .flat_map(|option| &option.songs)
            .chain(&self.without)
            .filter(|song| seen.insert(song.id))
            .map(|song| SongEdit {
                path: song.path.clone(),
                tags: self.edit(&song.tags, chosen),
                name: None,
            })
            .filter(|edit| !edit.tags.is_empty())
            .collect()
    }

    fn edit(&self, tags: &Tags, chosen: &str) -> TagEdit {
        let year = || tags.year.map(|year| year.to_string()).unwrap_or_default();
        let fields = match self.about {
            About::Artist => vec![
                (Field::ARTIST, &tags.artists),
                (Field::ALBUM_ARTIST, &tags.album_artists),
            ]
            .into_iter()
            .map(|(field, names)| (field, joined(names), joined(&self.respelled(names, chosen))))
            .collect(),
            About::Genre => {
                let genres = self.respelled(&tags.genres, chosen);
                vec![(Field::GENRE, joined(&tags.genres), joined(&genres))]
            }
            About::AlbumTitle | About::SharedCover => {
                vec![(Field::ALBUM, tags.album.clone(), chosen.to_owned())]
            }
            About::AlbumArtist => {
                let current = joined(&tags.album_artists);
                vec![(Field::ALBUM_ARTIST, current, chosen.to_owned())]
            }
            About::Year => vec![(Field::DATE, year(), chosen.to_owned())],
        };
        fields
            .into_iter()
            .filter(|(_, current, new)| current != new)
            .fold(TagEdit::default(), |edit, (field, _, new)| {
                edit.with(field, new)
            })
    }

    fn respelled(&self, names: &[String], chosen: &str) -> Vec<String> {
        let is_option = |name: &String| self.options.iter().any(|option| option.value == *name);
        let mut respelled: Vec<String> = Vec::new();
        for name in names {
            let name = if is_option(name) { chosen } else { name };
            if !respelled.iter().any(|known| known == name) {
                respelled.push(name.to_owned());
            }
        }
        respelled
    }
}

pub fn find(
    songs: &[Arc<Track>],
    covers: &HashMap<PathBuf, Cover>,
    rules: &Rules,
) -> Vec<Disagreement> {
    let pictures = same_pictures(songs, covers);
    let artists = |tags: &Tags| [tags.artists.as_slice(), &tags.album_artists].concat();
    let mut found = spelled_differently(About::Artist, songs, artists);
    found.extend(spelled_differently(About::Genre, songs, |tags| {
        tags.genres.clone()
    }));
    found.extend(within_albums(songs, &pictures));
    found.extend(sharing_a_cover(songs, &pictures));
    found.retain(|disagreement| {
        let description = disagreement.description();
        !rules.approved_differences.contains(&description)
    });
    found
}

fn spelled_differently(
    about: About,
    songs: &[Arc<Track>],
    names_of: impl Fn(&Tags) -> Vec<String>,
) -> Vec<Disagreement> {
    let mut names: BTreeMap<String, Songs> = BTreeMap::new();
    for song in songs {
        for name in names_of(&song.tags).into_iter().collect::<HashSet<_>>() {
            names.entry(name).or_default().push(song.clone());
        }
    }
    let mut alike: BTreeMap<String, Vec<Choice>> = BTreeMap::new();
    for (value, songs) in names {
        let key = name_key(&value);
        if !key.is_empty() {
            let spelling = Choice { value, songs };
            alike.entry(key).or_default().push(spelling);
        }
    }
    let merged = alike.into_iter().fold(Vec::new(), join_typos);
    merged
        .into_iter()
        .filter_map(|(_, options)| disagreement(about, None, options, Vec::new()))
        .collect()
}

type Spellings = (String, Vec<Choice>);

fn join_typos(mut known: Vec<Spellings>, (key, spellings): Spellings) -> Vec<Spellings> {
    match known
        .iter_mut()
        .find(|(other, _)| is_probably_typo(other, &key))
    {
        Some((_, similar)) => similar.extend(spellings),
        None => known.push((key, spellings)),
    }
    known
}

fn is_probably_typo(a: &str, b: &str) -> bool {
    let letters = |name: &str| name.chars().count();
    let digits = |name: &str| -> String { name.chars().filter(|c| c.is_numeric()).collect() };
    is_one_slip_apart(a, b)
        && letters(a).min(letters(b)) >= SHORTEST_NAME_WITH_TYPOS
        && digits(a) == digits(b)
}

/// One letter is missing, one is different, or two are swapped.
fn is_one_slip_apart(a: &str, b: &str) -> bool {
    let start = shared_length(a.chars(), b.chars());
    let (a, b) = (&a[start..], &b[start..]);
    let end = shared_length(a.chars().rev(), b.chars().rev());
    let first_three = |rest: &str| {
        let mut letters = rest.chars();
        [letters.next(), letters.next(), letters.next()]
    };
    match (
        first_three(&a[..a.len() - end]),
        first_three(&b[..b.len() - end]),
    ) {
        ([None, ..], [None, ..]) => false,
        ([_, None, _], [_, None, _]) => true,
        ([a, b, None], [c, d, None]) => a == d && b == c,
        _ => false,
    }
}

fn shared_length(a: impl Iterator<Item = char>, b: impl Iterator<Item = char>) -> usize {
    let shared = a.zip(b).take_while(|(a, b)| a == b);
    shared.map(|(letter, _)| letter.len_utf8()).sum()
}

type Release = (Vec<String>, Songs);

fn within_albums(songs: &[Arc<Track>], pictures: &Pictures) -> Vec<Disagreement> {
    let mut found = Vec::new();
    for releases in releases_by_title(songs) {
        for (_, songs) in &releases {
            let titles = options(songs, |tags| Some(tags.album.clone())).0;
            found.extend(disagreement(About::AlbumTitle, None, titles, Vec::new()));
            found.extend(differing_years(songs));
        }
        found.extend(split_albums(releases, pictures));
    }
    found
}

fn releases_by_title(songs: &[Arc<Track>]) -> impl Iterator<Item = Vec<Release>> {
    let mut albums: BTreeMap<String, Vec<Release>> = BTreeMap::new();
    for song in songs {
        let title = comparison_key(&song.tags.album);
        let artists = song.tags.main_artists().iter();
        let artists: Vec<String> = artists.map(|name| comparison_key(name)).collect();
        if title.is_empty() || artists.is_empty() {
            continue;
        }
        let releases = albums.entry(title).or_default();
        match releases.iter_mut().find(|(known, _)| *known == artists) {
            Some((_, songs)) => songs.push(song.clone()),
            None => releases.push((artists, vec![song.clone()])),
        }
    }
    albums.into_values()
}

/// Releases of the same title that share an artist or a cover are probably one album.
fn split_albums(mut releases: Vec<Release>, pictures: &Pictures) -> Vec<Disagreement> {
    let mut found = Vec::new();
    while let Some((artists, mut songs)) = releases.pop() {
        let covers: HashSet<usize> = pictures_of(&songs, pictures).collect();
        let belongs = |(other, others): &mut Release| {
            other.iter().any(|name| artists.contains(name))
                || pictures_of(others, pictures).any(|cover| covers.contains(&cover))
        };
        let same: Vec<Release> = releases.extract_if(.., belongs).collect();
        if !same.is_empty() {
            songs.extend(same.into_iter().flat_map(|(_, songs)| songs));
            let by_artists = options(&songs, |tags| Some(joined(tags.main_artists()))).0;
            let subject = Some(songs[0].tags.album.clone());
            let differing = disagreement(About::AlbumArtist, subject, by_artists, Vec::new());
            found.extend(differing.map(|differing| suggesting(differing, artist_of_all(&songs))));
        }
    }
    found
}

fn pictures_of<'a>(songs: &'a Songs, pictures: &'a Pictures) -> impl Iterator<Item = usize> + 'a {
    songs
        .iter()
        .filter_map(|song| pictures.get(&song.id).copied())
}

fn suggesting(mut disagreement: Disagreement, value: String) -> Disagreement {
    let options = &mut disagreement.options;
    let known = options.iter().position(|option| option.value == value);
    let suggested = match known {
        Some(position) => options.remove(position),
        None => Choice {
            value,
            songs: Vec::new(),
        },
    };
    options.insert(0, suggested);
    disagreement
}

/// Whoever takes part in every song of an album.
fn artist_of_all(songs: &[Arc<Track>]) -> String {
    let takes_part = |name: &str, song: &Track| {
        let mut names = song.tags.artists.iter().chain(&song.tags.album_artists);
        names.any(|other| comparison_key(other) == comparison_key(name))
    };
    let names = songs[0].tags.artists.iter();
    let names: Vec<String> = names
        .filter(|name| songs.iter().all(|song| takes_part(name, song)))
        .cloned()
        .collect();
    if names.is_empty() {
        COMPILATION.into()
    } else {
        joined(&names)
    }
}

/// Albums with the same cover are probably one, or one of them has the wrong cover. Versions of one song may share theirs.
fn sharing_a_cover(songs: &[Arc<Track>], pictures: &Pictures) -> Vec<Disagreement> {
    let mut by_picture: BTreeMap<usize, Songs> = BTreeMap::new();
    for song in songs.iter().filter(|song| !song.tags.album.is_empty()) {
        if let Some(&picture) = pictures.get(&song.id) {
            by_picture.entry(picture).or_default().push(song.clone());
        }
    }
    let different = |songs: &Songs, key: fn(&Tags) -> String| {
        let mut keys = songs.iter().map(|song| key(&song.tags));
        let first = keys.next();
        keys.any(|key| Some(key) != first)
    };
    by_picture
        .into_values()
        .filter(|songs| different(songs, |tags| comparison_key(&tags.album)))
        .filter(|songs| different(songs, |tags| comparison_key(without_version(&tags.title))))
        .filter_map(|songs| {
            let albums = options(&songs, |tags| Some(tags.album.clone())).0;
            disagreement(About::SharedCover, None, albums, Vec::new())
        })
        .collect()
}

/// "Song" for "Song (Remix)" and "Song [Slowed]".
fn without_version(title: &str) -> &str {
    let end = title
        .char_indices()
        .skip(1)
        .find(|(_, letter)| matches!(letter, '(' | '['));
    title[..end.map_or(title.len(), |(end, _)| end)].trim_end()
}

fn differing_years(songs: &[Arc<Track>]) -> Option<Disagreement> {
    if songs[0]
        .tags
        .main_artists()
        .iter()
        .any(|name| is_compilation(name))
    {
        return None;
    }
    let (years, without) = options(songs, |tags| tags.year.map(|year| year.to_string()));
    let subject = Some(songs[0].tags.album.clone());
    disagreement(About::Year, subject, years, without)
}

fn options(songs: &[Arc<Track>], value: impl Fn(&Tags) -> Option<String>) -> (Vec<Choice>, Songs) {
    let mut options: BTreeMap<String, Songs> = BTreeMap::new();
    let mut without = Vec::new();
    for song in songs {
        match value(&song.tags) {
            Some(value) => options.entry(value).or_default().push(song.clone()),
            None => without.push(song.clone()),
        }
    }
    let choices = options
        .into_iter()
        .map(|(value, songs)| Choice { value, songs });
    (choices.collect(), without)
}

fn disagreement(
    about: About,
    subject: Option<String>,
    mut options: Vec<Choice>,
    without: Songs,
) -> Option<Disagreement> {
    options.sort_by_key(|option| Reverse(option.songs.len()));
    let most_common = options.first()?.value.clone();
    (options.len() > 1 || !without.is_empty()).then(|| Disagreement {
        about,
        subject: subject.unwrap_or(most_common),
        options,
        without,
    })
}

/// How the library writes each artist, for new songs that only differ in capitals or accents.
pub struct KnownSpellings<'a> {
    counts: HashMap<&'a str, usize>,
    preferred: HashMap<String, &'a str>,
    similar: HashMap<String, &'a str>,
}

impl<'a> KnownSpellings<'a> {
    pub fn of(library: impl IntoIterator<Item = &'a Track>) -> Self {
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for track in library {
            for name in track.tags.artists.iter().chain(&track.tags.album_artists) {
                *counts.entry(name).or_default() += 1;
            }
        }
        let mut names: Vec<(&str, usize)> =
            counts.iter().map(|(&name, &count)| (name, count)).collect();
        names.sort_unstable_by_key(|&(name, count)| (count, name));
        let by_key = |key: fn(&str) -> String| {
            let names = names.iter();
            names.map(|&(name, _)| (key(name), name)).collect()
        };
        Self {
            preferred: by_key(spelling_key),
            similar: by_key(name_key),
            counts,
        }
    }

    pub fn knows(&self, name: &str) -> bool {
        self.preferred.contains_key(&spelling_key(name))
    }

    pub fn respell(&self, name: &str) -> String {
        let preferred = self.preferred.get(&spelling_key(name));
        match preferred.filter(|_| !self.counts.contains_key(name)) {
            Some(&known) => known.to_owned(),
            None => name.to_owned(),
        }
    }

    /// Also when dots or spaces differ, as they often do where a title names a guest.
    pub fn respell_guest(&self, name: &str) -> String {
        let key = name_key(name);
        match self.similar.get(&key) {
            Some(&known) if !key.is_empty() && !self.knows(name) => known.to_owned(),
            _ => self.respell(name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checkup::covers::{Look, Picture};

    fn song(id: TrackId, artists: &[&str], album: &str, year: Option<u32>) -> Arc<Track> {
        let artists: Vec<String> = artists.iter().map(|&name| name.to_owned()).collect();
        Arc::new(Track {
            id,
            path: format!("/m/{id}.mp3").into(),
            tags: Tags {
                album_artists: artists.clone(),
                artists,
                album: album.into(),
                year,
                ..Tags::default()
            },
            ..Track::default()
        })
    }

    fn found(songs: &[Arc<Track>], rules: &Rules) -> Vec<String> {
        let found = find(songs, &HashMap::new(), rules);
        found.iter().map(Disagreement::description).collect()
    }

    #[test]
    fn only_names_that_are_probably_the_same_are_compared() {
        let artists = [
            "XXXTENTACION",
            "Xxxtentacion",
            "Cameron Azi",
            "Cameronazi",
            "Twisted Insane",
            "Twisted Insnae",
            "Coolio",
            "Foolio",
            "Undaground 1",
            "Undaground 2",
            "گوگوش",
            "گوگوس",
        ];
        let songs: Vec<_> = (1..)
            .zip(artists)
            .map(|(id, artist)| song(id, &[artist], "", None))
            .collect();
        assert_eq!(
            found(&songs, &Rules::default()),
            [
                "Cameron Azi / Cameronazi",
                "Twisted Insane / Twisted Insnae",
                "XXXTENTACION / Xxxtentacion"
            ]
        );
        let mut rules = Rules::default();
        rules
            .approved_differences
            .insert("Cameron Azi / Cameronazi".into());
        assert_eq!(found(&songs, &rules).len(), 2);
    }

    #[test]
    fn choosing_a_spelling_changes_only_the_songs_that_use_another() {
        let songs = [
            song(1, &["Juice WRLD"], "", None),
            song(2, &["Guest", "Juice Wrld"], "", None),
        ];
        let edits = find(&songs, &HashMap::new(), &Rules::default())[0].settle_on("Juice WRLD");
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].path, songs[1].path);
        assert_eq!(edits[0].tags.fields[&Field::ARTIST], "Guest; Juice WRLD");

        let known = KnownSpellings::of([&*songs[0]]);
        assert_eq!(known.respell("juice wrld"), "Juice WRLD");
        assert_eq!(known.respell("Juice World"), "Juice World");
    }

    #[test]
    fn an_album_is_split_only_when_its_artists_overlap() {
        let songs = [
            song(1, &["Mira"], "Lisbon", Some(2020)),
            song(2, &["Mira", "Otto"], "Lisbon", Some(2021)),
            song(3, &["Someone"], "Lisbon", None),
            song(4, &["Queen"], "Hits", Some(1981)),
            song(5, &["Queen"], "Hits", None),
        ];
        let found = find(&songs, &HashMap::new(), &Rules::default());
        let descriptions: Vec<String> = found.iter().map(Disagreement::description).collect();
        assert_eq!(descriptions, ["Hits: 1981", "Lisbon: Mira / Mira; Otto"]);
        let edits = found[0].settle_on("1981");
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].tags.fields[&Field::DATE], "1981");
    }

    #[test]
    fn the_same_cover_joins_albums_unless_it_is_one_song_in_several_versions() {
        let titled = |id, artist: &str, title: &str, album: &str| {
            let mut song = Arc::unwrap_or_clone(song(id, &[artist], album, None));
            song.tags.title = title.into();
            song.tags.album_artists.clear();
            Arc::new(song)
        };
        let songs = [
            titled(1, "Gydra", "One", "Divergence"),
            titled(2, "Manta", "Two", "Divergence"),
            titled(3, "Siren", "Three", "Divergence"),
            titled(4, "Tech N9ne", "Four", "Absolute Power"),
            titled(5, "Tech N9ne", "Five", "More Power"),
            titled(6, "Arlo", "Harbour", "Harbour"),
            titled(7, "Arlo", "Harbour (Edit)", "Harbour (Edit)"),
            titled(8, "Dark", "Eight", "Black"),
            titled(9, "Other", "Nine", "Night"),
        ];
        let shades: [[u8; 2]; 9] = [
            [0, 200],
            [0, 201],
            [90, 200],
            [200, 0],
            [200, 0],
            [250, 90],
            [250, 90],
            [3, 4],
            [3, 4],
        ];
        let covers = songs.iter().zip(shades).map(|(song, shades)| {
            let picture = Picture {
                look: Look(shades.repeat(96)),
                width: 600,
                height: 600,
            };
            (song.path.clone(), Cover::Picture(picture))
        });
        let found = find(&songs, &covers.collect(), &Rules::default());
        let descriptions: Vec<String> = found.iter().map(Disagreement::description).collect();
        assert_eq!(
            descriptions,
            [
                "Divergence: Gydra / Manta",
                "Same cover: Absolute Power / More Power"
            ]
        );
        let edits = found[0].settle_on(&found[0].options[0].value);
        assert_eq!(edits.len(), 2);
        let album_artist = &edits[0].tags.fields[&Field::ALBUM_ARTIST];
        assert_eq!(album_artist, "Various Artists");
    }
}
