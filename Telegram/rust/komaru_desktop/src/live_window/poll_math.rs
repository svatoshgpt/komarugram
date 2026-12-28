//! Poll percent rounding and close timer text, by `history_view_poll.cpp`.

#[derive(Clone, Copy)]
struct PercentItem {
    index: usize,
    percent: i64,
    remainder: i128,
}

fn adjust_percent_count(items: &mut [PercentItem], mut left: usize) {
    // Matches PercentCounterItem::operator<: largest remainder first, then smallest percent.
    items.sort_by(|a, b| {
        b.remainder
            .cmp(&a.remainder)
            .then_with(|| a.percent.cmp(&b.percent))
            .then_with(|| a.index.cmp(&b.index))
    });
    let mut i = 0;
    let count = items.len();
    while i < count {
        let percent = items[i].percent;
        let remainder = items[i].remainder;
        let mut j = i + 1;
        while j < count && items[j].percent == percent && items[j].remainder == remainder {
            j += 1;
        }
        if remainder == 0 {
            break;
        }
        let equal = j - i;
        if equal <= left {
            left -= equal;
            while i < j {
                items[i].percent += 1;
                i += 1;
            }
        } else {
            i = j;
        }
    }
}

/// Computes poll option percentages matching `CountNicePercent` with `AdjustPercentCount`.
/// Returns all zeros when `total <= 0` or any vote count is negative or larger than `total`.
pub fn percents(votes: &[i64], total: i64) -> Vec<i64> {
    if votes.is_empty() || total <= 0 || votes.iter().any(|&v| v < 0 || v > total) {
        return vec![0; votes.len()];
    }
    let total_128 = i128::from(total);
    let mut left: i128 = 100;
    let mut items = Vec::with_capacity(votes.len());
    for (index, &vote) in votes.iter().enumerate() {
        let scaled = i128::from(vote) * 100;
        let percent = (scaled / total_128) as i64;
        let remainder = scaled - i128::from(percent) * total_128;
        left -= i128::from(percent);
        items.push(PercentItem {
            index,
            percent,
            remainder,
        });
    }
    if left > 0 && left <= votes.len() as i128 {
        adjust_percent_count(&mut items, left as usize);
    }
    let mut result = vec![0; votes.len()];
    for item in items {
        result[item.index] = item.percent;
    }
    result
}

fn format_duration(duration: i64) -> String {
    let hours = duration / 3600;
    let minutes = (duration % 3600) / 60;
    let seconds = duration % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

fn russian_days(days: i64) -> &'static str {
    let n10 = days % 10;
    let n100 = days % 100;
    if n10 == 1 && n100 != 11 {
        "день"
    } else if (2..=4).contains(&n10) && !(12..=14).contains(&n100) {
        "дня"
    } else {
        "дней"
    }
}

/// Formats remaining time until a poll closes, matching `Poll::Footer::closeTimerText`.
pub fn closes(left: i64, hides_results: bool, english: bool) -> Option<String> {
    if left <= 0 {
        return None;
    }
    if left >= 86400 {
        let days = left / 86400;
        return Some(if english {
            let word = if days == 1 { "day" } else { "days" };
            if hides_results {
                format!("results in {days} {word}")
            } else {
                format!("ends in {days} {word}")
            }
        } else {
            let word = russian_days(days);
            if hides_results {
                format!("результаты через {days} {word}")
            } else {
                format!("завершится через {days} {word}")
            }
        });
    }
    let timer = format_duration(left);
    Some(if english {
        if hides_results {
            format!("results in {timer}")
        } else {
            format!("ends in {timer}")
        }
    } else if hides_results {
        format!("результаты через {timer}")
    } else {
        format!("завершится через {timer}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_cases() {
        assert_eq!(percents(&[1, 1, 1], 3), vec![33, 33, 33]);
        assert_eq!(percents(&[1, 1, 1, 0], 3), vec![33, 33, 33, 0]);
        assert_eq!(percents(&[1, 1], 2), vec![50, 50]);
        assert_eq!(percents(&[1], 7), vec![14]);
        assert_eq!(percents(&[1, 0, 0, 0, 0, 0, 0], 7), vec![14, 0, 0, 0, 0, 0, 0]);
        assert_eq!(percents(&[1, 1, 1, 1, 1, 1, 1], 7), vec![14, 14, 14, 14, 14, 14, 14]);
        assert_eq!(percents(&[1, 2], 3), vec![33, 67]);
        assert_eq!(percents(&[], 0), Vec::<i64>::new());
        assert_eq!(percents(&[1, 2], 0), vec![0, 0]);
        assert_eq!(percents(&[1, 2], -5), vec![0, 0]);
        assert_eq!(percents(&[4, 1], 3), vec![0, 0]);
        assert_eq!(percents(&[-1, 2], 3), vec![0, 0]);
    }

    #[test]
    fn percent_big_numbers() {
        let big = i64::MAX / 4;
        assert_eq!(percents(&[big, big, big], big * 3), vec![33, 33, 33]);
        assert_eq!(percents(&[big, big * 2], big * 3), vec![33, 67]);
        assert_eq!(percents(&[i64::MAX, 0], i64::MAX), vec![100, 0]);
    }

    #[test]
    fn percent_grouping_with_equal_remainder_different_percent() {
        // Total = 6:
        // 1/6 -> 16% rem 4
        // 1/6 -> 16% rem 4
        // 4/6 -> 66% rem 4
        // left = 2, so the two 16% items share a group of size 2 and both get +1.
        assert_eq!(percents(&[4, 1, 1], 6), vec![66, 17, 17]);
    }

    #[test]
    fn close_timer_russian_and_english() {
        assert_eq!(closes(0, false, false), None);
        assert_eq!(closes(-10, true, true), None);

        assert_eq!(closes(3 * 86400, false, false).as_deref(), Some("завершится через 3 дня"));
        assert_eq!(closes(3 * 86400, true, false).as_deref(), Some("результаты через 3 дня"));
        assert_eq!(closes(1 * 86400, false, false).as_deref(), Some("завершится через 1 день"));
        assert_eq!(closes(5 * 86400, false, false).as_deref(), Some("завершится через 5 дней"));
        assert_eq!(closes(11 * 86400, false, false).as_deref(), Some("завершится через 11 дней"));
        assert_eq!(closes(14 * 86400, false, false).as_deref(), Some("завершится через 14 дней"));
        assert_eq!(closes(21 * 86400, false, false).as_deref(), Some("завершится через 21 день"));
        assert_eq!(closes(22 * 86400, false, false).as_deref(), Some("завершится через 22 дня"));

        assert_eq!(closes(65, false, false).as_deref(), Some("завершится через 1:05"));
        assert_eq!(closes(65, true, false).as_deref(), Some("результаты через 1:05"));
        assert_eq!(closes(3661, false, false).as_deref(), Some("завершится через 1:01:01"));
        assert_eq!(closes(5, false, false).as_deref(), Some("завершится через 0:05"));

        assert_eq!(closes(1 * 86400, false, true).as_deref(), Some("ends in 1 day"));
        assert_eq!(closes(3 * 86400, true, true).as_deref(), Some("results in 3 days"));
        assert_eq!(closes(65, false, true).as_deref(), Some("ends in 1:05"));
        assert_eq!(closes(65, true, true).as_deref(), Some("results in 1:05"));
    }
}
