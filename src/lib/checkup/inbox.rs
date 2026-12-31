use std::collections::HashSet;
use std::path::{Path, PathBuf};

use rayon::prelude::*;

use super::approvals::{Approval, ApprovalKind};
use super::checks::{
    Checker, Issue, RequiredField, Rules, clean_edit, without_doubtful, without_junk,
};
use super::detection::Detection;
use super::disagreements::KnownSpellings;
use super::fixes::credits;
use super::guests::{Names, credited};
use super::naming::artist_and_title;
use crate::domain::text::tidy;
use crate::domain::track::{Tags, Track};
use crate::files::{copy_name, name_of};
use crate::library::adverts::{Adverts, Certainty};
use crate::library::artwork::{Thumbnail, embeddable};
use crate::library::fields::{Field, Fields, split_list};
use crate::library::journal::PlannedChange;
use crate::library::scanner::{self, is_audio_file};
use crate::library::store::FileStamp;
use crate::library::store::checkup::InboxEdits;
use crate::library::tags::{self, CoverEdit, TagEdit};
use crate::library::territory::Territory;

const THUMBNAIL_SIZE: u32 = 128;

#[derive(Debug, Clone)]
pub struct Candidate {
    pub track: Track,
    pub edit: TagEdit,
    /// What the other fields become without the adverts in doubt.
    without_doubtful: Fields,
    pub cover: Option<Thumbnail>,
    pub readable: bool,
}

impl Candidate {
    pub fn stamp(&self) -> FileStamp {
        FileStamp::from(&self.track)
    }

