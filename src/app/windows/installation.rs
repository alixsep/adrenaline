use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, ensure};

use super::command;
use crate::updates::ensure_it_starts;

const UNINSTALLER: &str = "Uninstall.exe";
/// Windows keeps a running program from being replaced, but not from being renamed.
const REPLACED: &str = "Adrenaline.old.exe";

/// How this copy came onto the computer, which decides how a new version does.
#[derive(Clone)]
pub enum Installation {
    Installed(PathBuf),
    Portable(PathBuf),
}

impl Installation {
    pub fn find() -> Option<Self> {
        let program = env::current_exe().ok()?;
        let folder = program.parent()?;
        let _ = fs::remove_file(folder.join(REPLACED));
        Some(match folder.join(UNINSTALLER).is_file() {
            true => Self::Installed(program),
            false => Self::Portable(program),
        })
    }

    pub fn program(&self) -> &Path {
        match self {
            Self::Installed(program) | Self::Portable(program) => program,
        }
    }

    /// The end of the name of its download.
    pub fn download(&self) -> String {
        let processor = match env::consts::ARCH {
            "aarch64" => "arm64",
            _ => "x64",
        };
        let kind = match self {
            Self::Installed(_) => "setup.exe",
            Self::Portable(_) => "portable.zip",
        };
        format!("-windows-{processor}-{kind}")
    }

    pub fn needs_password(&self) -> bool {
        false
    }

    /// The present program comes back unless the new one is there and starts.
    pub fn install(&self, download: &Path, version: &str) -> anyhow::Result<()> {
        let program = self.program();
        let replaced = program.with_file_name(REPLACED);
        let _ = fs::remove_file(&replaced);
        fs::rename(program, &replaced)?;
        let put_in_place = match self {
            Self::Installed(_) => run_setup(download),
            Self::Portable(_) => unpack(download, program),
        };
        let installed = put_in_place.and_then(|()| ensure_it_starts(program, version));
        if installed.is_err() {
            let _ = fs::remove_file(program);
            fs::rename(&replaced, program)?;
        }
        installed
    }
}

fn run_setup(setup: &Path) -> anyhow::Result<()> {
    let finished = command(setup).arg("/S").status()?;
    ensure!(finished.success(), "the installer did not finish");
    Ok(())
}

fn unpack(archive: &Path, program: &Path) -> anyhow::Result<()> {
    let folder = archive.with_extension("unpacked");
    fs::create_dir_all(&folder)?;
    let system = env::var_os("SystemRoot").context("Windows was not found")?;
    let unpacked = command(&Path::new(&system).join("System32/tar.exe"))
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(&folder)
        .status()?;
    ensure!(unpacked.success(), "the download could not be unpacked");
    let name = archive.file_name().unwrap_or_default().to_string_lossy();
    let inside = folder.join(name.trim_end_matches("-portable.zip"));
    fs::copy(inside.join("Adrenaline.exe"), program)?;
    Ok(fs::remove_dir_all(folder)?)
}
