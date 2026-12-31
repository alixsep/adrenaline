use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    BufferSize, ErrorKind, FromSample, SampleFormat, SizedSample, StreamConfig, SupportedBufferSize,
};
use rtrb::{Consumer, Producer, RingBuffer};
use serde::{Deserialize, Serialize};

use super::effects::{Effects, Limiter, Reverb, Supply, Tape, Tools};
use super::equalizer::{Curve, Equalizer};
use super::source::CHANNELS;

/// Songs at twice their speed take twice as much of it.
const BUFFERED_MILLISECONDS: usize = 800;
const BLOCK_MILLISECONDS: u32 = 10;
const VOLUME_RAMP_PER_FRAME: f32 = 0.001;

#[derive(Default)]
pub struct Meter {
    heard_frames: AtomicU64,
    discard_until: AtomicU64,
    volume: AtomicU32,
    correction: AtomicU32,
    correction_ends: AtomicU64,
    is_complete: AtomicBool,
    is_ringing: AtomicBool,
    is_lost: AtomicBool,
}

#[derive(Default)]
struct Exchange {
    next: Option<Equalizer>,
    retired: Option<Equalizer>,
    effects: Option<Effects>,
    tools: Option<Tools>,
}

impl Meter {
    pub fn set_volume(&self, volume: f32) {
        self.volume.store(volume.to_bits(), Ordering::Relaxed);
    }

    fn volume(&self) -> f32 {
        f32::from_bits(self.volume.load(Ordering::Relaxed))
    }

    fn correction(&self) -> f32 {
        f32::from_bits(self.correction.load(Ordering::Relaxed))
    }
}

pub struct Output {
    stream: cpal::Stream,
    producer: Producer<f32>,
    meter: Arc<Meter>,
    exchange: Arc<Mutex<Exchange>>,
    written_frames: u64,
    sample_rate: u32,
    has_tools: bool,
}

impl Output {
    pub fn open(device: Option<&str>, volume: f32) -> Result<Self, cpal::Error> {
        let host = cpal::default_host();
        let device = device
            .and_then(|id| host.device_by_id(&id.parse().ok()?))
            .or_else(|| host.default_output_device())
            .ok_or(cpal::Error::from(ErrorKind::DeviceNotAvailable))?;
        let supported = device.default_output_config()?;
        let format = supported.sample_format();
        let range = *supported.buffer_size();
        let mut config: StreamConfig = supported.into();
        config.buffer_size = short_block(range, config.sample_rate);
        let sample_rate = config.sample_rate;
        let capacity = sample_rate as usize * BUFFERED_MILLISECONDS / 1000 * CHANNELS;
        let (producer, consumer) = RingBuffer::new(capacity);
        let meter = Arc::new(Meter::default());
        meter.set_volume(volume);
        let exchange = Arc::<Mutex<Exchange>>::default();
        let renderer = Renderer::new(
            consumer,
            meter.clone(),
            exchange.clone(),
            config.channels.into(),
            sample_rate,
        );
        let stream = match format {
            SampleFormat::I16 => renderer.start::<i16>(&device, config),
            SampleFormat::I32 => renderer.start::<i32>(&device, config),
            _ => renderer.start::<f32>(&device, config),
        }?;
        Ok(Self {
            stream,
            producer,
            meter,
            exchange,
            written_frames: 0,
            sample_rate,
            has_tools: false,
        })
    }

