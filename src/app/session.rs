use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adrenaline::checkup::approvals::Approval;
use adrenaline::files::name_of;
use adrenaline::library::artwork::ThumbnailCache;
use adrenaline::library::backup::Opened;
use adrenaline::library::catalog::Catalog;
use adrenaline::library::folder::LibraryFolder;
use adrenaline::library::groups::Grouping;
use adrenaline::library::journal::Batch;
use adrenaline::library::scanner;
use adrenaline::library::store::{self, Store};
use adrenaline::playback::engine::Event;
use adrenaline::playback::mixer::Failure;
use adrenaline::playback::output::Device;
use adrenaline::playback::player::Player;
use adrenaline::settings::Settings;
use anyhow::Context;
use directories::ProjectDirs;
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, Weak};

use crate::browsing::View;
use crate::browsing::drag_and_drop::Dragged;
use crate::browsing::group_model::GroupModel;
use crate::browsing::places::LeftPlaces;
use crate::browsing::song_model::SongModel;
use crate::checkup::cover_search::CoverSearch;
use crate::checkup::view::CheckupView;
use crate::covers::Covers;
use crate::editor::editing::Editing;
use crate::errors::report;
use crate::inbox::view::InboxView;
use crate::library::choice::open_library;
use crate::library::folder_watcher::FolderWatcher;
use crate::menus::OpenMenu;
use crate::player::bedtime::Countdown;
use crate::player::deck::Waveform;
use crate::player::large_cover::LargeCover;
use crate::player::lyrics::LyricsView;
use crate::player::texture::Texture;
use crate::playlists::Shelves;
use crate::question::WhenAgreed;
use crate::rules::LibraryRules;
use crate::share::Sharing;
use crate::statistics::StatisticsView;
use crate::system::MediaControls;
use crate::task::Task;
use crate::tray::Tray;
use crate::undo::UndoStep;
use crate::updates::{UpdateWatch, is_restarted};
use crate::window::AskedSize;
use crate::{App, Deck, Groups, Guide, Queue, Shell, Songs, autostart, window};

const LARGEST_COVER: f32 = 168.0;
/// Sharp on screens scaled up to twice the size. The scale itself is only known once the window is open.
const CACHED_COVER: u32 = 2 * LARGEST_COVER as u32;
const SONG_COVER: f32 = 36.0;
const QUEUE_COVER: f32 = 44.0;
const TIME_TO_GET_IDLE: Duration = Duration::from_millis(1_500);
const DOWNLOADS: &str = "updates";
const NOTICE_TIME: Duration = Duration::from_secs(6);

thread_local! {
    static SESSION: RefCell<Option<Rc<Session>>> = const { RefCell::new(None) };
}

pub struct Session {
    pub app: Weak<App>,
    library: RefCell<LibraryFolder>,
    /// The library used unless a shared one is chosen.
    pub own_library: LibraryFolder,
    pub shared_files: PathBuf,
    pub icons: PathBuf,
    settings_path: PathBuf,
    pub settings: RefCell<Settings>,
    pub player: RefCell<Player>,
    pub view: RefCell<View>,
    pub places: LeftPlaces,
    pub shelves: RefCell<Shelves>,
    pub songs: Rc<SongModel>,
    pub up_next: Rc<SongModel>,
    pub suggestions: Rc<SongModel>,
    pub groups: Rc<GroupModel>,
    pub statistics: StatisticsView,
    pub covers: Rc<Covers>,
    pub waveform: Waveform,
    pub texture: Texture,
    pub lyrics: LyricsView,
    pub menu: RefCell<OpenMenu>,
    pub sharing: RefCell<Sharing>,
    pub dragged: RefCell<Dragged>,
    pub checkup: RefCell<CheckupView>,
    pub checkup_check: RefCell<Task>,
    /// What Checkup ignores, in the order it is shown.
    pub ignored: RefCell<Vec<Approval>>,
    /// What happened to the files, newest first.
    pub changes: RefCell<Vec<Batch>>,
    pub question: RefCell<Option<WhenAgreed>>,
    pub updates: RefCell<UpdateWatch>,
    pub downloads: PathBuf,
    pub inbox: RefCell<InboxView>,
    pub editing: RefCell<Option<Editing>>,
    pub lookup: RefCell<Option<Task>>,
    pub cover_search: RefCell<Option<CoverSearch>>,
    pub is_sending_listens: Cell<bool>,
    pub undo_steps: RefCell<Vec<UndoStep>>,
    pub tray: RefCell<Option<Tray>>,
    pub media_controls: RefCell<Option<MediaControls>>,
    pub following: RefCell<Option<Task>>,
    pub library_watcher: RefCell<Option<FolderWatcher>>,
    pub inbox_watcher: RefCell<Option<FolderWatcher>>,
    pub outputs: RefCell<Vec<Device>>,
    pub graph_size: Cell<(f32, f32)>,
    pub asked_size: AskedSize,
    pub large_cover: LargeCover,
    pub countdown: Countdown,
    pub library_rules: RefCell<LibraryRules>,
    pub save_timer: Timer,
    pub reading_timer: Timer,
    notice_timer: Timer,
}

