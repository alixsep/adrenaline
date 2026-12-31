mod limiter;
mod reverb;
mod tape;

use serde::{Deserialize, Serialize};

use super::source::CHANNELS;

pub use limiter::Limiter;
pub use reverb::{
    HIGHEST_FREQUENCY, LONGEST_SECONDS, LOWEST_FREQUENCY, Reverb, Room, SHORTEST_SECONDS,
};
pub use tape::{Stretching, Supply, Tape};

type Frame = [f32; CHANNELS];

pub const SLOWEST: f32 = 0.5;
pub const FASTEST: f32 = 2.0;
pub const NORMAL_SPEED: f32 = 1.0;
/// In semitones, and as far down.
pub const HIGHEST_PITCH: f32 = SEMITONES;
const SEMITONES: f32 = 12.0;
const CLOSE_ENOUGH: f64 = 1e-4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Normal,
    Slowed,
    Nightcore,
}

impl Preset {
    pub const ALL: [Self; 3] = [Self::Normal, Self::Slowed, Self::Nightcore];

    fn speed(self) -> f32 {
        match self {
            Self::Normal => NORMAL_SPEED,
            Self::Slowed => 0.84,
            Self::Nightcore => 1.25,
        }
    }

    /// Presets without reverb leave the room as it was set up.
    fn room(self, current: Room) -> Room {
        match self {
            Self::Normal | Self::Nightcore => Room {
                amount: 0.0,
                ..current
            },
            Self::Slowed => Room {
                amount: 0.15,
                high_cut: 5_000.0,
                ..Room::default()
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Effects {
    speed: f32,
    /// In semitones.
    pitch: f32,
    is_linked: bool,
    pub room: Room,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            speed: NORMAL_SPEED,
            pitch: 0.0,
            is_linked: true,
            room: Room::default(),
        }
    }
}

impl Effects {
    pub fn speed(&self) -> f32 {
        self.speed.clamp(SLOWEST, FASTEST)
    }

    pub fn pitch(&self) -> f32 {
        if self.is_linked {
            SEMITONES * self.speed().log2()
        } else {
            self.pitch.clamp(-HIGHEST_PITCH, HIGHEST_PITCH)
        }
    }

    pub fn is_linked(&self) -> bool {
        self.is_linked
    }

    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed.clamp(SLOWEST, FASTEST);
    }

    pub fn set_pitch(&mut self, semitones: f32) {
        if self.is_linked {
            self.set_speed((semitones / SEMITONES).exp2());
        } else {
            self.pitch = semitones.clamp(-HIGHEST_PITCH, HIGHEST_PITCH);
        }
    }

    /// Lets the pitch follow the speed like on a tape, or leaves it where that took it.
    pub fn set_linked(&mut self, is_linked: bool) {
        self.pitch = self.pitch();
        self.is_linked = is_linked;
    }

    pub fn use_preset(&mut self, preset: Preset) {
        self.pitch = 0.0;
        self.is_linked |= preset != Preset::Normal;
        self.speed = preset.speed();
        self.room = preset.room(self.room);
    }

    pub fn preset(&self) -> Option<Preset> {
        Preset::ALL.into_iter().find(|preset| {
            self.speed() == preset.speed()
                && self.pitch() == SEMITONES * preset.speed().log2()
                && self.room == preset.room(self.room)
        })
    }

    pub fn is_heard(&self) -> bool {
        self.speed() != NORMAL_SPEED || self.pitch() != 0.0 || self.room.amount > 0.0
    }

    fn rates(&self) -> Rates {
        let speed = f64::from(self.speed());
        if self.is_linked {
            return Rates {
                pitch: speed,
                tempo: 1.0,
            };
        }
        let pitch = f64::from(self.pitch() / SEMITONES).exp2();
        let tempo = speed / pitch;
        Rates {
            pitch,
            tempo: if (tempo - 1.0).abs() < CLOSE_ENOUGH {
                1.0
            } else {
                tempo
            },
        }
    }
}

/// How fast the tape runs, which also moves the pitch, and how much time is squeezed after that, which does not.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Rates {
    pitch: f64,
    tempo: f64,
}

