use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;
use ureq::Error as RequestError;

use crate::library::store::Store;
use crate::online::agent;

pub const TOKEN_PAGE: &str = "https://listenbrainz.org/settings/";

const SERVICE: &str = "https://api.listenbrainz.org/1";
const REJECTED: u16 = 400;
const SIGNED_OUT: u16 = 401;
const BATCH: usize = 100;
const LONGEST_NEEDED: Duration = Duration::from_secs(4 * 60);
/// ListenBrainz allows one request a second.
const PAUSE: Duration = Duration::from_millis(1100);

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub user: String,
    pub token: String,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Account({})", self.user)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishedListen {
    pub started: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Duration,
}

#[derive(Debug, Error)]
pub enum DeliveryError {
    #[error("ListenBrainz no longer accepts the token")]
    SignedOut,
    #[error(transparent)]
    Request(RequestError),
    #[error(transparent)]
    Database(#[from] rusqlite::Error),
}

#[derive(Deserialize)]
struct Validation {
    valid: bool,
    user_name: Option<String>,
}

/// ListenBrainz asks players to send only songs heard halfway or for 4 minutes.
pub fn accepts(listened: Duration, duration: Duration) -> bool {
    listened >= (duration / 2).min(LONGEST_NEEDED)
}

pub fn sign_in(token: &str) -> Result<Option<Account>, RequestError> {
    let answer: Validation = agent()
        .get(format!("{SERVICE}/validate-token"))
        .header("Authorization", format!("Token {token}"))
        .call()?
        .body_mut()
        .read_json()?;
    let user = answer.user_name.filter(|_| answer.valid);
    Ok(user.map(|user| Account {
        user,
        token: token.to_owned(),
    }))
}

/// Listens stay in the library until ListenBrainz has them, so none is lost without a connection.
pub fn send_waiting(store: &Store, account: &Account) -> Result<(), DeliveryError> {
    deliver(store, PAUSE, |listens| {
        agent()
            .post(format!("{SERVICE}/submit-listens"))
            .header("Authorization", format!("Token {}", account.token))
            .send_json(submission(listens))
            .map(drop)
    })
}

/// One listen the server refuses would hold back its whole batch, so a refused batch is sent one by one.
fn deliver(
    store: &Store,
    pause: Duration,
    send: impl Fn(&[FinishedListen]) -> Result<(), RequestError>,
) -> Result<(), DeliveryError> {
    let mut size = BATCH;
    loop {
        let (ids, listens): (Vec<i64>, Vec<FinishedListen>) =
            store.unsent_listens(size)?.into_iter().unzip();
        if listens.is_empty() {
            return Ok(());
        }
        match send(&listens) {
            Ok(()) => store.forget_unsent_listens(&ids)?,
            Err(RequestError::StatusCode(REJECTED)) if listens.len() > 1 => size = 1,
            Err(RequestError::StatusCode(REJECTED)) => store.forget_unsent_listens(&ids)?,
            Err(RequestError::StatusCode(SIGNED_OUT)) => return Err(DeliveryError::SignedOut),
            Err(error) => return Err(DeliveryError::Request(error)),
        }
        std::thread::sleep(pause);
    }
}

fn submission(listens: &[FinishedListen]) -> Value {
    let payload: Vec<Value> = listens.iter().map(described).collect();
    json!({ "listen_type": "import", "payload": payload })
}

fn described(listen: &FinishedListen) -> Value {
    let mut track = json!({
        "artist_name": listen.artist,
        "track_name": listen.title,
        "additional_info": { "duration_ms": listen.duration.as_millis() as u64 },
    });
    if !listen.album.is_empty() {
        track["release_name"] = listen.album.as_str().into();
    }
    json!({ "listened_at": listen.started, "track_metadata": track })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[test]
    fn listens_wait_until_they_are_accepted_and_a_refused_one_holds_nothing_back() {
        let store = Store::in_memory().unwrap();
        for title in ["One", "Refused", "Three"] {
            let listen = FinishedListen {
                started: 1_700_000_000,
                title: title.into(),
                artist: "Band".into(),
                album: String::new(),
                duration: Duration::from_secs(200),
            };
            store.add_unsent_listen(&listen).unwrap();
        }
        let waiting = || store.unsent_listens(BATCH).unwrap().len();

        for (status, is_signed_out) in [(503, false), (SIGNED_OUT, true)] {
            let failed = deliver(&store, Duration::ZERO, |_| {
                Err(RequestError::StatusCode(status))
            });
            assert_eq!(
                matches!(failed, Err(DeliveryError::SignedOut)),
                is_signed_out
            );
            assert_eq!(waiting(), 3);
        }

        let accepted = RefCell::new(Vec::new());
        deliver(&store, Duration::ZERO, |listens| {
            if listens.iter().any(|listen| listen.title == "Refused") {
                return Err(RequestError::StatusCode(REJECTED));
            }
            let titles = listens.iter().map(|listen| listen.title.clone());
            accepted.borrow_mut().extend(titles);
            Ok(())
        })
        .unwrap();
        assert_eq!(*accepted.borrow(), ["One", "Three"]);
        assert_eq!(waiting(), 0);
    }
}
