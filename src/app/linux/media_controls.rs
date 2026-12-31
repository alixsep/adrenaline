use std::rc::Rc;
use std::time::Duration;

use adrenaline::domain::queue::Repeat;
use adrenaline::domain::track::Track;
use adrenaline::playback::effects::{FASTEST, SLOWEST};
use adrenaline::playback::player::Player;
use mpris_server::{LoopStatus, Metadata, PlaybackStatus, Time, TrackId, zbus};
use slint::spawn_local;
use url::Url;

use crate::session::Session;

pub const NAME: &str = "adrenaline";

pub type MediaControls = Rc<mpris_server::Player>;

/// Two copies would write to the same library, so a second start only opens the first one.
pub fn open_running_copy() -> bool {
    let ask = async {
        zbus::Connection::session()
            .await?
            .call_method(
                Some(format!("org.mpris.MediaPlayer2.{NAME}")),
                "/org/mpris/MediaPlayer2",
                Some("org.mpris.MediaPlayer2"),
                "Raise",
                &(),
            )
            .await
    };
    zbus::block_on(ask).is_ok()
}

impl Session {
    pub fn publish_media_controls(self: &Rc<Self>) {
        let session = self.clone();
        let published = spawn_local(async move {
            let controls = mpris_server::Player::builder(NAME)
                .identity("Adrenaline")
                .desktop_entry(NAME)
                .can_raise(true)
                .can_play(true)
                .can_pause(true)
                .can_go_next(true)
                .can_go_previous(true)
                .can_seek(true)
                .minimum_rate(SLOWEST.into())
                .maximum_rate(FASTEST.into())
                .build()
                .await;
            match controls {
                Ok(controls) => session.use_media_controls(Rc::new(controls)),
                Err(error) => eprintln!("media keys: {error}"),
            }
        });
        if let Err(error) = published {
            eprintln!("media keys: {error}");
        }
    }

    fn use_media_controls(self: &Rc<Self>, controls: MediaControls) {
        let on = |action: fn(&mut Player)| {
            let session = self.clone();
            move |_: &mpris_server::Player| session.control(action)
        };
        let session = self.clone();
        controls.connect_play_pause(move |_| session.play_or_pause());
        controls.connect_raise({
            let session = self.clone();
            move |_| session.show_window()
        });
        controls.connect_next(on(Player::skip_forward));
        controls.connect_previous(on(Player::skip_backward));
        let keep_playing = |plays: bool| {
            let session = self.clone();
            move |_: &mpris_server::Player| session.keep_playing(plays)
        };
        controls.connect_play(keep_playing(true));
        controls.connect_pause(keep_playing(false));
        controls.connect_stop(keep_playing(false));
        let session = self.clone();
        controls.connect_set_position(move |_, _, position| {
            session.control(|player| player.seek(to_duration(position)));
        });
        let session = self.clone();
        controls.connect_set_rate(move |_, rate| {
            session.change_effects(|effects| effects.set_speed(rate as f32));
        });
        let session = self.clone();
        controls.connect_seek(move |_, offset| {
            session.control(|player| {
                let target =
                    Time::from_micros(player.position().as_micros() as i64 + offset.as_micros());
                player.seek(to_duration(target));
            });
        });
        let run = controls.run();
        if let Err(error) = spawn_local(run) {
            eprintln!("media keys: {error}");
        }
        *self.media_controls.borrow_mut() = Some(controls);
        self.describe_to_desktop();
        self.show_playback();
    }

    pub fn describe_to_desktop(&self) {
        let Some(controls) = self.media_controls.borrow().clone() else {
            return;
        };
        let metadata = self
            .player
            .borrow()
            .current()
            .map(|track| self.describe(track))
            .unwrap_or_default();
        let _ = spawn_local(async move { controls.set_metadata(metadata).await });
    }

    fn describe(&self, track: &Track) -> Metadata {
        let mut metadata = Metadata::builder()
            .title(track.tags.title.as_str())
            .artist(track.tags.artists.iter().map(String::as_str))
            .album(track.tags.album.as_str())
            .length(Time::from_micros(track.audio.duration.as_micros() as i64));
        if let Ok(id) = TrackId::try_from(format!("/adrenaline/track/{}", track.id)) {
            metadata = metadata.trackid(id);
        }
        if let Some(cover) = self
            .covers
            .file_of(track)
            .and_then(|file| Url::from_file_path(file).ok())
        {
            metadata = metadata.art_url(cover);
        }
        metadata.build()
    }

    pub fn show_playback_to_desktop(&self) {
        let Some(controls) = self.media_controls.borrow().clone() else {
            return;
        };
        let player = self.player.borrow();
        let status = match (player.is_playing(), player.current()) {
            (true, _) => PlaybackStatus::Playing,
            (false, Some(_)) => PlaybackStatus::Paused,
            (false, None) => PlaybackStatus::Stopped,
        };
        let repeat = match player.repeat() {
            Repeat::Off => LoopStatus::None,
            Repeat::All => LoopStatus::Playlist,
            Repeat::One => LoopStatus::Track,
        };
        let shuffled = player.is_shuffled();
        let rate = f64::from(player.speed());
        controls.set_position(Time::from_micros(player.position().as_micros() as i64));
        let is_current = controls.playback_status() == status
            && controls.loop_status() == repeat
            && controls.shuffle() == shuffled
            && controls.rate() == rate;
        if is_current {
            return;
        }
        let _ = spawn_local(async move {
            controls.set_playback_status(status).await?;
            controls.set_loop_status(repeat).await?;
            controls.set_shuffle(shuffled).await?;
            controls.set_rate(rate).await
        });
    }
}

fn to_duration(time: Time) -> Duration {
    Duration::from_micros(time.as_micros().max(0) as u64)
}
