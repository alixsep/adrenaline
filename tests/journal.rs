use std::fs;
use std::path::{Path, PathBuf};

use adrenaline::checkup::inbox::read_candidates;
use adrenaline::domain::track::Track;
use adrenaline::library::adverts::Adverts;
use adrenaline::library::artwork::embeddable;
use adrenaline::library::fields::Field;
use adrenaline::library::journal::{Journal, PlannedChange, Retention};
use adrenaline::library::scanner;
use adrenaline::library::store::Store;
use adrenaline::library::tags::{self, CoverEdit, TagEdit};
use adrenaline::settings::Settings;

struct Workspace {
    folder: tempfile::TempDir,
    store: Store,
}

impl Workspace {
    fn new() -> Self {
        Self {
            folder: tempfile::tempdir().unwrap(),
            store: Store::in_memory().unwrap(),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    fn song(&self, name: &str) -> PathBuf {
        let samples: Vec<u8> = (0..16_000u32).map(|n| (n % 251) as u8).collect();
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + samples.len() as u32).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x40\x1f\x00\x00\x80\x3e\x00\x00\x02\x00\x10\x00data");
        wav.extend((samples.len() as u32).to_le_bytes());
        wav.extend(samples);
        fs::write(self.path(name), wav).unwrap();
        self.path(name)
    }

    fn journal(&mut self) -> Journal<'_> {
        let backups = self.path("backups");
        Journal::new(&mut self.store, backups)
    }
}

fn retitle(original: &Path, result: &Path) -> PlannedChange {
    PlannedChange {
        original: original.into(),
        result: result.into(),
        edit: TagEdit::default().with(Field::ARTIST, "One; Two"),
    }
}

fn leftovers(folder: &Path) -> usize {
    fs::read_dir(folder)
        .unwrap()
        .filter(|entry| {
            entry
                .as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".adrenaline")
        })
        .count()
}

#[test]
fn an_edited_and_renamed_song_can_be_restored_exactly() {
    let mut workspace = Workspace::new();
    let (original, result) = (
        workspace.song("in.wav"),
        workspace.path("library/One, Two.wav"),
    );
    let before = fs::read(&original).unwrap();
    let track = Track {
        path: original.clone(),
        ..Track::default()
    };
    workspace.store.apply_scan(&[track], &[]).unwrap();
    workspace.store.set_rating(&[&original], 4).unwrap();

    let outcome = workspace
        .journal()
        .apply("test", &[retitle(&original, &result)], |_| {})
        .unwrap();
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert!(!original.exists());
    assert_eq!(
        tags::read(&result, &Adverts::default())
            .unwrap()
            .tags
            .artists,
        ["One", "Two"]
    );
    let moved = workspace.store.tracks().unwrap().remove(0);
    assert_eq!((moved.path, moved.statistics.rating), (result.clone(), 4));

    let undone = workspace.journal().undo(outcome.batch.unwrap()).unwrap();
    assert!(undone.failed.is_empty(), "{:?}", undone.failed);
    assert!(!result.exists());
    assert_eq!(fs::read(&original).unwrap(), before);
    assert_eq!(workspace.store.tracks().unwrap()[0].statistics.rating, 4);
    assert!(workspace.store.batches().unwrap().is_empty());
}

#[test]
fn details_filled_in_for_a_new_song_wait_for_exactly_that_file() {
    let workspace = Workspace::new();
    let song = workspace.song("new.wav");
    let stamp = scanner::stamp(&song).unwrap();
    let edit = TagEdit::default().with(Field::TITLE, "Filled in");
    workspace
        .store
        .save_inbox_edit(&song, stamp, &edit)
        .unwrap();
    let edits = workspace.store.inbox_edits().unwrap();
    let read =
        || read_candidates(std::slice::from_ref(&song), &edits, &Adverts::default()).remove(0);
    assert_eq!(read().edit, edit);

    fs::write(&song, b"another download").unwrap();
    assert_eq!(read().edit, TagEdit::default());
}

#[test]
fn an_existing_file_is_never_overwritten() {
    let mut workspace = Workspace::new();
    let (original, occupied) = (workspace.song("in.wav"), workspace.path("taken.wav"));
    fs::write(&occupied, b"precious").unwrap();
    let outcome = workspace
        .journal()
        .apply("test", &[retitle(&original, &occupied)], |_| {})
        .unwrap();
    assert_eq!((outcome.changed.len(), outcome.failed.len()), (0, 1));
    assert!(original.exists());
    assert_eq!(fs::read(&occupied).unwrap(), b"precious");
    assert_eq!(leftovers(workspace.folder.path()), 0);
}

