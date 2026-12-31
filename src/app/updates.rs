use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use adrenaline::releases::{Release, ReleaseError};
use anyhow::ensure;
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::window::Window;
use slint::{ComponentHandle, Timer, TimerMode};

use crate::errors::report;
use crate::preferences::open_in_browser;
use crate::session::{Session, with_session};
use crate::system::{self, Installation};
use crate::{App, Updates, autostart};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Tells the next copy that the one before it is only just ending.
pub const RESTARTED: &str = "--restarted";
const PLAYING: &str = "--playing";
const NOTHING_NEWER: &str = "This is the newest version";
const TIME_TO_START: Duration = Duration::from_secs(8);
const BETWEEN_LOOKS: Duration = Duration::from_hours(4);
const AFTER_A_FAILURE: Duration = Duration::from_mins(20);
const BETWEEN_REMINDERS: Duration = Duration::from_hours(24);

/// A newer version. Its download is there and checked if this copy can install it by itself.
#[derive(Clone)]
pub struct Update {
    pub version: String,
    page: String,
    prepared: Option<(Installation, PathBuf)>,
}

impl Update {
    pub fn look(downloads: &Path) -> anyhow::Result<Option<Self>> {
        let newer = Release::latest()?.filter(|release| release.is_newer_than(VERSION));
        let Some(release) = newer else {
            let _ = std::fs::remove_dir_all(downloads);
            return Ok(None);
        };
        let file = Installation::find().and_then(|installation| {
            let file = release.file(&installation.download())?;
            Some((installation, file))
        });
        let prepared = match file.map(|(here, file)| (here, file.download(downloads))) {
            Some((installation, Ok(file))) => Some((installation, file)),
            // The version is still worth knowing about, and can be had from its page.
            Some((_, Err(ReleaseError::Damaged))) | None => None,
            Some((_, Err(error))) => return Err(error.into()),
        };
        Ok(Some(Self {
            version: release.version().to_owned(),
            page: release.page,
            prepared,
        }))
    }

    pub fn can_install(&self) -> bool {
        self.prepared.is_some()
    }

    pub fn install(&self) -> anyhow::Result<()> {
        if let Some((installation, file)) = &self.prepared {
            installation.install(file, &self.version)?;
        }
        Ok(())
    }

    /// The program is started where it was installed, since it no longer runs from the file it came from.
    pub fn start_again(&self, arguments: &[&str]) {
        if let Some((installation, _)) = &self.prepared {
            let started = system::command(installation.program())
                .arg(RESTARTED)
                .args(arguments)
                .spawn();
            report("starting again", started);
        }
    }
}

pub fn is_restarted() -> bool {
    std::env::args().any(|argument| argument == RESTARTED)
}

fn was_playing() -> bool {
    std::env::args().any(|argument| argument == PLAYING)
}

pub fn name_and_version(version: &str) -> String {
    format!("Adrenaline {version}")
}

/// A new version has to start here before it takes the place of this one.
pub fn ensure_it_starts(program: &Path, version: &str) -> anyhow::Result<()> {
    let answer = system::command(program).arg("--version").output()?;
    let is_right = String::from_utf8_lossy(&answer.stdout).trim() == name_and_version(version);
    ensure!(
        is_right,
        "the new version does not start on this computer, so nothing was changed"
    );
    Ok(())
}

#[derive(Default)]
pub struct UpdateWatch {
    update: Option<Update>,
    look_timer: Timer,
    reminder: Timer,
    /// How the new version starts, once it is installed.
    arguments: Option<Vec<&'static str>>,
}

impl Session {
    pub fn connect_updates(self: &Rc<Self>, app: &App) {
        let updates = app.global::<Updates>();
        updates.set_status(name_and_version(VERSION).into());
        updates.on_look(self.on(|session| session.look_for_updates()));
        updates.on_toggle(self.on(|session| {
            session.change_settings(|settings| {
                settings.looks_for_updates = !settings.looks_for_updates;
            });
            session.look_for_updates_after(Duration::ZERO);
        }));
        updates.on_install(self.on(Self::install_update));
        updates.on_open_page(self.on(|session| {
            if let Some(update) = &session.updates.borrow().update {
                open_in_browser(&update.page);
            }
        }));
        self.look_for_updates_after(TIME_TO_START);
        if was_playing() {
            self.keep_playing(true);
        }
    }

    fn look_for_updates_after(&self, pause: Duration) {
        let watch = self.updates.borrow();
        watch.look_timer.stop();
        if self.settings.borrow().looks_for_updates {
            watch.look_timer.start(TimerMode::SingleShot, pause, || {
                with_session(Session::look_for_updates)
            });
        }
    }

