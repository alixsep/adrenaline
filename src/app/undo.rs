use adrenaline::checkup::approvals::Approval;
use adrenaline::playlists::Playlist;

use crate::editor::editing::Editing;
use crate::session::Session;

const MOST_STEPS: usize = 50;

#[derive(Debug, PartialEq)]
pub enum UndoStep {
    Playlist(Playlist),
    Files(i64),
    Edits(Box<Editing>),
    Approvals(Vec<Approval>),
}

impl Session {
    pub fn remember_for_undo(&self, step: UndoStep) {
        let mut steps = self.undo_steps.borrow_mut();
        steps.push(step);
        if steps.len() > MOST_STEPS {
            steps.remove(0);
        }
    }

    /// What was done a moment ago is undone at once. Changes to files from before that are asked about,
    /// since nothing on the screen tells what they were.
    pub fn undo_by_key(&self) {
        let batch = match self.undo_steps.borrow().last() {
            Some(&UndoStep::Files(batch)) if !self.offers_undo() => Some(batch),
            _ => None,
        };
        let Some(batch) = batch else {
            self.undo();
            return;
        };
        let known = self.with_store("undo", |store| store.batches());
        let batch = known.into_iter().flatten().find(|known| known.id == batch);
        if let Some(batch) = batch {
            self.ask_to_undo(&batch);
        }
    }

    pub fn undo(&self) {
        if self.is_busy() {
            return;
        }
        let step = self.undo_steps.borrow_mut().pop();
        match step {
            Some(UndoStep::Playlist(playlist)) => self.restore_playlist(&playlist),
            Some(UndoStep::Files(batch)) => self.undo_files(batch),
            Some(UndoStep::Edits(editing)) => self.restore_edits(*editing),
            Some(UndoStep::Approvals(approvals)) => self.withdraw(&approvals),
            None => {}
        }
    }

    fn restore_playlist(&self, playlist: &Playlist) {
        self.with_store("undo", |store| store.save_playlist(playlist));
        self.reload_playlists();
        self.refresh_songs();
        self.notify(&format!("{} is back as it was", playlist.name));
    }
}
