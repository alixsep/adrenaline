use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use adrenaline::domain::queue::Order;
use adrenaline::domain::track::Track;
use adrenaline::library::folder::LibraryFolder;
use adrenaline::playback::player::Player;
use adrenaline::playback::waveform;
use slint::{
    Color, ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode,
    VecModel,
};

use crate::browsing::song_model::clock;
use crate::errors::report;
use crate::player::texture::Area;
use crate::session::{Session, with_session};
use crate::{App, Deck, Page, PlayOrder, PlayingArtist, Theme};

pub const COVER: f32 = 136.0;
const BONE: Color = Color::from_rgb_u8(0xd9, 0xd5, 0xcc);
const INK: Rgba8Pixel = Rgba8Pixel {
    r: 0x0c,
    g: 0x0c,
    b: 0x0d,
    a: 0xff,
};
/// Three tenths of the ink, multiplied beforehand because the renderer would do it again for every frame.
const FADED_INK: Rgba8Pixel = Rgba8Pixel {
    r: 0x04,
    g: 0x04,
    b: 0x04,
    a: 0x4c,
};
const BAR: usize = 2;
const BAR_AND_GAP: usize = 3;
const SKIPPING_PAUSE: Duration = Duration::from_millis(120);

#[derive(Default)]
pub struct Waveform {
    levels: RefCell<Vec<f32>>,
    width: Cell<i32>,
    reader: Timer,
}

impl Session {
    pub fn connect_deck(self: &Rc<Self>, app: &App) {
        let deck = app.global::<Deck>();
        let control = |action: fn(&mut Player)| self.on(move |session| session.control(action));
        deck.on_toggle(self.on(Self::play_or_pause));
        deck.on_next(control(Player::skip_forward));
        deck.on_previous(control(Player::skip_backward));
        deck.on_change_order(control(Player::change_order));
        deck.on_menu(self.on_point(Self::open_playing_menu));
        deck.on_large_cover_resized(self.on_value(Self::resize_large_cover));
        deck.on_show_song(self.on(Self::locate_current));
        let session = self.clone();
        deck.on_show_artist(move |row, adds| session.show_playing_artist(row as usize, adds));
        deck.on_show_album(self.on(|session| session.show_group_of_current(Page::Albums)));
        deck.on_seek(self.on_value(|session, fraction| {
            session.control(|player| {
                if let Some(duration) = player.current().map(|track| track.audio.duration) {
                    player.seek(duration.mul_f32(fraction));
                }
            });
        }));
        let session = self.clone();
        deck.on_time_at(move |fraction, _| {
            let player = session.player.borrow();
            let duration = player.current().map(|track| track.audio.duration);
            clock(duration.unwrap_or_default().mul_f32(fraction)).into()
        });
        deck.on_volume_changed(self.on_value(Self::set_volume));
        let session = self.clone();
        deck.on_drawn_texture(move |x, y, width, height, rows, _| {
            let [x, y, width, height, rows] =
                [x, y, width, height, rows].map(|cells| cells.max(0) as usize);
            let area = Area {
                x,
                y,
                width,
                height,
            };
            session.drawn_texture(&area, rows)
        });
        let session = self.clone();
        deck.on_drawn_waveform(move |width, height, is_ahead, _| {
            session.waveform.width.set(width);
            let ink = if is_ahead { FADED_INK } else { INK };
            drawn(&session.waveform.levels.borrow(), width, height, ink).unwrap_or_default()
        });
    }

    fn set_volume(&self, volume: f32) {
        self.settings.borrow_mut().volume = volume;
        self.player.borrow_mut().set_volume(volume);
    }

    #[cfg_attr(windows, expect(dead_code, reason = "its tray does not scroll"))]
    pub fn change_volume(&self, change: f32) {
        let volume = (self.settings.borrow().volume + change).clamp(0.0, 1.0);
        self.set_volume(volume);
        if let Some(app) = self.app.upgrade() {
            app.global::<Deck>().set_volume(volume);
        }
    }

    pub fn play_or_pause(&self) {
        let shown = self.songs.ids();
        self.control(|player| match player.current() {
            Some(_) => player.toggle(),
            None => player.play_all(&shown, None),
        });
    }

    pub fn keep_playing(&self, plays: bool) {
        if self.player.borrow().is_playing() != plays {
            self.play_or_pause();
        }
    }

    pub fn show_playback(&self) {
        let listens = self.player.borrow_mut().take_listens();
        self.record_listens(&listens);
        self.show_playback_to_desktop();
        self.show_playback_in_tray();
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let deck = app.global::<Deck>();
        let player = self.player.borrow();
        let current = player.current().cloned();
        let duration = current
            .as_ref()
            .map(|track| track.audio.duration)
            .unwrap_or_default();
        if player.is_playing() && !deck.get_playing() {
            self.wake_texture();
        }
        deck.set_playing(player.is_playing());
        deck.set_order(match player.order() {
            Order::AsListed => PlayOrder::AsListed,
            Order::Shuffled => PlayOrder::Shuffled,
            Order::RepeatAll => PlayOrder::RepeatAll,
            Order::RepeatOne => PlayOrder::RepeatOne,
        });
        deck.set_elapsed(clock(player.position().min(duration)).into());
        drop(player);
        self.show_progress();

        let is_new = self
            .songs
            .set_current(current.as_ref().map(|track| track.id));
        if is_new {
            deck.set_total(clock(duration).into());
            self.show_current_song();
            self.read_waveform();
            self.refresh_lyrics();
            self.refresh_open_album();
            self.show_current_rows();
        }
        self.follow_lyrics();
    }

