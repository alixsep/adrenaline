use std::sync::Arc;

use adrenaline::domain::track::Track;
use adrenaline::files::name_of;
use adrenaline::library::catalog::Catalog;
use adrenaline::library::journal::{ChangeError, Journal, Outcome, PlannedChange};
use adrenaline::library::scanner;
use slint::ComponentHandle;

use crate::Maintenance;
use crate::errors::report;
use crate::player::up_next::ids_of;
use crate::playlists::paths_of;
use crate::session::{Session, with_session};
use crate::undo::UndoStep;
use crate::wording::{counted, song_count};

impl Session {
    pub fn change_files(&self, verb: &str, changes: Vec<PlannedChange>) {
        if !changes.is_empty() && !self.is_busy() {
            let summary = format!("{verb} {}", song_count(changes.len()));
            self.apply_changes(&summary, move || changes);
        }
    }

    pub fn apply_changes(
        &self,
        summary: &str,
        plan: impl FnOnce() -> Vec<PlannedChange> + Send + 'static,
    ) {
        let recorded = summary.to_owned();
        self.run_file_task("Checking and copying", summary, move |journal| {
            let changes = plan();
            journal.apply(&recorded, &changes, show_progress(changes.len()))
        });
    }

    pub fn ask_to_delete(&self, songs: &[Arc<Track>]) {
        if songs.is_empty() || self.is_waiting_for_files() {
            return;
        }
        let kept = match self.settings.borrow().undo_days {
            0 => "whenever you like".to_owned(),
            days => format!("for up to {}", counted(days as usize, "day")),
        };
        let (what, which, deleted) = match songs {
            [song] => (
                format!("“{}”", song.tags.title),
                "The file leaves your music folder. You can bring it back",
                format!("Deleted “{}”", song.tags.title),
            ),
            _ => (
                song_count(songs.len()),
                "The files leave your music folder. You can bring them back",
                format!("Deleted {}", song_count(songs.len())),
            ),
        };
        let songs = songs.to_vec();
        self.ask(
            &format!("Delete {what}?"),
            &format!("{which} {kept}, under Changes to your files."),
            "Delete",
            move |session| session.delete(&deleted, &songs),
        );
    }

    fn delete(&self, summary: &str, songs: &[Arc<Track>]) {
        self.control(|player| player.take_out(&ids_of(songs)));
        let recorded = summary.to_owned();
        let paths = paths_of(songs);
        self.run_file_task("Deleting", summary, move |journal| {
            journal.delete(&recorded, &paths, show_progress(paths.len()))
        });
    }

    pub fn undo_files(&self, batch: i64) {
        self.undo_steps
            .borrow_mut()
            .retain(|step| *step != UndoStep::Files(batch));
        self.run_file_task(
            "Undoing",
            "Your files are back as they were",
            move |journal| journal.undo(batch),
        );
    }

    fn run_file_task(
        &self,
        activity: &str,
        when_done: &str,
        task: impl FnOnce(&mut Journal) -> Result<Outcome, ChangeError> + Send + 'static,
    ) {
        self.set_busy(activity);
        let library = self.library();
        let retention = self.settings.borrow().retention();
        let when_done = when_done.to_owned();
        std::thread::spawn(move || {
            let run = || -> anyhow::Result<(Outcome, Catalog)> {
                let mut store = library.store()?;
                let mut journal = Journal::new(&mut store, library.backups());
                let outcome = task(&mut journal)?;
                report("undo limits", journal.keep_within(retention));
                scanner::scan(&mut store)?;
                Ok((outcome, Catalog::new(store.tracks()?)))
            };
            let result = run();
            with_session(move |session| session.finish_file_task(result, &when_done));
        });
    }

    fn finish_file_task(&self, result: anyhow::Result<(Outcome, Catalog)>, when_done: &str) {
        self.set_busy("");
        let (outcome, catalog) = match result {
            Ok(finished) => finished,
            Err(error) => {
                self.notify(&format!("That did not finish: {error}."));
                return;
            }
        };
        self.inbox.borrow_mut().merge(Vec::new());
        self.replace_catalog(catalog);
        self.refresh_changes();
        if let Some(batch) = outcome.batch {
            self.remember_for_undo(UndoStep::Files(batch));
        }
        let action = outcome.batch.map_or("", |_| "Undo");
        let message = match outcome.failed.first() {
            Some((path, reason)) => {
                let name = name_of(path);
                let failed = song_count(outcome.failed.len());
                format!("{failed} left as before. {name}: {reason}.")
            }
            None => when_done.to_owned(),
        };
        self.notify_with(&message, action);
    }

    /// Tells why nothing happens while files are still being changed.
    pub fn is_waiting_for_files(&self) -> bool {
        let is_busy = self.is_busy();
        if is_busy {
            self.notify("Your files are still being changed. Try again in a moment");
        }
        is_busy
    }

    pub fn is_busy(&self) -> bool {
        self.app
            .upgrade()
            .is_none_or(|app| !app.global::<Maintenance>().get_busy().is_empty())
    }

    pub fn set_busy(&self, activity: &str) {
        if let Some(app) = self.app.upgrade() {
            app.global::<Maintenance>().set_busy(activity.into());
        }
    }
}

fn show_progress(total: usize) -> impl Fn(usize) {
    move |done| {
        with_session(move |session| session.set_busy(&format!("{done} of {total} done")));
    }
}
