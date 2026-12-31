use std::f32::consts::TAU;
use std::ops::Range;
use std::sync::LazyLock;
use std::time::Duration;

pub type Rgb = [u8; 3];

const PLAYING: f32 = 1.0;
/// Paused, it drifts on slowly.
const RESTING: f32 = 0.12;
const NEARLY: f32 = 0.01;
const TURN: Duration = Duration::from_millis(800);
/// How much later the right end turns than the left one, in turns.
const SPREAD: f32 = 0.6;
const BACKGROUND: Rgb = [0x0a, 0x0a, 0x0b];
const BONE: Rgb = [0xd9, 0xd5, 0xcc];
const SINE_STEPS: usize = 1024;
const BAYER: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];
const LIGHT: Tint = Tint([255, 255, 255], 62);
const SHADE: Tint = Tint([0x0c, 0x0c, 0x0d], 34);

static SINES: LazyLock<[f32; SINE_STEPS]> =
    LazyLock::new(|| std::array::from_fn(|step| (step as f32 * TAU / SINE_STEPS as f32).sin()));

struct Tint(Rgb, u8);

impl Tint {
    fn over(&self, ground: Rgb) -> Rgb {
        let Self(tint, alpha) = self;
        let alpha = f32::from(*alpha) / 255.0;
        std::array::from_fn(|channel| {
            let (from, to) = (f32::from(ground[channel]), f32::from(tint[channel]));
            (from + (to - from) * alpha).round() as u8
        })
    }
}

/// Counted in cells.
pub struct Area {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

#[derive(Clone, Copy, PartialEq)]
struct Ground {
    plain: Rgb,
    light: Rgb,
    shade: Rgb,
}

impl Ground {
    const EMPTY: Self = Self {
        plain: BACKGROUND,
        light: BACKGROUND,
        shade: BACKGROUND,
    };

    fn of(colour: Rgb) -> Self {
        Self {
            plain: colour,
            light: LIGHT.over(colour),
            shade: SHADE.over(colour),
        }
    }
}

pub struct Scene {
    time: f32,
    energy: f32,
    loudness: f32,
    before: Ground,
    now: Ground,
    /// How far the new colour has come, dot by dot.
    turned: f32,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            time: 0.0,
            energy: PLAYING,
            loudness: 0.0,
            before: Ground::EMPTY,
            now: Ground::of(BONE),
            turned: 0.0,
        }
    }
}

impl Scene {
    pub fn is_resting(&self) -> bool {
        self.turned >= 1.0 && self.energy < RESTING + NEARLY
    }

    /// Comes out of the dark, as when the window opens.
    pub fn arrive(&mut self) {
        self.before = Ground::EMPTY;
        self.turned = 0.0;
    }

    pub fn turn(&mut self, colour: Rgb) {
        let ground = Ground::of(colour);
        if ground == self.now {
            return;
        }
        let is_arriving = self.turned < 1.0 && self.before == Ground::EMPTY;
        if !is_arriving {
            self.before = self.now;
            self.turned = 0.0;
        }
        self.now = ground;
    }

    pub fn advance(&mut self, elapsed: Duration, is_playing: bool, loudness: f32) {
        let ease = |from: f32, to: f32, speed: f32| from + (to - from) * speed;
        let wanted = if is_playing { PLAYING } else { RESTING };
        self.turned = (self.turned + elapsed.as_secs_f32() / TURN.as_secs_f32()).min(1.0);
        self.energy = ease(self.energy, wanted, 0.08);
        self.loudness = ease(self.loudness, loudness, 0.3);
        self.time += elapsed.as_secs_f32() * self.energy * (0.55 + 1.6 * self.loudness);
    }

    /// Draws `area` of a texture with `rows` rows, without transparency because that is slow to render.
    pub fn drawn(&self, area: &Area, rows: usize) -> Vec<Rgb> {
        let lines = area.y..area.y + area.height;
        lines
            .flat_map(|row| self.drawn_row(row, area.x..area.x + area.width, rows))
            .collect()
    }

    /// Every area reaches to the right end of the texture.
    fn drawn_row(&self, y: usize, columns: Range<usize>, rows: usize) -> impl Iterator<Item = Rgb> {
        let sines = &*SINES;
        let sine = |angle: f32| {
            let step = (angle * (SINE_STEPS as f32 / TAU)) as i32;
            sines[step as usize % SINE_STEPS]
        };
        let (before, now) = (self.before, self.now);
        let is_turned = self.turned >= 1.0;
        let reach = self.turned * (1.0 + SPREAD);
        let delay = SPREAD / columns.end as f32;
        let time = self.time;
        let row = y as f32;
        let drift = sine(row * 0.09 + time * 0.7) * 9.0;
        let height = 1.0 - row / rows as f32;
        let swell = self.loudness * (0.75 - height) * 0.9;
        columns.map(move |x| {
            let column = x as f32;
            let bent = row + sine(column * 0.043 - time * 0.5) * 7.0;
            let flow = sine((column + drift) * 0.052 + time * 0.6)
                + sine(bent * 0.15 - time * 0.45)
                + sine((column * 0.6 + bent * 1.7) * 0.05 + time * 0.3);
            let value = flow / 3.0 + swell;
            let order = f32::from(BAYER[y % 8][x % 8]) / 64.0;
            let threshold = 0.12 + order * 0.9;
            let has_turned = is_turned || reach - column * delay > order;
            let ground = if has_turned { now } else { before };
            if value > threshold {
                ground.light
            } else if -value > threshold {
                ground.shade
            } else {
                ground.plain
            }
        })
    }
}
