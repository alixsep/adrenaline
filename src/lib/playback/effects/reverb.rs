use std::array::from_fn;
use std::f32::consts::{FRAC_PI_2, TAU};

use serde::{Deserialize, Serialize};

use crate::playback::source::CHANNELS;

type Lines = [f32; LINES];

const LINES: usize = 8;
const CUT_STAGES: usize = 2;
const DIFFUSION_MILLISECONDS: [f32; 4] = [7.0, 15.0, 31.0, 62.0];
const SHORTEST_ECHO_MILLISECONDS: f32 = 60.0;
/// How loud the sound is that has not gone round the room yet.
const EARLY: f32 = 0.6;
const LARGEST_ROOM: f32 = 1.5;
const SMALLEST_ROOM: f32 = 0.3;
const SWAY_SECONDS: f32 = 0.000_25;
/// In hertz. Air and walls swallow what lies above it a little more with every echo.
const AIR: f32 = 3_545.0;
const WETTEST: f32 = 0.9;
const LOUDNESS: f32 = 0.7;
const GLIDE_SECONDS: f32 = 0.05;
const SILENCE: f32 = 0.000_5;
const SEED: u64 = 7;

pub const SHORTEST_SECONDS: f32 = 0.5;
pub const LONGEST_SECONDS: f32 = 12.0;
/// In hertz.
pub const LOWEST_FREQUENCY: f32 = 20.0;
pub const HIGHEST_FREQUENCY: f32 = 20_000.0;
/// The cuts stay an octave apart, so that something is always left to hear.
const NARROWEST: f32 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Room {
    pub amount: f32,
    /// Until the sound has died away.
    pub seconds: f32,
    pub size: f32,
    pub(super) low_cut: f32,
    pub(super) high_cut: f32,
}

impl Default for Room {
    fn default() -> Self {
        Self {
            amount: 0.0,
            seconds: 2.7,
            size: 0.5,
            low_cut: 250.0,
            high_cut: HIGHEST_FREQUENCY,
        }
    }
}

impl Room {
    pub fn low_cut(&self) -> f32 {
        self.low_cut
    }

    pub fn high_cut(&self) -> f32 {
        self.high_cut
    }

    /// Keeps everything below this frequency out of the room.
    pub fn set_low_cut(&mut self, frequency: f32) {
        self.low_cut = frequency
            .min(self.high_cut / NARROWEST)
            .max(LOWEST_FREQUENCY);
    }

    /// Keeps everything above this frequency out of the room.
    pub fn set_high_cut(&mut self, frequency: f32) {
        self.high_cut = frequency
            .max(self.low_cut * NARROWEST)
            .min(HIGHEST_FREQUENCY);
    }
}

/// A room that sound rings on in: diffusers smear it, then echoes of different lengths feed each other.
pub struct Reverb {
    sample_rate: f32,
    room: Room,
    wanted: Room,
    now: usize,
    diffusers: [Diffuser; DIFFUSION_MILLISECONDS.len()],
    echoes: Vec<Lines>,
    lengths: Lines,
    phase: f32,
    muffling: f32,
    muffled: Lines,
    bass: [[f32; CHANNELS]; CUT_STAGES],
    dull: [[f32; CHANNELS]; CUT_STAGES],
    is_used: bool,
    is_ringing: bool,
}

struct Diffuser {
    ring: Vec<Lines>,
    delays: [usize; LINES],
    signs: Lines,
}

/// What follows from the room and stays the same for a block.
struct Tuning {
    lengths: Lines,
    gains: Lines,
    low_cutting: f32,
    high_cutting: f32,
    dry: f32,
    wet: f32,
}

impl Reverb {
    pub fn new(sample_rate: u32) -> Self {
        let rate = sample_rate as f32;
        let mut random = fastrand::Rng::with_seed(SEED);
        let lengths = from_fn(|line| {
            let spread = (line as f32 / LINES as f32).exp2();
            SHORTEST_ECHO_MILLISECONDS / 1000.0 * rate * spread
        });
        let longest = 2.0 * SHORTEST_ECHO_MILLISECONDS / 1000.0 * LARGEST_ROOM * rate;
        Self {
            sample_rate: rate,
            room: Room::default(),
            wanted: Room::default(),
            now: 0,
            diffusers: DIFFUSION_MILLISECONDS
                .map(|milliseconds| Diffuser::new(milliseconds / 1000.0 * rate, &mut random)),
            echoes: ring(longest),
            lengths,
            phase: 0.0,
            muffling: step_for(AIR, rate),
            muffled: Lines::default(),
            bass: Default::default(),
            dull: Default::default(),
            is_used: false,
            is_ringing: false,
        }
    }

