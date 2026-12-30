use crate::dac::eq::{BandKind, EqBand, EqBank, BAND_COUNT};
use std::time::Duration;

pub const DAC_VID: u16 = 0x3302;
pub const DAC_PID: u16 = 0x43E8;
pub const REPORT_LEN: usize = 64;
pub const REPORT_ID: u8 = 0x4B;

pub(super) const READ: u8 = 0x80;
pub(super) const WRITE: u8 = 0x01;
const CMD_SAVE_EQ: u8 = 0x01;
const CMD_PREAMP: u8 = 0x03;
const CMD_SAVE_PREAMP: u8 = 0x04;
const CMD_BAND: u8 = 0x09;
const CMD_APPLY: u8 = 0x0A;
const BAND_WRITE_LEN: u8 = 0x21;
const ERASED: u8 = 0xFF;
const WRITE_ATTEMPTS: usize = 2;

const BAND_PAUSE: Duration = Duration::from_millis(25);
const APPLY_PAUSE: Duration = Duration::from_millis(50);
const SAVE_PAUSE: Duration = Duration::from_millis(200);

pub type Report = [u8; REPORT_LEN];

pub trait DacPort {
    fn send(&mut self, report: &Report) -> Result<(), String>;
    fn request(
        &mut self,
        report: &Report,
        accept: &dyn Fn(&Report) -> bool,
    ) -> Result<Report, String>;
    fn pause(&mut self, duration: Duration);
}

pub(super) fn report(payload: &[u8]) -> Report {
    let mut out = [0u8; REPORT_LEN];
    out[0] = REPORT_ID;
    out[1..=payload.len()].copy_from_slice(payload);
    out
}

fn u16_at(report: &Report, at: usize) -> u16 {
    u16::from_le_bytes([report[at], report[at + 1]])
}

pub(super) fn is_reply(report: &Report, cmd: u8) -> bool {
    report[0] == REPORT_ID && report[1] == READ && report[2] == cmd
}

fn band_write(idx: usize, band: &EqBand, slot: u8) -> Result<Report, String> {
    let coefficients = band
        .coefficients()
        .ok_or("Dải EQ này vượt giới hạn của DAC. Giảm mức tăng hoặc đổi tần số.")?;
    let mut out = report(&[WRITE, CMD_BAND, BAND_WRITE_LEN, 0, idx as u8]);
    for (i, value) in coefficients.iter().enumerate() {
        out[8 + i * 4..12 + i * 4].copy_from_slice(&value.to_le_bytes());
    }
    out[28..30].copy_from_slice(&band.freq_hz.to_le_bytes());
    out[30..32].copy_from_slice(&band.q_raw.to_le_bytes());
    out[32..34].copy_from_slice(&band.gain_raw.to_le_bytes());
    out[34] = band.kind.register();
    out[36] = slot;
    Ok(out)
}

fn parse_band(reply: &Report, idx: usize) -> Result<EqBand, String> {
    let (freq_hz, q_raw, kind) = (u16_at(reply, 28), u16_at(reply, 30), reply[34]);
    if freq_hz == 0 || q_raw == 0 || kind == 0 || kind == ERASED {
        return Ok(EqBand::flat(idx));
    }
    let band = BandKind::from_register(kind).map(|kind| EqBand {
        kind,
        freq_hz,
        q_raw,
        gain_raw: u16_at(reply, 32) as i16,
    });
    band.filter(EqBand::is_valid).ok_or_else(|| {
        format!(
            "Dải EQ {} trong DAC có dạng LogiLite chưa hỗ trợ nên không đụng vào",
            idx + 1
        )
    })
}

fn read_band(port: &mut impl DacPort, idx: usize) -> Result<(EqBand, u8), String> {
    let reply = port.request(&report(&[READ, CMD_BAND, 0, 0, idx as u8]), &|r| {
        is_reply(r, CMD_BAND) && usize::from(r[5]) == idx
    })?;
    Ok((parse_band(&reply, idx)?, reply[36]))
}

fn read_preamp(port: &mut impl DacPort) -> Result<i8, String> {
    let reply = port.request(&report(&[READ, CMD_PREAMP]), &|r| is_reply(r, CMD_PREAMP))?;
    Ok(reply[5] as i8)
}

pub fn read_bank(port: &mut impl DacPort) -> Result<(EqBank, u8), String> {
    let mut bank = EqBank::default();
    let mut slot = 0;
    for (idx, band) in bank.bands.iter_mut().enumerate() {
        (*band, slot) = read_band(port, idx)?;
    }
    bank.preamp_db = read_preamp(port)?;
    Ok((bank, slot))
}

fn write_preamp(port: &mut impl DacPort, preamp_db: i8) -> Result<(), String> {
    port.send(&report(&[WRITE, CMD_PREAMP, 2, 0, preamp_db as u8]))?;
    port.pause(APPLY_PAUSE);
    Ok(())
}

