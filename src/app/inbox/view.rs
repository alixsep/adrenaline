use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use adrenaline::checkup::approvals::Approval;
use adrenaline::checkup::checks::{RequiredField, Rules};
use adrenaline::checkup::detection::Detection;
use adrenaline::checkup::inbox::{self, Candidate, Concern, Item};
use adrenaline::domain::text::Numbered;
use adrenaline::domain::track::{Tags, Track};
use adrenaline::files::name_of;
use adrenaline::library::fields::{Field, joined};
use adrenaline::library::journal::PlannedChange;
use adrenaline::library::scanner::FileStamps;
use adrenaline::library::store::FileStamp;
use adrenaline::library::tags::TagEdit;
use slint::{ComponentHandle, Image, ModelRc, VecModel};

use crate::covers::{shrunk, to_image};
use crate::{App, Inbox, InboxRow};

const ROW_COVER: f32 = 52.0;

#[derive(Default)]
pub struct InboxView {
    candidates: Vec<Candidate>,
    covers: HashMap<PathBuf, Image>,
    left_out: HashSet<PathBuf>,
    items: Vec<Item>,
}

impl InboxView {
    pub fn set_left_out(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        self.left_out = paths.into_iter().collect();
    }

    pub fn stamps(&self) -> FileStamps {
        self.candidates
            .iter()
            .map(|candidate| (candidate.track.path.clone(), candidate.stamp()))
            .collect()
    }

    pub fn merge(&mut self, found: Vec<Candidate>) {
        for candidate in found {
            let path = candidate.track.path.clone();
            self.remember_cover(&candidate);
            self.candidates.retain(|known| known.track.path != path);
            self.candidates.push(candidate);
        }
        self.candidates
            .retain(|candidate| candidate.track.path.exists());
        self.candidates.sort_by_cached_key(|candidate| {
            Numbered(candidate.track.path.to_string_lossy().into_owned())
        });
    }

    pub fn forget(&mut self, is_gone: impl Fn(&Path) -> bool) {
        self.candidates
            .retain(|candidate| !is_gone(&candidate.track.path));
    }

    fn remember_cover(&mut self, candidate: &Candidate) {
        let path = candidate.track.path.clone();
        match &candidate.cover {
            Some(cover) => self.covers.insert(path, to_image(cover)),
            None => self.covers.remove(&path),
        };
    }

