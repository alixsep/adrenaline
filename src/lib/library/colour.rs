const HUES: usize = 24;
const SAMPLED_EVERY: usize = 4;
const LEAST_CHROMA: f32 = 0.05;
const LEAST_COLOURFUL_SHARE: f32 = 0.04;
const LIGHTNESSES: std::ops::RangeInclusive<u8> = 64..=84;
const CHROMAS: std::ops::RangeInclusive<f32> = 0.09..=0.19;

pub fn dominant(rgb: &[u8]) -> Option<[u8; 3]> {
    let mut hues = [(0.0_f32, 0.0_f32, 0.0_f32); HUES];
    let samples = rgb.as_chunks::<3>().0.iter().step_by(SAMPLED_EVERY);
    let pixels = samples.len() as f32;
    for &pixel in samples {
        let [_, a, b] = to_oklab(pixel);
        let chroma = a.hypot(b);
        if chroma >= LEAST_CHROMA {
            let turn = b.atan2(a) / std::f32::consts::TAU + 0.5;
            let hue = &mut hues[(turn * HUES as f32) as usize % HUES];
            *hue = (hue.0 + chroma, hue.1 + a, hue.2 + b);
        }
    }
    let (weight, a, b) = hues.into_iter().max_by(|x, y| x.0.total_cmp(&y.0))?;
    if weight <= pixels * LEAST_COLOURFUL_SHARE * LEAST_CHROMA {
        return None;
    }
    let chroma = (weight / pixels * 4.0).clamp(*CHROMAS.start(), *CHROMAS.end());
    Some(most_vivid(b.atan2(a), chroma))
}

fn most_vivid(hue: f32, chroma: f32) -> [u8; 3] {
    let at = |lightness: u8, chroma: f32| {
        [
            f32::from(lightness) / 100.0,
            chroma * hue.cos(),
            chroma * hue.sin(),
        ]
    };
    let reachable = |lightness: u8| {
        let steps = (0..=20).rev().map(|step| chroma * step as f32 / 20.0);
        let displayable =
            |rgb: [f32; 3]| rgb.iter().all(|channel| (-0.001..=1.001).contains(channel));
        steps
            .into_iter()
            .find(|&chroma| displayable(to_linear(at(lightness, chroma))))
            .unwrap_or(0.0)
    };
    let (lightness, chroma) = LIGHTNESSES
        .map(|lightness| (lightness, reachable(lightness)))
        .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)))
        .unwrap_or((*LIGHTNESSES.start(), 0.0));
    encoded(to_linear(at(lightness, chroma)))
}

fn to_oklab(rgb: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = rgb.map(|channel| {
        let channel = f32::from(channel) / 255.0;
        match channel <= 0.04045 {
            true => channel / 12.92,
            false => ((channel + 0.055) / 1.055).powf(2.4),
        }
    });
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn to_linear([lightness, a, b]: [f32; 3]) -> [f32; 3] {
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

fn encoded(linear: [f32; 3]) -> [u8; 3] {
    linear.map(|channel| {
        let channel = channel.clamp(0.0, 1.0);
        let encoded = match channel <= 0.003_130_8 {
            true => channel * 12.92,
            false => 1.055 * channel.powf(1.0 / 2.4) - 0.055,
        };
        (encoded * 255.0).round() as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_give_a_readable_colour_of_the_same_hue_and_grey_ones_none() {
        let dark_blue = [10, 20, 90].repeat(900);
        let grey = [90, 90, 92].repeat(100);
        let [r, g, b] = dominant(&[dark_blue, grey.clone()].concat()).unwrap();
        assert!(
            b > r && b > g && to_oklab([r, g, b])[0] > 0.62,
            "{r} {g} {b}"
        );
        assert_eq!(dominant(&grey), None);
        assert_eq!(dominant(&[]), None);
    }
}
