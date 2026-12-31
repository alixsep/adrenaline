use std::fs::File;
use std::io;
use std::path::Path;

use symphonia::core::formats::TrackType;
use symphonia::core::formats::probe::Hint;
use symphonia::core::io::MediaSourceStream;

pub type Fingerprint = [u8; 32];

pub fn of_file(path: &Path) -> io::Result<Fingerprint> {
    let mut hasher = blake3::Hasher::new();
    hasher.update_reader(File::open(path)?)?;
    Ok(*hasher.finalize().as_bytes())
}

pub fn of_audio(path: &Path) -> io::Result<Fingerprint> {
    let stream = MediaSourceStream::new(Box::new(File::open(path)?), Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = path.extension().and_then(|extension| extension.to_str()) {
        hint.with_extension(extension);
    }
    let mut format = symphonia::default::get_probe()
        .probe(&hint, stream, Default::default(), Default::default())
        .map_err(io::Error::other)?;
    let track = format.default_track(TrackType::Audio).map(|track| track.id);
    let mut hasher = blake3::Hasher::new();
    while let Some(packet) = format.next_packet().map_err(io::Error::other)? {
        if Some(packet.track_id) == track {
            hasher.update(&packet.data);
        }
    }
    Ok(*hasher.finalize().as_bytes())
}
