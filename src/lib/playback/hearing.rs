use std::time::Duration;

use crate::clock::seconds_now;
use crate::domain::listen::{Listen, Outcome};
use crate::domain::track::TrackId;

const LARGEST_STEP: Duration = Duration::from_secs(2);
const SHORTEST_WORTH_KEEPING: Duration = Duration::from_secs(1);

/// Follows how much of the current song has really been heard.
#[derive(Debug, Clone, Default)]
pub struct Hearing {
    started: i64,
    reached: Duration,
    /// How much of the song went by, whatever its speed.
    covered: Duration,
    listened: Duration,
    has_counted_before: bool,
}

impl Hearing {
    pub fn starting_at(position: Duration, needed: Duration) -> Self {
        Self {
            reached: position,
            has_counted_before: !position.is_zero() && position >= needed,
            ..Self::default()
        }
    }

    pub fn reach(&mut self, position: Duration, speed: f32) {
        let step = position.saturating_sub(self.reached);
        self.reached += step;
        if step.is_zero() || step >= LARGEST_STEP {
            return;
        }
        if self.covered.is_zero() {
            self.started = seconds_now();
        }
        self.covered += step;
        self.listened += step.div_f32(speed);
    }

    pub fn jump(&mut self, position: Duration) {
        self.reached = position;
    }

    pub fn listen(&self, song: TrackId, needed: Duration, is_skipped: bool) -> Option<Listen> {
        let is_heard = !self.covered.is_zero();
        let outcome = match (self.has_counted_before, is_skipped) {
            (false, _) if is_heard && self.covered >= needed => Outcome::Played,
            (false, true) => Outcome::Skipped,
            _ if self.listened < SHORTEST_WORTH_KEEPING => return None,
            _ => Outcome::BrokenOff,
        };
        Some(Listen {
            song: Some(song),
            started: if is_heard {
                self.started
            } else {
                seconds_now()
            },
            listened: self.listened,
            outcome,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEEDED: Duration = Duration::from_secs(20);

    fn heard(hearing: &mut Hearing, seconds: std::ops::RangeInclusive<u64>, speed: f32) {
        for second in seconds {
            hearing.reach(Duration::from_secs(second), speed);
        }
    }

    #[test]
    fn only_time_that_was_heard_counts() {
        let mut hearing = Hearing::default();
        heard(&mut hearing, 1..=10, 1.0);
        hearing.jump(Duration::from_secs(100));
        heard(&mut hearing, 101..=105, 1.0);
        let listen = hearing.listen(1, NEEDED, false).unwrap();
        assert_eq!(listen.listened, Duration::from_secs(15));
        assert_eq!(listen.outcome, Outcome::BrokenOff);
        let skipped = hearing.listen(1, NEEDED, true).unwrap();
        assert_eq!(skipped.outcome, Outcome::Skipped);

        heard(&mut hearing, 106..=115, 2.0);
        let listen = hearing.listen(1, NEEDED, true).unwrap();
        assert_eq!(listen.listened, Duration::from_secs(20));
        assert_eq!(listen.outcome, Outcome::Played);
    }

    #[test]
    fn a_song_picked_up_again_is_not_played_twice() {
        let mut hearing = Hearing::starting_at(Duration::from_secs(60), NEEDED);
        heard(&mut hearing, 61..=100, 1.0);
        let listen = hearing.listen(1, NEEDED, true).unwrap();
        assert_eq!(listen.listened, Duration::from_secs(40));
        assert_eq!(listen.outcome, Outcome::BrokenOff);
    }
}
