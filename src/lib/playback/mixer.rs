use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::source::{CHANNELS, Source};

const BLOCK_SAMPLES: usize = 2048 * CHANNELS;

#[derive(Debug, Clone, PartialEq)]
pub struct Playable {
    pub path: PathBuf,
    pub gain: f32,
    pub duration: Duration,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub path: PathBuf,
    pub reason: String,
}

struct Deck {
    track: Playable,
    source: Source,
    samples: Vec<f32>,
    mixed_frames: u64,
    ended: bool,
}

impl Deck {
    fn open(track: Playable, sample_rate: u32, position: Duration) -> Result<Self, Failure> {
        match Source::open(&track.path, sample_rate, position) {
            Ok(source) => Ok(Self {
                source,
                samples: Vec::new(),
                mixed_frames: frames_in(position, sample_rate),
                ended: false,
                track,
            }),
            Err(error) => Err(Failure {
                path: track.path,
                reason: error.to_string(),
            }),
        }
    }

    fn fill(&mut self, wanted_samples: usize) {
        while !self.ended && self.samples.len() < wanted_samples {
            let has_more = self.source.read(&mut self.samples);
            self.ended = !has_more.unwrap_or_else(|error| {
                eprintln!("{} ends early: {error}", self.track.path.display());
                false
            });
        }
    }

    fn take(&mut self, wanted_samples: usize) -> Vec<f32> {
        self.fill(wanted_samples);
        let count = wanted_samples.min(self.samples.len());
        self.mixed_frames += (count / CHANNELS) as u64;
        self.samples
            .drain(..count)
            .map(|sample| sample * self.track.gain)
            .collect()
    }

    fn is_drained(&self) -> bool {
        self.ended && self.samples.is_empty()
    }
}

/// Where a song begins in the sound that was handed to the output.
struct Start {
    track: Playable,
    mixed_gain: f32,
    output_frame: u64,
    track_frame: u64,
}

#[derive(Clone, Copy)]
pub struct Mix {
    pub sample_rate: u32,
    pub crossfade: Duration,
}

/// Turns songs into one stream of sound. The first of `starts` is the one that can be heard.
pub struct Mixer {
    mix: Mix,
    first_frame: u64,
    mixed_frames: u64,
    current: Option<Deck>,
    incoming: Option<Deck>,
    next: Option<Playable>,
    starts: VecDeque<Start>,
}

impl Mixer {
    pub fn start(
        track: Playable,
        position: Duration,
        mix: Mix,
        first_frame: u64,
    ) -> Result<Self, Failure> {
        let deck = Deck::open(track, mix.sample_rate, position)?;
        Ok(Self {
            mix,
            first_frame,
            mixed_frames: 0,
            starts: VecDeque::from([Start {
                track: deck.track.clone(),
                mixed_gain: deck.track.gain,
                output_frame: first_frame,
                track_frame: deck.mixed_frames,
            }]),
            current: Some(deck),
            incoming: None,
            next: None,
        })
    }

    pub fn set_crossfade(&mut self, crossfade: Duration) {
        self.mix.crossfade = crossfade;
    }

    /// Fails when the end of the audible song is mixed already, with something else after it.
    pub fn set_next(&mut self, next: Option<Playable>) -> Result<(), Option<Playable>> {
        let is_too_late = match self.starts.get(1) {
            Some(ahead) if next.as_ref().is_some_and(|it| it.path == ahead.track.path) => {
                return Ok(());
            }
            Some(_) => true,
            None => self.current.is_none() && next.is_some(),
        };
        if is_too_late {
            return Err(next);
        }
        self.next = next;
        Ok(())
    }

    pub fn upcoming(&self) -> Option<Playable> {
        let ahead = self.starts.get(1).map(|start| &start.track);
        ahead.or(self.next.as_ref()).cloned()
    }

    pub fn rename(&mut self, from: &Path, to: &Path) {
        let decks = [&mut self.current, &mut self.incoming];
        let open = decks.into_iter().flatten().map(|deck| &mut deck.track);
        let started = self.starts.iter_mut().map(|start| &mut start.track);
        for track in open.chain(started).chain(&mut self.next) {
            if track.path == from {
                track.path = to.to_owned();
            }
        }
    }