pub fn directories() -> anyhow::Result<ProjectDirs> {
    ProjectDirs::from("", "", "adrenaline").context("no home directory was found")
}

/// Nothing is started when the library cannot be opened and the user closes the question about it.
pub fn start(app: &App) -> anyhow::Result<Option<Rc<Session>>> {
    let directories = directories()?;
    std::fs::create_dir_all(directories.config_dir())?;
    let settings_path = directories.config_dir().join("settings.toml");
    let is_first_start = !settings_path.exists();
    let mut settings = Settings::load(&settings_path).unwrap_or_else(|error| {
        eprintln!("settings: {error}");
        let _ = std::fs::copy(&settings_path, settings_path.with_extension("toml.damaged"));
        Settings::default()
    });
    let own_library = LibraryFolder::at(directories.data_dir(), settings.music_folders.clone());
    let downloads = directories.cache_dir().join(DOWNLOADS);
    let Some((library, opened)) = open_library(&mut settings, &own_library, &downloads)? else {
        return Ok(None);
    };
    let Opened {
        store,
        tracks,
        recovery,
    } = opened;
    if store.standards()?.is_none() {
        store.save_standards(&settings.standards)?;
    }
    let catalog = Arc::new(Catalog::new(tracks));
    prepare_groups(catalog.clone());
    let cache = ThumbnailCache::new(directories.cache_dir().join("covers"), CACHED_COVER);
    let covers = Rc::new(Covers::new(app.as_weak(), cache)?);
    let session = Rc::new(Session {
        app: app.as_weak(),
        player: RefCell::new(Player::new(catalog.clone())?),
        view: RefCell::new(View::new(catalog)),
        places: LeftPlaces::default(),
        shelves: RefCell::new(Shelves::new(
            store.playlists()?,
            settings.appearance.all_playlists,
        )),
        songs: Rc::new(SongModel::new(covers.clone(), SONG_COVER)),
        up_next: Rc::new(SongModel::new(covers.clone(), QUEUE_COVER)),
        suggestions: Rc::new(SongModel::new(covers.clone(), QUEUE_COVER)),
        groups: Rc::new(GroupModel::new(covers.clone(), LARGEST_COVER)),
        statistics: StatisticsView::new(&covers),
        covers,
        waveform: Waveform::default(),
        texture: Texture::default(),
        lyrics: LyricsView::default(),
        menu: RefCell::default(),
        sharing: RefCell::default(),
        dragged: RefCell::default(),
        checkup: RefCell::default(),
        checkup_check: RefCell::default(),
        ignored: RefCell::default(),
        changes: RefCell::default(),
        question: RefCell::default(),
        updates: RefCell::default(),
        downloads,
        inbox: RefCell::default(),
        editing: RefCell::default(),
        lookup: RefCell::default(),
        cover_search: RefCell::default(),
        is_sending_listens: Cell::new(false),
        undo_steps: RefCell::default(),
        tray: RefCell::default(),
        media_controls: RefCell::default(),
        following: RefCell::default(),
        library_watcher: RefCell::default(),
        inbox_watcher: RefCell::default(),
        outputs: RefCell::default(),
        graph_size: Cell::default(),
        asked_size: AskedSize::default(),
        large_cover: LargeCover::default(),
        countdown: Countdown::default(),
        library_rules: RefCell::default(),
        save_timer: Timer::default(),
        reading_timer: Timer::default(),
        notice_timer: Timer::default(),
        shared_files: directories.cache_dir().join("shared"),
        icons: directories.cache_dir().join("icons"),
        library: RefCell::new(library),
        own_library,
        settings_path,
        settings: RefCell::new(settings),
    });
    app.global::<Songs>()
        .set_rows(ModelRc::from(session.songs.clone()));
    app.global::<Queue>()
        .set_rows(ModelRc::from(session.up_next.clone()));
    app.global::<Queue>()
        .set_suggestions(ModelRc::from(session.suggestions.clone()));
    app.global::<Groups>()
        .set_cards(ModelRc::from(session.groups.clone()));
    app.global::<Deck>()
        .set_volume(session.settings.borrow().volume);
    session
        .player
        .borrow_mut()
        .apply(&session.settings.borrow());
    if (session.settings.borrow().resume || is_restarted())
        && let Some(saved) = store.saved_queue()?
    {
        let shuffled = session.settings.borrow().shuffle;
        session.player.borrow_mut().restore(saved, shuffled);
    }
    session.remember_locations(store.locations().clone());
    window::connect(app, &session);
    session.connect_deck(app);
    session.connect_places(app);
    session.connect_browsing(app);
    session.connect_playlists(app);
    session.connect_up_next(app);
    session.connect_menus(app);
    session.connect_share(app);
    session.connect_drag_and_drop(app);
    session.connect_inbox(app);
    session.connect_checkup(app);
    session.connect_ignored(app);
    session.connect_changes(app);
    session.connect_question(app);
    session.connect_editor(app);
    session.connect_statistics(app);
    session.connect_preferences(app);
    session.connect_rules(app);
    session.connect_equalizer(app);
    session.connect_effects(app);
    session.connect_lyrics(app);
    session.connect_listening_history(app);
    session.refresh_songs();
    session.start_at_current_song();
    session.renew_mixes();
    session.refresh_playlists();
    session.show_playback();
    session.refresh_up_next();
    session.show_library_folders();
    if store.folders()?.is_empty() {
        app.global::<Guide>().invoke_start();
    }
    session.forward_engine_events()?;
    session.rescan();
    SESSION.set(Some(session.clone()));
    session.start_maintenance();
    session.tell_about_recovery(recovery);
    session.publish_media_controls();
    session.show_tray();
    if is_first_start && session.is_in_tray() {
        report("start with the computer", autostart::turn_on());
        session.show_preferences();
    }
    session.connect_updates(app);
    load_remaining_fonts_when_idle();
    Ok(Some(session))
}

