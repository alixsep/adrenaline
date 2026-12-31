use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;

use super::effects::Effects;
use super::engine::{Command, Engine, Event, Report};
use super::hearing::Hearing;
use super::loudness::Loudness;
use super::mixer::{Failure, Playable};
use crate::domain::listen::{Listen, PlayRule};
use crate::domain::queue::{Order, Queue, Repeat};
use crate::domain::track::{Track, TrackId};
use crate::library::catalog::Catalog;
use crate::library::store::SavedQueue;
use crate::settings::Settings;

const RESTART_THRESHOLD: Duration = Duration::from_secs(3);

const LONGEST_BETWEEN_REPORTS: Duration = Duration::from_millis(1_200);
const UNNOTICEABLE_DRIFT: Duration = Duration::from_millis(100);

pub struct Player {
    engine: Engine,
    queue: Queue,
    catalog: Arc<Catalog>,
    loudness: Loudness,
    effects: Effects,
    position: Duration,
    position_known_at: Instant,
    play_rule: PlayRule,
    hearing: Hearing,
    listens: Vec<Listen>,
    playing: bool,
    loaded: bool,
    stops_after_current: bool,
}

impl Player {
    pub fn new(catalog: Arc<Catalog>) -> std::io::Result<Self> {
        Ok(Self {
            engine: Engine::start()?,
            queue: Queue::default(),
            catalog,
            loudness: Loudness::default(),
            effects: Effects::default(),
            position: Duration::ZERO,
            position_known_at: Instant::now(),
            play_rule: PlayRule::default(),
            hearing: Hearing::default(),
            listens: Vec::new(),
            playing: false,
            loaded: false,
            stops_after_current: false,
        })
    }

    pub fn events(&self) -> Receiver<Report> {
        self.engine.events().clone()
    }

    pub fn set_catalog(&mut self, catalog: Arc<Catalog>) {
        let previous = std::mem::replace(&mut self.catalog, catalog);
        for song in [self.current(), self.next_up()]
            .into_iter()
            .flatten()
            .cloned()
            .collect::<Vec<_>>()
        {
            if let Some(before) = previous
                .get(song.id)
                .filter(|before| before.path != song.path)
            {
                self.engine.send(Command::Rename {
                    from: before.path.clone(),
                    to: song.path.clone(),
                });
            }
        }
        self.queue.drop_unknown(|id| self.catalog.get(id).is_some());
        self.prepare_next();
    }

    pub fn play_all(&mut self, tracks: &[TrackId], start: Option<usize>) {
        self.note_listen(false);
        self.queue.replace(tracks, start);
        self.play_current();
    }

    pub fn saved_queue(&self) -> Option<SavedQueue> {
        let position = self.queue.position()?;
        let path_of = |id| self.catalog.get(id).map(|track| track.path.clone());
        Some(SavedQueue {
            songs: self
                .queue
                .saved()
                .filter_map(|(id, unshuffled_index)| Some((path_of(id)?, unshuffled_index)))
                .collect(),
            position,
            elapsed: self.position,
        })
    }

    pub fn restore(&mut self, saved: SavedQueue, shuffled: bool) {
        let ids: HashMap<&Path, TrackId> = self
            .catalog
            .tracks()
            .map(|track| (track.path.as_path(), track.id))
            .collect();
        let known = |(path, index): &(PathBuf, usize)| Some((*ids.get(path.as_path())?, *index));
        if saved.songs.get(saved.position).and_then(known).is_none() {
            return;
        }
        let before = &saved.songs[..saved.position];
        let position = before.iter().filter(|song| known(song).is_some()).count();
        let songs = saved.songs.iter().filter_map(known).collect();
        self.queue.restore(songs, position, shuffled);
        self.set_position(saved.elapsed);
    }

    pub fn play_next(&mut self, tracks: &[TrackId]) {
        self.insert_upcoming(0, tracks);
    }

    pub fn play_later(&mut self, tracks: &[TrackId]) {
        self.queue.append(tracks);
        self.prepare_next();
    }

    pub fn insert_upcoming(&mut self, at: usize, tracks: &[TrackId]) {
        self.queue.insert(self.queue.first_upcoming() + at, tracks);
        self.prepare_next();
    }

