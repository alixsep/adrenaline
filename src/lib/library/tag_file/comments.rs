use lofty::ogg::tag::VorbisComments;
use lofty::tag::{ItemKey, TagType};

use super::FieldStorage;
use crate::library::fields::{Field, Fields, add, values};
use crate::library::tags::WriteError;

static YEAR: Field = Field::new("YEAR");
static COUNTED: [(Field, Field); 2] = [
    (Field::TRACK, Field::new("TRACKTOTAL")),
    (Field::DISC, Field::new("DISCTOTAL")),
];

fn field_of(name: &str) -> Field {
    let known = ItemKey::from_key(TagType::VorbisComments, name)
        .and_then(|key| key.map_key(TagType::VorbisComments));
    known.map_or_else(|| Field::named(name), Field::new)
}

impl FieldStorage for VorbisComments {
    fn fields(&self) -> Fields {
        let mut fields = Fields::new();
        for (name, value) in self.items() {
            add(&mut fields, field_of(name), value);
        }
        for (number, total) in &COUNTED {
            if let Some(total) = fields.remove(total) {
                let number = fields.entry(number.clone()).or_default();
                if !number.contains('/') {
                    *number = format!("{number}/{total}");
                }
            }
        }
        if let Some(year) = fields.remove(&YEAR) {
            fields.entry(Field::DATE).or_insert(year);
        }
        fields
    }

    fn set(&mut self, field: &Field, value: &str) -> Result<(), WriteError> {
        if field.is_data() || field.name().contains('=') || !field.name().is_ascii() {
            return Err(WriteError::Unsupported(field.label().to_owned()));
        }
        let counted = COUNTED.iter().find(|(number, _)| number == field);
        let companion = match counted {
            Some((_, total)) => Some(total),
            None => (*field == Field::DATE).then_some(&YEAR),
        };
        let old: Vec<(String, String)> = self.take_items().collect();
        let (replaced, kept): (Vec<_>, Vec<_>) = old
            .into_iter()
            .partition(|(name, _)| field_of(name) == *field);
        for (name, value) in kept {
            if Some(&field_of(&name)) != companion {
                self.push(name, value);
            }
        }
        let name = replaced
            .first()
            .map_or(field.name(), |(name, _)| name)
            .to_owned();
        if let (Some((_, total)), Some((number, count))) = (counted, value.split_once('/')) {
            for (name, value) in [(name.as_str(), number), (total.name(), count)] {
                if !value.trim().is_empty() {
                    self.push(name.to_owned(), value.trim().to_owned());
                }
            }
        } else {
            for value in values(value, replaced.len() > 1) {
                self.push(name.clone(), value);
            }
        }
        Ok(())
    }
}
