use std::time::Duration;

use adrenaline::checkup::approvals::Approval;
use adrenaline::library::backup::BackupError;
use adrenaline::library::journal::{ChangeError, Journal};

use crate::errors::report;
use crate::library::folder_watcher::FolderWatcher;
use crate::session::{Session, with_session};

const LIBRARY_QUIET_PERIOD: Duration = Duration::from_secs(3);

impl Session {
    pub fn start_maintenance(&self) {
        let library = self.library();
        let retention = self.settings.borrow().retention();
        std::thread::spawn(move || {
            let expired = library
                .store()
                .map_err(ChangeError::from)
                .and_then(|mut store| {
                    Journal::new(&mut store, library.backups()).keep_within(retention)
                });
            report("undo history", expired);
            let copied = library
                .store()
                .map_err(BackupError::from)
                .and_then(|store| store.keep_daily_copy(&library.copies()));
            report("daily copy", copied);
        });
        self.watch_library();
        self.follow_shared_library();
        self.watch_inbox();
        self.refresh_checkup();
    }

    pub fn watch_library(&self) {
        let (folders, own_files) = (self.library_folders(), self.library().path().to_owned());
        let watcher = FolderWatcher::start(&folders, own_files, LIBRARY_QUIET_PERIOD, || {
            with_session(|session| {
                if !session.is_busy() {
                    session.rescan();
                }
            });
        });
        *self.library_watcher.borrow_mut() = report("library folder", watcher);
    }

    pub fn approvals(&self) -> Vec<Approval> {
        self.with_store("approvals", |store| store.approvals())
            .unwrap_or_default()
    }
}
