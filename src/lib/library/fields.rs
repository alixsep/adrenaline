use std::borrow::Cow;
use std::collections::BTreeMap;

use lofty::tag::{ItemKey, TagType};
use serde::{Deserialize, Serialize};

pub const LIST_SEPARATOR: &str = "; ";

const DATA: &str = "data:";
static USUAL: [(Field, &str); 43] = [
    (Field::TITLE, "Title"),
    (Field::ARTIST, "Artist"),
    (Field::ALBUM, "Album"),
    (Field::ALBUM_ARTIST, "Album artist"),
    (Field::GENRE, "Genre"),
    (Field::DATE, "Date"),
    (Field::TRACK, "Track"),
    (Field::DISC, "Disc"),
    (Field::COMMENT, "Comment"),
    (Field::LYRICS, "Lyrics"),
    (Field::new("COMPOSER"), "Composer"),
    (Field::new("LYRICIST"), "Lyricist"),
    (Field::new("AUTHOR"), "Writer"),
    (Field::new("PRODUCER"), "Producer"),
    (Field::new("ARRANGER"), "Arranger"),
    (Field::new("PERFORMER"), "Performer"),
    (Field::new("CONDUCTOR"), "Conductor"),
    (Field::new("REMIXER"), "Remixer"),
    (Field::new("ENGINEER"), "Engineer"),
    (Field::new("MIXER"), "Mixer"),
    (Field::new("BPM"), "BPM"),
    (Field::new("INITIALKEY"), "Key"),
    (Field::new("MOOD"), "Mood"),
    (Field::new("LANGUAGE"), "Language"),
    (Field::new("GROUPING"), "Grouping"),
    (Field::new("SUBTITLE"), "Subtitle"),
    (Field::new("DISCSUBTITLE"), "Disc title"),
    (Field::new("WORK"), "Work"),
    (Field::new("MOVEMENTNAME"), "Movement"),
    (Field::new("COMPILATION"), "Compilation"),
    (Field::new("RELEASEDATE"), "Release date"),
    (Field::new("ORIGINALDATE"), "Original date"),
    (Field::new("PUBLISHER"), "Publisher"),
    (Field::new("LABEL"), "Label"),
    (Field::new("COPYRIGHT"), "Copyright"),
    (Field::new("ISRC"), "ISRC"),
    (Field::new("BARCODE"), "Barcode"),
    (Field::new("CATALOGNUMBER"), "Catalogue number"),
    (Field::new("DESCRIPTION"), "Description"),
    (Field::new("TITLESORT"), "Title, for sorting"),
    (Field::new("ARTISTSORT"), "Artist, for sorting"),
    (Field::new("ALBUMSORT"), "Album, for sorting"),
    (Field::new("ALBUMARTISTSORT"), "Album artist, for sorting"),
];
static RARE: [(Field, &str); 14] = [
    (Field::new("ENCODEDBY"), "Encoded by"),
    (Field::new("ENCODER"), "Encoder"),
    (Field::new("ENCODING"), "Encoder settings"),
    (Field::new("MEDIA"), "Media"),
    (Field::new("WOAR"), "Artist link"),
    (Field::new("WOAF"), "Song link"),
    (Field::new("WOAS"), "Source link"),
    (Field::new("WCOM"), "Shop link"),
    (Field::new("WPUB"), "Publisher link"),
    (Field::new("WCOP"), "Copyright link"),
    (Field::new("TLEN"), "Length"),
    (Field::new("TIPL"), "Credits"),
    (Field::new("TMCL"), "Musicians"),
    (Field::new("UNSYNCEDLYRICS"), "Lyrics without timing"),
];

/// A field under the name Vorbis comments give it, whatever the format of the file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Field(Cow<'static, str>);

fn labels() -> impl Iterator<Item = &'static (Field, &'static str)> {
    USUAL.iter().chain(&RARE)
}

pub type Fields = BTreeMap<Field, String>;

impl Field {
    pub const TITLE: Self = Self::new("TITLE");
    pub const ARTIST: Self = Self::new("ARTIST");
    pub const ALBUM: Self = Self::new("ALBUM");
    pub const ALBUM_ARTIST: Self = Self::new("ALBUMARTIST");
    pub const GENRE: Self = Self::new("GENRE");
    pub const DATE: Self = Self::new("DATE");
    pub const TRACK: Self = Self::new("TRACKNUMBER");
    pub const DISC: Self = Self::new("DISCNUMBER");
    pub const COMMENT: Self = Self::new("COMMENT");
    pub const LYRICS: Self = Self::new("LYRICS");

