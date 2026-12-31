use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::available_parallelism;

use adrenaline::domain::track::Track;
use adrenaline::library::artwork::{Thumbnail, ThumbnailCache};
use adrenaline::library::store::FileStamp;
use slint::{ComponentHandle, Image, Rgb8Pixel, SharedPixelBuffer, Weak};

use crate::App;
use crate::session::with_session;

const MOST_WORKERS: usize = 6;
const KEPT_IN_MEMORY: usize = 160;
/// Smaller covers stand in lists, where the colour is rarely needed and found on request.
const SMALLEST_LENDING_COLOUR: u32 = 100;
/// More than the places that can show one cover at once, or they would keep replacing each other's size.
const SIZES_KEPT: usize = 8;

pub struct Covers {
    app: Weak<App>,
    loaded: RefCell<HashMap<PathBuf, Loaded>>,
    uses: Cell<u64>,
    queue: Arc<Queue>,
    cache: ThumbnailCache,
}

#[derive(Default)]
struct Loaded {
    stamp: Option<FileStamp>,
    has_cover: bool,
    sized: Vec<(u32, Image)>,
    colour: Option<Colour>,
    last_use: u64,
}

pub struct Cover {
    sized: Option<Thumbnail>,
    colour: Option<Colour>,
}

/// Grey covers have none.
type Colour = Option<[u8; 3]>;

#[derive(Default)]
struct Queue {
    requests: Mutex<VecDeque<Request>>,
    arrived: Condvar,
}

struct Request {
    path: PathBuf,
    stamp: FileStamp,
    size: Option<u32>,
}

impl Covers {
    pub fn new(app: Weak<App>, cache: ThumbnailCache) -> std::io::Result<Self> {
        let queue = Arc::new(Queue::default());
        let cores = available_parallelism().map_or(1, usize::from);
        for _ in 0..(cores / 2).clamp(1, MOST_WORKERS) {
            let (cache, queue) = (cache.clone(), queue.clone());
            std::thread::Builder::new()
                .name("covers".into())
                .spawn(move || {
                    loop {
                        let Request { path, stamp, size } = queue.newest();
                        let cover = cache.load(&path, stamp).map(|original| Cover {
                            sized: size.and_then(|size| original.shrunk(size)),
                            colour: size
                                .is_none_or(|size| size >= SMALLEST_LENDING_COLOUR)
                                .then(|| original.colour()),
                        });
                        with_session(move |session| {
                            session.cover_loaded(&path, stamp, cover.as_ref());
                        });
                    }
                })?;
        }
        Ok(Self {
            app,
            loaded: RefCell::default(),
            uses: Cell::new(0),
            queue,
            cache,
        })
    }

    pub fn sized(&self, track: &Track, logical_size: f32) -> Option<Image> {
        let size = (logical_size * self.app.upgrade()?.window().scale_factor()).round() as u32;
        self.uses.set(self.uses.get() + 1);
        let mut known = self.loaded.borrow_mut();
        let known = known.get_mut(&track.path);
        if let Some(loaded) = known.filter(|loaded| loaded.stamp == Some(FileStamp::from(track))) {
            loaded.last_use = self.uses.get();
            if let Some(at) = loaded.sized.iter().position(|(known, _)| *known == size) {
                loaded.sized[..=at].rotate_right(1);
                return Some(loaded.sized[0].1.clone());
            }
            if loaded.has_cover {
                self.request(track, Some(size));
            }
            let largest = loaded.sized.iter().max_by_key(|(size, _)| *size);
            return largest.map(|(_, image)| image.clone());
        }
        self.request(track, Some(size));
        None
    }

    pub fn colour(&self, track: &Track) -> Colour {
        let stamp = FileStamp::from(track);
        match self.loaded.borrow_mut().get_mut(&track.path) {
            Some(loaded) if loaded.stamp == Some(stamp) => {
                if loaded.has_cover && loaded.colour.is_none() {
                    let original = self.cache.load(&track.path, stamp);
                    loaded.colour = original.map(|original| original.colour());
                }
                loaded.colour.flatten()
            }
            _ => {
                self.request(track, None);
                None
            }
        }
    }

    fn request(&self, track: &Track, size: Option<u32>) {
        self.queue.push(Request {
            path: track.path.clone(),
            stamp: FileStamp::from(track),
            size,
        });
    }

    pub fn cache(&self) -> ThumbnailCache {
        self.cache.clone()
    }

    pub fn file_of(&self, track: &Track) -> Option<PathBuf> {
        self.cache.file_of(&track.path, FileStamp::from(track))
    }

    pub fn insert(&self, path: &Path, stamp: FileStamp, cover: Option<&Cover>) {
        let mut loaded = self.loaded.borrow_mut();
        if loaded.len() >= KEPT_IN_MEMORY && !loaded.contains_key(path) {
            let oldest = loaded.iter().min_by_key(|(_, cover)| cover.last_use);
            if let Some(oldest) = oldest.map(|(path, _)| path.clone()) {
                loaded.remove(&oldest);
            }
        }
        let entry = loaded.entry(path.to_owned()).or_default();
        if entry.stamp != Some(stamp) {
            *entry = Loaded::default();
        }
        entry.stamp = Some(stamp);
        entry.last_use = self.uses.get();
        let Some(cover) = cover else { return };
        entry.colour = cover.colour.or(entry.colour);
        entry.has_cover = true;
        if let Some(sized) = &cover.sized {
            entry.sized.retain(|(size, _)| *size != sized.size);
            entry.sized.truncate(SIZES_KEPT - 1);
            entry.sized.insert(0, (sized.size, to_image(sized)));
        }
    }
}

impl Queue {
    fn push(&self, request: Request) {
        let mut requests = self.requests.lock().unwrap();
        requests.retain(|waiting| (&waiting.path, waiting.size) != (&request.path, request.size));
        requests.push_back(request);
        self.arrived.notify_one();
    }

    fn newest(&self) -> Request {
        let mut requests = self.requests.lock().unwrap();
        loop {
            match requests.pop_back() {
                Some(request) => return request,
                None => requests = self.arrived.wait(requests).unwrap(),
            }
        }
    }
}

pub fn to_image(thumbnail: &Thumbnail) -> Image {
    let Thumbnail { size, rgb } = thumbnail;
    Image::from_rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(
        rgb, *size, *size,
    ))
}

pub fn shrunk(image: &Image, app: &App, logical_size: f32) -> Image {
    shrunk_to(
        image,
        (logical_size * app.window().scale_factor()).round() as u32,
    )
}

fn shrunk_to(image: &Image, size: u32) -> Image {
    match thumbnail_of(image).filter(|original| original.size != size) {
        Some(original) => original
            .shrunk(size)
            .as_ref()
            .map(to_image)
            .unwrap_or_default(),
        None => image.clone(),
    }
}

fn thumbnail_of(image: &Image) -> Option<Thumbnail> {
    let pixels = image.to_rgb8()?;
    Some(Thumbnail {
        size: pixels.width(),
        rgb: pixels.as_bytes().to_vec(),
    })
}
