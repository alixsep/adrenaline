use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

static FORBIDDEN_IN_NAMES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"[\\/:?%*|"<>_]+"#).unwrap());

/// A file in the making, which is gone again unless it takes its final place.
pub struct Staged {
    path: PathBuf,
}

impl Staged {
    pub fn beside(target: &Path) -> io::Result<Self> {
        let folder = target.parent().ok_or(ErrorKind::InvalidInput)?;
        fs::create_dir_all(folder)?;
        let extension = target.extension().unwrap_or_default().to_string_lossy();
        let name = format!(".adrenaline-{:016x}.{extension}", fastrand::u64(..));
        Ok(Self {
            path: folder.join(name),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn replace(&self, target: &Path) -> io::Result<()> {
        fs::rename(&self.path, target)
    }

    /// Fails when there is a file already, and never touches it.
    pub fn place(&self, target: &Path) -> io::Result<()> {
        File::create_new(target)?;
        self.replace(target).inspect_err(|_| {
            let _ = fs::remove_file(target);
        })
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Whether both names lead to one file because the drive ignores capitals, as Windows drives do.
pub fn only_respells(one: &Path, other: &Path) -> bool {
    let lowercase = |path: &Path| path.to_string_lossy().to_lowercase();
    one != other
        && lowercase(one) == lowercase(other)
        && same_file::is_same_file(one, other).unwrap_or_default()
}

pub fn is_same_folder(one: &Path, other: &Path) -> bool {
    one == other || same_file::is_same_file(one, other).unwrap_or_default()
}

pub fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

pub fn safe_filename(text: &str) -> String {
    let visible: String = text
        .chars()
        .filter(|&c| !c.is_control() && !is_invisible(c))
        .collect();
    let replaced = FORBIDDEN_IN_NAMES.replace_all(&visible, "_");
    match replaced.trim() {
        "" => "Unknown".to_owned(),
        name => name.to_owned(),
    }
}

fn is_invisible(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

pub fn copy_name(filename: &str, copy: u32) -> String {
    match filename.rsplit_once('.') {
        Some((stem, extension)) => format!("{stem} ({copy}).{extension}"),
        None => format!("{filename} ({copy})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filenames_are_portable_and_never_empty() {
        assert_eq!(safe_filename("AC/DC: Live?*"), "AC_DC_ Live_");
        assert_eq!(safe_filename("zero\u{200b}width"), "zerowidth");
        assert_eq!(safe_filename("P.I.M.P."), "P.I.M.P.");
        assert_eq!(safe_filename(" \u{200b} "), "Unknown");
    }
}
