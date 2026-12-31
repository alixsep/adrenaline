use std::fs::File;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::errors::{Error as SymphoniaError, SeekErrorKind};
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::units::Time;
use symphonia_adapter_libopus::OpusDecoder;

static CODECS: LazyLock<CodecRegistry> = LazyLock::new(|| {
    let mut registry = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut registry);
    registry.register_audio_decoder::<OpusDecoder>();
    registry
});

#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("the file could not be opened: {0}")]
    Io(#[from] std::io::Error),
    #[error("the audio could not be decoded: {0}")]
    Format(#[from] SymphoniaError),
    #[error("the file contains no audio")]
    NoAudio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignalSpec {
    pub sample_rate: u32,
    pub channels: usize,
}

pub struct Decoder {
    format: Box<dyn FormatReader>,
    codec: Box<dyn AudioDecoder>,
    track_id: u32,
}

impl Decoder {
    pub fn open(path: &Path) -> Result<Self, DecodeError> {
        let stream = MediaSourceStream::new(Box::new(File::open(path)?), Default::default());
        let mut hint = Hint::new();
        if let Some(extension) = path.extension().and_then(|extension| extension.to_str()) {
            hint.with_extension(extension);
        }
        let format = symphonia::default::get_probe().probe(
            &hint,
            stream,
            Default::default(),
            Default::default(),
        )?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or(DecodeError::NoAudio)?;
        let track_id = track.id;
        let parameters = track
            .codec_params
            .as_ref()
            .and_then(|parameters| parameters.audio())
            .ok_or(DecodeError::NoAudio)?;
        let codec = CODECS.make_audio_decoder(parameters, &AudioDecoderOptions::default())?;
        Ok(Self {
            format,
            codec,
            track_id,
        })
    }

    pub fn decode_next(
        &mut self,
        interleaved: &mut Vec<f32>,
    ) -> Result<Option<SignalSpec>, DecodeError> {
        while let Some(packet) = self.format.next_packet()? {
            if packet.track_id != self.track_id {
                continue;
            }
            match self.codec.decode(&packet) {
                Ok(buffer) if buffer.frames() == 0 => continue,
                Ok(buffer) => {
                    buffer.copy_to_vec_interleaved(interleaved);
                    let spec = buffer.spec();
                    return Ok(Some(SignalSpec {
                        sample_rate: spec.rate(),
                        channels: spec.channels().count(),
                    }));
                }
                Err(SymphoniaError::DecodeError(_) | SymphoniaError::IoError(_)) => continue,
                Err(error) => return Err(error.into()),
            }
        }
        Ok(None)
    }

    /// Tells whether there is anything left to play from there.
    pub fn seek(&mut self, position: Duration) -> Result<bool, DecodeError> {
        let time = Time::try_from_secs_f64(position.as_secs_f64()).unwrap_or(Time::ZERO);
        let target = SeekTo::Time {
            time,
            track_id: Some(self.track_id),
        };
        match self.format.seek(SeekMode::Accurate, target) {
            Err(SymphoniaError::SeekError(SeekErrorKind::OutOfRange)) => return Ok(false),
            Err(SymphoniaError::IoError(error)) if error.kind() == ErrorKind::UnexpectedEof => {
                return Ok(false);
            }
            sought => sought?,
        };
        self.codec.reset();
        Ok(true)
    }
}
