mod scene;

use std::cell::{Cell, RefCell};
use std::time::Duration;

use slint::{Color, ComponentHandle, Image, Rgb8Pixel, SharedPixelBuffer, Timer, TimerMode};

use crate::Deck;
use crate::session::{Session, with_session};
pub use scene::Area;
use scene::Scene;

const FRAME: Duration = Duration::from_millis(66);
/// Slow enough to cost next to nothing.
const RESTING_FRAME: Duration = Duration::from_millis(500);

#[derive(Default)]
pub struct Texture {
    scene: RefCell<Scene>,
    hidden: Cell<bool>,
    /// Paused, it drifts only in the window in use: desktops do not tell which ones are covered.
    in_use: Cell<bool>,
    timer: Timer,
}

impl Session {
    pub fn hide_texture(&self, hidden: bool) {
        self.texture.hidden.set(hidden);
        if !hidden {
            self.wake_texture();
        }
    }

    pub fn use_texture(&self, in_use: bool) {
        self.texture.in_use.set(in_use);
        if in_use {
            self.wake_texture();
        }
    }

    /// The colour comes in dot by dot when a hidden window opens.
    pub fn reveal_texture(&self) {
        if self.texture.hidden.replace(false) {
            self.texture.scene.borrow_mut().arrive();
        }
        self.wake_texture();
    }

    pub fn turn_texture(&self, colour: Color) {
        let colour = [colour.red(), colour.green(), colour.blue()];
        self.texture.scene.borrow_mut().turn(colour);
        self.wake_texture();
    }

    pub fn wake_texture(&self) {
        if self.texture.hidden.get() {
            return;
        }
        self.show_texture();
        self.move_texture_every(FRAME);
    }

    fn move_texture_every(&self, frame: Duration) {
        let timer = &self.texture.timer;
        if !timer.running() {
            timer.start(TimerMode::Repeated, frame, || {
                with_session(Session::move_texture)
            });
        } else if timer.interval() != frame {
            timer.set_interval(frame);
        }
    }

    fn move_texture(&self) {
        let timer = &self.texture.timer;
        let is_playing = self.player.borrow().is_playing();
        if self.texture.hidden.get() || !(is_playing || self.shows_texture()) {
            timer.stop();
            return;
        }
        let loudness = self.loudness_now();
        let mut scene = self.texture.scene.borrow_mut();
        scene.advance(timer.interval(), is_playing, loudness);
        let is_resting = !is_playing && scene.is_resting();
        drop(scene);
        if self.shows_texture() {
            self.show_texture();
        }
        self.show_progress();
        if is_resting && !self.texture.in_use.get() {
            timer.stop();
        } else {
            self.move_texture_every(if is_resting { RESTING_FRAME } else { FRAME });
        }
    }

    fn shows_texture(&self) -> bool {
        self.settings.borrow().appearance.living_texture
    }

    fn show_texture(&self) {
        if let Some(app) = self.app.upgrade() {
            let deck = app.global::<Deck>();
            deck.set_texture_frame(deck.get_texture_frame().wrapping_add(1));
        }
    }

    pub fn drawn_texture(&self, area: &Area, rows: usize) -> Image {
        if !self.shows_texture() || area.width == 0 || area.height == 0 {
            return Image::default();
        }
        let pixels = self.texture.scene.borrow().drawn(area, rows);
        Image::from_rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(
            pixels.as_flattened(),
            area.width as u32,
            area.height as u32,
        ))
    }
}
