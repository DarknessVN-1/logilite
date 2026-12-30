use crate::dac::protocol::{is_reply, report, DacPort, Report, READ, WRITE};
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const FILTER_LABELS: [&str; 5] = ["FAST-LL", "FAST-PC", "SLOW-LL", "SLOW-PC", "NON-OS"];
pub const MAX_BALANCE: i8 = 15;

pub(super) const CMD_FILTER: u8 = 0x11;
pub(super) const CMD_BALANCE: u8 = 0x16;
pub(super) const CMD_GAIN_MODE: u8 = 0x19;
pub(super) const CMD_AMP_CLASS: u8 = 0x1D;
const LEFT: u8 = 0;
const RIGHT: u8 = 1;
const WRITE_PAUSE: Duration = Duration::from_millis(50);
const WRITE_ATTEMPTS: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DacOptions {
    pub filter: u8,
    pub class_ab: bool,
    pub high_gain: bool,
    pub balance: i8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DacOption {
    Filter(u8),
    ClassAb(bool),
    HighGain(bool),
    Balance(i8),
}

impl DacOption {
    pub fn is_valid(self) -> bool {
        match self {
            Self::Filter(filter) => usize::from(filter) < FILTER_LABELS.len(),
            Self::Balance(balance) => (-MAX_BALANCE..=MAX_BALANCE).contains(&balance),
            Self::ClassAb(_) | Self::HighGain(_) => true,
        }
    }

    fn frames(self) -> Vec<Report> {
        let single = |cmd, value| vec![report(&[WRITE, cmd, 1, value])];
        match self {
            Self::Filter(filter) => single(CMD_FILTER, filter + 1),
            Self::ClassAb(class_ab) => single(CMD_AMP_CLASS, u8::from(class_ab)),
            Self::HighGain(high_gain) => single(CMD_GAIN_MODE, u8::from(high_gain)),
            Self::Balance(balance) => {
                let cut = |channel, steps: i8| {
                    let attenuation = steps.max(0).wrapping_neg() as u8;
                    report(&[WRITE, CMD_BALANCE, 4, channel, 0, attenuation])
                };
                vec![cut(RIGHT, balance.wrapping_neg()), cut(LEFT, balance)]
            }
        }
    }
}

impl DacOptions {
    pub fn with(mut self, option: DacOption) -> Self {
        match option {
            DacOption::Filter(filter) => self.filter = filter,
            DacOption::ClassAb(class_ab) => self.class_ab = class_ab,
            DacOption::HighGain(high_gain) => self.high_gain = high_gain,
            DacOption::Balance(balance) => self.balance = balance,
        }
        self
    }

    pub fn as_list(&self) -> [DacOption; 4] {
        [
            DacOption::HighGain(self.high_gain),
            DacOption::Filter(self.filter),
            DacOption::ClassAb(self.class_ab),
            DacOption::Balance(self.balance),
        ]
    }

    pub fn is_valid(&self) -> bool {
        self.as_list().into_iter().all(DacOption::is_valid)
    }
}

fn unknown(name: &str, value: u8) -> String {
    format!("DAC báo {name} = {value}, LogiLite chưa hỗ trợ")
}

fn read_value(port: &mut impl DacPort, cmd: u8) -> Result<u8, String> {
    let reply = port.request(&report(&[READ, cmd]), &|r| is_reply(r, cmd))?;
    Ok(reply[4])
}

fn read_flag(port: &mut impl DacPort, cmd: u8, name: &str) -> Result<bool, String> {
    match read_value(port, cmd)? {
        0 => Ok(false),
        1 => Ok(true),
        other => Err(unknown(name, other)),
    }
}

fn read_cut(port: &mut impl DacPort, channel: u8) -> Result<i8, String> {
    let reply = port.request(&report(&[READ, CMD_BALANCE, 2, channel]), &|r| {
        is_reply(r, CMD_BALANCE) && r[4] == channel
    })?;
    let steps = reply[6].wrapping_neg();
    if steps > MAX_BALANCE as u8 {
        return Err(unknown("cân bằng", reply[6]));
    }
    Ok(steps as i8)
}

pub fn read_options(port: &mut impl DacPort) -> Result<DacOptions, String> {
    let filter = read_value(port, CMD_FILTER)?;
    if !(1..=FILTER_LABELS.len()).contains(&usize::from(filter)) {
        return Err(unknown("bộ lọc", filter));
    }
    Ok(DacOptions {
        filter: filter - 1,
        class_ab: read_flag(port, CMD_AMP_CLASS, "Class")?,
        high_gain: read_flag(port, CMD_GAIN_MODE, "Gain")?,
        balance: read_cut(port, LEFT)? - read_cut(port, RIGHT)?,
    })
}

pub fn write_option(port: &mut impl DacPort, option: DacOption) -> Result<DacOptions, String> {
    for _ in 0..WRITE_ATTEMPTS {
        for frame in option.frames() {
            port.send(&frame)?;
            port.pause(WRITE_PAUSE);
        }
        let stored = read_options(port)?;
        if stored.with(option) == stored {
            return Ok(stored);
        }
    }
    Err("DAC không giữ đúng cài đặt vừa ghi. Nhấn Đọc lại rồi thử lại.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dac::protocol::fake::FakeDac;

    #[test]
    fn test_frames_match_the_captured_vendor_frames() {
        let payload = |option: DacOption| -> Vec<Vec<u8>> {
            let frames = option.frames();
            frames.iter().map(|f| f[..8].to_vec()).collect()
        };
        assert_eq!(
            payload(DacOption::Filter(3)),
            [[0x4B, 0x01, 0x11, 1, 4, 0, 0, 0]]
        );
        assert_eq!(
            payload(DacOption::ClassAb(true)),
            [[0x4B, 0x01, 0x1D, 1, 1, 0, 0, 0]]
        );
        assert_eq!(
            payload(DacOption::HighGain(false)),
            [[0x4B, 0x01, 0x19, 1, 0, 0, 0, 0]]
        );
        assert_eq!(
            payload(DacOption::Balance(-15)),
            [
                [0x4B, 0x01, 0x16, 4, 1, 0, 0xF1, 0],
                [0x4B, 0x01, 0x16, 4, 0, 0, 0, 0]
            ]
        );
        assert_eq!(
            payload(DacOption::Balance(1)),
            [
                [0x4B, 0x01, 0x16, 4, 1, 0, 0, 0],
                [0x4B, 0x01, 0x16, 4, 0, 0, 0xFF, 0]
            ]
        );
    }

    #[test]
    fn test_every_option_is_written_and_read_back() {
        let mut dac = FakeDac::default();
        let original = read_options(&mut dac).unwrap();
        for option in [
            DacOption::Filter(4),
            DacOption::ClassAb(!original.class_ab),
            DacOption::HighGain(!original.high_gain),
            DacOption::Balance(-7),
            DacOption::Balance(7),
        ] {
            let stored = write_option(&mut dac, option).unwrap();
            assert_eq!(stored.with(option), stored);
        }
        for option in original.as_list() {
            write_option(&mut dac, option).unwrap();
        }
        assert_eq!(read_options(&mut dac).unwrap(), original);
        assert_eq!(dac.saves(), (0, 0));
    }

    #[test]
    fn test_unknown_values_are_reported_instead_of_guessed() {
        let mut dac = FakeDac {
            filter: 6,
            ..Default::default()
        };
        assert!(read_options(&mut dac).unwrap_err().contains("bộ lọc"));
        dac.filter = 1;
        dac.balance = [0, 200];
        assert!(read_options(&mut dac).is_err());
        assert!(!DacOption::Filter(5).is_valid());
        assert!(!DacOption::Balance(16).is_valid());
        assert!(!DacOption::Balance(i8::MIN).is_valid());
    }
}
