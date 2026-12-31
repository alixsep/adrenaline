use std::path::PathBuf;

use adrenaline::editing::draft::SongDraft;
use adrenaline::library::artwork::{Thumbnail, embeddable};
use adrenaline::library::tags::{CoverEdit, read_cover};
use anyhow::anyhow;
use rayon::prelude::*;
use slint::ComponentHandle;

use crate::Editor;
use crate::covers::to_image;
use crate::dialogs::{self, Kind};
use crate::editor::editing::Editing;
use crate::session::{Session, with_session};

const PICTURES: Kind = Kind {
    name: "Pictures",
    extensions: &["jpg", "jpeg", "png", "webp"],
};
const COVER: f32 = 168.0;

impl Session {
    pub fn change_cover(&self, cover: CoverEdit) {
        self.choose_songs_to_edit(|editing| editing.draft.set_cover(&editing.chosen, &cover));
    }

    pub fn show_draft_cover(&self, editing: &Editing) {
        let mut covers = editing.draft.chosen(&editing.chosen).map(SongDraft::cover);
        let first = covers.next().flatten();
        if !covers.all(|cover| cover == first) {
            self.show_editor_cover(None, "Different covers");
            return;
        }
        match first {
            Some(CoverEdit::Replace(picture)) => {
                let cover = Thumbnail::from_cover(picture, self.cover_pixels());
                self.show_editor_cover(cover.as_ref(), "");
            }
            Some(CoverEdit::Remove) => self.show_editor_cover(None, ""),
            None => load_cover(editing.chosen_paths(), self.cover_pixels()),
        }
    }

    fn show_editor_cover(&self, cover: Option<&Thumbnail>, note: &str) {
        if let Some(app) = self.app.upgrade() {
            let editor = app.global::<Editor>();
            editor.set_has_cover(cover.is_some());
            editor.set_cover(cover.map(to_image).unwrap_or_default());
            editor.set_cover_note(note.into());
        }
    }

    fn cover_pixels(&self) -> u32 {
        let scale = self
            .app
            .upgrade()
            .map_or(1.0, |app| app.window().scale_factor());
        (COVER * scale).round() as u32
    }
}

pub fn load_cover(songs: Vec<PathBuf>, size: u32) {
    std::thread::spawn(move || {
        let first = songs.first().and_then(|song| read_cover(song));
        let is_shared = songs[1..].par_iter().all(|song| read_cover(song) == first);
        let thumbnail = first
            .filter(|_| is_shared)
            .and_then(|cover| Thumbnail::from_cover(&cover, size));
        with_session(move |session| {
            let is_still_wanted = session.editing.borrow().as_ref().is_some_and(|editing| {
                let mut chosen = editing.draft.chosen(&editing.chosen);
                editing.chosen_paths() == songs && chosen.all(|song| song.cover().is_none())
            });
            if is_still_wanted {
                let note = if is_shared { "" } else { "Different covers" };
                session.show_editor_cover(thumbnail.as_ref(), note);
            }
        });
    });
}

pub fn choose_cover() {
    dialogs::read_file(
        "Choose a cover",
        &PICTURES,
        |file| embeddable(std::fs::read(file)?).ok_or_else(|| anyhow!("it is not a picture")),
        |session, _, picture| session.change_cover(CoverEdit::Replace(picture.into())),
    );
}
