use lofty::file::{TaggedFile, TaggedFileExt};
use lofty::tag::{ItemKey, Tag, TagType};

use super::FieldStorage;
use crate::library::fields::{Field, Fields, add};
use crate::library::tags::WriteError;

static COUNTED: [(Field, ItemKey, ItemKey); 2] = [
    (Field::TRACK, ItemKey::TrackNumber, ItemKey::TrackTotal),
    (Field::DISC, ItemKey::DiscNumber, ItemKey::DiscTotal),
];

pub fn prepare(file: &mut TaggedFile) {
    let kind = file.primary_tag_type();
    if file.tag(kind).is_none() {
        let mut tag = Tag::new(kind);
        for item in file.first_tag().into_iter().flat_map(Tag::items) {
            tag.push(item.clone());
        }
        file.insert_tag(tag);
    }
}

fn field_of(tag: TagType, key: ItemKey) -> Field {
    Field::of(key).unwrap_or_else(|| Field::new(key.map_key(tag).unwrap_or_default()))
}

impl FieldStorage for Tag {
    fn fields(&self) -> Fields {
        let mut fields = Fields::new();
        for item in self.items() {
            if let Some(value) = item.value().text() {
                add(&mut fields, field_of(self.tag_type(), item.key()), value);
            }
        }
        for (field, _, total) in &COUNTED {
            if let Some(total) = Field::of(*total).and_then(|total| fields.remove(&total)) {
                let number = fields.entry(field.clone()).or_default();
                *number = format!("{number}/{total}");
            }
        }
        fields
    }

    fn set(&mut self, field: &Field, value: &str) -> Result<(), WriteError> {
        let mut parts: Vec<(ItemKey, &str)> = Vec::new();
        if let Some((_, number, total)) = COUNTED.iter().find(|(counted, ..)| counted == field) {
            let (first, second) = value.split_once('/').unwrap_or((value, ""));
            parts.extend([(*number, first), (*total, second)]);
        } else {
            let format = self.tag_type();
            let keys = field.keys();
            let key = keys.iter().find(|key| key.map_key(format).is_some());
            let key = key.or(keys.first()).copied();
            let key = key.or_else(|| ItemKey::from_key(format, field.name()));
            parts.push((key.ok_or_else(|| unsupported(field))?, value));
        }
        for (key, value) in parts {
            self.remove_key(key);
            if !value.is_empty() && !self.insert_text(key, value.to_owned()) {
                return Err(unsupported(field));
            }
        }
        Ok(())
    }
}

fn unsupported(field: &Field) -> WriteError {
    WriteError::Unsupported(field.label().to_owned())
}
