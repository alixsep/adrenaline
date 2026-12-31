use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::thread::JoinHandle;

use adrenaline::domain::track::Track;
use adrenaline::files::name_of;
use adrenaline::sharing::{Format, Prepared, Recipe, can_convert};
use arboard::Clipboard;
use slint::ComponentHandle;

use crate::dialogs;
use crate::errors::report;
use crate::menus::{Subject, lead_with};
use crate::playlists::paths_of;
use crate::session::{Session, with_session};
use crate::task::Task;
use crate::wording::{file_size, song_count};
use crate::{App, Share};

const COVER: f32 = 44.0;
const FORMATS: [Format; 5] = [
    Format::Original,
    Format::Mp3,
    Format::Aac,
    Format::Opus,
    Format::Flac,
];
const KILOBITS: [u32; 4] = [128, 192, 256, 320];

#[derive(Default)]
pub struct Sharing {
    songs: Vec<Arc<Track>>,
    running: Option<Running>,
    /// Some systems forget what was copied once this is dropped.
    clipboard: Option<Clipboard>,
}

struct Running {
    task: Task,
    worker: JoinHandle<()>,
}

#[derive(Clone)]
enum Destination {
    Clipboard,
    Folder(PathBuf),
}

impl Session {
    pub fn connect_share(self: &Rc<Self>, app: &App) {
        let share = app.global::<Share>();
        share.on_choose_format(self.on_row(|session, row| {
            session.change_recipe(|recipe| recipe.format = FORMATS[row]);
        }));
        share.on_choose_quality(self.on_row(|session, row| {
            session.change_recipe(|recipe| recipe.kilobits = KILOBITS[row]);
        }));
        share.on_toggle_details(self.on(|session| {
            session.change_recipe(|recipe| recipe.keeps_details = !recipe.keeps_details);
        }));
        share.on_copy(self.on(|session| session.share_to(Destination::Clipboard)));
        share.on_save(|| {
            dialogs::choose_folder("Choose where to save the songs", |session, folder| {
                session.share_to(Destination::Folder(folder));
            });
        });
        share.on_cancel(self.on(|session| {
            session.sharing.borrow_mut().running = None;
            session.close_share();
        }));
    }

    pub fn open_share(&self, songs: Vec<Arc<Track>>) {
        let Some(app) = self.app.upgrade().filter(|_| !songs.is_empty()) else {
            return;
        };
        let share = app.global::<Share>();
        if self.sharing.borrow().running.is_none() {
            let subject = Subject::songs(songs);
            share.set_title(subject.title.into());
            share.set_note(subject.note.into());
            self.show_share_look(&app, &subject.songs);
            share.set_busy(false);
            self.sharing.borrow_mut().songs = subject.songs;
            self.show_recipe();
        }
        share.set_open(true);
        self.focus_keys();
    }

    fn show_share_look(&self, app: &App, songs: &[Arc<Track>]) {
        let share = app.global::<Share>();
        let (cover, colour) = self.look_of(app, songs, COVER);
        share.set_has_cover(cover.is_some());
        share.set_cover(cover.unwrap_or_default());
        share.set_colour(colour);
    }

