use std::time::Duration;

use slint::{Timer, TimerMode};

use crate::session::{Session, with_session};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Bedtime {
    #[default]
    Never,
    AfterThisSong,
    InMinutes(u64),
}

impl Bedtime {
    pub const CHOICES: [Self; 5] = [
        Self::Never,
        Self::AfterThisSong,
        Self::InMinutes(15),
        Self::InMinutes(30),
        Self::InMinutes(60),
    ];

    pub fn label(self) -> String {
        match self {
            Self::Never => "Never".into(),
            Self::AfterThisSong => "After this song".into(),
            Self::InMinutes(minutes) => format!("In {minutes} minutes"),
        }
    }
}

#[derive(Default)]
pub struct Countdown(Timer);

impl Session {
    pub fn bedtime(&self) -> Bedtime {
        let countdown = &self.countdown.0;
        if countdown.running() {
            Bedtime::InMinutes(countdown.interval().as_secs() / 60)
        } else if self.player.borrow().stops_after_current() {
            Bedtime::AfterThisSong
        } else {
            Bedtime::Never
        }
    }

    pub fn set_bedtime(&self, bedtime: Bedtime) {
        self.countdown.0.stop();
        if let Bedtime::InMinutes(minutes) = bedtime {
            let time = Duration::from_secs(minutes * 60);
            self.countdown
                .0
                .start(TimerMode::SingleShot, time, || with_session(Session::pause));
        }
        self.control(|player| player.stop_after_current(bedtime == Bedtime::AfterThisSong));
    }

    fn pause(&self) {
        self.control(|player| {
            if player.is_playing() {
                player.toggle();
            }
        });
    }
}
