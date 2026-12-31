use std::fs::OpenOptions;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::checkup::checks::Standards;
use crate::domain::listen::PlayRule;
use crate::domain::queue::Repeat;
use crate::library::groups::AlbumOrder;
use crate::library::journal::Retention;
use crate::library::names::Locations;
use crate::listenbrainz::Account;
use crate::playback::effects::Effects;
use crate::playback::equalizer::Equalization;
use crate::playback::loudness::Loudness;
use crate::playback::output::Device;
use crate::sharing::Recipe;

const GIGABYTE: u64 = 1_000_000_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Settings {
    pub volume: f32,
    pub inbox: Option<PathBuf>,
    pub shared_library: Option<PathBuf>,
    /// Where the music folders of shared libraries are on this system.
    pub music_folders: Locations,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub crossfade_seconds: f32,
    pub plays: PlayRule,
    pub resume: bool,
    pub keeps_playing_when_closed: bool,
    pub window: Window,
    pub mini_size: [f32; 2],
    pub online_lyrics: bool,
    pub looks_for_updates: bool,
    /// Kept forever at 0.
    pub undo_days: u32,
    /// Without a limit at 0.
    pub undo_gigabytes: u32,
    pub output: Option<Device>,
    pub loudness: Loudness,
    pub effects: Effects,
    pub appearance: Appearance,
    /// Libraries hold these themselves since they can be shared.
    #[serde(skip_serializing)]
    pub standards: Standards,
    pub sharing: Recipe,
    pub listenbrainz: Option<Account>,
    #[serde(rename = "parametric-equalizer")]
    pub equalizer: Equalization,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Window {
    /// The size while it is neither maximized nor the mini player.
    pub size: [f32; 2],
    pub maximized: bool,
    pub mini: bool,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            size: [1440.0, 860.0],
            maximized: false,
            mini: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Appearance {
    pub colour: Option<[u8; 3]>,
    pub living_texture: bool,
    pub rows: RowSize,
    pub album_order: AlbumOrder,
    pub all_playlists: bool,
    pub columns: Vec<Column>,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            colour: None,
            living_texture: true,
            rows: RowSize::default(),
            album_order: AlbumOrder::default(),
            all_playlists: false,
            columns: vec![Column::Album, Column::Genre, Column::Plays],
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RowSize {
    Compact,
    #[default]
    Normal,
    Large,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Column {
    Album,
    Genre,
    Year,
    Added,
    Plays,
    Rating,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            volume: 0.8,
            inbox: None,
            shared_library: None,
            music_folders: Locations::new(),
            shuffle: false,
            repeat: Repeat::default(),
            crossfade_seconds: 0.0,
            output: None,
            plays: PlayRule::default(),
            resume: true,
            keeps_playing_when_closed: true,
            window: Window::default(),
            mini_size: [480.0, 136.0],
            online_lyrics: false,
            looks_for_updates: true,
            undo_days: 30,
            undo_gigabytes: 10,
            loudness: Loudness::default(),
            effects: Effects::default(),
            appearance: Appearance::default(),
            standards: Standards::default(),
            sharing: Recipe::default(),
            listenbrainz: None,
            equalizer: Equalization::default(),
        }
    }
}

impl Settings {
    pub fn retention(&self) -> Retention {
        let limit = |amount: u32| (amount > 0).then_some(amount);
        Retention {
            days: limit(self.undo_days),
            bytes: limit(self.undo_gigabytes).map(|gigabytes| u64::from(gigabytes) * GIGABYTE),
        }
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                toml::from_str(&text).map_err(|error| io::Error::new(ErrorKind::InvalidData, error))
            }
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    /// Only the user can read the file, since it can hold the ListenBrainz token.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        let staged = path.with_extension("toml.new");
        let mut file = for_this_user_only().open(&staged)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(staged, path)
    }
}

fn for_this_user_only() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::loudness::LoudnessMode;

    #[test]
    fn settings_round_trip_and_older_files_gain_new_defaults() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("settings.toml");
        assert_eq!(Settings::load(&path).unwrap(), Settings::default());

        let mut settings = Settings {
            volume: 0.5,
            repeat: Repeat::All,
            ..Settings::default()
        };
        settings.loudness.mode = LoudnessMode::Album;
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), settings);

        std::fs::write(&path, "volume = 0.25").unwrap();
        assert_eq!(
            Settings::load(&path).unwrap(),
            Settings {
                volume: 0.25,
                ..Settings::default()
            }
        );
    }
}
