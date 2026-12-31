use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use lofty::TextEncoding;
use lofty::config::{ParseOptions, WriteOptions};
use lofty::error::FileParseError;
use lofty::file::AudioFile;
use lofty::id3::v2::{
    CommentFrame, ExtendedTextFrame, ExtendedUrlFrame, Frame, FrameId, Id3v2Tag, Id3v2Version,
    KeyValueFrame, TextInformationFrame, TimestampFrame, UniqueFileIdentifierFrame,
    UnsynchronizedTextFrame, UrlLinkFrame,
};
use lofty::mpeg::MpegFile;
use lofty::tag::items::Timestamp;
use lofty::tag::{ItemKey, Tag, TagType};

use super::FieldStorage;
use crate::library::fields::{Field, Fields, LIST_SEPARATOR, add, split_list, values};
use crate::library::id3_repair::{TAG_HEADER, tag_length};
use crate::library::tags::WriteError;

const MARK: &[u8] = b"ID3";
const ROOM_FOR_ID3V1: usize = 256;
const UNKNOWN_LANGUAGE: [u8; 3] = *b"XXX";
const MUSICBRAINZ: &str = "http://musicbrainz.org";
const RECORDING_ID: Field = Field::new("MUSICBRAINZ_TRACKID");
const OLD_DATE_PARTS: [&str; 3] = ["TDAT", "TIME", "TRDA"];
const DATES: [&str; 5] = ["TDEN", "TDOR", "TDRC", "TDRL", "TDTG"];
const FRAMES_LOST_IN_OLD_VERSION: [&str; 14] = [
    "ASPI", "EQU2", "RVA2", "SEEK", "SIGN", "TDEN", "TDRL", "TDTG", "TMOO", "TPRO", "TSOA", "TSOP",
    "TSOT", "TSST",
];

#[derive(Debug, PartialEq)]
enum Place {
    Text(String),
    Date(String),
    Link(String),
    Credits(String),
    Comment(String),
    CustomText(String),
    CustomLink(String),
    Lyrics,
    RecordingId,
    Data(Field),
}

impl Place {
    fn of(field: &Field) -> Self {
        if field.is_data() {
            return Self::Data(field.clone());
        }
        let (kind, description) = field.name().split_once(':').unwrap_or((field.name(), ""));
        match kind {
            "COMMENT" => return Self::Comment(description.into()),
            "TXXX" => return Self::CustomText(description.into()),
            "WXXX" => return Self::CustomLink(description.into()),
            "ID3" => return Self::Text(description.into()),
            "TIPL" | "TMCL" => return Self::Credits(kind.into()),
            _ if *field == Field::LYRICS => return Self::Lyrics,
            _ if *field == RECORDING_ID => return Self::RecordingId,
            _ => {}
        }
        let name = field
            .native_name(TagType::Id3v2)
            .filter(|&name| name != "TIPL")
            .unwrap_or(field.name());
        let is_standard = ItemKey::from_key(TagType::Id3v2, name).is_some() && name.len() == 4;
        match name.as_bytes() {
            _ if DATES.contains(&name) => Self::Date(name.into()),
            [b'T', ..] if is_standard => Self::Text(name.into()),
            [b'W', ..] if is_standard => Self::Link(name.into()),
            _ => Self::CustomText(name.into()),
        }
    }
}

fn field_of(frame: &Frame<'_>) -> Field {
    let id = frame.id_str();
    let described = |kind: &str, description: &str| match description {
        "" => Field::named(kind),
        _ => Field::named(format!("{kind}:{description}")),
    };
    match frame {
        _ if id == "TRCK" => Field::TRACK,
        _ if id == "TPOS" => Field::DISC,
        Frame::Comment(comment) => described("COMMENT", &comment.description),
        Frame::UnsynchronizedText(_) => Field::LYRICS,
        Frame::UserText(text) => custom_field(&text.description),
        Frame::UserUrl(link) => described("WXXX", &link.description),
        Frame::Text(_) | Frame::Timestamp(_) | Frame::Url(_) => {
            match ItemKey::from_key(TagType::Id3v2, id) {
                Some(key) => Field::of(key).unwrap_or_else(|| Field::named(id)),
                None => described("ID3", id),
            }
        }
        Frame::KeyValue(_) => Field::named(id),
        Frame::UniqueFileIdentifier(file) if file.owner == MUSICBRAINZ => RECORDING_ID,
        Frame::UniqueFileIdentifier(file) => Field::data(&format!("{id}:{}", file.owner)),
        Frame::Private(private) => Field::data(&format!("{id}:{}", private.owner)),
        Frame::Popularimeter(rating) => Field::data(&format!("{id}:{}", rating.email)),
        _ => Field::data(id),
    }
}

