use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, SQRT_2};

pub const BAND_COUNT: usize = 10;
pub const PROFILE_ORIGINAL: usize = 0;
pub const PROFILE_VALORANT: usize = 1;
pub const BUILT_IN_NAMES: [&str; 2] = ["Gốc", "Valorant"];

pub const MIN_FREQ_HZ: u16 = 20;
pub const MAX_FREQ_HZ: u16 = 20_000;
pub const MIN_Q: f64 = 0.1;
pub const MIN_GAIN_DB: f64 = -12.0;
pub const MAX_GAIN_DB: f64 = 10.0;
pub const MIN_PREAMP_DB: i8 = -30;
pub const MAX_PREAMP_DB: i8 = 0;

const REGISTER_SCALE: f64 = 256.0;
const MAX_REGISTER_Q: f64 = 10.0;
const GAIN_BACKOFF_RAW: i16 = 8;
const COEFFICIENT_SCALE: f64 = (1u32 << 30) as f64;
const COEFFICIENT_RATE_HZ: f64 = 96_000.0;
const PLAYBACK_RATE_HZ: f64 = 48_000.0;
const STORED_GAIN_LIMIT_DB: f64 = 24.0;
const RESPONSE_POINTS: usize = 400;
const PEAK_TOLERANCE_DB: f64 = 0.01;
const FLAT_FREQS_HZ: [u16; BAND_COUNT] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16_000];
const FLAT_Q: f64 = 0.75;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BandKind {
    LowShelf,
    Peak,
    HighShelf,
}

impl BandKind {
    pub const ALL: [Self; 3] = [Self::LowShelf, Self::Peak, Self::HighShelf];

