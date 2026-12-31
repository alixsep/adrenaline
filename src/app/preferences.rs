use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use adrenaline::checkup::checks::RequiredField;
use adrenaline::domain::listen::{Measure, PlayRule};
use adrenaline::library::catalog::Catalog;
use adrenaline::library::dopamine;
use adrenaline::playback::loudness::LoudnessMode;
use adrenaline::playback::output::{self, Device};
use adrenaline::settings::{Column, RowSize, Settings};
use directories::BaseDirs;
use slint::{Color, ComponentHandle, ModelRc, TimerMode, VecModel};

use crate::autostart;
use crate::dialogs;
use crate::errors::report;
use crate::menus::{Action, Subject, line};
use crate::player::equalizer::decibels;
use crate::session::{Session, with_session};
use crate::updates::VERSION;
use crate::wording::song_count;
use crate::{App, ListeningHistory, Preferences, Songs, Theme, Toggleable, Updates};

const LEVELLING: [LoudnessMode; 3] = [LoudnessMode::Off, LoudnessMode::Track, LoudnessMode::Album];
const BITRATES: [u32; 4] = [128, 192, 256, 320];
const FIELDS: [(&str, RequiredField); 4] = [
    ("Title", RequiredField::Title),
    ("Artist", RequiredField::Artist),
    ("Album", RequiredField::Album),
    ("Track number", RequiredField::TrackNumber),
];
const COLUMNS: [(&str, Column); 6] = [
    ("Album", Column::Album),
    ("Genre", Column::Genre),
    ("Year", Column::Year),
    ("Added", Column::Added),
    ("Plays", Column::Plays),
    ("Rating", Column::Rating),
];
const ROW_SIZES: [(RowSize, f32); 3] = [
    (RowSize::Compact, 28.0),
    (RowSize::Normal, 36.0),
    (RowSize::Large, 48.0),
];
const SWATCHES: [[u8; 3]; 8] = [
    [0xff, 0x5a, 0x36],
    [0xf2, 0xa9, 0x3b],
    [0xc9, 0xd6, 0x4a],
    [0x5f, 0xc2, 0x7a],
    [0x45, 0xb8, 0xb0],
    [0x6a, 0xa5, 0xee],
    [0xb0, 0x8c, 0xf0],
    [0xec, 0x7f, 0xae],
];
const MEASURES: [Measure; 2] = [Measure::Percent, Measure::Seconds];
const PLAY_STEP: f32 = 5.0;
const LARGEST_PERCENT: f32 = 100.0;
const LARGEST_SECONDS: f32 = 240.0;
const SAVE_DELAY: Duration = Duration::from_secs(1);
const SOURCE_CODE: &str = "https://github.com/alixsep/adrenaline";
const SUPPORT: &str = "https://alixsep.com";

