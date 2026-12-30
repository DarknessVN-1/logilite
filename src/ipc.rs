#![allow(clippy::not_unsafe_ptr_arg_deref)]

use crate::config::AppConfig;
use crate::dac::worker::{DacCommand, DacSnapshot};
use crate::keyboard::worker::{KbCommand, KeyboardSnapshot};
use crate::monitor::worker::{MonitorCommand, MonitorSnapshot};
use crate::mouse::device::{DeviceSnapshot, HwCommand};
use crate::win32::{
    self, CancelIoEx, CloseHandle, ConnectNamedPipe, CreateEventW, CreateFileW, CreateNamedPipeW,
    DisconnectNamedPipe, GetLastError, GetOverlappedResult, ReadFile, ResetEvent, SetEvent,
    WaitForMultipleObjects, WaitForSingleObject, WaitNamedPipeW, WriteFile, ERROR_BROKEN_PIPE,
    ERROR_IO_PENDING, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, FILE_FLAG_OVERLAPPED, GENERIC_READ,
    GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, OPEN_EXISTING, OVERLAPPED, PIPE_ACCESS_DUPLEX,
    PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES,
    PIPE_WAIT, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::ffi::c_void;
use std::sync::Arc;

pub const PIPE_NAME: &str = r"\\.\pipe\LogiLite_Local_IPC_v1";
const MAX_FRAME_LEN: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum IpcRequest {
    GetFullState,
    FocusUi,
    Mouse(HwCommand),
    Keyboard(KbCommand),
    Monitor(MonitorCommand),
    Dac(DacCommand),
    SaveConfig(AppConfig),
    SetLiveTravel(bool),
    SetAutostart(bool),
    UiHidden,
    QuitDaemon,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum IpcEvent {
    FullState {
        mouse: Box<DeviceSnapshot>,
        keyboard: Box<KeyboardSnapshot>,
        monitor: Box<MonitorSnapshot>,
        dac: Box<DacSnapshot>,
        config: AppConfig,
        daemon_private_bytes: u64,
        daemon_working_set: u64,
    },
    MouseSnapshot(Box<DeviceSnapshot>),
    KeyboardSnapshot(Box<KeyboardSnapshot>),
    MonitorSnapshot(Box<MonitorSnapshot>),
    DacSnapshot(Box<DacSnapshot>),
    MouseBusy(bool),
    KeyboardBusy(bool),
    MonitorBusy(bool),
    DacBusy(bool),
    ConfigUpdated(AppConfig),
    AutostartUpdated(bool),
    LiveTravel {
        key_idx: u8,
        depth_um: u16,
        calib_state: u8,
    },
    StatusToast {
        is_error: bool,
        message: String,
    },
    DaemonMetrics {
        private_bytes: u64,
        working_set: u64,
    },
}

/// Serializes `[len: u32 LE][payload]` framing.
pub fn encode_frame<T: Serialize>(msg: &T) -> Result<Vec<u8>, String> {
    let payload = serde_json::to_vec(msg).map_err(|e| format!("Lỗi encode IPC: {}", e))?;
    if payload.len() > MAX_FRAME_LEN {
        return Err("Gói IPC vượt quá giới hạn".into());
    }
    let mut out = Vec::with_capacity(4 + payload.len());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&payload);
    Ok(out)
}

pub fn decode_frame<T: DeserializeOwned>(payload: &[u8]) -> Result<T, String> {
    serde_json::from_slice(payload).map_err(|e| format!("Lỗi decode IPC: {}", e))
}

#[derive(Clone, Copy)]
pub struct SyncPipeHandle(pub HANDLE);
unsafe impl Send for SyncPipeHandle {}
unsafe impl Sync for SyncPipeHandle {}

/// Writes a full byte buffer onto an overlapped Win32 pipe handle using a caller-owned event.
pub fn overlapped_write_all(handle: HANDLE, write_ev: HANDLE, data: &[u8]) -> Result<(), String> {
    let mut off = 0usize;
    while off < data.len() {
        unsafe {
            ResetEvent(write_ev);
        }
        let mut ov = OVERLAPPED {
            internal: 0,
            internal_high: 0,
            offset: 0,
            offset_high: 0,
            h_event: write_ev,
        };
        let mut written: u32 = 0;
        let ok = unsafe {
            WriteFile(
                handle,
                data[off..].as_ptr() as *const c_void,
                (data.len() - off) as u32,
                &mut written,
                &mut ov,
            )
        };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            if err != ERROR_IO_PENDING {
                return Err(format!("WriteFile pipe lỗi ({})", err));
            }
            let wait = unsafe { WaitForSingleObject(write_ev, 2000) };
            if wait != WAIT_OBJECT_0 {
                unsafe {
                    CancelIoEx(handle, &mut ov);
                    let mut dummy: u32 = 0;
                    let _ = GetOverlappedResult(handle, &mut ov, &mut dummy, 1);
                }
                return Err(if wait == WAIT_TIMEOUT {
                    "Hết thời gian ghi pipe IPC".into()
                } else {
                    format!("Chờ ghi pipe IPC thất bại ({})", wait)
                });
            }
            if unsafe { GetOverlappedResult(handle, &mut ov, &mut written, 0) } == 0 {
                let err2 = unsafe { GetLastError() };
                return Err(format!("Overlapped pipe write lỗi ({})", err2));
            }
        }
        if written == 0 {
            return Err("Pipe đóng khi ghi".into());
        }
        off += written as usize;
    }
    Ok(())
}

