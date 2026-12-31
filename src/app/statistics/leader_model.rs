use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use adrenaline::domain::track::Track;
use adrenaline::library::groups::GroupId;
use slint::{Model, ModelNotify, ModelTracker};

use crate::Leader;
use crate::covers::Covers;

const COVER_SIZE: f32 = 44.0;

pub struct Entry {
    pub leader: Leader,
    /// The song itself, or the one that lends its cover to the group.
    pub song: Arc<Track>,
    pub group: Option<GroupId>,
}

pub struct LeaderModel {
    entries: RefCell<Vec<Entry>>,
    covers: Rc<Covers>,
    notify: ModelNotify,
}

impl LeaderModel {
    pub fn new(covers: Rc<Covers>) -> Self {
        Self {
            entries: RefCell::default(),
            covers,
            notify: ModelNotify::default(),
        }
    }

    pub fn show(&self, entries: Vec<Entry>) {
        *self.entries.borrow_mut() = entries;
        self.notify.reset();
    }

    pub fn songs(&self) -> Vec<Arc<Track>> {
        let entries = self.entries.borrow();
        entries.iter().map(|entry| entry.song.clone()).collect()
    }

    pub fn group_at(&self, row: usize) -> Option<GroupId> {
        self.entries.borrow().get(row)?.group.clone()
    }

    pub fn cover_loaded(&self, path: &Path) {
        let rows: Vec<usize> = {
            let entries = self.entries.borrow();
            let entries = entries.iter().enumerate();
            entries
                .filter(|(_, entry)| entry.song.is_at(path))
                .map(|(row, _)| row)
                .collect()
        };
        for row in rows {
            self.notify.row_changed(row);
        }
    }
}

impl Model for LeaderModel {
    type Data = Leader;

    fn row_count(&self) -> usize {
        self.entries.borrow().len()
    }

    fn row_data(&self, row: usize) -> Option<Leader> {
        let entries = self.entries.borrow();
        let entry = entries.get(row)?;
        let cover = self.covers.sized(&entry.song, COVER_SIZE);
        Some(Leader {
            has_cover: cover.is_some(),
            cover: cover.unwrap_or_default(),
            ..entry.leader.clone()
        })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}
