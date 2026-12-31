use std::fs;
use std::io::ErrorKind;
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use rayon::ThreadPoolBuilder;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::domain::track::Track;
use crate::files::Staged;
use crate::files::copy_name;
use crate::library::tags::{self, WriteError};

const CONVERTER: &str = "ffmpeg";
#[cfg(windows)]
const NO_CONSOLE: u32 = windows::Win32::System::Threading::CREATE_NO_WINDOW.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Format {
    Original,
    Mp3,
    Aac,
    Opus,
    Flac,
}

impl Format {
    fn encoder(self) -> &'static str {
        match self {
            Self::Original => "copy",
            Self::Mp3 => "libmp3lame",
            Self::Aac => "aac",
            Self::Opus => "libopus",
            Self::Flac => "flac",
        }
    }

    fn extension(self, original: &Path) -> String {
        match self {
            Self::Original => original
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            Self::Mp3 => "mp3".into(),
            Self::Aac => "m4a".into(),
            Self::Opus => "opus".into(),
            Self::Flac => "flac".into(),
        }
    }

    pub fn has_quality(self) -> bool {
        matches!(self, Self::Mp3 | Self::Aac | Self::Opus)
    }
}

/// How songs are handed to someone else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Recipe {
    pub format: Format,
    pub kilobits: u32,
    pub keeps_details: bool,
}