/// Reads an exact byte count from an overlapped Win32 pipe handle; can be cancelled cleanly by `stop_ev`.
pub fn overlapped_read_exact(
    handle: HANDLE,
    read_ev: HANDLE,
    stop_ev: Option<HANDLE>,
    buf: &mut [u8],
) -> Result<(), String> {
    let mut off = 0usize;
    while off < buf.len() {
        unsafe {
            ResetEvent(read_ev);
        }
        let mut ov = OVERLAPPED {
            internal: 0,
            internal_high: 0,
            offset: 0,
            offset_high: 0,
            h_event: read_ev,
        };
        let mut got: u32 = 0;
        let ok = unsafe {
            ReadFile(
                handle,
                buf[off..].as_mut_ptr() as *mut c_void,
                (buf.len() - off) as u32,
                &mut got,
                &mut ov,
            )
        };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            if err == ERROR_BROKEN_PIPE {
                return Err("Pipe đã đóng".into());
            }
            if err != ERROR_IO_PENDING {
                return Err(format!("ReadFile pipe lỗi ({})", err));
            }
            if let Some(stop) = stop_ev {
                let handles = [stop, read_ev];
                let w = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, u32::MAX) };
                if w == WAIT_OBJECT_0 {
                    unsafe {
                        CancelIoEx(handle, &mut ov);
                        let mut dummy: u32 = 0;
                        let _ = GetOverlappedResult(handle, &mut ov, &mut dummy, 1);
                    }
                    return Err("Đã hủy đọc pipe".into());
                }
            }
            if unsafe { GetOverlappedResult(handle, &mut ov, &mut got, 1) } == 0 {
                let err2 = unsafe { GetLastError() };
                return Err(format!("Overlapped pipe read lỗi ({})", err2));
            }
        }
        if got == 0 {
            return Err("Pipe EOF".into());
        }
        off += got as usize;
    }
    Ok(())
}

pub fn read_pipe_frame<T: DeserializeOwned>(
    handle: HANDLE,
    read_ev: HANDLE,
    stop_ev: Option<HANDLE>,
) -> Result<T, String> {
    let mut len_buf = [0u8; 4];
    overlapped_read_exact(handle, read_ev, stop_ev, &mut len_buf)?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > MAX_FRAME_LEN {
        return Err(format!("Kích thước khung IPC không hợp lệ: {}", len));
    }
    let mut payload = vec![0u8; len];
    overlapped_read_exact(handle, read_ev, stop_ev, &mut payload)?;
    decode_frame(&payload)
}

