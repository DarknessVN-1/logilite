use crate::config::{self, KeyboardFactoryBackup, KeyboardProfileBackup};
use crate::keyboard::protocol::{
    decode_macros_block, encode_macros_block, extract_socd_pairs, validate_triggers_safe, DksSlot,
    KbBase, KbFuncConfig, KbInfo, KbMacro, KbUnsolicited, KeyTrigger, MtSlot, SocdPair, TglSlot,
    CMD_BASE_GET, CMD_BASE_SET, CMD_CALIB_END, CMD_CALIB_RESTART, CMD_CALIB_START, CMD_COLORS_GET,
    CMD_COLORS_SET, CMD_DKS_GET, CMD_DKS_SET, CMD_FUNC_GET, CMD_FUNC_SET, CMD_INFO,
    CMD_KEYS_DEFAULT, CMD_KEYS_GET, CMD_KEYS_SET, CMD_MACROS_GET, CMD_MACROS_SET, CMD_MT_GET,
    CMD_MT_SET, CMD_TGL_GET, CMD_TGL_SET, CMD_TRIGGER_GET, CMD_TRIGGER_SET, DKS_SLOTS,
    KEY_LAYER_STRIDE, LIGHT_AREA_STRIDE, MACRO_AREA_SIZE, MAX_KEYS, MAX_LAYERS, MAX_PROFILES,
    MC_CHUNK, MC_PID, MC_VID, MT_SLOTS, TGL_SLOTS, TRIGGER_AREA_STRIDE,
};
use crate::keyboard::transport::{McTransport, McWaitOutcome};
use crate::win32::{self, CloseHandle, CreateEventW, SetEvent, WaitForSingleObject, HANDLE};
use serde::{Deserialize, Serialize};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyboardSnapshot {
    pub connected: bool,
    pub product_name: String,
    pub info: KbInfo,
    pub active_profile: u8,
    pub profile_count: u8,
    pub base_raw: Vec<u8>,
    pub func: KbFuncConfig,
    pub func_raw: Vec<u8>,
    pub defaults_layers: [Vec<[u8; 3]>; MAX_LAYERS],
    pub layers: [Vec<[u8; 3]>; MAX_LAYERS],
    pub triggers: Vec<KeyTrigger>,
    pub triggers_raw: Vec<u8>,
    pub socd_pairs: Vec<SocdPair>,
    pub dks_slots: Vec<DksSlot>,
    pub mt_slots: Vec<MtSlot>,
    pub tgl_slots: Vec<TglSlot>,
    pub per_key_rgb: Vec<[u8; 3]>,
    pub macros: Vec<KbMacro>,
    pub factory_backup_exists: bool,
    pub backup_path_display: String,
    pub debug_mode_active: bool,
    pub calibrating: bool,
}