impl Session {
    pub fn connect_preferences(self: &Rc<Self>, app: &App) {
        let page = app.global::<Preferences>();
        page.set_version(VERSION.into());
        page.set_has_dopamine(dopamine_database().is_some());
        page.set_swatches(list(SWATCHES.map(|[r, g, b]| Color::from_rgb_u8(r, g, b))));
        page.set_bitrates(list(
            BITRATES.map(|bitrate| format!("{bitrate} kbps").into()),
        ));

        self.connect_folders(app);
        page.on_remove_folder(self.on_row(Self::ask_to_remove_folder));
        page.on_rescan(self.on(|session| {
            session.notify("Checking your folders for changes");
            session.rescan();
        }));
        page.on_save_copy(self.on(Self::save_copy));
        page.on_restore_copy(self.on(Self::choose_copy));
        page.on_share_library(|| {
            dialogs::choose_folder("Choose a folder for your library", |session, folder| {
                session.share_library(&folder);
            });
        });
        page.on_stop_sharing_library(self.on(Self::stop_sharing_library));
        page.on_import_dopamine(self.on(Self::import_dopamine));
        page.on_open_source(|| open_in_browser(SOURCE_CODE));
        page.on_support(|| open_in_browser(SUPPORT));

        page.on_choose_output(offer_outputs);
        page.on_set_crossfade(self.on_value(|session, seconds: f32| {
            session.change_settings(|settings| settings.crossfade_seconds = seconds.round());
        }));
        page.on_set_levelling(self.on_row(|session, row| {
            session.change_settings(|settings| settings.loudness.mode = LEVELLING[row]);
        }));
        page.on_set_loudness(self.on_value(|session, gain: f32| {
            session.change_settings(|settings| {
                settings.loudness.pre_amp_db = (gain * 2.0).round() / 2.0;
            });
        }));
        page.on_toggle_clipping(self.on(|session| {
            session.change_settings(|settings| {
                settings.loudness.allow_clipping = !settings.loudness.allow_clipping;
            });
        }));
        page.on_set_play_measure(self.on_row(|session, row| {
            session.change_settings(|settings| settings.plays.measure = MEASURES[row]);
            session.refresh_statistics();
        }));
        page.on_set_play_amount(self.on_value(|session, amount| {
            session.change_settings(|settings| set_play_amount(&mut settings.plays, amount));
        }));
        page.on_toggle_online_lyrics(self.on(|session| {
            session.change_settings(|settings| settings.online_lyrics = !settings.online_lyrics);
        }));
        page.on_toggle_resume(self.on(|session| {
            session.change_settings(|settings| settings.resume = !settings.resume);
        }));

        page.on_set_keeps_playing(self.on_value(|session, keeps_playing| {
            session.change_settings(|settings| settings.keeps_playing_when_closed = keeps_playing);
            session.show_tray();
        }));

        page.on_toggle_starts_with_computer(self.on(|session| {
            report("start with the computer", autostart::toggle());
            session.show_preferences();
            session.show_tray();
        }));

        page.on_set_colour(self.on_value(|session, swatch| {
            let colour = usize::try_from(swatch).ok().map(|swatch| SWATCHES[swatch]);
            session.change_settings(|settings| settings.appearance.colour = colour);
            session.show_current_cover();
        }));
        page.on_toggle_texture(self.on(|session| {
            session.change_settings(|settings| {
                settings.appearance.living_texture = !settings.appearance.living_texture;
            });
            session.wake_texture();
        }));
        page.on_set_row_size(self.on_row(|session, row| {
            session.change_settings(|settings| settings.appearance.rows = ROW_SIZES[row].0);
            session.show_appearance();
        }));
        page.on_toggle_column(self.on_row(|session, row| {
            session.change_settings(|settings| {
                toggle(&mut settings.appearance.columns, COLUMNS[row].1);
            });
            session.show_appearance();
        }));

        page.on_set_bitrate(self.on_row(|session, row| {
            session.change_standards(|standards| {
                standards.minimum_lossy_bitrate = BITRATES[row];
            });
        }));
        page.on_toggle_guests(self.on(|session| {
            session.change_standards(|standards| {
                standards.guests_are_artists ^= true;
            });
        }));
        page.on_toggle_required(self.on_row(|session, row| {
            session.change_standards(|standards| {
                toggle(&mut standards.required, FIELDS[row].1);
            });
        }));
        page.on_keep_undo_days(self.on_row(|session, days| {
            session.change_settings(|settings| settings.undo_days = days as u32);
        }));
        page.on_keep_undo_gigabytes(self.on_row(|session, gigabytes| {
            session.change_settings(|settings| settings.undo_gigabytes = gigabytes as u32);
        }));
        self.show_preferences();
        self.show_appearance();
        self.show_equalizer();
    }

    pub fn change_settings(&self, change: impl FnOnce(&mut Settings)) {
        self.remember_playback_modes();
        change(&mut self.settings.borrow_mut());
        self.player.borrow_mut().apply(&self.settings.borrow());
        self.show_preferences();
        self.save_timer
            .start(TimerMode::SingleShot, SAVE_DELAY, || {
                with_session(|session| {
                    report("settings", session.save_settings());
                });
            });
    }

    pub fn show_preferences(&self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let page = app.global::<Preferences>();
        let settings = self.settings.borrow();
        let shared = settings.shared_library.as_deref();
        page.set_shared_library(
            shared
                .map(Path::to_string_lossy)
                .unwrap_or_default()
                .as_ref()
                .into(),
        );
        page.set_output(match &settings.output {
            Some(device) => device.name.as_str().into(),
            None => "System default".into(),
        });
        page.set_crossfade(settings.crossfade_seconds);
        page.set_levelling(row_of(&LEVELLING, |mode| *mode == settings.loudness.mode));
        page.set_loudness(settings.loudness.pre_amp_db);
        page.set_loudness_shift(decibels(settings.loudness.pre_amp_db).into());
        page.set_prevent_clipping(!settings.loudness.allow_clipping);
        page.set_online_lyrics(settings.online_lyrics);
        app.global::<Updates>()
            .set_looks_by_itself(settings.looks_for_updates);
        let user = settings
            .listenbrainz
            .as_ref()
            .map(|account| account.user.as_str());
        app.global::<ListeningHistory>()
            .set_user(user.unwrap_or_default().into());
        page.set_play_measure(row_of(&MEASURES, |known| *known == settings.plays.measure));
        page.set_play_amount(play_amount(&settings.plays));
        page.set_play_needed(play_needed(&settings.plays).into());
        page.set_starts_with_computer(autostart::is_on());
        page.set_resume(settings.resume);
        page.set_keeps_playing(settings.keeps_playing_when_closed);

        page.set_colour(match settings.appearance.colour {
            Some(colour) => row_of(&SWATCHES, |swatch| *swatch == colour),
            None => -1,
        });
        page.set_living_texture(settings.appearance.living_texture);
        page.set_row_size(row_of(&ROW_SIZES, |(size, _)| {
            *size == settings.appearance.rows
        }));
        page.set_columns(choices(&COLUMNS, &settings.appearance.columns));

        page.set_undo_days(settings.undo_days as i32);
        page.set_undo_gigabytes(settings.undo_gigabytes as i32);
    }