    pub fn save_edit(&mut self, edit: TagEdit) {
        match &edit.cover {
            Some(CoverEdit::Replace(cover)) => {
                self.cover = Thumbnail::from_cover(cover, THUMBNAIL_SIZE);
            }
            Some(CoverEdit::Remove) => self.cover = None,
            None => {}
        }
        self.edit = edit;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Concern {
    Unreadable,
    Missing(Vec<RequiredField>),
    /// Something like a website, and what to write in case it is an advert.
    DoubtfulAdvert {
        names: Vec<String>,
        fields: Vec<Field>,
        edit: TagEdit,
    },
    /// A name like "A x B", and what to write in case it is several artists.
    OneOrSeveral {
        name: String,
        split: TagEdit,
    },
    OnlyInFilename {
        names: Vec<String>,
        suggested: Vec<String>,
    },
    /// A title like "Song (with B)", and what to write in case the names are guests.
    DoubtfulTitle {
        title: String,
        guests: Vec<String>,
        edit: TagEdit,
    },
    Duplicate(PathBuf),
    LowBitrate(u32),
    NoCover,
}

#[derive(Debug, Clone)]
pub struct Item {
    pub path: PathBuf,
    pub tags: Tags,
    pub has_cover: bool,
    pub concerns: Vec<Concern>,
    pub filename: String,
    edit: TagEdit,
}

impl Item {
    /// Everything written so far, with the change that was asked about.
    pub fn edit_when_agreed(&self) -> Option<TagEdit> {
        match self.concerns.first()? {
            Concern::OneOrSeveral { split: edit, .. }
            | Concern::DoubtfulTitle { edit, .. }
            | Concern::DoubtfulAdvert { edit, .. } => {
                Some(self.edit.clone().followed_by(edit.clone()))
            }
            _ => None,
        }
    }

    /// What to remember when everything stays as it is written.
    pub fn approval_when_declined(&self) -> Option<Approval> {
        match self.concerns.first()? {
            Concern::OneOrSeveral { name, .. } => Some(Approval {
                kind: ApprovalKind::ArtistKeptWhole,
                value: name.clone(),
            }),
            Concern::DoubtfulAdvert { .. } => {
                Some(Approval::of_file(ApprovalKind::DoubtfulAdvert, &self.path))
            }
            Concern::DoubtfulTitle { .. } => {
                Some(Approval::of_file(ApprovalKind::Guests, &self.path))
            }
            _ => None,
        }
    }

    pub fn only_in_filename(&self) -> Option<(&[String], &[String])> {
        self.concerns.iter().find_map(|concern| match concern {
            Concern::OnlyInFilename { names, suggested } => {
                Some((names.as_slice(), suggested.as_slice()))
            }
            _ => None,
        })
    }

    /// What saving the details answers. Someone who writes "A x B" into the artist field means one artist, because ";" separates several. Names that were
    /// already there say nothing.
    pub fn decided_by(
        &self,
        original: &Tags,
        edit: &TagEdit,
        detection: &Detection,
    ) -> Vec<Approval> {
        let artists_in = |edit: &TagEdit| {
            let artists = edit.fields.get(&Field::ARTIST);
            artists
                .map(|artists| split_list(artists))
                .unwrap_or_default()
        };
        let from_filename = artists_in(&suggested_edit(&self.path, &self.tags));
        let (_, suggested) = self.only_in_filename().unwrap_or_default();
        let shown = [
            &original.artists,
            &self.tags.artists,
            &from_filename,
            suggested,
        ]
        .concat();
        let names = artists_in(edit)
            .into_iter()
            .filter(|name| {
                detection.could_be_several(name, &HashSet::new()) && !shown.contains(name)
            })
            .map(|value| Approval {
                kind: ApprovalKind::ArtistKeptWhole,
                value,
            });
        let saw_filename = self
            .only_in_filename()
            .map(|_| Approval::of_file(ApprovalKind::OnlyInFilename, &self.path));
        names.chain(saw_filename).collect()
    }

    pub fn is_ready(&self) -> bool {
        self.concerns.is_empty()
    }

    pub fn approvals(&self) -> Vec<Approval> {
        let kind_of = |concern: &Concern| match concern {
            Concern::Unreadable
            | Concern::Missing(_)
            | Concern::DoubtfulAdvert { .. }
            | Concern::OneOrSeveral { .. }
            | Concern::OnlyInFilename { .. }
            | Concern::DoubtfulTitle { .. } => None,
            Concern::Duplicate(_) => Some(ApprovalKind::Duplicate),
            Concern::LowBitrate(_) => Some(ApprovalKind::Bitrate),
            Concern::NoCover => Some(ApprovalKind::NoCover),
        };
        self.concerns
            .iter()
            .filter_map(kind_of)
            .map(|kind| Approval::of_file(kind, &self.path))
            .collect()
    }
}

/// Songs that are in the library already are left out.
pub fn find_songs(paths: &[PathBuf], territory: &Territory) -> Vec<PathBuf> {
    let mut songs: Vec<PathBuf> = paths
        .iter()
        .flat_map(|path| territory.walk(path))
        .filter_map(Result::ok)
        .filter(|entry| !territory.is_music(entry.path()))
        .filter(|entry| entry.file_type().is_file() && is_audio_file(entry.path()))
        .map(walkdir::DirEntry::into_path)
        .collect();
    songs.sort();
    songs.dedup();
    songs
}

/// Edits made earlier only count for exactly the file they were made for.
pub fn read_candidates(paths: &[PathBuf], edits: &InboxEdits, adverts: &Adverts) -> Vec<Candidate> {
    paths
        .par_iter()
        .map(|path| {
            let mut candidate = read_candidate(path, adverts);
            let edit = edits.get(path);
            if let Some((_, edit)) = edit.filter(|(stamp, _)| *stamp == candidate.stamp()) {
                candidate.save_edit(edit.clone());
            }
            candidate
        })
        .collect()
}

fn read_candidate(path: &Path, adverts: &Adverts) -> Candidate {
    let stamp = scanner::stamp(path);
    let description = tags::read(path, adverts).ok();
    let readable = description.is_some();
    let description = description.unwrap_or_default();
    let cover = tags::read_embedded_cover(path).ok().flatten();
    let repaired = cover
        .as_ref()
        .filter(|cover| cover.is_malformed)
        .and_then(|cover| embeddable(cover.picture.clone()));
    let without_adverts = match description.tags.adverts.is_empty() {
        true => Fields::new(),
        false => adverts.cleaned_fields(path, Certainty::Certain),
    };
    let without_doubtful = match description.tags.doubtful_adverts.is_empty() {
        true => Fields::new(),
        false => adverts.cleaned_fields(path, Certainty::Possible),
    };
    Candidate {
        track: Track {
            path: path.to_owned(),
            tags: description.tags,
            audio: description.audio,
            file_size: stamp.map_or(0, |stamp| stamp.size),
            modified: stamp.map_or(0, |stamp| stamp.modified),
            ..Track::default()
        },
        edit: TagEdit {
            fields: without_adverts,
            cover: repaired.map(|picture| CoverEdit::Replace(picture.into())),
        },
        without_doubtful,
        cover: cover.and_then(|cover| Thumbnail::from_cover(&cover.picture, THUMBNAIL_SIZE)),
        readable,
    }
}

pub fn review<'a>(
    candidates: &[&Candidate],
    library: impl IntoIterator<Item = &'a Track>,
    rules: &Rules,
) -> Vec<Item> {
    let mut known: Vec<&Track> = library.into_iter().collect();
    let spellings = KnownSpellings::of(known.iter().copied());
    let prepared: Vec<(Track, TagEdit)> = candidates
        .iter()
        .map(|candidate| prepare(candidate, rules, &spellings))
        .collect();
    known.extend(prepared.iter().map(|(track, _)| track));
    let checker = Checker::new(rules, known);
    candidates
        .iter()
        .zip(&prepared)
        .map(|(candidate, (track, edit))| Item {
            path: track.path.clone(),
            tags: track.tags.clone(),
            has_cover: candidate.cover.is_some(),
            filename: checker
                .expected_filename(track)
                .unwrap_or_else(|| name_of(&track.path)),
            concerns: concerns(candidate, track, &checker, rules),
            edit: edit.clone(),
        })
        .collect()
}

fn prepare(candidate: &Candidate, rules: &Rules, spellings: &KnownSpellings) -> (Track, TagEdit) {
    let mut track = candidate.track.clone();
    candidate.edit.apply_to(&mut track.tags);
    let respelled = |names: &[String]| -> Vec<String> {
        names.iter().map(|name| spellings.respell(name)).collect()
    };
    let mut clean = without_junk(&track.tags, &rules.detection.adverts);
    clean.artists = respelled(
        &rules
            .detection
            .split_certain(&clean.artists, &rules.artists_kept_whole),
    );
    clean.album_artists = respelled(
        &rules
            .detection
            .split_certain(&clean.album_artists, &rules.artists_kept_whole),
    );
    let names = Names {
        detection: &rules.detection,
        kept_whole: &rules.artists_kept_whole,
        known: spellings,
    };
    let credited = credited(&clean, &names)
        .filter(|song| song.is_certain && rules.standards.guests_are_artists);
    if let Some(song) = credited {
        (clean.title, clean.album, clean.artists) = (song.title, song.album, song.artists);
    }
    let edit = candidate.edit.clone();
    let edit = edit.followed_by(clean_edit(&track.tags, &clean));
    track.tags = clean;
    (track, edit)
}

fn concerns(
    candidate: &Candidate,
    track: &Track,
    checker: &Checker,
    rules: &Rules,
) -> Vec<Concern> {
    if !candidate.readable {
        return vec![Concern::Unreadable];
    }
    let mut missing = Vec::new();
    let mut concerns = Vec::new();
    for issue in checker.check(track) {
        match issue {
            Issue::Missing(field) => missing.push(field),
            Issue::Duplicate { of } => concerns.push(Concern::Duplicate(of)),
            Issue::LowBitrate { actual, .. } => concerns.push(Concern::LowBitrate(actual)),
            Issue::DoubtfulAdvert { names, fields } => {
                let adverts = &rules.detection.adverts;
                let mut edit = clean_edit(&track.tags, &without_doubtful(&track.tags, adverts));
                let others = candidate.without_doubtful.clone();
                edit.fields.extend(others);
                edit.fields.retain(|field, _| fields.contains(field));
                concerns.insert(
                    0,
                    Concern::DoubtfulAdvert {
                        names,
                        fields,
                        edit,
                    },
                );
            }
            Issue::OnlyInFilename { names, suggested } => {
                concerns.insert(0, Concern::OnlyInFilename { names, suggested });
            }
            Issue::OneOrSeveral { name, split } => {
                let split = clean_edit(&track.tags, &split);
                concerns.insert(0, Concern::OneOrSeveral { name, split });
            }
            Issue::GuestsInTitle { song, .. } => {
                let mut guests = song.artists.clone();
                guests.retain(|name| !track.tags.artists.contains(name));
                let edit = credits(&track.tags, &song);
                let title = song.title;
                concerns.insert(
                    0,
                    Concern::DoubtfulTitle {
                        title,
                        guests,
                        edit,
                    },
                );
            }
            Issue::ArtistsNotSplit { .. }
            | Issue::AlbumArtistDiffers
            | Issue::Junk { .. }
            | Issue::WrongFilename { .. }
            | Issue::NoCover
            | Issue::MalformedCover
            | Issue::CoverDiffers { .. }
            | Issue::PoorCover { .. } => {}
        }
    }
    if candidate.cover.is_none() && !rules.approves(ApprovalKind::NoCover, &track.path) {
        concerns.push(Concern::NoCover);
    }
    if !missing.is_empty() {
        concerns.insert(0, Concern::Missing(missing));
    }
    concerns
}

/// What would happen to a song with a name like "Artist - Title".
pub fn try_out(name: &str, rules: &Rules) -> Option<Item> {
    let (artist, title) = artist_and_title(name).unwrap_or(("Someone", name));
    let mut candidate = Candidate {
        track: Track::default(),
        edit: TagEdit::default(),
        without_doubtful: Fields::new(),
        cover: None,
        readable: true,
    };
    candidate.track.tags.title = tidy(title);
    candidate.track.tags.artists = split_list(artist);
    let mut rules = rules.clone();
    rules.standards.required.clear();
    let without_cover = (ApprovalKind::NoCover, candidate.track.path.clone());
    rules.approved_files.insert(without_cover);
    review(&[&candidate], [], &rules).pop()
}

pub fn suggested_edit(path: &Path, tags: &Tags) -> TagEdit {
    let stem = tags::title_from_filename(path);
    let (artist, named_title) = match artist_and_title(&stem) {
        Some((artist, title)) => (Some(artist.trim()), title.trim()),
        None => (None, stem.trim()),
    };
    let mut edit = TagEdit::default();
    let mut title = tags.title.as_str();
    if title.is_empty() || (title == stem && tags.artists.is_empty()) {
        title = named_title;
        edit = edit.with(Field::TITLE, title);
    }
    if let Some(artist) = artist.filter(|_| tags.artists.is_empty()) {
        edit = edit.with(Field::ARTIST, artist);
    }
    if tags.album.is_empty() {
        edit = edit.with(Field::ALBUM, title);
    }
    if tags.track_number.is_none() {
        edit = edit.with(Field::TRACK, "1");
    }
    edit
}

pub fn plan(items: &[Item], library_folder: &Path) -> Vec<PlannedChange> {
    let mut taken = HashSet::new();
    items
        .iter()
        .filter(|item| item.is_ready())
        .map(|item| {
            let result = free_path(library_folder, &item.filename, &taken);
            taken.insert(result.clone());
            PlannedChange {
                original: item.path.clone(),
                result,
                edit: item.edit.clone(),
            }
        })
        .collect()
}

fn free_path(folder: &Path, filename: &str, taken: &HashSet<PathBuf>) -> PathBuf {
    let is_free = |path: &PathBuf| !taken.contains(path) && path.symlink_metadata().is_err();
    std::iter::once(folder.join(filename))
        .chain((2u32..).map(|copy| folder.join(copy_name(filename, copy))))
        .find(is_free)
        .unwrap_or_else(|| folder.join(filename))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::checkup::checks::Standards;
    use crate::domain::track::AudioProperties;
    use crate::domain::words::{Handling, Role, Word, Words};

    fn candidate(path: &str, title: &str, artist: &str, album: &str) -> Candidate {
        let list = |value: &str| {
            if value.is_empty() {
                Vec::new()
            } else {
                vec![value.to_owned()]
            }
        };
        Candidate {
            track: Track {
                path: path.into(),
                tags: Tags {
                    title: title.into(),
                    artists: list(artist),
                    album: album.into(),
                    track_number: Some(1),
                    ..Tags::default()
                },
                audio: AudioProperties {
                    bitrate: 320,
                    ..AudioProperties::default()
                },
                ..Track::default()
            },
            edit: TagEdit::default(),
            without_doubtful: Fields::new(),
            cover: Some(Thumbnail {
                size: 1,
                rgb: vec![0; 3],
            }),
            readable: true,
        }
    }

    #[test]
    fn a_good_song_needs_no_decision_and_is_cleaned_up_automatically() {
        let songs = [candidate("/in/x.mp3", "Song (ft. C)", "A feat. B", "Album")];
        let items = review(&songs.each_ref(), [], &Rules::default());
        assert!(items[0].is_ready());
        let planned = plan(&items, Path::new("/library"));
        assert_eq!(planned[0].result, Path::new("/library/A, B, C - Song.mp3"));
        assert_eq!(planned[0].edit.fields[&Field::TITLE], "Song");
        assert_eq!(planned[0].edit.fields[&Field::ARTIST], "A; B; C");
    }

    #[test]
    fn missing_tags_are_suggested_from_the_filename_and_must_be_filled() {
        let path = Path::new("/in/Someone - Great Song.mp3");
        let mut song = candidate(
            "/in/Someone - Great Song.mp3",
            "Someone - Great Song",
            "",
            "",
        );
        song.track.tags.track_number = None;
        let edit = suggested_edit(path, &song.track.tags);
        assert_eq!(edit.fields[&Field::TITLE], "Great Song");
        assert_eq!(edit.fields[&Field::ARTIST], "Someone");

        let mut songs = [song];
        assert!(!review(&songs.each_ref(), [], &Rules::default())[0].is_ready());
        songs[0].save_edit(edit);
        let items = review(&songs.each_ref(), [], &Rules::default());
        assert!(items[0].is_ready());
        assert_eq!(items[0].filename, "Someone - Great Song.mp3");
    }

    #[test]
    fn an_artist_only_the_filename_names_is_asked_about_once() {
        let songs = [candidate("/in/A x B - Song.mp3", "Song", "A", "Album")];
        let items = review(&songs.each_ref(), [], &Rules::default());
        let asked = Concern::OnlyInFilename {
            names: vec!["B".into()],
            suggested: vec!["A".into(), "B".into()],
        };
        assert_eq!(items[0].concerns, [asked]);

        let answers = items[0].decided_by(
            &songs[0].track.tags,
            &TagEdit::default(),
            &Detection::default(),
        );
        let untouched = TagEdit::default().with(Field::ARTIST, "A; B");
        assert_eq!(
            items[0].decided_by(&songs[0].track.tags, &untouched, &Detection::default()),
            answers
        );
        let written = TagEdit::default().with(Field::ARTIST, "A; Timi x ypz");
        assert_eq!(
            items[0]
                .decided_by(&songs[0].track.tags, &written, &Detection::default())
                .len(),
            2
        );
        let rules = Rules::new(Standards::default(), Arc::default(), answers);
        let items = review(&songs.each_ref(), [], &rules);
        assert!(items[0].is_ready());
        assert_eq!(items[0].filename, "A - Song.mp3");
    }

    #[test]
    fn a_name_that_could_be_one_artist_is_asked_about_until_it_is_answered() {
        let library = [
            candidate("/m/a.mp3", "a", "Timi", "a").track,
            candidate("/m/b.mp3", "b", "ypz", "b").track,
        ];
        let mut songs = [
            candidate("/in/Timi x ypz - in.mp3", "in", "Timi x ypz", "in"),
            candidate("/in/Timi - in (ft. ypz).mp3", "in (ft. ypz)", "Timi", "in"),
        ];
        songs[0].track.tags.album_artists = vec!["Timi x ypz".into()];
        let is_duplicate = |item: &Item| matches!(item.concerns[..], [Concern::Duplicate(_)]);

        let asked = review(&songs.each_ref(), &library, &Rules::default());
        assert!(!asked[0].is_ready());
        let split = asked[0].edit_when_agreed().unwrap();

        let whole = Approval {
            kind: ApprovalKind::ArtistKeptWhole,
            value: "Timi x ypz".into(),
        };
        let rules = Rules::new(Standards::default(), Arc::default(), [whole]);
        let one = review(&songs.each_ref(), &library, &rules);
        assert!(one[0].is_ready() && is_duplicate(&one[1]));
        assert_eq!(one[0].filename, "Timi x ypz - in.mp3");

        songs[0].save_edit(split);
        let several = review(&songs.each_ref(), &library, &Rules::default());
        assert!(several[0].is_ready() && is_duplicate(&several[1]));
        assert_eq!(several[0].tags.album_artists, ["Timi", "ypz"]);
        assert_eq!(several[0].filename, "Timi, ypz - in.mp3");
    }

    #[test]
    fn websites_stay_until_someone_calls_them_adverts() {
        let mut songs = [candidate("/in/x.mp3", "Song [www.new.com]", "A", "Album")];
        let items = review(&songs.each_ref(), [], &Rules::default());
        assert!(
            matches!(&items[0].concerns[..], [Concern::DoubtfulAdvert { names, .. }] if names == &["new.com"])
        );
        assert_eq!(items[0].tags.title, "Song [www.new.com]");

        let kept = items[0].approval_when_declined().unwrap();
        let rules = Rules::new(Standards::default(), Arc::default(), [kept]);
        assert!(review(&songs.each_ref(), [], &rules)[0].is_ready());

        songs[0].save_edit(items[0].edit_when_agreed().unwrap());
        let items = review(&songs.each_ref(), [], &Rules::default());
        assert!(items[0].is_ready());
        assert_eq!(items[0].filename, "A - Song.mp3");
    }

    #[test]
    fn duplicates_wait_for_a_decision_and_never_share_a_filename() {
        let songs = [
            candidate("/in/a.mp3", "Song", "A", "Album"),
            candidate("/in/b.mp3", "Song", "A", "Album"),
        ];
        let items = review(&songs.each_ref(), [], &Rules::default());
        assert_eq!((items[0].is_ready(), items[1].is_ready()), (true, false));
        assert_eq!(items[1].concerns, [Concern::Duplicate("/in/a.mp3".into())]);

        let rules = Rules::new(Standards::default(), Arc::default(), items[1].approvals());
        let planned = plan(
            &review(&songs.each_ref(), [], &rules),
            Path::new("/library"),
        );
        assert_eq!(planned[1].result, Path::new("/library/A - Song (2).mp3"));

        let mut library = songs.map(|song| song.track);
        for (track, change) in library.iter_mut().zip(&planned) {
            track.path.clone_from(&change.result);
        }
        library.sort_by(|a, b| a.path.cmp(&b.path));
        let kept = Approval::of_file(ApprovalKind::Duplicate, &planned[1].result);
        let rules = Rules::new(Standards::default(), Arc::default(), [kept]);
        let checker = Checker::new(&rules, &library);
        assert!(library.iter().all(|track| checker.check(track).is_empty()));
    }

    #[test]
    fn own_words_are_followed_and_asked_about() {
        let mut words = Words::default();
        let own = words.add(Role::Guest, "(with// ...)").unwrap();
        let outcome = |words: &Words, name: &str| {
            let rules = Rules::new(Standards::default(), Arc::new(Detection::new(words)), []);
            let item = try_out(name, &rules).unwrap();
            let written = format!("{} - {}", item.tags.artists.join("; "), item.tags.title);
            (written, item)
        };

        let (written, item) = outcome(&words, "A - Song (with// B)");
        assert_eq!(written, "A - Song (with// B)");
        assert!(
            matches!(&item.concerns[..], [Concern::DoubtfulTitle { guests, .. }] if guests == &["B"])
        );
        assert!(item.edit_when_agreed().is_some());

        words.handle(Word {
            handling: Handling::Automatic,
            ..own
        });
        let (written, item) = outcome(&words, "A - Song [With// B]");
        assert_eq!((written.as_str(), item.is_ready()), ("A; B - Song", true));

        for word in Words::default().all(Role::Between) {
            words.handle(Word {
                handling: Handling::Off,
                ..word
            });
        }
        assert!(outcome(&words, "A x B, C and D - Song").1.is_ready());
        words.add(Role::Between, "·").unwrap();
        let (_, item) = outcome(&words, "A · B & C - Song");
        let split = item.edit_when_agreed().unwrap();
        assert_eq!(split.fields[&Field::ARTIST], "A; B & C");

        let shouting = words.add(Role::Advert, "(Out Now)").unwrap();
        assert_eq!(outcome(&words, "A - Song [out now]").0, "A - Song");
        words.forget(&shouting);
        assert_eq!(
            outcome(&words, "A - Song [out now]").0,
            "A - Song [out now]"
        );
    }
}
