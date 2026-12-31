use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use ureq::Error as RequestError;

use crate::online::{agent, patient_agent};

/// Another address can only be set while building, which is how updating is tried out.
const LATEST: &str = match option_env!("ADRENALINE_RELEASES") {
    Some(address) => address,
    None => "https://api.github.com/repos/alixsep/adrenaline/releases/latest",
};
const NOT_FOUND: u16 = 404;
const LONGEST_DOWNLOAD: Duration = Duration::from_secs(30 * 60);
const BLOCK: usize = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ReleaseError {
    #[error("{0}")]
    Request(#[from] RequestError),
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("the download is damaged")]
    Damaged,
}

#[derive(Debug, Deserialize)]
pub struct Release {
    #[serde(rename = "tag_name")]
    tag: String,
    #[serde(rename = "html_url")]
    pub page: String,
    #[serde(rename = "assets")]
    files: Vec<ReleaseFile>,
}

#[derive(Debug, Deserialize)]
pub struct ReleaseFile {
    name: String,
    #[serde(rename = "browser_download_url")]
    address: String,
    /// GitHub works this out itself, such as `sha256:2c26b4…`.
    digest: Option<String>,
}

impl Release {
    /// The newest one that is published and finished.
    pub fn latest() -> Result<Option<Self>, ReleaseError> {
        match agent().get(LATEST).call() {
            Ok(mut answer) => Ok(Some(answer.body_mut().read_json()?)),
            Err(RequestError::StatusCode(NOT_FOUND)) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub fn version(&self) -> &str {
        self.tag.trim_start_matches('v')
    }

    pub fn is_newer_than(&self, version: &str) -> bool {
        numbers(self.version()).is_some_and(|own| Some(own) > numbers(version))
    }

    pub fn file(&self, ending: &str) -> Option<&ReleaseFile> {
        self.files.iter().find(|file| file.name.ends_with(ending))
    }
}

impl ReleaseFile {
    /// Only gives the file once it is complete and exactly what was released.
    pub fn download(&self, folder: &Path) -> Result<PathBuf, ReleaseError> {
        let target = folder.join(Path::new(&self.name).file_name().unwrap_or_default());
        if self.is_same_as(&target) {
            return Ok(target);
        }
        fs::create_dir_all(folder)?;
        let staged = target.with_added_extension("part");
        let answer = patient_agent(LONGEST_DOWNLOAD).get(&self.address).call()?;
        let mut file = File::create(&staged)?;
        io::copy(&mut answer.into_body().into_reader(), &mut file)?;
        file.flush()?;
        file.sync_all()?;
        if !self.is_same_as(&staged) {
            fs::remove_file(&staged)?;
            return Err(ReleaseError::Damaged);
        }
        fs::rename(staged, &target)?;
        Ok(target)
    }

    fn is_same_as(&self, file: &Path) -> bool {
        let expected = self
            .digest
            .as_deref()
            .and_then(|digest| digest.strip_prefix("sha256:"));
        expected.is_some_and(|expected| checksum(file).is_ok_and(|actual| actual == expected))
    }
}

fn checksum(file: &Path) -> io::Result<String> {
    let mut file = File::open(file)?;
    let mut hasher = Sha256::new();
    let mut block = vec![0; BLOCK];
    loop {
        match file.read(&mut block)? {
            0 => break,
            read => hasher.update(&block[..read]),
        }
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Nothing for versions with letters, such as release candidates, which are never offered.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let parts: Option<Vec<u32>> = version.split('.').map(|part| part.parse().ok()).collect();
    parts?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str) -> Release {
        let answer = format!(
            r#"{{"tag_name": "{tag}", "html_url": "", "draft": false, "assets": [
                {{"name": "adrenaline-linux-x86_64.AppImage.zsync", "browser_download_url": "", "digest": null}},
                {{"name": "adrenaline-linux-x86_64.AppImage", "browser_download_url": "", "digest":
                  "sha256:2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae"}}]}}"#
        );
        serde_json::from_str(&answer).unwrap()
    }

    #[test]
    fn only_newer_finished_versions_are_offered() {
        let is_newer = |tag, version| release(tag).is_newer_than(version);
        assert!(is_newer("v0.10.0", "0.9.3"));
        assert!(is_newer("v1.0.0", "0.99.99"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("v0.1.0", "0.2.0"));
        assert!(!is_newer("v0.2.0-rc1", "0.1.0"));
    }

    #[test]
    fn a_download_counts_only_when_it_is_what_was_released() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("file");
        let release = release("v1.0.0");
        let file = release.file("linux-x86_64.AppImage").unwrap();
        assert!(!file.is_same_as(&path));
        fs::write(&path, "foo").unwrap();
        assert!(file.is_same_as(&path));
        fs::write(&path, "fob").unwrap();
        assert!(!file.is_same_as(&path));
        assert!(!release.files[0].is_same_as(&path));
    }
}
