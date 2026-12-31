use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use adrenaline::library::groups::{Group, GroupId};
use slint::{Model, ModelNotify, ModelTracker};

use crate::GroupCard;
use crate::covers::Covers;
use crate::wording::artist_or_count;

pub struct GroupModel {
    groups: RefCell<Vec<Group>>,
    covers: Rc<Covers>,
    cover_size: Cell<f32>,
    opened: RefCell<Option<GroupId>>,
    notify: ModelNotify,
}

impl GroupModel {
    pub fn new(covers: Rc<Covers>, cover_size: f32) -> Self {
        Self {
            groups: RefCell::default(),
            covers,
            cover_size: Cell::new(cover_size),
            opened: RefCell::default(),
            notify: ModelNotify::default(),
        }
    }

    pub fn show(&self, groups: Vec<Group>) {
        *self.groups.borrow_mut() = groups;
        self.notify.reset();
    }

    pub fn resize_covers(&self, size: f32) {
        if self.cover_size.replace(size) != size {
            self.notify.reset();
        }
    }

    pub fn row_of(&self, matches: impl Fn(&Group) -> bool) -> Option<usize> {
        self.groups.borrow().iter().position(matches)
    }

    /// Those that match, opened together.
    pub fn together(&self, matches: impl Fn(&Group) -> bool) -> Option<Group> {
        let groups = self.groups.borrow();
        let wanted = groups.iter().filter(|group| matches(group));
        Group::together(wanted.cloned().collect())
    }

    pub fn show_opened(&self, opened: Option<GroupId>) {
        let before = self.opened.replace(opened);
        for (row, group) in self.groups.borrow().iter().enumerate() {
            if is_in(before.as_ref(), group) != self.is_opened(group) {
                self.notify.row_changed(row);
            }
        }
    }

    fn is_opened(&self, group: &Group) -> bool {
        is_in(self.opened.borrow().as_ref(), group)
    }

    pub fn get(&self, row: usize) -> Option<Group> {
        self.groups.borrow().get(row).cloned()
    }

    pub fn cover_loaded(&self, path: &Path) {
        let shows_cover =
            |group: &Group| group.tracks.first().is_some_and(|track| track.is_at(path));
        let rows: Vec<usize> = {
            let groups = self.groups.borrow();
            groups
                .iter()
                .enumerate()
                .filter(|(_, group)| shows_cover(group))
                .map(|(row, _)| row)
                .collect()
        };
        for row in rows {
            self.notify.row_changed(row);
        }
    }
}

impl Model for GroupModel {
    type Data = GroupCard;

    fn row_count(&self) -> usize {
        self.groups.borrow().len()
    }

    fn row_data(&self, row: usize) -> Option<GroupCard> {
        let groups = self.groups.borrow();
        let group = groups.get(row)?;
        let cover = group
            .tracks
            .first()
            .and_then(|track| self.covers.sized(track, self.cover_size.get()));
        Some(GroupCard {
            title: group.title.as_str().into(),
            subtitle: artist_or_count(group).into(),
            count: group.tracks.len() as i32,
            opened: self.is_opened(group),
            has_cover: cover.is_some(),
            cover: cover.unwrap_or_default(),
        })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

fn is_in(opened: Option<&GroupId>, group: &Group) -> bool {
    opened.is_some_and(|id| id.includes(&group.id))
}
