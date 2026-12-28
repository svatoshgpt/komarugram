const HIDE_TIMEOUT_MS: u64 = 1000;
const HIDE_ON_DAY_CROSSING_TIMEOUT_MS: u64 = 3000;

pub(super) struct FloatingDate {
    last: Option<(i64, f32)>,
    shown: bool,
    after_day_crossing: bool,
    hide_at: Option<u64>,
    /// The opacity at the last change and when it was.
    from: (f32, u64),
    fade: u64,
}

impl FloatingDate {
    pub(super) fn new(fade: u64) -> Self {
        Self {
            last: None,
            shown: false,
            after_day_crossing: false,
            hide_at: None,
            from: (0., 0),
            fade,
        }
    }

    fn toggle(&mut self, now: u64) {
        self.from = (self.opacity(now), now);
        self.shown = !self.shown;
    }

    fn hide(&mut self, now: u64) {
        if self.shown {
            self.toggle(now);
        }
    }

    fn hide_by_timer(&mut self, now: u64) {
        self.hide_at = None;
        self.after_day_crossing = false;
        self.hide(now);
    }

    /// The first visible message and its top after a scroll, `None` when the date must not be shown.
    pub(super) fn scrolled(&mut self, first: Option<(i64, f32)>, now: u64) {
        self.after_day_crossing = false;
        match first {
            None => {
                self.last = None;
                self.hide(now);
            }
            Some((id, top)) => {
                let changed = self
                    .last
                    .map_or(true, |(last_id, last_top)| last_id != id || last_top != top);
                if changed {
                    if self.last.is_some() && !self.shown {
                        self.toggle(now);
                    }
                    self.last = Some((id, top));
                    self.hide_at = Some(now.saturating_add(HIDE_TIMEOUT_MS));
                }
            }
        }
    }

    /// After a new message moved the list: `day_changed` as in the original.
    pub(super) fn moved(&mut self, first: Option<(i64, f32)>, day_changed: bool, now: u64) {
        let crossed_day = self.last.is_some() && first.is_some() && day_changed;
        self.last = first;
        if crossed_day {
            if !self.shown {
                self.toggle(now);
            }
            self.after_day_crossing = true;
            self.hide_at = Some(now.saturating_add(HIDE_ON_DAY_CROSSING_TIMEOUT_MS));
        } else if !self.after_day_crossing {
            self.hide_by_timer(now);
        }
    }

    /// Called by a timer.
    pub(super) fn tick(&mut self, now: u64) {
        if let Some(deadline) = self.hide_at {
            if now >= deadline {
                self.hide_by_timer(now);
            }
        }
    }

    /// When the next tick is needed, `None` when nothing is planned.
    pub(super) fn next(&self, now: u64) -> Option<u64> {
        self.hide_at.map(|t| t.max(now))
    }

    pub(super) fn opacity(&self, now: u64) -> f32 {
        let moved = now.saturating_sub(self.from.1) as f32 / self.fade.max(1) as f32;
        if self.shown { (self.from.0 + moved).min(1.) } else { (self.from.0 - moved).max(0.) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-4, "expected {b}, got {a}");
    }

    #[test]
    fn initial_scroll_does_not_show() {
        let mut d = FloatingDate::new(200);
        assert_eq!(d.next(0), None);
        approx(d.opacity(0), 0.0);

        d.scrolled(Some((1, 0.0)), 100);
        approx(d.opacity(100), 0.0);
        approx(d.opacity(300), 0.0);
        assert_eq!(d.next(100), Some(1100));

        d.scrolled(Some((1, 10.0)), 200);
        approx(d.opacity(200), 0.0);
        approx(d.opacity(300), 0.5);
        approx(d.opacity(400), 1.0);
        assert_eq!(d.next(200), Some(1200));

        d.tick(1199);
        approx(d.opacity(1199), 1.0);
        d.tick(1200);
        assert_eq!(d.next(1200), None);
        approx(d.opacity(1200), 1.0);
        approx(d.opacity(1300), 0.5);
        approx(d.opacity(1400), 0.0);
    }

    #[test]
    fn same_position_does_not_reschedule() {
        let mut d = FloatingDate::new(200);
        d.scrolled(Some((1, 5.0)), 100);
        d.scrolled(Some((1, 5.0)), 500);
        assert_eq!(d.next(500), Some(1100));
        approx(d.opacity(500), 0.0);
    }

    #[test]
    fn reverse_mid_fade_has_no_jump() {
        let mut d = FloatingDate::new(200);
        d.scrolled(Some((1, 0.0)), 0);
        d.scrolled(Some((1, 10.0)), 100);
        approx(d.opacity(150), 0.25);

        d.scrolled(None, 150);
        approx(d.opacity(150), 0.25);
        approx(d.opacity(175), 0.125);

        d.scrolled(Some((2, 0.0)), 175);
        d.scrolled(Some((2, 1.0)), 175);
        approx(d.opacity(175), 0.125);
        approx(d.opacity(200), 0.25);
        approx(d.opacity(350), 1.0);
    }

    #[test]
    fn equal_timestamps_cancel_toggle() {
        let mut d = FloatingDate::new(200);
        d.scrolled(Some((1, 0.0)), 0);
        d.scrolled(Some((1, 10.0)), 100);
        d.scrolled(None, 100);
        approx(d.opacity(100), 0.0);
        approx(d.opacity(300), 0.0);
    }

    #[test]
    fn moved_day_crossing_and_immediate_hide() {
        let mut d = FloatingDate::new(200);
        d.scrolled(Some((1, 0.0)), 0);
        d.moved(Some((2, 0.0)), true, 100);
        assert_eq!(d.next(100), Some(3100));
        approx(d.opacity(200), 0.5);
        approx(d.opacity(300), 1.0);

        // Moving without day change while after_day_crossing keeps the date shown.
        d.moved(Some((3, 0.0)), false, 500);
        assert_eq!(d.next(500), Some(3100));
        approx(d.opacity(600), 1.0);

        // Scrolling clears after_day_crossing; next non-crossing move hides immediately.
        d.scrolled(Some((3, 4.0)), 700);
        assert_eq!(d.next(700), Some(1700));
        d.moved(Some((4, 0.0)), false, 800);
        assert_eq!(d.next(800), None);
        approx(d.opacity(800), 1.0);
        approx(d.opacity(900), 0.5);
        approx(d.opacity(1000), 0.0);
    }
}