fn custom_field(description: &str) -> Field {
    let known = ItemKey::from_key(TagType::Id3v2, description).and_then(Field::of);
    let field = known.unwrap_or_else(|| Field::named(description));
    match Place::of(&field) {
        Place::CustomText(target) if target == description => field,
        _ => Field::named(format!("TXXX:{description}")),
    }
}

fn value_of(frame: &Frame<'_>) -> String {
    match frame {
        Frame::Comment(comment) => comment.content.to_string(),
        Frame::UnsynchronizedText(lyrics) => lyrics.content.to_string(),
        Frame::UserText(text) => text.content.replace('\0', LIST_SEPARATOR),
        Frame::UserUrl(link) => link.content.to_string(),
        Frame::Text(text) => text.value.replace('\0', LIST_SEPARATOR),
        Frame::Url(link) => link.url().to_owned(),
        Frame::Timestamp(date) => date.timestamp.to_string(),
        Frame::KeyValue(credits) => {
            let pairs = credits.key_value_pairs.iter();
            let lines: Vec<String> = pairs
                .map(|(role, name)| format!("{role}: {name}"))
                .collect();
            lines.join(LIST_SEPARATOR)
        }
        Frame::UniqueFileIdentifier(file) => String::from_utf8_lossy(&file.identifier).into_owned(),
        Frame::Popularimeter(rating) => {
            format!("{} of 255, played {} times", rating.rating, rating.counter)
        }
        Frame::Private(private) => format!("{} bytes", private.private_data.len()),
        Frame::Binary(binary) => format!("{} bytes", binary.data.len()),
        _ => "Present".into(),
    }
}

impl FieldStorage for Id3v2Tag {
    fn fields(&self) -> Fields {
        let mut fields = Fields::new();
        for frame in self {
            match frame {
                Frame::Picture(_) => {}
                Frame::Timestamp(_) => {
                    fields
                        .entry(field_of(frame))
                        .or_insert_with(|| value_of(frame));
                }
                _ => add(&mut fields, field_of(frame), &value_of(frame)),
            }
        }
        if let Some(genres) = self.genres() {
            let genres: Vec<&str> = genres.collect();
            fields.insert(Field::GENRE, genres.join(LIST_SEPARATOR));
        }
        fields.retain(|_, value| !value.is_empty());
        fields
    }

    fn set(&mut self, field: &Field, value: &str) -> Result<(), WriteError> {
        const UTF8: TextEncoding = TextEncoding::UTF8;
        let place = Place::of(field);
        let is_here = |frame: &Frame<'_>| {
            !matches!(frame, Frame::Picture(_)) && Place::of(&field_of(frame)) == place
        };
        let id = |id: &str| FrameId::new(id.to_owned()).map_err(|_| unsupported(field));
        let new = match &place {
            _ if value.is_empty() => None,
            Place::Text(name) => {
                let held_several = (&*self).into_iter().any(
                    |frame| matches!(frame, Frame::Text(text) if is_here(frame) && text.value.contains('\0')),
                );
                let text = values(value, held_several).join("\0");
                Some(TextInformationFrame::new(id(name)?, UTF8, text).into())
            }
            Place::Date(name) => {
                let date: Option<Timestamp> = value.parse().ok();
                let date = date
                    .filter(|date| date.month <= Some(12) && date.day <= Some(31))
                    .ok_or_else(|| WriteError::NotADate(value.to_owned()))?;
                Some(TimestampFrame::new(id(name)?, UTF8, date).into())
            }
            Place::Link(name) => Some(UrlLinkFrame::new(id(name)?, value.to_owned()).into()),
            Place::Credits(name) => {
                let pairs: Vec<_> = split_list(value)
                    .iter()
                    .map(|line| line.split_once(':').unwrap_or(("", line)))
                    .map(|(role, name)| {
                        (role.trim().to_owned().into(), name.trim().to_owned().into())
                    })
                    .collect();
                Some(KeyValueFrame::new(id(name)?, UTF8, pairs).into())
            }
            Place::Comment(description) => {
                let language = self.comments().find(|old| old.description == *description);
                let language = language.map_or(UNKNOWN_LANGUAGE, |old| old.language);
                let content = value.to_owned();
                Some(CommentFrame::new(UTF8, language, description.clone(), content).into())
            }
            Place::Lyrics => {
                let old = self.unsync_text().next();
                let language = old.map_or(UNKNOWN_LANGUAGE, |old| old.language);
                let description = old.map_or(String::new(), |old| old.description.to_string());
                let content = value.to_owned();
                Some(UnsynchronizedTextFrame::new(UTF8, language, description, content).into())
            }
            Place::CustomText(description) => {
                Some(ExtendedTextFrame::new(UTF8, description.clone(), value.to_owned()).into())
            }
            Place::CustomLink(description) => {
                Some(ExtendedUrlFrame::new(UTF8, description.clone(), value.to_owned()).into())
            }
            Place::RecordingId => {
                let identifier = value.as_bytes().to_vec();
                Some(UniqueFileIdentifierFrame::new(MUSICBRAINZ, identifier).into())
            }
            Place::Data(_) => return Err(unsupported(field)),
        };
        self.retain(|frame| {
            let is_old_date = *field == Field::DATE && OLD_DATE_PARTS.contains(&frame.id_str());
            !is_here(frame) && !is_old_date
        });
        if let Some(frame) = new {
            self.insert(frame);
        }
        Ok(())
    }
}