    fn look_for_updates(&self) {
        self.show_update_status("Looking for a new version");
        let downloads = self.downloads.clone();
        std::thread::spawn(move || {
            let found = Update::look(&downloads);
            with_session(move |session| session.finish_looking(found));
        });
    }

    fn finish_looking(&self, found: anyhow::Result<Option<Update>>) {
        let pause = match found {
            Ok(Some(update)) => {
                self.show_update_status(&format!("{} is ready", name_and_version(&update.version)));
                self.offer_update(update);
                BETWEEN_LOOKS
            }
            Ok(None) => {
                self.show_update_status(NOTHING_NEWER);
                BETWEEN_LOOKS
            }
            Err(error) => {
                eprintln!("updates: {error:#}");
                self.show_update_status(
                    "New versions could not be looked for, maybe because you are offline",
                );
                AFTER_A_FAILURE
            }
        };
        self.look_for_updates_after(pause);
    }

    fn show_update_status(&self, status: &str) {
        if let Some(app) = self.app.upgrade() {
            app.global::<Updates>().set_status(status.into());
        }
    }

    fn offer_update(&self, update: Update) {
        let mut watch = self.updates.borrow_mut();
        let known = watch.update.as_ref().map(|known| &known.version);
        if known == Some(&update.version) {
            return;
        }
        if let Some(app) = self.app.upgrade() {
            let updates = app.global::<Updates>();
            updates.set_version(update.version.as_str().into());
            updates.set_can_install(update.can_install());
            let prepared = update.prepared.as_ref();
            updates.set_needs_password(prepared.is_some_and(|(here, _)| here.needs_password()));
            updates.set_problem("".into());
        }
        watch.update = Some(update);
        watch
            .reminder
            .start(TimerMode::Repeated, BETWEEN_REMINDERS, || {
                with_session(Session::remind_of_update)
            });
        drop(watch);
        self.show_playback_in_tray();
        self.remind_of_update();
    }

    fn remind_of_update(&self) {
        let (Some(app), Some(version)) = (self.app.upgrade(), self.newer_version()) else {
            return;
        };
        app.global::<Updates>().set_open(true);
        let is_in_use = app.window().with_winit_window(Window::has_focus);
        if is_in_use != Some(true) || self.is_mini() {
            system::notify(
                &format!("{} is ready", name_and_version(&version)),
                "Open Adrenaline to update. It only takes a few seconds.",
            );
        }
    }

    fn is_mini(&self) -> bool {
        self.settings.borrow().window.mini
    }

    pub fn newer_version(&self) -> Option<String> {
        let watch = self.updates.borrow();
        watch.update.as_ref().map(|update| update.version.clone())
    }

    /// Files that are being changed and edits that are not saved come first.
    pub fn install_update(&self) {
        let update = self.updates.borrow().update.clone();
        let (Some(app), Some(update)) = (self.app.upgrade(), update) else {
            return;
        };
        let updates = app.global::<Updates>();
        if updates.get_installing() || self.is_waiting_for_files() || !self.may_close() {
            return;
        }
        if !update.can_install() {
            open_in_browser(&update.page);
            return;
        }
        updates.set_problem("".into());
        updates.set_installing(true);
        updates.set_open(true);
        std::thread::spawn(move || {
            let installed = update.install();
            with_session(move |session| session.finish_installing(installed));
        });
    }

    fn finish_installing(&self, installed: anyhow::Result<()>) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        app.global::<Updates>().set_installing(false);
        match installed {
            Ok(()) => {
                self.updates.borrow_mut().arguments = Some(self.arguments_to_go_on(&app));
                report("quit", slint::quit_event_loop());
            }
            Err(error) => {
                eprintln!("update: {error:#}");
                app.global::<Updates>()
                    .set_problem(format!("That did not work: {error}.").into());
            }
        }
    }

    /// What was playing and whether the window was open is as before.
    fn arguments_to_go_on(&self, app: &App) -> Vec<&'static str> {
        let is_playing = self.player.borrow().is_playing();
        let is_hidden = !app.window().is_visible();
        let playing = is_playing.then_some(PLAYING);
        let hidden = is_hidden.then_some(autostart::IN_TRAY);
        playing.into_iter().chain(hidden).collect()
    }

    pub fn start_again_if_updated(&self) {
        let watch = self.updates.borrow();
        if let (Some(update), Some(arguments)) = (&watch.update, &watch.arguments) {
            update.start_again(arguments);
        }
    }
}
