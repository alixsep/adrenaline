use std::f64::consts::TAU;

use super::{Band, Curve, Shape};
use crate::playback::loudness::decibels_to_ratio;

const INAUDIBLE_DB: f32 = 0.01;

#[derive(Debug, Clone, Copy)]
pub struct Filter {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

#[derive(Debug, Clone, Copy, Default)]
struct Memory {
    z1: f64,
    z2: f64,
}

impl Filter {
    pub fn design(band: &Band, sample_rate: u32) -> Option<Self> {
        let sample_rate = f64::from(sample_rate);
        let frequency = f64::from(band.frequency);
        if band.gain_db.abs() < INAUDIBLE_DB || frequency >= sample_rate / 2.0 {
            return None;
        }
        let amplitude = 10f64.powf(f64::from(band.gain_db) / 40.0);
        let (sin, cos) = (TAU * frequency / sample_rate).sin_cos();
        let q = f64::from(band.q);
        Some(match band.shape {
            Shape::Bell => Self::bell(amplitude, sin, cos, q),
            Shape::LowShelf => Self::low_shelf(amplitude, sin, cos, q),
            Shape::HighShelf => {
                let mirrored = Self::low_shelf(amplitude, sin, -cos, q);
                Self {
                    b1: -mirrored.b1,
                    a1: -mirrored.a1,
                    ..mirrored
                }
            }
        })
    }

    fn bell(amplitude: f64, sin: f64, cos: f64, q: f64) -> Self {
        let alpha = sin / (2.0 * q);
        let a0 = 1.0 + alpha / amplitude;
        Self {
            b0: (1.0 + alpha * amplitude) / a0,
            b1: -2.0 * cos / a0,
            b2: (1.0 - alpha * amplitude) / a0,
            a1: -2.0 * cos / a0,
            a2: (1.0 - alpha / amplitude) / a0,
        }
    }

    fn low_shelf(amplitude: f64, sin: f64, cos: f64, q: f64) -> Self {
        let (above, below) = (amplitude + 1.0, amplitude - 1.0);
        let slope = amplitude.sqrt() * sin / q;
        let a0 = above + below * cos + slope;
        Self {
            b0: amplitude * (above - below * cos + slope) / a0,
            b1: 2.0 * amplitude * (below - above * cos) / a0,
            b2: amplitude * (above - below * cos - slope) / a0,
            a1: -2.0 * (below + above * cos) / a0,
            a2: (above + below * cos - slope) / a0,
        }
    }

    pub fn gain_db_at(&self, frequency: f32, sample_rate: u32) -> f32 {
        let (sin, cos) = (TAU * f64::from(frequency) / f64::from(sample_rate)).sin_cos();
        let (sin2, cos2) = (2.0 * sin * cos, 2.0 * cos * cos - 1.0);
        let power = |c0: f64, c1: f64, c2: f64| {
            (c0 + c1 * cos + c2 * cos2).powi(2) + (c1 * sin + c2 * sin2).powi(2)
        };
        let ratio = power(self.b0, self.b1, self.b2) / power(1.0, self.a1, self.a2);
        (10.0 * ratio.log10()) as f32
    }
}

impl Memory {
    fn process(&mut self, filter: &Filter, input: f64) -> f64 {
        let output = filter.b0 * input + self.z1;
        self.z1 = filter.b1 * input - filter.a1 * output + self.z2;
        self.z2 = filter.b2 * input - filter.a2 * output;
        output
    }
}

pub struct Equalizer {
    channels: usize,
    preamp: f32,
    stages: Vec<Stage>,
}

struct Stage {
    filter: Option<Filter>,
    memory: Vec<Memory>,
}

impl Equalizer {
    pub fn new(curve: Option<&Curve>, sample_rate: u32, channels: usize) -> Self {
        let bands = curve.map_or(&[][..], |curve| &curve.bands);
        let stage = |band| Stage {
            filter: Filter::design(band, sample_rate),
            memory: vec![Memory::default(); channels],
        };
        Self {
            channels,
            preamp: curve.map_or(1.0, |curve| decibels_to_ratio(curve.preamp_db)),
            stages: bands.iter().map(stage).collect(),
        }
    }

    pub fn continue_from(&mut self, previous: &Self) {
        for (stage, before) in self.stages.iter_mut().zip(&previous.stages) {
            stage.memory.copy_from_slice(&before.memory);
        }
    }

    pub fn process(&mut self, interleaved: &mut [f32]) {
        for sample in interleaved.iter_mut() {
            *sample *= self.preamp;
        }
        for Stage { filter, memory } in &mut self.stages {
            let Some(filter) = filter else { continue };
            for frame in interleaved.chunks_exact_mut(self.channels) {
                for (sample, memory) in frame.iter_mut().zip(memory.iter_mut()) {
                    *sample = memory.process(filter, f64::from(*sample)) as f32;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_RATE: u32 = 48_000;

    fn measured_gain_db(curve: &Curve, frequency: f32) -> f32 {
        let mut equalizer = Equalizer::new(Some(curve), SAMPLE_RATE, 1);
        let input: Vec<f32> = (0..SAMPLE_RATE)
            .map(|n| {
                let turns = f64::from(frequency) * f64::from(n) / f64::from(SAMPLE_RATE);
                (TAU * turns.fract()).sin() as f32
            })
            .collect();
        let mut output = input.clone();
        equalizer.process(&mut output);
        let energy = |samples: &[f32]| samples[24_000..].iter().map(|s| s * s).sum::<f32>();
        10.0 * (energy(&output) / energy(&input)).log10()
    }

    #[test]
    fn the_drawn_response_is_what_the_filters_do_to_sound() {
        let band = |shape, frequency, gain_db, q| Band {
            shape,
            frequency,
            gain_db,
            q,
        };
        let curve = Curve {
            preamp_db: 0.0,
            bands: vec![
                band(Shape::LowShelf, 105.0, 6.0, 0.7),
                band(Shape::Bell, 1_000.0, -8.0, 4.0),
                band(Shape::HighShelf, 9_000.0, 5.0, 0.7),
            ],
        };
        let frequencies = [25.0, 105.0, 400.0, 1_000.0, 3_000.0, 9_000.0, 18_000.0];
        for (frequency, drawn) in frequencies.into_iter().zip(curve.response(frequencies)) {
            let heard = measured_gain_db(&curve, frequency);
            assert!(
                (heard - drawn).abs() < 0.1,
                "{frequency} Hz: {heard} {drawn}"
            );
        }
        assert!((curve.response([1_000.0])[0] + 8.0).abs() < 0.3);
        assert!((curve.response([20.0])[0] - 6.0).abs() < 0.3);
        assert!(curve.without_clipping().preamp_db <= -6.0);
    }
}
