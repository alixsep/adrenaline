mod cover;
pub mod editing;
pub mod lookup;
mod tools;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use adrenaline::checkup::inbox::suggested_edit;
use adrenaline::domain::track::Track;
use adrenaline::editing::draft::SongDraft;
use adrenaline::editing::patterns::Pattern;
use adrenaline::editing::plan;
use adrenaline::library::fields::Field;
use adrenaline::library::tags::{CoverEdit, TagEdit, read_fields};
use rayon::prelude::*;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::editor::cover::choose_cover;
use crate::editor::editing::{Editing, Origin};
use crate::session::{Session, with_session};
use crate::undo::UndoStep;
use crate::wording::song_count;
use crate::{App, Editor, Page, PatternUse, Shell};

const SONGS_READ_AT_ONCE: usize = 200;

impl Session {
    pub fn connect_editor(self: &Rc<Self>, app: &App) {
        let editor = app.global::<Editor>();
        editor.on_save(self.on(Self::save_edits));
        editor.on_cancel(self.on(Self::discard_edits));
        editor.on_choose_cover(self.on(|_| choose_cover()));
        editor.on_remove_cover(self.on(|session| session.change_cover(CoverEdit::Remove)));
        editor.on_choose_all(self.on(|session| {
            session.choose_songs_to_edit(|editing| {
                editing.chosen = (0..editing.draft.songs().len()).collect();
                editing.show_fields();
            });
        }));
        let session = self.clone();
        editor.on_choose(move |row, toggle, extend| {
            session.focus_keys();
            session.choose_songs_to_edit(|editing| editing.choose(row as usize, toggle, extend));
        });
        editor.on_step(self.on_value(|session, by| {
            session.choose_songs_to_edit(|editing| editing.step(by as isize));
        }));
        let session = self.clone();
        editor.on_edited(move |row, text| {
            session.change_draft(|editing| {
                let field = editing.fields[row as usize].clone();
                editing.draft.set(&editing.chosen, &field, &text);
            });
        });
        editor.on_revert(self.on_row(|session, row| {
            session.change_draft(|editing| {
                let field = editing.fields[row].clone();
                editing.draft.revert_field(&editing.chosen, &field);
            });
        }));
        editor.on_remove_field(self.on_row(|session, row| {
            session.change_draft(|editing| {
                let field = editing.fields[row].clone();
                editing.draft.set(&editing.chosen, &field, "");
                let changed = editing.draft.changed_fields(&editing.chosen);
                if !changed.contains(&field) {
                    editing.fields.remove(row);
                }
            });
            session.show_editor();
        }));
        editor.on_file_name_edited(self.on_text(|session, name| {
            session.change_draft(|editing| {
                editing
                    .draft
                    .for_each(&editing.chosen, |song| song.rename(name));
            });
        }));
        editor.on_add_field(self.on_text(|session, name| match Field::from_label(name) {
            Some(field) => session.add_field(field),
            None => session.notify("A field name cannot be empty or contain = or :"),
        }));
        editor.on_add_field_menu(self.on_point(Self::offer_fields));
        editor.on_tools_menu(self.on_point(Self::offer_tools));
        editor.on_pattern_edited(self.on_text(Self::show_pattern));
        editor.on_apply_pattern(self.on(Self::apply_pattern));
        editor.on_close_pattern(self.on(|session| session.open_pattern(PatternUse::None)));
        let places: Vec<SharedString> = Pattern::places().map(Into::into).collect();
        editor.set_places(ModelRc::new(VecModel::from(places)));
    }

    pub fn edit_songs(&self, songs: &[Arc<Track>]) {
        self.edit_songs_with_note(songs, "");
    }

    pub fn edit_songs_with_note(&self, songs: &[Arc<Track>], note: &str) {
        self.edit_library(songs, |_| TagEdit::default(), note);
    }

    pub fn fill_in(&self, song: &Arc<Track>, note: &str) {
        self.edit_library(
            std::slice::from_ref(song),
            |song| suggested_edit(&song.path, &song.tags),
            note,
        );
    }

