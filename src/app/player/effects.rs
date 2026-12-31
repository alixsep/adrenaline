use std::rc::Rc;

use adrenaline::playback::effects::{
    self, FASTEST, HIGHEST_FREQUENCY, HIGHEST_PITCH, LONGEST_SECONDS, LOWEST_FREQUENCY,
    NORMAL_SPEED, Preset, SHORTEST_SECONDS, SLOWEST,
};
use slint::ComponentHandle;

use crate::session::Session;
use crate::{App, Effects};

const HUNDREDTHS: f32 = 100.0;
const TENTHS: f32 = 10.0;
const KILO: f32 = 1_000.0;

impl Session {
    pub fn connect_effects(self: &Rc<Self>, app: &App) {
        let panel = app.global::<Effects>();
        let on_slider = |change: fn(&mut effects::Effects, f32)| {
            self.on_value(move |session, place| {
                session.change_effects(|effects| change(effects, place));
            })
        };
        panel.on_set_speed(on_slider(|effects, place| {
            effects.set_speed(rounded(value_at(place, SLOWEST, FASTEST), HUNDREDTHS));
        }));
        panel.on_set_pitch(on_slider(|effects, place| {
            effects.set_pitch(rounded((2.0 * place - 1.0) * HIGHEST_PITCH, TENTHS));
        }));
        panel.on_set_reverb(on_slider(|effects, place| {
            effects.room.amount = rounded(place, HUNDREDTHS);
        }));
        panel.on_set_length(on_slider(|effects, place| {
            let seconds = value_at(place, SHORTEST_SECONDS, LONGEST_SECONDS);
            effects.room.seconds = rounded(seconds, TENTHS);
        }));
        panel.on_set_size(on_slider(|effects, place| {
            effects.room.size = rounded(place, HUNDREDTHS);
        }));
        panel.on_set_low_cut(on_slider(|effects, place| {
            effects.room.set_low_cut(frequency_at(place));
        }));
        panel.on_set_high_cut(on_slider(|effects, place| {
            effects.room.set_high_cut(frequency_at(place));
        }));
        panel.on_toggle_link(self.on(|session| {
            session.change_effects(|effects| effects.set_linked(!effects.is_linked()));
        }));
        panel.on_use_preset(self.on_row(|session, row| {
            session.change_effects(|effects| effects.use_preset(Preset::ALL[row]));
        }));
        self.show_effects();
    }

    pub fn change_effects(&self, change: impl FnOnce(&mut effects::Effects)) {
        self.change_settings(|settings| change(&mut settings.effects));
        self.show_effects();
        self.show_playback();
    }

    fn show_effects(&self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let panel = app.global::<Effects>();
        let effects = self.settings.borrow().effects;
        let (speed, pitch, room) = (effects.speed(), effects.pitch(), effects.room);
        let speed_place = |speed| place_of(speed, SLOWEST, FASTEST);
        let preset = effects.preset();
        let row = Preset::ALL.iter().position(|known| Some(*known) == preset);
        panel.set_heard(effects.is_heard());
        panel.set_summary(summary(&effects).into());
        panel.set_preset(row.map_or(-1, |row| row as i32));
        panel.set_linked(effects.is_linked());
        panel.set_speed(speed_place(speed));
        panel.set_speed_step(speed_place(speed + 1.0 / HUNDREDTHS) - speed_place(speed));
        panel.set_speed_shown(format!("{speed:.2}×").into());
        panel.set_pitch(pitch / HIGHEST_PITCH / 2.0 + 0.5);
        panel.set_pitch_step(1.0 / TENTHS / HIGHEST_PITCH / 2.0);
        panel.set_pitch_shown(semitones(pitch).into());
        panel.set_reverb(room.amount);
        panel.set_reverb_shown(match room.amount {
            0.0 => "Off".into(),
            amount => percent(amount).into(),
        });
        panel.set_length(place_of(room.seconds, SHORTEST_SECONDS, LONGEST_SECONDS));
        panel.set_length_shown(format!("{:.1} seconds", room.seconds).into());
        panel.set_size(room.size);
        panel.set_size_shown(percent(room.size).into());
        let frequency_place = |hertz| place_of(hertz, LOWEST_FREQUENCY, HIGHEST_FREQUENCY);
        let (low, high) = (room.low_cut(), room.high_cut());
        panel.set_low_cut(frequency_place(low));
        panel.set_high_cut(frequency_place(high));
        panel.set_cuts_shown(format!("{} – {}", frequency(low), frequency(high)).into());
    }
}

/// Every part of a slider multiplies by as much, so that half as fast lies as far from the middle as twice as fast.
fn value_at(place: f32, lowest: f32, highest: f32) -> f32 {
    lowest * (highest / lowest).powf(place)
}

fn place_of(value: f32, lowest: f32, highest: f32) -> f32 {
    (value / lowest).log(highest / lowest)
}

/// To two digits, since nobody hears a finer step.
fn frequency_at(place: f32) -> f32 {
    let hertz = value_at(place, LOWEST_FREQUENCY, HIGHEST_FREQUENCY);
    rounded(hertz, 10f32.powf(1.0 - hertz.log10().floor()))
}

fn frequency(hertz: f32) -> String {
    if hertz < KILO {
        format!("{hertz:.0} Hz")
    } else {
        format!("{} kHz", rounded(hertz / KILO, TENTHS))
    }
}

fn rounded(value: f32, parts: f32) -> f32 {
    (value * parts).round() / parts
}

fn semitones(pitch: f32) -> String {
    let steps = rounded(pitch.abs(), TENTHS);
    let sign = match pitch {
        _ if steps == 0.0 => "",
        ..0.0 => "−",
        _ => "+",
    };
    format!("{sign}{steps:.1} semitones")
}

fn summary(effects: &effects::Effects) -> String {
    let change = match (effects.speed(), effects.pitch()) {
        _ if effects.preset() == Some(Preset::Nightcore) => "Nightcore",
        (..NORMAL_SPEED, _) => "Slowed",
        (speed, _) if speed > NORMAL_SPEED => "Sped up",
        (_, ..0.0) => "Pitched down",
        (_, pitch) if pitch > 0.0 => "Pitched up",
        _ => return "Reverb".into(),
    };
    if effects.room.amount > 0.0 {
        format!("{change} + reverb")
    } else {
        change.into()
    }
}

fn percent(part: f32) -> String {
    format!("{:.0}%", part * 100.0)
}