    pub fn set_room(&mut self, room: Room) {
        self.wanted = Room {
            amount: room.amount.clamp(0.0, 1.0),
            seconds: room.seconds.clamp(SHORTEST_SECONDS, LONGEST_SECONDS),
            size: room.size.clamp(0.0, 1.0),
            low_cut: room.low_cut.clamp(LOWEST_FREQUENCY, HIGHEST_FREQUENCY),
            high_cut: room.high_cut.clamp(LOWEST_FREQUENCY, HIGHEST_FREQUENCY),
        };
    }

    pub fn is_changing_sound(&self) -> bool {
        self.is_used
    }

    pub fn is_ringing(&self) -> bool {
        self.is_ringing
    }

    pub fn process(&mut self, block: &mut [[f32; CHANNELS]]) {
        if self.room.amount == 0.0 && self.wanted.amount == 0.0 {
            self.empty();
            return;
        }
        self.is_used = true;
        let before = self.tuning();
        self.glide(block.len() as f32 / self.sample_rate);
        let after = self.tuning();
        let mut loudest = 0.0f32;
        let length = block.len() as f32;
        for (index, frame) in block.iter_mut().enumerate() {
            let tuning = before.towards(&after, index as f32 / length);
            let [left, right] = self.ring_on(*frame, &tuning);
            loudest = loudest.max(left.abs()).max(right.abs());
            *frame = [
                frame[0] * tuning.dry + left * tuning.wet,
                frame[1] * tuning.dry + right * tuning.wet,
            ];
        }
        self.is_ringing = loudest * after.wet > SILENCE;
    }

    fn ring_on(&mut self, frame: [f32; CHANNELS], tuning: &Tuning) -> [f32; CHANNELS] {
        let kept = self.between_cuts(frame, tuning);
        let mut sound: Lines = from_fn(|line| kept[line % CHANNELS]);
        for diffuser in &mut self.diffusers {
            sound = diffuser.process(self.now, sound);
        }
        let sway = SWAY_SECONDS * self.sample_rate;
        self.phase = (self.phase + 0.4 / self.sample_rate).fract();
        let phase = self.phase;
        let echoes: Lines = from_fn(|line| {
            let turn = (phase + line as f32 / LINES as f32).fract();
            let delay = tuning.lengths[line] + sway * triangle(turn);
            self.echo(line, delay)
        });
        let mut kept = Lines::default();
        for line in 0..LINES {
            self.muffled[line] += self.muffling * (echoes[line] - self.muffled[line]);
            kept[line] = self.muffled[line] * tuning.gains[line];
        }
        let shared = kept.iter().sum::<f32>() * 2.0 / LINES as f32;
        let mask = self.echoes.len() - 1;
        self.echoes[self.now & mask] = from_fn(|line| sound[line] + kept[line] - shared);
        self.now = self.now.wrapping_add(1);
        from_fn(|side| {
            let lines = (side..LINES).step_by(CHANNELS);
            lines.map(|line| EARLY * sound[line] + echoes[line]).sum()
        })
    }

    fn between_cuts(&mut self, mut frame: [f32; CHANNELS], tuning: &Tuning) -> [f32; CHANNELS] {
        for (bass, dull) in self.bass.iter_mut().zip(&mut self.dull) {
            for ((sample, low), smooth) in frame.iter_mut().zip(bass).zip(dull) {
                *low += tuning.low_cutting * (*sample - *low);
                *sample -= *low;
                *smooth += tuning.high_cutting * (*sample - *smooth);
                *sample = *smooth;
            }
        }
        frame
    }

    fn echo(&self, line: usize, delay: f32) -> f32 {
        let mask = self.echoes.len() - 1;
        let whole = delay as usize;
        let near = self.echoes[self.now.wrapping_sub(whole) & mask][line];
        let far = self.echoes[self.now.wrapping_sub(whole + 1) & mask][line];
        near + (far - near) * (delay - whole as f32)
    }

