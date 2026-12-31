use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use adrenaline::editing::draft::{Draft, SongDraft};
use adrenaline::editing::lookup::Match;
use adrenaline::editing::patterns::Pattern;
use adrenaline::files::name_of;
use adrenaline::library::fields::Field;

use crate::wording::song_count;
use crate::{EditorField, EditorSong, PatternUse};

const DIFFERENT: &str = "Different in each song";
const NARROW: [Field; 3] = [Field::DATE, Field::TRACK, Field::DISC];
const LISTS: [Field; 3] = [Field::ARTIST, Field::ALBUM_ARTIST, Field::GENRE];

#[derive(Debug, Clone, PartialEq)]
pub struct Editing {
    pub(super) origin: Origin,
    pub(super) draft: Draft,
    pub(super) chosen: BTreeSet<usize>,
    pub(super) anchor: usize,
    pub(super) fields: Vec<Field>,
    pub(super) note: String,
    pub(super) warned_on_closing: bool,
    pub matches: Vec<Match>,
    pub tools_place: (f32, f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Library,
    Inbox,
}

impl Editing {
    pub fn new(origin: Origin, songs: Vec<SongDraft>, note: String) -> Self {
        let mut editing = Self {
            origin,
            chosen: (0..songs.len()).collect(),
            draft: Draft::new(songs),
            anchor: 0,
            fields: Vec::new(),
            note,
            warned_on_closing: false,
            matches: Vec::new(),
            tools_place: (0.0, 0.0),
        };
        editing.show_fields();
        editing
    }

    pub fn show_fields(&mut self) {
        self.fields = Field::MAIN.to_vec();
        self.fields.extend(self.draft.other_fields(&self.chosen));
    }

    pub fn chosen_paths(&self) -> Vec<PathBuf> {
        let songs = self.draft.chosen(&self.chosen);
        songs.map(|song| song.path.clone()).collect()
    }

    pub fn chosen_songs(&self) -> impl Iterator<Item = &SongDraft> {
        self.draft.chosen(&self.chosen)
    }

    pub fn song_at(&self, path: &Path) -> Option<&SongDraft> {
        self.draft.songs().get(self.draft.position(path)?)
    }

    pub fn only_song(&self) -> Option<&SongDraft> {
        let mut songs = self.draft.chosen(&self.chosen);
        songs.next().filter(|_| self.chosen.len() == 1)
    }

    pub fn choose(&mut self, row: usize, toggle: bool, extend: bool) {
        if extend {
            let (from, to) = (self.anchor.min(row), self.anchor.max(row));
            self.chosen = (from..=to).collect();
        } else if toggle && self.chosen.len() > 1 && self.chosen.contains(&row) {
            self.chosen.remove(&row);
        } else {
            if !toggle {
                self.chosen.clear();
            }
            self.chosen.insert(row);
        }
        if !extend {
            self.anchor = row;
        }
        self.show_fields();
    }

    pub fn step(&mut self, by: isize) {
        let last = self.draft.songs().len().saturating_sub(1);
        let row = match (self.chosen.len(), by) {
            (1, _) => self.anchor.saturating_add_signed(by).min(last),
            (_, 1) => 0,
            _ => last,
        };
        self.choose(row, false, false);
    }

    pub fn rows(&self, fields: &[Field]) -> Vec<EditorField> {
        let changed = self.draft.changed_fields(&self.chosen);
        let row = |field| self.field(field, changed.contains(field));
        fields.iter().map(row).collect()
    }

    fn field(&self, field: &Field, changed: bool) -> EditorField {
        let shared = self.draft.shared(&self.chosen, field);
        let hint = match shared {
            None if NARROW.contains(field) => "Differs",
            None => DIFFERENT,
            Some(_) if LISTS.contains(field) => "Separate several with ;",
            Some(_) => "",
        };
        EditorField {
            label: field.label().into(),
            value: shared.unwrap_or_default().into(),
            hint: hint.into(),
            changed,
            long: field.is_long(),
            fixed: field.is_data(),
        }
    }

    pub fn song(&self, row: usize) -> EditorSong {
        let song = &self.draft.songs()[row];
        let name = song.name();
        let title = match song.value(&Field::TITLE) {
            "" => name.as_str(),
            title => title,
        };
        EditorSong {
            title: title.into(),
            changed: song.is_changed(),
            renamed: song.is_renamed(),
            chosen: self.chosen.contains(&row),
            name: name.into(),
        }
    }

    pub fn heading(&self) -> String {
        match self.only_song() {
            Some(song) => match song.value(&Field::TITLE) {
                "" => song.name(),
                title => title.to_owned(),
            },
            None => song_count(self.chosen.len()),
        }
    }

    pub fn note(&self) -> String {
        let total = self.draft.songs().len();
        match (self.chosen.len(), total) {
            _ if !self.note.is_empty() => self.note.clone(),
            (1, 1) => name_of(&self.draft.songs()[0].path),
            (1, _) => format!("{} of {total}", self.anchor + 1),
            (chosen, _) if chosen == total => {
                "Edits go to all of them. Click one to edit it alone.".into()
            }
            _ => format!("Edits go to the chosen ones, out of {total}."),
        }
    }

    pub fn pattern_result(&self, pattern_use: PatternUse, pattern: &str) -> String {
        let pattern = Pattern::new(pattern);
        let songs = || self.draft.chosen(&self.chosen);
        match pattern_use {
            PatternUse::None => String::new(),
            PatternUse::Read => {
                let fitting: Vec<_> = songs()
                    .filter_map(|song| pattern.read(&song.path))
                    .collect();
                let Some(first) = fitting.first() else {
                    return "No file name looks like that.".into();
                };
                let mut parts: Vec<String> = first
                    .iter()
                    .map(|(field, value)| format!("{}: {value}", field.label()))
                    .collect();
                if fitting.len() < self.chosen.len() {
                    parts.insert(
                        0,
                        format!("Fits {} of {}", fitting.len(), self.chosen.len()),
                    );
                }
                parts.join(" · ")
            }
            PatternUse::Rename => {
                let names: Vec<String> = songs()
                    .filter_map(|song| pattern.name(song.fields()))
                    .collect();
                let missing = self.chosen.len() - names.len();
                match (names.first(), missing) {
                    (None, _) => "These songs lack the details for that.".into(),
                    (Some(name), 0) => name.clone(),
                    (Some(name), _) => format!("{name} · {missing} lack the details and stay"),
                }
            }
        }
    }
}
