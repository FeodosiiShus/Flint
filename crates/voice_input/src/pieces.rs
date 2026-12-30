//! Long recordings go to the model in pieces: given minutes at once it loses words, and its
//! memory grows with the length.

use crate::resample::MODEL_RATE;

const LONGEST: usize = 30 * MODEL_RATE as usize;
/// The stretch whose quietness makes a place a pause.
const PAUSE: usize = MODEL_RATE as usize / 5;
const UNFIXED_TAIL: usize = 2 * MODEL_RATE as usize;
const QUIET_MEAN_SQUARE: f32 = 0.0001;

/// Cuts at the quietest place in the second half of each half minute.
pub(crate) fn split_at_pauses(mut samples: Vec<f32>) -> Vec<Vec<f32>> {
    let mut pieces = Vec::new();
    while samples.len() > LONGEST {
        let loudness = |start: usize| {
            samples[start..start + PAUSE]
                .iter()
                .map(|sample| sample * sample)
                .sum::<f32>()
        };
        let quietest = (LONGEST / 2..=LONGEST - PAUSE)
            .step_by(PAUSE / 2)
            .map(|start| (start, loudness(start)))
            .min_by(|(_, first), (_, second)| first.total_cmp(second))
            .map_or(LONGEST - PAUSE, |(start, _)| start);
        let rest = samples.split_off(quietest + PAUSE / 2);
        pieces.push(std::mem::replace(&mut samples, rest));
    }
    pieces.push(samples);
    pieces
}

fn mean_square(samples: &[f32]) -> f32 {
    samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len().max(1) as f32
}

pub(crate) fn fix_cut(samples: &[f32]) -> Option<usize> {
    let pause = (samples.len() > UNFIXED_TAIL + PAUSE).then(|| {
        let latest = samples.len() - UNFIXED_TAIL - PAUSE;
        let quiet = |start: usize| mean_square(&samples[start..start + PAUSE]) < QUIET_MEAN_SQUARE;
        let first = (MODEL_RATE as usize..=latest)
            .step_by(PAUSE / 2)
            .find(|&start| quiet(start))?;
        let mut cut = first + PAUSE;
        let mut start = first + PAUSE / 2;
        while start <= latest && quiet(start) {
            cut = start + PAUSE;
            start += PAUSE / 2;
        }
        Some(cut)
    });
    let pause = pause.flatten();
    if pause.is_some() {
        return pause;
    }
    (samples.len() > LONGEST).then(|| {
        (LONGEST / 2..=LONGEST - PAUSE)
            .step_by(PAUSE / 2)
            .map(|start| (start, mean_square(&samples[start..start + PAUSE])))
            .min_by(|(_, first), (_, second)| first.total_cmp(second))
            .map_or(LONGEST - PAUSE, |(start, _)| start)
            + PAUSE / 2
    })
}
