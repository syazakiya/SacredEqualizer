//! Shared curve for the Windows profile, local filters and visualizer.
pub const HZ: [i32; 10] = [31, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
pub const KNOTS: [i32; 16] = [
    20, 31, 45, 63, 80, 100, 125, 160, 200, 250, 500, 1000, 2000, 4000, 8000, 16000,
];
const SHELF: [f64; 16] = [
    1., 1., 0.99, 0.94, 0.8, 0.57, 0.32, 0.12, 0.03, 0., 0., 0., 0., 0., 0., 0.,
];
const PUNCH: [f64; 16] = [
    0.35, 0.55, 0.8, 1., 1., 0.85, 0.56, 0.25, 0.08, 0., 0., 0., 0., 0., 0., 0.,
];
pub const NAMES: [&str; 6] = [
    "Стандарт",
    "Усиленный бас",
    "Сильный бас",
    "Удар",
    "Вокал",
    "Электро",
];
const TONES: [(i32, [i32; 10]); 6] = [
    (0, [0; 10]),
    (6, [3, 4, 2, -1, -2, -1, 0, 1, 2, 1]),
    (12, [4, 2, 0, -2, -2, 0, 0, 1, 2, 2]),
    (5, [-1, 5, 4, 0, -2, -1, 2, 3, 1, 0]),
    (0, [-3, -2, -1, 0, 1, 2, 3, 2, 0, 1]),
    (4, [2, 4, 1, -2, -3, -1, 1, 3, 4, 2]),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mix {
    pub enabled: bool,
    pub auto: bool,
    pub bass: i32,
    pub master: i32,
    pub bands: [i32; 10],
    pub legacy_bass: bool,
    pub drive_version: i32,
    /// Extra attenuation retained after a large cut. Never released on a timer.
    pub held_db: i32,
}

impl Default for Mix {
    fn default() -> Self {
        Self {
            enabled: true,
            auto: true,
            bass: 0,
            master: 0,
            bands: [0; 10],
            legacy_bass: false,
            drive_version: 0,
            held_db: 0,
        }
    }
}

impl Mix {
    pub fn tone(self, index: usize) -> Self {
        let (bass, bands) = TONES[index];
        Self {
            bass,
            bands,
            legacy_bass: false,
            ..self
        }
    }

    pub fn recall(self, saved: Self) -> Self {
        let master = if self.drive_version == saved.drive_version {
            self.master.min(saved.master)
        } else {
            0
        };
        Self {
            master,
            drive_version: self.drive_version,
            ..saved
        }
    }

    pub fn gain(&self, i: usize) -> f64 {
        let hz = KNOTS[i];
        let hi = HZ.partition_point(|&f| f < hz);
        let mut g = self.bands[hi] as f64;
        if hi > 0 && HZ[hi] != hz {
            let lo = HZ[hi - 1] as f64;
            let t = (hz as f64 / lo).ln() / (HZ[hi] as f64 / lo).ln();
            g = self.bands[hi - 1] as f64 * (1. - t) + g * t;
        }
        let bass = self.bass as f64;
        let overlap = ((g - 4.) / 8.).clamp(0., 1.);
        g += if self.legacy_bass {
            SHELF[i] * bass
        } else {
            PUNCH[i] * (bass - bass.min(8.) * overlap)
        };
        (g * 100.).round_ties_even() / 100.
    }

    pub fn gain_at_band(&self, i: usize) -> f64 {
        self.gain(KNOTS.binary_search(&HZ[i]).unwrap())
    }
    pub fn peak(&self) -> f64 {
        (0..KNOTS.len())
            .map(|i| self.gain(i))
            .fold(f64::NEG_INFINITY, f64::max)
    }
    pub fn reserve(&self) -> i32 {
        let peak = self.peak();
        self.held_db
            + if self.auto && peak > 0. {
                peak.ceil() as i32 + 1
            } else {
                0
            }
    }
    pub fn preamp(&self) -> i32 {
        self.master.min(48) - self.reserve()
    }
    pub fn system_preamp(&self) -> i32 {
        // If the optional limiter is absent, the underlying curve must remain at or below unity.
        let dry = if self.drive_version != 0 {
            -self.reserve()
        } else {
            self.preamp()
        };
        dry.min(-(self.peak().max(0.).ceil() as i32) - self.held_db)
    }
    pub fn uses_system_effect(&self) -> bool {
        self.enabled && self.master > 0 && self.drive_version != 0
    }
    pub fn level(&self, system: bool) -> i32 {
        if !self.enabled {
            0
        } else if system {
            self.system_preamp()
                + if self.uses_system_effect() {
                    self.master
                } else {
                    0
                }
        } else {
            self.preamp()
        }
    }
    pub fn boosted(&self) -> bool {
        self.enabled && (self.master > 0 || !self.auto || self.peak() + self.preamp() as f64 > 0.)
    }
    /// A cut can remove up to 37 dB of protective attenuation in one gesture.
    /// Keep the previous dry level for large changes. Reuse that headroom when
    /// the curve rises again, without stacking attenuation or limiting Master.
    pub fn protect_cut(self, mut next: Self, system: bool) -> Self {
        if !self.enabled || !next.enabled {
            next.held_db = 0;
            return next;
        }
        let attenuation = |m: Self| {
            if system {
                -m.system_preamp()
            } else {
                m.reserve()
            }
        };
        let previous = attenuation(self);
        next.held_db = 0;
        let diff = previous - attenuation(next);
        if diff > 2 || self.held_db > 0 {
            next.held_db = diff.clamp(0, 37);
        }
        next
    }
    pub fn needs_warning(&self, next: Self, system: bool) -> bool {
        let jump = next.level(system) - self.level(system);
        let lowering = next.enabled && self.enabled && next.master < self.master && jump <= 0;
        jump >= 6
            || (self.uses_system_effect() && !next.uses_system_effect())
            || (next.boosted() && !lowering)
            || (0..KNOTS.len()).any(|i| {
                let gain = |m: Self| if m.enabled { m.gain(i) } else { 0. };
                jump as f64 + gain(next) - gain(*self) >= 12.
            })
    }
    pub fn encode(&self) -> String {
        [
            self.enabled as i32,
            self.auto as i32,
            self.bass,
            self.master,
        ]
        .into_iter()
        .chain(self.bands)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",")
    }
    pub fn decode(line: &str) -> Result<Self, String> {
        let invalid = || "Неверные уровни в сохранённом профиле.".to_owned();
        let p: Vec<i32> = line
            .split(',')
            .map(|s| s.trim().parse().map_err(|_| invalid()))
            .collect::<Result<_, _>>()?;
        if p.len() != 14
            || !(0..=1).contains(&p[0])
            || !(0..=1).contains(&p[1])
            || !(0..=24).contains(&p[2])
            || !(-24..=48).contains(&p[3])
            || p[4..].iter().any(|v| !(-12..=12).contains(v))
        {
            return Err(invalid());
        }
        Ok(Self {
            enabled: p[0] != 0,
            auto: p[1] != 0,
            bass: p[2],
            master: p[3],
            bands: p[4..].try_into().unwrap(),
            ..Self::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_bass_curve() {
        let m = Mix::default().tone(1);
        assert_eq!(m.gain_at_band(0), 6.3);
        assert_eq!(m.gain_at_band(1), 10.);
        assert_eq!(m.reserve(), 11);
        assert_eq!(Mix::decode(&m.encode()).unwrap(), m);
        assert!(Mix::decode(&m.encode().replace(",6,", ",25,")).is_err());
    }
    #[test]
    fn bass_cut_does_not_authorize_other_gain_changes() {
        for system in [false, true] {
            for auto in [false, true] {
                for master in [0, 4] {
                    let high = Mix {
                        bass: 24,
                        master,
                        auto,
                        drive_version: if system { 4 } else { 0 },
                        ..Mix::default().tone(1)
                    };
                    for bass in [23, 10, 0] {
                        let low = Mix { bass, ..high };
                        let safe = high.protect_cut(low, system);
                        assert!(safe.level(system) - high.level(system) <= 2);
                        if low.level(system) - high.level(system) >= 6 {
                            assert!(high.needs_warning(low, system));
                        }
                        assert!(high.needs_warning(Mix { master: 18, ..low }, system));
                        assert!(high.needs_warning(
                            Mix {
                                bands: [12; 10],
                                ..low
                            },
                            system
                        ));
                    }
                }
            }
        }
        let high = Mix {
            bass: 20,
            ..Mix::default()
        };
        assert!(high.needs_warning(
            Mix {
                bass: 0,
                auto: false,
                ..high
            },
            false
        ));
        assert!(high.needs_warning(
            Mix {
                enabled: false,
                bass: 0,
                ..high
            },
            true
        ));
    }

    #[test]
    fn bass_cut_keeps_the_dry_level_until_manual_release() {
        for auto in [true, false] {
            for legacy_bass in [true, false] {
                let live = Mix {
                    bass: 24,
                    auto,
                    legacy_bass,
                    ..Mix::default()
                };
                let target = Mix {
                    bass: 0,
                    legacy_bass: false,
                    ..live
                };
                let cut = live.protect_cut(target, true);
                assert_eq!(cut.bass, 0);
                assert_eq!(cut.system_preamp(), live.system_preamp());
                assert_eq!(cut.protect_cut(live, true), live);
                assert_eq!(cut.protect_cut(cut, true), cut);
                assert_eq!(
                    cut.protect_cut(
                        Mix {
                            enabled: false,
                            ..cut
                        },
                        true
                    )
                    .held_db,
                    0
                );
            }
        }
    }
    #[test]
    fn dry_system_output_is_bounded_even_without_auto() {
        for i in 0..TONES.len() {
            let m = Mix {
                auto: false,
                master: 48,
                ..Mix::default().tone(i)
            };
            assert!(m.system_preamp() as f64 + m.peak() <= 0.);
            assert_eq!(Mix::default().recall(m).master, 0);
            assert!(Mix::default().needs_warning(m, false));
        }
    }
}
