pub mod view;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adrenaline::checkup::approvals::{Approval, ApprovalKind};
use adrenaline::checkup::inbox::{find_songs, read_candidates};
use adrenaline::files::is_same_folder;
use adrenaline::library::scanner::{self, FileStamps};
use adrenaline::library::tags::TagEdit;
use directories::UserDirs;
use slint::ComponentHandle;
use url::Url;

use crate::dialogs::{self, Kind};
use crate::editor::editing::Origin;
use crate::errors::report;
use crate::library::folder_watcher::FolderWatcher;
use crate::session::{Session, with_session};
use crate::{App, Inbox};

const MUSIC: Kind = Kind {
    name: "Music",
    extensions: &scanner::AUDIO_EXTENSIONS,
};
const INBOX_QUIET_PERIOD: Duration = Duration::from_millis(700);

impl Session {
    pub fn connect_inbox(self: &Rc<Self>, app: &App) {
        let inbox = app.global::<Inbox>();
        inbox.on_add_songs(|| {
            dialogs::choose_files("Choose songs to add", &MUSIC, Session::add_to_inbox);
        });
        inbox.on_choose_folder(|| {
            dialogs::choose_folder("Choose a folder for new music", Session::set_inbox_folder);
        });
        inbox.on_use_suggested_folder(self.on(|session| {
            if let Some(folder) = session.suggested_inbox_folder() {
                report("inbox folder", std::fs::create_dir_all(&folder));
                session.set_inbox_folder(folder);
            }
        }));
        inbox.on_import(self.on(Self::import_inbox));
        inbox.on_answer(self.on_row(Self::answer_inbox_question));
        inbox.on_decline(self.on_row(Self::decline_inbox_change));
        inbox.on_edit(self.on_row(Self::edit_inbox_song));
        inbox.on_leave_out(self.on_row(Self::leave_out));
        inbox.on_bring_back(self.on(Self::bring_back));
        inbox.on_paste(self.on_text(|session, text| {
            session.add_to_inbox(text.lines().filter_map(pasted_path).collect());
        }));
    }

    pub fn watch_inbox(&self) {
        let folder = self.inbox_folder();
        if let Some(app) = self.app.upgrade() {
            let shown = folder
                .as_deref()
                .map(Path::to_string_lossy)
                .unwrap_or_default();
            app.global::<Inbox>().set_folder(shown.as_ref().into());
        }
        let Some(folder) = folder else {
            self.refresh_inbox();
            return;
        };
        let own_files = self.library().path().to_owned();
        let watcher = FolderWatcher::start(&[folder], own_files, INBOX_QUIET_PERIOD, || {
            with_session(Session::read_inbox_folder);
        });
        *self.inbox_watcher.borrow_mut() = report("inbox folder", watcher);
        self.read_inbox_folder();
    }

    /// One that another system uses is taken over, as long as this one can reach it too.
    fn inbox_folder(&self) -> Option<PathBuf> {
        let own = self.settings.borrow().inbox.clone();
        if let Some(own) = own {
            self.with_store("inbox folder", |store| store.add_inbox(&own));
            return Some(own);
        }
        let (known, music) = self.with_store("inbox folder", |store| {
            Ok((store.inboxes()?, store.folders()?))
        })?;
        let mut known = known.into_iter().filter(|inbox| inbox.is_dir());
        let found = known.find(|inbox| !music.iter().any(|music| is_same_folder(music, inbox)))?;
        self.settings.borrow_mut().inbox = Some(found.clone());
        report("settings", self.save_settings());
        Some(found)
    }

    pub fn read_inbox_folder(&self) {
        let folder = self.settings.borrow().inbox.clone();
        self.add_to_inbox(folder.into_iter().collect());
    }

    pub fn add_to_inbox(&self, paths: Vec<PathBuf>) {
        let known = self.inbox.borrow().stamps();
        self.read_songs(paths, known);
    }

    pub fn read_inbox_again(&self) {
        let known = self.inbox.borrow().stamps().into_keys().collect();
        self.read_songs(known, FileStamps::new());
    }

    fn read_songs(&self, paths: Vec<PathBuf>, known: FileStamps) {
        let detection = self.detection();
        let library = self.library();
        std::thread::spawn(move || {
            let stored = library
                .store()
                .and_then(|store| Ok((store.territory()?, store.inbox_edits()?)));
            let Some((territory, edits)) = report("inbox", stored) else {
                return;
            };
            let mut songs = find_songs(&paths, &territory);
            songs.retain(|song| known.get(song) != scanner::stamp(song).as_ref());
            let candidates = read_candidates(&songs, &edits, &detection.adverts);
            with_session(move |session| {
                session.inbox.borrow_mut().merge(candidates);
                session.refresh_inbox();
            });
        });
    }