impl Rates {
    const NORMAL: Self = Self {
        pitch: 1.0,
        tempo: 1.0,
    };

    fn speed(self) -> f64 {
        self.pitch * self.tempo
    }
}

/// What the effects need to work, made only once something is changed.
pub struct Tools {
    pub stretching: Stretching,
    pub reverb: Reverb,
}

impl Tools {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            stretching: Stretching::new(sample_rate),
            reverb: Reverb::new(sample_rate),
        }
    }
}

#[cfg(test)]
mod tests {
    use rtrb::RingBuffer;

    use super::*;

    const RATE: usize = 48_000;
    const BLOCK: usize = 480;
    const LOUDNESS: f32 = 0.5;

    fn effects(speed: f32, pitch: f32, is_linked: bool) -> Effects {
        Effects {
            speed,
            pitch,
            is_linked,
            room: Room::default(),
        }
    }

    /// Plays four seconds of a tone, with other effects from each second of sound on.
    fn play_tone(changes: &[Effects]) -> Vec<f32> {
        let (mut tone, mut samples) = RingBuffer::new(4 * RATE * 2);
        for frame in 0..4 * RATE {
            let turn = frame as f32 / RATE as f32 * 440.0;
            let sample = (turn * std::f32::consts::TAU).sin() * LOUDNESS;
            tone.push_entire_slice(&[sample; 2]).unwrap();
        }
        let mut tape = Tape::new(RATE as u32);
        tape.use_stretching(Stretching::new(RATE as u32));
        let mut played = Vec::new();
        while tape.played_frames() < 4 * RATE as u64 {
            let current = (played.len() / RATE).min(changes.len() - 1);
            tape.set_effects(&changes[current]);
            let mut block = [[0.0; 2]; BLOCK];
            let supply = Supply {
                samples: &mut samples,
                is_complete: true,
            };
            let count = tape.play(supply, &mut block);
            played.extend(block[..count].iter().map(|[left, _]| *left));
        }
        played
    }