    pub fn show_current_song(&self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let deck = app.global::<Deck>();
        let current = self.player.borrow().current().cloned();
        deck.set_has_song(current.is_some());
        let tags = current.map(|track| track.tags.clone()).unwrap_or_default();
        deck.set_title(tags.title.into());
        deck.set_artist(tags.artists.join(", ").into());
        let artists = tags.artists.iter().enumerate();
        let artists = artists.map(|(index, name)| PlayingArtist {
            name: name.into(),
            until: tags.artists[..=index].join(", ").into(),
        });
        deck.set_artists(ModelRc::new(VecModel::from_iter(artists)));
        deck.set_album(tags.album.into());
        self.show_current_cover();
        self.renew_large_cover();
    }

    pub fn show_current_cover(&self) {
        self.describe_to_desktop();
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let current = self.player.borrow().current().cloned();
        let cover = current
            .as_ref()
            .and_then(|track| self.covers.sized(track, COVER));
        let is_coloured = cover.is_some();
        app.global::<Deck>().set_has_cover(is_coloured);
        app.global::<Deck>().set_cover(cover.unwrap_or_default());
        let colour = current.as_ref().and_then(|track| self.covers.colour(track));
        let chosen = self.settings.borrow().appearance.colour;
        let record = if chosen.is_some() {
            record_colour(chosen)
        } else if is_coloured {
            record_colour(colour)
        } else {
            BONE
        };
        app.global::<Theme>().set_chosen_record(record);
        self.turn_texture(record);
    }

    /// Counts in whole pixels, because every other progress would draw the same waveform again.
    pub fn show_progress(&self) {
        let player = self.player.borrow();
        let duration = player.current().map(|track| track.audio.duration);
        let duration = duration.unwrap_or_default();
        let progress = match duration.is_zero() {
            true => 0.0,
            false => player
                .position_now()
                .min(duration)
                .div_duration_f32(duration),
        };
        let progress = match self.waveform.width.get() as f32 {
            0.0 => progress,
            pixels => (progress * pixels).round() / pixels,
        };
        if let Some(app) = self.app.upgrade() {
            app.global::<Deck>().set_progress(progress);
        }
    }

    pub fn loudness_now(&self) -> f32 {
        let player = self.player.borrow();
        let levels = self.waveform.levels.borrow();
        let Some(track) = player.current().filter(|_| player.is_playing()) else {
            return 0.0;
        };
        let progress = player.position_now().div_duration_f32(track.audio.duration);
        let point = (progress * levels.len() as f32) as usize;
        levels.get(point).copied().unwrap_or_default()
    }

    fn read_waveform(&self) {
        let current = self.player.borrow().current().cloned();
        let known = current.and_then(|track| {
            self.with_store("waveform", |store| store.waveform(&track))
                .flatten()
        });
        *self.waveform.levels.borrow_mut() = known.unwrap_or_default();
        self.show_waveform();
        self.waveform
            .reader
            .start(TimerMode::SingleShot, SKIPPING_PAUSE, || {
                with_session(Session::prepare_waveforms)
            });
    }

    fn prepare_waveforms(&self) {
        let player = self.player.borrow();
        let songs = [player.current().cloned(), player.next_up().cloned()];
        let library = self.library();
        std::thread::spawn(move || {
            for song in songs.into_iter().flatten() {
                let levels = report("waveform", waveform_of(&library, &song));
                with_session(move |session| {
                    let is_current = session.player.borrow().current() == Some(&song);
                    let is_missing = session.waveform.levels.borrow().is_empty();
                    if is_current && is_missing {
                        *session.waveform.levels.borrow_mut() = levels.unwrap_or_default();
                        session.show_waveform();
                    }
                });
            }
        });
    }

    fn show_waveform(&self) {
        if let Some(app) = self.app.upgrade() {
            let deck = app.global::<Deck>();
            deck.set_has_waveform(!self.waveform.levels.borrow().is_empty());
            deck.set_waveform_version(deck.get_waveform_version().wrapping_add(1));
        }
    }
}

pub fn record_colour(rgb: Option<[u8; 3]>) -> Color {
    rgb.map_or(BONE, |[red, green, blue]| {
        Color::from_rgb_u8(red, green, blue)
    })
}

fn waveform_of(library: &LibraryFolder, track: &Track) -> anyhow::Result<Vec<f32>> {
    let store = library.store()?;
    if let Some(levels) = store.waveform(track)? {
        return Ok(levels);
    }
    let levels = waveform::read(&track.path)?;
    store.save_waveform(track, &levels)?;
    Ok(levels)
}

fn drawn(levels: &[f32], width: i32, height: i32, ink: Rgba8Pixel) -> Option<Image> {
    if levels.is_empty() || width <= 0 || height <= 0 {
        return None;
    }
    let (width, height) = (width as u32, height as u32);
    let mut picture = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
    let (columns, rows) = (width as usize, height as usize);
    let bars: Vec<usize> = (0..columns.div_ceil(BAR_AND_GAP))
        .map(|bar| {
            let start = bar * BAR_AND_GAP * levels.len() / columns;
            let end =
                ((bar + 1) * BAR_AND_GAP * levels.len() / columns).clamp(start + 1, levels.len());
            let level = levels[start..end].iter().copied().fold(0.0, f32::max);
            ((level * rows as f32) as usize).max(BAR)
        })
        .collect();
    for (row, line) in picture
        .make_mut_slice()
        .chunks_exact_mut(columns)
        .enumerate()
    {
        for (column, pixel) in line.iter_mut().enumerate() {
            if column % BAR_AND_GAP < BAR && rows - row <= bars[column / BAR_AND_GAP] {
                *pixel = ink;
            }
        }
    }
    Some(Image::from_rgba8_premultiplied(picture))
}