pub fn create_overlapped_pipe_server() -> Result<HANDLE, String> {
    let wide = win32::to_wide_null(PIPE_NAME);
    let h = unsafe {
        CreateNamedPipeW(
            wide.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            256 * 1024,
            64 * 1024,
            0,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        Err(format!(
            "Không tạo được Named Pipe server (mã {})",
            unsafe { GetLastError() }
        ))
    } else {
        Ok(h)
    }
}

pub fn accept_pipe_client(
    pipe: HANDLE,
    connect_ev: HANDLE,
    stop_ev: HANDLE,
) -> Result<bool, String> {
    if unsafe { WaitForSingleObject(stop_ev, 0) } == WAIT_OBJECT_0 {
        return Ok(false);
    }
    unsafe {
        ResetEvent(connect_ev);
    }
    let mut ov = OVERLAPPED {
        internal: 0,
        internal_high: 0,
        offset: 0,
        offset_high: 0,
        h_event: connect_ev,
    };
    let ok = unsafe { ConnectNamedPipe(pipe, &mut ov) };
    if ok != 0 {
        return Ok(true);
    }
    let err = unsafe { GetLastError() };
    if err == ERROR_PIPE_CONNECTED {
        return Ok(true);
    }
    if err != ERROR_IO_PENDING {
        return Err(format!("ConnectNamedPipe lỗi (mã {})", err));
    }
    let handles = [stop_ev, connect_ev];
    let w = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, u32::MAX) };
    if w == WAIT_OBJECT_0 {
        unsafe {
            CancelIoEx(pipe, &mut ov);
            let mut dummy: u32 = 0;
            let _ = GetOverlappedResult(pipe, &mut ov, &mut dummy, 1);
        }
        return Ok(false);
    }
    if w == WAIT_OBJECT_0 + 1 {
        let mut dummy: u32 = 0;
        let res = unsafe { GetOverlappedResult(pipe, &mut ov, &mut dummy, 0) };
        if res != 0 {
            return Ok(true);
        }
    }
    Err("ConnectNamedPipe wait failed".into())
}

pub fn disconnect_and_close_pipe(pipe: HANDLE) {
    if !pipe.is_null() && pipe != INVALID_HANDLE_VALUE {
        unsafe {
            CancelIoEx(pipe, std::ptr::null_mut());
            DisconnectNamedPipe(pipe);
            CloseHandle(pipe);
        }
    }
}

/// Connects to Daemon Named Pipe as the `--ui` client (waiting briefly if Daemon is booting).
pub fn connect_pipe_client(timeout_ms: u32) -> Result<HANDLE, String> {
    let wide = win32::to_wide_null(PIPE_NAME);
    let started = std::time::Instant::now();
    loop {
        let h = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                std::ptr::null_mut(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                std::ptr::null_mut(),
            )
        };
        if h != INVALID_HANDLE_VALUE && !h.is_null() {
            return Ok(h);
        }
        let err = unsafe { GetLastError() };
        if started.elapsed().as_millis() as u32 >= timeout_ms {
            return Err(format!(
                "Không kết nối được tới LogiLite Daemon (mã {})",
                err
            ));
        }
        if err == ERROR_PIPE_BUSY {
            unsafe {
                WaitNamedPipeW(wide.as_ptr(), 150);
            }
        } else {
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
    }
}

/// Quick one-shot notification to an already running Daemon (used when user double-clicks `logilite.exe`).
pub fn send_focus_request_if_running() -> bool {
    let mut sent = false;
    if let Ok(h) = connect_pipe_client(250) {
        let wev = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
        if !wev.is_null() {
            if let Ok(bytes) = encode_frame(&IpcRequest::FocusUi) {
                sent = overlapped_write_all(h, wev, &bytes).is_ok();
            }
            unsafe {
                CloseHandle(wev);
            }
        }
        unsafe {
            CloseHandle(h);
        }
    }
    sent
}

/// Thread-safe handle wrapper for `--ui` client to send `IpcRequest`s over its connected pipe.
#[derive(Clone)]
pub struct IpcClient {
    inner: Arc<IpcClientInner>,
}