    fn frequency(sound: &[f32]) -> f32 {
        let rises = sound.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0);
        rises.count() as f32 / sound.len() as f32 * RATE as f32
    }

    fn power(sound: impl ExactSizeIterator<Item = f32>) -> f32 {
        let length = sound.len() as f32;
        sound.map(|sample| sample * sample).sum::<f32>() / length
    }

    #[test]
    fn speed_and_pitch_change_alone_or_together() {
        for (speed, pitch, is_linked, wanted) in [
            (0.8, 0.0, false, 440.0),
            (1.0, -12.0, false, 220.0),
            (0.5, 12.0, false, 880.0),
            (2.0, -12.0, false, 220.0),
            (0.8, 0.0, true, 352.0),
            (2.0, 0.0, true, 880.0),
        ] {
            let sound = play_tone(&[effects(speed, pitch, is_linked)]);
            let seconds = sound.len() as f32 / RATE as f32;
            assert!((seconds - 4.0 / speed).abs() < 0.05, "{speed}: {seconds} s");
            let heard = frequency(&sound[RATE / 4..sound.len() - RATE / 4]);
            assert!(
                (heard / wanted - 1.0).abs() < 0.01,
                "{heard} Hz, not {wanted}"
            );
        }
    }

    #[test]
    fn a_preset_is_recognised_until_something_changes() {
        for preset in Preset::ALL {
            let mut effects = effects(1.3, 5.0, false);
            effects.use_preset(preset);
            assert_eq!(effects.preset(), Some(preset));
            assert_eq!(effects.is_heard(), preset != Preset::Normal);
            effects.set_speed(0.7);
            assert_eq!(effects.preset(), None);
        }
    }

    #[test]
    fn effects_change_without_a_click_or_a_gap() {
        let plain = Effects::default();
        for other in [
            effects(0.8, 0.0, false),
            effects(0.8, 0.0, true),
            effects(1.0, 3.0, false),
        ] {
            let sound = play_tone(&[plain, other, plain]);
            let steps = sound.windows(2).map(|w| (w[1] - w[0]).abs());
            assert!(steps.fold(0.0, f32::max) < 0.04, "{other:?} clicks");
            let blocks = sound[..3 * RATE].chunks(2 * BLOCK);
            let quietest = blocks.map(|block| power(block.iter().copied()));
            assert!(quietest.fold(1.0, f32::min) > 0.06, "{other:?} has a gap");
        }
    }

    #[test]
    fn a_hit_stays_where_it_was_when_only_the_speed_changes() {
        let (mut song, mut samples) = RingBuffer::new(4 * RATE * 2);
        for frame in 0..4 * RATE {
            let sample = if frame == 2 * RATE { 1.0 } else { 0.0 };
            song.push_entire_slice(&[sample; 2]).unwrap();
        }
        let mut tape = Tape::new(RATE as u32);
        tape.use_stretching(Stretching::new(RATE as u32));
        tape.set_effects(&effects(0.8, 0.0, false));
        let mut loudest = (0.0, 0);
        while tape.played_frames() < 3 * RATE as u64 {
            let mut block = [[0.0; 2]; BLOCK];
            let start = tape.played_frames();
            let supply = Supply {
                samples: &mut samples,
                is_complete: true,
            };
            tape.play(supply, &mut block);
            for (index, [sample, _]) in block.iter().enumerate() {
                if sample.abs() > loudest.0 {
                    loudest = (sample.abs(), start + (index as f32 * 0.8) as u64);
                }
            }
        }
        let late = loudest.1.abs_diff(2 * RATE as u64) as f32 / RATE as f32;
        assert!(late < 0.005, "{late} s away");
    }

    #[test]
    fn nothing_gets_louder_than_the_output_can_play() {
        let mut limiter = Limiter::new(RATE as u32);
        let mut random = fastrand::Rng::with_seed(1);
        for has_effects in [true, true, false, false] {
            for _ in 0..RATE / BLOCK {
                let loudness = if has_effects { 4.0 } else { 1.0 };
                let mut block = [[0.0; 2]; BLOCK].map(|_| [(random.f32() - 0.5) * loudness; 2]);
                let (before, was_holding) = (block, limiter.is_holding());
                limiter.process(&mut block, has_effects);
                assert!(block.iter().all(|[left, _]| left.abs() <= 1.0));
                assert!(has_effects || was_holding || block == before);
            }
        }
        assert!(!limiter.is_holding());
    }

    #[test]
    fn a_room_is_as_loud_as_the_song_and_dies_away_in_time() {
        let mut reverb = Reverb::new(RATE as u32);
        reverb.set_room(Room {
            amount: 1.0,
            seconds: 2.0,
            ..Room::default()
        });
        let mut random = fastrand::Rng::with_seed(1);
        let mut second_of = |loudness: f32| {
            let mut second: Vec<[f32; 2]> =
                std::iter::repeat_with(|| [(); 2].map(|()| (random.f32() - 0.5) * loudness))
                    .take(RATE)
                    .collect();
            second.chunks_mut(BLOCK).for_each(|it| reverb.process(it));
            (
                power(second.iter().map(|[left, _]| *left)),
                reverb.is_ringing(),
            )
        };
        let played = [1.0; 4].map(&mut second_of)[3];
        assert!((0.3..1.2).contains(&(played.0 * 12.0)), "{played:?}");
        let ringing = [0.0; 4].map(&mut second_of);
        assert!(ringing[0].1 && ringing[1].0 < played.0 / 1_000.0);
        assert!(!ringing[3].1);
    }
}