    fn edit_library(&self, songs: &[Arc<Track>], suggest: fn(&Track) -> TagEdit, note: &str) {
        let songs = songs
            .iter()
            .map(|song| (song.path.clone(), suggest(song)))
            .collect();
        self.start_editing(Origin::Library, songs, note.to_owned());
    }

    /// Reads the fields of these songs and opens them with the suggested edits made.
    pub fn start_editing(&self, origin: Origin, songs: Vec<(PathBuf, TagEdit)>, note: String) {
        if self.has_unsaved_edits() {
            self.show_page(Page::Editor);
            self.notify("Save or discard these edits first.");
            return;
        }
        if songs.len() > SONGS_READ_AT_ONCE {
            self.notify(&format!("Reading {}…", song_count(songs.len())));
        }
        std::thread::spawn(move || {
            let total = songs.len();
            let drafts: Vec<SongDraft> = songs
                .into_par_iter()
                .filter_map(|(path, edit)| {
                    let fields = read_fields(&path).ok()?;
                    let mut song = SongDraft::new(path, fields);
                    song.apply(&edit);
                    Some(song)
                })
                .collect();
            let unread = total - drafts.len();
            let editing = (!drafts.is_empty()).then(|| Editing::new(origin, drafts, note));
            with_session(move |session| {
                session.dismiss_notice();
                if let Some(editing) = editing {
                    session.open_editor(editing);
                }
                if unread > 0 {
                    session.notify(&format!("{} could not be read", song_count(unread)));
                }
            });
        });
    }

    fn has_unsaved_edits(&self) -> bool {
        let is_unsaved = |editing: &Editing| editing.draft.changed_count() > 0;
        self.editing.borrow().as_ref().is_some_and(is_unsaved)
    }

    pub fn close_untouched_editor(&self) {
        if !self.has_unsaved_edits() && self.editing.take().is_some() {
            self.leave_editor();
        }
    }

    fn open_editor(&self, editing: Editing) {
        *self.editing.borrow_mut() = Some(editing);
        self.places.set("editor", 0.0);
        self.places.set("editor songs", 0.0);
        self.open_pattern(PatternUse::None);
        self.show_editor();
        self.show_page(Page::Editor);
        self.focus_keys();
    }

    fn show_page(&self, page: Page) {
        self.close_deck();
        if let Some(app) = self.app.upgrade() {
            let shell = app.global::<Shell>();
            if shell.get_page() != page {
                shell.invoke_toggle(page);
            }
        }
    }

    pub fn choose_songs_to_edit(&self, choose: impl FnOnce(&mut Editing)) {
        if let Some(editing) = self.editing.borrow_mut().as_mut() {
            choose(editing);
        }
        self.show_editor();
    }

    fn change_draft(&self, change: impl FnOnce(&mut Editing)) {
        if let Some(editing) = self.editing.borrow_mut().as_mut() {
            change(editing);
        }
        self.show_changes();
    }

    /// Shows everything anew, for when other songs or fields come into view.
    fn show_editor(&self) {
        let editing = self.editing.borrow();
        let (Some(app), Some(editing)) = (self.app.upgrade(), editing.as_ref()) else {
            return;
        };
        let editor = app.global::<Editor>();
        let songs = (0..editing.draft.songs().len()).map(|row| editing.song(row));
        let shown = editor.get_songs();
        if shown.row_count() == songs.len() {
            songs
                .enumerate()
                .for_each(|(row, song)| show_row(&shown, row, song));
        } else {
            editor.set_songs(ModelRc::new(VecModel::from_iter(songs)));
        }
        let mut main = editing.rows(&editing.fields);
        let more = main.split_off(Field::MAIN.len());
        editor.set_main(ModelRc::new(VecModel::from(main)));
        editor.set_more(ModelRc::new(VecModel::from(more)));
        editor.set_naming_field(false);
        editor.set_new_field(-1);
        editor.set_open(true);
        self.show_draft_cover(editing);
        self.show_summary(&app, editing);
    }

