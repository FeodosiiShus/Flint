//! Windowed-sinc resampling to the rate the speech model expects.

use std::f64::consts::PI;

pub(crate) const MODEL_RATE: u32 = 16_000;

/// Zero crossings of the sinc on each side of its center.
const ZERO_CROSSINGS: f64 = 16.;

pub(crate) fn to_model_rate(samples: Vec<f32>, sample_rate: u32) -> Vec<f32> {
    if sample_rate == MODEL_RATE || sample_rate == 0 {
        return samples;
    }
    let divisor = greatest_common_divisor(sample_rate, MODEL_RATE);
    let step = (sample_rate / divisor) as usize;
    let phases = (MODEL_RATE / divisor) as usize;
    let cutoff = (f64::from(MODEL_RATE) / f64::from(sample_rate)).min(1.);
    let half = (ZERO_CROSSINGS / cutoff).ceil() as isize;
    // One filter per position between two input samples that an output sample can have.
    let filters: Vec<Vec<f32>> = (0..phases)
        .map(|phase| filter(phase as f64 / phases as f64, half, cutoff))
        .collect();
    let length = samples.len() * phases / step;
    (0..length)
        .map(|index| {
            let position = index * step;
            let center = (position / phases) as isize;
            filters[position % phases]
                .iter()
                .zip(center - half..)
                .filter_map(|(weight, at)| {
                    let sample = samples.get(usize::try_from(at).ok()?)?;
                    Some(sample * weight)
                })
                .sum()
        })
        .collect()
}

fn filter(fraction: f64, half: isize, cutoff: f64) -> Vec<f32> {
    let weights: Vec<f64> = (-half..=half)
        .map(|offset| {
            let x = offset as f64 - fraction;
            let window = 0.5 + 0.5 * (PI * (x / (half as f64 + 1.))).cos();
            let angle = PI * x * cutoff;
            let sinc = if angle.abs() < 1e-9 {
                1.
            } else {
                angle.sin() / angle
            };
            sinc * window
        })
        .collect();
    let total: f64 = weights.iter().sum();
    weights
        .into_iter()
        .map(|weight| (weight / total) as f32)
        .collect()
}

fn greatest_common_divisor(first: u32, second: u32) -> u32 {
    if second == 0 {
        first
    } else {
        greatest_common_divisor(second, first % second)
    }
}
