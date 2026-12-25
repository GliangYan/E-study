//! What a turn is worth, and what a finished session's score is called.
//!
//! Pure arithmetic, so that the rules of the design (6.2) read as they were
//! written down and are tested without a database.

use crate::varchar_enum;

/// What a turn is worth to whoever says the right thing at once.
pub const FULL_MARKS: i64 = 10;

/// What a hint costs the turn it was taken in.
pub const HINT_COST: i64 = 2;

/// How many times a turn may be tried before its answer is shown.
pub const MAX_TRIES: usize = 3;

varchar_enum! {
    /// What a finished session's score, as a share of the most it could be,
    /// is called.
    pub enum Rating {
        /// Nine tenths and above.
        Excellent = "出色",
        /// Seven tenths and above.
        Good = "良好",
        /// Half and above.
        KeepGoing = "继续加油",
        /// Below half.
        TryAgain = "再试一次",
    }
}

/// What a turn earns. Full marks at once, then 6, then 3; nothing when it
/// never was solved or its answer was asked for. A hint costs the turn 2,
/// and no turn is worth less than nothing.
pub fn earned(solved_on_try: Option<u8>, hint_used: bool) -> i64 {
    let by_try = match solved_on_try {
        Some(1) => FULL_MARKS,
        Some(2) => 6,
        Some(3) => 3,
        _ => 0,
    };
    (by_try - i64::from(hint_used) * HINT_COST).max(0)
}

/// What `score` out of `max_score` is called.
pub fn rating(score: i64, max_score: i64) -> Rating {
    if max_score <= 0 {
        return Rating::TryAgain;
    }
    let score = score.clamp(0, max_score);
    // Whole numbers only: at the thresholds there is no fraction to go wrong.
    if score * 10 >= max_score * 9 {
        Rating::Excellent
    } else if score * 10 >= max_score * 7 {
        Rating::Good
    } else if score * 10 >= max_score * 5 {
        Rating::KeepGoing
    } else {
        Rating::TryAgain
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_is_worth_less_with_every_try() {
        for (solved_on_try, expected) in [(Some(1), 10), (Some(2), 6), (Some(3), 3)] {
            assert_eq!(earned(solved_on_try, false), expected, "{solved_on_try:?}");
        }
    }

    #[test]
    fn a_turn_nobody_solved_is_worth_nothing() {
        // Three wrong tries, or the answer asked for.
        assert_eq!(earned(None, false), 0);
        // No fourth try is worth anything either.
        assert_eq!(earned(Some(4), false), 0);
    }

    #[test]
    fn a_hint_costs_two_and_never_more_than_the_turn_is_worth() {
        for (solved_on_try, expected) in [(Some(1), 8), (Some(2), 4), (Some(3), 1)] {
            assert_eq!(earned(solved_on_try, true), expected, "{solved_on_try:?}");
        }
        // Not below nothing.
        assert_eq!(earned(None, true), 0);
    }

    #[test]
    fn a_score_is_called_by_its_share_of_the_most() {
        for (score, max_score, expected) in [
            (40, 40, Rating::Excellent),
            (36, 40, Rating::Excellent), // exactly 90%
            (35, 40, Rating::Good),
            (28, 40, Rating::Good), // exactly 70%
            (27, 40, Rating::KeepGoing),
            (20, 40, Rating::KeepGoing), // exactly 50%
            (19, 40, Rating::TryAgain),
            (0, 40, Rating::TryAgain),
            (10, 10, Rating::Excellent),
            (8, 10, Rating::Good), // right at once, after a hint
            (6, 10, Rating::KeepGoing),
        ] {
            assert_eq!(
                rating(score, max_score),
                expected,
                "{score} out of {max_score}"
            );
        }
    }

    #[test]
    fn a_score_outside_its_range_is_read_as_the_nearest_end() {
        // Cannot happen from what is stored; nothing here should panic.
        assert_eq!(rating(50, 40), Rating::Excellent);
        assert_eq!(rating(-1, 40), Rating::TryAgain);
        assert_eq!(rating(0, 0), Rating::TryAgain);
    }

    #[test]
    fn a_rating_is_written_as_it_is_read() {
        assert_eq!(Rating::Excellent.as_str(), "出色");
        assert_eq!(Rating::TryAgain.as_str(), "再试一次");
        assert_eq!(
            serde_json::to_value(Rating::Good).expect("serializable"),
            serde_json::json!("良好")
        );
    }
}
