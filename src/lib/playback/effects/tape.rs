use std::f64::consts::PI;

use rtrb::Consumer;
use rubberband::{Options, Stretcher};

use super::{CLOSE_ENOUGH, Effects, Frame, Rates};
use crate::playback::source::CHANNELS;

const BLOCK: usize = 512;
const LONGEST_FEED: usize = 1024;
const SHORTEST_FEED: usize = 64;
const LONGEST_STRETCH: f64 = 4.0;
const BLOCKS_TO_CATCH_UP: usize = 4;
const GLIDE: f64 = 0.35;
const MEMORY_SECONDS: f64 = 0.5;
const CROSSINGS: usize = 16;
const STEPS_PER_CROSSING: usize = 256;
const CUTOFF: f64 = 0.95;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    Straight,
    Repitched,
    Stretched,
}

impl Way {
    fn of(rates: Rates) -> Self {
        if rates.tempo != 1.0 {
            Self::Stretched
        } else if rates.pitch != 1.0 {
            Self::Repitched
        } else {
            Self::Straight
        }
    }
}

/// Plays songs at any speed and pitch. Positions count frames of the songs, not of the sound that comes out.
pub struct Tape {
    /// The stretch of sound around the playhead. Silence follows the last song.
    frames: Vec<Frame>,
    first: u64,
    received: u64,
    skipped_to: u64,
    playhead: f64,
    memory: usize,
    way: Option<Way>,
    rates: Rates,
    wanted: Rates,
    kernel: Vec<f32>,
    stretching: Option<Stretching>,
    leaving: Vec<Frame>,
}

/// Changes how long sound lasts without changing how high it is.
pub struct Stretching {
    stretcher: Stretcher,
    /// Where in the songs it reads, and where what it gives next belongs.
    fed: f64,
    given: f64,
    /// What it gives before the sound that belongs to its start.
    unwanted: usize,
    is_warming_up: bool,
    input: Vec<Frame>,
    planes: [Vec<f32>; CHANNELS],
    stretched: [Vec<f32>; CHANNELS],
}

/// Where the sound comes from.
pub struct Supply<'a> {
    pub samples: &'a mut Consumer<f32>,
    pub is_complete: bool,
}

impl Tape {
    pub fn new(sample_rate: u32) -> Self {
        let memory = (f64::from(sample_rate) * MEMORY_SECONDS) as usize;
        Self {
            frames: Vec::with_capacity(4 * memory),
            first: 0,
            received: 0,
            skipped_to: 0,
            playhead: 0.0,
            memory,
            way: None,
            rates: Rates::NORMAL,
            wanted: Rates::NORMAL,
            kernel: windowed_sinc(),
            stretching: None,
            leaving: vec![Frame::default(); BLOCK],
        }
    }

    pub fn set_effects(&mut self, effects: &Effects) {
        self.wanted = effects.rates();
    }

    pub fn use_stretching(&mut self, stretching: Stretching) {
        self.stretching = Some(stretching);
    }

    pub fn is_changing_sound(&self) -> bool {
        self.rates != Rates::NORMAL
    }

    pub fn speed(&self) -> f64 {
        self.rates.speed()
    }

    /// Runs on through the silence after the last song.
    pub fn played_frames(&self) -> u64 {
        self.playhead as u64
    }

    pub fn received_frames(&self) -> u64 {
        self.received
    }

    /// Forgets everything before a frame that is still to come.
    pub fn skip_to(&mut self, frame: u64, samples: &mut Consumer<f32>) {
        if frame <= self.skipped_to {
            return;
        }
        self.skipped_to = frame;
        let missing =
            (frame.saturating_sub(self.received) as usize * CHANNELS).min(samples.slots());
        if let Ok(chunk) = samples.read_chunk(missing) {
            chunk.commit_all();
        }
        self.received += (missing / CHANNELS) as u64;
        self.frames.clear();
        self.first = self.received;
        self.playhead = self.received as f64;
        self.way = None;
        self.stop_warming_up_unless(false);
    }

    /// Fills the start of the output and tells how many frames that were.
    pub fn play(&mut self, mut supply: Supply, output: &mut [Frame]) -> usize {
        let mut written = 0;
        for block in output.chunks_mut(BLOCK) {
            let count = self.play_block(&mut supply, block);
            written += count;
            if count < block.len() {
                break;
            }
        }
        written
    }

    fn play_block(&mut self, supply: &mut Supply, output: &mut [Frame]) -> usize {
        self.glide();
        let next = Way::of(self.rates);
        self.stop_warming_up_unless(next == Way::Stretched && self.way != Some(next));
        let Some(current) = self.way else {
            if !self.begin(next, supply) {
                return 0;
            }
            self.way = Some(next);
            return self.render(next, supply, output);
        };
        let start = self.playhead;
        if next == current || !self.begin(next, supply) {
            return self.render(current, supply, output);
        }
        let mut leaving = std::mem::take(&mut self.leaving);
        let old = &mut leaving[..output.len()];
        let leaves = self.render(current, supply, old);
        self.playhead = start;
        let written = self.render(next, supply, output);
        self.way = Some(next);
        let length = output.len() as f32;
        for (index, (new, old)) in output[..written].iter_mut().zip(&old[..leaves]).enumerate() {
            let progress = index as f32 / length;
            *new = std::array::from_fn(|side| old[side] + (new[side] - old[side]) * progress);
        }
        self.leaving = leaving;
        written
    }

