//! The local processor and Sacred Master 4 share the same memoryless stereo guard.

pub(crate) struct Limiter {
    extra: f64,
    linear: f64,
}

fn soft_cap(x: f64, knee: f64, ceiling: f64) -> f64 {
    if x <= knee {
        return x;
    }
    let above = x - knee;
    let span = ceiling - knee;
    knee + span * above / (span + above)
}

impl Limiter {
    /// Normalized Drive parameter: 0..=1 corresponds to 0..=48 dB.
    pub(crate) fn new(drive: f64) -> Self {
        let extra = 10_f64.powf(2.4 * drive) - 1.0;
        Self {
            extra,
            linear: extra.min(0.23 + 0.24 * drive),
        }
    }

    pub(crate) fn process(&self, frame: [f64; 2]) -> [f64; 2] {
        let [left, right] = frame.map(|s| if s.is_finite() { s } else { 0.0 });
        let peak = left.abs().max(right.abs());
        if peak == 0.0 {
            return [0.0; 2];
        }
        // Only very quiet signals get the full requested gain. Limit the extra
        // contribution before applying one common scale to both channels.
        let addition =
            peak * self.linear + soft_cap(peak * (self.extra - self.linear), 0.003, 0.007);
        let boosted = peak + soft_cap(addition, 0.05, 0.07962);
        let scale = soft_cap(boosted, 0.40, 0.63) / peak;
        [left * scale, right * scale]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monotonic_stereo_transfer_and_gain_limits() {
        let mut last = [0.0; 1024];
        for db in 0..=48 {
            let guard = Limiter::new(db as f64 / 48.0);
            let mut previous = 0.0;
            for (i, last_level) in last.iter_mut().enumerate() {
                let x = 10_f64.powf(-7.0 + i as f64 / 128.0);
                let [left, right] = guard.process([x, -x * 0.25]);
                assert!(left >= *last_level && left >= previous && left <= 0.630001);
                assert_eq!(left, -4.0 * right);
                assert!(left - x <= 0.079621);
                if x >= 0.08 {
                    assert!(left <= x * 1.995263);
                }
                if x <= 0.00001 {
                    assert!((20.0 * (left / x).log10() - db as f64).abs() < 0.0001);
                }
                if x <= 0.0001 {
                    assert!(left < 0.0071);
                }
                if db == 0 && x <= 0.4 {
                    assert_eq!(left, x);
                }
                *last_level = left;
                previous = left;
            }
        }
    }

    #[test]
    fn no_creep_after_overload_silence_or_invalid_data() {
        let guard = Limiter::new(1.0);
        let quiet = [0.00001, -0.000005];
        let first = guard.process(quiet);
        for _ in 0..1024 {
            assert!(guard.process([f32::MAX as f64, 0.0])[0] <= 0.630001);
            assert_eq!(guard.process([f64::NAN, f64::INFINITY]), [0.0; 2]);
            assert_eq!(guard.process([0.0; 2]), [0.0; 2]);
            assert_eq!(guard.process(quiet), first);
        }
    }
}