fn unsupported(field: &Field) -> WriteError {
    WriteError::Unsupported(field.label().to_owned())
}

pub fn remove_pictures(tag: &mut Id3v2Tag) {
    tag.retain(|frame| !matches!(frame, Frame::Picture(_)));
}

/// When a file has several tags the first is the one players show, but lofty lets the last one win.
pub fn read_mpeg<R: Read + Seek>(
    reader: &mut R,
    options: ParseOptions,
) -> Result<MpegFile, FileParseError> {
    let first = first_of_several_tags(reader)?;
    let mut file = MpegFile::read_from(reader, options)?;
    if let Some(first) = first {
        let mut tags_only = options;
        tags_only.read_properties(false);
        let mut first = MpegFile::read_from(&mut Cursor::new(first), tags_only)?;
        for frame in first.remove_id3v2().into_iter().flatten() {
            if let Some(tag) = file.id3v2_mut() {
                tag.insert(frame);
            }
        }
    }
    let own = file.remove_id3v2();
    let older = || {
        let ape = file.ape().cloned().map(Tag::from);
        ape.or_else(|| file.id3v1().cloned().map(Tag::from))
    };
    let tag = own.or_else(|| older().map(Id3v2Tag::from));
    file.set_id3v2(repaired(tag.unwrap_or_default()));
    Ok(file)
}

fn first_of_several_tags<R: Read + Seek>(reader: &mut R) -> std::io::Result<Option<Vec<u8>>> {
    let mut start = Vec::new();
    reader.take(TAG_HEADER as u64).read_to_end(&mut start)?;
    let mut tag = None;
    if start.len() == TAG_HEADER && start.starts_with(MARK) {
        let length = tag_length(&start);
        let mut next = Vec::new();
        reader.seek(SeekFrom::Start(length as u64))?;
        reader.take(MARK.len() as u64).read_to_end(&mut next)?;
        if next == MARK {
            let mut content = vec![0; length];
            reader.rewind()?;
            reader.read_exact(&mut content)?;
            content.resize(length + ROOM_FOR_ID3V1, 0);
            tag = Some(content);
        }
    }
    reader.rewind()?;
    Ok(tag)
}

pub fn repaired(mut tag: Id3v2Tag) -> Id3v2Tag {
    let is_old_version = tag.original_version() == Id3v2Version::V3;
    tag.retain_mut(|frame| {
        repair(frame);
        if let Frame::Timestamp(date) = frame
            && is_old_version
        {
            date.timestamp.second = None;
        }
        true
    });
    tag
}

