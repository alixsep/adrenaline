use std::path::PathBuf;

use adrenaline::editing::draft::Tool;
use adrenaline::editing::lookup::SERVICE;
use adrenaline::editing::patterns::Pattern;
use adrenaline::library::fields::Field;
use slint::ComponentHandle;

use crate::editor::editing::{Editing, Origin};
use crate::menus::{Action, Subject, line};
use crate::session::Session;
use crate::{Editor, PatternUse};

impl Session {
    pub fn use_tool(&self, tool: Tool) {
        self.choose_songs_to_edit(|editing| {
            editing.draft.use_tool(&editing.chosen, tool);
            editing.show_fields();
        });
    }

    pub fn revert_chosen(&self) {
        self.choose_songs_to_edit(|editing| {
            editing.draft.revert(&editing.chosen);
            editing.show_fields();
        });
    }

    pub fn offer_tools(&self, x: f32, y: f32) {
        let mut can_rename = false;
        if let Some(editing) = self.editing.borrow_mut().as_mut() {
            can_rename = editing.origin == Origin::Library;
            editing.tools_place = (x, y);
        }
        let mut lines = vec![
            line("Look up online", Action::LookUp).hinted(SERVICE),
            line(
                "Fill in from file names",
                Action::UsePattern(PatternUse::Read),
            ),
        ];
        if can_rename {
            lines.push(line("Rename files", Action::UsePattern(PatternUse::Rename)));
        }
        lines.extend([
            line(
                "Number tracks in this order",
                Action::UseTool(Tool::NumberTracks),
            )
            .separated(),
            line("Remove website ads", Action::UseTool(Tool::RemoveAds)),
            line("Capitalise Every Word", Action::UseTool(Tool::Capitalise)),
            line(
                "Swap title and artist",
                Action::UseTool(Tool::SwapTitleAndArtist),
            ),
            line("Put these songs back", Action::RevertSongs).separated(),
        ]);
        self.open_menu(lines, Subject::default(), (x, y));
    }

    pub fn offer_fields(&self, x: f32, y: f32) {
        let editing = self.editing.borrow();
        let Some(editing) = editing.as_ref() else {
            return;
        };
        let missing = Field::usual().filter(|field| !editing.fields.contains(field));
        let mut lines = vec![line("Another name", Action::NameField)];
        lines.extend(missing.enumerate().map(|(index, field)| {
            line(field.label(), Action::AddField(field)).separated_if(index == 0)
        }));
        self.open_menu(lines, Subject::default(), (x, y));
    }

    pub fn name_field(&self) {
        if let Some(app) = self.app.upgrade() {
            app.global::<Editor>().set_naming_field(true);
        }
    }

    pub fn add_field(&self, field: Field) {
        let mut place = 0;
        self.choose_songs_to_edit(|editing| {
            let known = editing.fields.iter().position(|known| *known == field);
            place = known.unwrap_or(editing.fields.len());
            if known.is_none() {
                editing.fields.push(field);
            }
        });
        if let Some(app) = self.app.upgrade() {
            app.global::<Editor>().set_new_field(place as i32);
        }
    }

    pub fn open_pattern(&self, pattern_use: PatternUse) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let paths = self.editing.borrow().as_ref().map(Editing::chosen_paths);
        app.global::<Editor>().set_pattern_use(pattern_use);
        if let Some(paths) = paths.filter(|_| pattern_use != PatternUse::None) {
            self.show_pattern(Pattern::guess(paths.iter().map(PathBuf::as_path)));
        }
    }

    pub fn show_pattern(&self, pattern: &str) {
        let editing = self.editing.borrow();
        if let (Some(app), Some(editing)) = (self.app.upgrade(), editing.as_ref()) {
            let editor = app.global::<Editor>();
            let result = editing.pattern_result(editor.get_pattern_use(), pattern);
            editor.set_pattern(pattern.into());
            editor.set_pattern_result(result.into());
        }
    }

    pub fn apply_pattern(&self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let editor = app.global::<Editor>();
        let pattern = Pattern::new(&editor.get_pattern());
        let is_reading = editor.get_pattern_use() == PatternUse::Read;
        self.choose_songs_to_edit(|editing| match is_reading {
            true => editing.draft.read_names(&editing.chosen, &pattern),
            false => editing.draft.rename(&editing.chosen, &pattern),
        });
        self.open_pattern(PatternUse::None);
    }
}
