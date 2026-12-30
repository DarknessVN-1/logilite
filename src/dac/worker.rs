use crate::dac::eq::{
    EqBank, EqTuning, BUILT_IN_NAMES, MAX_PREAMP_DB, MIN_PREAMP_DB, PROFILE_ORIGINAL,
    PROFILE_VALORANT,
};
use crate::dac::options::{read_options, write_option, DacOption, DacOptions};
use crate::dac::protocol::{read_bank, save_to_flash, write_bank, write_changes, DacPort};
use crate::dac::store::{self, DacStore, EqProfile, MAX_PROFILES};
use crate::dac::transport::{HidDac, OpenError};
use crate::monitor::auto_switch::{running_profile, AutoSwitch};
use crate::monitor::picture;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

const CONNECT_RETRY_DELAY: Duration = Duration::from_secs(2);
const CONNECT_RETRIES: u8 = 5;
const AUTO_SWITCH_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DacSnapshot {
    pub connected: bool,
    pub tuning: EqTuning,
    pub options: Option<DacOptions>,
    pub profiles: Vec<EqProfile>,
    pub active_profile: usize,
    pub auto_switch: bool,
}

impl Default for DacSnapshot {
    fn default() -> Self {
        Self {
            connected: false,
            tuning: EqTuning::default(),
            options: None,
            profiles: store::built_in_profiles(EqBank::default()),
            active_profile: PROFILE_ORIGINAL,
            auto_switch: false,
        }
    }
}

impl DacSnapshot {
    pub fn active(&self) -> Option<&EqProfile> {
        self.profiles.get(self.active_profile)
    }

    pub fn active_name(&self) -> &str {
        self.active().map_or("", |profile| &profile.name)
    }

