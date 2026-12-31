use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub type TrackId = i64;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tags {
    pub title: String,
    pub artists: Vec<String>,
    pub album: String,
    pub album_artists: Vec<String>,
    pub genres: Vec<String>,
    pub year: Option<u32>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub bpm: Option<u32>,
    /// The names of all fields that hold an advert.
    pub adverts: Vec<String>,
    /// What could be an advert, by the name of its field.
    pub doubtful_adverts: BTreeMap<String, Vec<String>>,
}

impl Tags {
    pub fn main_artists(&self) -> &[String] {
        match self.album_artists.is_empty() {
            true => self.artists.get(..1).unwrap_or_default(),
            false => &self.album_artists,
        }
    }

    /// A song that names no disc belongs to the first one.
    pub fn place_on_album(&self) -> (u32, Option<u32>) {
        (self.disc_number.unwrap_or(1), self.track_number)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ReplayGain {
    pub track_gain: Option<f32>,
    pub track_peak: Option<f32>,
    pub album_gain: Option<f32>,
    pub album_peak: Option<f32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AudioProperties {
    pub duration: Duration,
    pub bitrate: u32,
    pub sample_rate: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Statistics {
    pub rating: u8,
    pub play_count: u32,
    pub skip_count: u32,
    pub last_played: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Track {
    pub id: TrackId,
    pub path: PathBuf,
    pub tags: Tags,
    pub audio: AudioProperties,
    pub replay_gain: ReplayGain,
    pub statistics: Statistics,
    pub file_size: u64,
    pub modified: i64,
    pub added: i64,
}

impl Track {
    /// Compares the whole text at once, since a list asks this about every song in it.
    pub fn is_at(&self, path: &Path) -> bool {
        self.path.as_os_str() == path.as_os_str()
    }
}

pub fn is_lossless(path: &Path) -> bool {
    ["flac", "wav", "aif", "aiff"].contains(&extension(path).as_str())
}

pub fn extension(path: &Path) -> String {
    path.extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}
