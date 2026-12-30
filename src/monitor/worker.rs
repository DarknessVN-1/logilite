use crate::monitor::auto_switch::{running_profile, AutoSwitch};
use crate::monitor::control::{
    enter_preset, is_hdr, read_preset, read_state, restore_picture, write_picture, write_setting,
    DdcBus,
};
use crate::monitor::ddc::{AsusMonitor, OpenError};
use crate::monitor::picture::{
    MonitorSetting, MonitorState, PictureState, PROFILE_COUNT, PROFILE_DAILY, PROFILE_NAMES,
};
use crate::monitor::store::{self, MonitorStore};
use crate::monitor::tone::{self, SoftTone};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

const CONNECT_RETRY_DELAY: Duration = Duration::from_secs(3);
const CONNECT_RETRIES: u8 = 5;
const AUTO_SWITCH_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorSnapshot {
    pub connected: bool,
    pub model: String,
    pub refresh_hz: u32,
    pub max_refresh_hz: u32,
    pub state: MonitorState,
    pub profiles: [PictureState; PROFILE_COUNT],
    pub active_profile: usize,
    pub auto_switch: bool,
}

impl Default for MonitorSnapshot {
    fn default() -> Self {
        Self {
            connected: false,
            model: "ASUS VG259Q5A".into(),
            refresh_hz: 0,
            max_refresh_hz: 0,
            state: MonitorState::default(),
            profiles: [
                PictureState::default(),
                PictureState::valorant(&PictureState::default()),
                PictureState::movie(&PictureState::default()),
            ],
            active_profile: PROFILE_DAILY,
            auto_switch: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MonitorCommand {
    RefreshAll,
    ReconcileConnection,
    Set(MonitorSetting),
    ApplyProfile(usize),
    SaveProfile(usize),
    ResetProfile(usize),
    RestoreOriginals,
    SetAutoSwitch(bool),
    Shutdown,
}

#[derive(Debug, Clone)]
pub enum MonitorEvent {
    Snapshot(Box<MonitorSnapshot>),
    Toast { is_error: bool, message: String },
    Busy(bool),
}

pub struct MonitorWorker {
    tx: Sender<MonitorCommand>,
    join_handle: Option<thread::JoinHandle<()>>,
}

impl MonitorWorker {
    pub fn spawn<F>(on_event: F) -> Self
    where
        F: Fn(MonitorEvent) + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        let join_handle = thread::Builder::new()
            .name("logilite-monitor".into())
            .spawn(move || worker_loop(rx, on_event))
            .expect("spawn monitor worker");
        Self {
            tx,
            join_handle: Some(join_handle),
        }
    }

    pub fn send(&self, cmd: MonitorCommand) {
        let _ = self.tx.send(cmd);
    }

    pub fn shutdown(&mut self) {
        let _ = self.tx.send(MonitorCommand::Shutdown);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

fn same_target(a: &MonitorCommand, b: &MonitorCommand) -> bool {
    match (a, b) {
        (MonitorCommand::Set(x), MonitorCommand::Set(y)) => {
            std::mem::discriminant(x) == std::mem::discriminant(y)
        }
        _ => a == b,
    }
}

fn is_barrier(cmd: &MonitorCommand) -> bool {
    match cmd {
        MonitorCommand::Set(setting) => setting.changes_preset(),
        _ => true,
    }
}

pub fn coalesce(commands: Vec<MonitorCommand>) -> Vec<MonitorCommand> {
    let mut out: Vec<MonitorCommand> = Vec::with_capacity(commands.len());
    for cmd in commands {
        let reachable = out
            .iter()
            .rposition(is_barrier)
            .map_or(0, |barrier| barrier + 1);
        if out.last().is_some_and(|last| same_target(last, &cmd)) {
            out.pop();
        } else if !is_barrier(&cmd) {
            if let Some(old) = out[reachable..].iter().position(|o| same_target(o, &cmd)) {
                out.remove(reachable + old);
            }
        }
        out.push(cmd);
    }
    out
}

const NO_STORE: &str =
    "Chưa đọc được thiết lập gốc của màn hình. Tắt HDR nếu đang bật rồi nhấn Đọc lại.";

pub struct Session {
    pub snap: MonitorSnapshot,
    pub store: Option<(PathBuf, MonitorStore)>,
}

impl Session {
    pub fn new() -> Self {
        Self {
            snap: MonitorSnapshot::default(),
            store: None,
        }
    }

    fn publish_store(&mut self) {
        if let Some((_, store)) = &self.store {
            self.snap.profiles = store.profiles;
            self.snap.active_profile = store.active_profile;
            self.snap.auto_switch = store.auto_switch;
            self.snap.state.picture.tone = store.tone;
        }
    }

    fn update_store(&mut self, change: impl FnOnce(&mut MonitorStore)) -> Result<(), String> {
        let (path, store) = self.store.as_mut().ok_or(NO_STORE)?;
        let mut next = store.clone();
        change(&mut next);
        if next != *store {
            store::save(path, &next)?;
            *store = next;
        }
        self.publish_store();
        Ok(())
    }

    fn current_store(&self) -> Result<&MonitorStore, String> {
        self.store
            .as_ref()
            .map(|(_, store)| store)
            .ok_or_else(|| NO_STORE.to_string())
    }

    fn reload(&mut self, bus: &mut impl DdcBus) -> Result<(), String> {
        self.snap.state = read_state(bus)?;
        self.publish_store();
        Ok(())
    }

    fn set_tone(&mut self, bus: &mut impl DdcBus, tone: SoftTone) -> Result<(), String> {
        bus.set_tone(tone)?;
        self.update_store(|store| store.tone = tone)
    }

    fn reapply_tone(&mut self, bus: &mut impl DdcBus) -> Result<(), String> {
        let Some((_, store)) = &self.store else {
            return Ok(());
        };
        bus.set_tone(if self.snap.state.hdr {
            SoftTone::NEUTRAL
        } else {
            store.tone
        })
    }

    pub fn has_unsaved_edits(&self) -> bool {
        self.snap
            .profiles
            .get(self.snap.active_profile)
            .is_some_and(|profile| !profile.matches(&self.snap.state.picture))
    }

    pub fn attach(&mut self, path: PathBuf, state: MonitorState) -> Result<(), String> {
        self.snap.state = state;
        self.snap.connected = true;
        if self.store.as_ref().is_some_and(|(known, _)| *known == path) {
            self.publish_store();
            return Ok(());
        }
        self.store = None;
        let store = match store::load(&path)? {
            Some(store) => store,
            None if state.hdr || !state.picture.is_valid() => return Ok(()),
            None => {
                let seeded = MonitorStore::seeded_from(state.picture);
                store::save(&path, &seeded)?;
                seeded
            }
        };
        self.store = Some((path, store));
        self.publish_store();
        Ok(())
    }

    fn select_preset(&mut self, bus: &mut impl DdcBus, preset: u8) -> Result<PictureState, String> {
        let picture = enter_preset(bus, preset)?;
        self.update_store(|store| {
            store.record_original(picture);
        })?;
        Ok(picture)
    }

    fn apply(&mut self, bus: &mut impl DdcBus, target: PictureState) -> Result<(), String> {
        self.ensure_sdr()?;
        let current = self.select_preset(bus, target.preset)?;
        let written = write_picture(bus, &current, &target);
        let toned = self.set_tone(bus, target.tone);
        written.and(toned)
    }

    fn ensure_sdr(&self) -> Result<(), String> {
        if self.snap.state.hdr {
            return Err("Màn hình đang ở HDR nên khóa các mục này. Tắt HDR rồi thử lại.".into());
        }
        Ok(())
    }

    fn set(&mut self, bus: &mut impl DdcBus, setting: MonitorSetting) -> Result<(), String> {
        if let MonitorSetting::Preset(preset) = setting {
            self.ensure_sdr()?;
            return self.select_preset(bus, preset).map(|_| ());
        }
        if setting.is_picture() {
            self.ensure_sdr()?;
            let picture = self.snap.state.picture;
            self.update_store(|store| {
                store.record_original(picture);
            })?;
        }
        if setting.is_soft() {
            if !setting.is_valid() {
                return Err(format!("{}: giá trị không hợp lệ", setting.label()));
            }
            let mut next = self.snap.state;
            setting.store_in(&mut next);
            return self.set_tone(bus, next.picture.tone);
        }
        if self.snap.state.blue_light != 0 && matches!(setting, MonitorSetting::Brightness(_)) {
            return Err("Màn hình khóa độ sáng khi đang lọc ánh sáng xanh".into());
        }
        write_setting(bus, self.snap.state.picture.preset, setting)
    }

    fn restore_originals(&mut self, bus: &mut impl DdcBus) -> Result<(), String> {
        let store = self.current_store()?.clone();
        self.ensure_sdr()?;
        let mut failures: Vec<String> = store
            .originals
            .iter()
            .filter_map(|original| restore_picture(bus, original).err())
            .collect();
        failures.extend(enter_preset(bus, store.first_seen.preset).err());
        failures.extend(self.set_tone(bus, store.first_seen.tone).err());
        if !failures.is_empty() {
            return Err(failures.join("; "));
        }
        self.update_store(|store| {
            store.active_profile = PROFILE_DAILY;
            store.profiles[PROFILE_DAILY] = store.first_seen;
        })
    }

    pub fn run(
        &mut self,
        bus: &mut impl DdcBus,
        cmd: &MonitorCommand,
    ) -> Result<Option<String>, String> {
        match *cmd {
            MonitorCommand::Set(setting) => {
                self.set(bus, setting)?;
                if setting.changes_preset() {
                    self.reload(bus)?;
                } else {
                    setting.store_in(&mut self.snap.state);
                }
                Ok(None)
            }
            MonitorCommand::ApplyProfile(idx) => {
                let target = self.profile(idx)?;
                let applied = self.apply(bus, target);
                self.reload(bus)?;
                applied?;
                self.update_store(|store| store.active_profile = idx)?;
                Ok(Some(format!("Đã bật profile {}", PROFILE_NAMES[idx])))
            }
            MonitorCommand::SaveProfile(idx) => {
                self.profile(idx)?;
                self.ensure_sdr()?;
                self.reload(bus)?;
                let picture = self.snap.state.picture;
                if !picture.is_valid() {
                    return Err("Màn hình đang báo giá trị lạ nên chưa lưu".into());
                }
                self.update_store(|store| {
                    store.profiles[idx] = picture;
                    store.active_profile = idx;
                })?;
                Ok(Some(format!("Đã lưu vào profile {}", PROFILE_NAMES[idx])))
            }
            MonitorCommand::ResetProfile(idx) => {
                self.profile(idx)?;
                let factory = self.current_store()?.factory_profile(idx);
                self.update_store(|store| store.profiles[idx] = factory)?;
                if self.snap.active_profile == idx {
                    let applied = self.apply(bus, factory);
                    self.reload(bus)?;
                    applied?;
                }
                Ok(Some(format!(
                    "Đã đưa profile {} về mặc định",
                    PROFILE_NAMES[idx]
                )))
            }
            MonitorCommand::RestoreOriginals => {
                let restored = self.restore_originals(bus);
                self.reload(bus)?;
                restored?;
                Ok(Some("Đã trả màn hình về thiết lập ban đầu".into()))
            }
            MonitorCommand::SetAutoSwitch(enabled) => {
                self.update_store(|store| store.auto_switch = enabled)?;
                Ok(None)
            }
            MonitorCommand::RefreshAll => {
                self.reload(bus)?;
                self.reapply_tone(bus)?;
                Ok(None)
            }
            MonitorCommand::ReconcileConnection => {
                if is_hdr(bus)? != self.snap.state.hdr {
                    self.reload(bus)?;
                }
                self.reapply_tone(bus)?;
                Ok(None)
            }
            MonitorCommand::Shutdown => Ok(None),
        }
    }

    fn profile(&self, idx: usize) -> Result<PictureState, String> {
        self.current_store()?
            .profiles
            .get(idx)
            .copied()
            .ok_or_else(|| "Profile màn hình không tồn tại".to_string())
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

fn connect(session: &mut Session) -> Result<AsusMonitor, OpenError> {
    let mut bus = AsusMonitor::open()?;
    session.snap.model = bus.model.clone();
    session.snap.refresh_hz = bus.refresh_hz;
    session.snap.max_refresh_hz = bus.max_refresh_hz;
    let path = store::store_path(&bus.device_id);
    let known = session.snap.connected
        && session.store.as_ref().is_some_and(|(p, _)| *p == path)
        && read_preset(&mut bus) == Ok(session.snap.state.picture.preset);
    if !known {
        let state = read_state(&mut bus).map_err(|_| OpenError::NotResponding)?;
        session.attach(path, state).map_err(OpenError::Failed)?;
    }
    Ok(bus)
}

fn connect_error(error: &OpenError) -> String {
    match error {
        OpenError::NotFound => "Không tìm thấy màn hình ASUS đang bật".into(),
        OpenError::NotResponding => {
            "Màn hình ASUS không trả lời. Kiểm tra DDC/CI trong menu OSD Setup.".into()
        }
        OpenError::Failed(message) => message.clone(),
    }
}

fn wait_for_command(
    rx: &Receiver<MonitorCommand>,
    timeout: Option<Duration>,
) -> Result<Option<MonitorCommand>, RecvTimeoutError> {
    let Some(timeout) = timeout else {
        return rx
            .recv()
            .map(Some)
            .map_err(|_| RecvTimeoutError::Disconnected);
    };
    match rx.recv_timeout(timeout) {
        Ok(cmd) => Ok(Some(cmd)),
        Err(RecvTimeoutError::Timeout) => Ok(None),
        Err(e) => Err(e),
    }
}

fn next_auto_command(session: &Session, auto: &mut AutoSwitch) -> Option<MonitorCommand> {
    if !session.snap.connected || session.snap.state.hdr {
        return None;
    }
    let running = running_profile().ok()?;
    auto.step(
        running,
        session.snap.active_profile,
        session.has_unsaved_edits(),
    )
    .map(MonitorCommand::ApplyProfile)
}

fn worker_loop<F: Fn(MonitorEvent)>(rx: Receiver<MonitorCommand>, on_event: F) {
    let mut auto = AutoSwitch::default();
    let mut session = Session::new();
    let mut retries = CONNECT_RETRIES;
    let mut batch = vec![MonitorCommand::ReconcileConnection];
    loop {
        batch.extend(rx.try_iter());
        if batch.contains(&MonitorCommand::Shutdown) {
            let _ = tone::release();
            return;
        }
        let commands = coalesce(std::mem::take(&mut batch));
        let user_asked = commands
            .iter()
            .any(|cmd| *cmd != MonitorCommand::ReconcileConnection);
        let before = session.snap.clone();
        if user_asked {
            on_event(MonitorEvent::Busy(true));
        }
        match connect(&mut session) {
            Ok(mut bus) => {
                retries = CONNECT_RETRIES;
                for cmd in &commands {
                    match session.run(&mut bus, cmd) {
                        Ok(None) => {}
                        Ok(Some(message)) => on_event(MonitorEvent::Toast {
                            is_error: false,
                            message,
                        }),
                        Err(message) => {
                            on_event(MonitorEvent::Toast {
                                is_error: true,
                                message,
                            });
                            if session.reload(&mut bus).is_err() {
                                session.snap.connected = false;
                            }
                        }
                    }
                }
            }
            Err(error) => {
                session.snap.connected = false;
                retries = match error {
                    OpenError::NotFound => 0,
                    OpenError::NotResponding | OpenError::Failed(_) => retries.saturating_sub(1),
                };
                if user_asked {
                    on_event(MonitorEvent::Toast {
                        is_error: true,
                        message: connect_error(&error),
                    });
                }
            }
        }
        if user_asked || session.snap != before {
            on_event(MonitorEvent::Snapshot(Box::new(session.snap.clone())));
        }
        if user_asked {
            on_event(MonitorEvent::Busy(false));
        }

        let next = loop {
            let retrying = !session.snap.connected && retries > 0;
            let watching = session.snap.connected && session.snap.auto_switch;
            if !watching {
                auto.reset();
            }
            let timeout = if retrying {
                Some(CONNECT_RETRY_DELAY)
            } else {
                watching.then_some(AUTO_SWITCH_INTERVAL)
            };
            match wait_for_command(&rx, timeout) {
                Ok(Some(cmd)) => break cmd,
                Ok(None) if retrying => break MonitorCommand::ReconcileConnection,
                Ok(None) => {
                    if let Some(cmd) = next_auto_command(&session, &mut auto) {
                        break cmd;
                    }
                }
                Err(_) => {
                    let _ = tone::release();
                    return;
                }
            }
        };
        if next == MonitorCommand::ReconcileConnection && retries == 0 {
            retries = CONNECT_RETRIES;
        }
        batch.push(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::control::fake::FakeMonitor;
    use crate::monitor::control::{read_picture, VCP_HDR, VCP_OVERDRIVE};
    use crate::monitor::picture::{
        PRESET_CINEMA, PRESET_FPS, PRESET_SCENERY, PROFILE_MOVIE, PROFILE_VALORANT,
    };

    struct TempSession {
        dir: PathBuf,
        session: Session,
        bus: FakeMonitor,
    }

    impl TempSession {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "logilite_session_{}_{}",
                name,
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let mut bus = FakeMonitor::default();
            let mut session = Session::new();
            let state = read_state(&mut bus).unwrap();
            session.attach(dir.join("monitor.json"), state).unwrap();
            Self { dir, session, bus }
        }

        fn run(&mut self, cmd: MonitorCommand) -> Result<Option<String>, String> {
            self.session.run(&mut self.bus, &cmd)
        }
    }

    impl Drop for TempSession {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn test_first_connection_keeps_the_users_picture_as_the_daily_profile() {
        let mut t = TempSession::new("daily");
        let user_picture = read_picture(&mut t.bus).unwrap();
        assert_eq!(t.session.snap.profiles[PROFILE_DAILY], user_picture);
        assert_eq!(t.session.snap.active_profile, PROFILE_DAILY);
        assert!(t.bus.writes.is_empty());

        t.run(MonitorCommand::ApplyProfile(PROFILE_VALORANT))
            .unwrap();
        assert_eq!(t.session.snap.state.picture.preset, user_picture.preset);
        assert_ne!(read_picture(&mut t.bus).unwrap(), user_picture);
        t.run(MonitorCommand::ApplyProfile(PROFILE_MOVIE)).unwrap();
        assert_eq!(t.session.snap.state.picture.preset, user_picture.preset);
        t.run(MonitorCommand::ApplyProfile(PROFILE_DAILY)).unwrap();
        assert_eq!(read_picture(&mut t.bus).unwrap(), user_picture);
    }

    #[test]
    fn test_profiles_survive_a_restart() {
        let mut t = TempSession::new("restart");
        t.run(MonitorCommand::ApplyProfile(PROFILE_VALORANT))
            .unwrap();
        t.run(MonitorCommand::Set(MonitorSetting::ShadowBoost(3)))
            .unwrap();
        t.run(MonitorCommand::SaveProfile(PROFILE_VALORANT))
            .unwrap();

        let mut next = Session::new();
        let state = read_state(&mut t.bus).unwrap();
        next.attach(t.dir.join("monitor.json"), state).unwrap();
        assert_eq!(next.snap.active_profile, PROFILE_VALORANT);
        assert_eq!(next.snap.profiles[PROFILE_VALORANT].shadow_boost, 3);
        assert_eq!(
            next.snap.state.picture.tone,
            PictureState::valorant(&PictureState::default()).tone
        );
        assert!(!next.has_unsaved_edits());
        assert_eq!(next.snap.profiles[PROFILE_DAILY].preset, PRESET_SCENERY);
    }

    #[test]
    fn test_restore_originals_undoes_every_touched_preset() {
        let mut t = TempSession::new("restore");
        let untouched = t.bus.per_preset.clone();
        t.run(MonitorCommand::Set(MonitorSetting::Brightness(40)))
            .unwrap();
        t.run(MonitorCommand::ApplyProfile(PROFILE_VALORANT))
            .unwrap();
        t.run(MonitorCommand::Set(MonitorSetting::Preset(PRESET_CINEMA)))
            .unwrap();
        t.run(MonitorCommand::Set(MonitorSetting::Overdrive(5)))
            .unwrap();
        t.run(MonitorCommand::RestoreOriginals).unwrap();
        assert_eq!(t.bus.per_preset, untouched);
        assert_eq!(t.bus.preset, u16::from(PRESET_SCENERY));
        assert_eq!(t.session.snap.active_profile, PROFILE_DAILY);
    }

    #[test]
    fn test_reset_profile_brings_back_the_builtin_values() {
        let mut t = TempSession::new("reset");
        t.run(MonitorCommand::ApplyProfile(PROFILE_MOVIE)).unwrap();
        t.run(MonitorCommand::Set(MonitorSetting::Saturation(20)))
            .unwrap();
        t.run(MonitorCommand::SaveProfile(PROFILE_MOVIE)).unwrap();
        t.run(MonitorCommand::ResetProfile(PROFILE_MOVIE)).unwrap();
        assert_eq!(
            t.session.snap.profiles[PROFILE_MOVIE],
            PictureState::movie(&PictureState::default())
        );
        assert!(t
            .session
            .snap
            .state
            .picture
            .matches(&PictureState::movie(&PictureState::default())));
    }

    #[test]
    fn test_failed_apply_keeps_the_previous_active_profile() {
        let mut t = TempSession::new("failed");
        t.bus.reject = Some(VCP_OVERDRIVE);
        assert!(t
            .run(MonitorCommand::ApplyProfile(PROFILE_VALORANT))
            .is_err());
        assert_eq!(t.session.snap.active_profile, PROFILE_DAILY);
        assert!(t.run(MonitorCommand::ApplyProfile(9)).is_err());
    }

    #[test]
    fn test_soft_tone_follows_the_profile_and_is_removed_on_restore() {
        let mut t = TempSession::new("tone");
        t.run(MonitorCommand::ApplyProfile(PROFILE_VALORANT))
            .unwrap();
        assert_eq!(
            t.bus.tone,
            PictureState::valorant(&PictureState::default()).tone
        );
        t.run(MonitorCommand::Set(MonitorSetting::SoftDim(20)))
            .unwrap();
        assert_eq!(t.bus.tone.dim, 20);
        assert_eq!(
            t.bus.tone.shadow,
            PictureState::valorant(&PictureState::default()).tone.shadow
        );
        assert!(t.session.has_unsaved_edits());
        assert!(t
            .run(MonitorCommand::Set(MonitorSetting::SoftDim(80)))
            .is_err());
        t.run(MonitorCommand::ApplyProfile(PROFILE_DAILY)).unwrap();
        assert_eq!(t.bus.tone, SoftTone::NEUTRAL);
        t.run(MonitorCommand::ApplyProfile(PROFILE_MOVIE)).unwrap();
        t.run(MonitorCommand::RestoreOriginals).unwrap();
        assert_eq!(t.bus.tone, SoftTone::NEUTRAL);
    }

    #[test]
    fn test_brightness_is_refused_while_the_blue_light_filter_is_on() {
        let mut t = TempSession::new("blue");
        t.run(MonitorCommand::Set(MonitorSetting::BlueLight(1)))
            .unwrap();
        t.bus.writes.clear();
        assert!(t
            .run(MonitorCommand::Set(MonitorSetting::Brightness(50)))
            .is_err());
        assert!(t.bus.writes.is_empty());
    }

    #[test]
    fn test_hdr_at_first_connection_does_not_store_a_wrong_original() {
        let dir = std::env::temp_dir().join(format!("logilite_hdr_seed_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("monitor.json");
        let mut bus = FakeMonitor::default();
        bus.globals.insert(VCP_HDR, 1);
        let mut session = Session::new();
        session
            .attach(path.clone(), read_state(&mut bus).unwrap())
            .unwrap();
        assert!(!path.exists());
        assert!(session
            .run(&mut bus, &MonitorCommand::ApplyProfile(PROFILE_VALORANT))
            .is_err());
        assert!(bus.writes.is_empty());

        bus.globals.insert(VCP_HDR, 0);
        session
            .attach(path.clone(), read_state(&mut bus).unwrap())
            .unwrap();
        assert!(path.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn test_turning_hdr_on_and_off_removes_and_returns_the_soft_tone() {
        let mut t = TempSession::new("hdr_tone");
        t.run(MonitorCommand::ApplyProfile(PROFILE_VALORANT))
            .unwrap();
        t.bus.globals.insert(VCP_HDR, 1);
        t.run(MonitorCommand::ReconcileConnection).unwrap();
        assert!(t.session.snap.state.hdr);
        assert_eq!(t.bus.tone, SoftTone::NEUTRAL);
        t.bus.globals.insert(VCP_HDR, 0);
        t.run(MonitorCommand::ReconcileConnection).unwrap();
        assert_eq!(
            t.bus.tone,
            PictureState::valorant(&PictureState::default()).tone
        );
    }

    #[test]
    fn test_hdr_blocks_picture_writes_but_not_volume() {
        let mut t = TempSession::new("hdr");
        t.bus.globals.insert(VCP_HDR, 1);
        t.run(MonitorCommand::RefreshAll).unwrap();
        assert!(t
            .run(MonitorCommand::Set(MonitorSetting::Brightness(50)))
            .is_err());
        assert!(t
            .run(MonitorCommand::ApplyProfile(PROFILE_VALORANT))
            .is_err());
        assert!(t.bus.writes.is_empty());
        t.run(MonitorCommand::Set(MonitorSetting::Volume(30)))
            .unwrap();
        assert_eq!(t.session.snap.state.volume, 30);
    }

    #[test]
    fn test_coalesce_keeps_only_the_last_slider_value_within_a_preset() {
        use MonitorCommand::{ApplyProfile, Set};
        use MonitorSetting::{Brightness, Contrast, Preset};
        let merged = coalesce(vec![
            Set(Brightness(10)),
            Set(Brightness(11)),
            Set(Contrast(70)),
            Set(Brightness(12)),
            Set(Preset(PRESET_FPS)),
            Set(Brightness(50)),
            Set(Brightness(60)),
            ApplyProfile(1),
            ApplyProfile(1),
            ApplyProfile(2),
        ]);
        assert_eq!(
            merged,
            vec![
                Set(Contrast(70)),
                Set(Brightness(12)),
                Set(Preset(PRESET_FPS)),
                Set(Brightness(60)),
                ApplyProfile(1),
                ApplyProfile(2),
            ]
        );
    }

    #[test]
    #[ignore = "writes to a real ASUS monitor and restores it"]
    fn test_live_profiles_roundtrip_and_restore() {
        let dir = std::env::temp_dir().join(format!("logilite_live_mon_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut bus = AsusMonitor::open().expect("ASUS monitor");
        println!("{} {}/{} Hz", bus.model, bus.refresh_hz, bus.max_refresh_hz);
        let before = read_state(&mut bus).unwrap();
        let mut session = Session::new();
        session.attach(dir.join("monitor.json"), before).unwrap();

        let mut problems = Vec::new();
        for idx in [
            PROFILE_VALORANT,
            PROFILE_MOVIE,
            PROFILE_VALORANT,
            PROFILE_DAILY,
        ] {
            let started = std::time::Instant::now();
            let result = session.run(&mut bus, &MonitorCommand::ApplyProfile(idx));
            let got = session.snap.state.picture;
            println!(
                "{} {} ms {:?} {:?}",
                PROFILE_NAMES[idx],
                started.elapsed().as_millis(),
                result,
                got
            );
            if result.is_err() || !got.matches(&session.snap.profiles[idx]) {
                problems.push(format!("profile {}", PROFILE_NAMES[idx]));
            }
        }
        for setting in [
            MonitorSetting::Crosshair(8),
            MonitorSetting::Crosshair(0),
            MonitorSetting::FpsCounter(1),
            MonitorSetting::FpsCounter(0),
            MonitorSetting::Volume(before.volume.saturating_sub(5)),
            MonitorSetting::Volume(before.volume),
            MonitorSetting::Muted(!before.muted),
            MonitorSetting::Muted(before.muted),
            MonitorSetting::Ascr(true),
            MonitorSetting::Ascr(before.picture.ascr),
            MonitorSetting::BlueLight(2),
            MonitorSetting::BlueLight(0),
        ] {
            if let Err(e) = session.run(&mut bus, &MonitorCommand::Set(setting)) {
                problems.push(e);
            }
        }
        let restored = session.run(&mut bus, &MonitorCommand::RestoreOriginals);
        println!("restore {:?} {:?}", restored, session.snap.state);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(read_state(&mut bus).unwrap(), before);
        assert!(restored.is_ok());
        assert_eq!(problems, Vec::<String>::new());
    }

    #[test]
    #[ignore = "writes every supported value to a real ASUS monitor and restores it"]
    fn test_live_every_value_in_every_preset() {
        use crate::monitor::control::{enter_preset, restore_picture, write_setting};
        use crate::monitor::picture::{COLOR_TEMPS, MAX_OVERDRIVE, MAX_SHADOW_BOOST, PRESETS};
        let mut bus = AsusMonitor::open().expect("ASUS monitor");
        let before = read_state(&mut bus).unwrap();
        let mut problems = Vec::new();
        let only = std::env::var("LOGILITE_LIVE_PRESET").ok();
        let mut originals = Vec::new();
        for (preset, name) in PRESETS {
            if only.as_deref().is_some_and(|wanted| wanted != name) {
                continue;
            }
            let original = enter_preset(&mut bus, preset).unwrap();
            originals.push(original);
            println!("{name}: {original:?}");
            let mut settings = Vec::new();
            let full = preset == PRESET_FPS;
            let levels: &[u8] = if full { &[0, 1, 37, 100] } else { &[0, 100] };
            for v in levels {
                settings.push(MonitorSetting::Brightness(*v));
                settings.push(MonitorSetting::Saturation(*v));
            }
            settings.extend([20, 100].map(MonitorSetting::Contrast));
            let step = if full { 1 } else { 2 };
            settings.extend(
                (0..=MAX_SHADOW_BOOST)
                    .step_by(step)
                    .map(MonitorSetting::ShadowBoost),
            );
            settings.extend(
                (0..=MAX_OVERDRIVE)
                    .step_by(step)
                    .map(MonitorSetting::Overdrive),
            );
            settings.extend(COLOR_TEMPS.map(|(id, _)| MonitorSetting::ColorTemp(id)));
            settings.extend([
                MonitorSetting::RedGain(91),
                MonitorSetting::GreenGain(92),
                MonitorSetting::BlueGain(93),
                MonitorSetting::Ascr(true),
                MonitorSetting::Ascr(false),
            ]);
            let mut expected = MonitorState {
                picture: original,
                ..before
            };
            for setting in settings {
                if setting.is_locked(preset) {
                    continue;
                }
                match write_setting(&mut bus, preset, setting) {
                    Ok(()) => setting.store_in(&mut expected),
                    Err(e) => problems.push(format!("{name}: {setting:?}: {e}")),
                }
            }
            let got = read_picture(&mut bus).unwrap();
            if !got.matches(&expected.picture) {
                problems.push(format!(
                    "{name}: side effect {got:?} != {:?}",
                    expected.picture
                ));
            }
            if let Err(e) = restore_picture(&mut bus, &original) {
                problems.push(format!("{name}: restore {e}"));
            }
        }
        enter_preset(&mut bus, before.picture.preset).unwrap();
        for original in originals {
            let got = enter_preset(&mut bus, original.preset).unwrap();
            if got != original {
                problems.push(format!("not restored {got:?} != {original:?}"));
            }
        }
        enter_preset(&mut bus, before.picture.preset).unwrap();
        println!("PROBLEMS {problems:#?}");
        assert_eq!(read_state(&mut bus).unwrap(), before);
        assert!(problems.is_empty());
    }
}
