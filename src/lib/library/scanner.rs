use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, io};

use rayon::prelude::*;

use super::adverts::Adverts;
use super::names::MusicFolder;
use super::store::{FileStamp, Store};
use super::tags::{self, AudioDescription};
use super::territory::Territory;
use crate::clock::seconds_now;
use crate::domain::track::Track;
use crate::files::name_of;

pub const AUDIO_EXTENSIONS: [&str; 10] = [
    "mp3", "flac", "m4a", "mp4", "aac", "ogg", "opus", "wav", "aif", "aiff",
];

const HIDDEN_PREFIXES: [&str; 2] = ["._", ".adrenaline-"];

pub type FileStamps = HashMap<PathBuf, FileStamp>;

#[derive(Debug, Default)]
pub struct ScanReport {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
}

#[derive(Debug, Default)]
struct Discovery {
    files: FileStamps,
    unavailable: Vec<PathBuf>,
}

/// What the library knows is read first, so that a song renamed meanwhile is not taken for a lost one.
pub fn scan(store: &mut Store) -> super::store::Result<ScanReport> {
    let known = store.file_stamps()?;
    let territory = store.territory()?;
    let discovery = discover(&store.music_folders()?, &territory, &known);
    let is_unavailable = |path: &PathBuf| {
        let mut unavailable = discovery.unavailable.iter();
        unavailable.any(|folder| path.starts_with(folder))
    };
    let missing: Vec<PathBuf> = known
        .keys()
        .filter(|path| !discovery.files.contains_key(*path))
        .filter(|path| !is_unavailable(path) || !territory.is_music(path))
        .cloned()
        .collect();
    let mut outdated: Vec<(&PathBuf, &FileStamp)> = discovery
        .files
        .iter()
        .filter(|(path, stamp)| known.get(*path) != Some(stamp))
        .collect();
    outdated.sort_by_key(|(path, _)| *path);
    let now = seconds_now();
    let adverts = Adverts::new(&store.words()?);
    let read = |(path, stamp): &(&PathBuf, &FileStamp)| {
        let added = if known.is_empty() {
            stamp.modified
        } else {
            now
        };
        read_track(path, **stamp, added, &adverts)
    };
    let changed: Vec<Track> = outdated.par_iter().filter_map(read).collect();
    let updated = changed
        .iter()
        .filter(|track| known.contains_key(&track.path));
    let updated = updated.count();
    store.apply_scan(&changed, &missing)?;
    Ok(ScanReport {
        added: changed.len() - updated,
        updated,
        removed: missing.len(),
    })
}

pub fn is_audio_file(path: &Path) -> bool {
    let name = name_of(path);
    let is_hidden = HIDDEN_PREFIXES
        .iter()
        .any(|prefix| name.starts_with(prefix));
    !is_hidden && has_audio_extension(path)
}

pub fn stamp(path: &Path) -> Option<FileStamp> {
    let metadata = path.metadata().ok()?;
    Some(file_stamp(metadata.len(), metadata.modified()))
}

fn file_stamp(size: u64, modified: io::Result<SystemTime>) -> FileStamp {
    FileStamp {
        size,
        modified: modified.map(seconds_since_epoch).unwrap_or_default(),
    }
}

fn has_audio_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            AUDIO_EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

fn discover(folders: &[MusicFolder], territory: &Territory, known: &FileStamps) -> Discovery {
    let mut discovery = Discovery::default();
    for MusicFolder {
        place: folder,
        is_located,
        ..
    } in folders
    {
        if !is_located {
            discovery.unavailable.push(folder.clone());
            continue;
        }
        for entry in territory.walk(folder) {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    let unavailable = error.path().unwrap_or(folder).to_owned();
                    discovery.unavailable.push(unavailable);
                    continue;
                }
            };
            if !entry.file_type().is_file() || !is_audio_file(entry.path()) {
                continue;
            }
            match entry.metadata() {
                Ok(metadata) => {
                    let stamp = file_stamp(metadata.len(), metadata.modified());
                    discovery.files.insert(entry.into_path(), stamp);
                }
                Err(_) => discovery.unavailable.push(entry.into_path()),
            }
        }
        let is_inside = |path: &PathBuf| path.starts_with(folder);
        if known.keys().any(is_inside) && !discovery.files.keys().any(is_inside) {
            discovery.unavailable.push(folder.clone());
        }
    }
    discovery
}

/// Gives nothing when the drive fails, so that what is known about the song stays.
fn read_track(path: &Path, stamp: FileStamp, added: i64, adverts: &Adverts) -> Option<Track> {
    let description = match tags::read(path, adverts) {
        Ok(description) => description,
        Err(_) => {
            fs::read(path).ok()?;
            let mut damaged = AudioDescription::default();
            damaged.tags.title = tags::title_from_filename(path);
            damaged
        }
    };
    Some(Track {
        path: path.to_owned(),
        tags: description.tags,
        audio: description.audio,
        replay_gain: description.replay_gain,
        file_size: stamp.size,
        modified: stamp.modified,
        added,
        ..Track::default()
    })
}

fn seconds_since_epoch(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn silent_wav() -> Vec<u8> {
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF\x2c\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00");
        wav.extend_from_slice(&8_000u32.to_le_bytes());
        wav.extend_from_slice(&16_000u32.to_le_bytes());
        wav.extend_from_slice(b"\x02\x00\x10\x00data\x08\x00\x00\x00");
        wav.extend_from_slice(&[0; 8]);
        wav
    }

    fn rescan(store: &mut Store) -> (usize, usize, usize) {
        let report = scan(store).unwrap();
        (report.added, report.updated, report.removed)
    }

    #[test]
    fn scans_are_incremental_and_survive_an_unmounted_folder() {
        let root = tempfile::tempdir().unwrap();
        let music = root.path().join("music");
        fs::create_dir(&music).unwrap();
        fs::write(music.join("one.wav"), silent_wav()).unwrap();
        fs::write(music.join("broken.mp3"), b"not audio").unwrap();
        fs::write(music.join("notes.txt"), b"ignored").unwrap();

        let mut store = Store::in_memory().unwrap();
        store.add_folder(&music).unwrap();
        assert_eq!(rescan(&mut store), (2, 0, 0));
        assert_eq!(rescan(&mut store), (0, 0, 0));

        let unmounted = root.path().join("unmounted");
        fs::rename(&music, &unmounted).unwrap();
        assert_eq!(rescan(&mut store), (0, 0, 0));
        assert_eq!(store.tracks().unwrap().len(), 2);

        fs::create_dir(&music).unwrap();
        assert_eq!(rescan(&mut store), (0, 0, 0));
        fs::remove_dir(&music).unwrap();

        fs::rename(&unmounted, &music).unwrap();
        fs::write(music.join("broken.mp3"), b"still not audio").unwrap();
        fs::remove_file(music.join("one.wav")).unwrap();
        assert_eq!(rescan(&mut store), (0, 1, 1));
    }
}
