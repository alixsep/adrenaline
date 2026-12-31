use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use adrenaline::domain::track::Track;
use adrenaline::library::catalog::Catalog;
use adrenaline::playback::effects::Effects;
use adrenaline::playback::engine::{Command, Engine, Event};
use adrenaline::playback::mixer::Playable;
use adrenaline::playback::player::Player;

const SAMPLE_RATE: u32 = 44_100;

fn write_silence(path: &Path, duration: Duration) {
    let data = vec![0u8; (duration.as_secs_f64() * f64::from(SAMPLE_RATE)) as usize * 2];
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + data.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00");
    wav.extend(SAMPLE_RATE.to_le_bytes());
    wav.extend((SAMPLE_RATE * 2).to_le_bytes());
    wav.extend(b"\x02\x00\x10\x00data");
    wav.extend((data.len() as u32).to_le_bytes());
    wav.extend(data);
    std::fs::write(path, wav).unwrap();
}

fn track(folder: &Path, name: &str, seconds: f64) -> Playable {
    let path: PathBuf = folder.join(name);
    let duration = Duration::from_secs_f64(seconds);
    write_silence(&path, duration);
    Playable {
        path,
        gain: 1.0,
        duration,
    }
}

fn wait_for(engine: &Engine, wanted: &Event) -> Duration {
    let started = Instant::now();
    loop {
        let event = engine
            .events()
            .recv_timeout(Duration::from_secs(5))
            .expect("playback stalled")
            .event;
        if &event == wanted {
            return started.elapsed();
        }
        assert!(
            !matches!(event, Event::Failed { .. } | Event::Finished),
            "unexpected {event:?}"
        );
    }
}

fn at_speed(speed: f32) -> Effects {
    let mut effects = Effects::default();
    effects.set_speed(speed);
    effects
}

fn wait_until_playing(engine: &Engine) {
    let is_playing = |event| matches!(event, Event::Position(position) if !position.is_zero());
    while !is_playing(
        engine
            .events()
            .recv_timeout(Duration::from_secs(5))
            .expect("playback stalled")
            .event,
    ) {}
}

fn play(engine: &mut Engine, track: Playable, next: Playable) {
    engine.send(Command::SetVolume(0.0));
    engine.send(Command::Play {
        track,
        position: Duration::ZERO,
        paused: false,
    });
    engine.send(Command::SetNext(Some(next)));
}

#[test]
#[ignore = "needs an audio device"]
fn tracks_join_without_a_gap() {
    let folder = tempfile::tempdir().unwrap();
    let mut engine = Engine::start().unwrap();
    play(
        &mut engine,
        track(folder.path(), "a.wav", 1.0),
        track(folder.path(), "b.wav", 1.0),
    );
    let first = wait_for(&engine, &Event::AdvancedToNext);
    let second = wait_for(&engine, &Event::Finished);
    assert!((0.8..1.5).contains(&first.as_secs_f64()), "{first:?}");
    assert!((0.8..1.3).contains(&second.as_secs_f64()), "{second:?}");
}

#[test]
#[ignore = "needs an audio device"]
fn seeking_just_before_a_join_stays_in_the_audible_track() {
    let folder = tempfile::tempdir().unwrap();
    let mut engine = Engine::start().unwrap();
    play(
        &mut engine,
        track(folder.path(), "a.wav", 1.2),
        track(folder.path(), "b.wav", 0.5),
    );
    std::thread::sleep(Duration::from_millis(1000));
    engine.send(Command::Seek(Duration::from_millis(200)));
    let rest_of_first = wait_for(&engine, &Event::AdvancedToNext);
    assert!(
        rest_of_first > Duration::from_millis(800),
        "{rest_of_first:?}"
    );
    wait_for(&engine, &Event::Finished);
}

#[test]
#[ignore = "needs an audio device"]
fn crossfading_overlaps_the_tracks() {
    let folder = tempfile::tempdir().unwrap();
    let mut engine = Engine::start().unwrap();
    engine.send(Command::SetCrossfade(Duration::from_millis(500)));
    let started = Instant::now();
    play(
        &mut engine,
        track(folder.path(), "a.wav", 1.5),
        track(folder.path(), "b.wav", 1.5),
    );
    wait_for(&engine, &Event::AdvancedToNext);
    wait_for(&engine, &Event::Finished);
    let total = started.elapsed().as_secs_f64();
    assert!((2.3..2.9).contains(&total), "{total}");
}

#[test]
#[ignore = "needs an audio device"]
fn a_seek_is_heard_at_once_and_outdates_earlier_reports() {
    let folder = tempfile::tempdir().unwrap();
    let mut engine = Engine::start().unwrap();
    let track = track(folder.path(), "long.wav", 12.0);
    let next = track.clone();
    play(&mut engine, track, next);
    wait_until_playing(&engine);
    std::thread::sleep(Duration::from_millis(500));

    let sought = Instant::now();
    engine.send(Command::Seek(Duration::from_millis(8_900)));
    let reached_nine = loop {
        let report = engine
            .events()
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        if let Event::Position(position) = report.event {
            assert_eq!(
                engine.is_outdated(&report),
                position < Duration::from_secs(8)
            );
            if position >= Duration::from_secs(9) {
                break sought.elapsed();
            }
        }
    };
    assert!(
        reached_nine < Duration::from_millis(400),
        "{reached_nine:?}"
    );
}