    pub fn review<'a>(&mut self, library: impl IntoIterator<Item = &'a Track>, rules: &Rules) {
        let considered: Vec<&Candidate> = self
            .candidates
            .iter()
            .filter(|candidate| !self.left_out.contains(&candidate.track.path))
            .collect();
        if considered.is_empty() {
            self.items.clear();
            return;
        }
        self.items = inbox::review(&considered, library, rules);
        self.items.sort_by_key(|item| item.is_ready());
    }

    pub fn path_at(&self, row: usize) -> Option<PathBuf> {
        self.items.get(row).map(|item| item.path.clone())
    }

    pub fn needs_details(&self, row: usize) -> bool {
        self.items.get(row).is_some_and(is_missing_details)
    }

    pub fn is_unreadable(&self, row: usize) -> bool {
        self.items
            .get(row)
            .is_some_and(|item| item.concerns.contains(&Concern::Unreadable))
    }

    pub fn approval_when_declined(&self, row: usize) -> Option<Approval> {
        self.items.get(row)?.approval_when_declined()
    }

    pub fn edit_when_agreed(&self, row: usize) -> Option<(PathBuf, TagEdit)> {
        let item = self.items.get(row)?;
        Some((item.path.clone(), item.edit_when_agreed()?))
    }

    pub fn decided_by(&self, song: &Path, edit: &TagEdit, detection: &Detection) -> Vec<Approval> {
        let item = self.items.iter().find(|item| item.path == song);
        item.zip(self.candidate(song))
            .map(|(item, candidate)| item.decided_by(&candidate.track.tags, edit, detection))
            .unwrap_or_default()
    }

    pub fn approvals_at(&self, row: usize) -> Vec<Approval> {
        self.items.get(row).map(Item::approvals).unwrap_or_default()
    }

    pub fn suggestion_at(&self, row: usize) -> Option<(PathBuf, TagEdit, String)> {
        let item = self.items.get(row)?;
        let remaining = self
            .items
            .iter()
            .filter(|item| is_missing_details(item))
            .count();
        let note = match (is_missing_details(item), remaining) {
            (false, _) => name_of(&item.path),
            (true, 1) => "Gaps filled in for you. Check and save.".into(),
            (true, count) => format!("Gaps filled in for you. {count} songs to check."),
        };
        let earlier = self
            .candidate(&item.path)
            .map(|candidate| candidate.edit.clone())
            .unwrap_or_default();
        let suggested = inbox::suggested_edit(&item.path, &item.tags);
        let (suggested, note) = match item.only_in_filename() {
            Some((names, artists)) => (
                suggested.with(Field::ARTIST, joined(artists)),
                format!(
                    "Only the filename mentions {}. Remove it below if it is no artist, then save.",
                    names.join(", ")
                ),
            ),
            None => (suggested, note),
        };
        Some((item.path.clone(), earlier.followed_by(suggested), note))
    }

    fn candidate(&self, path: &Path) -> Option<&Candidate> {
        self.candidates
            .iter()
            .find(|candidate| candidate.track.path == path)
    }

    pub fn stamp_of(&self, path: &Path) -> Option<FileStamp> {
        self.candidate(path).map(Candidate::stamp)
    }

    pub fn is_missing_details(&self, path: &Path) -> bool {
        self.items
            .iter()
            .any(|item| item.path == path && is_missing_details(item))
    }

    pub fn save_edit(&mut self, path: &Path, edit: TagEdit) {
        let position = self
            .candidates
            .iter()
            .position(|candidate| candidate.track.path == path);
        if let Some(position) = position {
            self.candidates[position].save_edit(edit);
            let saved = self.candidates[position].clone();
            self.remember_cover(&saved);
        }
    }

    pub fn next_missing_details(&self) -> Option<usize> {
        self.items.iter().position(is_missing_details)
    }

    pub fn planned(&self, library_folder: &Path) -> Vec<PlannedChange> {
        inbox::plan(&self.items, library_folder)
    }

    pub fn show(&self, app: &App, library_folder: Option<&Path>) {
        let names = self.names_in(library_folder);
        let ready = self.items.iter().filter(|item| item.is_ready()).count();
        let waiting = self.items.len() - ready;
        let rows = self.items.iter().enumerate().map(|(index, item)| {
            let starts_section = index == 0 || self.items[index - 1].is_ready() != item.is_ready();
            let name = names.get(&item.path).unwrap_or(&item.filename);
            self.row(item, name, starts_section, app)
        });
        let page = app.global::<Inbox>();
        page.set_rows(ModelRc::new(VecModel::from_iter(rows)));
        page.set_ready(ready as i32);
        page.set_left_out((self.candidates.len() - self.items.len()) as i32);
        page.set_badge(match self.items.len() {
            0 => "".into(),
            count => count.to_string().into(),
        });
        page.set_summary(match (ready, waiting) {
            (0, 0) => "New songs are checked here before they join your library.".into(),
            (_, 0) => "Everything is ready. Adding moves the files into your library.".into(),
            (_, 1) => format!("{ready} ready, 1 needs you.").into(),
            _ => format!("{ready} ready, {waiting} need you.").into(),
        });
    }

    /// The names songs will really get, which are numbered when a name is taken.
    fn names_in(&self, library_folder: Option<&Path>) -> HashMap<PathBuf, String> {
        library_folder
            .map(|folder| self.planned(folder))
            .unwrap_or_default()
            .into_iter()
            .map(|change| (change.original, name_of(&change.result)))
            .collect()
    }

    fn small_cover(&self, item: &Item, app: &App) -> Image {
        self.covers
            .get(&item.path)
            .map(|cover| shrunk(cover, app, ROW_COVER))
            .unwrap_or_default()
    }

    fn row(&self, item: &Item, name: &str, starts_section: bool, app: &App) -> InboxRow {
        let section = match (starts_section, item.is_ready()) {
            (false, _) => "",
            (true, true) => "Ready",
            (true, false) => "Needs you",
        };
        let (note, action) = match item.is_ready() {
            true => (format!("Saved as {name}"), ""),
            false => question(&item.concerns),
        };
        let title = match item.tags.title.as_str() {
            "" => name_of(&item.path),
            title => title.to_owned(),
        };
        InboxRow {
            section: section.into(),
            title: title.into(),
            artist: artist_and_album(&item.tags).into(),
            note: note.into(),
            action: action.into(),
            ready: item.is_ready(),
            lacks_details: is_missing_details(item),
            other_answer: match item.concerns.first() {
                Some(Concern::DoubtfulAdvert { .. }) => "Keep".into(),
                Some(Concern::OneOrSeveral { .. }) => "One artist".into(),
                Some(Concern::DoubtfulTitle { .. }) => "No".into(),
                _ => "".into(),
            },
            readable: !item.concerns.contains(&Concern::Unreadable),
            has_cover: item.has_cover,
            cover: self.small_cover(item, app),
        }
    }
}

