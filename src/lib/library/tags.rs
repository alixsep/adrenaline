use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use lofty::config::ParseOptions;
use lofty::error::{FileEncodingError, FileParseError};
use lofty::file::{AudioFile, TaggedFile, TaggedFileExt};
use lofty::picture::error::PictureParseError;
use lofty::picture::{Picture, PictureType};
use lofty::tag::{ItemKey, Tag};

use super::adverts::Adverts;
use super::fields::{Field, Fields, split_list};
use super::tag_file::TagFile;
use crate::domain::track::{AudioProperties, ReplayGain, Tags};

#[derive(Debug, Default)]
pub struct AudioDescription {
    pub tags: Tags,
    pub audio: AudioProperties,
    pub replay_gain: ReplayGain,
}

pub fn read(path: &Path, adverts: &Adverts) -> Result<AudioDescription, FileParseError> {
    let options = ParseOptions::new().read_cover_art(false);
    let mut file = TagFile::open(path, options)?;
    let mut fields = file.fields();
    let date = fields.remove(&Field::DATE);
    let file = file.into_tagged();
    let tag = file.primary_tag().or_else(|| file.first_tag());
    let mut tags = tag.map(read_tags).unwrap_or_default();
    if tags.title.is_empty() {
        tags.title = title_from_filename(path);
    }
    tags.year = tags.year.or_else(|| year_of(&date?));
    tags.adverts = adverts.fields_with_adverts(&fields);
    tags.doubtful_adverts = adverts.doubtful_fields(&fields);
    Ok(AudioDescription {
        tags,
        audio: read_audio_properties(&file),
        replay_gain: tag.map(read_replay_gain).unwrap_or_default(),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoverEdit {
    Replace(Arc<[u8]>),
    Remove,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagEdit {
    pub fields: Fields,
    pub cover: Option<CoverEdit>,
}

impl TagEdit {
    pub fn with(mut self, field: Field, value: impl Into<String>) -> Self {
        self.fields.insert(field, value.into());
        self
    }

    pub fn is_empty(&self) -> bool {
        self.fields.is_empty() && self.cover.is_none()
    }

    pub fn followed_by(mut self, later: Self) -> Self {
        self.fields.extend(later.fields);
        self.cover = later.cover.or(self.cover);
        self
    }

    pub fn apply_to(&self, tags: &mut Tags) {
        for (field, value) in &self.fields {
            let value = value.trim();
            tags.adverts.retain(|name| name != field.name());
            tags.doubtful_adverts.remove(field.name());
            match field.name() {
                "TITLE" => value.clone_into(&mut tags.title),
                "ARTIST" => tags.artists = split_list(value),
                "ALBUM" => value.clone_into(&mut tags.album),
                "ALBUMARTIST" => tags.album_artists = split_list(value),
                "GENRE" => tags.genres = split_list(value),
                "DATE" => tags.year = year_of(value),
                "TRACKNUMBER" => tags.track_number = leading_number(value),
                "DISCNUMBER" => tags.disc_number = leading_number(value),
                "BPM" => tags.bpm = tempo(value),
                _ => {}
            }
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Read(#[from] FileParseError),
    #[error("{0}")]
    Write(#[from] FileEncodingError),
    #[error("the picture could not be used: {0}")]
    Picture(#[from] PictureParseError),
    #[error("“{0}” is not a date like 2024 or 2024-05-31")]
    NotADate(String),
    #[error("“{0}” is not a number")]
    NotANumber(String),
    #[error("this kind of file cannot hold “{0}”")]
    Unsupported(String),
    #[error("the file did not keep the new tags")]
    NotKept,
}

pub fn read_fields(path: &Path) -> Result<Fields, FileParseError> {
    let options = ParseOptions::new()
        .read_cover_art(false)
        .read_properties(false);
    Ok(TagFile::open(path, options)?.fields())
}

pub fn write(path: &Path, edit: &TagEdit) -> Result<(), WriteError> {
    let mut file = TagFile::open(path, ParseOptions::new())?;
    for (field, value) in &edit.fields {
        file.set(field, value.trim())?;
    }
    match &edit.cover {
        Some(CoverEdit::Replace(cover)) => {
            file.replace_cover(Picture::from_reader(&mut &**cover)?)?;
        }
        Some(CoverEdit::Remove) => file.remove_covers(),
        None => {}
    }
    let expected = file.fields();
    file.save(path)?;

    let cover_is_kept = match &edit.cover {
        Some(CoverEdit::Replace(cover)) => read_cover(path).as_deref() == Some(&**cover),
        Some(CoverEdit::Remove) => read_cover(path).is_none(),
        None => true,
    };
    if cover_is_kept && read_fields(path)? == expected {
        Ok(())
    } else {
        Err(WriteError::NotKept)
    }
}

/// Carries over whatever the other kind of file can hold.
pub fn copy(from: &Path, to: &Path) -> Result<(), WriteError> {
    let mut file = TagFile::open(to, ParseOptions::new())?;
    for (field, value) in &read_fields(from)? {
        match file.set(field, value) {
            Ok(())
            | Err(
                WriteError::Unsupported(_) | WriteError::NotADate(_) | WriteError::NotANumber(_),
            ) => {}
            Err(error) => return Err(error),
        }
    }
    if let Some(picture) =
        read_cover(from).and_then(|cover| Picture::from_reader(&mut &*cover).ok())
    {
        file.replace_cover(picture)?;
    }
    file.save(to)
}

pub struct EmbeddedCover {
    pub picture: Vec<u8>,
    pub is_malformed: bool,
}

pub fn read_cover(path: &Path) -> Option<Vec<u8>> {
    read_embedded_cover(path).ok()?.map(|cover| cover.picture)
}

pub fn read_embedded_cover(path: &Path) -> Result<Option<EmbeddedCover>, FileParseError> {
    let options = ParseOptions::new().read_properties(false);
    let file = TagFile::open(path, options)?;
    let is_malformed = file.has_malformed_cover();
    let file = file.into_tagged();
    let pictures = file.tags().iter().flat_map(Tag::pictures);
    let front = pictures
        .clone()
        .find(|picture| picture.pic_type() == PictureType::CoverFront);
    let cover = front.or_else(|| pictures.clone().next());
    Ok(cover.map(|picture| EmbeddedCover {
        picture: picture.data().to_vec(),
        is_malformed,
    }))
}

pub fn title_from_filename(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn tempo(text: &str) -> Option<u32> {
    leading_number(text).filter(|&bpm| bpm > 0)
}

fn read_tags(tag: &Tag) -> Tags {
    Tags {
        title: text(tag, ItemKey::TrackTitle),
        artists: list(tag, ItemKey::TrackArtist),
        album: text(tag, ItemKey::AlbumTitle),
        album_artists: list(tag, ItemKey::AlbumArtist),
        genres: list(tag, ItemKey::Genre),
        year: [ItemKey::RecordingDate, ItemKey::Year, ItemKey::ReleaseDate]
            .into_iter()
            .find_map(|key| year_of(tag.get_string(key)?)),
        track_number: tag
            .get_string(ItemKey::TrackNumber)
            .and_then(leading_number),
        disc_number: tag.get_string(ItemKey::DiscNumber).and_then(leading_number),
        bpm: [ItemKey::IntegerBpm, ItemKey::Bpm]
            .into_iter()
            .find_map(|key| tempo(tag.get_string(key)?)),
        adverts: Vec::new(),
        doubtful_adverts: BTreeMap::new(),
    }
}

fn read_replay_gain(tag: &Tag) -> ReplayGain {
    let decimal = |key| leading_decimal(tag.get_string(key)?);
    ReplayGain {
        track_gain: decimal(ItemKey::ReplayGainTrackGain),
        track_peak: decimal(ItemKey::ReplayGainTrackPeak),
        album_gain: decimal(ItemKey::ReplayGainAlbumGain),
        album_peak: decimal(ItemKey::ReplayGainAlbumPeak),
    }
}

fn read_audio_properties(file: &TaggedFile) -> AudioProperties {
    let properties = file.properties();
    AudioProperties {
        duration: properties.duration(),
        bitrate: properties
            .audio_bitrate()
            .or(properties.overall_bitrate())
            .unwrap_or_default(),
        sample_rate: properties.sample_rate().unwrap_or_default(),
    }
}

fn text(tag: &Tag, key: ItemKey) -> String {
    tag.get_string(key).unwrap_or_default().trim().to_owned()
}

fn list(tag: &Tag, key: ItemKey) -> Vec<String> {
    tag.get_strings(key).flat_map(split_list).collect()
}

fn year_of(date: &str) -> Option<u32> {
    leading_number(date.get(..4)?)
}

fn leading_number(value: &str) -> Option<u32> {
    let value = value.trim();
    let digits = value
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(value.len());
    value[..digits].parse().ok().filter(|&number| number > 0)
}

fn leading_decimal(value: &str) -> Option<f32> {
    value
        .split_whitespace()
        .next()?
        .trim_end_matches(['d', 'D', 'b', 'B'])
        .parse()
        .ok()
}
