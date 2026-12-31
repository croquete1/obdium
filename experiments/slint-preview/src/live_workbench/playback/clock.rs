//! A monotonic, anchored clock. Timer cadence affects paint frequency,
//! never the playback rate or which instants a manual step visits.
use std::time::Instant;

const SPEED_QUARTERS: [u8; 6] = [1, 2, 4, 8, 16, 32];
pub(super) const TICKS: u64 = 10_000;

#[derive(Debug)]
pub(super) struct Transport {
    position: u64,
    end: u64,
    speed: usize,
    anchor: Option<(Instant, u64)>,
}

impl Transport {
    pub fn new(end: u64) -> Self {
        Self {
            end,
            position: 0,
            speed: 2,
            anchor: None,
        }
    }

    pub fn playing(&self) -> bool {
        self.anchor.is_some()
    }

    pub fn position(&self) -> u64 {
        self.position
    }

    pub fn speed(&self) -> usize {
        self.speed
    }

    pub fn slider(&self) -> i32 {
        if self.end == 0 {
            return 0;
        }
        (u128::from(self.position) * u128::from(TICKS) / u128::from(self.end)) as i32
    }

    pub fn refresh(&mut self, now: Instant) {
        let Some((origin, start)) = self.anchor else {
            return;
        };
        // Windows can round very small backwards differences to zero in
        // checked_duration_since. A reversed anchor must still stop playback.
        if now < origin {
            self.anchor = None;
            return;
        }
        let wall = now.duration_since(origin);
        let delta = wall.as_nanos() * u128::from(SPEED_QUARTERS[self.speed]) / 4;
        let next = (u128::from(start) + delta).min(u128::from(self.end)) as u64;
        if next < self.position {
            self.anchor = None;
            return;
        }
        self.position = next;
        if next == self.end {
            self.anchor = None;
        }
    }

    pub fn pause(&mut self, now: Instant) {
        self.refresh(now);
        self.freeze_frame();
    }

    /// Keep the samples actually drawn at the time of a chart selection.
    pub fn freeze_frame(&mut self) {
        self.anchor = None;
    }

    pub fn toggle(&mut self, now: Instant) {
        if self.playing() {
            self.pause(now);
        } else if self.end > 0 {
            if self.position == self.end {
                self.position = 0;
            }
            self.anchor = Some((now, self.position));
        }
    }

    pub fn rate(&mut self, value: i32, now: Instant) {
        let Ok(speed) = usize::try_from(value) else {
            return;
        };
        if speed >= SPEED_QUARTERS.len() || speed == self.speed {
            return;
        }
        self.refresh(now);
        self.speed = speed;
        if self.playing() {
            self.anchor = Some((now, self.position));
        }
    }

    pub fn visit_interval(&mut self, (start, end): (u64, u64)) {
        if start < end && end <= self.end {
            self.visit(if self.position == start { end } else { start });
        }
    }

    pub fn visit(&mut self, at: u64) {
        if at <= self.end {
            self.anchor = None;
            self.position = at;
        }
    }

    pub fn seek(&mut self, tick: i32) {
        let Ok(tick) = u64::try_from(tick) else {
            return;
        };
        if tick <= TICKS {
            self.visit((u128::from(self.end) * u128::from(tick) / u128::from(TICKS)) as u64);
        }
    }

    pub fn step(&mut self, instants: &[u64], forward: bool, now: Instant) {
        self.pause(now);
        self.position = if forward {
            let at = instants.partition_point(|&time| time <= self.position);
            instants.get(at).copied().unwrap_or(self.end)
        } else {
            let at = instants.partition_point(|&time| time < self.position);
            at.checked_sub(1).map_or(0, |i| instants[i])
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn scaling_is_anchored_and_pause_excludes_wall_time() {
        let base = Instant::now();
        let at = |ns| base + Duration::from_nanos(ns);
        let mut clock = Transport::new(1000);
        clock.rate(0, base);
        clock.toggle(base);
        for i in 1..=16 {
            clock.refresh(at(i));
        }
        assert_eq!(clock.position(), 4);
        clock.rate(4, at(20));
        assert_eq!(clock.position(), 5);
        clock.pause(at(23));
        assert_eq!(clock.position(), 17);
        clock.refresh(at(923));
        assert_eq!(clock.position(), 17);
        clock.rate(5, at(930));
        clock.toggle(at(940));
        clock.refresh(at(1100));
        assert_eq!(clock.position(), 1000);
        assert!(!clock.playing());
        clock.toggle(at(1500));
        assert_eq!(clock.position(), 0);
        assert!(clock.playing());
        clock.refresh(at(1499));
        assert!(!clock.playing());
    }

    #[test]
    fn a_seek_between_events_does_not_skip_the_previous_observation() {
        let now = Instant::now();
        let mut clock = Transport::new(100);
        let events = [0, 5, 33, 99, 100];
        clock.toggle(now);
        clock.seek(5200);
        assert!(!clock.playing());
        assert_eq!(clock.position(), 52);
        clock.step(&events, false, now);
        assert_eq!(clock.position(), 33);
        clock.step(&events, false, now);
        assert_eq!(clock.position(), 5);
        clock.step(&events, true, now);
        assert_eq!(clock.position(), 33);
        clock.seek(5200);
        clock.step(&events, true, now);
        assert_eq!(clock.position(), 99);
        clock.step(&events, true, now);
        clock.step(&events, true, now);
        assert_eq!(clock.slider(), TICKS as i32);
    }

    #[test]
    fn stationary_and_extreme_ranges_are_bounded() {
        let now = Instant::now();
        let mut clock = Transport::new(0);
        clock.toggle(now);
        clock.step(&[0], false, now);
        assert!(!clock.playing());
        assert_eq!(clock.slider(), 0);
        let mut long = Transport::new(u64::MAX);
        long.seek(TICKS as i32);
        long.rate(-1, now);
        long.seek(-1);
        long.seek(TICKS as i32 + 1);
        assert_eq!(long.speed(), 2);
        assert_eq!(long.position(), u64::MAX);
        assert_eq!(long.slider(), TICKS as i32);
    }
}