    pub fn show_standards(&self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let page = app.global::<Preferences>();
        let standards = &self.library_rules.borrow().standards;
        let bitrate = standards.minimum_lossy_bitrate;
        page.set_guests_are_artists(standards.guests_are_artists);
        page.set_bitrate(row_of(&BITRATES, |known| *known == bitrate));
        page.set_required(choices(&FIELDS, &standards.required));
    }

    fn show_appearance(&self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let settings = self.settings.borrow();
        let appearance = &settings.appearance;
        let songs = app.global::<Songs>();
        let shows = |column| appearance.columns.contains(&column);
        songs.set_with_album(shows(Column::Album));
        songs.set_with_genre(shows(Column::Genre));
        songs.set_with_year(shows(Column::Year));
        songs.set_with_added(shows(Column::Added));
        songs.set_with_plays(shows(Column::Plays));
        songs.set_with_rating(shows(Column::Rating));
        let height = ROW_SIZES
            .iter()
            .find(|(size, _)| *size == appearance.rows)
            .map_or(ROW_SIZES[1].1, |(_, height)| *height);
        app.global::<Theme>().set_row(height);
        self.songs.resize_covers(height);
    }

    fn import_dopamine(&self) {
        let library = self.library();
        std::thread::spawn(move || {
            let import = || -> anyhow::Result<(usize, Catalog)> {
                let source = dopamine_database().unwrap_or_default();
                let mut store = library.store()?;
                let matched = store.merge_history(&dopamine::read(&source)?)?;
                Ok((matched, Catalog::new(store.tracks()?)))
            };
            let result = import();
            with_session(move |session| match result {
                Ok((matched, catalog)) => {
                    session.replace_catalog(catalog);
                    session.notify(&format!("Brought over {}", song_count(matched)));
                }
                Err(error) => session.notify(&format!("Dopamine could not be read: {error}")),
            });
        });
    }

    fn show_outputs(&self, outputs: Vec<Device>, x: f32, y: f32) {
        let settings = self.settings.borrow();
        let current = settings.output.as_ref();
        let default = line("System default", Action::UseDefaultOutput);
        let mut lines = vec![default.chosen_if(current.is_none())];
        lines.extend(outputs.iter().enumerate().map(|(row, device)| {
            line(&device.name, Action::UseOutput(row))
                .chosen_if(current == Some(device))
                .separated_if(row == 0)
        }));
        drop(settings);
        *self.outputs.borrow_mut() = outputs;
        self.open_menu(lines, Subject::default(), (x, y));
    }

    pub fn use_output(&self, row: Option<usize>) {
        let device = row.and_then(|row| self.outputs.borrow().get(row).cloned());
        self.change_settings(|settings| settings.output = device);
    }
}

fn play_amount(rule: &PlayRule) -> f32 {
    match rule.measure {
        Measure::Percent => rule.percent as f32 / LARGEST_PERCENT,
        Measure::Seconds => rule.seconds as f32 / LARGEST_SECONDS,
    }
}

fn set_play_amount(rule: &mut PlayRule, amount: f32) {
    let stepped =
        |largest: f32| ((amount * largest / PLAY_STEP).round() * PLAY_STEP).max(PLAY_STEP) as u32;
    match rule.measure {
        Measure::Percent => rule.percent = stepped(LARGEST_PERCENT),
        Measure::Seconds => rule.seconds = stepped(LARGEST_SECONDS),
    }
}

pub fn play_needed(rule: &PlayRule) -> String {
    match rule.measure {
        Measure::Percent => format!("{}% of it", rule.percent),
        Measure::Seconds => format!("{} seconds", rule.seconds),
    }
}

fn offer_outputs(x: f32, y: f32) {
    std::thread::spawn(move || {
        let outputs = output::devices();
        with_session(move |session| session.show_outputs(outputs, x, y));
    });
}

fn dopamine_database() -> Option<PathBuf> {
    let database = BaseDirs::new()?.config_dir().join("Dopamine/Dopamine.db");
    database.is_file().then_some(database)
}

pub fn open_in_browser(address: &str) {
    report("browser", open::that_detached(address));
}

fn list<T: Clone + 'static, const N: usize>(items: [T; N]) -> ModelRc<T> {
    ModelRc::new(VecModel::from_iter(items))
}

fn choices<T: PartialEq + Copy>(all: &[(&str, T)], on: &[T]) -> ModelRc<Toggleable> {
    let choices = all.iter().map(|(name, item)| Toggleable {
        name: (*name).into(),
        on: on.contains(item),
    });
    ModelRc::new(VecModel::from_iter(choices))
}

fn toggle<T: PartialEq>(items: &mut Vec<T>, item: T) {
    match items.iter().position(|known| *known == item) {
        Some(index) => {
            items.remove(index);
        }
        None => items.push(item),
    }
}

fn row_of<T>(items: &[T], is_wanted: impl Fn(&T) -> bool) -> i32 {
    items
        .iter()
        .position(is_wanted)
        .map_or(-1, |row| row as i32)
}
