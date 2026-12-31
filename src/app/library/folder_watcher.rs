use std::path::PathBuf;
use std::time::Duration;

use crossbeam_channel::{RecvTimeoutError, unbounded};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

pub struct FolderWatcher {
    _watcher: RecommendedWatcher,
}

impl FolderWatcher {
    /// The files of Adrenaline itself can lie in a music folder and change all the time.
    pub fn start(
        folders: &[PathBuf],
        own_files: PathBuf,
        quiet_period: Duration,
        on_change: impl Fn() + Send + 'static,
    ) -> notify::Result<Self> {
        let (changes, pending) = unbounded();
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                let is_own = |path: &PathBuf| path.starts_with(&own_files);
                if event.is_ok_and(|event| {
                    !matches!(event.kind, EventKind::Access(_))
                        && (event.paths.is_empty() || !event.paths.iter().all(is_own))
                }) {
                    let _ = changes.send(());
                }
            })?;
        for folder in folders.iter().filter(|folder| folder.is_dir()) {
            watcher.watch(folder, RecursiveMode::Recursive)?;
        }
        std::thread::Builder::new()
            .name("folder-watcher".into())
            .spawn(move || {
                while pending.recv().is_ok() {
                    loop {
                        match pending.recv_timeout(quiet_period) {
                            Ok(()) => {}
                            Err(RecvTimeoutError::Timeout) => break on_change(),
                            Err(RecvTimeoutError::Disconnected) => return,
                        }
                    }
                }
            })?;
        Ok(Self { _watcher: watcher })
    }
}
