use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::anchor::{Anchor, follow, from_bytes, way_from};

const MUSIC: &[u8] = b"music:";

/// Where this system finds music folders that others reach under another path, by their keys.
pub type Locations = BTreeMap<String, PathBuf>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicFolder {
    pub key: String,
    pub place: PathBuf,
    /// Whether the place is known on this system, or only where another one has it.
    pub is_located: bool,
}

/// How the database names files. Songs are named by their music folder and the way inside it, because every system can
/// keep that folder elsewhere. All other files are named by the anchor.
#[derive(Debug, Clone, Default)]
pub(super) struct Names {
    pub anchor: Anchor,
    folders: Vec<MusicFolder>,
}

impl Names {
    pub fn new(anchor: Anchor, mut folders: Vec<MusicFolder>) -> Self {
        folders.sort_by_key(|folder| {
            let depth = folder.place.components().count();
            (Reverse(depth), !folder.is_located)
        });
        Self { anchor, folders }
    }

    pub fn stored(&self, path: &Path) -> Vec<u8> {
        let mut folders = self.folders.iter();
        let inside = folders.find_map(|folder| {
            let way = path.strip_prefix(&folder.place).ok()?;
            Some([name_of_folder(&folder.key), way_from(way)].concat())
        });
        inside.unwrap_or_else(|| self.anchor.stored(path))
    }

    pub fn stored_text(&self, path: &Path) -> String {
        String::from_utf8_lossy(&self.stored(path)).into_owned()
    }

    pub fn path(&self, stored: Vec<u8>) -> PathBuf {
        let mut folders = self.folders.iter();
        let inside = folders.find_map(|folder| {
            let way = stored.strip_prefix(&*name_of_folder(&folder.key))?;
            Some(follow(&folder.place, &from_bytes(way.to_vec())))
        });
        inside.unwrap_or_else(|| self.anchor.path(stored))
    }
}

pub(super) fn name_of_folder(key: &str) -> Vec<u8> {
    [MUSIC, key.as_bytes(), b"/"].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songs_belong_to_the_closest_folder_wherever_it_is() {
        let folder = |key: &str, place: &str| MusicFolder {
            key: key.into(),
            place: place.into(),
            is_located: true,
        };
        let one = Names::new(
            Anchor::default(),
            vec![
                folder("a", "/media/usb/Music"),
                folder("b", "/media/usb/Music/Live"),
            ],
        );
        let other = Names::new(
            Anchor::default(),
            vec![folder("a", "/run/usb/Music"), folder("b", "/home/me/Live")],
        );
        for (path, name, there) in [
            (
                "/media/usb/Music/x/a.mp3",
                "music:a/x/a.mp3",
                "/run/usb/Music/x/a.mp3",
            ),
            (
                "/media/usb/Music/Live/a.mp3",
                "music:b/a.mp3",
                "/home/me/Live/a.mp3",
            ),
            (
                "/media/usb/Music 2/a.mp3",
                "/media/usb/Music 2/a.mp3",
                "/media/usb/Music 2/a.mp3",
            ),
        ] {
            let stored = one.stored(Path::new(path));
            assert_eq!(stored, name.as_bytes());
            assert_eq!(one.path(stored.clone()), Path::new(path));
            assert_eq!(other.path(stored), Path::new(there));
        }
    }
}