fn repair(frame: &mut Frame<'_>) {
    let language = match frame {
        Frame::Comment(comment) => Some(&mut comment.language),
        Frame::UnsynchronizedText(lyrics) => Some(&mut lyrics.language),
        _ => None,
    };
    if let Some(language) = language.filter(|code| !code.iter().all(u8::is_ascii_alphabetic)) {
        *language = UNKNOWN_LANGUAGE;
    }
    if let Frame::Timestamp(date) = frame
        && date.timestamp.month > Some(12)
    {
        std::mem::swap(&mut date.timestamp.month, &mut date.timestamp.day);
    }
}

pub fn write_options(tag: Option<&Id3v2Tag>) -> WriteOptions {
    let stays_old = tag.is_some_and(|tag| {
        let is_lost = |frame: &Frame<'_>| FRAMES_LOST_IN_OLD_VERSION.contains(&frame.id_str());
        tag.original_version() == Id3v2Version::V3 && !tag.into_iter().any(is_lost)
    });
    WriteOptions::default().use_id3v23(stays_old)
}

pub fn save_mpeg(file: &MpegFile, path: &Path) -> Result<(), WriteError> {
    let options = write_options(file.id3v2());
    while starts_with_id3(path)? {
        TagType::Id3v2.remove_from_path(path, options)?;
    }
    file.save_to_path(path, options)?;
    Ok(())
}

fn starts_with_id3(path: &Path) -> std::io::Result<bool> {
    let mut start = Vec::new();
    File::open(path)?
        .take(MARK.len() as u64)
        .read_to_end(&mut start)?;
    Ok(start == MARK)
}

#[cfg(test)]
mod tests {
    use crate::library::adverts::Adverts;
    use crate::library::fields::Field;
    use crate::library::tags::{self, TagEdit};

    fn frame(id: &str, content: &[u8]) -> Vec<u8> {
        let size = (content.len() as u32).to_be_bytes();
        [id.as_bytes(), &size, &[0, 0], content].concat()
    }

    fn tag(frames: &[Vec<u8>]) -> Vec<u8> {
        let frames = frames.concat();
        let size = [0, 0, (frames.len() >> 7) as u8, (frames.len() & 0x7f) as u8];
        [&b"ID3\x03\0\0"[..], &size, &frames].concat()
    }

    fn contains(file: &[u8], part: &[u8]) -> bool {
        file.windows(part.len()).any(|window| window == part)
    }

    #[test]
    fn an_edit_leaves_everything_else_in_an_old_mp3_alone() {
        let link = frame("WOAR", b"example.org/artist");
        let private = frame("PRIV", b"someone\0\x01\x02\x03");
        let first = tag(&[
            frame("TIT2", b"\0Old"),
            frame("TRCK", b"\x0005/16"),
            frame("TYER", b"\x002020"),
            frame("TDAT", b"\x000615"),
            frame("COMM", b"\0\0\0\0\0No language"),
            link.clone(),
            private.clone(),
        ]);
        let leftover = tag(&[frame("TIT2", b"\0Older"), frame("TPE1", b"\0Someone")]);
        let silence = [&[0xff, 0xfb, 0x90, 0x00][..], &[0; 413]]
            .concat()
            .repeat(8);
        let mut short_copy = b"TAGOld".to_vec();
        short_copy.resize(128, 0);
        let file = [first, leftover, silence.clone(), short_copy].concat();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("old.mp3");
        std::fs::write(&path, file).unwrap();
        let before = tags::read(&path, &Adverts::default()).unwrap().tags;
        assert_eq!((before.title.as_str(), before.year), ("Old", Some(2020)));
        assert_eq!(before.artists, ["Someone"]);
        let fields = tags::read_fields(&path).unwrap();
        assert_eq!(fields[&Field::TRACK], "05/16");
        assert_eq!(fields[&Field::DATE], "2020-06-15");
        assert_eq!(fields[&Field::COMMENT], "No language");

        let edit = TagEdit::default().with(Field::TITLE, "New");
        tags::write(&path, &edit).unwrap();

        let saved = std::fs::read(&path).unwrap();
        assert!(saved.starts_with(b"ID3\x03"), "the version changed");
        assert!(contains(&saved, &link) && contains(&saved, &private));
        assert!(contains(&saved, b"05/16") && contains(&saved, b"No language"));
        assert!(saved[saved.len() - 128..].starts_with(b"TAGNew\0"));
        assert!(contains(&saved, &silence));
        let kept = tags::read(&path, &Adverts::default()).unwrap().tags;
        assert_eq!((kept.title.as_str(), kept.year), ("New", Some(2020)));
    }
}
