use std::path::Path;
use std::time::Duration;

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Indexing, Resampler};

use super::decoder::{DecodeError, Decoder, SignalSpec};

pub const CHANNELS: usize = 2;
const RESAMPLER_CHUNK: usize = 1024;

pub struct Source {
    decoder: Decoder,
    output_rate: u32,
    converter: Option<RateConverter>,
    decoded: Vec<f32>,
    exhausted: bool,
}

impl Source {
    pub fn open(path: &Path, output_rate: u32, position: Duration) -> Result<Self, DecodeError> {
        let mut decoder = Decoder::open(path)?;
        let has_sound = position.is_zero() || decoder.seek(position)?;
        Ok(Self {
            decoder,
            output_rate,
            converter: None,
            decoded: Vec::new(),
            exhausted: !has_sound,
        })
    }

    pub fn read(&mut self, stereo: &mut Vec<f32>) -> Result<bool, DecodeError> {
        if self.exhausted {
            return Ok(false);
        }
        let Some(spec) = self.decoder.decode_next(&mut self.decoded)? else {
            self.exhausted = true;
            if let Some(converter) = &mut self.converter {
                converter.finish(stereo);
            }
            return Ok(true);
        };
        self.append(spec, stereo);
        Ok(true)
    }

    fn append(&mut self, spec: SignalSpec, stereo: &mut Vec<f32>) {
        if spec.sample_rate == self.output_rate {
            mix_to_stereo(&self.decoded, spec.channels, stereo);
            return;
        }
        if self
            .converter
            .as_ref()
            .is_none_or(|converter| converter.input_rate != spec.sample_rate)
        {
            if let Some(mut previous) = self.converter.take() {
                previous.finish(stereo);
            }
            self.converter = RateConverter::new(spec.sample_rate, self.output_rate);
        }
        if let Some(converter) = &mut self.converter {
            mix_to_stereo(&self.decoded, spec.channels, &mut converter.pending);
            converter.drain_full_chunks(stereo);
        }
    }
}

struct RateConverter {
    input_rate: u32,
    resampler: Fft<f32>,
    pending: Vec<f32>,
    delay_frames: usize,
    received_frames: usize,
    produced_frames: usize,
}

impl RateConverter {
    fn new(input_rate: u32, output_rate: u32) -> Option<Self> {
        let resampler = Fft::new(
            input_rate as usize,
            output_rate as usize,
            RESAMPLER_CHUNK,
            CHANNELS,
            FixedSync::Input,
        )
        .ok()?;
        Some(Self {
            input_rate,
            delay_frames: resampler.output_delay(),
            resampler,
            pending: Vec::new(),
            received_frames: 0,
            produced_frames: 0,
        })
    }

    fn drain_full_chunks(&mut self, output: &mut Vec<f32>) {
        let mut consumed = 0;
        while self.pending.len() / CHANNELS - consumed >= self.resampler.input_frames_next() {
            let needed = self.resampler.input_frames_next();
            self.convert(consumed, needed, output);
            consumed += needed;
        }
        self.pending.drain(..consumed * CHANNELS);
    }

    fn finish(&mut self, output: &mut Vec<f32>) {
        let remaining = self.pending.len() / CHANNELS;
        let total_input = self.received_frames + remaining;
        let expected = (total_input as f64 * self.resampler.resample_ratio()).round() as usize;
        self.convert(0, remaining, output);
        self.pending.clear();
        while self.produced_frames < expected {
            self.convert(0, 0, output);
        }
        let surplus = self.produced_frames - expected;
        output.truncate(output.len().saturating_sub(surplus * CHANNELS));
        self.produced_frames = expected;
    }

    fn convert(&mut self, offset: usize, frames: usize, output: &mut Vec<f32>) {
        let available = self.pending.len() / CHANNELS;
        let capacity = self.resampler.output_frames_next();
        let start = output.len();
        output.resize(start + capacity * CHANNELS, 0.0);
        let indexing = Indexing {
            input_offset: offset,
            output_offset: 0,
            partial_len: Some(frames),
            active_channels_mask: None,
        };
        let written = match (
            InterleavedSlice::new(&self.pending, CHANNELS, available),
            InterleavedSlice::new_mut(&mut output[start..], CHANNELS, capacity),
        ) {
            (Ok(input), Ok(mut target)) => self
                .resampler
                .process_into_buffer(&input, &mut target, Some(&indexing))
                .map_or(0, |(_, written)| written),
            _ => 0,
        };
        output.truncate(start + written * CHANNELS);
        let skipped = self.delay_frames.min(written);
        output.drain(start..start + skipped * CHANNELS);
        self.delay_frames -= skipped;
        self.received_frames += frames;
        self.produced_frames += written - skipped;
    }
}

fn mix_to_stereo(interleaved: &[f32], channels: usize, stereo: &mut Vec<f32>) {
    match channels {
        0 => {}
        1 => stereo.extend(interleaved.iter().flat_map(|&sample| [sample, sample])),
        2 => stereo.extend_from_slice(interleaved),
        _ => stereo.extend(
            interleaved
                .chunks_exact(channels)
                .flat_map(downmix_surround),
        ),
    }
}

fn downmix_surround(frame: &[f32]) -> [f32; CHANNELS] {
    const SIDE_LEVEL: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let center = frame[2] * SIDE_LEVEL;
    let surround = |index: usize| frame.get(index).copied().unwrap_or_default() * SIDE_LEVEL;
    let scale = 1.0 / (1.0 + 2.0 * SIDE_LEVEL);
    [
        (frame[0] + center + surround(4)) * scale,
        (frame[1] + center + surround(5)) * scale,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampling_keeps_the_exact_length_so_tracks_join_without_gaps() {
        let mut converter = RateConverter::new(44_100, 48_000).unwrap();
        let mut output = Vec::new();
        for _ in 0..100 {
            converter
                .pending
                .extend(std::iter::repeat_n(0.5, 441 * CHANNELS));
            converter.drain_full_chunks(&mut output);
        }
        converter.finish(&mut output);
        assert_eq!(output.len(), 48_000 * CHANNELS);
        assert!((output[48_000] - 0.5).abs() < 0.001);
        assert!(output[..20].iter().any(|sample| sample.abs() > 0.1));
    }

    #[test]
    fn every_channel_layout_becomes_stereo() {
        let mut stereo = Vec::new();
        mix_to_stereo(&[0.5, -0.5], 1, &mut stereo);
        mix_to_stereo(&[1.0; 6], 6, &mut stereo);
        assert_eq!(stereo[..4], [0.5, 0.5, -0.5, -0.5]);
        assert!(stereo[4..].iter().all(|&sample| sample <= 1.0));
        assert_eq!(stereo.len(), 6);
    }
}