fn prepare_groups(catalog: Arc<Catalog>) {
    std::thread::spawn(move || {
        for grouping in Grouping::ALL {
            catalog.groups(grouping);
        }
    });
}

fn load_remaining_fonts_when_idle() {
    Timer::single_shot(TIME_TO_GET_IDLE, || {
        with_session(|session| {
            if let Some(app) = session.app.upgrade() {
                app.global::<Shell>().set_loads_every_font(true);
            }
        });
    });
}

pub fn with_session(action: impl FnOnce(&Session) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        SESSION.with_borrow(|session| {
            if let Some(session) = session {
                action(session);
            }
        });
    });
}

impl Session {
    pub fn on(self: &Rc<Self>, action: impl Fn(&Self) + 'static) -> impl Fn() + 'static {
        let session = self.clone();
        move || action(&session)
    }

    pub fn on_row(
        self: &Rc<Self>,
        action: impl Fn(&Self, usize) + 'static,
    ) -> impl Fn(i32) + 'static {
        let session = self.clone();
        move |row| action(&session, row.max(0) as usize)
    }

    pub fn on_value<T>(
        self: &Rc<Self>,
        action: impl Fn(&Self, T) + 'static,
    ) -> impl Fn(T) + 'static {
        let session = self.clone();
        move |value| action(&session, value)
    }

    pub fn on_text(
        self: &Rc<Self>,
        action: impl Fn(&Self, &str) + 'static,
    ) -> impl Fn(SharedString) + 'static {
        let session = self.clone();
        move |text| action(&session, &text)
    }

    pub fn on_point(
        self: &Rc<Self>,
        action: impl Fn(&Self, f32, f32) + 'static,
    ) -> impl Fn(f32, f32) + 'static {
        let session = self.clone();
        move |x, y| action(&session, x, y)
    }

    pub fn close(&self) {
        self.stop_sharing();
        let saved = self.player.borrow().saved_queue();
        let listens = self.player.borrow_mut().finish_listening();
        self.record_listens(&listens);
        if let Some(saved) = saved {
            self.with_store("last queue", |store| store.save_queue(&saved));
        }
        report("settings", self.save_settings());
    }

    pub fn save_settings(&self) -> std::io::Result<()> {
        self.remember_playback_modes();
        self.settings.borrow().save(&self.settings_path)
    }

    pub fn remember_playback_modes(&self) {
        let player = self.player.borrow();
        let mut settings = self.settings.borrow_mut();
        settings.shuffle = player.is_shuffled();
        settings.repeat = player.repeat();
    }

    pub fn control(&self, action: impl FnOnce(&mut Player)) {
        action(&mut self.player.borrow_mut());
        self.show_playback();
        self.refresh_up_next();
    }

    fn forward_engine_events(&self) -> std::io::Result<()> {
        let events = self.player.borrow().events();
        std::thread::Builder::new()
            .name("playback-events".into())
            .spawn(move || {
                for report in events {
                    with_session(move |session| {
                        if !session.player.borrow().is_outdated(&report) {
                            session.handle_engine_event(&report.event);
                        }
                    });
                }
            })?;
        Ok(())
    }

    fn handle_engine_event(&self, event: &Event) {
        if let Event::Failed(Failure { path, reason }) = event {
            eprintln!("could not play {}: {reason}", path.display());
            let name = name_of(path);
            self.notify(&format!("{name} could not be played"));
        }
        self.player.borrow_mut().handle(event);
        self.show_playback();
        if !matches!(event, Event::Position(_)) {
            self.refresh_up_next();
        }
    }

    pub fn library(&self) -> LibraryFolder {
        self.library.borrow().clone()
    }

    pub fn set_library(&self, library: LibraryFolder) {
        *self.library.borrow_mut() = library;
    }

    pub fn with_store<T>(
        &self,
        purpose: &str,
        work: impl FnOnce(&mut Store) -> store::Result<T>,
    ) -> Option<T> {
        let store = self.library().store();
        report(purpose, store.and_then(|mut store| work(&mut store)))
    }

    pub fn catalog(&self) -> Arc<Catalog> {
        self.view.borrow().catalog.clone()
    }

    pub fn rescan(&self) {
        let library = self.library();
        std::thread::spawn(move || rescan_in_place(&library));
    }

    pub fn use_catalog(&self, catalog: Catalog) {
        let catalog = Arc::new(catalog);
        prepare_groups(catalog.clone());
        self.player.borrow_mut().set_catalog(catalog.clone());
        self.view.borrow_mut().catalog = catalog;
    }

    pub fn replace_catalog(&self, catalog: Catalog) {
        self.use_catalog(catalog);
        self.show_catalog();
    }

    pub fn show_catalog(&self) {
        self.reload_playlists();
        self.show_library_folders();
        self.refresh_groups();
        self.refresh_songs();
        self.refresh_checkup();
        self.refresh_inbox();
        self.refresh_statistics();
        self.show_playback();
        self.show_current_song();
        self.refresh_up_next();
    }

    pub fn notify(&self, message: &str) {
        self.notify_with(message, "");
    }

    pub fn notify_with(&self, message: &str, action: &str) {
        if let Some(app) = self.app.upgrade() {
            app.global::<Shell>().set_notice(message.into());
            app.global::<Shell>().set_notice_action(action.into());
        }
        self.notice_timer
            .start(TimerMode::SingleShot, NOTICE_TIME, || {
                with_session(Session::dismiss_notice)
            });
    }

    pub fn offers_undo(&self) -> bool {
        self.app.upgrade().is_some_and(|app| {
            let shell = app.global::<Shell>();
            !shell.get_notice().is_empty() && !shell.get_notice_action().is_empty()
        })
    }

    pub fn dismiss_notice(&self) {
        if let Some(app) = self.app.upgrade() {
            app.global::<Shell>().set_notice("".into());
        }
    }
}

fn rescan_in_place(library: &LibraryFolder) {
    let scanned = || -> anyhow::Result<Option<Catalog>> {
        let mut store = library.store()?;
        let report = scanner::scan(&mut store)?;
        let changed = report.added + report.updated + report.removed > 0;
        Ok(if changed {
            Some(Catalog::new(store.tracks()?))
        } else {
            None
        })
    };
    match scanned() {
        Ok(Some(catalog)) => with_session(move |session| session.replace_catalog(catalog)),
        Ok(None) => {}
        Err(error) => eprintln!("library scan: {error:#}"),
    }
}