    /// Whether the device went away, after which no more sound comes out of this output.
    pub fn is_lost(&self) -> bool {
        self.meter.is_lost.load(Ordering::Relaxed)
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn set_volume(&self, volume: f32) {
        self.meter.set_volume(volume);
    }

    pub fn set_equalizer(&self, curve: Option<&Curve>) {
        let next = Equalizer::new(curve, self.sample_rate, CHANNELS);
        let mut exchange = self.exchange.lock().unwrap();
        exchange.next = Some(next);
        exchange.retired = None;
    }

    pub fn set_effects(&mut self, effects: Effects) {
        let needs_tools = effects.is_heard() && !self.has_tools;
        let tools = needs_tools.then(|| Tools::new(self.sample_rate));
        self.has_tools |= needs_tools;
        let mut exchange = self.exchange.lock().unwrap();
        exchange.effects = Some(effects);
        exchange.tools = tools.or(exchange.tools.take());
    }

    /// Whether nothing will be written after what was written so far.
    pub fn set_complete(&self, is_complete: bool) {
        self.meter.is_complete.store(is_complete, Ordering::Release);
    }

    /// Whether the room still rings on after the last sound.
    pub fn is_ringing(&self) -> bool {
        self.meter.is_ringing.load(Ordering::Relaxed)
    }

    pub fn correct_gain(&self, ratio: f32, until_frame: u64) {
        self.meter
            .correction
            .store(ratio.to_bits(), Ordering::Relaxed);
        self.end_correction(until_frame);
    }

    pub fn end_correction(&self, at_frame: u64) {
        self.meter
            .correction_ends
            .store(at_frame, Ordering::Relaxed);
    }

    pub fn resume(&self) -> Result<(), cpal::Error> {
        self.stream.play()
    }

    pub fn pause(&self) -> Result<(), cpal::Error> {
        self.stream.pause()
    }

    pub fn write(&mut self, stereo: &[f32]) -> usize {
        let free = self.producer.slots().min(stereo.len());
        let whole_frames = free - free % CHANNELS;
        let (written, _) = self.producer.push_partial_slice(&stereo[..whole_frames]);
        self.written_frames += (written.len() / CHANNELS) as u64;
        written.len()
    }

    pub fn discard_buffered(&self) {
        self.meter
            .discard_until
            .store(self.written_frames, Ordering::Release);
    }

    pub fn written_frames(&self) -> u64 {
        self.written_frames
    }

    pub fn heard_frames(&self) -> u64 {
        self.meter.heard_frames.load(Ordering::Acquire)
    }
}

fn short_block(supported: SupportedBufferSize, sample_rate: u32) -> BufferSize {
    match supported {
        SupportedBufferSize::Range { min, max } => {
            BufferSize::Fixed((sample_rate * BLOCK_MILLISECONDS / 1000).clamp(min, max))
        }
        SupportedBufferSize::Unknown => BufferSize::Default,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
}

pub fn devices() -> Vec<Device> {
    let devices = cpal::default_host().output_devices();
    devices
        .into_iter()
        .flatten()
        .filter_map(|device| {
            Some(Device {
                id: device.id().ok()?.to_string(),
                name: device.description().ok()?.name().to_owned(),
            })
        })
        .collect()
}

struct Renderer {
    consumer: Consumer<f32>,
    meter: Arc<Meter>,
    exchange: Arc<Mutex<Exchange>>,
    tape: Tape,
    reverb: Option<Reverb>,
    limiter: Limiter,
    equalizer: Equalizer,
    block: Vec<f32>,
    fading: Vec<f32>,
    channels: usize,
    sample_rate: u32,
    silent_frames: u64,
    volume: f32,
}

impl Renderer {
    fn new(
        consumer: Consumer<f32>,
        meter: Arc<Meter>,
        exchange: Arc<Mutex<Exchange>>,
        channels: usize,
        sample_rate: u32,
    ) -> Self {
        let volume = meter.volume();
        let longest_block = consumer.buffer().capacity();
        Self {
            consumer,
            meter,
            exchange,
            tape: Tape::new(sample_rate),
            reverb: None,
            limiter: Limiter::new(sample_rate),
            equalizer: Equalizer::new(None, sample_rate, CHANNELS),
            block: Vec::with_capacity(longest_block),
            fading: Vec::with_capacity(longest_block),
            channels,
            sample_rate,
            silent_frames: 0,
            volume,
        }
    }

    fn start<T: SizedSample + FromSample<f32>>(
        mut self,
        device: &cpal::Device,
        config: StreamConfig,
    ) -> Result<cpal::Stream, cpal::Error> {
        let meter = self.meter.clone();
        device.build_output_stream(
            config,
            move |output: &mut [T], info: &cpal::OutputCallbackInfo| {
                let time = info.timestamp();
                self.render(output, time.playback.duration_since(time.callback));
            },
            move |error| {
                eprintln!("audio output: {error}");
                let is_lost = matches!(
                    error.kind(),
                    ErrorKind::DeviceNotAvailable
                        | ErrorKind::HostUnavailable
                        | ErrorKind::StreamInvalidated
                );
                meter.is_lost.fetch_or(is_lost, Ordering::Relaxed);
            },
            None,
        )
    }

    fn render<T: SizedSample + FromSample<f32>>(&mut self, output: &mut [T], delay: Duration) {
        self.use_new_effects();
        let discard_until = self.meter.discard_until.load(Ordering::Acquire);
        self.tape.skip_to(discard_until, &mut self.consumer);
        self.note_heard_frames(delay);
        let first = self.tape.played_frames();
        let rendered = self.take_block(output.len() / self.channels);
        self.ring_on();
        self.equalize();
        let (volume, correction) = (self.meter.volume(), self.meter.correction());
        let speed = self.tape.speed();
        let has_effects = self.tape.is_changing_sound()
            || self.reverb.as_ref().is_some_and(Reverb::is_changing_sound);
        let correction_ends = self.meter.correction_ends.load(Ordering::Relaxed);
        let frames = self.block.as_chunks_mut::<CHANNELS>().0;
        for (index, frame) in frames.iter_mut().enumerate() {
            let is_corrected = first + ((index as f64 * speed) as u64) < correction_ends;
            let target = if is_corrected {
                volume * correction
            } else {
                volume
            };
            self.volume +=
                (target - self.volume).clamp(-VOLUME_RAMP_PER_FRAME, VOLUME_RAMP_PER_FRAME);
            *frame = frame.map(|sample| sample * self.volume);
        }
        self.limiter.process(frames, has_effects);
        for (frame, [left, right]) in output.chunks_exact_mut(self.channels).zip(frames) {
            write_frame(frame, *left, *right);
        }
        let missing = (output.len() / self.channels - rendered) as u64;
        self.silent_frames = if missing == 0 {
            0
        } else if rendered == 0 {
            self.silent_frames + missing
        } else {
            missing
        };
    }

    fn use_new_effects(&mut self) {
        let Ok(mut exchange) = self.exchange.try_lock() else {
            return;
        };
        if let Some(tools) = exchange.tools.take() {
            self.tape.use_stretching(tools.stretching);
            self.reverb = Some(tools.reverb);
        }
        if let Some(effects) = exchange.effects.take() {
            self.tape.set_effects(&effects);
            if let Some(reverb) = &mut self.reverb {
                reverb.set_room(effects.room);
            }
        }
    }

    fn take_block(&mut self, frames: usize) -> usize {
        let is_complete = self.meter.is_complete.load(Ordering::Acquire);
        self.block.clear();
        self.block.resize(frames * CHANNELS, 0.0);
        let supply = Supply {
            samples: &mut self.consumer,
            is_complete,
        };
        self.tape.play(supply, self.block.as_chunks_mut().0)
    }

    fn ring_on(&mut self) {
        if let Some(reverb) = &mut self.reverb {
            reverb.process(self.block.as_chunks_mut().0);
            let is_ringing = reverb.is_ringing();
            self.meter.is_ringing.store(is_ringing, Ordering::Relaxed);
        }
    }

    fn equalize(&mut self) {
        let waiting = self.exchange.try_lock().ok();
        let next = waiting.and_then(|mut exchange| Some((exchange.next.take()?, exchange)));
        let Some((mut next, mut exchange)) = next else {
            self.equalizer.process(&mut self.block);
            return;
        };
        next.continue_from(&self.equalizer);
        self.fading.clone_from(&self.block);
        self.equalizer.process(&mut self.fading);
        next.process(&mut self.block);
        let length = self.block.len() as f32;
        for (index, (new, old)) in self.block.iter_mut().zip(&self.fading).enumerate() {
            *new = old + (*new - old) * (index as f32 / length);
        }
        exchange.retired = Some(std::mem::replace(&mut self.equalizer, next));
    }

    fn note_heard_frames(&self, delay: Duration) {
        let delayed = (delay.as_secs_f64() * f64::from(self.sample_rate)) as u64;
        let waiting = delayed.saturating_sub(self.silent_frames) as f64 * self.tape.speed();
        let heard = self.tape.played_frames().saturating_sub(waiting as u64);
        let heard = heard.min(self.tape.received_frames());
        self.meter.heard_frames.store(heard, Ordering::Release);
    }
}

fn write_frame<T: SizedSample + FromSample<f32>>(frame: &mut [T], left: f32, right: f32) {
    match frame {
        [mono] => *mono = T::from_sample((left + right) * 0.5),
        [first, second, rest @ ..] => {
            *first = T::from_sample(left);
            *second = T::from_sample(right);
            rest.fill(T::EQUILIBRIUM);
        }
        [] => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seek_drops_buffered_audio_and_underruns_are_silent() {
        let (mut producer, consumer) = RingBuffer::new(16);
        let meter = Arc::new(Meter::default());
        meter.set_volume(1.0);
        let mut renderer = Renderer::new(consumer, meter.clone(), Arc::default(), CHANNELS, 1000);

        producer.push_entire_slice(&[0.1; 8]).unwrap();
        meter.discard_until.store(4, Ordering::Release);
        producer.push_entire_slice(&[0.9; 4]).unwrap();

        let mut output = [1.0f32; 8];
        renderer.render(&mut output, Duration::ZERO);
        assert_eq!(output, [0.9, 0.9, 0.9, 0.9, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(renderer.tape.played_frames(), 6);
    }

    #[test]
    fn frames_count_as_heard_only_after_the_device_delay() {
        let (mut producer, consumer) = RingBuffer::new(16);
        let meter = Arc::new(Meter::default());
        let mut renderer = Renderer::new(consumer, meter.clone(), Arc::default(), CHANNELS, 1000);
        let mut heard_after_a_block = || {
            renderer.render(&mut [0.0f32; 8], Duration::from_millis(6));
            meter.heard_frames.load(Ordering::Acquire)
        };
        producer.push_entire_slice(&[0.5; 16]).unwrap();
        let heard: Vec<u64> = (0..5).map(|_| heard_after_a_block()).collect();
        assert_eq!(heard, [0, 0, 2, 6, 8]);
    }

    #[test]
    fn equalizer_and_loudness_change_sound_that_is_already_buffered() {
        let (mut producer, consumer) = RingBuffer::new(20_000);
        let (meter, exchange) = (
            Arc::new(Meter::default()),
            Arc::<Mutex<Exchange>>::default(),
        );
        meter.set_volume(0.5);
        let mut renderer =
            Renderer::new(consumer, meter.clone(), exchange.clone(), CHANNELS, 48_000);
        producer.push_entire_slice(&[0.5; 20_000]).unwrap();
        let mut last_of_block = || {
            let mut output = [0.0f32; 4_000];
            renderer.render(&mut output, Duration::ZERO);
            let largest_step = output.windows(3).map(|w| (w[2] - w[0]).abs());
            assert!(largest_step.fold(0.0, f32::max) < 0.001, "clicks");
            output[3_999]
        };
        assert_eq!(last_of_block(), 0.25);

        let quieter = Curve {
            preamp_db: -6.02,
            bands: Vec::new(),
        };
        exchange.lock().unwrap().next = Some(Equalizer::new(Some(&quieter), 48_000, CHANNELS));
        assert!((last_of_block() - 0.125).abs() < 0.001);

        meter.correction.store(0.5f32.to_bits(), Ordering::Relaxed);
        meter.correction_ends.store(6_000, Ordering::Relaxed);
        assert!((last_of_block() - 0.0625).abs() < 0.001);
        assert!((last_of_block() - 0.125).abs() < 0.001);
    }
}