    pub fn refresh_inbox(&self) {
        let approvals = self.approvals();
        let left_out: Vec<PathBuf> = approvals
            .iter()
            .filter(|approval| approval.kind == ApprovalKind::LeftOutOfInbox)
            .map(|approval| PathBuf::from(&approval.value))
            .collect();
        let catalog = self.catalog();
        let mut inbox = self.inbox.borrow_mut();
        inbox.set_left_out(left_out);
        inbox.review(catalog.tracks().map(Arc::as_ref), &self.rules());
        if let Some(app) = self.app.upgrade() {
            inbox.show(&app, self.library_folder().as_deref());
        }
    }

    pub fn answer_inbox_question(&self, row: usize) {
        let agreed = self.inbox.borrow().edit_when_agreed(row);
        if self.inbox.borrow().needs_details(row) {
            self.edit_inbox_song(row);
        } else if self.inbox.borrow().is_unreadable(row) {
            self.leave_out(row);
        } else if let Some((song, edit)) = agreed {
            self.remember_inbox_edit(&song, edit);
            self.refresh_inbox();
        } else {
            let approvals = self.inbox.borrow().approvals_at(row);
            self.with_store("approve", |store| store.approve(&approvals));
            self.refresh_inbox();
        }
    }

    fn decline_inbox_change(&self, row: usize) {
        let approval = self.inbox.borrow().approval_when_declined(row);
        if let Some(approval) = approval {
            self.with_store("approve", |store| store.approve(&[approval]));
            self.refresh_inbox();
        }
    }

    pub fn edit_inbox_song(&self, row: usize) {
        let suggestion = self.inbox.borrow().suggestion_at(row);
        if let Some((path, edit, note)) = suggestion {
            self.start_editing(Origin::Inbox, vec![(path, edit)], note);
        }
    }

    pub fn save_inbox_edit(&self, song: &Path, edit: TagEdit) {
        let was_filling_in = self.inbox.borrow().is_missing_details(song);
        let answers = self
            .inbox
            .borrow()
            .decided_by(song, &edit, &self.detection());
        self.with_store("approve", |store| store.approve(&answers));
        self.remember_inbox_edit(song, edit);
        self.refresh_inbox();
        let next = self.inbox.borrow().next_missing_details();
        if let Some(row) = next.filter(|_| was_filling_in) {
            self.edit_inbox_song(row);
        }
    }

    fn remember_inbox_edit(&self, song: &Path, edit: TagEdit) {
        let stamp = self.inbox.borrow().stamp_of(song);
        if let Some(stamp) = stamp {
            self.with_store("inbox edit", |store| {
                store.save_inbox_edit(song, stamp, &edit)
            });
        }
        self.inbox.borrow_mut().save_edit(song, edit);
    }

    pub fn leave_out(&self, row: usize) {
        let Some(path) = self.inbox.borrow().path_at(row) else {
            return;
        };
        let approval = Approval::of_file(ApprovalKind::LeftOutOfInbox, &path);
        self.with_store("leave out", |store| store.approve(&[approval]));
        self.refresh_inbox();
    }

    pub fn bring_back(&self) {
        let mut left_out = self.approvals();
        left_out.retain(|approval| approval.kind == ApprovalKind::LeftOutOfInbox);
        self.withdraw(&left_out);
    }

    pub fn import_inbox(&self) {
        match self.library_folder() {
            Some(folder) => {
                let changes = self.inbox.borrow().planned(&folder);
                self.change_files("Added", changes);
            }
            None => self.notify("Add your music folder in Settings first."),
        }
    }

    pub fn suggest_inbox_folder(&self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let page = app.global::<Inbox>();
        let folder = self.suggested_inbox_folder().unwrap_or_default();
        page.set_suggestion_note(match folder.is_dir() {
            true => "Songs in this folder are checked first".into(),
            false => "Made for you when you go on".into(),
        });
        page.set_suggested_folder(folder.to_string_lossy().as_ref().into());
    }

    fn suggested_inbox_folder(&self) -> Option<PathBuf> {
        let library = self.library_folders();
        let user = UserDirs::new()?;
        let home = user.home_dir();
        let music = user.audio_dir().map_or(home.join("Music"), Path::to_owned);
        [music, home.to_owned()]
            .map(|folder| folder.join("Inbox"))
            .into_iter()
            .find(|inbox| !library.iter().any(|music| is_same_folder(music, inbox)))
    }

    pub fn set_inbox_folder(&self, folder: PathBuf) {
        let library = self.library_folders();
        if library.iter().any(|music| is_same_folder(music, &folder)) {
            self.notify("Your music lives in that folder. New songs need one of their own, which can be inside it");
            return;
        }
        let before = self.settings.borrow_mut().inbox.replace(folder.clone());
        report("settings", self.save_settings());
        self.with_store("inbox folder", |store| {
            before.map_or(Ok(()), |before| store.remove_inbox(&before))?;
            store.add_inbox(&folder)
        });
        self.watch_inbox();
        self.follow_folders();
    }
}

fn pasted_path(line: &str) -> Option<PathBuf> {
    let line = line.trim();
    let path = match Url::parse(line) {
        Ok(url) if url.scheme() == "file" => url.to_file_path().ok()?,
        _ => PathBuf::from(line.trim_matches('"')),
    };
    path.is_absolute().then_some(path)
}
