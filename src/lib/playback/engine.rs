use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};

use super::effects::Effects;
use super::equalizer::Curve;
use super::mixer::{Failure, Mix, Mixer, Playable};
use super::output::Output;

const REFILL_INTERVAL: Duration = Duration::from_millis(40);

#[derive(Debug)]
pub enum Command {
    Play {
        track: Playable,
        position: Duration,
        paused: bool,
    },
    SetNext(Option<Playable>),
    Resume,
    Pause,
    Stop,
    Seek(Duration),
    SetVolume(f32),
    SetEqualizer(Option<Curve>),
    SetGain(f32),
    SetOutput(Option<String>),
    SetCrossfade(Duration),
    SetEffects(Effects),
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
}

impl Command {
    fn starts_anew(&self) -> bool {
        matches!(self, Self::Play { .. } | Self::Seek(_) | Self::Stop)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Position(Duration),
    AdvancedToNext,
    Finished,
    Failed(Failure),
}

#[derive(Debug, Clone)]
pub struct Report {
    start: u64,
    pub event: Event,
}

pub struct Engine {
    commands: Option<Sender<Command>>,
    starts: u64,
    events: Receiver<Report>,
    worker: Option<JoinHandle<()>>,
}

impl Engine {
    pub fn start() -> std::io::Result<Self> {
        let (commands, inbox) = unbounded();
        let (outbox, events) = unbounded();
        let worker = std::thread::Builder::new()
            .name("playback".into())
            .spawn(move || Worker::new(outbox).run(&inbox))?;
        Ok(Self {
            commands: Some(commands),
            starts: 0,
            events,
            worker: Some(worker),
        })
    }

    pub fn send(&mut self, command: Command) {
        self.starts += u64::from(command.starts_anew());
        if let Some(commands) = &self.commands {
            let _ = commands.send(command);
        }
    }

    pub fn events(&self) -> &Receiver<Report> {
        &self.events
    }

