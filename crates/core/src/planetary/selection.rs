//! Which frames of a planetary session are worth stacking: the best share of them by
//! [`super::compute_quality`], as seeing smears most of a session and spares a few.
//!
//! Nothing in the app calls this yet: the live stack takes every frame it can align. It is
//! the rule, kept for when that stack scores its frames.

use std::cmp::Ordering;

/// The indices of the best `share` of `scores`, best first: at least `min` of them, at most
/// `max`, where there are that many. Equal scores keep their order, so of two alike the
/// earlier wins, and a score that is no number is never among the best.
pub fn best_frames(scores: &[f32], share: f32, min: usize, max: Option<usize>) -> Vec<usize> {
    let mut ranked: Vec<usize> = (0..scores.len()).filter(|&i| !scores[i].is_nan()).collect();
    ranked.sort_by(|&a, &b| scores[b].partial_cmp(&scores[a]).unwrap_or(Ordering::Equal));

    let wanted = (scores.len() as f32 * share.clamp(0.0, 1.0)).ceil() as usize;
    ranked.truncate(wanted.max(min).min(max.unwrap_or(usize::MAX)));
    ranked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_share_comes_out_best_first() {
        let scores = [0.2, 0.9, 0.1, 0.7, 0.5, 0.3, 0.8, 0.4, 0.6, 0.0];
        assert_eq!(best_frames(&scores, 0.3, 0, None), [1, 6, 3]);
        assert_eq!(best_frames(&scores, 1.0, 0, None).len(), 10);
        assert_eq!(best_frames(&scores, 0.21, 0, None).len(), 3, "a share is rounded up");
    }

    #[test]
    fn the_bounds_win_over_the_share() {
        let scores: Vec<f32> = (0..100).map(|i| i as f32).collect();
        assert_eq!(best_frames(&scores, 0.05, 20, None).len(), 20);
        assert_eq!(best_frames(&scores, 0.5, 0, Some(10)), (90..100).rev().collect::<Vec<_>>());
        assert_eq!(best_frames(&scores[..4], 0.05, 20, None).len(), 4, "no more than there are");
    }

    #[test]
    fn equal_scores_keep_the_session_s_order() {
        assert_eq!(best_frames(&[0.5, 0.7, 0.5, 0.7, 0.5], 0.8, 0, None), [1, 3, 0, 2]);
    }

    /// The old selection panicked on the first one.
    #[test]
    fn a_score_that_is_no_number_is_never_chosen() {
        let scores = [f32::NAN, 0.1, f32::NAN, 0.3];
        assert_eq!(best_frames(&scores, 1.0, 0, None), [3, 1]);
        assert!(best_frames(&[f32::NAN], 1.0, 1, None).is_empty());
        assert!(best_frames(&[], 1.0, 5, None).is_empty());
    }
}
