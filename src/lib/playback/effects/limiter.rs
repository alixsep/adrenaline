use super::Frame;

const ATTACK_SECONDS: f32 = 0.001;
const RELEASE_SECONDS: f32 = 0.08;

/// Turns sound down for as long as it would be too loud to play, since effects can raise its peaks.
pub struct Limiter {
    excess: f32,
    attack: f32,
    release: f32,
    peaks: Vec<f32>,
}

impl Limiter {
    pub fn new(sample_rate: u32) -> Self {
        let kept_after = |seconds: f32| (-1.0 / (seconds * sample_rate as f32)).exp();
        Self {
            excess: 0.0,
            attack: kept_after(ATTACK_SECONDS),
            release: kept_after(RELEASE_SECONDS),
            peaks: Vec::with_capacity(sample_rate as usize),
        }
    }

    pub fn is_holding(&self) -> bool {
        self.excess > 0.0
    }

    /// Without effects it only lets go of what it still holds down.
    pub fn process(&mut self, block: &mut [Frame], has_effects: bool) {
        if !has_effects && !self.is_holding() {
            return;
        }
        let excess_of = |frame: &Frame| {
            if has_effects {
                (frame[0].abs().max(frame[1].abs()) - 1.0).max(0.0)
            } else {
                0.0
            }
        };
        self.peaks.clear();
        self.peaks.extend(block.iter().map(excess_of));
        let mut coming = 0.0f32;
        for peak in self.peaks.iter_mut().rev() {
            coming = peak.max(coming * self.attack);
            *peak = coming;
        }
        for (frame, peak) in block.iter_mut().zip(&self.peaks) {
            self.excess = peak.max(self.excess * self.release);
            *frame = frame.map(|sample| sample / (1.0 + self.excess));
        }
        if self.excess < 1e-4 {
            self.excess = 0.0;
        }
    }
}
