use auto_launch::{AutoLaunch, AutoLaunchBuilder, Result, WindowsEnableMode};

use crate::system;

pub const IN_TRAY: &str = "--in-tray";

pub fn starts_in_tray() -> bool {
    std::env::args().any(|argument| argument == IN_TRAY)
}

pub fn is_on() -> bool {
    entry().is_ok_and(|entry| entry.is_enabled().unwrap_or_default())
}

pub fn turn_on() -> Result<()> {
    entry()?.enable()
}

pub fn toggle() -> Result<()> {
    let entry = entry()?;
    match entry.is_enabled()? {
        true => entry.disable(),
        false => entry.enable(),
    }
}

fn entry() -> Result<AutoLaunch> {
    let program = system::program()?;
    AutoLaunchBuilder::new()
        .set_app_name("Adrenaline")
        .set_app_path(&program.to_string_lossy())
        .set_windows_enable_mode(WindowsEnableMode::CurrentUser)
        .set_args(&[IN_TRAY])
        .build()
}