impl Default for KeyboardSnapshot {
    fn default() -> Self {
        let p = config::keyboard_factory_backup_path();
        Self {
            connected: false,
            product_name: "MCHOSE Mix 87-III".into(),
            info: KbInfo::default(),
            active_profile: 0,
            profile_count: 2,
            base_raw: vec![0; 56],
            func: KbFuncConfig::default(),
            func_raw: vec![0; 64],
            defaults_layers: [
                vec![[255, 0, 0]; MAX_KEYS],
                vec![[255, 0, 0]; MAX_KEYS],
                vec![[255, 0, 0]; MAX_KEYS],
                vec![[255, 0, 0]; MAX_KEYS],
            ],
            layers: [
                vec![[255, 0, 0]; MAX_KEYS],
                vec![[255, 0, 0]; MAX_KEYS],
                vec![[255, 0, 0]; MAX_KEYS],
                vec![[255, 0, 0]; MAX_KEYS],
            ],
            triggers: vec![KeyTrigger::default(); MAX_KEYS],
            triggers_raw: vec![0; MAX_KEYS * 8],
            socd_pairs: Vec::new(),
            dks_slots: vec![DksSlot::default(); DKS_SLOTS],
            mt_slots: vec![MtSlot::default(); MT_SLOTS],
            tgl_slots: vec![TglSlot::default(); TGL_SLOTS],
            per_key_rgb: vec![[254, 3, 3]; MAX_KEYS],
            macros: vec![KbMacro::default(); 16],
            factory_backup_exists: p.exists(),
            backup_path_display: config::display_safe_path(&p),
            debug_mode_active: false,
            calibrating: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum KbCommand {
    RefreshAll,
    ReconcileConnection,
    SwitchProfile(u8),
    SaveFunc {
        func: KbFuncConfig,
        update_report_rate: bool,
    },
    SaveTriggers(Vec<KeyTrigger>),
    SaveLayerKeys {
        layer: u8,
        keys: Vec<[u8; 3]>,
    },
    SaveAdvanced {
        layer0_keys: Vec<[u8; 3]>,
        triggers: Vec<KeyTrigger>,
        dks: Vec<DksSlot>,
        mt: Vec<MtSlot>,
        tgl: Vec<TglSlot>,
    },
    SavePerKeyColors(Vec<[u8; 3]>),
    SaveMacros(Vec<KbMacro>),
    SetDebugLiveTravel(bool),
    StartCalibration,
    EndCalibration,
    RestartCalibration,
    RestoreFactoryBackup,
    Shutdown,
}

#[derive(Debug, Clone)]
pub enum KbEvent {
    Snapshot(Box<KeyboardSnapshot>),
    LiveTravel {
        key_idx: u8,
        depth_um: u16,
        calib_state: u8,
    },
    Toast {
        is_error: bool,
        message: String,
    },
    Busy(bool),
}

struct KbWinEvent(HANDLE);
unsafe impl Send for KbWinEvent {}
unsafe impl Sync for KbWinEvent {}

impl KbWinEvent {
    fn new() -> Self {
        let h = unsafe { CreateEventW(std::ptr::null_mut(), 0, 0, std::ptr::null()) };
        Self(h)
    }
    fn signal(&self) {
        if !self.0.is_null() {
            unsafe {
                SetEvent(self.0);
            }
        }
    }
    fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for KbWinEvent {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

pub struct KeyboardWorker {
    tx: Sender<KbCommand>,
    wake_event: Arc<KbWinEvent>,
    join_handle: Option<thread::JoinHandle<()>>,
}

impl KeyboardWorker {
    pub fn spawn<F>(on_event: F) -> Self
    where
        F: Fn(KbEvent) + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        let wake_event = Arc::new(KbWinEvent::new());
        let worker_wake = Arc::clone(&wake_event);
        let join_handle = thread::Builder::new()
            .name("logilite-kb-worker".into())
            .spawn(move || kb_worker_loop(rx, worker_wake, on_event))
            .expect("spawn keyboard worker");
        Self {
            tx,
            wake_event,
            join_handle: Some(join_handle),
        }
    }

    pub fn send(&self, cmd: KbCommand) {
        let _ = self.tx.send(cmd);
        self.wake_event.signal();
    }

    pub fn shutdown(&mut self) {
        let _ = self.tx.send(KbCommand::Shutdown);
        self.wake_event.signal();
        if let Some(h) = self.join_handle.take() {
            let _ = h.join();
        }
    }
}

fn parse_3byte_table(bytes: &[u8], count: usize) -> Vec<[u8; 3]> {
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let o = i * 3;
        if o + 3 <= bytes.len() {
            out.push([bytes[o], bytes[o + 1], bytes[o + 2]]);
        } else {
            out.push([255, 0, 0]);
        }
    }
    out
}

fn encode_3byte_table(entries: &[[u8; 3]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(entries.len() * 3);
    for e in entries {
        out.extend_from_slice(e);
    }
    out
}

fn read_macro_area(tr: &mut McTransport, offset: u16, size: usize) -> Result<Vec<u8>, String> {
    let mut buf = tr.read_area(CMD_MACROS_GET, offset, MC_CHUNK.min(size))?;
    if buf.len() < 32 {
        buf.resize(size, 0);
        return Ok(buf);
    }
    let mut offsets = [0u16; 16];
    for i in 0..16 {
        offsets[i] = u16::from_le_bytes([buf[2 * i], buf[2 * i + 1]]);
    }
    let macro_ended = |buf: &[u8], at: usize| -> bool {
        if at == 0 || at >= size {
            return true;
        }
        let mut o = at;
        while o + 4 <= buf.len() {
            if (buf[o + 2] & 0x80) != 0 {
                return true;
            }
            o += 4;
        }
        false
    };
    while !offsets.iter().all(|&o| macro_ended(&buf, o as usize)) && buf.len() < size {
        let n = MC_CHUNK.min(size - buf.len());
        let chunk = tr.read_area(CMD_MACROS_GET, offset + buf.len() as u16, n)?;
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

pub fn read_full_keyboard_snapshot(tr: &mut McTransport) -> Result<KeyboardSnapshot, String> {
    read_full_keyboard_snapshot_opts(tr, true)
}

fn read_full_keyboard_snapshot_opts(
    tr: &mut McTransport,
    clear_debug_mode: bool,
) -> Result<KeyboardSnapshot, String> {
    let info_raw = tr.exchange(CMD_INFO, 0, None, MC_CHUNK as u8)?;
    let info = KbInfo::from_bytes(&info_raw);
    let base_raw = tr.read_area(CMD_BASE_GET, 0, MC_CHUNK)?;
    let base = KbBase::from_bytes(&base_raw);
    let prof = base.active_profile();

    let func_bytes = tr.read_area(CMD_FUNC_GET, 64 * prof as u16, 64)?;
    let mut func_arr = [0u8; 64];
    func_arr.copy_from_slice(&func_bytes[..64]);
    let mut func = KbFuncConfig::from_bytes(&func_arr);

    // Guarantee debug streaming isn't accidentally left active on initial connect / manual refresh.
    if clear_debug_mode && func.debug_mode {
        let mut quiet = func.clone();
        quiet.debug_mode = false;
        let cleared = quiet.apply_to_bytes(&func_arr, false);
        if tr
            .write_area(CMD_FUNC_SET, 64 * prof as u16, &cleared)
            .is_ok()
        {
            func = quiet;
            func_arr = cleared;
        }
    }

    let mut defaults_layers = [
        vec![[255, 0, 0]; MAX_KEYS],
        vec![[255, 0, 0]; MAX_KEYS],
        vec![[255, 0, 0]; MAX_KEYS],
        vec![[255, 0, 0]; MAX_KEYS],
    ];
    for (li, def_layer) in defaults_layers.iter_mut().enumerate() {
        let off = KEY_LAYER_STRIDE * (MAX_LAYERS * prof as usize + li);
        let raw = tr.read_area(CMD_KEYS_DEFAULT, off as u16, 3 * MAX_KEYS)?;
        *def_layer = parse_3byte_table(&raw, MAX_KEYS);
    }

    let mut layers = [
        vec![[255, 0, 0]; MAX_KEYS],
        vec![[255, 0, 0]; MAX_KEYS],
        vec![[255, 0, 0]; MAX_KEYS],
        vec![[255, 0, 0]; MAX_KEYS],
    ];
    for (li, layer) in layers.iter_mut().enumerate() {
        let off = KEY_LAYER_STRIDE * (MAX_LAYERS * prof as usize + li);
        let raw = tr.read_area(CMD_KEYS_GET, off as u16, 3 * MAX_KEYS)?;
        *layer = parse_3byte_table(&raw, MAX_KEYS);
    }

    let triggers_raw = tr.read_area(
        CMD_TRIGGER_GET,
        (TRIGGER_AREA_STRIDE * prof as usize) as u16,
        8 * MAX_KEYS,
    )?;
    let triggers: Vec<KeyTrigger> = (0..MAX_KEYS)
        .map(|i| KeyTrigger::from_bytes(&triggers_raw[i * 8..(i + 1) * 8]))
        .collect();
    let socd_pairs = extract_socd_pairs(&layers[0], &triggers);

    let dks_raw = tr.read_area(CMD_DKS_GET, (768 * prof as usize) as u16, 24 * DKS_SLOTS)?;
    let dks_slots: Vec<DksSlot> = (0..DKS_SLOTS)
        .map(|i| DksSlot::from_bytes(&dks_raw[i * 24..(i + 1) * 24]))
        .collect();

    let mt_raw = tr.read_area(CMD_MT_GET, (256 * prof as usize) as u16, 6 * MT_SLOTS)?;
    let mt_slots: Vec<MtSlot> = (0..MT_SLOTS)
        .map(|i| MtSlot::from_bytes(&mt_raw[i * 6..(i + 1) * 6]))
        .collect();

    let tgl_raw = tr.read_area(CMD_TGL_GET, (128 * prof as usize) as u16, 3 * TGL_SLOTS)?;
    let tgl_slots: Vec<TglSlot> = (0..TGL_SLOTS)
        .map(|i| TglSlot::from_bytes(&tgl_raw[i * 3..(i + 1) * 3]))
        .collect();

    let colors_raw = tr.read_area(
        CMD_COLORS_GET,
        (LIGHT_AREA_STRIDE * prof as usize) as u16,
        3 * MAX_KEYS,
    )?;
    let per_key_rgb = parse_3byte_table(&colors_raw, MAX_KEYS);

    let macro_offset = if base.is_ordered() {
        0
    } else {
        prof as u16 * 2048
    };
    let macro_size = if base.is_ordered() {
        MACRO_AREA_SIZE
    } else {
        2048
    };
    let macros_raw = read_macro_area(tr, macro_offset, macro_size)?;
    let macros = decode_macros_block(&macros_raw);

    let backup_path = config::keyboard_factory_backup_path();
    let debug_mode_active = func.debug_mode;
    Ok(KeyboardSnapshot {
        connected: true,
        product_name: tr.product.clone(),
        info,
        active_profile: prof,
        profile_count: base.profile_count,
        base_raw,
        func,
        func_raw: func_arr.to_vec(),
        defaults_layers,
        layers,
        triggers,
        triggers_raw,
        socd_pairs,
        dks_slots,
        mt_slots,
        tgl_slots,
        per_key_rgb,
        macros,
        factory_backup_exists: backup_path.exists(),
        backup_path_display: config::display_safe_path(&backup_path),
        debug_mode_active,
        calibrating: false,
    })
}

/// Ensures an immutable factory backup exists on disk BEFORE performing any first write.
pub fn ensure_keyboard_factory_backup(
    tr: &mut McTransport,
    snap: &mut KeyboardSnapshot,
) -> Result<(), String> {
    let path = config::keyboard_factory_backup_path();
    if path.exists() {
        snap.factory_backup_exists = true;
        return Ok(());
    }
    let count = snap.profile_count.clamp(1, 4);
    let mut profiles = Vec::with_capacity(count as usize);
    for p in 0..count {
        let func = tr.read_area(CMD_FUNC_GET, 64 * p as u16, 64)?;
        let defaults = tr.read_area(
            CMD_KEYS_DEFAULT,
            (KEY_LAYER_STRIDE * (MAX_LAYERS * p as usize)) as u16,
            3 * MAX_KEYS,
        )?;
        let mut keys_layers_hex = Vec::with_capacity(MAX_LAYERS);
        for li in 0..MAX_LAYERS {
            let k = tr.read_area(
                CMD_KEYS_GET,
                (KEY_LAYER_STRIDE * (MAX_LAYERS * p as usize + li)) as u16,
                3 * MAX_KEYS,
            )?;
            keys_layers_hex.push(config::encode_hex(&k));
        }
        let triggers = tr.read_area(
            CMD_TRIGGER_GET,
            (TRIGGER_AREA_STRIDE * p as usize) as u16,
            8 * MAX_KEYS,
        )?;
        let dks = tr.read_area(CMD_DKS_GET, (768 * p as usize) as u16, 24 * DKS_SLOTS)?;
        let mt = tr.read_area(CMD_MT_GET, (256 * p as usize) as u16, 6 * MT_SLOTS)?;
        let tgl = tr.read_area(CMD_TGL_GET, (128 * p as usize) as u16, 3 * TGL_SLOTS)?;
        let colors = tr.read_area(
            CMD_COLORS_GET,
            (LIGHT_AREA_STRIDE * p as usize) as u16,
            3 * MAX_KEYS,
        )?;
        profiles.push(KeyboardProfileBackup {
            profile_index: p,
            func_hex: config::encode_hex(&func),
            defaults_hex: config::encode_hex(&defaults),
            keys_layers_hex,
            triggers_hex: config::encode_hex(&triggers),
            dks_hex: config::encode_hex(&dks),
            mt_hex: config::encode_hex(&mt),
            tgl_hex: config::encode_hex(&tgl),
            colors_hex: config::encode_hex(&colors),
        });
    }
    let macros = read_macro_area(tr, 0, MACRO_AREA_SIZE)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let backup = KeyboardFactoryBackup {
        vid: MC_VID,
        pid: MC_PID,
        board_id: snap.info.board_id.clone(),
        fw_version: snap.info.fw_version.clone(),
        created_unix: now,
        base_hex: config::encode_hex(&snap.base_raw),
        profiles,
        macros_hex: config::encode_hex(&macros),
    };
    let (saved_path, _) = config::save_keyboard_factory_backup_once(&backup)?;
    snap.factory_backup_exists = true;
    snap.backup_path_display = config::display_safe_path(&saved_path);
    Ok(())
}

const MACRO_HEADER_LEN: usize = 64;

fn match_key_index(defaults: &[[u8; 3]], key_type: u8, c1: u8, c2: u8) -> Option<u8> {
    if matches!(key_type, 0 | 255) {
        return None;
    }
    defaults
        .iter()
        .position(|&d| d == [key_type, c1, c2])
        .map(|i| i as u8)
}

fn dispatch_unsolicited<F>(
    u: KbUnsolicited,
    tr: &mut Option<McTransport>,
    snap: &mut KeyboardSnapshot,
    on_event: &F,
) where
    F: Fn(KbEvent),
{
    match u {
        KbUnsolicited::LiveTravel {
            key_type,
            code1,
            code2,
            depth_um,
            calib_state,
        } => {
            if let Some(idx) = match_key_index(&snap.defaults_layers[0], key_type, code1, code2) {
                on_event(KbEvent::LiveTravel {
                    key_idx: idx,
                    depth_um,
                    calib_state,
                });
            }
        }
        KbUnsolicited::ProfileChanged(_) => {
            let was_streaming = snap.debug_mode_active;
            if was_streaming {
                if let Some(t) = tr.as_mut() {
                    if let Err(e) = set_debug_mode(t, snap, false) {
                        handle_kb_io_error(tr, snap, on_event, e);
                        return;
                    }
                }
            }
            let synced = resync_snapshot(tr, snap, on_event);
            if synced && was_streaming {
                handle_kb_command(KbCommand::SetDebugLiveTravel(true), tr, snap, on_event);
            }
        }
        KbUnsolicited::FuncConfigChanged => {
            resync_snapshot(tr, snap, on_event);
        }
    }
}

fn resync_snapshot<F>(
    tr: &mut Option<McTransport>,
    snap: &mut KeyboardSnapshot,
    on_event: &F,
) -> bool
where
    F: Fn(KbEvent),
{
    let Some(t) = tr.as_mut() else {
        return false;
    };
    match read_full_keyboard_snapshot_opts(t, false) {
        Ok(mut fresh) => {
            fresh.calibrating = snap.calibrating;
            *snap = fresh;
            on_event(KbEvent::Snapshot(Box::new(snap.clone())));
            true
        }
        Err(e) => {
            on_event(KbEvent::Toast {
                is_error: true,
                message: format!("Lỗi đọc lại dữ liệu bàn phím: {}", e),
            });
            false
        }
    }
}

fn drain_unsolicited<F>(tr: &mut Option<McTransport>, snap: &mut KeyboardSnapshot, on_event: &F)
where
    F: Fn(KbEvent),
{
    let queued = tr
        .as_mut()
        .map(|t| std::mem::take(&mut t.pending_unsolicited))
        .unwrap_or_default();
    let is_profile_change = |u: &KbUnsolicited| matches!(u, KbUnsolicited::ProfileChanged(_));
    let is_live_travel = |u: &KbUnsolicited| matches!(u, KbUnsolicited::LiveTravel { .. });
    let latest_change = queued
        .iter()
        .rposition(is_profile_change)
        .or_else(|| queued.iter().rposition(|u| !is_live_travel(u)))
        .and_then(|index| queued.into_iter().nth(index));
    if let Some(change) = latest_change {
        dispatch_unsolicited(change, tr, snap, on_event);
        if let Some(t) = tr.as_mut() {
            t.pending_unsolicited.clear();
        }
    }
}

fn reconnect_interval(failures: u32) -> Duration {
    Duration::from_secs(5 << failures.min(3))
}

fn merge_trigger_bytes(current_raw: &[u8], triggers: &[KeyTrigger]) -> Vec<u8> {
    let mut next = current_raw.to_vec();
    next.resize(MAX_KEYS * 8, 0);
    for (slot, trigger) in next.as_chunks_mut::<8>().0.iter_mut().zip(triggers) {
        if KeyTrigger::from_bytes(slot) != *trigger {
            slot.copy_from_slice(&trigger.to_bytes());
        }
    }
    next
}

fn retry_connection<F>(
    tr: &mut Option<McTransport>,
    snap: &mut KeyboardSnapshot,
    on_event: &F,
    failures: &mut u32,
) where
    F: Fn(KbEvent),
{
    if tr.is_some() {
        *failures = 0;
        return;
    }
    if !McTransport::is_device_present() {
        *failures = 0;
        return;
    }
    refresh_keyboard_opts(tr, snap, on_event, false, false);
    *failures = if tr.is_some() {
        0
    } else {
        failures.saturating_add(1)
    };
}

fn kb_worker_loop<F>(rx: Receiver<KbCommand>, wake_event: Arc<KbWinEvent>, on_event: F)
where
    F: Fn(KbEvent) + Send + 'static,
{
    let mut tr: Option<McTransport> = None;
    let mut snap = KeyboardSnapshot::default();
    let mut last_check = Instant::now();
    let mut failures = 0u32;

    // Initial connect & automatic immutable backup
    refresh_keyboard(&mut tr, &mut snap, &on_event, false);

    'main: loop {
        loop {
            match rx.try_recv() {
                Ok(KbCommand::Shutdown) => {
                    if let Some(t) = tr.as_mut() {
                        if snap.debug_mode_active {
                            let _ = set_debug_mode(t, &mut snap, false);
                        }
                        if snap.calibrating {
                            let _ = t.exchange(CMD_CALIB_END, 0, Some(&[0]), 0);
                            snap.calibrating = false;
                        }
                    }
                    break 'main;
                }
                Ok(cmd) => {
                    handle_kb_command(cmd, &mut tr, &mut snap, &on_event);
                    drain_unsolicited(&mut tr, &mut snap, &on_event);
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => break 'main,
            }
        }

        let interval = if tr.is_some() {
            Duration::from_secs(30)
        } else {
            reconnect_interval(failures)
        };
        let elapsed = last_check.elapsed();
        if elapsed >= interval {
            retry_connection(&mut tr, &mut snap, &on_event, &mut failures);
            last_check = Instant::now();
            continue;
        }
        let wait_ms = (interval - elapsed).as_millis().clamp(50, 30_000) as u32;

        if let Some(t) = tr.as_mut() {
            let outcome = t.wait_event_or_report(wake_event.raw(), wait_ms);
            match outcome {
                McWaitOutcome::CommandReady => continue,
                McWaitOutcome::Unsolicited(u) | McWaitOutcome::CommandAndUnsolicited(u) => {
                    dispatch_unsolicited(u, &mut tr, &mut snap, &on_event);
                    drain_unsolicited(&mut tr, &mut snap, &on_event);
                }
                McWaitOutcome::Timeout => {}
                McWaitOutcome::IoError(_) => {
                    tr = None;
                    snap.connected = false;
                    snap.debug_mode_active = false;
                    snap.calibrating = false;
                    on_event(KbEvent::Snapshot(Box::new(snap.clone())));
                    last_check = Instant::now();
                }
            }
        } else {
            let w = unsafe { WaitForSingleObject(wake_event.raw(), wait_ms) };
            if w == win32::WAIT_TIMEOUT {
                retry_connection(&mut tr, &mut snap, &on_event, &mut failures);
                last_check = Instant::now();
            }
        }
    }
}

fn set_debug_mode(
    tr: &mut McTransport,
    snap: &mut KeyboardSnapshot,
    enabled: bool,
) -> Result<(), String> {
    if snap.debug_mode_active == enabled {
        return Ok(());
    }
    let prof = snap.active_profile;
    let cur = tr.read_area(CMD_FUNC_GET, 64 * prof as u16, 64)?;
    let mut arr = [0u8; 64];
    arr.copy_from_slice(&cur[..64]);
    let mut cfg = KbFuncConfig::from_bytes(&arr);
    cfg.debug_mode = enabled;
    let next = cfg.apply_to_bytes(&arr, false);
    if next != arr {
        tr.write_area(CMD_FUNC_SET, 64 * prof as u16, &next)?;
    }
    snap.func_raw = next.to_vec();
    snap.func.debug_mode = enabled;
    snap.debug_mode_active = enabled;
    Ok(())
}

const FUNC_AREA_SIZE: usize = 64;
const FUNC_RATE_BYTE: usize = 4;
const USB_RESET_SETTLE: Duration = Duration::from_millis(400);
const USB_RESET_TIMEOUT: Duration = Duration::from_secs(8);
const USB_RESET_POLL: Duration = Duration::from_millis(100);

fn func_offset(profile: u8) -> u16 {
    (FUNC_AREA_SIZE * profile as usize) as u16
}

fn write_func_area(
    tr: &mut McTransport,
    profile: u8,
    is_active: bool,
    prev: &[u8],
    next: &[u8],
) -> Result<(), String> {
    let offset = func_offset(profile);
    let resets_usb = is_active && prev[FUNC_RATE_BYTE] != next[FUNC_RATE_BYTE];
    if !resets_usb {
        return tr.write_area(CMD_FUNC_SET, offset, next);
    }
    let mut same_rate = next.to_vec();
    same_rate[FUNC_RATE_BYTE] = prev[FUNC_RATE_BYTE];
    if same_rate != prev {
        tr.write_area(CMD_FUNC_SET, offset, &same_rate)?;
    }
    let started = Instant::now();
    let write_result = tr.exchange(CMD_FUNC_SET, offset, Some(&next[..MC_CHUNK]), 0);
    thread::sleep(USB_RESET_SETTLE);
    while started.elapsed() < USB_RESET_TIMEOUT {
        if let Ok(mut fresh) = McTransport::connect() {
            if let Ok(func) = fresh.read_area(CMD_FUNC_GET, offset, FUNC_AREA_SIZE) {
                *tr = fresh;
                if func[FUNC_RATE_BYTE] == next[FUNC_RATE_BYTE] {
                    return Ok(());
                }
                write_result?;
                return Err("Bàn phím không nhận tần số quét mới".into());
            }
        }
        thread::sleep(USB_RESET_POLL);
    }
    Err("Bàn phím chưa kết nối lại sau khi đổi tần số quét".into())
}

fn restore_keyboard_backup(tr: &mut McTransport, backup: &ValidatedKbBackup) -> Result<(), String> {
    for p in &backup.profiles {
        let idx = p.profile_index as usize;
        for (li, kb) in p.keys_layers.iter().enumerate() {
            tr.write_area_aligned(
                CMD_KEYS_SET,
                (KEY_LAYER_STRIDE * (MAX_LAYERS * idx + li)) as u16,
                kb,
                3,
            )?;
        }
        tr.write_area_aligned(
            CMD_TRIGGER_SET,
            (TRIGGER_AREA_STRIDE * idx) as u16,
            &p.triggers,
            8,
        )?;
        tr.write_area_aligned(CMD_DKS_SET, (768 * idx) as u16, &p.dks, 24)?;
        tr.write_area_aligned(CMD_MT_SET, (256 * idx) as u16, &p.mt, 6)?;
        tr.write_area_aligned(CMD_TGL_SET, (128 * idx) as u16, &p.tgl, 3)?;
        tr.write_area_aligned(
            CMD_COLORS_SET,
            (LIGHT_AREA_STRIDE * idx) as u16,
            &p.colors,
            3,
        )?;
    }
    if !backup.macros.is_empty() {
        tr.write_area(CMD_MACROS_SET, 0, &backup.macros)?;
    }
    tr.write_area(CMD_BASE_SET, 0, &backup.base_bytes[..56])?;
    let active = KbBase::from_bytes(&backup.base_bytes).active_profile();
    for p in &backup.profiles {
        let current = tr.read_area(CMD_FUNC_GET, func_offset(p.profile_index), FUNC_AREA_SIZE)?;
        write_func_area(
            tr,
            p.profile_index,
            p.profile_index == active,
            &current,
            &p.func,
        )?;
    }
    Ok(())
}

fn refresh_keyboard<F>(
    tr: &mut Option<McTransport>,
    snap: &mut KeyboardSnapshot,
    on_event: &F,
    notify_toast: bool,
) where
    F: Fn(KbEvent),
{
    refresh_keyboard_opts(tr, snap, on_event, notify_toast, true);
}

fn refresh_keyboard_opts<F>(
    tr: &mut Option<McTransport>,
    snap: &mut KeyboardSnapshot,
    on_event: &F,
    notify_toast: bool,
    emit_busy: bool,
) where
    F: Fn(KbEvent),
{
    if emit_busy {
        on_event(KbEvent::Busy(true));
    }
    if snap.calibrating {
        if let Some(t) = tr.as_mut() {
            let _ = t.exchange(CMD_CALIB_END, 0, Some(&[0]), 0);
        }
        snap.calibrating = false;
    }
    *tr = None;
    let announce_failure = snap.connected || notify_toast;
    match McTransport::connect() {
        Ok(mut conn) => match read_full_keyboard_snapshot(&mut conn) {
            Ok(mut s) => {
                let _ = ensure_keyboard_factory_backup(&mut conn, &mut s);
                *snap = s.clone();
                *tr = Some(conn);
                on_event(KbEvent::Snapshot(Box::new(s)));
                if notify_toast {
                    on_event(KbEvent::Toast {
                        is_error: false,
                        message: format!(
                            "Đã đồng bộ bàn phím {} ({})",
                            snap.product_name, snap.info.fw_version
                        ),
                    });
                }
            }
            Err(e) => {
                snap.connected = false;
                if announce_failure {
                    on_event(KbEvent::Snapshot(Box::new(snap.clone())));
                }
                if notify_toast {
                    on_event(KbEvent::Toast {
                        is_error: true,
                        message: format!("Lỗi đọc dữ liệu bàn phím: {}", e),
                    });
                }
            }
        },
        Err(e) => {
            snap.connected = false;
            if announce_failure {
                on_event(KbEvent::Snapshot(Box::new(snap.clone())));
            }
            if notify_toast {
                on_event(KbEvent::Toast {
                    is_error: true,
                    message: e,
                });
            }
        }
    }
    if emit_busy {
        on_event(KbEvent::Busy(false));
    }
}

fn handle_kb_io_error<F>(
    tr: &mut Option<McTransport>,
    snap: &mut KeyboardSnapshot,
    on_event: &F,
    msg: String,
) where
    F: Fn(KbEvent),
{
    if !McTransport::is_device_present() {
        *tr = None;
        snap.connected = false;
        snap.debug_mode_active = false;
        snap.calibrating = false;
        on_event(KbEvent::Snapshot(Box::new(snap.clone())));
    } else {
        resync_snapshot(tr, snap, on_event);
    }
    on_event(KbEvent::Toast {
        is_error: true,
        message: msg,
    });
}

fn handle_kb_command<F>(
    cmd: KbCommand,
    tr: &mut Option<McTransport>,
    snap: &mut KeyboardSnapshot,
    on_event: &F,
) where
    F: Fn(KbEvent),
{
    match cmd {
        KbCommand::Shutdown => {}
        KbCommand::RefreshAll => {
            refresh_keyboard(tr, snap, on_event, true);
        }
        KbCommand::ReconcileConnection => {
            if !McTransport::is_device_present() {
                if tr.is_some() || snap.connected {
                    *tr = None;
                    snap.connected = false;
                    snap.debug_mode_active = false;
                    snap.calibrating = false;
                    on_event(KbEvent::Snapshot(Box::new(snap.clone())));
                }
            } else if tr.is_none() {
                refresh_keyboard(tr, snap, on_event, false);
            }
        }
        KbCommand::SetDebugLiveTravel(enabled) => {
            if tr.is_some() && snap.debug_mode_active != enabled {
                let res = tr
                    .as_mut()
                    .map(|t| set_debug_mode(t, snap, enabled))
                    .unwrap();
                match res {
                    Ok(()) => on_event(KbEvent::Snapshot(Box::new(snap.clone()))),
                    Err(e) => handle_kb_io_error(
                        tr,
                        snap,
                        on_event,
                        format!("Không bật/tắt được theo dõi hành trình trực tiếp: {}", e),
                    ),
                }
            }
        }
        other => {
            on_event(KbEvent::Busy(true));
            handle_kb_busy_command(other, tr, snap, on_event);
            on_event(KbEvent::Busy(false));
        }
    }
}

fn handle_kb_busy_command<F>(
    cmd: KbCommand,
    tr: &mut Option<McTransport>,
    snap: &mut KeyboardSnapshot,
    on_event: &F,
) where
    F: Fn(KbEvent),
{
    match cmd {
        KbCommand::Shutdown
        | KbCommand::RefreshAll
        | KbCommand::ReconcileConnection
        | KbCommand::SetDebugLiveTravel(_) => {}
        KbCommand::SwitchProfile(prof) => {
            if tr.is_none() {
                refresh_keyboard_opts(tr, snap, on_event, false, false);
            }
            if let Some(t) = tr.as_mut() {
                if snap.calibrating {
                    let _ = t.exchange(CMD_CALIB_END, 0, Some(&[0]), 0);
                    snap.calibrating = false;
                }
                if let Err(e) = set_debug_mode(t, snap, false) {
                    handle_kb_io_error(
                        tr,
                        snap,
                        on_event,
                        format!("Không chuyển được Profile bàn phím: {}", e),
                    );
                    return;
                }
                let cur_base = KbBase::from_bytes(&snap.base_raw);
                let next_base = cur_base.with_active_profile(prof);
                let res = tr
                    .as_mut()
                    .unwrap()
                    .write_area(CMD_BASE_SET, 0, &next_base.raw);
                match res {
                    Ok(()) => match read_full_keyboard_snapshot(tr.as_mut().unwrap()) {
                        Ok(fresh) => {
                            *snap = fresh.clone();
                            on_event(KbEvent::Snapshot(Box::new(fresh)));
                            on_event(KbEvent::Toast {
                                is_error: false,
                                message: format!("Đã chuyển bàn phím sang Profile P{}", prof + 1),
                            });
                        }
                        Err(e) => handle_kb_io_error(
                            tr,
                            snap,
                            on_event,
                            format!("Đã gửi lệnh đổi Profile nhưng lỗi đọc lại: {}", e),
                        ),
                    },
                    Err(e) => handle_kb_io_error(
                        tr,
                        snap,
                        on_event,
                        format!("Không chuyển được Profile bàn phím: {}", e),
                    ),
                }
            } else {
                on_event(KbEvent::Toast {
                    is_error: true,
                    message: "Chưa kết nối bàn phím Mix 87-III".into(),
                });
            }
        }
        KbCommand::SaveFunc {
            mut func,
            update_report_rate,
        } => {
            if let Some(t) = tr.as_mut() {
                if let Err(e) = ensure_keyboard_factory_backup(t, snap) {
                    on_event(KbEvent::Toast {
                        is_error: true,
                        message: e,
                    });
                    return;
                }
                func.debug_mode = snap.debug_mode_active;
                let mut prev = [0u8; 64];
                if snap.func_raw.len() >= 64 {
                    prev.copy_from_slice(&snap.func_raw[..64]);
                }
                let next = func.apply_to_bytes(&prev, update_report_rate);
                if next == prev {
                    on_event(KbEvent::Toast {
                        is_error: false,
                        message: "Cấu hình bàn phím đã đồng bộ sẵn".into(),
                    });
                    return;
                }
                let res = write_func_area(
                    tr.as_mut().unwrap(),
                    snap.active_profile,
                    true,
                    &prev,
                    &next,
                );
                match res {
                    Ok(()) => {
                        snap.func_raw = next.to_vec();
                        snap.func = KbFuncConfig::from_bytes(&next);
                        on_event(KbEvent::Snapshot(Box::new(snap.clone())));
                        on_event(KbEvent::Toast {
                            is_error: false,
                            message: "Đã lưu cấu hình vào bàn phím Mix 87-III!".into(),
                        });
                    }
                    Err(e) => handle_kb_io_error(
                        tr,
                        snap,
                        on_event,
                        format!("Lỗi lưu cấu hình bàn phím: {}", e),
                    ),
                }
            } else {
                on_event(KbEvent::Toast {
                    is_error: true,
                    message: "Chưa kết nối bàn phím Mix 87-III".into(),
                });
            }
        }
        KbCommand::SaveTriggers(triggers) => {
            if let Err(e) = validate_triggers_safe(&triggers) {
                on_event(KbEvent::Toast {
                    is_error: true,
                    message: e,
                });
                return;
            }
            if let Some(t) = tr.as_mut() {
                if let Err(e) = ensure_keyboard_factory_backup(t, snap) {
                    on_event(KbEvent::Toast {
                        is_error: true,
                        message: e,
                    });
                    return;
                }
                let next_raw = merge_trigger_bytes(&snap.triggers_raw, &triggers);
                let off = (TRIGGER_AREA_STRIDE * snap.active_profile as usize) as u16;
                let res = tr.as_mut().unwrap().write_area_diff(
                    CMD_TRIGGER_SET,
                    off,
                    &snap.triggers_raw,
                    &next_raw,
                    8,
                );
                match res {
                    Ok(pkts) => {
                        snap.triggers_raw = next_raw;
                        snap.triggers = triggers;
                        snap.socd_pairs = extract_socd_pairs(&snap.layers[0], &snap.triggers);
                        on_event(KbEvent::Snapshot(Box::new(snap.clone())));
                        on_event(KbEvent::Toast {
                            is_error: false,
                            message: if pkts > 0 {
                                "Đã lưu hành trình & Rapid Trigger xuống bàn phím!".into()
                            } else {
                                "Thông số hành trình trên bàn phím đã đồng bộ sẵn".into()
                            },
                        });
                    }
                    Err(e) => handle_kb_io_error(
                        tr,
                        snap,
                        on_event,
                        format!("Lỗi lưu Rapid Trigger: {}", e),
                    ),
                }
            } else {
                on_event(KbEvent::Toast {
                    is_error: true,
                    message: "Chưa kết nối bàn phím Mix 87-III".into(),
                });
            }
        }
        KbCommand::SaveLayerKeys { layer, keys } => {
            let li = layer as usize;
            if li >= MAX_LAYERS || keys.len() != MAX_KEYS {
                on_event(KbEvent::Toast {
                    is_error: true,
                    message: "Bản đồ phím không hợp lệ, chưa ghi gì xuống bàn phím".into(),
                });
                return;
            }
            if let Some(t) = tr.as_mut() {
                if let Err(e) = ensure_keyboard_factory_backup(t, snap) {
                    on_event(KbEvent::Toast {
                        is_error: true,
                        message: e,
                    });
                    return;
                }
                let prev = encode_3byte_table(&snap.layers[li]);
                let next = encode_3byte_table(&keys);
                let off =
                    (KEY_LAYER_STRIDE * (MAX_LAYERS * snap.active_profile as usize + li)) as u16;
                let res = tr
                    .as_mut()
                    .unwrap()
                    .write_area_diff(CMD_KEYS_SET, off, &prev, &next, 3);
                match res {
                    Ok(_) => {
                        snap.layers[li] = keys;
                        if li == 0 {
                            snap.socd_pairs = extract_socd_pairs(&snap.layers[0], &snap.triggers);
                        }
                        on_event(KbEvent::Snapshot(Box::new(snap.clone())));
                        on_event(KbEvent::Toast {
                            is_error: false,
                            message: format!("Đã lưu bản đồ phím Layer {}!", li),
                        });
                    }
                    Err(e) => handle_kb_io_error(
                        tr,
                        snap,
                        on_event,
                        format!("Lỗi lưu bản đồ phím: {}", e),
                    ),
                }
            } else {
                on_event(KbEvent::Toast {
                    is_error: true,
                    message: "Chưa kết nối bàn phím Mix 87-III".into(),
                });
            }
        }
        KbCommand::SaveAdvanced {
            layer0_keys,
            triggers,
            dks,
            mt,
            tgl,
        } => {
            if let Err(e) = validate_triggers_safe(&triggers) {
                on_event(KbEvent::Toast {
                    is_error: true,
                    message: e,
                });
                return;
            }
            if let Some(t) = tr.as_mut() {
                if let Err(e) = ensure_keyboard_factory_backup(t, snap) {
                    on_event(KbEvent::Toast {
                        is_error: true,
                        message: e,
                    });
                    return;
                }
                let prof = snap.active_profile as usize;

                // 1. DKS
                let mut prev_dks = Vec::with_capacity(DKS_SLOTS * 24);
                for s in &snap.dks_slots {
                    prev_dks.extend_from_slice(&s.to_bytes());
                }
                let mut next_dks = Vec::with_capacity(DKS_SLOTS * 24);
                for s in dks.iter().take(DKS_SLOTS) {
                    next_dks.extend_from_slice(&s.to_bytes());
                }
                next_dks.resize(DKS_SLOTS * 24, 0);

                // 2. MT
                let mut prev_mt = Vec::with_capacity(MT_SLOTS * 6);
                for s in &snap.mt_slots {
                    prev_mt.extend_from_slice(&s.to_bytes());
                }
                let mut next_mt = Vec::with_capacity(MT_SLOTS * 6);
                for s in mt.iter().take(MT_SLOTS) {
                    next_mt.extend_from_slice(&s.to_bytes());
                }
                next_mt.resize(MT_SLOTS * 6, 0);

                // 3. TGL
                let mut prev_tgl = Vec::with_capacity(TGL_SLOTS * 3);
                for s in &snap.tgl_slots {
                    prev_tgl.extend_from_slice(&s.to_bytes());
                }
                let mut next_tgl = Vec::with_capacity(TGL_SLOTS * 3);
                for s in tgl.iter().take(TGL_SLOTS) {
                    next_tgl.extend_from_slice(&s.to_bytes());
                }
                next_tgl.resize(TGL_SLOTS * 3, 0);

                // 4. Triggers & Layer 0 keys
                let next_trig = merge_trigger_bytes(&snap.triggers_raw, &triggers);

                let prev_k = encode_3byte_table(&snap.layers[0]);
                let next_k = encode_3byte_table(&layer0_keys);

                let res = {
                    let t = tr.as_mut().unwrap();
                    t.write_area_diff(CMD_DKS_SET, (768 * prof) as u16, &prev_dks, &next_dks, 24)
                        .and_then(|_| {
                            t.write_area_diff(
                                CMD_MT_SET,
                                (256 * prof) as u16,
                                &prev_mt,
                                &next_mt,
                                6,
                            )
                        })
                        .and_then(|_| {
                            t.write_area_diff(
                                CMD_TGL_SET,
                                (128 * prof) as u16,
                                &prev_tgl,
                                &next_tgl,
                                3,
                            )
                        })
                        .and_then(|_| {
                            t.write_area_diff(
                                CMD_TRIGGER_SET,
                                (TRIGGER_AREA_STRIDE * prof) as u16,
                                &snap.triggers_raw,
                                &next_trig,
                                8,
                            )
                        })
                        .and_then(|_| {
                            t.write_area_diff(
                                CMD_KEYS_SET,
                                (KEY_LAYER_STRIDE * (MAX_LAYERS * prof)) as u16,
                                &prev_k,
                                &next_k,
                                3,
                            )
                        })
                };

                match res {
                    Ok(_) => {
                        snap.dks_slots = dks;
                        snap.mt_slots = mt;
                        snap.tgl_slots = tgl;
                        snap.triggers_raw = next_trig;
                        snap.triggers = triggers;
                        snap.layers[0] = layer0_keys;
                        snap.socd_pairs = extract_socd_pairs(&snap.layers[0], &snap.triggers);
                        on_event(KbEvent::Snapshot(Box::new(snap.clone())));
                        on_event(KbEvent::Toast {
                            is_error: false,
                            message: "Đã lưu Phím nâng cao (SOCD / DKS / MT / TGL)!".into(),
                        });
                    }
                    Err(e) => handle_kb_io_error(
                        tr,
                        snap,
                        on_event,
                        format!("Lỗi lưu Phím nâng cao: {}", e),
                    ),
                }
            } else {
                on_event(KbEvent::Toast {
                    is_error: true,
                    message: "Chưa kết nối bàn phím Mix 87-III".into(),
                });
            }
        }
        KbCommand::SavePerKeyColors(colors) => {
            if let Some(t) = tr.as_mut() {
                if let Err(e) = ensure_keyboard_factory_backup(t, snap) {
                    on_event(KbEvent::Toast {
                        is_error: true,
                        message: e,
                    });
                    return;
                }
                let prev = encode_3byte_table(&snap.per_key_rgb);
                let next = encode_3byte_table(&colors);
                let off = (LIGHT_AREA_STRIDE * snap.active_profile as usize) as u16;
                let res =
                    tr.as_mut()
                        .unwrap()
                        .write_area_diff(CMD_COLORS_SET, off, &prev, &next, 3);
                match res {
                    Ok(_) => {
                        snap.per_key_rgb = colors;
                        on_event(KbEvent::Snapshot(Box::new(snap.clone())));
                        on_event(KbEvent::Toast {
                            is_error: false,
                            message: "Đã lưu màu LED từng phím (Per-Key RGB)!".into(),
                        });
                    }
                    Err(e) => handle_kb_io_error(
                        tr,
                        snap,
                        on_event,
                        format!("Lỗi lưu LED từng phím: {}", e),
                    ),
                }
            } else {
                on_event(KbEvent::Toast {
                    is_error: true,
                    message: "Chưa kết nối bàn phím Mix 87-III".into(),
                });
            }
        }
        KbCommand::SaveMacros(macros) => {
            if let Some(t) = tr.as_mut() {
                if let Err(e) = ensure_keyboard_factory_backup(t, snap) {
                    on_event(KbEvent::Toast {
                        is_error: true,
                        message: e,
                    });
                    return;
                }
                let base = KbBase::from_bytes(&snap.base_raw);
                let off = if base.is_ordered() {
                    0
                } else {
                    snap.active_profile as u16 * 2048
                };
                let size = if base.is_ordered() {
                    MACRO_AREA_SIZE
                } else {
                    2048
                };
                match encode_macros_block(&macros, size) {
                    Ok(block) => {
                        let (header, events) = block.split_at(MACRO_HEADER_LEN);
                        let t = tr.as_mut().unwrap();
                        let res = t
                            .write_area(CMD_MACROS_SET, off + MACRO_HEADER_LEN as u16, events)
                            .and_then(|_| t.write_area(CMD_MACROS_SET, off, header));
                        match res {
                            Ok(()) => {
                                snap.macros = decode_macros_block(&block);
                                on_event(KbEvent::Snapshot(Box::new(snap.clone())));
                                on_event(KbEvent::Toast {
                                    is_error: false,
                                    message: "Đã lưu danh sách Macro vào bàn phím!".into(),
                                });
                            }
                            Err(e) => handle_kb_io_error(
                                tr,
                                snap,
                                on_event,
                                format!("Lỗi lưu Macro: {}", e),
                            ),
                        }
                    }
                    Err(e) => on_event(KbEvent::Toast {
                        is_error: true,
                        message: e,
                    }),
                }
            } else {
                on_event(KbEvent::Toast {
                    is_error: true,
                    message: "Chưa kết nối bàn phím Mix 87-III".into(),
                });
            }
        }
        KbCommand::StartCalibration => {
            if tr.is_some() {
                let res = tr
                    .as_mut()
                    .unwrap()
                    .exchange(CMD_CALIB_START, 0, Some(&[0]), 0);
                match res {
                    Ok(_) => {
                        snap.calibrating = true;
                        on_event(KbEvent::Snapshot(Box::new(snap.clone())));
                        on_event(KbEvent::Toast {
                            is_error: false,
                            message: "Đang hiệu chuẩn — hãy nhấn hết hành trình các phím rồi bấm Hoàn tất".into(),
                        });
                    }
                    Err(e) => handle_kb_io_error(
                        tr,
                        snap,
                        on_event,
                        format!("Lỗi bắt đầu hiệu chuẩn: {}", e),
                    ),
                }
            } else {
                on_event(KbEvent::Toast {
                    is_error: true,
                    message: "Chưa kết nối bàn phím Mix 87-III".into(),
                });
            }
        }
        KbCommand::EndCalibration => {
            if tr.is_some() {
                let res = tr
                    .as_mut()
                    .unwrap()
                    .exchange(CMD_CALIB_END, 0, Some(&[0]), 0);
                match res {
                    Ok(_) => {
                        snap.calibrating = false;
                        on_event(KbEvent::Snapshot(Box::new(snap.clone())));
                        on_event(KbEvent::Toast {
                            is_error: false,
                            message: "Đã hoàn tất hiệu chuẩn hành trình switch!".into(),
                        });
                    }
                    Err(e) => handle_kb_io_error(
                        tr,
                        snap,
                        on_event,
                        format!("Lỗi kết thúc hiệu chuẩn: {}", e),
                    ),
                }
            } else {
                on_event(KbEvent::Toast {
                    is_error: true,
                    message: "Chưa kết nối bàn phím Mix 87-III".into(),
                });
            }
        }
        KbCommand::RestartCalibration => {
            if let Some(t) = tr.as_mut() {
                match t.exchange(CMD_CALIB_RESTART, 0, Some(&[0]), 0) {
                    Ok(_) => {
                        snap.calibrating = true;
                        on_event(KbEvent::Snapshot(Box::new(snap.clone())));
                        on_event(KbEvent::Toast {
                            is_error: false,
                            message: "Đã khởi động lại quá trình hiệu chuẩn — hãy nhấn hết hành trình các phím".into(),
                        });
                    }
                    Err(e) => {
                        snap.calibrating = false;
                        handle_kb_io_error(
                            tr,
                            snap,
                            on_event,
                            format!("Lỗi khởi động lại hiệu chuẩn: {}", e),
                        );
                    }
                }
            } else {
                on_event(KbEvent::Toast {
                    is_error: true,
                    message: "Chưa kết nối bàn phím Mix 87-III".into(),
                });
            }
        }
        KbCommand::RestoreFactoryBackup => {
            let mut drop_transport = false;
            if let Some(t) = tr.as_mut() {
                if snap.calibrating {
                    let _ = t.exchange(CMD_CALIB_END, 0, Some(&[0]), 0);
                    snap.calibrating = false;
                }
                match config::load_keyboard_factory_backup()
                    .and_then(|b| validate_keyboard_factory_backup(&b))
                {
                    Ok(validated) => {
                        if let Err(e) = restore_keyboard_backup(t, &validated) {
                            drop_transport = true;
                            on_event(KbEvent::Toast {
                                is_error: true,
                                message: format!("Lỗi khôi phục sao lưu bàn phím: {}", e),
                            });
                        } else {
                            match read_full_keyboard_snapshot(t) {
                                Ok(fresh) => {
                                    *snap = fresh.clone();
                                    on_event(KbEvent::Snapshot(Box::new(fresh)));
                                    on_event(KbEvent::Toast {
                                        is_error: false,
                                        message: "Đã khôi phục toàn bộ cài đặt gốc của Mix 87-III!"
                                            .into(),
                                    });
                                }
                                Err(e) => {
                                    drop_transport = true;
                                    on_event(KbEvent::Toast {
                                        is_error: true,
                                        message: format!(
                                            "Đã ghi bản sao lưu gốc nhưng lỗi đọc lại: {}",
                                            e
                                        ),
                                    });
                                }
                            }
                        }
                    }
                    Err(e) => on_event(KbEvent::Toast {
                        is_error: true,
                        message: e,
                    }),
                }
            } else {
                on_event(KbEvent::Toast {
                    is_error: true,
                    message: "Chưa kết nối bàn phím Mix 87-III".into(),
                });
            }
            if drop_transport {
                *tr = None;
                snap.connected = false;
                snap.debug_mode_active = false;
                on_event(KbEvent::Snapshot(Box::new(snap.clone())));
            }
        }
    }
}

struct ValidatedKbProfile {
    profile_index: u8,
    func: Vec<u8>,
    keys_layers: Vec<Vec<u8>>,
    triggers: Vec<u8>,
    dks: Vec<u8>,
    mt: Vec<u8>,
    tgl: Vec<u8>,
    colors: Vec<u8>,
}

struct ValidatedKbBackup {
    base_bytes: Vec<u8>,
    profiles: Vec<ValidatedKbProfile>,
    macros: Vec<u8>,
}

fn validate_keyboard_factory_backup(
    backup: &KeyboardFactoryBackup,
) -> Result<ValidatedKbBackup, String> {
    let base_bytes = config::decode_hex(&backup.base_hex)?;
    if base_bytes.len() < 56 {
        return Err("Bản sao lưu base_hex không đủ 56 byte".into());
    }
    if backup.profiles.is_empty() {
        return Err("Bản sao lưu không có cấu hình nào".into());
    }
    let mut seen = [false; MAX_PROFILES];
    let mut profiles = Vec::with_capacity(backup.profiles.len());
    for p in &backup.profiles {
        let idx = p.profile_index as usize;
        if idx >= MAX_PROFILES {
            return Err(format!(
                "Chỉ số cấu hình không hợp lệ trong bản sao lưu: {}",
                p.profile_index
            ));
        }
        if seen[idx] {
            return Err(format!("Trùng lặp cấu hình {} trong bản sao lưu", idx));
        }
        seen[idx] = true;
        let mut func = config::decode_hex(&p.func_hex)?;
        if func.len() != 64 {
            return Err(format!(
                "Bản sao lưu cấu hình {} có func_hex không hợp lệ ({}B)",
                idx,
                func.len()
            ));
        }
        func[7] &= !0x08;
        if p.keys_layers_hex.len() > MAX_LAYERS {
            return Err(format!(
                "Bản sao lưu cấu hình {} có quá nhiều layer ({})",
                idx,
                p.keys_layers_hex.len()
            ));
        }
        let mut keys_layers = Vec::with_capacity(p.keys_layers_hex.len());
        for (li, kh) in p.keys_layers_hex.iter().enumerate() {
            let kb = config::decode_hex(kh)?;
            if kb.len() != 3 * MAX_KEYS {
                return Err(format!(
                    "Bản sao lưu cấu hình {} layer {} sai kích thước ({}B)",
                    idx,
                    li,
                    kb.len()
                ));
            }
            keys_layers.push(kb);
        }
        let triggers = config::decode_hex(&p.triggers_hex)?;
        if triggers.len() != 8 * MAX_KEYS {
            return Err(format!(
                "Bản sao lưu cấu hình {} triggers_hex sai kích thước ({}B)",
                idx,
                triggers.len()
            ));
        }
        let dks = config::decode_hex(&p.dks_hex)?;
        if dks.len() != 24 * DKS_SLOTS {
            return Err(format!(
                "Bản sao lưu cấu hình {} dks_hex sai kích thước ({}B)",
                idx,
                dks.len()
            ));
        }
        let mt = config::decode_hex(&p.mt_hex)?;
        if mt.len() != 6 * MT_SLOTS {
            return Err(format!(
                "Bản sao lưu cấu hình {} mt_hex sai kích thước ({}B)",
                idx,
                mt.len()
            ));
        }
        let tgl = config::decode_hex(&p.tgl_hex)?;
        if tgl.len() != 3 * TGL_SLOTS {
            return Err(format!(
                "Bản sao lưu cấu hình {} tgl_hex sai kích thước ({}B)",
                idx,
                tgl.len()
            ));
        }
        let colors = config::decode_hex(&p.colors_hex)?;
        if colors.len() != 3 * MAX_KEYS {
            return Err(format!(
                "Bản sao lưu cấu hình {} colors_hex sai kích thước ({}B)",
                idx,
                colors.len()
            ));
        }
        profiles.push(ValidatedKbProfile {
            profile_index: p.profile_index,
            func,
            keys_layers,
            triggers,
            dks,
            mt,
            tgl,
            colors,
        });
    }
    let macros = config::decode_hex(&backup.macros_hex)?;
    if macros.len() > MACRO_AREA_SIZE {
        return Err(format!(
            "Bản sao lưu macros_hex vượt quá giới hạn ({}B)",
            macros.len()
        ));
    }
    Ok(ValidatedKbBackup {
        base_bytes,
        profiles,
        macros,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_merge_trigger_bytes_rewrites_only_changed_slots() {
        let raw: Vec<u8> = (0..MAX_KEYS * 8).map(|i| (i % 7) as u8 | 0x20).collect();
        let mut triggers: Vec<KeyTrigger> = raw
            .as_chunks::<8>()
            .0
            .iter()
            .map(|b| KeyTrigger::from_bytes(b))
            .collect();
        assert_eq!(merge_trigger_bytes(&raw, &triggers), raw);

        triggers[5].set_actuation_mm(2.0);
        let next = merge_trigger_bytes(&raw, &triggers);
        assert_eq!(next[5 * 8..6 * 8], triggers[5].to_bytes());
        assert_eq!(next[..5 * 8], raw[..5 * 8]);
        assert_eq!(next[6 * 8..], raw[6 * 8..]);
    }

    #[test]
    fn test_reconnect_interval_backs_off_and_caps() {
        assert_eq!(reconnect_interval(0), Duration::from_secs(5));
        assert_eq!(reconnect_interval(1), Duration::from_secs(10));
        assert_eq!(reconnect_interval(99), Duration::from_secs(40));
    }

    #[test]
    fn test_match_key_index_rejects_empty_entries() {
        let mut defaults = vec![[255, 0, 0]; MAX_KEYS];
        defaults[0] = [0, 0, 0];
        defaults[91] = [16, 0, 26];

        assert_eq!(match_key_index(&defaults, 0, 0, 0), None);
        assert_eq!(match_key_index(&defaults, 255, 0, 0), None);
        assert_eq!(match_key_index(&defaults, 16, 0, 26), Some(91));
    }

    #[test]
    fn test_validate_keyboard_factory_backup_rejects_corrupt_before_write() {
        let valid_profile = KeyboardProfileBackup {
            profile_index: 0,
            func_hex: config::encode_hex(&[0x08; 64]),
            defaults_hex: config::encode_hex(&vec![0u8; 3 * MAX_KEYS]),
            keys_layers_hex: vec![config::encode_hex(&vec![0u8; 3 * MAX_KEYS])],
            triggers_hex: config::encode_hex(&vec![0u8; 8 * MAX_KEYS]),
            dks_hex: config::encode_hex(&vec![0u8; 24 * DKS_SLOTS]),
            mt_hex: config::encode_hex(&[0u8; 6 * MT_SLOTS]),
            tgl_hex: config::encode_hex(&[0u8; 3 * TGL_SLOTS]),
            colors_hex: config::encode_hex(&vec![0u8; 3 * MAX_KEYS]),
        };
        let good = KeyboardFactoryBackup {
            vid: MC_VID,
            pid: MC_PID,
            board_id: "300d".into(),
            fw_version: "1.0".into(),
            created_unix: 0,
            base_hex: config::encode_hex(&[0u8; 56]),
            profiles: vec![valid_profile.clone()],
            macros_hex: config::encode_hex(&[0u8; 32]),
        };

        let validated = validate_keyboard_factory_backup(&good).unwrap();
        assert_eq!(validated.profiles[0].func[7] & 0x08, 0);

        let short_base = KeyboardFactoryBackup {
            base_hex: config::encode_hex(&[0u8; 10]),
            ..good.clone()
        };
        assert!(validate_keyboard_factory_backup(&short_base).is_err());

        let empty_profiles = KeyboardFactoryBackup {
            profiles: vec![],
            ..good.clone()
        };
        assert!(validate_keyboard_factory_backup(&empty_profiles).is_err());

        let bad_idx = KeyboardFactoryBackup {
            profiles: vec![KeyboardProfileBackup {
                profile_index: MAX_PROFILES as u8,
                ..valid_profile.clone()
            }],
            ..good.clone()
        };
        assert!(validate_keyboard_factory_backup(&bad_idx).is_err());

        let bad_triggers = KeyboardFactoryBackup {
            profiles: vec![KeyboardProfileBackup {
                triggers_hex: config::encode_hex(&[0u8; 16]),
                ..valid_profile
            }],
            ..good.clone()
        };
        assert!(validate_keyboard_factory_backup(&bad_triggers).is_err());

        let oversized_macros = KeyboardFactoryBackup {
            macros_hex: config::encode_hex(&vec![0u8; MACRO_AREA_SIZE + 1]),
            ..good
        };
        assert!(validate_keyboard_factory_backup(&oversized_macros).is_err());
    }

    #[test]
    #[ignore]
    fn test_live_mix87_backup_read_and_safe_roundtrip() {
        let mut conn = McTransport::connect().expect("Mix 87-III must be plugged in");
        let mut snap =
            read_full_keyboard_snapshot(&mut conn).expect("Read full Mix 87-III snapshot");
        println!(
            "Connected Mix 87-III: {} | FW={} | board={} | active_profile={} | poll_code={}",
            snap.product_name,
            snap.info.fw_version,
            snap.info.board_id,
            snap.active_profile,
            snap.func.polling_rate_code
        );
        assert!(snap.connected);
        validate_triggers_safe(&snap.triggers).expect("All Hall Effect triggers must pass bounds");
        for k in crate::keyboard::layout::MIX87_KEYS {
            assert_eq!(
                snap.defaults_layers[0][k.matrix_idx as usize],
                k.default_entry(),
                "Hardware default mismatch for key {} (#{})",
                k.label(),
                k.matrix_idx
            );
        }
        for (li, def_layer) in snap.defaults_layers.iter().enumerate().skip(1) {
            let populated = def_layer
                .iter()
                .filter(|d| !matches!(d[0], 0 | 255))
                .count();
            assert!(
                populated >= 50,
                "Expected non-empty hardware defaults on layer {}, got {}",
                li,
                populated
            );
        }

        // 1. Ensure immutable Factory Backup created cleanly
        ensure_keyboard_factory_backup(&mut conn, &mut snap).expect("Ensure Mix 87 factory backup");
        assert!(config::keyboard_factory_backup_path().exists());

        // 2. Non-destructive write round-trip: toggle lock_win bit in func[6], verify read-back, then restore exact original bytes!
        let prof = snap.active_profile;
        let orig_func_vec = conn
            .read_area(CMD_FUNC_GET, 64 * prof as u16, 64)
            .expect("Read orig func");
        let mut orig_func = [0u8; 64];
        orig_func.copy_from_slice(&orig_func_vec[..64]);

        let mut mod_func = orig_func;
        mod_func[6] ^= 0x01; // Toggle WinLock temporarily
        conn.write_area(CMD_FUNC_SET, 64 * prof as u16, &mod_func)
            .expect("Write toggled WinLock");
        let check1 = conn
            .read_area(CMD_FUNC_GET, 64 * prof as u16, 64)
            .expect("Readback modified");
        assert_eq!(
            check1[6] & 0x01,
            mod_func[6] & 0x01,
            "Toggled WinLock did not stick"
        );

        // Always restore exact original 64 bytes
        conn.write_area(CMD_FUNC_SET, 64 * prof as u16, &orig_func)
            .expect("Restore original func");
        let check2 = conn
            .read_area(CMD_FUNC_GET, 64 * prof as u16, 64)
            .expect("Readback restored");
        assert_eq!(
            check2, orig_func_vec,
            "Original func bytes were not restored byte-for-byte!"
        );

        // 3. Test live travel debugMode toggle on -> off cleanly
        set_debug_mode(&mut conn, &mut snap, true).expect("Enable debug mode");
        assert!(snap.debug_mode_active);
        set_debug_mode(&mut conn, &mut snap, false).expect("Disable debug mode");
        assert!(!snap.debug_mode_active);
        let final_func = conn
            .read_area(CMD_FUNC_GET, 64 * prof as u16, 64)
            .expect("Final func read");
        assert_eq!(
            final_func[7] & 0x08,
            0,
            "debugMode bit remained set after cleanup"
        );
        assert_eq!(final_func, orig_func_vec);
    }
}