fn write_once(
    port: &mut impl DacPort,
    current: &EqBank,
    target: &EqBank,
    frames: &[(usize, Report)],
) -> Result<bool, String> {
    if target.preamp_db < current.preamp_db {
        write_preamp(port, target.preamp_db)?;
    }
    for (_, frame) in frames {
        port.send(frame)?;
        port.pause(BAND_PAUSE);
    }
    if !frames.is_empty() {
        port.send(&report(&[WRITE, CMD_APPLY, 4, 0, 0, 0xFF, 0xFF]))?;
        port.pause(APPLY_PAUSE);
    }
    write_preamp(port, target.preamp_db)?;
    for (idx, _) in frames {
        if read_band(port, *idx)?.0 != target.bands[*idx] {
            return Ok(false);
        }
    }
    Ok(read_preamp(port)? == target.preamp_db)
}

fn write_bands(
    port: &mut impl DacPort,
    current: &EqBank,
    target: &EqBank,
    slot: u8,
    indices: impl Iterator<Item = usize>,
) -> Result<(), String> {
    let frames = indices
        .map(|idx| Ok((idx, band_write(idx, &target.bands[idx], slot)?)))
        .collect::<Result<Vec<_>, String>>()?;
    for _ in 0..WRITE_ATTEMPTS {
        if write_once(port, current, target, &frames)? {
            return Ok(());
        }
    }
    Err("DAC không giữ đúng giá trị EQ vừa ghi. Nhấn Đọc lại rồi thử lại.".into())
}

pub fn write_changes(
    port: &mut impl DacPort,
    current: &EqBank,
    target: &EqBank,
    slot: u8,
) -> Result<(), String> {
    let changed = (0..BAND_COUNT).filter(|idx| current.bands[*idx] != target.bands[*idx]);
    write_bands(port, current, target, slot, changed)
}

pub fn write_bank(
    port: &mut impl DacPort,
    current: &EqBank,
    target: &EqBank,
    slot: u8,
) -> Result<(), String> {
    write_bands(port, current, target, slot, 0..BAND_COUNT)
}

pub fn save_to_flash(port: &mut impl DacPort) -> Result<(), String> {
    for cmd in [CMD_SAVE_EQ, CMD_SAVE_PREAMP] {
        port.send(&report(&[WRITE, cmd]))?;
        port.pause(SAVE_PAUSE);
    }
    Ok(())
}

#[cfg(test)]
pub mod fake {
    use super::*;
    use crate::dac::options::{CMD_AMP_CLASS, CMD_BALANCE, CMD_FILTER, CMD_GAIN_MODE};

    pub struct FakeDac {
        pub bands: [Report; BAND_COUNT],
        pub preamp: i8,
        pub slot: u8,
        pub filter: u8,
        pub amp_class: u8,
        pub gain_mode: u8,
        pub balance: [u8; 2],
        pub sent: Vec<Report>,
        pub drop_band_writes: usize,
        pub offline: bool,
    }

    impl Default for FakeDac {
        fn default() -> Self {
            Self {
                bands: std::array::from_fn(|i| band_write(i, &EqBand::flat(i), 1).unwrap()),
                preamp: 0,
                slot: 1,
                filter: 1,
                amp_class: 1,
                gain_mode: 0,
                balance: [0; 2],
                sent: Vec::new(),
                drop_band_writes: 0,
                offline: false,
            }
        }
    }

    impl FakeDac {
        pub fn count(&self, cmd: u8) -> usize {
            self.sent.iter().filter(|r| r[2] == cmd).count()
        }

        pub fn saves(&self) -> (usize, usize) {
            (self.count(CMD_SAVE_EQ), self.count(CMD_SAVE_PREAMP))
        }

        pub fn band_writes(&self) -> usize {
            self.count(CMD_BAND)
        }
    }

    impl DacPort for FakeDac {
        fn send(&mut self, report: &Report) -> Result<(), String> {
            if self.offline {
                return Err("offline".into());
            }
            assert_eq!((report[0], report[1]), (REPORT_ID, WRITE));
            self.sent.push(*report);
            match report[2] {
                CMD_BAND if self.drop_band_writes > 0 => self.drop_band_writes -= 1,
                CMD_BAND => self.bands[usize::from(report[5])] = *report,
                CMD_PREAMP => self.preamp = report[5] as i8,
                CMD_FILTER => self.filter = report[4],
                CMD_AMP_CLASS => self.amp_class = report[4],
                CMD_GAIN_MODE => self.gain_mode = report[4],
                CMD_BALANCE => self.balance[usize::from(report[4])] = report[6],
                CMD_APPLY | CMD_SAVE_EQ | CMD_SAVE_PREAMP => {}
                other => panic!("unexpected write command {other:#04x}"),
            }
            Ok(())
        }

