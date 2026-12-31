use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use super::approvals::ApprovalKind;
use super::covers::Picture;
use super::detection::Detection;
use super::disagreements::KnownSpellings;
use super::guests::{Credited, Names, credited, only_in_filename};
use super::naming::{file_stem, file_stem_with_album, without_copy_number};
use crate::domain::text::{comparison_key, tidy};
use crate::domain::track::{Tags, Track, extension, is_lossless};
use crate::library::adverts::{Adverts, Certainty};
use crate::library::fields::{Field, joined};
use crate::library::tags::TagEdit;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RequiredField {
    Title,
    Artist,
    Album,
    TrackNumber,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Issue {
    Missing(RequiredField),
    LowBitrate {
        actual: u32,
        minimum: u32,
    },
    ArtistsNotSplit {
        suggested: Vec<String>,
    },
    /// The name is what the file should be called once the title is right.
    GuestsInTitle {
        song: Credited,
        filename: Option<String>,
    },
    /// Adverts and characters nobody can see.
    Junk {
        fields: Vec<Field>,
        filename: Option<String>,
    },
    /// Something like a website that could be an advert, or belong to the song.
    DoubtfulAdvert {
        names: Vec<String>,
        fields: Vec<Field>,
    },
    /// A name like "A x B", and the tags in case it is several artists. Titles and filenames wait for the answer.
    OneOrSeveral {
        name: String,
        split: Box<Tags>,
    },
    /// The filename stays until it is clear whether these names belong to the song.
    OnlyInFilename {
        names: Vec<String>,
        suggested: Vec<String>,
    },
    AlbumArtistDiffers,
    WrongFilename {
        expected: String,
    },
    Duplicate {
        of: PathBuf,
    },
    NoCover,
    MalformedCover,
    CoverDiffers {
        of: PathBuf,
    },
    /// Too small or not square.
    PoorCover {
        picture: Picture,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Standards {
    pub minimum_lossy_bitrate: u32,
    pub required: Vec<RequiredField>,
    pub guests_are_artists: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Rules {
    pub detection: Arc<Detection>,
    pub standards: Standards,
    pub artists_kept_whole: HashSet<String>,
    pub approved_filenames: HashSet<String>,
    pub approved_differences: HashSet<String>,
    pub approved_files: HashSet<(ApprovalKind, PathBuf)>,
}

impl Default for Standards {
    fn default() -> Self {
        Self {
            minimum_lossy_bitrate: 320,
            required: vec![
                RequiredField::Title,
                RequiredField::Artist,
                RequiredField::Album,
                RequiredField::TrackNumber,
            ],
            guests_are_artists: true,
        }
    }
}

impl Rules {
    pub fn approves(&self, kind: ApprovalKind, path: &Path) -> bool {
        self.approved_files.contains(&(kind, path.to_owned()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Song {
    artist: String,
    title: String,
}

impl Song {
    fn of(tags: &Tags) -> Option<Self> {
        let song = Self {
            artist: comparison_key(&tags.artists.join(" ")),
            title: comparison_key(&tags.title),
        };
        (!song.artist.is_empty() && !song.title.is_empty()).then_some(song)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Copy {
    artists: Vec<String>,
    title: String,
    album: String,
    extension: String,
}

impl Copy {
    /// Takes "A x B" for A and B, so that a song is found under both spellings.
    fn of(track: &Track, clean: &Tags, detection: &Detection) -> Option<Self> {
        let title = comparison_key(&clean.title);
        let mut artists: Vec<String> = detection
            .split_artists(&clean.artists, &HashSet::new())
            .iter()
            .map(|name| comparison_key(name))
            .collect();
        artists.sort_unstable();
        (!title.is_empty() && artists.iter().any(|name| !name.is_empty())).then(|| Self {
            artists,
            title,
            album: comparison_key(&clean.album),
            extension: extension(&track.path),
        })
    }
}

pub struct Checker<'a> {
    rules: &'a Rules,
    spellings: KnownSpellings<'a>,
    albums: HashMap<Song, HashSet<String>>,
    first_copies: HashMap<Copy, &'a Path>,
}

impl<'a> Checker<'a> {
    pub fn new(rules: &'a Rules, library: impl IntoIterator<Item = &'a Track>) -> Self {
        let library: Vec<&Track> = library.into_iter().collect();
        let mut checker = Self {
            rules,
            spellings: KnownSpellings::of(library.iter().copied()),
            albums: HashMap::new(),
            first_copies: HashMap::new(),
        };
        let songs: Vec<Option<(Song, Copy)>> = library
            .par_iter()
            .map(|track| {
                let tags = checker.cleaned(track);
                Some((Song::of(&tags)?, Copy::of(track, &tags, &rules.detection)?))
            })
            .collect();
        for (track, song) in library.into_iter().zip(songs) {
            let Some((song, copy)) = song else {
                continue;
            };
            let albums = checker.albums.entry(song).or_default();
            albums.insert(copy.album.clone());
            let first = checker.first_copies.entry(copy).or_insert(&track.path);
            if rules.approves(ApprovalKind::Duplicate, first) {
                *first = &track.path;
            }
        }
        checker
    }

    /// The tags once everything that can be cleaned is.
    fn cleaned(&self, track: &Track) -> Tags {
        let mut tags = self.with_split_artists(self.without_junk(track));
        if let Some(song) = self.guests(&track.path, &tags) {
            (tags.title, tags.album, tags.artists) = (song.title, song.album, song.artists);
        }
        tags
    }

    fn without_junk(&self, track: &Track) -> Tags {
        match self.rules.approves(ApprovalKind::Junk, &track.path) {
            true => track.tags.clone(),
            false => without_junk(&track.tags, &self.rules.detection.adverts),
        }
    }

    fn with_split_artists(&self, tags: Tags) -> Tags {
        let artists = self
            .rules
            .detection
            .split_certain(&tags.artists, &self.rules.artists_kept_whole);
        Tags { artists, ..tags }
    }

    fn guests(&self, path: &Path, tags: &Tags) -> Option<Credited> {
        if !self.rules.standards.guests_are_artists
            || self.rules.approves(ApprovalKind::Guests, path)
        {
            return None;
        }
        credited(tags, &self.names())
    }

    fn names(&self) -> Names<'_> {
        Names {
            detection: &self.rules.detection,
            kept_whole: &self.rules.artists_kept_whole,
            known: &self.spellings,
        }
    }

    /// Names are settled in a fixed order, so that no fix can hide a question or drop a name: missing fields, what could
    /// be an advert, names only the filename mentions, one artist or several, the title, and at last the album artist and the filename.
    pub fn check(&self, track: &Track) -> Vec<Issue> {
        let clean = self.cleaned(track);
        let mut issues = self.missing_fields(&track.tags);
        let is_complete = issues.is_empty();
        issues.extend(self.duplicate(track, &clean));
        issues.extend(self.low_bitrate(track));

        let filename = self.wrong_filename(track, &clean);
        let question = self
            .doubtful_advert(track)
            .or_else(|| self.only_in_filename(track, &clean, filename.as_deref()));
        let question = match question {
            None if is_complete => self.one_or_several(track),
            question => question,
        };
        if question.is_some() || !is_complete {
            issues.extend(question);
            issues.extend(self.junk(track, &mut None));
            return issues;
        }

        let is_settled = !clean.artists.iter().any(|name| self.is_undecided(name));
        let mut filename = filename.filter(|_| is_settled);
        let artists = self.unsplit_artists(&track.tags);
        let title = self.guests_in_title(track, &mut filename);
        if artists.is_none() && title.is_none() {
            issues.extend(self.album_artist(track));
        }
        issues.extend(artists);
        issues.extend(title);
        issues.extend(self.junk(track, &mut filename));
        issues.extend(filename.map(|expected| Issue::WrongFilename { expected }));
        issues
    }

    fn is_undecided(&self, name: &str) -> bool {
        self.rules
            .detection
            .could_be_several(name, &self.rules.artists_kept_whole)
    }

    fn doubtful_advert(&self, track: &Track) -> Option<Issue> {
        if self
            .rules
            .approves(ApprovalKind::DoubtfulAdvert, &track.path)
        {
            return None;
        }
        let adverts = &self.rules.detection.adverts;
        let clean = self.without_junk(track);
        let main = [
            (Field::TITLE, clean.title),
            (Field::ARTIST, joined(&clean.artists)),
            (Field::ALBUM, clean.album),
            (Field::ALBUM_ARTIST, joined(&clean.album_artists)),
            (Field::GENRE, joined(&clean.genres)),
        ]
        .map(|(field, text)| (field, adverts.doubtful_in_line(&text)));
        let others = track.tags.doubtful_adverts.iter();
        let others = others.map(|(field, names)| (Field::named(field), names.clone()));
        let (fields, names): (Vec<Field>, Vec<Vec<String>>) = main
            .into_iter()
            .chain(others)
            .filter(|(_, names)| !names.is_empty())
            .unzip();
        let mut names = names.concat();
        names.sort();
        names.dedup();
        (!names.is_empty()).then_some(Issue::DoubtfulAdvert { names, fields })
    }

    fn one_or_several(&self, track: &Track) -> Option<Issue> {
        let mut tags = self.with_split_artists(self.without_junk(track));
        let guests = self.guests(&track.path, &tags);
        if let Some(song) = guests.filter(|song| song.is_certain) {
            (tags.title, tags.album, tags.artists) = (song.title, song.album, song.artists);
        }
        let mut names = tags.artists.iter();
        let name = names.find(|name| self.is_undecided(name))?.clone();
        let split = |artists: &[String]| -> Vec<String> {
            self.rules
                .detection
                .split_one(artists, &name, &self.rules.artists_kept_whole)
                .iter()
                .map(|artist| self.spellings.respell_guest(artist))
                .collect()
        };
        tags.artists = split(&tags.artists);
        if tags.album_artists.contains(&name) {
            tags.album_artists = split(&tags.album_artists);
        }
        Some(Issue::OneOrSeveral {
            name,
            split: Box::new(tags),
        })
    }

    fn only_in_filename(
        &self,
        track: &Track,
        clean: &Tags,
        new_filename: Option<&str>,
    ) -> Option<Issue> {
        let is_approved = || {
            let kind = ApprovalKind::OnlyInFilename;
            self.rules.approves(kind, &track.path)
        };
        if new_filename.is_none() || track.tags.artists.is_empty() || is_approved() {
            return None;
        }
        let stem = track.path.file_stem()?.to_str()?;
        let tags = Tags {
            artists: [clean.artists.as_slice(), &track.tags.artists].concat(),
            ..clean.clone()
        };
        let names = only_in_filename(stem, &tags, &self.names());
        let mut suggested = self.with_split_artists(track.tags.clone()).artists;
        suggested.splice(1..1, names.iter().cloned());
        (!names.is_empty()).then_some(Issue::OnlyInFilename { names, suggested })
    }

    /// The first problem that changes the filename brings the new one along.
    fn guests_in_title(&self, track: &Track, filename: &mut Option<String>) -> Option<Issue> {
        let tags = self.with_split_artists(self.without_junk(track));
        self.guests(&track.path, &tags)
            .map(|song| Issue::GuestsInTitle {
                song,
                filename: filename.take(),
            })
    }

    fn junk(&self, track: &Track, filename: &mut Option<String>) -> Option<Issue> {
        let fields = changed_fields(&track.tags, &self.without_junk(track));
        (!fields.is_empty()).then(|| Issue::Junk {
            fields,
            filename: filename.take(),
        })
    }

    fn missing_fields(&self, tags: &Tags) -> Vec<Issue> {
        let is_missing = |field: &RequiredField| match field {
            RequiredField::Title => tags.title.is_empty(),
            RequiredField::Artist => tags.artists.is_empty(),
            RequiredField::Album => tags.album.is_empty(),
            RequiredField::TrackNumber => tags.track_number.is_none(),
        };
        self.rules
            .standards
            .required
            .iter()
            .copied()
            .filter(is_missing)
            .map(Issue::Missing)
            .collect()
    }

    fn duplicate(&self, track: &Track, clean: &Tags) -> Option<Issue> {
        let copy = self
            .first_copies
            .get(&Copy::of(track, clean, &self.rules.detection)?)?;
        let is_extra = *copy != track.path;
        (is_extra && !self.rules.approves(ApprovalKind::Duplicate, &track.path)).then(|| {
            Issue::Duplicate {
                of: copy.to_path_buf(),
            }
        })
    }

    fn low_bitrate(&self, track: &Track) -> Option<Issue> {
        if self.rules.approves(ApprovalKind::Bitrate, &track.path) {
            return None;
        }
        let (actual, minimum) = (
            track.audio.bitrate,
            self.rules.standards.minimum_lossy_bitrate,
        );
        (!is_lossless(&track.path) && actual > 0 && actual < minimum)
            .then_some(Issue::LowBitrate { actual, minimum })
    }

    fn unsplit_artists(&self, tags: &Tags) -> Option<Issue> {
        let suggested = self
            .rules
            .detection
            .split_certain(&tags.artists, &self.rules.artists_kept_whole);
        (suggested != tags.artists).then_some(Issue::ArtistsNotSplit { suggested })
    }

    fn album_artist(&self, track: &Track) -> Option<Issue> {
        let split = |names: &[String]| {
            self.rules
                .detection
                .split_artists(names, &self.rules.artists_kept_whole)
        };
        let artists = split(&track.tags.artists);
        let album_artists = split(&track.tags.album_artists);
        let differs = !artists.is_empty()
            && !album_artists.is_empty()
            && !album_artists
                .iter()
                .any(|name| artists.contains(name) || is_compilation(name));
        (differs && !self.rules.approves(ApprovalKind::AlbumArtist, &track.path))
            .then_some(Issue::AlbumArtistDiffers)
    }

    fn wrong_filename(&self, track: &Track, clean: &Tags) -> Option<String> {
        let actual = track.path.file_name()?.to_str()?;
        let is_name_of_its_own = || self.expected_filename(track).as_deref() != Some(actual);
        if self.rules.approved_filenames.contains(actual) && is_name_of_its_own() {
            return None;
        }
        let expected = self.filename_for(clean, clean, &track.path)?;
        let is_kept_copy = self.rules.approves(ApprovalKind::Duplicate, &track.path)
            && without_copy_number(actual) == expected;
        (actual != expected && !is_kept_copy).then_some(expected)
    }

    pub fn expected_filename(&self, track: &Track) -> Option<String> {
        self.filename_for(&track.tags, &self.cleaned(track), &track.path)
    }

    fn filename_for(&self, tags: &Tags, clean: &Tags, path: &Path) -> Option<String> {
        let Tags { title, album, .. } = tags;
        let artists = self
            .rules
            .detection
            .split_certain(&tags.artists, &self.rules.artists_kept_whole);
        let album_key = comparison_key(&clean.album);
        let appears_on_other_albums = Song::of(clean)
            .and_then(|song| self.albums.get(&song))
            .is_some_and(|albums| albums.iter().any(|other| *other != album_key));
        let stem = match appears_on_other_albums {
            true => file_stem_with_album(&artists, title, album),
            false => file_stem(&artists, title),
        }?;
        Some(format!("{stem}.{}", extension(path)))
    }
}

/// The main fields without adverts and invisible characters. A field that is nothing but an advert is left to the user.
pub(super) fn without_junk(tags: &Tags, adverts: &Adverts) -> Tags {
    with_clean_names(tags, |text| {
        let rest = adverts.cut_from_line(text, Certainty::Certain);
        rest.filter(|rest| !rest.is_empty())
            .unwrap_or_else(|| tidy(text))
    })
}

/// The main fields once the user says that everything doubtful is an advert.
pub(super) fn without_doubtful(tags: &Tags, adverts: &Adverts) -> Tags {
    with_clean_names(tags, |text| {
        let rest = adverts.cut_from_line(text, Certainty::Possible);
        rest.unwrap_or_else(|| tidy(text))
    })
}

fn with_clean_names(tags: &Tags, clean: impl Fn(&str) -> String) -> Tags {
    let clean_all = |names: &[String]| {
        let names = names.iter().map(|name| clean(name));
        names.filter(|name| !name.is_empty()).collect()
    };
    Tags {
        title: clean(&tags.title),
        artists: clean_all(&tags.artists),
        album: clean(&tags.album),
        album_artists: clean_all(&tags.album_artists),
        genres: clean_all(&tags.genres),
        ..tags.clone()
    }
}

pub(super) fn changed_fields(tags: &Tags, clean: &Tags) -> Vec<Field> {
    let main = clean_edit(tags, clean).fields.into_keys();
    let others = tags.adverts.iter().cloned().map(Field::named);
    let mut fields: Vec<Field> = main.chain(others).collect();
    fields.sort();
    fields.dedup();
    fields
}

/// What to write so that the main fields of a song become the clean ones.
pub(super) fn clean_edit(tags: &Tags, clean: &Tags) -> TagEdit {
    let fields = [
        (Field::TITLE, tags.title.clone(), clean.title.clone()),
        (Field::ARTIST, joined(&tags.artists), joined(&clean.artists)),
        (Field::ALBUM, tags.album.clone(), clean.album.clone()),
        (
            Field::ALBUM_ARTIST,
            joined(&tags.album_artists),
            joined(&clean.album_artists),
        ),
        (Field::GENRE, joined(&tags.genres), joined(&clean.genres)),
    ];
    let changed = fields.into_iter().filter(|(_, old, new)| old != new);
    TagEdit {
        fields: changed.map(|(field, _, new)| (field, new)).collect(),
        cover: None,
    }
}

pub(super) fn is_compilation(album_artist: &str) -> bool {
    ["various artists", "various"].contains(&album_artist.to_lowercase().as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::track::AudioProperties;

    fn track(path: &str, album: &str) -> Track {
        Track {
            path: path.into(),
            tags: Tags {
                title: "Paper Moon".into(),
                artists: vec!["Juno".into()],
                album: album.into(),
                track_number: Some(1),
                ..Tags::default()
            },
            audio: AudioProperties {
                bitrate: 320,
                ..Default::default()
            },
            ..Track::default()
        }
    }

    #[test]
    fn the_same_song_on_two_albums_needs_the_album_in_its_filename() {
        let library = [
            track("/m/Juno - Paper Moon.mp3", "Best Of"),
            track("/m/x.mp3", "Golden Songs"),
        ];
        let rules = Rules::default();
        let checker = Checker::new(&rules, &library);
        let expected = "Juno - Paper Moon (from Best Of).mp3".to_owned();
        assert_eq!(
            checker.check(&library[0]),
            [Issue::WrongFilename { expected }]
        );

        let alone = Checker::new(&rules, &library[..1]);
        assert!(alone.check(&library[0]).is_empty());
    }

    #[test]
    fn a_filename_that_already_lists_split_artists_is_not_reported_twice() {
        let mut joined = track("/m/Marina, The Diamonds - Paper Moon.mp3", "Best Of");
        joined.tags.artists = vec!["Marina & The Diamonds".into()];
        let rules = Rules::default();
        let issues = Checker::new(&rules, [&joined]).check(&joined);
        let [Issue::OneOrSeveral { name, split }] = issues.as_slice() else {
            panic!("{issues:?}");
        };
        assert_eq!(name, "Marina & The Diamonds");
        assert_eq!(split.artists, ["Marina", "The Diamonds"]);
    }

    #[test]
    fn the_title_and_the_filename_wait_for_missing_fields_and_answers() {
        let mut song = track("/m/A - B - Paper Moon (with D).mp3", "Best Of");
        song.tags.title = "Paper Moon (feat. E & F)".into();
        let rules = Rules::default();
        let mut check = |artists: &[&str]| {
            song.tags.artists = artists.iter().map(|&name| name.into()).collect();
            Checker::new(&rules, [&song]).check(&song)
        };
        assert_eq!(check(&[]), [Issue::Missing(RequiredField::Artist)]);
        let names = ["D", "B"].map(str::to_owned).to_vec();
        let suggested = ["A", "D", "B"].map(str::to_owned).to_vec();
        assert_eq!(check(&["A"]), [Issue::OnlyInFilename { names, suggested }]);
        let question = check(&["A", "D", "B"]);
        assert!(matches!(&question[..], [Issue::OneOrSeveral { name, .. }] if name == "E & F"));
    }

    #[test]
    fn duplicates_share_song_album_and_format() {
        let library = [track("/m/Juno - Paper Moon.mp3", "Best Of")];
        let rules = Rules::default();
        let checker = Checker::new(&rules, &library);
        let copy = checker.check(&track("/in/Juno - Paper Moon.mp3", "Best of!"));
        assert_eq!(
            copy,
            [Issue::Duplicate {
                of: "/m/Juno - Paper Moon.mp3".into()
            }]
        );
        assert!(
            checker
                .check(&track("/in/Juno - Paper Moon.flac", "Best Of"))
                .is_empty()
        );
    }

    #[test]
    fn approvals_silence_only_what_was_approved() {
        let mut mixed = track("/m/Juno - Paper Moon.mp3", "Best Of");
        mixed.tags.album_artists = vec!["Somebody Else".into()];
        mixed.audio.bitrate = 128;
        let mut rules = Rules::default();
        rules
            .approved_files
            .insert((ApprovalKind::AlbumArtist, mixed.path.clone()));
        let checker = Checker::new(&rules, [&mixed]);
        assert_eq!(
            checker.check(&mixed),
            [Issue::LowBitrate {
                actual: 128,
                minimum: 320
            }]
        );
    }
}