    pub fn move_upcoming(&mut self, from: usize, to: usize) {
        let first = self.queue.first_upcoming();
        self.queue.move_entry(first + from, first + to);
        self.prepare_next();
    }

    pub fn remove_upcoming(&mut self, index: usize) {
        self.queue.remove(self.queue.first_upcoming() + index);
        self.prepare_next();
    }

    /// For songs that are about to go. When the current one is among them, the next one takes its place.
    pub fn take_out(&mut self, tracks: &[TrackId]) {
        let stays = |id: TrackId| !tracks.contains(&id);
        let was_playing = self.playing;
        if self.queue.current().is_some_and(|id| !stays(id)) {
            self.note_listen(true);
            self.stop();
        }
        self.queue.remove_all(tracks);
        if was_playing && !self.playing {
            self.play_current();
        } else {
            self.prepare_next();
        }
    }

    pub fn clear_upcoming(&mut self) {
        self.queue.clear_upcoming();
        self.prepare_next();
    }

    pub fn play_upcoming(&mut self, index: usize) {
        self.note_listen(true);
        self.queue.jump_to(self.queue.first_upcoming() + index);
        self.play_current();
    }

    pub fn upcoming(&self) -> Vec<Arc<Track>> {
        let upcoming = self.queue.tracks().skip(self.queue.first_upcoming());
        upcoming
            .filter_map(|id| self.catalog.get(id).cloned())
            .collect()
    }

    pub fn next_up(&self) -> Option<&Arc<Track>> {
        let next = self.queue.tracks().nth(self.queue.first_upcoming())?;
        self.catalog.get(next)
    }

    pub fn toggle(&mut self) {
        if !self.loaded {
            self.play_current_from(self.position);
            return;
        }
        self.set_position(self.position_now());
        self.playing = !self.playing;
        self.engine.send(if self.playing {
            Command::Resume
        } else {
            Command::Pause
        });
    }

    pub fn skip_forward(&mut self) {
        self.note_listen(true);
        match self.queue.skip_forward() {
            Some(_) => self.play_current(),
            None => self.stop(),
        }
    }

    pub fn skip_backward(&mut self) {
        let listen = self.current_listen(false);
        if self.position > RESTART_THRESHOLD || self.queue.skip_backward().is_none() {
            self.seek(Duration::ZERO);
        } else {
            self.listens.extend(listen);
            self.play_current();
        }
    }

    pub fn seek(&mut self, position: Duration) {
        self.hearing.reach(self.position_now(), self.speed());
        self.hearing.jump(position);
        self.set_position(position);
        self.engine.send(Command::Seek(position));
        self.prepare_next();
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.engine.send(Command::SetVolume(volume.powi(3)));
    }

    pub fn apply(&mut self, settings: &Settings) {
        if self.loudness != settings.loudness {
            self.loudness = settings.loudness;
            if let Some(track) = self.current() {
                self.engine
                    .send(Command::SetGain(self.playable(track).gain));
            }
        }
        if self.effects != settings.effects {
            self.set_position(self.position_now());
            self.hearing.reach(self.position, self.speed());
            self.effects = settings.effects;
            self.engine.send(Command::SetEffects(self.effects));
        }
        self.play_rule = settings.plays;
        self.queue.set_shuffled(settings.shuffle);
        self.queue.set_repeat(settings.repeat);
        self.set_volume(settings.volume);
        self.engine.send(Command::SetEqualizer(
            settings.equalizer.active_curve().cloned(),
        ));
        self.engine.send(Command::SetOutput(
            settings.output.as_ref().map(|device| device.id.clone()),
        ));
        self.engine
            .send(Command::SetCrossfade(Duration::from_secs_f32(
                settings.crossfade_seconds.max(0.0),
            )));
        self.prepare_next();
    }

    pub fn toggle_shuffle(&mut self) {
        self.queue.set_shuffled(!self.queue.is_shuffled());
        self.prepare_next();
    }

    pub fn change_order(&mut self) {
        self.queue.set_order(self.queue.order().next());
        self.prepare_next();
    }

    pub fn order(&self) -> Order {
        self.queue.order()
    }

    pub fn set_repeat(&mut self, repeat: Repeat) {
        self.queue.set_repeat(repeat);
        self.prepare_next();
    }

    pub fn stops_after_current(&self) -> bool {
        self.stops_after_current
    }

