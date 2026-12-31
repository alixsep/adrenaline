use std::path::Path;

use super::decoder::{DecodeError, Decoder, SignalSpec};

pub const POINTS: usize = 1600;

const BLOCK_SECONDS: f32 = 0.02;
const CONTRAST: f32 = 1.3;

pub fn read(path: &Path) -> Result<Vec<f32>, DecodeError> {
    let mut decoder = Decoder::open(path)?;
    let (mut samples, mut levels) = (Vec::new(), Vec::new());
    while let Some(SignalSpec {
        sample_rate,
        channels,
    }) = decoder.decode_next(&mut samples)?
    {
        let block = (sample_rate as f32 * BLOCK_SECONDS) as usize * channels;
        levels.extend(samples.chunks(block.max(1)).map(loudness));
    }
    match levels.is_empty() {
        true => Err(DecodeError::NoAudio),
        false => Ok(condensed(&levels)),
    }
}

fn loudness(samples: &[f32]) -> f32 {
    (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32).sqrt()
}

fn condensed(levels: &[f32]) -> Vec<f32> {
    let loudest = levels.iter().copied().fold(f32::EPSILON, f32::max);
    (0..POINTS)
        .map(|point| {
            let start = point * levels.len() / POINTS;
            let end = ((point + 1) * levels.len() / POINTS).max(start + 1);
            let peak = levels[start..end].iter().copied().fold(0.0, f32::max);
            (peak / loudest).powf(CONTRAST)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn condensing_keeps_the_shape_of_short_and_long_songs() {
        for length in [10, POINTS, 50_000] {
            let levels: Vec<f32> = (0..length)
                .map(|index| index as f32 / length as f32)
                .collect();
            let points = condensed(&levels);
            assert_eq!(points.len(), POINTS);
            assert!(points.is_sorted() && points[POINTS - 1] > 0.99);
        }
    }
}