struct IpcClientInner {
    pipe: HANDLE,
    write_ev: HANDLE,
    write_lock: parking_lot::Mutex<()>,
}

unsafe impl Send for IpcClientInner {}
unsafe impl Sync for IpcClientInner {}

impl Drop for IpcClientInner {
    fn drop(&mut self) {
        if !self.pipe.is_null() && self.pipe != INVALID_HANDLE_VALUE {
            unsafe {
                CancelIoEx(self.pipe, std::ptr::null_mut());
                CloseHandle(self.pipe);
            }
        }
        if !self.write_ev.is_null() && self.write_ev != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.write_ev);
            }
        }
    }
}

impl IpcClient {
    pub fn connect_or_spawn_daemon() -> Result<Self, String> {
        let pipe = match connect_pipe_client(450) {
            Ok(h) => h,
            Err(_) => {
                win32::spawn_self_with_args(&["--minimized"])?;
                connect_pipe_client(4000)?
            }
        };
        let write_ev = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
        if write_ev.is_null() {
            unsafe {
                CloseHandle(pipe);
            }
            return Err("Không tạo được write event cho IPC".into());
        }
        Ok(Self {
            inner: Arc::new(IpcClientInner {
                pipe,
                write_ev,
                write_lock: parking_lot::Mutex::new(()),
            }),
        })
    }

    pub fn raw_pipe(&self) -> HANDLE {
        self.inner.pipe
    }

    pub fn send(&self, req: &IpcRequest) -> Result<(), String> {
        let bytes = encode_frame(req)?;
        let _g = self.inner.write_lock.lock();
        overlapped_write_all(self.inner.pipe, self.inner.write_ev, &bytes)
    }

    pub fn spawn_reader<F, D>(&self, on_event: F, on_disconnect: D) -> std::thread::JoinHandle<()>
    where
        F: Fn(IpcEvent) + Send + 'static,
        D: FnOnce() + Send + 'static,
    {
        let pipe_wrap = SyncPipeHandle(self.inner.pipe);
        let _keep_alive = Arc::clone(&self.inner);
        std::thread::Builder::new()
            .name("logilite-ipc-reader".into())
            .spawn(move || {
                let p = pipe_wrap;
                let rev = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
                if !rev.is_null() {
                    while let Ok(ev) = read_pipe_frame::<IpcEvent>(p.0, rev, None) {
                        on_event(ev);
                    }
                    unsafe {
                        CloseHandle(rev);
                    }
                }
                on_disconnect();
                drop(_keep_alive);
            })
            .expect("spawn ipc reader")
    }
}

pub fn new_manual_event() -> HANDLE {
    unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) }
}

pub fn signal_event(ev: HANDLE) {
    if !ev.is_null() {
        unsafe {
            SetEvent(ev);
        }
    }
}

pub fn close_handle(h: HANDLE) {
    if !h.is_null() && h != INVALID_HANDLE_VALUE {
        unsafe {
            CloseHandle(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ipc_frame_roundtrip() {
        let req = IpcRequest::SetLiveTravel(true);
        let encoded = encode_frame(&req).unwrap();
        let len = u32::from_le_bytes([encoded[0], encoded[1], encoded[2], encoded[3]]) as usize;
        assert_eq!(len + 4, encoded.len());
        let decoded: IpcRequest = decode_frame(&encoded[4..]).unwrap();
        assert!(matches!(decoded, IpcRequest::SetLiveTravel(true)));

        let ev = IpcEvent::LiveTravel {
            key_idx: 26,
            depth_um: 1420,
            calib_state: 1,
        };
        let ev_enc = encode_frame(&ev).unwrap();
        let ev_dec: IpcEvent = decode_frame(&ev_enc[4..]).unwrap();
        assert!(matches!(
            ev_dec,
            IpcEvent::LiveTravel {
                key_idx: 26,
                depth_um: 1420,
                calib_state: 1
            }
        ));
    }
}
