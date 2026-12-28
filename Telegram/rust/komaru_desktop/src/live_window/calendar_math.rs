//! Date and month math for the calendar, by `CalendarBox::Context` in `ui/boxes/calendar_box.cpp`.

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl Date {
    /// Days from 1970-01-01 in the proleptic Gregorian calendar.
    pub(super) fn days(self) -> i64 {
        let m = i64::from(self.month.clamp(1, 12));
        let d = i64::from(self.day);
        let y = i64::from(self.year) - if m <= 2 { 1 } else { 0 };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    pub(super) fn from_days(days: i64) -> Self {
        let min = Self { year: i32::MIN, month: 1, day: 1 }.days();
        let max = Self { year: i32::MAX, month: 12, day: 31 }.days();
        let z = days.clamp(min, max) + 719_468;
        let era = z.div_euclid(146_097);
        let doe = (z - era * 146_097) as u64;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe as i64 + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let year = y + if month <= 2 { 1 } else { 0 };
        Self { year: year as i32, month, day }
    }

    /// 0 is Monday, 6 is Sunday.
    pub(super) fn weekday(self) -> u32 {
        // 1970-01-01 was a Thursday (3).
        (self.days().rem_euclid(7) + 3) as u32 % 7
    }

    /// Parses `"27.12.2026"`, as returned by `visuals::day`.
    pub(super) fn parse(day: &str) -> Option<Self> {
        let mut parts = day.split('.');
        let (d_str, m_str, y_str) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some()
            || d_str.is_empty()
            || m_str.is_empty()
            || !d_str.bytes().all(|b| b.is_ascii_digit())
            || !m_str.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let day: u32 = d_str.parse().ok()?;
        let month: u32 = m_str.parse().ok()?;
        let year: i32 = y_str.parse().ok()?;
        if !(1..=12).contains(&month) || !(1..=Month { year, month }.length()).contains(&day) {
            return None;
        }
        Some(Self { year, month, day })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Month {
    pub year: i32,
    pub month: u32,
}

impl Month {
    pub(super) fn next(self) -> Self {
        if self.month >= 12 {
            match self.year.checked_add(1) {
                Some(year) => Self { year, month: 1 },
                None => Self { year: i32::MAX, month: 12 },
            }
        } else {
            Self { year: self.year, month: self.month.max(1) + 1 }
        }
    }

    pub(super) fn previous(self) -> Self {
        if self.month <= 1 {
            match self.year.checked_sub(1) {
                Some(year) => Self { year, month: 12 },
                None => Self { year: i32::MIN, month: 1 },
            }
        } else {
            Self { year: self.year, month: self.month.min(12) - 1 }
        }
    }

    pub(super) fn length(self) -> u32 {
        match self.month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => {
                let leap = (self.year % 4 == 0 && self.year % 100 != 0) || self.year % 400 == 0;
                if leap { 29 } else { 28 }
            }
            _ => 0,
        }
    }

    pub(super) fn title(self, english: bool) -> String {
        const RUSSIAN: [&str; 12] = [
            "Январь", "Февраль", "Март", "Апрель", "Май", "Июнь",
            "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь",
        ];
        const ENGLISH: [&str; 12] = [
            "January", "February", "March", "April", "May", "June",
            "July", "August", "September", "October", "November", "December",
        ];
        let names = if english { ENGLISH } else { RUSSIAN };
        let index = (self.month.clamp(1, 12) - 1) as usize;
        format!("{} {}", names[index], self.year)
    }
}

/// Days of the shown month with days around it, as CalendarBox::Context counts them, for a week that starts on Monday.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cell {
    pub date: Date,
    pub outside: bool,
    pub enabled: bool,
}

pub(super) fn cells(month: Month, first: Date, last: Date) -> Vec<Cell> {
    let month = Month { year: month.year, month: month.month.clamp(1, 12) };
    let start = Date { year: month.year, month: month.month, day: 1 };
    let shift = start.weekday();
    let length = month.length();
    let next = month.next();
    let has_next = next != month
        && last.days() >= Date { year: next.year, month: next.month, day: 1 }.days();
    // Matches CalendarBox::Context::RowsCountForMonth clipped to the 6-row viewport.
    let rows = if has_next { 6 } else { (shift + length).div_ceil(7) };
    let (first_limit, last_limit) = (first.days(), last.days());
    let origin = start.days().saturating_sub(i64::from(shift));
    (0..rows * 7)
        .map(|i| {
            let day = origin.saturating_add(i64::from(i));
            let date = Date::from_days(day);
            Cell {
                date,
                outside: date.year != month.year || date.month != month.month,
                enabled: day >= first_limit && day <= last_limit,
            }
        })
        .collect()
}

pub(super) fn can_go(month: Month, first: Date, last: Date) -> [bool; 2] {
    let month = Month { year: month.year, month: month.month.clamp(1, 12) };
    let start = Date { year: month.year, month: month.month, day: 1 };
    let end = Date { year: month.year, month: month.month, day: month.length() };
    [first.days() < start.days(), last.days() > end.days()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leap_years() {
        for (year, feb_len, has_29) in [
            (1900, 28, false),
            (2000, 29, true),
            (2024, 29, true),
            (2100, 28, false),
        ] {
            assert_eq!(Month { year, month: 2 }.length(), feb_len, "{year}");
            let feb28 = Date { year, month: 2, day: 28 };
            let mar01 = Date { year, month: 3, day: 1 };
            assert_eq!(mar01.days() - feb28.days(), if has_29 { 2 } else { 1 }, "{year}");
            assert_eq!(
                Date::parse(&format!("29.02.{year}")).is_some(),
                has_29,
                "{year}"
            );
        }
    }

    #[test]
    fn january_and_december_edges() {
        let jan = Month { year: 2026, month: 1 };
        let dec = Month { year: 2026, month: 12 };
        assert_eq!(jan.previous(), Month { year: 2025, month: 12 });
        assert_eq!(dec.next(), Month { year: 2027, month: 1 });
        assert_eq!(dec.title(false), "Декабрь 2026");
        assert_eq!(jan.title(true), "January 2026");
        assert_eq!(
            can_go(
                jan,
                Date { year: 2025, month: 12, day: 31 },
                Date { year: 2026, month: 1, day: 31 },
            ),
            [true, false]
        );
        assert_eq!(
            can_go(
                dec,
                Date { year: 2026, month: 12, day: 1 },
                Date { year: 2027, month: 1, day: 1 },
            ),
            [false, true]
        );
    }

    #[test]
    fn days_before_1970() {
        let epoch = Date { year: 1970, month: 1, day: 1 };
        assert_eq!(epoch.days(), 0);
        assert_eq!(epoch.weekday(), 3);
        let prev = Date { year: 1969, month: 12, day: 31 };
        assert_eq!(prev.days(), -1);
        assert_eq!(prev.weekday(), 2);
        assert_eq!(Date::from_days(-1), prev);
        let y1969 = Date { year: 1969, month: 1, day: 1 };
        assert_eq!(y1969.days(), -365);
        assert_eq!(y1969.weekday(), 2);
        let y1900 = Date { year: 1900, month: 1, day: 1 };
        assert_eq!(y1900.days(), -25_567);
        assert_eq!(y1900.weekday(), 0);
        assert_eq!(Date::from_days(-25_567), y1900);
    }

    #[test]
    fn round_trip_200_000_days() {
        let mut prev_date = Date::from_days(-100_001);
        for d in -100_000..100_000 {
            let date = Date::from_days(d);
            assert_eq!(date.days(), d, "{d}");
            assert!(date > prev_date, "{d}");
            assert_eq!(date.weekday(), (d.rem_euclid(7) + 3) as u32 % 7, "{d}");
            assert!((1..=12).contains(&date.month));
            assert!((1..=Month { year: date.year, month: date.month }.length()).contains(&date.day));
            prev_date = date;
        }
    }

    #[test]
    fn grid_february_2026() {
        let feb = Month { year: 2026, month: 2 };
        let only_feb = cells(
            feb,
            Date { year: 2026, month: 2, day: 1 },
            Date { year: 2026, month: 2, day: 28 },
        );
        assert_eq!(only_feb.len(), 35);
        assert_eq!(only_feb[0], Cell { date: Date { year: 2026, month: 1, day: 26 }, outside: true, enabled: false });
        assert_eq!(only_feb[6], Cell { date: Date { year: 2026, month: 2, day: 1 }, outside: false, enabled: true });
        assert_eq!(only_feb[33], Cell { date: Date { year: 2026, month: 2, day: 28 }, outside: false, enabled: true });
        assert_eq!(only_feb[34], Cell { date: Date { year: 2026, month: 3, day: 1 }, outside: true, enabled: false });

        let in_year = cells(
            feb,
            Date { year: 2026, month: 1, day: 1 },
            Date { year: 2026, month: 12, day: 31 },
        );
        assert_eq!(in_year.len(), 42);
        assert_eq!(in_year[41], Cell { date: Date { year: 2026, month: 3, day: 8 }, outside: true, enabled: true });
    }

    #[test]
    fn grid_august_2026() {
        let aug = Month { year: 2026, month: 8 };
        let grid = cells(
            aug,
            Date { year: 2026, month: 8, day: 1 },
            Date { year: 2026, month: 8, day: 31 },
        );
        assert_eq!(grid.len(), 42);
        assert_eq!(grid[0], Cell { date: Date { year: 2026, month: 7, day: 27 }, outside: true, enabled: false });
        assert_eq!(grid[5], Cell { date: Date { year: 2026, month: 8, day: 1 }, outside: false, enabled: true });
        assert_eq!(grid[35], Cell { date: Date { year: 2026, month: 8, day: 31 }, outside: false, enabled: true });
        assert_eq!(grid[41], Cell { date: Date { year: 2026, month: 9, day: 6 }, outside: true, enabled: false });
    }

    #[test]
    fn parse_and_extremes() {
        assert_eq!(Date::parse("27.12.2026"), Some(Date { year: 2026, month: 12, day: 27 }));
        assert_eq!(Date::parse("01.01.1970"), Some(Date { year: 1970, month: 1, day: 1 }));
        assert_eq!(Date::parse("31.04.2026"), None);
        assert_eq!(Date::parse("00.01.2026"), None);
        assert_eq!(Date::parse("01.13.2026"), None);
        assert_eq!(Date::parse("01.01.2026.1"), None);
        assert_eq!(Date::parse(""), None);

        assert_eq!(Date::from_days(i64::MIN).year, i32::MIN);
        assert_eq!(Date::from_days(i64::MAX).year, i32::MAX);
        assert_eq!(Month { year: i32::MAX, month: 12 }.next(), Month { year: i32::MAX, month: 12 });
        assert_eq!(Month { year: i32::MIN, month: 1 }.previous(), Month { year: i32::MIN, month: 1 });
        let strange = cells(
            Month { year: 2026, month: 0 },
            Date { year: 2026, month: 12, day: 1 },
            Date { year: 2026, month: 1, day: 1 },
        );
        assert!(!strange.is_empty() && strange.len() <= 42);
        assert!(strange.iter().all(|c| !c.enabled));
    }
}
