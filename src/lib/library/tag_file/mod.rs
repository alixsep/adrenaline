mod atoms;
mod comments;
mod generic;
mod id3;

use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::Path;

use lofty::config::{ParseOptions, WriteOptions};
use lofty::error::FileParseError;
use lofty::file::{AudioFile, FileType, TaggedFile, TaggedFileExt};
use lofty::flac::FlacFile;
use lofty::id3::v2::Id3v2Tag;
use lofty::iff::aiff::AiffFile;
use lofty::iff::wav::WavFile;
use lofty::mp4::Mp4File;
use lofty::mpeg::MpegFile;
use lofty::ogg::{OggPictureStorage, OpusFile, VorbisFile};
use lofty::picture::{Picture, PictureType};
use lofty::probe::Probe;
use lofty::tag::Tag;

use super::fields::{Field, Fields};
use super::id3_repair::neutralize_empty_credits;
use super::tags::WriteError;

trait FieldStorage {
    fn fields(&self) -> Fields;
    fn set(&mut self, field: &Field, value: &str) -> Result<(), WriteError>;
}

pub enum TagFile {
    Mp3(Box<MpegFile>),
    Flac(FlacFile),
    Vorbis(VorbisFile),
    Opus(OpusFile),
    Mp4(Mp4File),
    Wav(Box<WavFile>),
    Aiff(Box<AiffFile>),
    Other(TaggedFile),
}

impl TagFile {
    pub fn open(path: &Path, options: ParseOptions) -> Result<Self, FileParseError> {
        let kind = Probe::open(path)?.file_type();
        Self::parse(kind, &mut BufReader::new(File::open(path)?), options).or_else(|error| {
            let mut content = std::fs::read(path)?;
            if neutralize_empty_credits(&mut content) {
                Self::parse(kind, &mut Cursor::new(content), options)
            } else {
                Err(error)
            }
        })
    }

    fn parse<R: Read + Seek>(
        kind: Option<FileType>,
        reader: &mut R,
        options: ParseOptions,
    ) -> Result<Self, FileParseError> {
        Ok(match kind {
            Some(FileType::Mpeg) => Self::Mp3(Box::new(id3::read_mpeg(reader, options)?)),
            Some(FileType::Wav) => {
                let mut file = WavFile::read_from(reader, options)?;
                let older = file.riff_info().cloned().map(Tag::from);
                let tag = file.remove_id3v2().or(older.map(Id3v2Tag::from));
                file.set_id3v2(id3::repaired(tag.unwrap_or_default()));
                Self::Wav(Box::new(file))
            }
            Some(FileType::Aiff) => {
                let mut file = AiffFile::read_from(reader, options)?;
                let older = file.text_chunks().cloned().map(Tag::from);
                let tag = file.remove_id3v2().or(older.map(Id3v2Tag::from));
                file.set_id3v2(id3::repaired(tag.unwrap_or_default()));
                Self::Aiff(Box::new(file))
            }
            Some(FileType::Flac) => {
                let mut file = FlacFile::read_from(reader, options)?;
                if file.vorbis_comments().is_none() {
                    file.set_vorbis_comments(Default::default());
                }
                Self::Flac(file)
            }
            Some(FileType::Vorbis) => Self::Vorbis(VorbisFile::read_from(reader, options)?),
            Some(FileType::Opus) => Self::Opus(OpusFile::read_from(reader, options)?),
            Some(FileType::Mp4) => {
                let mut file = Mp4File::read_from(reader, options)?;
                if file.ilst().is_none() {
                    file.set_ilst(Default::default());
                }
                Self::Mp4(file)
            }
            _ => {
                let probe = Probe::new(reader).options(options);
                let mut file = match kind {
                    Some(kind) => probe.set_file_type(kind).read()?,
                    None => probe.guess_file_type()?.read()?,
                };
                generic::prepare(&mut file);
                Self::Other(file)
            }
        })
    }

    pub fn into_tagged(self) -> TaggedFile {
        match self {
            Self::Mp3(file) => (*file).into(),
            Self::Flac(file) => file.into(),
            Self::Vorbis(file) => file.into(),
            Self::Opus(file) => file.into(),
            Self::Mp4(file) => file.into(),
            Self::Wav(file) => (*file).into(),
            Self::Aiff(file) => (*file).into(),
            Self::Other(file) => file,
        }
    }

    pub fn fields(&mut self) -> Fields {
        self.storage().map_or_else(Fields::new, |tag| tag.fields())
    }

    pub fn set(&mut self, field: &Field, value: &str) -> Result<(), WriteError> {
        let storage = self.storage().ok_or(WriteError::NotKept)?;
        storage.set(field, value)?;
        self.set_in_copies(field, value);
        Ok(())
    }

    /// The older tags some files carry next to the main one.
    fn set_in_copies(&mut self, field: &Field, value: &str) {
        match self {
            Self::Mp3(file) => {
                if let Some(tag) = file.remove_id3v1() {
                    let fits = value.chars().all(|c| u8::try_from(c).is_ok());
                    file.set_id3v1(updated(tag, field, if fits { value } else { "" }));
                }
                if let Some(tag) = file.remove_ape() {
                    file.set_ape(updated(tag, field, value));
                }
            }
            Self::Wav(file) => {
                if let Some(tag) = file.remove_riff_info() {
                    file.set_riff_info(updated(tag, field, value));
                }
            }
            Self::Aiff(file) => {
                if let Some(tag) = file.remove_text_chunks() {
                    file.set_text_chunks(updated(tag, field, value));
                }
            }
            _ => {}
        }
    }

