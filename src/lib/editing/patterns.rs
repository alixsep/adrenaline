use std::path::Path;

use regex::Regex;

use crate::files::safe_filename;
use crate::library::fields::{Field, Fields, LIST_SEPARATOR};
use crate::library::tags::title_from_filename;

const USUAL: [&str; 6] = [
    "{track} - {artist} - {title}",
    "{artist} - {track} - {title}",
    "{track} - {title}",
    "{track}. {title}",
    "{track} {title}",
    "{artist} - {title}",
];

static PLACES: [(&str, Field); 8] = [
    ("title", Field::TITLE),
    ("artist", Field::ARTIST),
    ("album", Field::ALBUM),
    ("album artist", Field::ALBUM_ARTIST),
    ("genre", Field::GENRE),
    ("date", Field::DATE),
    ("track", Field::TRACK),
    ("disc", Field::DISC),
];

#[derive(Debug, Clone, PartialEq)]
enum Part {
    Text(String),
    Value(Field),
    Anything,
}

/// A file name such as "{track} - {title}", read from or written to.
pub struct Pattern {
    parts: Vec<Part>,
    expression: Option<Regex>,
}

impl Pattern {
    pub fn new(typed: &str) -> Self {
        let mut parts = Vec::new();
        let mut rest = typed;
        while let Some((text, (place, after))) = rest
            .split_once('{')
            .and_then(|(text, tail)| Some((text, tail.split_once('}')?)))
        {
            parts.push(Part::Text(text.to_owned()));
            let known = PLACES.iter().find(|(name, _)| *name == place.trim());
            parts.push(known.map_or(Part::Anything, |(_, field)| Part::Value(field.clone())));
            rest = after;
        }
        parts.push(Part::Text(rest.to_owned()));
        parts.retain(|part| *part != Part::Text(String::new()));
        let expression = expression_of(&parts);
        Self { parts, expression }
    }

    pub fn places() -> impl Iterator<Item = String> {
        PLACES.iter().map(|(name, _)| format!("{{{name}}}"))
    }

    /// The first usual pattern that fits every one of these files.
    pub fn guess<'a>(files: impl Iterator<Item = &'a Path> + Clone) -> &'static str {
        let fits = |pattern: &&&str| {
            let pattern = Self::new(pattern);
            files.clone().all(|file| pattern.read(file).is_some())
        };
        USUAL.iter().find(fits).unwrap_or(&USUAL[USUAL.len() - 1])
    }

    pub fn read(&self, file: &Path) -> Option<Fields> {
        let folders = self
            .parts
            .iter()
            .filter_map(|part| match part {
                Part::Text(text) => Some(text.matches('/').count()),
                _ => None,
            })
            .sum();
        let mut name = title_from_filename(file);
        for folder in file.ancestors().skip(1).take(folders) {
            let folder = folder.file_name().unwrap_or_default().to_string_lossy();
            name = format!("{folder}/{name}");
        }
        let found = self.expression.as_ref()?.captures(&name)?;
        let fields = self.parts.iter().filter_map(|part| match part {
            Part::Value(field) => Some(field.clone()),
            _ => None,
        });
        let values = found.iter().skip(1).flatten().map(|value| {
            let value = value.as_str().trim();
            value.to_owned()
        });
        Some(
            fields
                .zip(values)
                .map(|(field, value)| match value.trim_start_matches('0') {
                    number if field == Field::TRACK || field == Field::DISC => {
                        (field, number.to_owned())
                    }
                    _ => (field, value),
                })
                .collect(),
        )
    }

    /// Nothing when one of the fields it needs is empty.
    pub fn name(&self, fields: &Fields) -> Option<String> {
        let mut name = String::new();
        for part in &self.parts {
            match part {
                Part::Text(text) => name += text,
                Part::Value(field) => {
                    let value = fields.get(field).filter(|value| !value.is_empty())?;
                    if *field == Field::TRACK {
                        let number = value.split('/').next()?.trim();
                        name += &format!("{number:0>2}");
                    } else if *field == Field::DISC {
                        name += value.split('/').next()?.trim();
                    } else {
                        name += &value.replace(LIST_SEPARATOR, ", ");
                    }
                }
                Part::Anything => {}
            }
        }
        Some(safe_filename(&name))
    }
}

fn expression_of(parts: &[Part]) -> Option<Regex> {
    let mut expression = String::from("^");
    for part in parts {
        match part {
            Part::Text(text) => {
                let words: Vec<String> = text.split_whitespace().map(regex::escape).collect();
                let spaced = |at: bool| if at { r"\s*" } else { "" };
                expression += spaced(text.starts_with(char::is_whitespace));
                expression += &words.join(r"\s+");
                expression += spaced(!words.is_empty() && text.ends_with(char::is_whitespace));
            }
            Part::Value(field) => {
                expression += match *field {
                    _ if [Field::TRACK, Field::DISC].contains(field) => r"(\d{1,3})",
                    _ if *field == Field::DATE => r"(\d{4}(?:-\d{2}){0,2})",
                    _ => "([^/]+?)",
                };
            }
            Part::Anything => expression += "[^/]*?",
        }
    }
    Regex::new(&(expression + "$")).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_read_and_written_by_the_same_pattern() {
        let pattern = Pattern::new("{track} - {artist} - {title}");
        let read = pattern
            .read(Path::new("/m/03 - AC DC - T.N.T. - Live.mp3"))
            .unwrap();
        assert_eq!(read[&Field::TRACK], "3");
        assert_eq!(read[&Field::ARTIST], "AC DC");
        assert_eq!(read[&Field::TITLE], "T.N.T. - Live");
        assert_eq!(pattern.name(&read).unwrap(), "03 - AC DC - T.N.T. - Live");
        assert_eq!(pattern.read(Path::new("/m/Someone - Song.mp3")), None);
        assert_eq!(pattern.name(&Fields::new()), None);

        let folders = Pattern::new("{artist}/{date} {album}/{track} {title}");
        let read = folders
            .read(Path::new("/m/Band/1999 First/1 Song.flac"))
            .unwrap();
        assert_eq!(
            (read[&Field::DATE].as_str(), read[&Field::ALBUM].as_str()),
            ("1999", "First")
        );
    }

    #[test]
    fn the_pattern_is_guessed_from_the_names() {
        let guess = |names: &[&str]| Pattern::guess(names.iter().map(Path::new));
        assert_eq!(guess(&["01. One.mp3", "02. Two.mp3"]), "{track}. {title}");
        assert_eq!(guess(&["01. One.mp3", "A - Two.mp3"]), "{artist} - {title}");
    }
}