    fn stop_warming_up_unless(&mut self, is_needed: bool) {
        if let Some(stretching) = &mut self.stretching {
            stretching.is_warming_up &= is_needed;
        }
    }

    fn glide(&mut self) {
        if self.way.is_none() {
            self.rates = self.wanted;
            return;
        }
        let approach = |from: f64, to: f64| {
            if (to - from).abs() < CLOSE_ENOUGH {
                to
            } else {
                from + (to - from) * GLIDE
            }
        };
        self.rates = Rates {
            pitch: approach(self.rates.pitch, self.wanted.pitch),
            tempo: approach(self.rates.tempo, self.wanted.tempo),
        };
    }

    fn begin(&mut self, way: Way, supply: &mut Supply) -> bool {
        match way {
            Way::Straight => self.load(self.playhead.round() as u64 + 1, supply),
            Way::Repitched => {
                let end = self.playhead + BLOCK as f64 * self.rates.pitch;
                self.load(self.last_needed(end), supply)
            }
            Way::Stretched => self.begin_stretching(supply),
        }
    }

    fn render(&mut self, way: Way, supply: &mut Supply, output: &mut [Frame]) -> usize {
        match way {
            Way::Straight => {
                let start = self.playhead.round() as u64;
                self.load(start + output.len() as u64, supply);
                let count = (self.received.saturating_sub(start) as usize).min(output.len());
                let from = (start - self.first) as usize;
                output[..count].copy_from_slice(&self.frames[from..from + count]);
                self.playhead = (start + count as u64) as f64;
                count
            }
            Way::Repitched => {
                let end = self.playhead + output.len() as f64 * self.rates.pitch;
                if !self.load(self.last_needed(end), supply) {
                    return 0;
                }
                self.playhead = self.resample(self.playhead, output);
                output.len()
            }
            Way::Stretched => self.stretch(supply, output),
        }
    }

    fn last_needed(&self, end: f64) -> u64 {
        (end + CROSSINGS as f64 * self.rates.pitch.max(1.0)).ceil() as u64 + 1
    }

    /// Makes sure everything before a frame is known, if it has arrived. After the last song comes silence.
    fn load(&mut self, end: u64, supply: &mut Supply) -> bool {
        self.forget_the_past();
        let known = self.first + self.frames.len() as u64;
        let missing = end.saturating_sub(known) as usize;
        let count = missing.min(supply.samples.slots() / CHANNELS);
        if let Ok(chunk) = supply.samples.read_chunk(count * CHANNELS) {
            let (start, rest) = chunk.as_slices();
            self.frames.extend_from_slice(start.as_chunks().0);
            self.frames.extend_from_slice(rest.as_chunks().0);
            chunk.commit_all();
            self.received += count as u64;
        }
        let is_known = count == missing || supply.is_complete;
        if supply.is_complete {
            let length = self.frames.len() + missing - count;
            self.frames.resize(length, Frame::default());
        }
        is_known
    }

    fn forget_the_past(&mut self) {
        let behind = (self.playhead as u64).saturating_sub(self.first) as usize;
        if behind > 2 * self.memory {
            self.frames.drain(..behind - self.memory);
            self.first += (behind - self.memory) as u64;
        }
    }

    fn resample(&self, start: f64, output: &mut [Frame]) -> f64 {
        let rate = self.rates.pitch;
        for (index, frame) in output.iter_mut().enumerate() {
            *frame = self.frame_at(start + index as f64 * rate, rate.max(1.0));
        }
        start + output.len() as f64 * rate
    }

    /// The sound between frames. Widening the kernel leaves out what would be too high to play.
    fn frame_at(&self, position: f64, widening: f64) -> Frame {
        let place = position - self.first as f64;
        if widening == 1.0 && place.fract() == 0.0 {
            let known = usize::try_from(place as i64).ok();
            return known
                .and_then(|place| self.frames.get(place))
                .copied()
                .unwrap_or_default();
        }
        let reach = CROSSINGS as f64 * widening;
        let from = (place - reach).ceil().max(0.0) as usize;
        let to = ((place + reach).floor().max(-1.0) as i64 + 1) as usize;
        let to = to.min(self.frames.len());
        let step = (STEPS_PER_CROSSING as f64 / widening) as f32;
        let mut sum = Frame::default();
        for (index, frame) in self.frames[from.min(to)..to].iter().enumerate() {
            let distance = (((from + index) as f64 - place) as f32).abs() * step;
            let nearest = distance as usize;
            let [low, high] = [self.kernel[nearest], self.kernel[nearest + 1]];
            let weight = low + (high - low) * (distance - nearest as f32);
            sum[0] += frame[0] * weight;
            sum[1] += frame[1] * weight;
        }
        sum.map(|sample| sample / widening as f32)
    }