#[test]
#[ignore = "needs an audio device"]
fn songs_renamed_while_playing_can_still_be_reached() {
    let folder = tempfile::tempdir().unwrap();
    let mut engine = Engine::start().unwrap();
    let songs = [
        track(folder.path(), "a.wav", 2.0),
        track(folder.path(), "b.wav", 0.5),
    ];
    let [first, second] = songs.clone();
    play(&mut engine, first, second);
    wait_until_playing(&engine);
    for song in songs {
        let to = song.path.with_extension("renamed.wav");
        std::fs::rename(&song.path, &to).unwrap();
        engine.send(Command::Rename {
            from: song.path,
            to,
        });
    }
    engine.send(Command::Seek(Duration::from_millis(1500)));
    wait_for(&engine, &Event::AdvancedToNext);
    wait_for(&engine, &Event::Finished);
}

#[test]
#[ignore = "needs an audio device"]
fn a_faster_speed_shortens_songs_but_not_their_positions() {
    let folder = tempfile::tempdir().unwrap();
    let mut engine = Engine::start().unwrap();
    engine.send(Command::SetEffects(at_speed(2.0)));
    let started = Instant::now();
    play(
        &mut engine,
        track(folder.path(), "a.wav", 4.0),
        track(folder.path(), "b.wav", 2.0),
    );
    std::thread::sleep(Duration::from_millis(1_250));
    engine.send(Command::SetEffects(at_speed(1.0)));
    engine.send(Command::SetEffects(at_speed(2.0)));
    let mut latest = Duration::ZERO;
    let advanced = loop {
        match engine
            .events()
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .event
        {
            Event::Position(position) => latest = position,
            Event::AdvancedToNext => break started.elapsed().as_secs_f64(),
            event => panic!("unexpected {event:?}"),
        }
    };
    assert!((1.8..2.5).contains(&advanced), "{advanced}");
    assert!((2.9..4.1).contains(&latest.as_secs_f64()), "{latest:?}");
    let second = wait_for(&engine, &Event::Finished).as_secs_f64();
    assert!((0.8..1.3).contains(&second), "{second}");
}

#[test]
#[ignore = "needs an audio device"]
fn the_next_song_can_change_until_the_last_moment() {
    let folder = tempfile::tempdir().unwrap();
    let [first, second, third] = [("a.wav", 1.0), ("b.wav", 3.0), ("c.wav", 0.5)]
        .map(|(name, seconds)| track(folder.path(), name, seconds));
    let mut engine = Engine::start().unwrap();
    play(&mut engine, first, second);
    std::thread::sleep(Duration::from_millis(800));
    engine.send(Command::SetNext(None));
    engine.send(Command::Pause);
    engine.send(Command::Resume);
    engine.send(Command::SetNext(Some(third)));
    wait_for(&engine, &Event::AdvancedToNext);
    let third = wait_for(&engine, &Event::Finished).as_secs_f64();
    assert!((0.4..0.8).contains(&third), "{third}");
}

#[test]
#[ignore = "needs an audio device"]
fn a_seek_past_the_end_goes_on_with_the_next_song() {
    let folder = tempfile::tempdir().unwrap();
    let mut engine = Engine::start().unwrap();
    play(
        &mut engine,
        track(folder.path(), "a.wav", 2.0),
        track(folder.path(), "b.wav", 0.3),
    );
    engine.send(Command::Seek(Duration::from_secs(5)));
    wait_for(&engine, &Event::AdvancedToNext);
    wait_for(&engine, &Event::Finished);
}

#[test]
#[ignore = "needs an audio device"]
fn stopping_after_a_song_leaves_the_next_one_waiting() {
    let folder = tempfile::tempdir().unwrap();
    let mut player = player_of(folder.path(), &[1, 2]);
    player.play_all(&[1, 2], None);
    player.stop_after_current(true);
    play_to_the_end(&mut player);
    assert_eq!(player.current().map(|song| song.id), Some(2));
    assert!(!player.stops_after_current());
}

#[test]
#[ignore = "needs an audio device"]
fn songs_that_cannot_be_read_are_passed_over() {
    let folder = tempfile::tempdir().unwrap();
    let mut player = player_of(folder.path(), &[1, 2, 3, 4]);
    for unreadable in ["2.wav", "3.wav"] {
        std::fs::remove_file(folder.path().join(unreadable)).unwrap();
    }
    player.play_all(&[1, 2, 3, 4], None);
    play_to_the_end(&mut player);
    assert_eq!(player.current().map(|song| song.id), Some(4));
}

fn player_of(folder: &Path, songs: &[i64]) -> Player {
    let song = |&id: &i64| {
        let file = track(folder, &format!("{id}.wav"), 1.0);
        let mut song = Track {
            id,
            path: file.path,
            ..Track::default()
        };
        song.audio.duration = file.duration;
        song
    };
    let catalog = Catalog::new(songs.iter().map(song).collect());
    let mut player = Player::new(Arc::new(catalog)).unwrap();
    player.set_volume(0.0);
    player
}

fn play_to_the_end(player: &mut Player) {
    let events = player.events();
    while player.is_playing() {
        let report = events
            .recv_timeout(Duration::from_secs(5))
            .expect("playback stalled");
        player.handle(&report.event);
    }
}
