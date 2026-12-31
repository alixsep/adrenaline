use std::fs;
use std::path::{Path, PathBuf};

use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer, images};
use image::codecs::jpeg::JpegEncoder;
use image::{ImageFormat, RgbImage};

use super::store::FileStamp;
use super::tags;

const JPEG_QUALITY: u8 = 90;
const LARGEST_EMBEDDED: u32 = 2000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumbnail {
    pub size: u32,
    pub rgb: Vec<u8>,
}

impl Thumbnail {
    pub fn from_cover(cover: &[u8], size: u32) -> Option<Self> {
        let picture = image::load_from_memory(cover).ok()?.into_rgb8();
        let rgb = filled(picture, size, FilterType::Bilinear)?;
        Some(Self { size, rgb })
    }

    pub fn shrunk(&self, size: u32) -> Option<Self> {
        let picture = RgbImage::from_raw(self.size, self.size, self.rgb.clone())?;
        let rgb = filled(picture, size, FilterType::CatmullRom)?;
        Some(Self { size, rgb })
    }

    pub fn colour(&self) -> Option<[u8; 3]> {
        super::colour::dominant(&self.rgb)
    }

    fn to_jpeg(&self) -> Option<Vec<u8>> {
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY)
            .encode(
                &self.rgb,
                self.size,
                self.size,
                image::ExtendedColorType::Rgb8,
            )
            .ok()?;
        Some(jpeg)
    }
}

/// Fills a square, without the edges that do not fit into it.
fn filled(picture: RgbImage, size: u32, filter: FilterType) -> Option<Vec<u8>> {
    let (width, height) = picture.dimensions();
    if (width, height) == (size, size) {
        return Some(picture.into_raw());
    }
    let pixels = picture.into_raw();
    let picture = images::ImageRef::new(width, height, &pixels, PixelType::U8x3).ok()?;
    let mut square = images::Image::new(size, size, PixelType::U8x3);
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(filter))
        .fit_into_destination(None);
    Resizer::new()
        .resize(&picture, &mut square, &options)
        .ok()?;
    Some(square.into_vec())
}

pub fn embeddable(picture: Vec<u8>) -> Option<Vec<u8>> {
    let format = image::guess_format(&picture).ok()?;
    let decoded = image::load_from_memory(&picture).ok()?;
    let is_small = decoded.width().max(decoded.height()) <= LARGEST_EMBEDDED;
    if is_small && matches!(format, ImageFormat::Jpeg | ImageFormat::Png) {
        return Some(picture);
    }
    let fitting = if is_small {
        decoded
    } else {
        decoded.resize(
            LARGEST_EMBEDDED,
            LARGEST_EMBEDDED,
            image::imageops::FilterType::Triangle,
        )
    };
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY)
        .encode_image(&fitting.into_rgb8())
        .ok()?;
    Some(jpeg)
}

#[derive(Debug, Clone)]
pub struct ThumbnailCache {
    folder: PathBuf,
    size: u32,
}

impl ThumbnailCache {
    pub fn new(folder: PathBuf, size: u32) -> Self {
        Self { folder, size }
    }

    pub fn load(&self, track: &Path, stamp: FileStamp) -> Option<Thumbnail> {
        let cached = self.folder.join(self.name_of(track, stamp));
        if let Ok(jpeg) = fs::read(&cached) {
            return Thumbnail::from_cover(&jpeg, self.size);
        }
        let thumbnail =
            tags::read_cover(track).and_then(|cover| Thumbnail::from_cover(&cover, self.size));
        if thumbnail.is_none() && fs::File::open(track).is_err() {
            return None;
        }
        let jpeg = thumbnail
            .as_ref()
            .and_then(Thumbnail::to_jpeg)
            .unwrap_or_default();
        let staged = cached.with_extension(format!("{:x}", fastrand::u64(..)));
        let stored = fs::create_dir_all(&self.folder)
            .and_then(|()| fs::write(&staged, jpeg))
            .and_then(|()| fs::rename(&staged, &cached));
        if let Err(error) = stored {
            eprintln!("cover cache: {error}");
        }
        thumbnail
    }

    pub fn file_of(&self, track: &Path, stamp: FileStamp) -> Option<PathBuf> {
        let file = self.folder.join(self.name_of(track, stamp));
        file.metadata()
            .is_ok_and(|metadata| metadata.len() > 0)
            .then_some(file)
    }

    fn name_of(&self, track: &Path, stamp: FileStamp) -> String {
        let mut hasher = blake3::Hasher::new();
        hasher.update(track.as_os_str().as_encoded_bytes());
        hasher.update(&stamp.size.to_le_bytes());
        hasher.update(&stamp.modified.to_le_bytes());
        hasher.update(&self.size.to_le_bytes());
        format!("{}.jpg", &hasher.finalize().to_hex()[..32])
    }
}
