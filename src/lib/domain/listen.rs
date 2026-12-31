use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::track::TrackId;

/// Lets a song that is heard to its end count even when the last moments go unreported.
const LARGEST_NEEDED_SHARE: f32 = 0.95;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Skipped,
    Played,
    /// Too short for a play, but left for another reason than disliking the song.
    BrokenOff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Listen {
    /// Unknown once the song has left the library.
    pub song: Option<TrackId>,
    pub started: i64,
    pub listened: Duration,
    pub outcome: Outcome,
}

impl Listen {
    pub fn is_play(&self) -> bool {
        self.outcome == Outcome::Played
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Measure {
    #[default]
    Percent,
    Seconds,
}

/// How much of a song has to be heard before it counts as played.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct PlayRule {
    pub measure: Measure,
    pub percent: u32,
    pub seconds: u32,
}

impl Default for PlayRule {
    fn default() -> Self {
        Self {
            measure: Measure::default(),
            percent: 10,
            seconds: 30,
        }
    }
}

impl PlayRule {
    pub fn needed(&self, duration: Duration) -> Duration {
        let wanted = match self.measure {
            Measure::Percent => duration * self.percent / 100,
            Measure::Seconds => Duration::from_secs(self.seconds.into()),
        };
        wanted.min(duration.mul_f32(LARGEST_NEEDED_SHARE))
    }
}
