use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::domain::track::Track;

pub fn read(file: &Path) -> io::Result<Vec<PathBuf>> {
    let content = std::fs::read(file)?;
    let folder = file.parent().unwrap_or(Path::new(""));
    Ok(String::from_utf8_lossy(&content)
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            match url::Url::parse(line)
                .ok()
                .and_then(|url| url.to_file_path().ok())
            {
                Some(path) => path,
                None => folder.join(line.replace('\\', "/")),
            }
        })
        .collect())
}

pub fn write(file: &Path, tracks: &[Arc<Track>]) -> io::Result<()> {
    let mut content = String::from("#EXTM3U\n");
    for track in tracks {
        let seconds = track.audio.duration.as_secs();
        let artists = track.tags.artists.join(", ");
        content += &format!(
            "#EXTINF:{seconds},{artists} - {}\n{}\n",
            track.tags.title,
            track.path.display()
        );
    }
    std::fs::write(file, content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exported_playlists_read_back_and_relative_paths_resolve() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("set.m3u8");
        let track = Track {
            path: "/music/Beyoncé - Halo.mp3".into(),
            ..Track::default()
        };
        write(&file, &[Arc::new(track.clone())]).unwrap();
        assert_eq!(read(&file).unwrap(), [track.path]);

        std::fs::write(
            &file,
            "\u{feff}#EXTM3U\r\nsub\\a.mp3\r\nfile:///x/b%20c.mp3\r\n",
        )
        .unwrap();
        assert_eq!(
            read(&file).unwrap(),
            [folder.path().join("sub/a.mp3"), "/x/b c.mp3".into()]
        );
    }
}
