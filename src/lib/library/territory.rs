use std::path::{Path, PathBuf};

use same_file::Handle;
use walkdir::{DirEntry, WalkDir};

const TRASH: [&str; 2] = [".Trash", "$RECYCLE.BIN"];

/// Music folders and inboxes can lie inside each other. Every file belongs to the closest one.
#[derive(Debug, Clone, Default)]
pub struct Territory {
    pub music: Vec<PathBuf>,
    pub inboxes: Vec<PathBuf>,
}

impl Territory {
    pub fn is_music(&self, file: &Path) -> bool {
        let closest = |folders: &[PathBuf]| {
            let around = folders.iter().filter(|folder| file.starts_with(folder));
            around.map(|folder| folder.components().count()).max()
        };
        let music = closest(&self.music);
        music.is_some() && music >= closest(&self.inboxes)
    }

    /// Everything in a folder, apart from the music folders and inboxes inside it.
    pub fn walk(&self, folder: &Path) -> impl Iterator<Item = Result<DirEntry, walkdir::Error>> {
        let all = self.music.iter().chain(&self.inboxes);
        let others: Vec<Handle> = all
            .filter_map(|other| Handle::from_path(other).ok())
            .collect();
        let is_other = move |entry: &DirEntry| {
            entry.depth() > 0
                && entry.file_type().is_dir()
                && (is_trash(entry)
                    || Handle::from_path(entry.path()).is_ok_and(|entry| others.contains(&entry)))
        };
        let entries = WalkDir::new(folder).follow_links(true).into_iter();
        entries.filter_entry(move |entry| !is_other(entry))
    }
}

fn is_trash(entry: &DirEntry) -> bool {
    let name = entry.file_name().to_string_lossy();
    TRASH.iter().any(|trash| name.starts_with(trash))
}