impl Default for Recipe {
    fn default() -> Self {
        Self {
            format: Format::Original,
            kilobits: 192,
            keeps_details: true,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ShareError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Details(#[from] WriteError),
    #[error("{0}")]
    Conversion(String),
}

#[derive(Debug, Default)]
pub struct Prepared {
    pub files: Vec<PathBuf>,
    pub failures: Vec<(PathBuf, ShareError)>,
}

impl Recipe {
    pub fn changes_files(&self) -> bool {
        self.format != Format::Original || !self.keeps_details
    }

    /// Only known beforehand when the size does not depend on how well the music compresses.
    pub fn expected_bytes(&self, song: &Track) -> Option<u64> {
        match self.format {
            Format::Original => Some(song.file_size),
            Format::Flac => None,
            _ => {
                Some((song.audio.duration.as_secs_f64() * f64::from(self.kilobits) * 125.0) as u64)
            }
        }
    }

    /// Gives nothing, and leaves nothing behind, when the work was no longer wanted.
    pub fn prepare_all(
        &self,
        songs: &[PathBuf],
        folder: &Path,
        is_wanted: impl Fn() -> bool + Sync,
        on_progress: impl Fn(usize) + Sync,
    ) -> Option<Prepared> {
        let done = AtomicUsize::new(0);
        let prepare = |song: &PathBuf| {
            let prepared = is_wanted().then(|| self.prepare(song, folder))?;
            on_progress(done.fetch_add(1, Ordering::Relaxed) + 1);
            Some(prepared.map_err(|error| (song.clone(), error)))
        };
        let cores = std::thread::available_parallelism().map_or(1, NonZero::get);
        let workers = ThreadPoolBuilder::new()
            .num_threads(cores.div_ceil(2))
            .build()
            .ok()?;
        let outcomes: Vec<_> = workers.install(|| songs.par_iter().filter_map(prepare).collect());
        let mut prepared = Prepared::default();
        for outcome in outcomes {
            match outcome {
                Ok(file) => prepared.files.push(file),
                Err(failure) => prepared.failures.push(failure),
            }
        }
        if is_wanted() {
            return Some(prepared);
        }
        for file in prepared.files {
            let _ = fs::remove_file(file);
        }
        None
    }

    /// Leaves a new file in `folder` and never touches one that is already there.
    fn prepare(&self, song: &Path, folder: &Path) -> Result<PathBuf, ShareError> {
        let stem = song.file_stem().unwrap_or_default().to_string_lossy();
        let name = format!("{stem}.{}", self.format.extension(song));
        let staged = Staged::beside(&folder.join(&name))?;
        self.write(song, staged.path())?;
        let names = std::iter::once(name.clone()).chain((2..).map(|copy| copy_name(&name, copy)));
        for target in names.map(|name| folder.join(name)) {
            match staged.place(&target) {
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                placed => return Ok(placed.map(|()| target)?),
            }
        }
        unreachable!("one of the numbered names is free")
    }

    fn write(&self, song: &Path, target: &Path) -> Result<(), ShareError> {
        if !self.changes_files() {
            fs::copy(song, target)?;
            return Ok(());
        }
        let mut converter = Command::new(CONVERTER);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut converter, NO_CONSOLE);
        converter
            .args(["-nostdin", "-v", "error", "-n", "-i"])
            .arg(song)
            .args([
                "-map",
                "0:a:0",
                "-map_metadata",
                "-1",
                "-map_chapters",
                "-1",
            ])
            .args(["-fflags", "+bitexact", "-flags:a", "+bitexact"])
            .args(["-c:a", self.format.encoder()]);
        if self.format.has_quality() {
            converter.args(["-b:a", &format!("{}k", self.kilobits)]);
        }
        let outcome = converter.arg(target).stdin(Stdio::null()).output()?;
        if !outcome.status.success() {
            let reason = String::from_utf8_lossy(&outcome.stderr);
            let reason = reason.lines().last().unwrap_or("ffmpeg stopped").to_owned();
            return Err(ShareError::Conversion(reason));
        }
        if self.keeps_details {
            tags::copy(song, target)?;
        }
        Ok(())
    }
}

pub fn can_convert() -> bool {
    let program = format!("{CONVERTER}{}", std::env::consts::EXE_SUFFIX);
    std::env::var_os("PATH").is_some_and(|folders| {
        std::env::split_paths(&folders).any(|folder| folder.join(&program).is_file())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::adverts::Adverts;
    use crate::library::fields::Field;
    use crate::library::tags::TagEdit;

    #[test]
    fn files_already_in_the_folder_stay_as_they_are() {
        let folder = tempfile::tempdir().unwrap();
        let song = folder.path().join("Song.mp3");
        fs::write(&song, "original").unwrap();
        let copy = Recipe::default().prepare(&song, folder.path()).unwrap();
        assert_eq!(copy, folder.path().join("Song (2).mp3"));
        assert_eq!(fs::read(&song).unwrap(), fs::read(&copy).unwrap());
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
    }

    #[test]
    #[ignore = "needs ffmpeg"]
    fn every_format_keeps_or_drops_the_details() {
        let folder = tempfile::tempdir().unwrap();
        let song = folder.path().join("Song.flac");
        let made = Command::new(CONVERTER)
            .args(["-v", "error", "-f", "lavfi", "-i", "sine=duration=1"])
            .arg(&song)
            .status();
        assert!(made.unwrap().success());
        let edit = TagEdit::default()
            .with(Field::TITLE, "Song")
            .with(Field::ARTIST, "One; Two")
            .with(Field::named("MY OWN"), "kept");
        tags::write(&song, &edit).unwrap();

        for format in [
            Format::Original,
            Format::Mp3,
            Format::Aac,
            Format::Opus,
            Format::Flac,
        ] {
            for keeps_details in [true, false] {
                let recipe = Recipe {
                    format,
                    keeps_details,
                    ..Recipe::default()
                };
                let shared = recipe.prepare(&song, folder.path()).unwrap();
                let fields = tags::read_fields(&shared).unwrap();
                let title = fields.get(&Field::TITLE).map(String::as_str);
                assert_eq!(title, keeps_details.then_some("Song"), "{shared:?}");
                let artists = tags::read(&shared, &Adverts::default())
                    .unwrap()
                    .tags
                    .artists;
                assert_eq!(artists.len(), if keeps_details { 2 } else { 0 });
            }
        }
    }
}
