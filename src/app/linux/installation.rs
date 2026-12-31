use std::env;
use std::fs::{self, Permissions};
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use adrenaline::files::Staged;
use anyhow::{Context, bail, ensure};

use super::RUNNING;
use crate::updates::ensure_it_starts;

/// Written into the packages by `packaging/linux/package.sh`. Those of a distribution do not have it, since it
/// brings the updates itself.
const PACKAGE: &str = "lib/adrenaline/package";
const NOT_ALLOWED: i32 = 126;
const NOBODY_TO_ASK: i32 = 127;

/// How this copy came onto the computer, which decides how a new version does.
#[derive(Clone)]
pub enum Installation {
    AppImage(PathBuf),
    Package { program: PathBuf, format: String },
    Program(PathBuf),
}

impl Installation {
    /// Nothing when someone else takes care of updates, or the program may not be replaced.
    pub fn find() -> Option<Self> {
        if let Some(image) = appimage() {
            return is_writable(image.parent()?).then_some(Self::AppImage(image));
        }
        let program = RUNNING.get()?.clone();
        let folder = program.parent()?;
        if let Ok(format) = fs::read_to_string(folder.parent()?.join(PACKAGE)) {
            let format = format.trim().to_owned();
            return Some(Self::Package { program, format });
        }
        is_writable(folder).then_some(Self::Program(program))
    }

    pub fn program(&self) -> &Path {
        match self {
            Self::AppImage(program) | Self::Program(program) | Self::Package { program, .. } => {
                program
            }
        }
    }

    /// The end of the name of its download.
    pub fn download(&self) -> String {
        let extension = match self {
            Self::AppImage(_) => "AppImage",
            Self::Package { format, .. } => format,
            Self::Program(_) => "tar.gz",
        };
        format!("-linux-{}.{extension}", env::consts::ARCH)
    }

    pub fn needs_password(&self) -> bool {
        matches!(self, Self::Package { .. })
    }

    pub fn install(&self, download: &Path, version: &str) -> anyhow::Result<()> {
        match self {
            Self::AppImage(image) => replace(image, download, version),
            Self::Program(program) => {
                let folder = download.with_extension("unpacked");
                unpack(download, &folder)?;
                let name = download.file_name().unwrap_or_default().to_string_lossy();
                let inside = folder.join(name.trim_end_matches(".tar.gz"));
                let replaced = replace(program, &inside.join("bin/adrenaline"), version);
                fs::remove_dir_all(folder)?;
                replaced
            }
            Self::Package { program, format } => {
                install_package(format, download)?;
                ensure_it_starts(program, version)
            }
        }
    }
}

/// The AppImage this runs from. Programs started by another AppImage inherit its variables.
pub fn appimage() -> Option<PathBuf> {
    let mounted = PathBuf::from(env::var_os("APPDIR")?);
    let program = RUNNING.get()?;
    let is_own = !mounted.as_os_str().is_empty() && program.starts_with(mounted);
    is_own.then(|| env::var_os("APPIMAGE").map(PathBuf::from))?
}

fn is_writable(folder: &Path) -> bool {
    let Ok(folder) = std::ffi::CString::new(folder.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: the path ends with a zero and is only read.
    unsafe { libc::access(folder.as_ptr(), libc::W_OK) == 0 }
}

/// The program stays complete at every moment, because the new one takes its place in a single step.
fn replace(program: &Path, new: &Path, version: &str) -> anyhow::Result<()> {
    let staged = Staged::beside(program)?;
    fs::copy(new, staged.path())?;
    fs::set_permissions(staged.path(), Permissions::from_mode(0o755))?;
    fs::File::open(staged.path())?.sync_all()?;
    ensure_it_starts(staged.path(), version)?;
    Ok(staged.replace(program)?)
}

fn unpack(archive: &Path, folder: &Path) -> anyhow::Result<()> {
    fs::create_dir_all(folder)?;
    let unpacked = Command::new("tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(folder)
        .status()?;
    ensure!(unpacked.success(), "the download could not be unpacked");
    Ok(())
}

fn install_package(format: &str, package: &Path) -> anyhow::Result<()> {
    let ways: &[&[&str]] = match format {
        "deb" => &[&[
            "apt-get",
            "install",
            "--yes",
            "--option=DPkg::Lock::Timeout=120",
        ]],
        "rpm" => &[
            &[
                "zypper",
                "--non-interactive",
                "install",
                "--allow-unsigned-rpm",
            ],
            &["dnf", "install", "--assumeyes"],
        ],
        _ => &[&["pacman", "--upgrade", "--noconfirm"]],
    };
    let way = ways.iter().find(|way| is_installed(way[0]));
    let way = way.context("no program to install packages was found")?;
    let installed = Command::new("pkexec").args(*way).arg(package).output();
    let installed = match installed {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            bail!("this system has no way to ask for your password")
        }
        installed => installed?,
    };
    match installed.status.code() {
        Some(0) => Ok(()),
        Some(NOT_ALLOWED) => bail!("the password was not given"),
        Some(NOBODY_TO_ASK) => bail!("this system could not ask for your password"),
        _ => {
            let reason = String::from_utf8_lossy(&installed.stderr);
            let last = reason.lines().rev().find(|line| !line.trim().is_empty());
            bail!("{} said “{}”", way[0], last.unwrap_or("no reason").trim())
        }
    }
}

fn is_installed(program: &str) -> bool {
    let folders = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&folders).any(|folder| folder.join(program).is_file())
}
