use std::borrow::Cow;

use lofty::mp4::{Atom, AtomData, AtomIdent, Ilst};
use lofty::tag::{Accessor, ItemKey, TagType};

use super::FieldStorage;
use crate::library::fields::{Field, Fields, add, values};
use crate::library::tags::WriteError;

const FREE_FORM: &str = "----";
const ITUNES: &str = "com.apple.iTunes";
const COVER: AtomIdent<'static> = AtomIdent::Fourcc(*b"covr");
const TRACK: AtomIdent<'static> = AtomIdent::Fourcc(*b"trkn");
const DISC: AtomIdent<'static> = AtomIdent::Fourcc(*b"disk");
const NUMERIC: [&str; 2] = ["tmpo", "cpil"];

fn native_name(ident: &AtomIdent<'_>) -> String {
    match ident {
        AtomIdent::Fourcc(code) => code.iter().copied().map(char::from).collect(),
        AtomIdent::Freeform { mean, name } => format!("{FREE_FORM}:{mean}:{name}"),
    }
}

fn field_of(atom: &Atom<'_>) -> Field {
    let is_data = atom.data().any(|data| text_of(data).is_none());
    let name = native_name(atom.ident());
    let known = ItemKey::from_key(TagType::Mp4Ilst, &name).and_then(Field::of);
    match atom.ident() {
        _ if is_data => Field::data(&name),
        _ if known.is_some() => known.unwrap_or(Field::TITLE),
        AtomIdent::Freeform { mean, name } if mean == ITUNES => Field::named(name.to_string()),
        _ => Field::named(name),
    }
}

fn ident_of(field: &Field) -> Option<AtomIdent<'static>> {
    let name = field
        .native_name(TagType::Mp4Ilst)
        .unwrap_or(field.name())
        .to_owned();
    let free_form = |mean: &str, name: &str| AtomIdent::Freeform {
        mean: Cow::Owned(mean.to_owned()),
        name: Cow::Owned(name.to_owned()),
    };
    if let Some(name) = name.strip_prefix(FREE_FORM) {
        let (mean, name) = name.strip_prefix(':')?.split_once(':')?;
        return Some(free_form(mean, name));
    }
    let code: Option<Vec<u8>> = name.chars().map(|c| u8::try_from(c).ok()).collect();
    let is_standard = ItemKey::from_key(TagType::Mp4Ilst, &name).is_some();
    match code.map(<[u8; 4]>::try_from) {
        Some(Ok(code)) if is_standard || name.starts_with('©') => Some(AtomIdent::Fourcc(code)),
        _ => Some(free_form(ITUNES, &name)),
    }
}

fn text_of(data: &AtomData) -> Option<String> {
    match data {
        AtomData::UTF8(text) | AtomData::UTF16(text) => Some(text.clone()),
        AtomData::SignedInteger(number) => Some(number.to_string()),
        AtomData::UnsignedInteger(number) => Some(number.to_string()),
        AtomData::Bool(on) => Some(i32::from(*on).to_string()),
        _ => None,
    }
}

fn counted(number: Option<u32>, total: Option<u32>) -> String {
    match (number, total) {
        (number, Some(total)) => format!("{}/{total}", number.unwrap_or_default()),
        (Some(number), None) => number.to_string(),
        (None, None) => String::new(),
    }
}

/// MP4 has room for numbers up to 65,535, and zero means that there is none.
fn count(text: &str) -> Result<Option<u32>, WriteError> {
    match text.trim() {
        "" => Ok(None),
        number => match number.parse::<u16>() {
            Ok(number) => Ok(Some(number.into()).filter(|&number| number > 0)),
            Err(_) => Err(WriteError::NotANumber(number.to_owned())),
        },
    }
}

impl FieldStorage for Ilst {
    fn fields(&self) -> Fields {
        let mut fields = Fields::new();
        for atom in self {
            if [COVER, TRACK, DISC].contains(atom.ident()) {
                continue;
            }
            let field = field_of(atom);
            for data in atom.data() {
                let value = text_of(data).unwrap_or_else(|| "Present".into());
                add(&mut fields, field.clone(), &value);
            }
        }
        add(
            &mut fields,
            Field::TRACK,
            &counted(self.track(), self.track_total()),
        );
        add(
            &mut fields,
            Field::DISC,
            &counted(self.disk(), self.disk_total()),
        );
        fields
    }

    fn set(&mut self, field: &Field, value: &str) -> Result<(), WriteError> {
        let unsupported = || WriteError::Unsupported(field.label().to_owned());
        if [Field::TRACK, Field::DISC].contains(field) {
            let (number, total) = value.split_once('/').unwrap_or((value, ""));
            let (number, total) = (count(number)?, count(total)?);
            if *field == Field::TRACK {
                self.remove_track();
                self.remove_track_total();
                number.into_iter().for_each(|n| self.set_track(n));
                total.into_iter().for_each(|n| self.set_track_total(n));
            } else {
                self.remove_disk();
                self.remove_disk_total();
                number.into_iter().for_each(|n| self.set_disk(n));
                total.into_iter().for_each(|n| self.set_disk_total(n));
            }
            return Ok(());
        }
        if field.is_data() {
            return Err(unsupported());
        }
        let ident = ident_of(field).ok_or_else(unsupported)?;
        let is_number = NUMERIC.contains(&native_name(&ident).as_str());
        let held_several = (&*self)
            .into_iter()
            .any(|atom| field_of(atom) == *field && atom.data().count() > 1);
        let data: Option<Vec<AtomData>> = values(value, held_several)
            .into_iter()
            .map(|value| match is_number {
                true => value.parse().ok().map(AtomData::SignedInteger),
                false => Some(AtomData::UTF8(value)),
            })
            .collect();
        let data = data.ok_or_else(|| WriteError::NotANumber(value.to_owned()))?;
        self.retain(|atom| [COVER, TRACK, DISC].contains(atom.ident()) || field_of(atom) != *field);
        if let Some(atom) = Atom::from_collection(ident, data) {
            self.insert(atom);
        }
        Ok(())
    }
}