    pub fn is_outdated(&self, report: &Report) -> bool {
        report.start != self.starts
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.commands = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Sound {
    output: Output,
    mixer: Mixer,
    ready: Vec<f32>,
}

impl Sound {
    fn audible(&self) -> (Playable, Duration) {
        self.mixer.audible(self.output.heard_frames())
    }

    fn refill(&mut self) -> Result<(), Failure> {
        loop {
            while self.ready.is_empty() && !self.mixer.is_finished() {
                let mixed = self.mixer.mix_block(&mut self.ready);
                if let Some(end) = self.mixer.end_of_audible() {
                    self.output.end_correction(end);
                }
                mixed?;
            }
            let written = self.output.write(&self.ready);
            self.ready.drain(..written);
            if self.mixer.is_finished() && self.ready.is_empty() {
                self.output.set_complete(true);
            }
            if written == 0 || !self.ready.is_empty() {
                return Ok(());
            }
        }
    }

    fn is_over(&self) -> bool {
        self.mixer.is_finished()
            && self.ready.is_empty()
            && self.output.heard_frames() >= self.output.written_frames()
            && !self.output.is_ringing()
    }
}

struct Worker {
    events: Sender<Report>,
    starts: u64,
    sound: Option<Sound>,
    playing: bool,
    volume: f32,
    curve: Option<Curve>,
    device: Option<String>,
    crossfade: Duration,
    effects: Effects,
    reported_second: Option<u64>,
}

impl Worker {
    fn new(events: Sender<Report>) -> Self {
        Self {
            events,
            starts: 0,
            sound: None,
            playing: false,
            volume: 1.0,
            curve: None,
            device: None,
            crossfade: Duration::ZERO,
            effects: Effects::default(),
            reported_second: None,
        }
    }

    fn run(mut self, commands: &Receiver<Command>) {
        loop {
            let received = if self.playing {
                commands.recv_timeout(REFILL_INTERVAL)
            } else {
                commands.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match received {
                Ok(command) => self.handle(command),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if self.playing {
                self.keep_playing();
            }
        }
    }

    fn report(&self, event: Event) {
        let start = self.starts;
        let _ = self.events.send(Report { start, event });
    }

    fn handle(&mut self, command: Command) {
        self.starts += u64::from(command.starts_anew());
        match command {
            Command::Play {
                track,
                position,
                paused,
            } => {
                self.begin(track, position, None);
                self.set_playing(!paused);
            }
            Command::SetNext(next) => self.set_next(next),
            Command::Resume => self.set_playing(true),
            Command::Pause => self.set_playing(false),
            Command::Stop => self.stop(),
            Command::Seek(position) => self.seek(position),
            Command::SetVolume(volume) => {
                self.volume = volume.clamp(0.0, 1.0);
                if let Some(sound) = &self.sound {
                    sound.output.set_volume(self.volume);
                }
            }
            Command::SetEqualizer(curve) => {
                if self.curve != curve {
                    self.curve = curve;
                    if let Some(sound) = &self.sound {
                        sound.output.set_equalizer(self.curve.as_ref());
                    }
                }
            }
            Command::SetGain(gain) => {
                if let Some(Sound { output, mixer, .. }) = &mut self.sound {
                    let until = mixer.end_of_audible().unwrap_or(u64::MAX);
                    output.correct_gain(mixer.change_gain(gain), until);
                }
            }
            Command::SetOutput(device) => {
                if self.device != device {
                    self.device = device;
                    self.reopen_output();
                }
            }
            Command::SetCrossfade(duration) => {
                self.crossfade = duration;
                if let Some(sound) = &mut self.sound {
                    sound.mixer.set_crossfade(duration);
                }
            }
            Command::SetEffects(effects) => {
                if self.effects != effects {
                    self.effects = effects;
                    if let Some(sound) = &mut self.sound {
                        sound.output.set_effects(effects);
                    }
                }
            }
            Command::Rename { from, to } => {
                if let Some(sound) = &mut self.sound {
                    sound.mixer.rename(&from, &to);
                }
            }
        }
    }

    fn begin(&mut self, track: Playable, position: Duration, next: Option<Playable>) {
        match self.prepare(track, position) {
            Ok(mut sound) => {
                let _ = sound.mixer.set_next(next);
                self.sound = Some(sound);
                self.reported_second = None;
            }
            Err(failure) => {
                self.stop();
                self.report(Event::Failed(failure));
            }
        }
    }

    fn prepare(&mut self, track: Playable, position: Duration) -> Result<Sound, Failure> {
        let output = match self.sound.take() {
            Some(sound) => sound.output,
            None => self.open_output().map_err(|error| Failure {
                path: track.path.clone(),
                reason: error.to_string(),
            })?,
        };
        let mix = Mix {
            sample_rate: output.sample_rate(),
            crossfade: self.crossfade,
        };
        let mixer = Mixer::start(track, position, mix, output.written_frames())?;
        output.set_complete(false);
        output.discard_buffered();
        output.end_correction(output.written_frames());
        Ok(Sound {
            output,
            mixer,
            ready: Vec::new(),
        })
    }

    fn open_output(&self) -> Result<Output, cpal::Error> {
        let mut output = Output::open(self.device.as_deref(), self.volume)?;
        output.set_equalizer(self.curve.as_ref());
        output.set_effects(self.effects);
        Ok(output)
    }

    fn reopen_output(&mut self) {
        let Some(sound) = self.sound.take() else {
            return;
        };
        let ((track, position), next) = (sound.audible(), sound.mixer.upcoming());
        drop(sound);
        self.begin(track, position, next);
        self.set_playing(self.playing);
    }

    fn seek(&mut self, position: Duration) {
        if let Some(sound) = &self.sound {
            let ((track, _), next) = (sound.audible(), sound.mixer.upcoming());
            self.begin(track, position, next);
        }
    }

    fn set_next(&mut self, next: Option<Playable>) {
        if let Some(sound) = &mut self.sound
            && let Err(next) = sound.mixer.set_next(next)
        {
            let (track, position) = sound.audible();
            self.begin(track, position, next);
        }
    }

    fn set_playing(&mut self, playing: bool) {
        self.playing = playing && self.sound.is_some();
        if let Some(Sound { output, .. }) = &self.sound {
            let result = if playing {
                output.resume()
            } else {
                output.pause()
            };
            if let Err(error) = result {
                eprintln!("audio output: {error}");
            }
        }
    }

    fn stop(&mut self) {
        self.playing = false;
        self.sound = None;
    }

    fn keep_playing(&mut self) {
        if self.sound.as_ref().is_some_and(|it| it.output.is_lost()) {
            self.reopen_output();
        }
        let refilled = self.sound.as_mut().map_or(Ok(()), Sound::refill);
        if let Err(failure) = refilled {
            self.report(Event::Failed(failure));
        }
        self.report_progress();
    }

    fn report_progress(&mut self) {
        let Some(sound) = &mut self.sound else { return };
        let heard = sound.output.heard_frames();
        let begun = std::iter::repeat_with(|| sound.mixer.advance_audible(heard));
        let begun = begun.take_while(|&has_begun| has_begun).count();
        let (_, position) = sound.audible();
        let is_over = sound.is_over();
        for _ in 0..begun {
            self.reported_second = None;
            self.report(Event::AdvancedToNext);
        }
        if self.reported_second != Some(position.as_secs()) {
            self.reported_second = Some(position.as_secs());
            self.report(Event::Position(position));
        }
        if is_over {
            self.stop();
            self.report(Event::Finished);
        }
    }
}
