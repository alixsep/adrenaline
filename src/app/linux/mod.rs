mod installation;
mod media_controls;
mod notification;
mod tray;

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use signal_hook::consts::{SIGINT, SIGTERM};
use signal_hook::iterator::Signals;
use slint::winit_030::winit::window::Window;

pub use installation::Installation;
pub use media_controls::{MediaControls, open_running_copy};
pub use notification::notify;
pub use tray::TrayIcon;

const RETURN_TO_SYSTEM_ABOVE: i32 = 128 * 1024;

/// Found out at the start, because Linux forgets it once a new version takes the place of the running one.
static RUNNING: OnceLock<PathBuf> = OnceLock::new();

pub fn prepare() -> anyhow::Result<()> {
    let _ = RUNNING.set(std::env::current_exe()?);
    return_large_buffers_to_the_system();
    let mut signals = Signals::new([SIGINT, SIGTERM])?;
    std::thread::spawn(move || {
        for _ in signals.forever() {
            let _ = slint::quit_event_loop();
        }
    });
    Ok(())
}

/// Lets the desktop connect the window with its entry in the menu.
pub fn name_program() -> anyhow::Result<()> {
    Ok(slint::set_xdg_app_id(media_controls::NAME)?)
}

/// What to start to get another copy. An AppImage runs from a folder that only exists while it is open.
pub fn program() -> std::io::Result<PathBuf> {
    let running = || RUNNING.get().cloned().ok_or(ErrorKind::NotFound.into());
    installation::appimage().map_or_else(running, Ok)
}

pub fn command(program: &Path) -> Command {
    Command::new(program)
}

/// The desktop entry already names the icon.
pub fn show_icon(_: &Window) {}

#[cfg(target_env = "gnu")]
fn return_large_buffers_to_the_system() {
    // SAFETY: mallopt only changes allocator tuning and no other thread is running yet.
    unsafe { libc::mallopt(libc::M_MMAP_THRESHOLD, RETURN_TO_SYSTEM_ABOVE) };
}

#[cfg(not(target_env = "gnu"))]
fn return_large_buffers_to_the_system() {}
