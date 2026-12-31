use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

const SEPARATOR: &str = "/";

/// How the database names files. A shared library names those on its own drive by the way from its folder to them,
/// because every system and computer can reach the drive under another path.
#[derive(Debug, Clone, Default)]
pub struct Anchor(Option<Place>);

#[derive(Debug, Clone)]
struct Place {
    drive: PathBuf,
    folder: PathBuf,
}

impl Anchor {
    pub fn beside(database: &Path) -> Self {
        Self(database.parent().and_then(|folder| {
            Some(Place {
                drive: top_of_drive(folder)?,
                folder: folder.to_owned(),
            })
        }))
    }

    #[cfg(test)]
    pub fn on_drive(drive: &Path, folder: &Path) -> Self {
        Self(Some(Place {
            drive: drive.to_owned(),
            folder: folder.to_owned(),
        }))
    }

    pub fn is_set(&self) -> bool {
        self.0.is_some()
    }

    pub fn holds(&self, path: &Path) -> bool {
        let place = self.0.as_ref();
        place.is_some_and(|place| path.starts_with(&place.drive))
    }

    pub fn stored(&self, path: &Path) -> Vec<u8> {
        match &self.0 {
            Some(place) if self.holds(path) => way_from(&way_between(&place.folder, path)),
            _ => path.as_os_str().as_encoded_bytes().to_vec(),
        }
    }

    pub fn path(&self, stored: Vec<u8>) -> PathBuf {
        let path = from_bytes(stored);
        match &self.0 {
            Some(place) if !is_from_the_top_of_a_system(&path) => follow(&place.folder, &path),
            _ => path,
        }
    }
}

/// Written the same way on every system.
pub(super) fn way_from(way: &Path) -> Vec<u8> {
    let names: Vec<_> = way.iter().map(|name| name.as_encoded_bytes()).collect();
    names.join(SEPARATOR.as_bytes())
}

fn way_between(folder: &Path, file: &Path) -> PathBuf {
    let shared = folder.iter().zip(file.iter());
    let shared = shared.take_while(|(one, other)| one == other).count();
    let up = folder.iter().skip(shared).map(|_| OsStr::new(".."));
    up.chain(file.iter().skip(shared)).collect()
}

pub(super) fn follow(folder: &Path, way: &Path) -> PathBuf {
    let mut path = folder.to_owned();
    for step in way.components() {
        match step {
            Component::ParentDir => {
                path.pop();
            }
            step => path.push(step),
        }
    }
    path
}

/// Also recognises paths of another system, such as C:\Music on Linux.
fn is_from_the_top_of_a_system(path: &Path) -> bool {
    match path.as_os_str().as_encoded_bytes() {
        [b'/' | b'\\', ..] => true,
        [drive, b':', ..] => drive.is_ascii_alphabetic(),
        _ => false,
    }
}

#[cfg(unix)]
pub(super) fn from_bytes(bytes: Vec<u8>) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    std::ffi::OsString::from_vec(bytes).into()
}

#[cfg(not(unix))]
pub(super) fn from_bytes(bytes: Vec<u8>) -> PathBuf {
    String::from_utf8_lossy(&bytes).into_owned().into()
}

#[cfg(unix)]
fn top_of_drive(folder: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let device = |folder: &Path| folder.metadata().ok().map(|metadata| metadata.dev());
    let own = device(folder)?;
    let on_same_drive = folder
        .ancestors()
        .take_while(|above| device(above) == Some(own));
    on_same_drive.last().map(Path::to_owned)
}

#[cfg(not(unix))]
fn top_of_drive(folder: &Path) -> Option<PathBuf> {
    folder.ancestors().last().map(Path::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor(drive: &str, folder: &str) -> Anchor {
        Anchor::on_drive(Path::new(drive), Path::new(folder))
    }

    #[test]
    fn files_are_found_however_a_computer_reaches_the_library() {
        let one = anchor("/mnt/disk", "/mnt/disk/Music/Lib");
        let song = Path::new("/mnt/disk/Music/Songs/Beyoncé - Halo.mp3");
        let stored = one.stored(song);
        assert_eq!(stored, "../Songs/Beyoncé - Halo.mp3".as_bytes());
        assert_eq!(one.path(stored.clone()), song);
        assert_eq!(
            one.path(one.stored(Path::new("/mnt/disk"))),
            Path::new("/mnt/disk")
        );

        let other = anchor("/media/nas", "/media/nas/Lib");
        let there = Path::new("/media/nas/Songs/Beyoncé - Halo.mp3");
        assert_eq!(other.path(stored), there);

        for elsewhere in ["/home/me/a.mp3", r"C:\Music\a.mp3"] {
            let stored = one.stored(Path::new(elsewhere));
            assert_eq!(stored, elsewhere.as_bytes());
            assert_eq!(other.path(stored), Path::new(elsewhere));
        }
    }
}