    pub fn from_register(code: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.register() == code)
    }

    pub fn register(self) -> u8 {
        match self {
            Self::LowShelf => 1,
            Self::Peak => 2,
            Self::HighShelf => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::LowShelf => "Dải trầm",
            Self::Peak => "Điểm",
            Self::HighShelf => "Dải cao",
        }
    }

    pub fn max_q(self) -> f64 {
        MAX_REGISTER_Q / self.q_scale()
    }

    fn q_scale(self) -> f64 {
        match self {
            Self::Peak => 1.0,
            Self::LowShelf | Self::HighShelf => SQRT_2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EqBand {
    pub kind: BandKind,
    pub freq_hz: u16,
    pub q_raw: u16,
    pub gain_raw: i16,
}

impl EqBand {
    pub fn new(kind: BandKind, freq_hz: u16, q: f64, gain_db: f64) -> Self {
        let mut band = Self {
            kind,
            freq_hz,
            q_raw: 0,
            gain_raw: 0,
        };
        band.set_q(q);
        band.set_gain_db(gain_db);
        band
    }

    pub fn flat(slot: usize) -> Self {
        let freq = FLAT_FREQS_HZ[slot.min(BAND_COUNT - 1)];
        Self::new(BandKind::Peak, freq, FLAT_Q, 0.0)
    }

    pub fn q(&self) -> f64 {
        f64::from(self.q_raw) / REGISTER_SCALE / self.kind.q_scale()
    }

    pub fn set_q(&mut self, q: f64) {
        self.q_raw = (q * self.kind.q_scale() * REGISTER_SCALE).round() as u16;
    }

    pub fn gain_db(&self) -> f64 {
        f64::from(self.gain_raw) / REGISTER_SCALE
    }

    pub fn set_gain_db(&mut self, gain_db: f64) {
        self.gain_raw = (gain_db * REGISTER_SCALE).round() as i16;
    }

    pub fn set_kind(&mut self, kind: BandKind) {
        let q = self.q();
        self.kind = kind;
        self.set_q(q.min(kind.max_q()));
    }

    pub fn is_valid(&self) -> bool {
        (MIN_FREQ_HZ..=MAX_FREQ_HZ).contains(&self.freq_hz)
            && self.q_raw > 0
            && self.gain_db().abs() <= STORED_GAIN_LIMIT_DB
    }

    fn normalized(&self, rate_hz: f64) -> [f64; 5] {
        let a = 10f64.powf(self.gain_db() / 40.0);
        let (sin, cos) = (2.0 * PI * f64::from(self.freq_hz) / rate_hz).sin_cos();
        let alpha = sin / (2.0 * self.q());
        let (b, d) = match self.kind {
            BandKind::Peak => (
                [1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a],
                [1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a],
            ),
            BandKind::LowShelf | BandKind::HighShelf => {
                let side = if self.kind == BandKind::HighShelf {
                    cos
                } else {
                    -cos
                };
                let sign = if self.kind == BandKind::HighShelf {
                    -2.0
                } else {
                    2.0
                };
                let slope = 2.0 * a.sqrt() * alpha;
                let (up, down) = (a + 1.0, a - 1.0);
                (
                    [
                        a * (up + down * side + slope),
                        sign * a * (down + up * side),
                        a * (up + down * side - slope),
                    ],
                    [
                        up - down * side + slope,
                        -sign * (down - up * side),
                        up - down * side - slope,
                    ],
                )
            }
        };
        [
            b[0] / d[0],
            b[1] / d[0],
            b[2] / d[0],
            d[1] / d[0],
            d[2] / d[0],
        ]
    }

    pub fn coefficients(&self) -> Option<[i32; 5]> {
        let [b0, b1, b2, a1, a2] = self.normalized(COEFFICIENT_RATE_HZ);
        let mut out = [0i32; 5];
        for (slot, value) in out.iter_mut().zip([b0, b1, b2, -a1, -a2]) {
            let scaled = (value * COEFFICIENT_SCALE).round();
            if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&scaled) {
                return None;
            }
            *slot = scaled as i32;
        }
        Some(out)
    }

    pub fn within_dac_limits(mut self) -> Self {
        while self.gain_raw > 0 && self.coefficients().is_none() {
            self.gain_raw = (self.gain_raw - GAIN_BACKOFF_RAW).max(0);
        }
        self
    }

    fn response(&self) -> Option<Response> {
        (self.gain_raw != 0).then(|| Response(self.normalized(PLAYBACK_RATE_HZ)))
    }

    pub fn response_db(&self, freq_hz: f64) -> f64 {
        self.response().map_or(0.0, |r| r.db_at(freq_hz))
    }
}

struct Response([f64; 5]);

impl Response {
    fn db_at(&self, freq_hz: f64) -> f64 {
        let [b0, b1, b2, a1, a2] = self.0;
        let (sin1, cos1) = (2.0 * PI * freq_hz / PLAYBACK_RATE_HZ).sin_cos();
        let (sin2, cos2) = (2.0 * sin1 * cos1, 2.0 * cos1 * cos1 - 1.0);
        let power = |c0: f64, c1: f64, c2: f64| {
            let re = c0 + c1 * cos1 + c2 * cos2;
            let im = c1 * sin1 + c2 * sin2;
            re * re + im * im
        };
        10.0 * (power(b0, b1, b2) / power(1.0, a1, a2)).log10()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EqBank {
    pub bands: [EqBand; BAND_COUNT],
    pub preamp_db: i8,
}

impl Default for EqBank {
    fn default() -> Self {
        Self {
            bands: std::array::from_fn(EqBand::flat),
            preamp_db: 0,
        }
    }
}

impl EqBank {
    pub fn valorant() -> Self {
        let mut bank = Self::default();
        let tuned = [
            EqBand::new(BandKind::LowShelf, 95, 0.6, -9.0),
            EqBand::new(BandKind::Peak, 190, 0.9, -2.0),
            EqBand::new(BandKind::Peak, 2300, 1.6, 2.0),
            EqBand::new(BandKind::Peak, 3500, 2.5, 1.5),
            EqBand::new(BandKind::Peak, 5300, 1.3, -4.5),
            EqBand::new(BandKind::HighShelf, 9000, 0.7, 3.0),
        ];
        bank.bands[..tuned.len()].copy_from_slice(&tuned);
        bank.with_safe_preamp()
    }

    fn responses(&self) -> Vec<Response> {
        self.bands.iter().filter_map(EqBand::response).collect()
    }

    pub fn curve(&self) -> impl Iterator<Item = (f64, f64)> {
        let responses = self.responses();
        let (low, high) = (f64::from(MIN_FREQ_HZ), f64::from(MAX_FREQ_HZ));
        (0..RESPONSE_POINTS).map(move |i| {
            let position = i as f64 / (RESPONSE_POINTS - 1) as f64;
            let freq = low * (high / low).powf(position);
            (freq, responses.iter().map(|r| r.db_at(freq)).sum())
        })
    }

    pub fn safe_preamp_db(&self) -> i8 {
        let responses = self.responses();
        let centers = self.bands.iter().map(|band| {
            let freq = f64::from(band.freq_hz);
            responses.iter().map(|r| r.db_at(freq)).sum::<f64>()
        });
        let peak = self
            .curve()
            .map(|(_, db)| db)
            .chain(centers)
            .fold(0.0, f64::max);
        let needed = (peak - PEAK_TOLERANCE_DB).ceil().max(0.0);
        (-needed).max(f64::from(MIN_PREAMP_DB)) as i8
    }

    pub fn with_safe_preamp(mut self) -> Self {
        self.preamp_db = self.safe_preamp_db();
        self
    }

    pub fn is_valid(&self) -> bool {
        self.bands.iter().all(EqBand::is_valid)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EqTuning {
    pub bank: EqBank,
    pub auto_preamp: bool,
}

impl EqTuning {
    pub fn from_bank(bank: EqBank) -> Self {
        Self {
            bank,
            auto_preamp: bank.preamp_db == bank.safe_preamp_db(),
        }
    }

    pub fn set_band(&mut self, idx: usize, band: EqBand) {
        self.bank.bands[idx] = band;
        if self.auto_preamp {
            self.bank = self.bank.with_safe_preamp();
        }
    }

    pub fn set_preamp_db(&mut self, preamp_db: i8) {
        self.auto_preamp = false;
        self.bank.preamp_db = preamp_db;
    }

    pub fn set_auto_preamp(&mut self, enabled: bool) {
        self.auto_preamp = enabled;
        if enabled {
            self.bank = self.bank.with_safe_preamp();
        }
    }
}

impl Default for EqTuning {
    fn default() -> Self {
        Self::from_bank(EqBank::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_flat_bands_reproduce_the_factory_coefficients() {
        let bank = EqBank::default();
        assert_eq!(
            bank.bands[5].coefficients().unwrap(),
            [1073741824, -2053355152, 984019153, 2053355152, -984019153]
        );
        assert_eq!(
            bank.bands[8].coefficients().unwrap(),
            [1073741824, -1394831545, 536870912, 1394831545, -536870912]
        );
        assert_eq!(bank.bands[0].q_raw, 192);
        assert_eq!(bank.with_safe_preamp().preamp_db, 0);
    }

    #[test]
    fn test_shelf_q_is_stored_scaled_and_survives_a_kind_change() {
        let mut band = EqBand::new(BandKind::LowShelf, 105, 0.7, -8.0);
        assert_eq!(band.q_raw, 253);
        assert!((band.q() - 0.7).abs() < 0.003);
        band.set_kind(BandKind::Peak);
        assert_eq!(band.q_raw, 179);
        assert!((band.q() - 0.7).abs() < 0.003);
    }

    #[test]
    fn test_filters_reach_their_gain_where_expected() {
        let peak = EqBand::new(BandKind::Peak, 3000, 1.0, 4.0);
        assert!((peak.response_db(3000.0) - 4.0).abs() < 0.01);
        assert!(peak.response_db(60.0).abs() < 0.05);
        let low = EqBand::new(BandKind::LowShelf, 200, 0.7, -8.0);
        assert!((low.response_db(20.0) + 8.0).abs() < 0.1);
        assert!((low.response_db(200.0) + 4.0).abs() < 0.05);
        assert!(low.response_db(8000.0).abs() < 0.05);
        let high = EqBand::new(BandKind::HighShelf, 5000, 0.7, 3.0);
        assert!((high.response_db(5000.0) - 1.5).abs() < 0.05);
        assert!((high.response_db(20_000.0) - 3.0).abs() < 0.1);
        assert!(high.response_db(100.0).abs() < 0.05);
    }

    #[test]
    fn test_valorant_tames_shots_lifts_steps_and_cannot_clip() {
        let bank = EqBank::valorant();
        let at = |freq| bank.bands.iter().map(|b| b.response_db(freq)).sum::<f64>();
        assert!(bank.is_valid());
        assert_eq!(bank.preamp_db, -3);
        assert!(at(50.0) < -7.0);
        assert!(at(700.0).abs() < 0.6);
        assert!(at(2300.0) > 1.0);
        assert!(at(5500.0) < -3.0);
        assert!(at(12_000.0) > 1.5);
        assert!(bank
            .curve()
            .all(|(_, db)| db + f64::from(bank.preamp_db) <= 0.0));
    }

    #[test]
    fn test_boosts_stop_where_the_dac_registers_end() {
        let strong = EqBand::new(BandKind::HighShelf, 3000, 0.7, 10.0);
        assert_eq!(strong.coefficients(), None);
        let fitted = strong.within_dac_limits();
        assert!(fitted.coefficients().is_some());
        assert!(fitted.gain_db() > 0.0 && fitted.gain_db() < 10.0);
        let mut over = fitted;
        over.set_gain_db(fitted.gain_db() + 0.05);
        assert_eq!(over.coefficients(), None);
        let peak = EqBand::new(BandKind::Peak, 3000, 1.0, 10.0);
        assert_eq!(peak.within_dac_limits(), peak);
    }

    #[test]
    fn test_every_corner_of_the_ranges_is_accepted() {
        for kind in BandKind::ALL {
            for freq in [MIN_FREQ_HZ, 1000, MAX_FREQ_HZ] {
                for q in [MIN_Q, kind.max_q()] {
                    for gain in [MIN_GAIN_DB, MAX_GAIN_DB] {
                        let band = EqBand::new(kind, freq, q, gain);
                        assert!(band.is_valid());
                        assert!((band.q() - q).abs() < 0.003);
                        assert!(band.response_db(1000.0).is_finite());
                        let fitted = band.within_dac_limits();
                        assert!(fitted.coefficients().is_some());
                        assert!(gain > 0.0 || fitted == band);
                    }
                }
            }
        }
        let mut sharp = EqBand::new(BandKind::Peak, 1000, 10.0, 0.0);
        sharp.set_kind(BandKind::LowShelf);
        assert_eq!(sharp.q_raw, 2560);
    }

    #[test]
    fn test_a_narrow_peak_between_curve_points_still_counts_for_the_preamp() {
        for freq in (900..1100).step_by(7) {
            let mut bank = EqBank::default();
            bank.bands[0] = EqBand::new(BandKind::Peak, freq, 10.0, 10.0);
            assert_eq!(bank.safe_preamp_db(), -10);
        }
        let mut loud = EqBank::default();
        for band in &mut loud.bands {
            *band = EqBand::new(BandKind::Peak, 1000, 0.5, 10.0);
        }
        assert_eq!(loud.safe_preamp_db(), MIN_PREAMP_DB);
    }

    #[test]
    fn test_preamp_follows_the_bands_only_while_automatic() {
        let boost = EqBand::new(BandKind::Peak, 1000, 1.0, 5.0);
        let mut tuning = EqTuning::default();
        assert!(tuning.auto_preamp);
        tuning.set_band(0, boost);
        assert_eq!(tuning.bank.preamp_db, -5);
        tuning.set_preamp_db(-2);
        tuning.set_band(1, boost);
        assert!(!tuning.auto_preamp);
        assert_eq!(tuning.bank.preamp_db, -2);
        assert!(!EqTuning::from_bank(tuning.bank).auto_preamp);
        tuning.set_auto_preamp(true);
        assert_eq!(tuning.bank.preamp_db, -10);
    }

    #[test]
    fn test_out_of_range_bands_are_invalid() {
        let good = EqBand::flat(0);
        assert!(good.is_valid());
        assert!(!EqBand { freq_hz: 0, ..good }.is_valid());
        assert!(!EqBand { q_raw: 0, ..good }.is_valid());
        assert!(!EqBand {
            gain_raw: i16::MAX,
            ..good
        }
        .is_valid());
    }
}
