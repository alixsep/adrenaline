mod filter;
pub mod presets;
pub mod text_format;

use serde::{Deserialize, Serialize};

pub use filter::Equalizer;
use filter::Filter;

pub const LOWEST_FREQUENCY: f32 = 20.0;
pub const HIGHEST_FREQUENCY: f32 = 20_000.0;
pub const LARGEST_GAIN: f32 = 15.0;
pub const WIDTHS: std::ops::RangeInclusive<f32> = 0.2..=10.0;
pub const USUAL_Q: f32 = 1.41;
const USUAL_FREQUENCIES: [f32; 10] = [
    32.0, 64.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];
const DISPLAY_SAMPLE_RATE: u32 = 48_000;
const POINTS_WHEN_SEARCHING_FOR_PEAK: usize = 400;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Shape {
    LowShelf,
    #[default]
    Bell,
    HighShelf,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Band {
    pub shape: Shape,
    pub frequency: f32,
    pub gain_db: f32,
    pub q: f32,
}

impl Band {
    pub fn bell(frequency: f32, gain_db: f32) -> Self {
        Self {
            shape: Shape::Bell,
            frequency,
            gain_db,
            q: USUAL_Q,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Curve {
    pub preamp_db: f32,
    pub bands: Vec<Band>,
}

impl Default for Curve {
    fn default() -> Self {
        Self::from_gains([0.0; USUAL_FREQUENCIES.len()])
    }
}

impl Curve {
    fn from_gains(gains: [f32; USUAL_FREQUENCIES.len()]) -> Self {
        let bands = USUAL_FREQUENCIES
            .into_iter()
            .zip(gains)
            .map(|(frequency, gain_db)| Band::bell(frequency, gain_db))
            .collect();
        Self {
            preamp_db: 0.0,
            bands,
        }
        .without_clipping()
    }

    pub fn response(&self, frequencies: impl IntoIterator<Item = f32>) -> Vec<f32> {
        let filters: Vec<Filter> = self
            .bands
            .iter()
            .filter_map(|band| Filter::design(band, DISPLAY_SAMPLE_RATE))
            .collect();
        frequencies
            .into_iter()
            .map(|frequency| {
                filters
                    .iter()
                    .map(|filter| filter.gain_db_at(frequency, DISPLAY_SAMPLE_RATE))
                    .sum()
            })
            .collect()
    }

    pub fn without_clipping(self) -> Self {
        let points = (0..=POINTS_WHEN_SEARCHING_FOR_PEAK)
            .map(|point| frequency_at(point as f32 / POINTS_WHEN_SEARCHING_FOR_PEAK as f32));
        let peak = self.response(points).into_iter().fold(0.0, f32::max);
        Self {
            preamp_db: if peak > 0.0 {
                -(peak * 10.0).ceil() / 10.0
            } else {
                0.0
            },
            ..self
        }
    }
}

pub fn frequency_at(position: f32) -> f32 {
    LOWEST_FREQUENCY * (HIGHEST_FREQUENCY / LOWEST_FREQUENCY).powf(position.clamp(0.0, 1.0))
}

pub fn position_of(frequency: f32) -> f32 {
    (frequency / LOWEST_FREQUENCY).log(HIGHEST_FREQUENCY / LOWEST_FREQUENCY)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Equalization {
    pub enabled: bool,
    pub curve: Curve,
    pub presets: Vec<Preset>,
}

impl Equalization {
    pub fn active_curve(&self) -> Option<&Curve> {
        self.enabled.then_some(&self.curve)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Preset {
    pub name: String,
    pub curve: Curve,
}
