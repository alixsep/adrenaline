use std::rc::Rc;

use adrenaline::files::name_of;
use adrenaline::library::journal::{Batch, ChangeError, Journal, RecordedChange};
use adrenaline::library::store::Store;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::errors::report;
use crate::session::{Session, with_session};
use crate::wording::{counted, file_size, time_since};
use crate::{App, Changes, RecordRow};

const NAMES_SHOWN: usize = 3;

impl Session {
    pub fn connect_changes(self: &Rc<Self>, app: &App) {
        let changes = app.global::<Changes>();
        changes.on_opened(self.on(Self::refresh_changes));
        changes.on_undo(self.on_row(|session, row| {
            let batch = session.changes.borrow().get(row).cloned();
            if let Some(batch) = batch {
                session.ask_to_undo(&batch);
            }
        }));
    }

    pub fn refresh_changes(&self) {
        let library = self.library();
        std::thread::spawn(move || {
            let read = || -> Result<_, ChangeError> {
                let mut store = library.store()?;
                let batches = store.batches()?;
                let rows = batches.iter().map(|batch| row(&store, batch));
                let rows = rows.collect::<Result<Vec<_>, _>>()?;
                let size = Journal::new(&mut store, library.backups()).size()?;
                Ok((batches, rows, size))
            };
            if let Some((batches, rows, size)) = report("changes", read()) {
                with_session(move |session| session.show_file_changes(batches, rows, size));
            }
        });
    }

    fn show_file_changes(&self, batches: Vec<Batch>, rows: Vec<RecordRow>, size: u64) {
        let (days, gigabytes) = {
            let settings = self.settings.borrow();
            (settings.undo_days, settings.undo_gigabytes)
        };
        let period = counted(days as usize, "day");
        let size = file_size(size);
        let summary = match (batches.is_empty(), days, gigabytes) {
            (true, 0, _) => "Whatever changes in your files shows up here.".into(),
            (true, ..) => format!("Whatever changes in your files shows up here for {period}."),
            (_, 0, 0) => format!("Undo them whenever you like. The originals take {size}."),
            (_, 0, _) => {
                format!("Undo them until the originals take {gigabytes} GB. Now they take {size}.")
            }
            (_, _, 0) => format!("Undo them for {period}. The originals take {size}."),
            _ => format!(
                "Undo them for {period}, or until the originals take {gigabytes} GB. Now they take {size}."
            ),
        };
        *self.changes.borrow_mut() = batches;
        if let Some(app) = self.app.upgrade() {
            app.global::<Changes>().set_summary(summary.into());
            app.global::<Changes>()
                .set_rows(ModelRc::new(VecModel::from(rows)));
        }
    }

    /// Only bringing back deleted songs takes nothing away, so it happens at once.
    pub fn ask_to_undo(&self, batch: &Batch) {
        if self.is_waiting_for_files() {
            return;
        }
        let id = batch.id;
        let Some(changes) = self.with_store("undo", |store| store.changes(id)) else {
            return;
        };
        if changes.iter().all(RecordedChange::is_deletion) {
            self.undo_files(id);
            return;
        }
        let files = match changes.len() {
            1 => "The file goes back to how it was".into(),
            count => format!("{count} files go back to how they were"),
        };
        self.ask(
            &format!("Undo “{}”?", batch.summary),
            &format!("{files} before. What you changed again since then stays."),
            "Undo",
            move |session| session.undo_files(id),
        );
    }
}

fn row(store: &Store, batch: &Batch) -> Result<RecordRow, ChangeError> {
    let changes = store.changes(batch.id)?;
    let is_deletion = changes.iter().all(RecordedChange::is_deletion);
    Ok(RecordRow {
        heading: "".into(),
        title: batch.summary.as_str().into(),
        subtitle: time_since(batch.created).into(),
        note: changed_files(&changes).into(),
        action: if is_deletion { "Bring back" } else { "Undo" }.into(),
    })
}

fn changed_files(changes: &[RecordedChange]) -> String {
    if let [change] = changes
        && !change.is_deletion()
        && change.original.file_name() != change.result.file_name()
    {
        let (before, after) = (name_of(&change.original), name_of(&change.result));
        return format!("{before}  →  {after}");
    }
    let name = |change: &RecordedChange| match change.is_deletion() {
        true => name_of(&change.original),
        false => name_of(&change.result),
    };
    let shown: Vec<String> = changes.iter().take(NAMES_SHOWN).map(name).collect();
    match changes.len().saturating_sub(NAMES_SHOWN) {
        0 => shown.join(", "),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}
