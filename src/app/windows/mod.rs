mod installation;
mod media_controls;
mod notification;
mod tray;

use std::fs::{self, File};
use std::os::windows::io::IntoRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;

use interprocess::local_socket::traits::{ListenerExt, Stream as _};
use interprocess::local_socket::{GenericNamespaced, ListenerOptions, Stream, ToNsName};
use slint::winit_030::winit::platform::windows::{IconExtWindows, WindowExtWindows};
use slint::winit_030::winit::window::{Icon, Window};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Console::{STD_ERROR_HANDLE, SetStdHandle};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::core::w;

use crate::errors::report;
use crate::session::{self, Session, with_session};

pub use installation::Installation;
pub use media_controls::MediaControls;
pub use notification::notify;
pub use tray::TrayIcon;

/// The number build.rs gives the icon inside the program.
const ICON: u16 = 1;
const ERRORS: &str = "errors.txt";

pub fn prepare() -> anyhow::Result<()> {
    // A program with a window has no console, so errors go to a file.
    let folders = session::directories()?;
    fs::create_dir_all(folders.cache_dir())?;
    let errors = File::options()
        .create(true)
        .append(true)
        .open(folders.cache_dir().join(ERRORS))?;
    // SAFETY: the handle was given up by the file, so it stays open until the program ends.
    unsafe { SetStdHandle(STD_ERROR_HANDLE, HANDLE(errors.into_raw_handle()))? };
    Ok(())
}

/// Lets the taskbar and the media overlay recognise the program.
pub fn name_program() -> anyhow::Result<()> {
    // SAFETY: the name is a constant that ends with a zero.
    unsafe { SetCurrentProcessExplicitAppUserModelID(w!("Adrenaline"))? };
    Ok(())
}

/// Two copies would write to the same library, so a second start only opens the first one.
pub fn open_running_copy() -> bool {
    let Ok(name) = "adrenaline".to_ns_name::<GenericNamespaced>() else {
        return false;
    };
    if Stream::connect(name.clone()).is_ok() {
        return true;
    }
    if let Some(starts) = report(
        "single copy",
        ListenerOptions::new().name(name).create_sync(),
    ) {
        thread::spawn(move || {
            for _ in starts.incoming() {
                with_session(Session::show_window);
            }
        });
    }
    false
}

pub fn program() -> std::io::Result<PathBuf> {
    std::env::current_exe()
}

/// Keeps a console from flashing up.
pub fn command(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW.0);
    command
}

pub fn show_icon(window: &Window) {
    if let Some(icon) = report("icon", Icon::from_resource(ICON, None)) {
        window.set_window_icon(Some(icon.clone()));
        window.set_taskbar_icon(Some(icon));
    }
}