    fn show_changes(&self) {
        let editing = self.editing.borrow();
        let (Some(app), Some(editing)) = (self.app.upgrade(), editing.as_ref()) else {
            return;
        };
        let editor = app.global::<Editor>();
        let (main, more) = (editor.get_main(), editor.get_more());
        for (row, field) in editing.rows(&editing.fields).into_iter().enumerate() {
            match row.checked_sub(Field::MAIN.len()) {
                None => show_row(&main, row, field),
                Some(row) => show_row(&more, row, field),
            }
        }
        let songs = editor.get_songs();
        for &row in &editing.chosen {
            show_row(&songs, row, editing.song(row));
        }
        self.show_summary(&app, editing);
    }

    fn show_summary(&self, app: &App, editing: &Editing) {
        let editor = app.global::<Editor>();
        editor.set_heading(editing.heading().into());
        editor.set_note(editing.note().into());
        editor.set_changed(editing.draft.changed_count() as i32);
        let renameable = editing
            .only_song()
            .filter(|_| editing.origin == Origin::Library);
        editor.set_can_rename(renameable.is_some());
        editor.set_renamed(renameable.is_some_and(SongDraft::is_renamed));
        editor.set_file_name(renameable.map(SongDraft::name).unwrap_or_default().into());
    }

    pub fn edit_song_in_draft(&self, path: &Path, edit: &TagEdit) {
        let mut row = None;
        self.change_draft(|editing| {
            row = editing.draft.position(path);
            if let Some(row) = row {
                editing.draft.apply(row, edit);
            }
        });
        let editing = self.editing.borrow();
        if let (Some(app), Some(editing), Some(row)) = (self.app.upgrade(), editing.as_ref(), row) {
            let songs = app.global::<Editor>().get_songs();
            show_row(&songs, row, editing.song(row));
            if edit.cover.is_some() && editing.chosen.contains(&row) {
                self.show_draft_cover(editing);
            }
        }
    }

    fn discard_edits(&self) {
        let Some(editing) = self.editing.take() else {
            return;
        };
        self.leave_editor();
        if editing.draft.changed_count() > 0 {
            self.remember_for_undo(UndoStep::Edits(Box::new(editing)));
            self.notify_with("Edits discarded", "Undo");
        }
    }

    pub fn restore_edits(&self, editing: Editing) {
        self.open_editor(editing);
    }

    /// Unsaved edits hold the window open once.
    pub fn may_close(&self) -> bool {
        let is_waiting = |editing: &&mut Editing| {
            !editing.warned_on_closing && editing.draft.changed_count() > 0
        };
        let mut editing = self.editing.borrow_mut();
        let Some(waiting) = editing.as_mut().filter(is_waiting) else {
            return true;
        };
        waiting.warned_on_closing = true;
        drop(editing);
        self.show_page(Page::Editor);
        self.notify("Your edits are not saved. Close again to drop them.");
        false
    }

    fn leave_editor(&self) {
        self.lookup.take();
        if let Some(app) = self.app.upgrade() {
            app.global::<Editor>().set_open(false);
            app.global::<Editor>().set_changed(0);
            app.global::<Shell>().invoke_uncover(Page::Editor);
        }
        self.focus_keys();
    }

    fn save_edits(&self) {
        if self.is_busy() {
            self.notify("Wait until the current change is finished.");
            return;
        }
        let editing = self.editing.take();
        let Some(editing) = editing else { return };
        let edits = editing.draft.edits();
        let Some(first) = edits.first() else {
            *self.editing.borrow_mut() = Some(editing);
            return;
        };
        self.leave_editor();
        if editing.origin == Origin::Inbox {
            self.save_inbox_edit(&first.path, first.tags.clone());
            return;
        }
        let edited = match edits.len() {
            1 => editing.heading(),
            count => song_count(count),
        };
        let (catalog, rules) = (self.catalog(), self.rules());
        self.apply_changes(&format!("Edited {edited}"), move || {
            let library: Vec<&Track> = catalog.tracks().map(Arc::as_ref).collect();
            plan::plan(&library, &edits, &rules)
        });
    }
}

pub fn show_row<T: Clone + PartialEq + 'static>(model: &ModelRc<T>, row: usize, data: T) {
    if model.row_data(row).is_some_and(|shown| shown != data) {
        model.set_row_data(row, data);
    }
}