    pub const MAIN: [Self; 8] = [
        Self::TITLE,
        Self::ARTIST,
        Self::ALBUM,
        Self::ALBUM_ARTIST,
        Self::GENRE,
        Self::DATE,
        Self::TRACK,
        Self::DISC,
    ];

    pub const fn new(name: &'static str) -> Self {
        Self(Cow::Borrowed(name))
    }

    pub fn named(name: impl Into<String>) -> Self {
        Self(Cow::Owned(name.into()))
    }

    pub fn from_label(typed: &str) -> Option<Self> {
        let typed = typed.trim();
        let known = labels().find(|(field, label)| {
            label.eq_ignore_ascii_case(typed) || field.0.eq_ignore_ascii_case(typed)
        });
        match known {
            Some((field, _)) => Some(field.clone()),
            None => (!typed.is_empty() && !typed.contains(['=', ':']))
                .then(|| Self::named(typed.to_uppercase())),
        }
    }

    pub fn usual() -> impl Iterator<Item = &'static Self> {
        USUAL.iter().map(|(field, _)| field)
    }

    pub fn known() -> impl Iterator<Item = &'static Self> {
        labels().map(|(field, _)| field)
    }

    pub fn name(&self) -> &str {
        &self.0
    }

    pub fn label(&self) -> &str {
        let known = labels().find(|(field, _)| field == self);
        match (known, self.0.rsplit(':').next()) {
            (Some((_, label)), _) => label,
            (None, Some(name)) if !name.is_empty() => name,
            _ => "Unnamed",
        }
    }

    pub fn position(&self) -> usize {
        let known = Self::known().position(|field| field == self);
        known.unwrap_or(usize::MAX)
    }

    pub fn is_long(&self) -> bool {
        self.0.starts_with("COMMENT") || self.0.contains("LYRICS")
    }

    pub fn is_data(&self) -> bool {
        self.0.starts_with(DATA)
    }

    pub(super) fn data(name: &str) -> Self {
        Self(Cow::Owned(format!("{DATA}{name}")))
    }

    pub(super) fn of(key: ItemKey) -> Option<Self> {
        let name = match key {
            ItemKey::UnsyncLyrics => "LYRICS",
            ItemKey::IntegerBpm => "BPM",
            _ => key.map_key(TagType::VorbisComments)?,
        };
        Some(Self::new(name))
    }

    pub(super) fn keys(&self) -> Vec<ItemKey> {
        match self.name() {
            "LYRICS" => vec![ItemKey::UnsyncLyrics, ItemKey::Lyrics],
            "BPM" => vec![ItemKey::IntegerBpm, ItemKey::Bpm],
            "ENCODING" => vec![ItemKey::EncoderSettings, ItemKey::EncoderSoftware],
            name => ItemKey::from_key(TagType::VorbisComments, name)
                .into_iter()
                .collect(),
        }
    }

    pub(super) fn native_name(&self, format: TagType) -> Option<&'static str> {
        self.keys().into_iter().find_map(|key| key.map_key(format))
    }
}

pub fn joined(names: &[String]) -> String {
    names.join(LIST_SEPARATOR)
}

pub fn split_list(names: &str) -> Vec<String> {
    names
        .split([';', '\0'])
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(super) fn add(fields: &mut Fields, field: Field, value: &str) {
    if value.is_empty() {
        return;
    }
    let several = fields.entry(field).or_default();
    if !several.is_empty() {
        several.push_str(LIST_SEPARATOR);
    }
    several.push_str(value);
}

/// Fields that held several values keep doing so, others stay in one piece.
pub(super) fn values(value: &str, held_several: bool) -> Vec<String> {
    match (value.is_empty(), held_several) {
        (true, _) => Vec::new(),
        (false, true) => split_list(value),
        (false, false) => vec![value.to_owned()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_names_find_known_fields_or_become_custom_ones() {
        let named = |typed: &str| Field::from_label(typed).unwrap();
        assert_eq!(named(" album Artist "), Field::ALBUM_ARTIST);
        assert_eq!(named("albumartist"), Field::ALBUM_ARTIST);
        assert_eq!(named("My Rating").label(), "MY RATING");
        assert_eq!(Field::from_label("a=b"), None);
        assert_eq!(Field::from_label(" "), None);
    }

    #[test]
    fn known_fields_use_the_names_files_are_read_with() {
        let read_back = Field::known()
            .filter_map(|field| field.keys().first().copied())
            .map(|key| Field::of(key).unwrap());
        for field in read_back {
            assert!(Field::known().any(|known| *known == field), "{field:?}");
        }
    }
}
