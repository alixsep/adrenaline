use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::thread;
use std::time::Duration;

use adrenaline::domain::track::Track;
use adrenaline::playback::player::Player;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::Playback::MediaPlayer;
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType,
    PlaybackPositionChangeRequestedEventArgs as PositionAsked, SystemMediaTransportControls,
    SystemMediaTransportControlsButton as Button,
    SystemMediaTransportControlsButtonPressedEventArgs as ButtonPressed,
    SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::StorageFile;
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::core::{HSTRING, Ref, Result};

use crate::errors::report;
use crate::session::{Session, with_session};

pub struct MediaControls {
    controls: SystemMediaTransportControls,
    shown: Cell<Option<(MediaPlaybackStatus, u64)>>,
    /// Lends its controls, which work before any window is open. It never plays anything.
    _lender: MediaPlayer,
}

impl MediaControls {
    fn new() -> Result<Self> {
        let lender = MediaPlayer::new()?;
        lender.CommandManager()?.SetIsEnabled(false)?;
        let controls = lender.SystemMediaTransportControls()?;
        controls.SetIsEnabled(true)?;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsStopEnabled(true)?;
        controls.SetIsNextEnabled(true)?;
        controls.SetIsPreviousEnabled(true)?;
        controls.ButtonPressed(&TypedEventHandler::new(|_, pressed: Ref<ButtonPressed>| {
            press(pressed.ok()?.Button()?);
            Ok(())
        }))?;
        controls.PlaybackPositionChangeRequested(&TypedEventHandler::new(
            |_, asked: Ref<PositionAsked>| {
                let position = Duration::from(asked.ok()?.RequestedPlaybackPosition()?);
                with_session(move |session| session.control(|player| player.seek(position)));
                Ok(())
            },
        ))?;
        Ok(Self {
            controls,
            shown: Cell::default(),
            _lender: lender,
        })
    }

    fn show(
        &self,
        status: MediaPlaybackStatus,
        position: Duration,
        length: Duration,
    ) -> Result<()> {
        let shown = Some((status, position.as_secs()));
        if self.shown.replace(shown) == shown {
            return Ok(());
        }
        let timeline = SystemMediaTransportControlsTimelineProperties::new()?;
        timeline.SetEndTime(TimeSpan::from(length))?;
        timeline.SetMaxSeekTime(TimeSpan::from(length))?;
        timeline.SetPosition(TimeSpan::from(position))?;
        self.controls.SetPlaybackStatus(status)?;
        self.controls.UpdateTimelineProperties(&timeline)
    }
}

fn press(button: Button) {
    match button {
        Button::Play => with_session(|session| session.keep_playing(true)),
        Button::Pause | Button::Stop => with_session(|session| session.keep_playing(false)),
        Button::Next => with_session(|session| session.control(Player::skip_forward)),
        Button::Previous => with_session(|session| session.control(Player::skip_backward)),
        _ => {}
    }
}

fn describe(
    controls: &SystemMediaTransportControls,
    song: &Track,
    cover: Option<PathBuf>,
) -> Result<()> {
    let display = controls.DisplayUpdater()?;
    display.ClearAll()?;
    display.SetType(MediaPlaybackType::Music)?;
    let details = display.MusicProperties()?;
    details.SetTitle(&HSTRING::from(&song.tags.title))?;
    details.SetArtist(&HSTRING::from(song.tags.artists.join(", ")))?;
    details.SetAlbumTitle(&HSTRING::from(&song.tags.album))?;
    if let Some(cover) = cover {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(cover.as_path()))?.join()?;
        display.SetThumbnail(&RandomAccessStreamReference::CreateFromFile(&file)?)?;
    }
    display.Update()
}

impl Session {
    pub fn publish_media_controls(self: &Rc<Self>) {
        *self.media_controls.borrow_mut() = report("media keys", MediaControls::new());
        self.describe_to_desktop();
        self.show_playback();
    }

    pub fn describe_to_desktop(&self) {
        let player = self.player.borrow();
        let (Some(media), Some(song)) = (&*self.media_controls.borrow(), player.current()) else {
            return;
        };
        let (controls, song) = (media.controls.clone(), song.clone());
        let cover = self.covers.file_of(&song);
        thread::spawn(move || report("media keys", describe(&controls, &song, cover)));
    }

    pub fn show_playback_to_desktop(&self) {
        if let Some(media) = &*self.media_controls.borrow() {
            let player = self.player.borrow();
            let status = match (player.is_playing(), player.current()) {
                (true, _) => MediaPlaybackStatus::Playing,
                (false, Some(_)) => MediaPlaybackStatus::Paused,
                (false, None) => MediaPlaybackStatus::Stopped,
            };
            let length = player.current().map(|song| song.audio.duration);
            let shown = media.show(status, player.position(), length.unwrap_or_default());
            report("media keys", shown);
        }
    }
}