#[test]
fn undo_leaves_songs_edited_afterwards_alone_and_keeps_their_backup() {
    let mut workspace = Workspace::new();
    let song = workspace.song("song.wav");
    let batch = workspace
        .journal()
        .apply("test", &[retitle(&song, &song)], |_| {})
        .unwrap()
        .batch
        .unwrap();
    let later = TagEdit::default().with(Field::TITLE, "Edited elsewhere");
    tags::write(&song, &later).unwrap();

    let undone = workspace.journal().undo(batch).unwrap();
    assert_eq!(undone.failed.len(), 1);
    assert_eq!(
        tags::read(&song, &Adverts::default()).unwrap().tags.title,
        "Edited elsewhere"
    );
    assert_eq!(workspace.store.changes(batch).unwrap().len(), 1);
}

#[test]
fn one_unreadable_song_does_not_stop_the_others() {
    let mut workspace = Workspace::new();
    let (good, broken) = (workspace.song("good.wav"), workspace.path("broken.mp3"));
    fs::write(&broken, b"not audio").unwrap();
    let changes = [
        retitle(&broken, &workspace.path("b.mp3")),
        retitle(&good, &workspace.path("g.wav")),
    ];
    let outcome = workspace.journal().apply("test", &changes, |_| {}).unwrap();
    assert_eq!((outcome.changed.len(), outcome.failed.len()), (1, 1));
    assert!(broken.exists());
    assert_eq!(leftovers(workspace.folder.path()), 0);
}

#[test]
fn every_detail_and_the_cover_can_be_set_and_cleared() {
    let mut workspace = Workspace::new();
    let song = workspace.song("song.wav");
    let mut picture = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(4, 4)
        .write_to(&mut picture, image::ImageFormat::Png)
        .unwrap();
    let picture = embeddable(picture.into_inner()).unwrap();
    let mut filled = TagEdit::default()
        .with(Field::TITLE, "Title")
        .with(Field::ARTIST, "One; Two")
        .with(Field::ALBUM, "Album")
        .with(Field::ALBUM_ARTIST, "One")
        .with(Field::GENRE, "Rock; Pop")
        .with(Field::DATE, "2015-06-15")
        .with(Field::TRACK, "3/12")
        .with(Field::DISC, "2")
        .with(Field::COMMENT, "First line\nSecond line");
    let mut cleared = TagEdit {
        fields: filled
            .fields
            .keys()
            .map(|field| (field.clone(), String::new()))
            .collect(),
        cover: Some(CoverEdit::Remove),
    };
    cleared.fields.remove(&Field::TITLE);
    filled.cover = Some(CoverEdit::Replace(picture.clone().into()));
    for (edit, cover) in [(filled, Some(picture)), (cleared, None)] {
        let mut expected = tags::read(&song, &Adverts::default()).unwrap().tags;
        edit.apply_to(&mut expected);
        let comment = edit.fields[&Field::COMMENT].clone();
        let change = PlannedChange {
            original: song.clone(),
            result: song.clone(),
            edit,
        };
        let outcome = workspace
            .journal()
            .apply("test", &[change], |_| {})
            .unwrap();
        assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
        assert_eq!(
            tags::read(&song, &Adverts::default()).unwrap().tags,
            expected
        );
        let kept = tags::read_fields(&song).unwrap().remove(&Field::COMMENT);
        assert_eq!(kept.unwrap_or_default(), comment);
        assert_eq!(tags::read_cover(&song), cover);
    }
}

#[test]
fn an_earlier_change_waits_until_the_later_one_is_undone() {
    let mut workspace = Workspace::new();
    let first = workspace.song("1.wav");
    let (second, third) = (workspace.path("2.wav"), workspace.path("3.wav"));
    let mut rename = |from: &Path, to: &Path| {
        let outcome = workspace
            .journal()
            .apply("test", &[retitle(from, to)], |_| {});
        outcome.unwrap().batch.unwrap()
    };
    let earlier = rename(&first, &second);
    let later = rename(&second, &third);

    assert_eq!(workspace.journal().undo(earlier).unwrap().failed.len(), 1);
    assert!(third.exists() && !first.exists());
    for batch in [later, earlier] {
        assert!(workspace.journal().undo(batch).unwrap().failed.is_empty());
    }
    assert!(first.exists() && !second.exists() && !third.exists());
}

#[test]
fn a_restored_library_keeps_its_hands_off_newer_backups() {
    let mut workspace = Workspace::new();
    let song = workspace.song("song.wav");
    let before = fs::read(&song).unwrap();
    let change = [retitle(&song, &song)];
    let batch = workspace.journal().apply("test", &change, |_| {}).unwrap();

    let other = workspace.song("other.wav");
    let mut restored = Store::in_memory().unwrap();
    let outcome = Journal::new(&mut restored, workspace.path("backups"))
        .apply("test", &[retitle(&other, &other)], |_| {})
        .unwrap();
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);

    workspace.journal().undo(batch.batch.unwrap()).unwrap();
    assert_eq!(fs::read(&song).unwrap(), before);
}

