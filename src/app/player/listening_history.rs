use std::rc::Rc;

use adrenaline::domain::listen::Listen;
use adrenaline::domain::listen::Outcome;
use adrenaline::domain::track::Track;
use adrenaline::listenbrainz::{self, DeliveryError, FinishedListen, TOKEN_PAGE};
use slint::ComponentHandle;

use crate::errors::report;
use crate::preferences::open_in_browser;
use crate::session::{Session, with_session};
use crate::{App, ListeningHistory};

impl Session {
    pub fn record_listens(&self, listens: &[Listen]) {
        for listen in listens {
            let song = listen.song.and_then(|id| self.catalog().get(id).cloned());
            let Some(song) = song else { continue };
            self.with_store("listen", |store| store.record_listen(&song.path, listen));
            self.add_to_listening_history(&song, listen);
            self.show_changed(&[song.id], |song| match listen.outcome {
                Outcome::Played => {
                    song.statistics.play_count += 1;
                    song.statistics.last_played = Some(listen.started);
                }
                Outcome::Skipped => song.statistics.skip_count += 1,
                Outcome::BrokenOff => {}
            });
        }
        if !listens.is_empty() {
            self.refresh_statistics();
        }
    }

    pub fn connect_listening_history(self: &Rc<Self>, app: &App) {
        let page = app.global::<ListeningHistory>();
        page.on_open_token_page(|| open_in_browser(TOKEN_PAGE));
        page.on_disconnect(self.on(|session| {
            session.with_store("listens", |store| store.forget_all_unsent_listens());
            session.change_settings(|settings| settings.listenbrainz = None);
        }));
        page.on_connect(
            self.on_text(|session, token| session.sign_in_to_listenbrainz(token.trim().to_owned())),
        );
        self.send_listens();
    }

    fn sign_in_to_listenbrainz(&self, token: String) {
        if token.is_empty() {
            return;
        }
        self.set_connecting(true);
        std::thread::spawn(move || {
            let answer = report("ListenBrainz", listenbrainz::sign_in(&token));
            with_session(move |session| {
                session.set_connecting(false);
                match answer {
                    Some(Some(account)) => {
                        session.notify(&format!("Connected as {}", account.user));
                        session.change_settings(|settings| settings.listenbrainz = Some(account));
                        if let Some(app) = session.app.upgrade() {
                            app.global::<ListeningHistory>().set_token("".into());
                        }
                    }
                    Some(None) => session.notify("ListenBrainz does not know this token"),
                    None => session.notify("ListenBrainz does not answer right now"),
                }
            });
        });
    }

    fn set_connecting(&self, is_connecting: bool) {
        if let Some(app) = self.app.upgrade() {
            app.global::<ListeningHistory>()
                .set_connecting(is_connecting);
        }
    }

    pub fn add_to_listening_history(&self, song: &Track, listen: &Listen) {
        let is_described = !song.tags.title.is_empty() && !song.tags.artists.is_empty();
        let is_accepted = listenbrainz::accepts(listen.listened, song.audio.duration);
        if self.settings.borrow().listenbrainz.is_none() || !is_described || !is_accepted {
            return;
        }
        let listen = FinishedListen {
            started: listen.started,
            title: song.tags.title.clone(),
            artist: song.tags.artists.join(", "),
            album: song.tags.album.clone(),
            duration: song.audio.duration,
        };
        self.with_store("listens", |store| store.add_unsent_listen(&listen));
        self.send_listens();
    }

    fn send_listens(&self) {
        let Some(account) = self.settings.borrow().listenbrainz.clone() else {
            return;
        };
        if self.is_sending_listens.replace(true) {
            return;
        }
        let library = self.library();
        std::thread::spawn(move || {
            let sent = library
                .store()
                .map_err(DeliveryError::from)
                .and_then(|store| listenbrainz::send_waiting(&store, &account));
            with_session(move |session| {
                session.is_sending_listens.set(false);
                let is_same_account =
                    session.settings.borrow().listenbrainz.as_ref() == Some(&account);
                if matches!(sent, Err(DeliveryError::SignedOut)) && is_same_account {
                    session.change_settings(|settings| settings.listenbrainz = None);
                    session.notify(
                        "ListenBrainz no longer accepts your token. Connect again in Settings",
                    );
                }
                report("listens", sent);
            });
        });
    }
}