    /// Hands over once the stretcher has caught up with the playhead. That takes a few blocks while something else plays,
    /// so that no single one of them comes too late.
    fn begin_stretching(&mut self, supply: &mut Supply) -> bool {
        let Some(mut stretching) = self.stretching.take() else {
            return false;
        };
        if !std::mem::replace(&mut stretching.is_warming_up, true) {
            stretching.start_at(self.playhead, self.rates);
        }
        let mut spare = if self.way.is_none() {
            usize::MAX
        } else {
            BLOCKS_TO_CATCH_UP
        };
        let has_caught_up = loop {
            let behind = (self.playhead - stretching.given) / self.rates.speed();
            let missing = stretching.unwanted + behind.max(0.0) as usize;
            if missing == 0 {
                break true;
            }
            let count = missing.min(BLOCK);
            if spare == 0 || !self.pull(&mut stretching, count, supply) {
                break false;
            }
            spare -= 1;
        };
        self.stretching = Some(stretching);
        has_caught_up
    }

    fn stretch(&mut self, supply: &mut Supply, output: &mut [Frame]) -> usize {
        let Some(mut stretching) = self.stretching.take() else {
            return 0;
        };
        let is_ready = self.pull(&mut stretching, output.len(), supply);
        if is_ready {
            let [left, right] = &stretching.stretched;
            for (frame, (left, right)) in output.iter_mut().zip(left.iter().zip(right)) {
                *frame = [*left, *right];
            }
            self.playhead = stretching.given;
        }
        self.stretching = Some(stretching);
        if is_ready { output.len() } else { 0 }
    }

    /// Feeds the stretcher until it can give that many frames, unless the songs have not arrived that far.
    fn pull(&mut self, stretching: &mut Stretching, wanted: usize, supply: &mut Supply) -> bool {
        stretching.stretcher.set_time_ratio(1.0 / self.rates.tempo);
        while (stretching.stretcher.available().unwrap_or(0) as usize) < wanted {
            let required = stretching.stretcher.samples_required() as usize;
            let count = required.clamp(SHORTEST_FEED, LONGEST_FEED);
            let end = stretching.fed + count as f64 * self.rates.pitch;
            if !self.load(self.last_needed(end), supply) {
                return false;
            }
            stretching.fed = self.resample(stretching.fed, &mut stretching.input[..count]);
            stretching.split(count);
            let [left, right] = &stretching.planes;
            let planes = [&left[..count], &right[..count]];
            stretching.stretcher.process(&planes, false);
        }
        stretching.give(wanted, self.rates.speed());
        true
    }
}

impl Stretching {
    pub fn new(sample_rate: u32) -> Self {
        let options =
            Options::PROCESS_REALTIME | Options::ENGINE_FINER | Options::CHANNELS_TOGETHER;
        let mut stretcher = Stretcher::new(sample_rate, CHANNELS as u32, options, 1.0, 1.0);
        stretcher.set_max_process_size(LONGEST_FEED as u32);
        stretcher.set_time_ratio(LONGEST_STRETCH);
        Self {
            stretcher,
            fed: 0.0,
            given: 0.0,
            unwanted: 0,
            is_warming_up: false,
            input: vec![Frame::default(); LONGEST_FEED],
            planes: std::array::from_fn(|_| vec![0.0; LONGEST_FEED]),
            stretched: std::array::from_fn(|_| vec![0.0; BLOCK]),
        }
    }

    /// Reads from a little earlier, which spares the first sound a fade.
    fn start_at(&mut self, position: f64, rates: Rates) {
        self.stretcher.reset();
        self.stretcher.set_time_ratio(1.0 / rates.tempo);
        let run_up = f64::from(self.stretcher.preferred_start_pad());
        self.fed = position - run_up * rates.pitch;
        self.given = position;
        self.unwanted = self.stretcher.start_delay() as usize;
    }

    fn give(&mut self, count: usize, speed: f64) {
        let [left, right] = &mut self.stretched;
        let mut planes = [&mut left[..count], &mut right[..count]];
        self.stretcher.retrieve(&mut planes);
        let unwanted = self.unwanted.min(count);
        self.unwanted -= unwanted;
        self.given += (count - unwanted) as f64 * speed;
    }

    fn split(&mut self, count: usize) {
        let [left, right] = &mut self.planes;
        for (frame, (left, right)) in self.input[..count].iter().zip(left.iter_mut().zip(right)) {
            [*left, *right] = *frame;
        }
    }
}

/// One side of the curve that joins samples into sound, fading out towards its end.
fn windowed_sinc() -> Vec<f32> {
    let weight = |step: usize| {
        let distance = step as f64 / STEPS_PER_CROSSING as f64;
        let wave = if step == 0 {
            1.0
        } else {
            (PI * CUTOFF * distance).sin() / (PI * CUTOFF * distance)
        };
        let window = (PI / 2.0 * distance / CROSSINGS as f64)
            .cos()
            .max(0.0)
            .powi(2);
        (CUTOFF * wave * window) as f32
    };
    (0..CROSSINGS * STEPS_PER_CROSSING + 2)
        .map(weight)
        .collect()
}