    /// How much louder the audible song has to be than it was mixed.
    pub fn change_gain(&mut self, gain: f32) -> f32 {
        let audible = &mut self.starts[0];
        audible.track.gain = gain;
        gain / audible.mixed_gain
    }

    pub fn audible(&self, heard_frames: u64) -> (Playable, Duration) {
        let start = &self.starts[0];
        let heard = heard_frames.saturating_sub(start.output_frame);
        let frame = start.track_frame + heard;
        let position = Duration::from_secs_f64(frame as f64 / f64::from(self.mix.sample_rate));
        (start.track.clone(), position)
    }

    pub fn end_of_audible(&self) -> Option<u64> {
        self.starts.get(1).map(|start| start.output_frame)
    }

    pub fn advance_audible(&mut self, heard_frames: u64) -> bool {
        let has_ended = self.end_of_audible().is_some_and(|end| end <= heard_frames);
        if has_ended {
            self.starts.pop_front();
        }
        has_ended
    }

    pub fn is_finished(&self) -> bool {
        self.current.is_none()
    }

    pub fn mix_block(&mut self, output: &mut Vec<f32>) -> Result<(), Failure> {
        self.begin_crossfade_if_due()?;
        let Some(current) = &mut self.current else {
            return Ok(());
        };
        let start_frame = current.mixed_frames;
        let mut block = current.take(BLOCK_SAMPLES);
        if let Some(incoming) = &mut self.incoming {
            let fade_frames = frames_in(self.mix.crossfade, self.mix.sample_rate).max(1) as f32;
            let end = frames_in(current.track.duration, self.mix.sample_rate) as f32;
            let overlap = incoming.take(block.len());
            for (index, (sample, entering)) in block.iter_mut().zip(overlap).enumerate() {
                let frame = start_frame as f32 + (index / CHANNELS) as f32;
                let progress = (1.0 - (end - frame) / fade_frames).clamp(0.0, 1.0);
                let angle = progress * std::f32::consts::FRAC_PI_2;
                *sample = *sample * angle.cos() + entering * angle.sin();
            }
        }
        let is_drained = current.is_drained();
        self.mixed_frames += (block.len() / CHANNELS) as u64;
        output.extend(block);
        if is_drained { self.advance() } else { Ok(()) }
    }

    fn begin_crossfade_if_due(&mut self) -> Result<(), Failure> {
        let crossfade = self.mix.crossfade;
        if crossfade.is_zero() || self.incoming.is_some() {
            return Ok(());
        }
        let Some(current) = &self.current else {
            return Ok(());
        };
        let duration = current.track.duration;
        let mixed = current.mixed_frames as f64 / f64::from(self.mix.sample_rate);
        if duration <= crossfade * 2 || Duration::from_secs_f64(mixed) + crossfade < duration {
            return Ok(());
        }
        let gain = self.starts.back().map(|start| start.track.gain);
        self.incoming = self.open_next()?;
        if self.incoming.is_some()
            && let (Some(current), Some(gain)) = (&mut self.current, gain)
        {
            current.track.gain = gain;
        }
        Ok(())
    }

    fn advance(&mut self) -> Result<(), Failure> {
        self.current = self.incoming.take();
        if self.current.is_none() {
            self.current = self.open_next()?;
        }
        Ok(())
    }

    fn open_next(&mut self) -> Result<Option<Deck>, Failure> {
        let Some(track) = self.next.take() else {
            return Ok(None);
        };
        let deck = Deck::open(track, self.mix.sample_rate, Duration::ZERO)?;
        self.starts.push_back(Start {
            track: deck.track.clone(),
            mixed_gain: deck.track.gain,
            output_frame: self.first_frame + self.mixed_frames,
            track_frame: 0,
        });
        Ok(Some(deck))
    }
}

fn frames_in(duration: Duration, sample_rate: u32) -> u64 {
    (duration.as_secs_f64() * f64::from(sample_rate)).round() as u64
}