    fn id3v2_mut(&mut self) -> Option<&mut Id3v2Tag> {
        match self {
            Self::Mp3(file) => file.id3v2_mut(),
            Self::Wav(file) => file.id3v2_mut(),
            Self::Aiff(file) => file.id3v2_mut(),
            _ => None,
        }
    }

    fn storage(&mut self) -> Option<&mut dyn FieldStorage> {
        fn found<T: FieldStorage>(tag: &mut T) -> Option<&mut dyn FieldStorage> {
            Some(tag)
        }
        match self {
            Self::Mp3(_) | Self::Wav(_) | Self::Aiff(_) => self.id3v2_mut().and_then(found),
            Self::Flac(file) => file.vorbis_comments_mut().and_then(found),
            Self::Vorbis(file) => found(file.vorbis_comments_mut()),
            Self::Opus(file) => found(file.vorbis_comments_mut()),
            Self::Mp4(file) => file.ilst_mut().and_then(found),
            Self::Other(file) => file.primary_tag_mut().and_then(found),
        }
    }

    pub fn has_malformed_cover(&self) -> bool {
        let Self::Flac(file) = self else {
            return false;
        };
        let pictures = file.pictures();
        let front = pictures
            .iter()
            .find(|(picture, _)| picture.pic_type() == PictureType::CoverFront);
        front
            .or(pictures.first())
            .is_some_and(|(picture, information)| {
                picture.mime_type().is_none() || information.width == 0 || information.height == 0
            })
    }

    pub fn replace_cover(&mut self, mut picture: Picture) -> Result<(), WriteError> {
        const FRONT: PictureType = PictureType::CoverFront;
        picture.set_pic_type(FRONT);
        match self {
            Self::Mp3(_) | Self::Wav(_) | Self::Aiff(_) => {
                let tag = self.id3v2_mut().ok_or(WriteError::NotKept)?;
                tag.remove_picture_type(FRONT);
                tag.insert_picture(picture);
            }
            Self::Flac(file) => replace_front(file, picture)?,
            Self::Vorbis(file) => replace_front(file.vorbis_comments_mut(), picture)?,
            Self::Opus(file) => replace_front(file.vorbis_comments_mut(), picture)?,
            Self::Mp4(file) => {
                let atoms = file.ilst_mut().ok_or(WriteError::NotKept)?;
                atoms.remove_pictures();
                atoms.insert_picture(picture);
            }
            Self::Other(file) => {
                let tag = file.primary_tag_mut().ok_or(WriteError::NotKept)?;
                tag.remove_picture_type(FRONT);
                tag.push_picture(picture);
            }
        }
        Ok(())
    }

    pub fn remove_covers(&mut self) {
        match self {
            Self::Mp3(_) | Self::Wav(_) | Self::Aiff(_) => {
                if let Some(tag) = self.id3v2_mut() {
                    id3::remove_pictures(tag);
                }
            }
            Self::Flac(file) => {
                remove_all(file);
                if let Some(comments) = file.vorbis_comments_mut() {
                    remove_all(comments);
                }
            }
            Self::Vorbis(file) => remove_all(file.vorbis_comments_mut()),
            Self::Opus(file) => remove_all(file.vorbis_comments_mut()),
            Self::Mp4(file) => {
                if let Some(atoms) = file.ilst_mut() {
                    atoms.remove_pictures();
                }
            }
            Self::Other(file) => {
                if let Some(tag) = file.primary_tag_mut() {
                    while tag.picture_count() > 0 {
                        tag.remove_picture(0);
                    }
                }
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), WriteError> {
        let options = WriteOptions::default();
        match self {
            Self::Mp3(file) => id3::save_mpeg(file, path)?,
            Self::Flac(file) => file.save_to_path(path, options)?,
            Self::Vorbis(file) => file.save_to_path(path, options)?,
            Self::Opus(file) => file.save_to_path(path, options)?,
            Self::Mp4(file) => file.save_to_path(path, options)?,
            Self::Wav(file) => file.save_to_path(path, id3::write_options(file.id3v2()))?,
            Self::Aiff(file) => file.save_to_path(path, id3::write_options(file.id3v2()))?,
            Self::Other(file) => file.save_to_path(path, options)?,
        }
        Ok(())
    }
}

fn updated<T: Into<Tag> + From<Tag>>(copy: T, field: &Field, value: &str) -> T {
    let mut tag = copy.into();
    // Older tags have no room for most fields.
    let _ = tag.set(field, value);
    tag.into()
}

fn replace_front(
    pictures: &mut impl OggPictureStorage,
    picture: Picture,
) -> Result<(), WriteError> {
    pictures.remove_picture_type(PictureType::CoverFront);
    pictures.insert_picture(picture, None)?;
    Ok(())
}

fn remove_all(pictures: &mut impl OggPictureStorage) {
    while !pictures.pictures().is_empty() {
        pictures.remove_picture(0);
    }
}
