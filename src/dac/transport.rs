use crate::dac::protocol::{DacPort, Report, DAC_PID, DAC_VID, REPORT_ID, REPORT_LEN};
use crate::win32::{
    self, CancelIoEx, CreateEventW, CreateFileW, GetLastError, GetOverlappedResult, OwnedHandle,
    ReadFile, ResetEvent, WaitForSingleObject, WriteFile, BOOL, DWORD, ERROR_IO_PENDING,
    FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, GENERIC_READ, GENERIC_WRITE,
    INVALID_HANDLE_VALUE, OPEN_EXISTING, OVERLAPPED, WAIT_OBJECT_0,
};
use std::ffi::c_void;
use std::time::{Duration, Instant};

const IO_TIMEOUT_MS: u32 = 600;
const REPLY_TIMEOUT: Duration = Duration::from_millis(300);
const REQUEST_ATTEMPTS: usize = 3;

pub enum OpenError {
    NotFound,
    Busy(String),
}

pub struct HidDac {
    handle: OwnedHandle,
    event: OwnedHandle,
}

impl HidDac {
    pub fn open() -> Result<Self, OpenError> {
        let node = win32::enumerate_hid_devices(DAC_VID, Some(DAC_PID))
            .into_iter()
            .find(|d| d.input_len == REPORT_LEN && d.output_len == REPORT_LEN)
            .ok_or(OpenError::NotFound)?;
        let handle = unsafe {
            CreateFileW(
                node.path_w.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null_mut(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            let code = unsafe { GetLastError() };
            return Err(OpenError::Busy(format!("Không mở được DAC (mã {})", code)));
        }
        let handle = OwnedHandle(handle);
        let event = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
        if event.is_null() {
            return Err(OpenError::Busy("Không tạo được sự kiện đọc DAC".into()));
        }
        Ok(Self {
            handle,
            event: OwnedHandle(event),
        })
    }

    fn overlapped(
        &mut self,
        timeout_ms: u32,
        start: impl FnOnce(&mut OVERLAPPED) -> BOOL,
    ) -> Result<Option<DWORD>, String> {
        let mut ov = OVERLAPPED {
            internal: 0,
            internal_high: 0,
            offset: 0,
            offset_high: 0,
            h_event: self.event.0,
        };
        let mut transferred: DWORD = 0;
        unsafe {
            ResetEvent(self.event.0);
            if start(&mut ov) == 0 {
                let code = GetLastError();
                if code != ERROR_IO_PENDING {
                    return Err(format!("Mất kết nối với DAC (mã {})", code));
                }
                if WaitForSingleObject(self.event.0, timeout_ms) != WAIT_OBJECT_0 {
                    CancelIoEx(self.handle.0, &mut ov);
                    let done = GetOverlappedResult(self.handle.0, &mut ov, &mut transferred, 1);
                    return Ok((done != 0 && transferred > 0).then_some(transferred));
                }
            }
            if GetOverlappedResult(self.handle.0, &mut ov, &mut transferred, 1) == 0 {
                return Err(format!("Mất kết nối với DAC (mã {})", GetLastError()));
            }
        }
        Ok((transferred > 0).then_some(transferred))
    }

    fn read(&mut self, timeout_ms: u32) -> Result<Option<Report>, String> {
        let mut buf = [0u8; REPORT_LEN];
        let (handle, target) = (self.handle.0, buf.as_mut_ptr() as *mut c_void);
        let got = self.overlapped(timeout_ms, |ov| unsafe {
            ReadFile(
                handle,
                target,
                REPORT_LEN as DWORD,
                std::ptr::null_mut(),
                ov,
            )
        })?;
        Ok(got.map(|_| buf))
    }
}

impl DacPort for HidDac {
    fn send(&mut self, report: &Report) -> Result<(), String> {
        let (handle, source) = (self.handle.0, report.as_ptr() as *const c_void);
        self.overlapped(IO_TIMEOUT_MS, |ov| unsafe {
            WriteFile(
                handle,
                source,
                REPORT_LEN as DWORD,
                std::ptr::null_mut(),
                ov,
            )
        })?
        .map(|_| ())
        .ok_or_else(|| "DAC không nhận lệnh".to_string())
    }

    fn request(
        &mut self,
        report: &Report,
        accept: &dyn Fn(&Report) -> bool,
    ) -> Result<Report, String> {
        for _ in 0..REQUEST_ATTEMPTS {
            while self.read(0)?.is_some() {}
            self.send(report)?;
            let started = Instant::now();
            while let Some(left) = REPLY_TIMEOUT.checked_sub(started.elapsed()) {
                match self.read(left.as_millis() as u32)? {
                    Some(reply) if reply[0] == REPORT_ID && accept(&reply) => return Ok(reply),
                    _ => {}
                }
            }
        }
        Err("DAC không trả lời. Đóng app WalkPlay nếu đang mở, hoặc rút ra cắm lại.".into())
    }

    fn pause(&mut self, duration: Duration) {
        std::thread::sleep(duration);
    }
}