#[cfg(unix)]
#[test]
fn a_song_that_cannot_be_moved_stays_as_it_was() {
    use std::os::unix::fs::PermissionsExt;

    let mut workspace = Workspace::new();
    let inbox = workspace.path("inbox");
    fs::create_dir(&inbox).unwrap();
    let song = workspace.song("inbox/song.wav");
    let before = fs::read(&song).unwrap();
    let allow = |mode| fs::set_permissions(&inbox, fs::Permissions::from_mode(mode)).unwrap();
    allow(0o555);
    let moved = workspace.path("library/song.wav");
    let change = [retitle(&song, &moved)];
    let outcome = workspace.journal().apply("test", &change, |_| {}).unwrap();
    allow(0o755);
    assert_eq!((outcome.failed.len(), outcome.batch), (1, None));
    assert_eq!(fs::read(&song).unwrap(), before);
    assert!(!moved.exists());
}

#[test]
fn a_name_can_change_only_its_capitals() {
    let mut workspace = Workspace::new();
    let (small, large) = (workspace.song("song.wav"), workspace.path("SONG.wav"));
    let before = fs::read(&small).unwrap();
    let names = |workspace: &Workspace| -> Vec<_> {
        let entries = fs::read_dir(workspace.folder.path()).unwrap();
        let files = entries.map(|entry| entry.unwrap().file_name());
        files.filter(|name| name != "backups").collect()
    };
    let change = [retitle(&small, &large)];
    let batch = workspace.journal().apply("test", &change, |_| {}).unwrap();
    assert!(batch.failed.is_empty(), "{:?}", batch.failed);
    assert_eq!(names(&workspace), ["SONG.wav"]);

    let undone = workspace.journal().undo(batch.batch.unwrap()).unwrap();
    assert!(undone.failed.is_empty(), "{:?}", undone.failed);
    assert_eq!(names(&workspace), ["song.wav"]);
    assert_eq!(fs::read(&small).unwrap(), before);
}

#[test]
fn a_deleted_song_comes_back_with_its_rating_and_date() {
    let mut workspace = Workspace::new();
    let song = workspace.song("song.wav");
    let before = fs::read(&song).unwrap();
    let track = Track {
        path: song.clone(),
        added: 1_000,
        ..Track::default()
    };
    workspace.store.apply_scan(&[track], &[]).unwrap();
    workspace.store.set_rating(&[&song], 5).unwrap();

    let deleted = workspace
        .journal()
        .delete("test", std::slice::from_ref(&song), |_| {})
        .unwrap();
    assert!(deleted.failed.is_empty(), "{:?}", deleted.failed);
    assert!(!song.exists());
    assert!(workspace.store.tracks().unwrap().is_empty());

    let batch = deleted.batch.unwrap();
    fs::write(&song, b"another song").unwrap();
    assert_eq!(workspace.journal().undo(batch).unwrap().failed.len(), 1);
    assert_eq!(fs::read(&song).unwrap(), b"another song");

    fs::remove_file(&song).unwrap();
    let undone = workspace.journal().undo(batch).unwrap();
    assert!(undone.failed.is_empty(), "{:?}", undone.failed);
    assert_eq!(fs::read(&song).unwrap(), before);
    let track = workspace.store.tracks().unwrap().remove(0);
    assert_eq!((track.added, track.statistics.rating), (1_000, 5));
}

#[test]
fn originals_make_room_from_the_oldest_and_the_newest_always_stays() {
    let mut workspace = Workspace::new();
    let batches: Vec<i64> = ["1.wav", "2.wav", "3.wav"]
        .map(|name| {
            let song = workspace.song(name);
            let change = [retitle(&song, &song)];
            let outcome = workspace.journal().apply("test", &change, |_| {}).unwrap();
            outcome.batch.unwrap()
        })
        .into();
    let mut keep = |retention: Retention| {
        workspace.journal().keep_within(retention).unwrap();
        let kept = workspace.store.batches().unwrap();
        kept.iter().map(|batch| batch.id).collect::<Vec<_>>()
    };
    let without_limits = Settings {
        undo_days: 0,
        undo_gigabytes: 0,
        ..Settings::default()
    };
    let up_to = |bytes| Retention {
        days: Some(30),
        bytes: Some(bytes),
    };
    assert_eq!(keep(without_limits.retention()).len(), 3);
    assert_eq!(keep(up_to(u64::MAX)).len(), 3);
    assert_eq!(keep(up_to(40_000)), [batches[2], batches[1]]);
    assert_eq!(keep(up_to(0)), [batches[2]]);
    let folders = fs::read_dir(workspace.path("backups")).unwrap();
    assert_eq!(folders.count(), 1);
}