    fn tuning(&self) -> Tuning {
        let Room {
            amount,
            seconds,
            size,
            low_cut,
            high_cut,
        } = self.room;
        let scale = SMALLEST_ROOM + (LARGEST_ROOM - SMALLEST_ROOM) * size;
        let lengths = self.lengths.map(|length| length * scale);
        let gains = lengths.map(|length| 0.001f32.powf(length / (seconds * self.sample_rate)));
        let ringing = gains.map(|gain| 1.0 / (1.0 - gain * gain));
        let power = EARLY * EARLY + ringing.iter().sum::<f32>() / LINES as f32;
        let angle = amount * WETTEST * FRAC_PI_2;
        Tuning {
            lengths,
            gains,
            low_cutting: step_for(low_cut, self.sample_rate),
            high_cutting: match high_cut {
                HIGHEST_FREQUENCY.. => 1.0,
                _ => step_for(high_cut, self.sample_rate),
            },
            dry: angle.cos(),
            wet: angle.sin() / power.sqrt() * LOUDNESS,
        }
    }

    fn glide(&mut self, seconds: f32) {
        let step = 1.0 - (-seconds / GLIDE_SECONDS).exp();
        let approach = |from: f32, to: f32| {
            if (to - from).abs() < 0.001 * to.max(1.0) {
                to
            } else {
                from + (to - from) * step
            }
        };
        self.room = Room {
            amount: approach(self.room.amount, self.wanted.amount),
            seconds: approach(self.room.seconds, self.wanted.seconds),
            size: approach(self.room.size, self.wanted.size),
            low_cut: approach(self.room.low_cut, self.wanted.low_cut),
            high_cut: approach(self.room.high_cut, self.wanted.high_cut),
        };
    }

    fn empty(&mut self) {
        self.is_ringing = false;
        if !std::mem::take(&mut self.is_used) {
            return;
        }
        self.echoes.fill(Lines::default());
        for diffuser in &mut self.diffusers {
            diffuser.ring.fill(Lines::default());
        }
        self.muffled = Lines::default();
        self.bass = Default::default();
        self.dull = Default::default();
    }
}

impl Tuning {
    fn towards(&self, other: &Self, progress: f32) -> Self {
        let between = |from: f32, to: f32| from + (to - from) * progress;
        Self {
            lengths: from_fn(|line| between(self.lengths[line], other.lengths[line])),
            gains: from_fn(|line| between(self.gains[line], other.gains[line])),
            low_cutting: between(self.low_cutting, other.low_cutting),
            high_cutting: between(self.high_cutting, other.high_cutting),
            dry: between(self.dry, other.dry),
            wet: between(self.wet, other.wet),
        }
    }
}

impl Diffuser {
    fn new(longest: f32, random: &mut fastrand::Rng) -> Self {
        Self {
            ring: ring(longest),
            delays: from_fn(|line| {
                let place = (line as f32 + random.f32()) / LINES as f32;
                (place * longest) as usize + 1
            }),
            signs: from_fn(|_| if random.bool() { 1.0 } else { -1.0 }),
        }
    }

    fn process(&mut self, now: usize, sound: Lines) -> Lines {
        let mask = self.ring.len() - 1;
        self.ring[now & mask] = sound;
        blend(from_fn(|line| {
            self.ring[now.wrapping_sub(self.delays[line]) & mask][line] * self.signs[line]
        }))
    }
}

/// How far a filter follows the sound with every sample.
fn step_for(frequency: f32, sample_rate: f32) -> f32 {
    1.0 - (-TAU * frequency / sample_rate).exp()
}

fn ring(longest: f32) -> Vec<Lines> {
    vec![Lines::default(); (longest as usize + 64).next_power_of_two()]
}

fn triangle(turn: f32) -> f32 {
    1.0 - (2.0 * turn - 1.0).abs()
}

/// Spreads every line over all of them without changing how loud they are together.
fn blend(mut lines: Lines) -> Lines {
    let mut distance = LINES / 2;
    while distance > 0 {
        for start in (0..LINES).step_by(2 * distance) {
            for line in start..start + distance {
                let (one, other) = (lines[line], lines[line + distance]);
                lines[line] = one + other;
                lines[line + distance] = one - other;
            }
        }
        distance /= 2;
    }
    lines.map(|sample| sample / (LINES as f32).sqrt())
}