    pub fn stop_after_current(&mut self, stops: bool) {
        self.stops_after_current = stops;
        self.prepare_next();
    }

    pub fn is_outdated(&self, report: &Report) -> bool {
        self.engine.is_outdated(report)
    }

    pub fn handle(&mut self, event: &Event) {
        match event {
            Event::Position(position) => {
                self.hearing.reach(*position, self.speed());
                let expected = self.position_now();
                let is_steady = expected.abs_diff(*position) < UNNOTICEABLE_DRIFT;
                self.set_position(if is_steady { expected } else { *position });
            }
            Event::AdvancedToNext => {
                self.note_listen(false);
                self.queue.advance_after_finish();
                self.set_position(Duration::ZERO);
                self.prepare_next();
            }
            Event::Finished => {
                self.note_listen(false);
                if std::mem::take(&mut self.stops_after_current) {
                    self.queue.advance_after_finish();
                }
                self.stop();
            }
            Event::Failed(Failure { path, .. }) => {
                let failed_track_is_current =
                    self.current().is_some_and(|track| &track.path == path);
                if failed_track_is_current {
                    self.playing = false;
                    self.loaded = false;
                } else if self.following().is_some_and(|track| &track.path == path) {
                    self.queue.drop_following();
                    self.prepare_next();
                }
            }
        }
    }

    pub fn take_listens(&mut self) -> Vec<Listen> {
        std::mem::take(&mut self.listens)
    }

    pub fn finish_listening(&mut self) -> Vec<Listen> {
        self.note_listen(false);
        self.take_listens()
    }

    fn note_listen(&mut self, is_skipped: bool) {
        self.listens.extend(self.current_listen(is_skipped));
        self.hearing = Hearing::default();
    }

    /// What would be recorded if the current song was left now.
    pub fn current_listen(&self, is_skipped: bool) -> Option<Listen> {
        let track = self.current().filter(|_| self.loaded)?;
        let needed = self.play_rule.needed(track.audio.duration);
        let mut hearing = self.hearing.clone();
        hearing.reach(self.position_now(), self.speed());
        hearing.listen(track.id, needed, is_skipped)
    }

    pub fn current(&self) -> Option<&Arc<Track>> {
        self.catalog.get(self.queue.current()?)
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn position(&self) -> Duration {
        self.position
    }

    pub fn position_now(&self) -> Duration {
        let since_report = self
            .position_known_at
            .elapsed()
            .mul_f32(self.speed())
            .min(LONGEST_BETWEEN_REPORTS);
        self.position
            + if self.playing {
                since_report
            } else {
                Duration::ZERO
            }
    }

    fn set_position(&mut self, position: Duration) {
        self.position = position;
        self.position_known_at = Instant::now();
    }

    pub fn speed(&self) -> f32 {
        self.effects.speed()
    }

    pub fn is_shuffled(&self) -> bool {
        self.queue.is_shuffled()
    }

    pub fn repeat(&self) -> Repeat {
        self.queue.repeat()
    }

    fn stop(&mut self) {
        self.playing = false;
        self.loaded = false;
        self.set_position(Duration::ZERO);
        self.engine.send(Command::Stop);
    }

    fn play_current(&mut self) {
        self.play_current_from(Duration::ZERO);
    }

    fn play_current_from(&mut self, position: Duration) {
        let Some(track) = self.current().cloned() else {
            self.stop();
            return;
        };
        self.playing = true;
        self.loaded = true;
        self.set_position(position);
        let needed = self.play_rule.needed(track.audio.duration);
        self.hearing = Hearing::starting_at(position, needed);
        self.engine.send(Command::Play {
            track: self.playable(&track),
            position,
            paused: false,
        });
        self.prepare_next();
    }

    fn following(&self) -> Option<&Arc<Track>> {
        self.catalog.get(self.queue.upcoming_after_finish()?)
    }

    fn prepare_next(&mut self) {
        let next = self.following().filter(|_| !self.stops_after_current);
        self.engine
            .send(Command::SetNext(next.map(|track| self.playable(track))));
    }

    fn playable(&self, track: &Arc<Track>) -> Playable {
        Playable {
            path: track.path.clone(),
            gain: self.loudness.multiplier(&track.replay_gain),
            duration: track.audio.duration,
        }
    }
}