fn is_missing_details(item: &Item) -> bool {
    matches!(
        item.concerns.first(),
        Some(Concern::Missing(_) | Concern::OnlyInFilename { .. })
    )
}

fn question(concerns: &[Concern]) -> (String, &'static str) {
    let action = match concerns.first() {
        Some(Concern::Unreadable) => "Leave out",
        None => "",
        Some(Concern::Missing(_)) => "Fill in",
        Some(Concern::DoubtfulAdvert { .. }) => "Remove",
        Some(Concern::OneOrSeveral { .. }) => "Several",
        Some(Concern::OnlyInFilename { .. }) => "Check",
        Some(Concern::DoubtfulTitle { .. }) => "Yes",
        Some(Concern::Duplicate(_)) => "Keep both",
        Some(Concern::LowBitrate(_) | Concern::NoCover) => "Add anyway",
    };
    (described(concerns), action)
}

pub fn described(concerns: &[Concern]) -> String {
    let sentences: Vec<String> = concerns.iter().map(describe).collect();
    sentences.join(". ").replace("?.", "?")
}

fn describe(concern: &Concern) -> String {
    match concern {
        Concern::Unreadable => "This file is damaged or not music".into(),
        Concern::Missing(fields) => {
            let names: Vec<&str> = fields.iter().copied().map(field_name).collect();
            format!("Missing {}", names.join(", "))
        }
        Concern::DoubtfulAdvert { names, fields, .. } => doubtful_advert(names, fields),
        Concern::OneOrSeveral { name, .. } => format!("Is {name} one artist or several?"),
        Concern::OnlyInFilename { names, .. } => {
            format!("Only the filename mentions {}", names.join(", "))
        }
        Concern::DoubtfulTitle { title, guests, .. } => match guests.as_slice() {
            [] => format!("Should the title be “{title}”?"),
            [guest] => format!("Is {guest} a guest on this song?"),
            guests => format!("Are these guests: {}?", guests.join(", ")),
        },
        Concern::Duplicate(_) => "You already have this song".into(),
        Concern::LowBitrate(bitrate) => format!("Low quality, {bitrate} kbps"),
        Concern::NoCover => "No cover art".into(),
    }
}

pub fn doubtful_advert(names: &[String], fields: &[Field]) -> String {
    let fields: Vec<String> = fields
        .iter()
        .map(|field| field.label().to_lowercase())
        .collect();
    let (names, fields) = (names.join(" and "), fields.join(" and "));
    format!("Keep {names} in the {fields}?")
}

pub fn field_name(field: RequiredField) -> &'static str {
    match field {
        RequiredField::Title => "title",
        RequiredField::Artist => "artist",
        RequiredField::Album => "album",
        RequiredField::TrackNumber => "track number",
    }
}

fn artist_and_album(tags: &Tags) -> String {
    let artists = tags.artists.join(", ");
    let parts = [artists.as_str(), tags.album.as_str()];
    parts
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}
