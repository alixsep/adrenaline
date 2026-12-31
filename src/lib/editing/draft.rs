use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::cleanup;
use super::patterns::Pattern;
use crate::library::fields::{Field, Fields};
use crate::library::tags::{CoverEdit, TagEdit, title_from_filename};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongDraft {
    pub path: PathBuf,
    before: Fields,
    now: Fields,
    name: Option<String>,
    cover: Option<CoverEdit>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongEdit {
    pub path: PathBuf,
    pub tags: TagEdit,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    NumberTracks,
    RemoveAds,
    Capitalise,
    SwapTitleAndArtist,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Draft {
    songs: Vec<SongDraft>,
}

impl SongDraft {
    pub fn new(path: PathBuf, fields: Fields) -> Self {
        Self {
            path,
            now: fields.clone(),
            before: fields,
            name: None,
            cover: None,
        }
    }

    pub fn value(&self, field: &Field) -> &str {
        self.now.get(field).map_or("", String::as_str)
    }

    pub fn set(&mut self, field: &Field, value: &str) {
        if value.trim() == self.before.get(field).map_or("", |before| before.trim()) {
            match self.before.get(field) {
                Some(before) => self.now.insert(field.clone(), before.clone()),
                None => self.now.remove(field),
            };
        } else {
            self.now.insert(field.clone(), value.to_owned());
        }
    }

    pub fn name(&self) -> String {
        let unchanged = || title_from_filename(&self.path);
        self.name.clone().unwrap_or_else(unchanged)
    }

    pub fn rename(&mut self, name: &str) {
        let is_new = !name.trim().is_empty() && name != title_from_filename(&self.path);
        self.name = is_new.then(|| name.to_owned());
    }

    pub fn cover(&self) -> Option<&CoverEdit> {
        self.cover.as_ref()
    }

    pub fn is_renamed(&self) -> bool {
        self.name.is_some()
    }

    pub fn is_changed(&self) -> bool {
        self.is_renamed() || self.cover.is_some() || self.now != self.before
    }

    pub fn fields(&self) -> &Fields {
        &self.now
    }

    pub fn apply(&mut self, edit: &TagEdit) {
        for (field, value) in &edit.fields {
            self.set(field, value);
        }
        if edit.cover.is_some() {
            self.cover.clone_from(&edit.cover);
        }
    }

    fn is_field_changed(&self, field: &Field) -> bool {
        let before = self.before.get(field).map_or("", String::as_str);
        before != self.value(field)
    }

    fn tag_edit(&self) -> TagEdit {
        let fields: BTreeSet<&Field> = self.before.keys().chain(self.now.keys()).collect();
        let changed = fields
            .into_iter()
            .filter(|field| self.is_field_changed(field));
        TagEdit {
            fields: changed
                .map(|field| (field.clone(), self.value(field).trim().to_owned()))
                .collect(),
            cover: self.cover.clone(),
        }
    }
}

impl Draft {
    pub fn new(songs: Vec<SongDraft>) -> Self {
        Self { songs }
    }

    pub fn songs(&self) -> &[SongDraft] {
        &self.songs
    }

    pub fn position(&self, path: &Path) -> Option<usize> {
        self.songs.iter().position(|song| song.path == path)
    }

    pub fn apply(&mut self, row: usize, edit: &TagEdit) {
        self.songs[row].apply(edit);
    }

    pub fn chosen<'a>(&'a self, rows: &'a BTreeSet<usize>) -> impl Iterator<Item = &'a SongDraft> {
        rows.iter().filter_map(|&row| self.songs.get(row))
    }

    pub fn for_each(&mut self, rows: &BTreeSet<usize>, mut change: impl FnMut(&mut SongDraft)) {
        for &row in rows {
            if let Some(song) = self.songs.get_mut(row) {
                change(song);
            }
        }
    }

    /// Fields beyond the main ones, known ones first.
    pub fn other_fields(&self, rows: &BTreeSet<usize>) -> Vec<Field> {
        let fields: BTreeSet<&Field> = self
            .chosen(rows)
            .flat_map(|song| song.before.keys().chain(song.now.keys()))
            .filter(|field| !Field::MAIN.contains(field))
            .collect();
        let mut fields: Vec<Field> = fields.into_iter().cloned().collect();
        fields.sort_by_key(|field| (field.is_data(), field.position()));
        fields
    }

    /// The value all chosen songs have in common, or nothing when they differ.
    pub fn shared<'a>(&'a self, rows: &'a BTreeSet<usize>, field: &Field) -> Option<&'a str> {
        let mut values = self.chosen(rows).map(|song| song.value(field));
        let first = values.next().unwrap_or_default();
        values.all(|value| value == first).then_some(first)
    }

    pub fn changed_fields(&self, rows: &BTreeSet<usize>) -> BTreeSet<Field> {
        let changed = self.chosen(rows).filter(|song| song.now != song.before);
        changed
            .flat_map(|song| song.tag_edit().fields.into_keys())
            .collect()
    }

    pub fn set(&mut self, rows: &BTreeSet<usize>, field: &Field, value: &str) {
        self.for_each(rows, |song| song.set(field, value));
    }

    pub fn revert_field(&mut self, rows: &BTreeSet<usize>, field: &Field) {
        self.for_each(rows, |song| {
            let before = song.before.get(field).cloned().unwrap_or_default();
            song.set(field, &before);
        });
    }

    pub fn set_cover(&mut self, rows: &BTreeSet<usize>, cover: &CoverEdit) {
        self.for_each(rows, |song| song.cover = Some(cover.clone()));
    }

    pub fn revert(&mut self, rows: &BTreeSet<usize>) {
        self.for_each(rows, |song| {
            *song = SongDraft::new(song.path.clone(), std::mem::take(&mut song.before));
        });
    }

    pub fn changed_count(&self) -> usize {
        self.songs.iter().filter(|song| song.is_changed()).count()
    }

    pub fn edits(&self) -> Vec<SongEdit> {
        let changed = self.songs.iter().filter(|song| song.is_changed());
        changed
            .map(|song| SongEdit {
                path: song.path.clone(),
                tags: song.tag_edit(),
                name: song.name.clone(),
            })
            .collect()
    }

    pub fn use_tool(&mut self, rows: &BTreeSet<usize>, tool: Tool) {
        let total = rows.len();
        let mut number = 0;
        self.for_each(rows, |song| match tool {
            Tool::NumberTracks => {
                number += 1;
                song.set(&Field::TRACK, &format!("{number}/{total}"));
            }
            Tool::RemoveAds => {
                for (field, value) in song.now.clone() {
                    if let Some(clean) = cleanup::without_ads(&field, &value) {
                        song.set(&field, &clean);
                    }
                }
            }
            Tool::Capitalise => {
                for field in [
                    Field::TITLE,
                    Field::ARTIST,
                    Field::ALBUM,
                    Field::ALBUM_ARTIST,
                ] {
                    song.set(&field, &cleanup::capitalised(song.value(&field)));
                }
            }
            Tool::SwapTitleAndArtist => {
                let (title, artist) = (
                    song.value(&Field::TITLE).to_owned(),
                    song.value(&Field::ARTIST).to_owned(),
                );
                song.set(&Field::TITLE, &artist);
                song.set(&Field::ARTIST, &title);
            }
        });
    }

    pub fn read_names(&mut self, rows: &BTreeSet<usize>, pattern: &Pattern) {
        self.for_each(rows, |song| {
            for (field, value) in pattern.read(&song.path).unwrap_or_default() {
                song.set(&field, &value);
            }
        });
    }

    pub fn rename(&mut self, rows: &BTreeSet<usize>, pattern: &Pattern) {
        self.for_each(rows, |song| {
            if let Some(name) = pattern.name(&song.now) {
                song.rename(&name);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> Draft {
        let song = |name: &str, title: &str| {
            let fields = Fields::from([
                (Field::TITLE, title.to_owned()),
                (Field::ALBUM, "Album".to_owned()),
                (Field::COMMENT, "from site.com".to_owned()),
            ]);
            SongDraft::new(name.into(), fields)
        };
        Draft::new(vec![song("/m/01 One.mp3", "a"), song("/m/02 Two.mp3", "b")])
    }

    #[test]
    fn only_what_really_changed_is_saved() {
        let mut draft = draft();
        let (both, first) = (BTreeSet::from([0, 1]), BTreeSet::from([0]));
        assert_eq!(draft.shared(&both, &Field::ALBUM), Some("Album"));
        assert_eq!(draft.shared(&both, &Field::TITLE), None);

        draft.set(&both, &Field::ALBUM, "Other");
        draft.set(&both, &Field::ALBUM, "Album");
        draft.set(&both, &Field::GENRE, "Rock");
        draft.set(&both, &Field::GENRE, "");
        assert_eq!(draft.edits(), []);

        draft.set(&first, &Field::GENRE, "Rock");
        let edits = draft.edits();
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].tags, TagEdit::default().with(Field::GENRE, "Rock"));
        draft.revert(&both);
        assert_eq!(draft.changed_count(), 0);
    }

    #[test]
    fn tools_change_every_chosen_song() {
        let mut draft = draft();
        let both = BTreeSet::from([0, 1]);
        draft.read_names(&both, &Pattern::new("{track} {title}"));
        draft.use_tool(&both, Tool::RemoveAds);
        draft.use_tool(&both, Tool::NumberTracks);
        draft.rename(&both, &Pattern::new("{track}. {title}"));
        let second = &draft.edits()[1];
        assert_eq!(second.name.as_deref(), Some("02. Two"));
        let expected = TagEdit::default()
            .with(Field::TITLE, "Two")
            .with(Field::TRACK, "2/2")
            .with(Field::COMMENT, "");
        assert_eq!(second.tags, expected);
    }
}
