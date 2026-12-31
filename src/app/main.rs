#![windows_subsystem = "windows"]

mod autostart;
mod browsing;
mod checkup;
mod covers;
mod dialogs;
mod editor;
mod errors;
mod inbox;
mod library;
mod menus;
mod player;
mod playlists;
mod preferences;
mod question;
mod rules;
mod session;
mod share;
mod statistics;
#[cfg_attr(windows, path = "windows/mod.rs")]
#[cfg_attr(not(windows), path = "linux/mod.rs")]
mod system;
mod task;
mod touchpad;
mod tray;
mod undo;
mod updates;
mod window;
mod wording;

use std::time::{Duration, Instant};

use adrenaline_ui::*;

const LONGEST_ENDING: Duration = Duration::from_secs(20);
const BETWEEN_TRIES: Duration = Duration::from_millis(100);

fn main() -> anyhow::Result<()> {
    if std::env::args().any(|argument| argument == "--version") {
        println!("{}", updates::name_and_version(updates::VERSION));
        return Ok(());
    }
    system::prepare()?;
    if is_running_already() {
        return Ok(());
    }
    let app = App::new()?;
    system::name_program()?;
    let Some(session) = session::start(&app)? else {
        return Ok(());
    };
    if autostart::starts_in_tray() && session.is_in_tray() {
        session.hide_texture(true);
    } else {
        session.open_window();
    }
    let ended = slint::run_event_loop_until_quit();
    session.close();
    session.start_again_if_updated();
    Ok(ended?)
}

/// After an update the copy before this one is only just ending, so that is waited for.
fn is_running_already() -> bool {
    let started = Instant::now();
    while system::open_running_copy() {
        if !updates::is_restarted() || started.elapsed() > LONGEST_ENDING {
            return true;
        }
        std::thread::sleep(BETWEEN_TRIES);
    }
    false
}
