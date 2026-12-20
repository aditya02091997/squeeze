//! Parsing ffmpeg's `-progress pipe:1` key=value stream.

#[derive(Debug, Clone)]
pub struct Progress {
    pub total_s: f64,
    pub out_time_s: f64,
    pub speed: Option<f64>,
    pub done: bool,
}

impl Progress {
    pub fn new(total_s: f64) -> Self {
        Self { total_s, out_time_s: 0.0, speed: None, done: false }
    }

    pub fn feed_line(&mut self, line: &str) {
        let Some((key, value)) = line.trim().split_once('=') else { return };
        match key {
            "out_time_us" | "out_time_ms" => {
                // Both keys are microseconds in current ffmpeg builds.
                if let Ok(us) = value.parse::<i64>() {
                    self.out_time_s = (us.max(0) as f64) / 1_000_000.0;
                }
            }
            "speed" => self.speed = value.trim_end_matches('x').trim().parse().ok().filter(|s: &f64| *s > 0.0),
            "progress" if value == "end" => self.done = true,
            _ => {}
        }
    }

    pub fn fraction(&self) -> f64 {
        if self.done {
            return 1.0;
        }
        if self.total_s <= 0.0 {
            return 0.0;
        }
        (self.out_time_s / self.total_s).clamp(0.0, 1.0)
    }

    /// Seconds of wall time left, from the media time remaining and current speed.
    pub fn eta_s(&self) -> Option<f64> {
        let speed = self.speed?;
        Some(((self.total_s - self.out_time_s).max(0.0)) / speed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_fraction_and_speed_across_blocks() {
        let mut p = Progress::new(10.0);
        for line in "frame=60\nout_time_us=2500000\nspeed=2.5x\nprogress=continue".lines() {
            p.feed_line(line);
        }
        assert!((p.fraction() - 0.25).abs() < 1e-9);
        assert_eq!(p.speed, Some(2.5));
        // 7.5 s of media left at 2.5x = 3 s.
        assert!((p.eta_s().unwrap() - 3.0).abs() < 1e-9);
        assert!(!p.done);
    }

    #[test]
    fn end_marks_done_and_full() {
        let mut p = Progress::new(10.0);
        p.feed_line("out_time_us=9990000");
        p.feed_line("progress=end");
        assert!(p.done);
        assert_eq!(p.fraction(), 1.0);
    }

    #[test]
    fn ignores_na_values_and_clamps_overshoot() {
        let mut p = Progress::new(10.0);
        p.feed_line("out_time_us=N/A");
        p.feed_line("speed=N/A");
        assert_eq!(p.fraction(), 0.0);
        assert_eq!(p.eta_s(), None);
        p.feed_line("out_time_us=12000000");
        assert_eq!(p.fraction(), 1.0);
    }

    #[test]
    fn total_can_be_a_sub_range() {
        // A sample encode of 2 s: fraction is relative to its own length.
        let mut p = Progress::new(2.0);
        p.feed_line("out_time_us=1000000");
        assert!((p.fraction() - 0.5).abs() < 1e-9);
    }
}
