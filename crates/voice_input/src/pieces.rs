//! Long recordings go to the model in pieces: given minutes at once it loses words, and its
//! memory grows with the length.

use crate::resample::MODEL_RATE;

const LONGEST: usize = 30 * MODEL_RATE as usize;
/// The stretch whose quietness makes a place a pause.
const PAUSE: usize = MODEL_RATE as usize / 5;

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