    pub fn differs_from_profile(&self, tuning: &EqTuning) -> bool {
        self.connected && self.active().map(|profile| &profile.tuning) != Some(tuning)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DacCommand {
    RefreshAll,
    ReconcileConnection,
    SetTuning(EqTuning),
    ApplyProfile(usize),
    SaveProfile(usize),
    ResetProfile(usize),
    CreateProfile(String),
    RenameProfile(usize, String),
    DeleteProfile(usize),
    SetOption(DacOption),
    ResetOptions,
    SetAutoSwitch(bool),
    Shutdown,
}

impl DacCommand {
    fn is_live_edit(&self) -> bool {
        matches!(self, Self::SetTuning(_) | Self::SetOption(_))
    }

    fn replaces(&self, older: &Self) -> bool {
        match (self, older) {
            (Self::SetTuning(_), Self::SetTuning(_)) => true,
            (Self::SetOption(new), Self::SetOption(old)) => {
                std::mem::discriminant(new) == std::mem::discriminant(old)
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone)]
pub enum DacEvent {
    Snapshot(Box<DacSnapshot>),
    Toast { is_error: bool, message: String },
    Busy(bool),
}

pub struct DacWorker {
    tx: Sender<DacCommand>,
    join_handle: Option<thread::JoinHandle<()>>,
}

impl DacWorker {
    pub fn spawn<F>(on_event: F) -> Self
    where
        F: Fn(DacEvent) + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        let join_handle = thread::Builder::new()
            .name("logilite-dac".into())
            .spawn(move || worker_loop(rx, on_event))
            .expect("spawn dac worker");
        Self {
            tx,
            join_handle: Some(join_handle),
        }
    }

    pub fn send(&self, cmd: DacCommand) {
        let _ = self.tx.send(cmd);
    }

    pub fn shutdown(&mut self) {
        let _ = self.tx.send(DacCommand::Shutdown);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

pub fn coalesce(commands: Vec<DacCommand>) -> Vec<DacCommand> {
    let mut out: Vec<DacCommand> = Vec::with_capacity(commands.len());
    for cmd in commands {
        if cmd.is_live_edit() {
            let start = out
                .iter()
                .rposition(|c| !c.is_live_edit())
                .map_or(0, |barrier| barrier + 1);
            if let Some(old) = out[start..].iter().position(|c| cmd.replaces(c)) {
                out.remove(start + old);
            }
        } else if out.last() == Some(&cmd) {
            continue;
        }
        out.push(cmd);
    }
    out
}

pub struct Session {
    pub snap: DacSnapshot,
    path: PathBuf,
    store: Option<DacStore>,
    slot: u8,
}

impl Session {
    pub fn new(path: PathBuf) -> Self {
        Self {
            snap: DacSnapshot::default(),
            path,
            store: None,
            slot: 0,
        }
    }

    fn publish_store(&mut self) {
        if let Some(store) = &self.store {
            self.snap.profiles = store.profiles.clone();
            self.snap.active_profile = store.active_profile;
            self.snap.auto_switch = store.auto_switch;
        }
    }

    fn store(&self) -> Result<&DacStore, String> {
        self.store
            .as_ref()
            .ok_or_else(|| "Chưa đọc được EQ gốc của DAC".to_string())
    }

    fn update_store(&mut self, change: impl FnOnce(&mut DacStore)) -> Result<(), String> {
        let store = self.store.as_mut().ok_or("Chưa đọc được EQ gốc của DAC")?;
        let mut next = store.clone();
        change(&mut next);
        if next != *store {
            store::save(&self.path, &next)?;
            *store = next;
        }
        self.publish_store();
        Ok(())
    }

    pub fn reload(&mut self, port: &mut impl DacPort) -> Result<(), String> {
        let (bank, slot) = read_bank(port)?;
        self.slot = slot;
        self.snap.options = read_options(port).ok();
        if self.store.is_none() {
            self.store = Some(match store::load(&self.path)? {
                Some(store) => store,
                None => {
                    let seeded = DacStore::seeded_from(bank);
                    store::save(&self.path, &seeded)?;
                    seeded
                }
            });
        }
        if let Some(options) = self.snap.options {
            self.update_store(|store| {
                store.first_options.get_or_insert(options);
            })?;
        }
        self.publish_store();
        self.snap.tuning = match self.snap.active() {
            Some(profile) if profile.tuning.bank == bank => profile.tuning,
            _ => EqTuning::from_bank(bank),
        };
        self.snap.connected = true;
        Ok(())
    }

    fn profile(&self, idx: usize) -> Result<EqProfile, String> {
        self.snap
            .profiles
            .get(idx)
            .cloned()
            .ok_or_else(|| "Profile EQ không tồn tại".to_string())
    }

    fn user_profile(&self, idx: usize) -> Result<EqProfile, String> {
        if idx < BUILT_IN_NAMES.len() {
            return Err("Hai profile có sẵn không đổi tên hay xóa được".into());
        }
        self.profile(idx)
    }

    fn apply(&mut self, port: &mut impl DacPort, target: EqTuning) -> Result<(), String> {
        write_bank(port, &self.snap.tuning.bank, &target.bank, self.slot)?;
        self.snap.tuning = target;
        save_to_flash(port)
    }

    pub fn run(
        &mut self,
        port: &mut impl DacPort,
        cmd: &DacCommand,
    ) -> Result<Option<String>, String> {
        match cmd {
            DacCommand::SetTuning(target) => {
                let current = self.snap.tuning.bank;
                let preamp_db = target.bank.preamp_db;
                let preamp_ok = (MIN_PREAMP_DB..=MAX_PREAMP_DB).contains(&preamp_db)
                    || preamp_db == current.preamp_db;
                if !target.bank.is_valid() || !preamp_ok {
                    return Err("EQ có giá trị không hợp lệ".into());
                }
                write_changes(port, &current, &target.bank, self.slot)?;
                self.snap.tuning = *target;
                Ok(None)
            }
            DacCommand::ApplyProfile(idx) => {
                let profile = self.profile(*idx)?;
                self.apply(port, profile.tuning)?;
                self.update_store(|store| store.active_profile = *idx)?;
                Ok(Some(format!("Đã bật EQ {}", profile.name)))
            }
            DacCommand::SaveProfile(idx) => {
                let name = self.profile(*idx)?.name;
                let tuning = self.snap.tuning;
                self.update_store(|store| {
                    store.profiles[*idx].tuning = tuning;
                    store.active_profile = *idx;
                })?;
                save_to_flash(port)?;
                Ok(Some(format!("Đã lưu vào EQ {name}")))
            }
            DacCommand::ResetProfile(idx) => {
                let name = self.profile(*idx)?.name;
                let factory = self
                    .store()?
                    .factory_tuning(*idx)
                    .ok_or("Profile tự tạo không có bản mặc định")?;
                self.update_store(|store| store.profiles[*idx].tuning = factory)?;
                if self.snap.active_profile == *idx {
                    self.apply(port, factory)?;
                }
                Ok(Some(format!("Đã đưa EQ {name} về mặc định")))
            }
            DacCommand::CreateProfile(name) => {
                let store = self.store()?;
                if store.profiles.len() >= MAX_PROFILES {
                    return Err(format!("Chỉ chứa được {MAX_PROFILES} profile EQ"));
                }
                let name = store.checked_name(name, None)?;
                let profile = EqProfile {
                    name: name.clone(),
                    tuning: self.snap.tuning,
                };
                self.update_store(|store| {
                    store.active_profile = store.profiles.len();
                    store.profiles.push(profile);
                })?;
                save_to_flash(port)?;
                Ok(Some(format!("Đã tạo EQ {name}")))
            }
            DacCommand::RenameProfile(idx, name) => {
                self.user_profile(*idx)?;
                let name = self.store()?.checked_name(name, Some(*idx))?;
                self.update_store(|store| store.profiles[*idx].name.clone_from(&name))?;
                Ok(Some(format!("Đã đổi tên thành {name}")))
            }
            DacCommand::DeleteProfile(idx) => {
                let name = self.user_profile(*idx)?.name;
                let active = self.snap.active_profile;
                if active == *idx {
                    let original = self.profile(PROFILE_ORIGINAL)?.tuning;
                    self.apply(port, original)?;
                }
                self.update_store(|store| {
                    store.profiles.remove(*idx);
                    store.active_profile = match active {
                        active if active == *idx => PROFILE_ORIGINAL,
                        active => active - usize::from(active > *idx),
                    };
                })?;
                Ok(Some(format!("Đã xóa EQ {name}")))
            }
            DacCommand::SetOption(option) => {
                if !option.is_valid() {
                    return Err("Cài đặt DAC có giá trị không hợp lệ".into());
                }
                self.snap.options = Some(write_option(port, *option)?);
                Ok(None)
            }
            DacCommand::ResetOptions => {
                let original = self
                    .store()?
                    .first_options
                    .ok_or("Chưa đọc được cài đặt gốc của DAC")?;
                for option in original.as_list() {
                    self.snap.options = Some(write_option(port, option)?);
                }
                Ok(Some("Đã trả lại cài đặt DAC ban đầu".into()))
            }
            DacCommand::SetAutoSwitch(enabled) => {
                self.update_store(|store| store.auto_switch = *enabled)?;
                Ok(None)
            }
            DacCommand::RefreshAll | DacCommand::ReconcileConnection => {
                self.reload(port).map(|_| None)
            }
            DacCommand::Shutdown => Ok(None),
        }
    }
}

fn run_batch(
    session: &mut Session,
    commands: &[DacCommand],
    on_event: &impl Fn(DacEvent),
) -> Result<(), OpenError> {
    let mut port = HidDac::open()?;
    if !session.snap.connected {
        session.reload(&mut port).map_err(OpenError::Busy)?;
    }
    for cmd in commands {
        match session.run(&mut port, cmd) {
            Ok(None) => {}
            Ok(Some(message)) => on_event(DacEvent::Toast {
                is_error: false,
                message,
            }),
            Err(message) => {
                on_event(DacEvent::Toast {
                    is_error: true,
                    message,
                });
                if session.reload(&mut port).is_err() {
                    session.snap.connected = false;
                    break;
                }
            }
        }
    }
    Ok(())
}

fn next_auto_command(
    session: &Session,
    auto: &mut AutoSwitch,
    running: Option<usize>,
) -> Option<DacCommand> {
    let game = (running == Some(picture::PROFILE_VALORANT)).then_some(PROFILE_VALORANT);
    let unsaved = session.snap.differs_from_profile(&session.snap.tuning);
    auto.step(game, session.snap.active_profile, unsaved)
        .map(DacCommand::ApplyProfile)
}

fn worker_loop<F: Fn(DacEvent)>(rx: Receiver<DacCommand>, on_event: F) {
    let mut auto = AutoSwitch::default();
    let mut session = Session::new(store::store_path());
    let mut retries = CONNECT_RETRIES;
    let mut batch = vec![DacCommand::ReconcileConnection];
    loop {
        batch.extend(rx.try_iter());
        if batch.contains(&DacCommand::Shutdown) {
            return;
        }
        let commands = coalesce(std::mem::take(&mut batch));
        let user_asked = commands
            .iter()
            .any(|cmd| *cmd != DacCommand::ReconcileConnection);
        let before = session.snap.clone();
        if user_asked {
            on_event(DacEvent::Busy(true));
        }
        match run_batch(&mut session, &commands, &on_event) {
            Ok(()) => retries = CONNECT_RETRIES,
            Err(error) => {
                session.snap.connected = false;
                let message = match error {
                    OpenError::NotFound => {
                        retries = 0;
                        "Không thấy Black Pearl. DAC chỉ hiện ra khi đã cắm tai nghe vào.".into()
                    }
                    OpenError::Busy(message) => {
                        retries = retries.saturating_sub(1);
                        message
                    }
                };
                if user_asked {
                    on_event(DacEvent::Toast {
                        is_error: true,
                        message,
                    });
                }
            }
        }
        if session.snap.profiles.len() < before.profiles.len() {
            for cmd in &commands {
                if let DacCommand::DeleteProfile(idx) = cmd {
                    auto.profile_removed(*idx);
                }
            }
        }
        if user_asked || session.snap != before {
            on_event(DacEvent::Snapshot(Box::new(session.snap.clone())));
        }
        if user_asked {
            on_event(DacEvent::Busy(false));
        }

        let next = loop {
            let retrying = !session.snap.connected && retries > 0;
            let watching = session.snap.connected && session.snap.auto_switch;
            if !session.snap.auto_switch {
                auto.reset();
            }
            let received = if retrying || watching {
                rx.recv_timeout(if retrying {
                    CONNECT_RETRY_DELAY
                } else {
                    AUTO_SWITCH_INTERVAL
                })
            } else {
                rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match received {
                Ok(cmd) => break cmd,
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) if retrying => {
                    break DacCommand::ReconcileConnection
                }
                Err(RecvTimeoutError::Timeout) => {
                    let command = running_profile()
                        .ok()
                        .and_then(|running| next_auto_command(&session, &mut auto, running));
                    if let Some(cmd) = command {
                        break cmd;
                    }
                }
            }
        };
        if next == DacCommand::ReconcileConnection && retries == 0 {
            retries = CONNECT_RETRIES;
        }
        batch.push(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dac::eq::{BandKind, EqBand};
    use crate::dac::protocol::fake::FakeDac;

    struct TempSession {
        dir: PathBuf,
        session: Session,
        dac: FakeDac,
    }

    impl TempSession {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("logilite_dac_{}_{}", name, std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let mut dac = FakeDac::default();
            let mut session = Session::new(dir.join("dac.json"));
            session.reload(&mut dac).unwrap();
            Self { dir, session, dac }
        }

        fn run(&mut self, cmd: DacCommand) -> Result<Option<String>, String> {
            self.session.run(&mut self.dac, &cmd)
        }

        fn set_band(&mut self, idx: usize, band: EqBand) {
            let mut tuning = self.session.snap.tuning;
            tuning.set_band(idx, band);
            self.run(DacCommand::SetTuning(tuning)).unwrap();
        }

        fn hardware(&mut self) -> EqBank {
            read_bank(&mut self.dac).unwrap().0
        }

        fn reopened(&mut self) -> DacSnapshot {
            let mut next = Session::new(self.dir.join("dac.json"));
            next.reload(&mut self.dac).unwrap();
            next.snap
        }

        fn names(&self) -> Vec<&str> {
            let profiles = &self.session.snap.profiles;
            profiles.iter().map(|p| p.name.as_str()).collect()
        }
    }

    impl Drop for TempSession {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn test_connecting_never_writes_and_original_comes_back_exactly() {
        let mut t = TempSession::new("original");
        assert!(t.dac.sent.is_empty());
        let original = t.hardware();
        t.run(DacCommand::ApplyProfile(PROFILE_VALORANT)).unwrap();
        assert_eq!(t.hardware(), EqBank::valorant());
        assert_eq!(t.session.snap.active_profile, PROFILE_VALORANT);
        t.run(DacCommand::ApplyProfile(PROFILE_ORIGINAL)).unwrap();
        assert_eq!(t.hardware(), original);
    }

    #[test]
    fn test_live_edits_stay_off_flash_until_saved() {
        let mut t = TempSession::new("live");
        t.run(DacCommand::ApplyProfile(PROFILE_VALORANT)).unwrap();
        let saves = t.dac.saves();
        let louder = EqBand::new(BandKind::Peak, 3500, 2.5, 5.0);
        t.set_band(3, louder);
        assert_eq!(t.dac.saves(), saves);
        assert_eq!(t.hardware().bands[3], louder);
        assert_eq!(t.hardware().preamp_db, -4);
        let snap = &t.session.snap;
        assert!(snap.differs_from_profile(&snap.tuning));

        t.run(DacCommand::SaveProfile(PROFILE_VALORANT)).unwrap();
        assert_eq!(t.dac.saves(), (saves.0 + 1, saves.1 + 1));
        let next = t.reopened();
        assert_eq!(next.profiles[PROFILE_VALORANT].tuning.bank.bands[3], louder);
        assert!(!next.differs_from_profile(&next.tuning));
    }

    #[test]
    fn test_a_manual_preamp_is_kept_across_edits_saves_and_restarts() {
        let mut t = TempSession::new("preamp");
        t.run(DacCommand::ApplyProfile(PROFILE_VALORANT)).unwrap();
        let mut tuning = t.session.snap.tuning;
        tuning.set_preamp_db(-12);
        t.run(DacCommand::SetTuning(tuning)).unwrap();
        t.set_band(3, EqBand::new(BandKind::Peak, 3500, 2.5, 9.0));
        assert_eq!(t.hardware().preamp_db, -12);
        t.run(DacCommand::SaveProfile(PROFILE_VALORANT)).unwrap();
        let next = t.reopened();
        assert!(!next.tuning.auto_preamp);
        assert!(!next.differs_from_profile(&next.tuning));

        tuning.bank.preamp_db = 3;
        assert!(t.run(DacCommand::SetTuning(tuning)).is_err());
        tuning.bank.preamp_db = -31;
        assert!(t.run(DacCommand::SetTuning(tuning)).is_err());
        assert_eq!(t.hardware().preamp_db, -12);
    }

    #[test]
    fn test_reset_brings_back_the_built_in_eq() {
        let mut t = TempSession::new("reset");
        t.run(DacCommand::ApplyProfile(PROFILE_VALORANT)).unwrap();
        t.set_band(0, EqBand::flat(0));
        t.run(DacCommand::SaveProfile(PROFILE_VALORANT)).unwrap();
        t.run(DacCommand::ResetProfile(PROFILE_VALORANT)).unwrap();
        assert_eq!(t.hardware(), EqBank::valorant());
        t.run(DacCommand::ResetProfile(PROFILE_ORIGINAL)).unwrap();
        assert_eq!(t.hardware(), EqBank::valorant());
    }

    #[test]
    fn test_own_profiles_are_created_renamed_and_deleted() {
        let mut t = TempSession::new("own");
        t.set_band(0, EqBand::new(BandKind::LowShelf, 80, 0.7, 4.0));
        let music = t.hardware();
        t.run(DacCommand::CreateProfile(" Nhạc ".into())).unwrap();
        assert_eq!(t.names(), ["Gốc", "Valorant", "Nhạc"]);
        assert_eq!(t.session.snap.active_profile, 2);
        assert!(!t
            .session
            .snap
            .differs_from_profile(&t.session.snap.tuning.clone()));
        assert!(t.run(DacCommand::CreateProfile("nhạc".into())).is_err());
        assert!(t.run(DacCommand::ResetProfile(2)).is_err());

        t.run(DacCommand::ApplyProfile(PROFILE_ORIGINAL)).unwrap();
        assert_eq!(t.hardware(), EqBank::default());
        t.run(DacCommand::CreateProfile("Phim".into())).unwrap();
        t.run(DacCommand::RenameProfile(3, "Xem phim".into()))
            .unwrap();
        t.run(DacCommand::DeleteProfile(2)).unwrap();
        assert_eq!(t.names(), ["Gốc", "Valorant", "Xem phim"]);
        assert_eq!(t.session.snap.active_profile, 2);

        t.run(DacCommand::DeleteProfile(2)).unwrap();
        assert_eq!(t.session.snap.active_profile, PROFILE_ORIGINAL);
        assert_eq!(t.hardware(), EqBank::default());
        assert_ne!(t.hardware(), music);
        assert_eq!(t.reopened().profiles, t.session.snap.profiles);
    }

    #[test]
    fn test_built_in_profiles_and_the_profile_limit_are_protected() {
        let mut t = TempSession::new("limit");
        assert!(t.run(DacCommand::DeleteProfile(PROFILE_VALORANT)).is_err());
        assert!(t.run(DacCommand::RenameProfile(0, "X".into())).is_err());
        for idx in t.session.snap.profiles.len()..MAX_PROFILES {
            t.run(DacCommand::CreateProfile(format!("EQ {idx}")))
                .unwrap();
        }
        assert!(t.run(DacCommand::CreateProfile("Thừa".into())).is_err());
        assert_eq!(t.reopened().profiles.len(), MAX_PROFILES);
    }

    #[test]
    fn test_dac_settings_are_written_and_the_first_ones_come_back() {
        let mut t = TempSession::new("options");
        let original = t.session.snap.options.unwrap();
        t.run(DacCommand::SetOption(DacOption::HighGain(true)))
            .unwrap();
        t.run(DacCommand::SetOption(DacOption::Balance(-4)))
            .unwrap();
        let changed = t.session.snap.options.unwrap();
        assert!(changed.high_gain);
        assert_eq!(changed.balance, -4);
        assert_eq!(t.reopened().options, Some(changed));
        assert!(t.run(DacCommand::SetOption(DacOption::Filter(9))).is_err());
        t.run(DacCommand::ResetOptions).unwrap();
        assert_eq!(read_options(&mut t.dac), Ok(original));
        assert_eq!(t.dac.saves(), (0, 0));
    }

    #[test]
    fn test_unreadable_dac_settings_do_not_block_the_eq() {
        let mut t = TempSession::new("no_options");
        t.dac.filter = 9;
        t.run(DacCommand::RefreshAll).unwrap();
        assert_eq!(t.session.snap.options, None);
        t.run(DacCommand::ApplyProfile(PROFILE_VALORANT)).unwrap();
        assert_eq!(t.hardware(), EqBank::valorant());
    }

    #[test]
    fn test_failed_writes_do_not_switch_the_active_profile() {
        let mut t = TempSession::new("failed");
        t.dac.drop_band_writes = usize::MAX;
        assert!(t.run(DacCommand::ApplyProfile(PROFILE_VALORANT)).is_err());
        assert_eq!(t.session.snap.active_profile, PROFILE_ORIGINAL);
        assert_eq!(t.dac.saves(), (0, 0));
        assert!(t.run(DacCommand::ApplyProfile(2)).is_err());
        let mut broken = EqTuning::default();
        broken.bank.bands[0].freq_hz = 0;
        assert!(t.run(DacCommand::SetTuning(broken)).is_err());
        t.dac.offline = true;
        assert!(t.run(DacCommand::RefreshAll).is_err());
    }

    #[test]
    fn test_only_the_game_switches_the_eq_and_closing_it_goes_back() {
        let mut t = TempSession::new("auto");
        let mut auto = AutoSwitch::default();
        let movie = Some(picture::PROFILE_MOVIE);
        let game = Some(picture::PROFILE_VALORANT);
        assert_eq!(next_auto_command(&t.session, &mut auto, movie), None);
        let start = next_auto_command(&t.session, &mut auto, game).unwrap();
        assert_eq!(start, DacCommand::ApplyProfile(PROFILE_VALORANT));
        t.run(start).unwrap();
        assert_eq!(next_auto_command(&t.session, &mut auto, game), None);
        assert_eq!(
            next_auto_command(&t.session, &mut auto, None),
            Some(DacCommand::ApplyProfile(PROFILE_ORIGINAL))
        );
    }

    #[test]
    fn test_dragging_keeps_only_the_last_value() {
        let tuning = |preamp| {
            let mut tuning = EqTuning::default();
            tuning.set_preamp_db(preamp);
            DacCommand::SetTuning(tuning)
        };
        let balance = |value| DacCommand::SetOption(DacOption::Balance(value));
        let filter = DacCommand::SetOption(DacOption::Filter(2));
        let out = coalesce(vec![
            tuning(-1),
            balance(1),
            filter.clone(),
            tuning(-2),
            balance(2),
            DacCommand::SaveProfile(1),
            tuning(-3),
            DacCommand::RefreshAll,
            DacCommand::RefreshAll,
        ]);
        assert_eq!(
            out,
            vec![
                filter,
                tuning(-2),
                balance(2),
                DacCommand::SaveProfile(1),
                tuning(-3),
                DacCommand::RefreshAll,
            ]
        );
    }

    #[test]
    #[ignore = "needs a TRN Black Pearl; restores the EQ it finds"]
    fn live_dac_eq_reads_back_and_the_original_is_restored() {
        let mut port = HidDac::open().ok().expect("Black Pearl connected");
        let (original, slot) = read_bank(&mut port).unwrap();
        let mut edges = EqBank::valorant();
        for (idx, (kind, freq, q, gain)) in [
            (BandKind::Peak, 1000, 10.0, 10.0),
            (BandKind::Peak, 20, 0.1, -12.0),
            (BandKind::Peak, 20_000, 0.1, 10.0),
            (BandKind::LowShelf, 100, BandKind::LowShelf.max_q(), 10.0),
            (BandKind::HighShelf, 9000, 0.1, 10.0),
            (BandKind::HighShelf, 12_345, 0.77, -12.0),
        ]
        .into_iter()
        .enumerate()
        {
            edges.bands[idx] = EqBand::new(kind, freq, q, gain).within_dac_limits();
        }
        edges.preamp_db = MIN_PREAMP_DB;
        let mut edited = edges;
        edited.bands[3] = EqBand::flat(3);
        let written = write_bank(&mut port, &original, &edges, slot)
            .and_then(|_| read_bank(&mut port))
            .and_then(|(bank, _)| write_changes(&mut port, &bank, &edited, slot).map(|_| bank));
        let after_edit = read_bank(&mut port);
        let restored = write_bank(&mut port, &edited, &original, slot);
        assert_eq!(written, Ok(edges));
        assert_eq!(after_edit, Ok((edited, slot)));
        assert_eq!(restored, Ok(()));
        assert_eq!(read_bank(&mut port), Ok((original, slot)));
    }

    #[test]
    #[ignore = "needs a TRN Black Pearl; mutes loudness while testing and restores the settings"]
    fn live_dac_settings_read_back_and_the_first_ones_return() {
        let mut port = HidDac::open().ok().expect("Black Pearl connected");
        let (eq, slot) = read_bank(&mut port).unwrap();
        let original = read_options(&mut port).unwrap();
        let mut quiet = eq;
        quiet.preamp_db = MIN_PREAMP_DB;
        write_changes(&mut port, &eq, &quiet, slot).unwrap();
        let mut results = Vec::new();
        let filters = (0..5).map(DacOption::Filter);
        let others = [
            DacOption::ClassAb(false),
            DacOption::ClassAb(true),
            DacOption::HighGain(true),
            DacOption::HighGain(false),
            DacOption::Balance(-15),
            DacOption::Balance(15),
            DacOption::Balance(1),
            DacOption::Balance(0),
        ];
        for option in filters.chain(others) {
            results.push((option, write_option(&mut port, option)));
        }
        let restored: Vec<_> = original
            .as_list()
            .into_iter()
            .map(|option| write_option(&mut port, option))
            .collect();
        let options_after = read_options(&mut port);
        let louder_again = write_changes(&mut port, &quiet, &eq, slot);
        for (option, result) in results {
            assert!(result.is_ok(), "{option:?}: {result:?}");
        }
        assert!(restored.iter().all(Result::is_ok), "{restored:?}");
        assert_eq!(options_after, Ok(original));
        assert_eq!(louder_again, Ok(()));
        assert_eq!(read_bank(&mut port), Ok((eq, slot)));
    }
}
