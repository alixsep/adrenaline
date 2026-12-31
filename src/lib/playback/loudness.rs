use serde::{Deserialize, Serialize};

use crate::domain::track::ReplayGain;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LoudnessMode {
    #[default]
    Off,
    Track,
    Album,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Loudness {
    pub mode: LoudnessMode,
    pub pre_amp_db: f32,
    pub allow_clipping: bool,
}

impl Loudness {
    pub fn multiplier(&self, tags: &ReplayGain) -> f32 {
        let track = tags.track_gain.map(|gain| (gain, tags.track_peak));
        let album = tags.album_gain.map(|gain| (gain, tags.album_peak));
        let selected = match self.mode {
            LoudnessMode::Off => None,
            LoudnessMode::Track => track.or(album),
            LoudnessMode::Album => album.or(track),
        };
        let Some((gain_db, peak)) = selected else {
            return 1.0;
        };
        let multiplier = decibels_to_ratio(gain_db + self.pre_amp_db);
        let peak = peak.filter(|&peak| peak > 0.0).unwrap_or(1.0);
        if self.allow_clipping {
            multiplier
        } else {
            multiplier.min(1.0 / peak)
        }
    }
}

pub fn decibels_to_ratio(decibels: f32) -> f32 {
    10f32.powf(decibels / 20.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_to_the_other_tag_and_never_clips_by_default() {
        let tags = ReplayGain {
            track_gain: Some(6.0),
            track_peak: Some(0.8),
            ..Default::default()
        };
        let mut loudness = Loudness {
            mode: LoudnessMode::Album,
            ..Default::default()
        };
        assert_eq!(loudness.multiplier(&tags), 1.25);
        loudness.allow_clipping = true;
        assert!((loudness.multiplier(&tags) - 1.995).abs() < 0.01);
        assert_eq!(loudness.multiplier(&ReplayGain::default()), 1.0);
    }
}
