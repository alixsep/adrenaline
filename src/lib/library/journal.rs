use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use crate::clock::{DAY, seconds_now};
use crate::files::{Staged, name_of, only_respells};
use crate::library::fingerprint::{self, Fingerprint};
use crate::library::store::Store;
use crate::library::tags::{self, TagEdit};

#[derive(Debug, thiserror::Error)]
pub enum ChangeError {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("the library could not be updated: {0}")]
    Store(#[from] rusqlite::Error),
    #[error("the tags could not be written: {0}")]
    Tags(#[from] tags::WriteError),
    #[error("a file named {0} already exists")]
    Occupied(String),
    #[error("the copy did not match the original, so nothing was changed")]
    Mismatch,
    #[error("it is still being written")]
    StillChanging,
    #[error("{0} was changed afterwards, so it was left alone")]
    ChangedSince(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedChange {
    pub original: PathBuf,
    pub result: PathBuf,
    pub edit: TagEdit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Batch {
    pub id: i64,
    pub summary: String,
    pub created: i64,
}

#[derive(Debug, Clone)]
pub struct RecordedChange {
    pub original: PathBuf,
    pub backup: PathBuf,
    pub result: PathBuf,
    pub result_hash: Fingerprint,
    /// When the song had been added, if this deleted it.
    pub added: Option<i64>,
}

impl RecordedChange {
    /// A deleted song has nothing left but its backup.
    pub fn is_deletion(&self) -> bool {
        self.result == self.backup
    }
}

/// How long and up to how many bytes originals are kept, whichever ends first. Without a limit it never does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retention {
    pub days: Option<u32>,
    pub bytes: Option<u64>,
}

#[derive(Debug, Default)]
pub struct Outcome {
    pub batch: Option<i64>,
    pub changed: Vec<PathBuf>,
    pub failed: Vec<(PathBuf, String)>,
}

pub struct Journal<'a> {
    store: &'a mut Store,
    backups: PathBuf,
}

impl<'a> Journal<'a> {
    pub fn new(store: &'a mut Store, backups: impl Into<PathBuf>) -> Self {
        Self {
            store,
            backups: backups.into(),
        }
    }

    pub fn apply(
        &mut self,
        summary: &str,
        changes: &[PlannedChange],
        on_progress: impl Fn(usize),
    ) -> Result<Outcome, ChangeError> {
        let change_one = |journal: &mut Self, batch, backup: &Path, change: &PlannedChange| {
            journal.apply_one(batch, backup, change)?;
            Ok(change.result.clone())
        };
        let original = |change: &PlannedChange| change.original.clone();
        self.record(summary, changes, original, change_one, on_progress)
    }

    pub fn delete(
        &mut self,
        summary: &str,
        songs: &[PathBuf],
        on_progress: impl Fn(usize),
    ) -> Result<Outcome, ChangeError> {
        let delete_one = |journal: &mut Self, batch, backup: &Path, song: &PathBuf| {
            journal.delete_one(batch, backup, song)?;
            Ok(song.clone())
        };
        self.record(summary, songs, PathBuf::clone, delete_one, on_progress)
    }

    fn record<T>(
        &mut self,
        summary: &str,
        items: &[T],
        original: impl Fn(&T) -> PathBuf,
        change_one: impl Fn(&mut Self, i64, &Path, &T) -> Result<PathBuf, ChangeError>,
        on_progress: impl Fn(usize),
    ) -> Result<Outcome, ChangeError> {
        let mut outcome = Outcome::default();
        if items.is_empty() {
            return Ok(outcome);
        }
        let created = seconds_now();
        let folder = format!("{created}-{:08x}", fastrand::u32(..));
        let folder = self.backups.join(folder);
        fs::create_dir_all(&folder)?;
        let batch = self.store.begin_batch(summary, created)?;
        for (index, item) in items.iter().enumerate() {
            match change_one(self, batch, &folder.join(index.to_string()), item) {
                Ok(changed) => outcome.changed.push(changed),
                Err(error) => outcome.failed.push((original(item), error.to_string())),
            }
            on_progress(index + 1);
        }
        if self.store.changes(batch)?.is_empty() {
            self.store.remove_batch(batch)?;
            fs::remove_dir_all(folder)?;
        } else {
            outcome.batch = Some(batch);
        }
        Ok(outcome)
    }

    fn delete_one(&mut self, batch: i64, backup: &Path, song: &Path) -> Result<(), ChangeError> {
        copy_verified(song, backup)?;
        let change = RecordedChange {
            original: song.to_owned(),
            backup: backup.to_owned(),
            result: backup.to_owned(),
            result_hash: fingerprint::of_file(backup)?,
            added: Some(self.store.added(song)?.unwrap_or_else(seconds_now)),
        };
        self.store.record_change(batch, &change)?;
        if let Err(error) = fs::remove_file(song) {
            self.store.forget_change(batch, &change)?;
            return Err(error.into());
        }
        Ok(self.store.remove_track(song)?)
    }

    fn apply_one(
        &mut self,
        batch: i64,
        backup: &Path,
        change: &PlannedChange,
    ) -> Result<(), ChangeError> {
        let PlannedChange {
            original,
            result,
            edit,
        } = change;
        if original != result && !is_free(result, original) {
            return Err(ChangeError::Occupied(name_of(result)));
        }
        copy_verified(original, backup)?;

        let staged = Staged::beside(result)?;
        copy_verified(backup, staged.path())?;
        if !edit.is_empty() {
            tags::write(staged.path(), edit)?;
            if fingerprint::of_audio(staged.path())? != fingerprint::of_audio(original)? {
                return Err(ChangeError::Mismatch);
            }
            let written = File::options().write(true).open(staged.path())?;
            written.sync_all()?;
        }
        keep_permissions(original, &staged);

        if !has_content_of(original, backup)? {
            return Err(ChangeError::StillChanging);
        }
        let change = RecordedChange {
            original: original.clone(),
            backup: backup.to_owned(),
            result: result.clone(),
            result_hash: fingerprint::of_file(staged.path())?,
            added: None,
        };
        self.store.record_change(batch, &change)?;
        self.swap_in(&staged, &change).inspect_err(|_| {
            if self.undo_one(batch, &change).is_ok() {
                let _ = self.store.forget_change(batch, &change);
            }
        })
    }

    fn swap_in(&mut self, staged: &Staged, change: &RecordedChange) -> Result<(), ChangeError> {
        let RecordedChange {
            original, result, ..
        } = change;
        if original == result {
            return Ok(staged.replace(result)?);
        }
        if only_respells(original, result) {
            fs::remove_file(original)?;
            place(staged, result)?;
        } else {
            place(staged, result)?;
            fs::remove_file(original)?;
        }
        Ok(self.store.move_track(original, result)?)
    }

    pub fn undo(&mut self, batch: i64) -> Result<Outcome, ChangeError> {
        let mut outcome = Outcome::default();
        for change in self.store.changes(batch)?.iter().rev() {
            match self.undo_one(batch, change) {
                Ok(()) => outcome.changed.push(change.original.clone()),
                Err(error) => outcome
                    .failed
                    .push((change.result.clone(), error.to_string())),
            }
        }
        if outcome.failed.is_empty() {
            self.forget(batch)?;
        }
        Ok(outcome)
    }

    fn undo_one(&mut self, batch: i64, change: &RecordedChange) -> Result<(), ChangeError> {
        let RecordedChange {
            original,
            backup,
            result,
            result_hash,
            added,
        } = change;
        if change.is_deletion() {
            return self.bring_back(original, backup, *added);
        }
        let is_respelled = only_respells(original, result);
        let is_original_there = has_content_of(original, backup)?;
        let has_result = result.try_exists()?;
        let was_changed_since = match has_result {
            true => fingerprint::of_file(result)? != *result_hash,
            false => self.store.is_changed_after(batch, result)?,
        };
        if was_changed_since {
            return match is_original_there {
                true => Ok(()),
                false => Err(ChangeError::ChangedSince(name_of(result))),
            };
        }
        if !is_original_there || is_respelled {
            let staged = Staged::beside(original)?;
            copy_verified(backup, staged.path())?;
            keep_permissions(result, &staged);
            if original == result {
                staged.replace(original)?;
            } else {
                if is_respelled {
                    fs::remove_file(result)?;
                }
                place(&staged, original)?;
            }
        }
        if original != result {
            if has_result && !is_respelled {
                fs::remove_file(result)?;
            }
            self.store.move_track(result, original)?;
        }
        Ok(())
    }

    fn bring_back(
        &mut self,
        song: &Path,
        backup: &Path,
        added: Option<i64>,
    ) -> Result<(), ChangeError> {
        if !has_content_of(song, backup)? {
            let staged = Staged::beside(song)?;
            copy_verified(backup, staged.path())?;
            keep_permissions(backup, &staged);
            place(&staged, song)?;
        }
        Ok(self
            .store
            .expect_track(song, added.unwrap_or_else(seconds_now))?)
    }

    /// The oldest changes go first. The newest stays however large it is, so that undoing it is always possible.
    pub fn keep_within(&mut self, retention: Retention) -> Result<(), ChangeError> {
        let days = retention.days.map(i64::from);
        let oldest_kept = days.map(|days| seconds_now() - days * DAY);
        let mut taken = 0;
        for (index, batch) in self.store.batches()?.into_iter().enumerate() {
            taken += self.size_of(batch.id)?;
            let is_too_old = oldest_kept.is_some_and(|oldest| batch.created < oldest);
            let is_too_much = index > 0 && retention.bytes.is_some_and(|most| taken > most);
            if is_too_old || is_too_much {
                self.forget(batch.id)?;
            }
        }
        Ok(())
    }

    /// The space all originals take.
    pub fn size(&self) -> Result<u64, ChangeError> {
        let batches = self.store.batches()?.into_iter();
        batches.map(|batch| self.size_of(batch.id)).sum()
    }

    fn size_of(&self, batch: i64) -> Result<u64, ChangeError> {
        let changes = self.store.changes(batch)?;
        let sizes = changes
            .iter()
            .filter_map(|change| fs::metadata(&change.backup).ok());
        Ok(sizes.map(|backup| backup.len()).sum())
    }

    fn forget(&mut self, batch: i64) -> Result<(), ChangeError> {
        let mut folders = HashSet::new();
        for change in self.store.changes(batch)? {
            if !change.original.try_exists()? {
                self.store.forget_inbox_edit(&change.original)?;
            }
            folders.extend(change.backup.parent().map(Path::to_owned));
        }
        self.store.remove_batch(batch)?;
        for folder in folders
            .iter()
            .filter(|folder| folder.starts_with(&self.backups))
        {
            match fs::remove_dir_all(folder) {
                Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.into()),
                _ => {}
            }
        }
        Ok(())
    }
}

pub fn is_free(target: &Path, original: &Path) -> bool {
    target.symlink_metadata().is_err() || only_respells(original, target)
}

fn place(staged: &Staged, target: &Path) -> Result<(), ChangeError> {
    staged.place(target).map_err(|error| match error.kind() {
        ErrorKind::AlreadyExists => ChangeError::Occupied(name_of(target)),
        _ => error.into(),
    })
}

/// Not every drive knows permissions, and a song is worth keeping without them.
fn keep_permissions(of: &Path, staged: &Staged) {
    let _ = fs::metadata(of).and_then(|of| fs::set_permissions(staged.path(), of.permissions()));
}

fn copy_verified(source: &Path, target: &Path) -> Result<(), ChangeError> {
    let modified = fs::metadata(source)?.modified()?;
    let mut copy = File::create_new(target)?;
    io::copy(&mut File::open(source)?, &mut copy)?;
    copy.set_modified(modified)?;
    copy.sync_all()?;
    if fingerprint::of_file(source)? != fingerprint::of_file(target)? {
        fs::remove_file(target)?;
        return Err(ChangeError::Mismatch);
    }
    Ok(())
}

fn has_content_of(path: &Path, other: &Path) -> io::Result<bool> {
    Ok(path.try_exists()? && fingerprint::of_file(path)? == fingerprint::of_file(other)?)
}