        fn request(
            &mut self,
            report: &Report,
            accept: &dyn Fn(&Report) -> bool,
        ) -> Result<Report, String> {
            if self.offline {
                return Err("offline".into());
            }
            let mut reply = *report;
            match report[2] {
                CMD_BAND => {
                    reply = self.bands[usize::from(report[5])];
                    reply[3] = 0;
                    reply[36] = self.slot;
                }
                CMD_PREAMP => reply[5] = self.preamp as u8,
                CMD_FILTER => reply[4] = self.filter,
                CMD_AMP_CLASS => reply[4] = self.amp_class,
                CMD_GAIN_MODE => reply[4] = self.gain_mode,
                CMD_BALANCE => reply[6] = self.balance[usize::from(report[4])],
                other => panic!("unexpected read command {other:#04x}"),
            }
            reply[1] = READ;
            assert!(accept(&reply));
            Ok(reply)
        }

        fn pause(&mut self, _duration: Duration) {}
    }
}

#[cfg(test)]
mod tests {
    use super::fake::FakeDac;
    use super::*;

    #[test]
    fn test_band_frame_matches_the_measured_layout() {
        let band = EqBand::new(BandKind::LowShelf, 105, 0.55, -8.0);
        let frame = band_write(3, &band, 1).unwrap();
        assert_eq!(frame[..8], [0x4B, 0x01, 0x09, 0x21, 0, 3, 0, 0]);
        assert_eq!(frame[28..30], 105u16.to_le_bytes());
        assert_eq!(frame[30..32], 199u16.to_le_bytes());
        assert_eq!(frame[32..34], (-2048i16).to_le_bytes());
        assert_eq!(frame[34..38], [1, 0, 1, 0]);
        assert_eq!(frame[8..12], band.coefficients().unwrap()[0].to_le_bytes());
    }

    #[test]
    fn test_bank_roundtrip_writes_everything_and_echoes_the_slot() {
        let mut dac = FakeDac::default();
        let (current, slot) = read_bank(&mut dac).unwrap();
        assert_eq!((current, slot), (EqBank::default(), 1));
        let target = EqBank::valorant();
        write_bank(&mut dac, &current, &target, slot).unwrap();
        assert_eq!(read_bank(&mut dac).unwrap().0, target);
        assert_eq!(dac.band_writes(), BAND_COUNT);
        assert_eq!(dac.saves(), (0, 0));
        assert!(dac.sent.iter().all(|r| r[2] != CMD_BAND || r[36] == 1));
        save_to_flash(&mut dac).unwrap();
        assert_eq!(dac.saves(), (1, 1));
    }

    #[test]
    fn test_volume_drops_before_louder_bands_arrive() {
        let mut dac = FakeDac::default();
        write_bank(&mut dac, &EqBank::default(), &EqBank::valorant(), 1).unwrap();
        assert_eq!(dac.sent[0][2], CMD_PREAMP);
        dac.sent.clear();
        write_bank(&mut dac, &EqBank::valorant(), &EqBank::default(), 1).unwrap();
        assert_eq!(dac.sent[0][2], CMD_BAND);
    }

    #[test]
    fn test_a_preamp_change_alone_touches_no_band() {
        let mut dac = FakeDac::default();
        let target = EqBank {
            preamp_db: -6,
            ..Default::default()
        };
        write_changes(&mut dac, &EqBank::default(), &target, 1).unwrap();
        assert_eq!(dac.preamp, -6);
        assert!(dac.sent.iter().all(|r| r[2] == CMD_PREAMP));
    }

    #[test]
    fn test_a_lost_frame_is_sent_again_and_a_dead_band_is_reported() {
        let mut dac = FakeDac {
            drop_band_writes: 1,
            ..Default::default()
        };
        let mut target = EqBank::default();
        target.bands[4].set_gain_db(-3.0);
        write_changes(&mut dac, &EqBank::default(), &target, 1).unwrap();
        assert_eq!(dac.band_writes(), 2);
        dac.drop_band_writes = usize::MAX;
        assert!(write_changes(&mut dac, &target, &EqBank::default(), 1).is_err());
    }

    #[test]
    fn test_empty_slots_read_as_flat_and_unknown_filters_are_refused() {
        let mut dac = FakeDac::default();
        dac.bands[2][28..35].fill(0);
        assert_eq!(read_bank(&mut dac).unwrap().0, EqBank::default());
        dac.bands[2] = band_write(2, &EqBand::flat(2), 1).unwrap();
        dac.bands[2][34] = 4;
        assert!(read_bank(&mut dac).unwrap_err().contains("Dải EQ 3"));
    }
}