    pub fn share_cover_loaded(&self, path: &Path) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let songs = &self.sharing.borrow().songs;
        if app.global::<Share>().get_open() && lead_with(songs, path) {
            self.show_share_look(&app, songs);
        }
    }

    fn close_share(&self) {
        if let Some(app) = self.app.upgrade() {
            app.global::<Share>().set_open(false);
            app.global::<Share>().set_busy(false);
        }
    }

    fn recipe(&self) -> Recipe {
        match can_convert() {
            true => self.settings.borrow().sharing,
            false => Recipe::default(),
        }
    }

    fn change_recipe(&self, change: impl FnOnce(&mut Recipe)) {
        change(&mut self.settings.borrow_mut().sharing);
        self.show_recipe();
    }

    fn show_recipe(&self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let share = app.global::<Share>();
        let recipe = self.recipe();
        let position = |found: Option<usize>| found.map_or(-1, |row| row as i32);
        let format = FORMATS.iter().position(|format| *format == recipe.format);
        let quality = KILOBITS.iter().position(|rate| *rate == recipe.kilobits);
        share.set_can_convert(can_convert());
        share.set_format(position(format));
        share.set_quality(position(quality));
        share.set_has_quality(recipe.format.has_quality());
        share.set_keeps_details(recipe.keeps_details);
        let sharing = self.sharing.borrow();
        let sizes = sharing.songs.iter().map(|song| recipe.expected_bytes(song));
        let size: Option<u64> = sizes.sum();
        share.set_size(size.map(file_size).unwrap_or_default().into());
    }

    fn share_to(&self, destination: Destination) {
        if self.sharing.borrow().running.is_some() {
            return;
        }
        let recipe = self.recipe();
        let songs = paths_of(&self.sharing.borrow().songs);
        let folder = match &destination {
            Destination::Clipboard if !recipe.changes_files() => {
                self.copy_files(&songs);
                self.close_share();
                return;
            }
            Destination::Clipboard => self.shared_files.clone(),
            Destination::Folder(folder) => folder.clone(),
        };
        self.show_share_progress(0, songs.len());
        let task = Task::default();
        let wanted = task.wanted();
        let worker = std::thread::spawn(move || {
            if matches!(destination, Destination::Clipboard) {
                report("shared files", start_afresh(&folder));
            }
            let total = songs.len();
            let prepared = recipe.prepare_all(
                &songs,
                &folder,
                || wanted.holds(),
                |done| with_session(move |session| session.show_share_progress(done, total)),
            );
            if let Some(prepared) = prepared {
                with_session(move |session| session.finish_share(&prepared, &destination));
            }
        });
        self.sharing.borrow_mut().running = Some(Running { task, worker });
    }

    fn show_share_progress(&self, done: usize, total: usize) {
        if let Some(app) = self.app.upgrade() {
            let share = app.global::<Share>();
            share.set_busy(done == 0 || self.sharing.borrow().running.is_some());
            share.set_done(done as i32);
            share.set_total(total as i32);
        }
    }

    fn finish_share(&self, prepared: &Prepared, destination: &Destination) {
        if self.sharing.borrow_mut().running.take().is_none() {
            return;
        }
        self.close_share();
        for (song, error) in &prepared.failures {
            eprintln!("sharing {}: {error}", song.display());
        }
        if !prepared.failures.is_empty() {
            let failed = song_count(prepared.failures.len());
            self.notify(&format!("{failed} could not be shared"));
        } else if let Destination::Folder(folder) = destination {
            let saved = song_count(prepared.files.len());
            self.notify(&format!("{saved} saved in {}", name_of(folder)));
        }
        if matches!(destination, Destination::Clipboard) && !prepared.files.is_empty() {
            self.copy_files(&prepared.files);
        }
    }

    fn copy_files(&self, files: &[PathBuf]) {
        let mut sharing = self.sharing.borrow_mut();
        let copied = match &mut sharing.clipboard {
            Some(clipboard) => clipboard.set().file_list(files),
            None => Clipboard::new().and_then(|mut clipboard| {
                clipboard.set().file_list(files)?;
                sharing.clipboard = Some(clipboard);
                Ok(())
            }),
        };
        match report("clipboard", copied) {
            Some(()) => self.notify(&format!(
                "{} copied, ready to paste",
                song_count(files.len())
            )),
            None => self.notify("The songs could not be copied"),
        }
    }

    /// Waits for the songs being written, so that no half-written file stays behind.
    pub fn stop_sharing(&self) {
        let running = self.sharing.borrow_mut().running.take();
        if let Some(Running { task, worker }) = running {
            drop(task);
            let _ = worker.join();
        }
    }
}

fn start_afresh(folder: &Path) -> std::io::Result<()> {
    if folder.exists() {
        std::fs::remove_dir_all(folder)?;
    }
    std::fs::create_dir_all(folder)
}
