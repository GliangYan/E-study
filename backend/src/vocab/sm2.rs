//! SM-2: how one practice of a word moves its card.
//!
//! Every practice of a word is worth a quality, from what came of it
//! ([`quality_of`]); the quality is what moves the card ([`schedule`]): how
//! many times in a row the word was passed, how easy it has turned out to
//! be, how long to wait before it is due again.
//!
//! A word that is not passed is due again the same day, so that it comes
//! back before the group is over, or the next time the page is opened. A
//! word that is passed waits a day, then six, then longer by how easy it is.

use chrono::{Days, NaiveDate};

/// How easy a word is taken to be before it was ever studied.
pub const STARTING_EASINESS: f64 = 2.5;

/// The hardest a word can be: the easiness never goes below it.
pub const LEAST_EASINESS: f64 = 1.3;

/// The least a passing quality is.
pub const PASSED: u8 = 3;

/// Where a card stands after one practice.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scheduled {
    /// How many times in a row the word has been passed.
    pub repetitions: i64,
    pub easiness: f64,
    /// How many days were waited this time.
    pub interval_days: i64,
    pub due_date: NaiveDate,
}

/// The quality of one practice: 5 with no mistake, 4 with one, 3 with two,
/// and 2 with three or more, or with giving the word up.
pub fn quality_of(wrong_count: i64, gave_up: bool) -> u8 {
    if gave_up || wrong_count >= 3 {
        return 2;
    }
    match wrong_count.max(0) {
        0 => 5,
        1 => 4,
        2 => 3,
        _ => unreachable!("three or more came back above"),
    }
}

/// The quality a passing practice has at least.
pub fn is_passed(quality: u8) -> bool {
    quality >= PASSED
}

/// Where a card stands after a practice worth `quality`, from where it stood.
///
/// The easiness is kept to two decimals, as the card keeps it. An interval
/// is never shorter than a day, whatever it is multiplied by.
pub fn schedule(
    repetitions: i64,
    easiness: f64,
    interval_days: i64,
    quality: u8,
    today: NaiveDate,
) -> Scheduled {
    let missed = 5.0 - f64::from(quality.min(5));
    let eased = easiness + (0.1 - missed * (0.08 + missed * 0.02));
    let easiness = (eased.max(LEAST_EASINESS) * 100.0).round() / 100.0;
    if !is_passed(quality) {
        return Scheduled {
            repetitions: 0,
            easiness,
            interval_days: 1,
            due_date: today,
        };
    }
    let repetitions = repetitions.max(0) + 1;
    let interval_days = match repetitions {
        1 => 1,
        2 => 6,
        _ => (interval_days.max(0) as f64 * easiness).round() as i64,
    }
    .max(1);
    Scheduled {
        repetitions,
        easiness,
        interval_days,
        due_date: today + Days::new(u64::try_from(interval_days).expect("at least one day")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Days, NaiveDate};

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 12).expect("a date")
    }

    fn the_day_after(days: u64) -> NaiveDate {
        today() + Days::new(days)
    }

    #[test]
    fn no_mistake_is_a_five() {
        assert_eq!(quality_of(0, false), 5);
        assert_eq!(quality_of(1, false), 4);
        assert_eq!(quality_of(2, false), 3);
        assert_eq!(quality_of(3, false), 2);
        assert_eq!(quality_of(255, false), 2);
    }

    #[test]
    fn giving_up_counts_as_three_mistakes() {
        assert_eq!(quality_of(0, true), 2);
        assert_eq!(quality_of(2, true), 2);
    }

    #[test]
    fn the_first_success_is_due_tomorrow() {
        assert_eq!(
            schedule(0, 2.5, 0, 5, today()),
            Scheduled {
                repetitions: 1,
                easiness: 2.6,
                interval_days: 1,
                due_date: the_day_after(1),
            }
        );
    }

    #[test]
    fn the_second_is_due_in_six_days() {
        assert_eq!(
            schedule(1, 2.6, 1, 4, today()),
            Scheduled {
                repetitions: 2,
                easiness: 2.6,
                interval_days: 6,
                due_date: the_day_after(6),
            }
        );
    }

    #[test]
    fn after_that_the_interval_grows_by_the_easiness() {
        assert_eq!(
            schedule(2, 2.6, 6, 5, today()),
            Scheduled {
                repetitions: 3,
                easiness: 2.7,
                interval_days: 16,
                due_date: the_day_after(16),
            }
        );
        // A pass with mistakes is still a pass: the word moves on, by less
        // than it would have with none.
        assert_eq!(
            schedule(4, 2.6, 16, 3, today()),
            Scheduled {
                repetitions: 5,
                easiness: 2.46,
                interval_days: 39,
                due_date: the_day_after(39),
            }
        );
    }

    #[test]
    fn a_failure_starts_over_and_stays_due() {
        assert_eq!(
            schedule(3, 2.5, 16, 2, today()),
            Scheduled {
                repetitions: 0,
                easiness: 2.18,
                interval_days: 1,
                due_date: today(),
            }
        );
    }

    #[test]
    fn the_easiness_never_goes_below_one_point_three() {
        assert_eq!(schedule(0, 1.3, 0, 2, today()).easiness, 1.3);
        assert_eq!(schedule(0, 2.5, 0, 3, today()).easiness, 2.36);
        // A hard word that keeps being failed stays at the floor, and when
        // it is passed at last the interval still grows from what it was.
        let passed = schedule(2, 1.3, 10, 5, today());
        assert_eq!((passed.easiness, passed.interval_days), (1.4, 14));
    }
}
