use std::cell::Cell;
use std::time::Duration;

use adrenaline::library::artwork::Thumbnail;
use adrenaline::library::tags;
use slint::{ComponentHandle, Timer, TimerMode};

use crate::covers::to_image;
use crate::player::deck::COVER;
use crate::session::{Session, with_session};
use crate::{App, Deck};

const TIME_TO_SETTLE: Duration = Duration::from_millis(120);

/// The playing song's cover in the size it is shown at, read only while something shows it larger than the deck does.
#[derive(Default)]
pub struct LargeCover {
    wanted: Cell<f32>,
    settle: Timer,
}

impl Session {
    pub fn resize_large_cover(&self, size: i32) {
        self.large_cover.wanted.set(size as f32);
        if size as f32 > COVER {
            self.large_cover
                .settle
                .start(TimerMode::SingleShot, TIME_TO_SETTLE, || {
                    with_session(Session::load_large_cover)
                });
        } else {
            self.large_cover.settle.stop();
            self.clear_large_cover();
        }
    }

    pub fn renew_large_cover(&self) {
        self.clear_large_cover();
        self.load_large_cover();
    }

    fn clear_large_cover(&self) {
        if let Some(app) = self.app.upgrade() {
            let deck = app.global::<Deck>();
            deck.set_has_large_cover(false);
            deck.set_large_cover(Default::default());
        }
    }

    fn large_cover_pixels(&self, app: &App) -> u32 {
        (self.large_cover.wanted.get() * app.window().scale_factor()).round() as u32
    }

    fn load_large_cover(&self) {
        let current = self.player.borrow().current().cloned();
        let (Some(app), Some(track)) = (self.app.upgrade(), current) else {
            return;
        };
        if self.large_cover.wanted.get() <= COVER {
            return;
        }
        let pixels = self.large_cover_pixels(&app);
        std::thread::spawn(move || {
            let cover = tags::read_cover(&track.path)
                .and_then(|cover| Thumbnail::from_cover(&cover, pixels));
            let Some(cover) = cover else { return };
            with_session(move |session| {
                let Some(app) = session.app.upgrade() else {
                    return;
                };
                let is_current = session.player.borrow().current() == Some(&track);
                if is_current && session.large_cover_pixels(&app) == pixels {
                    let deck = app.global::<Deck>();
                    deck.set_large_cover(to_image(&cover));
                    deck.set_has_large_cover(true);
                }
            });
        });
    }
}
