use crate::keyboard::protocol::{
    build_packet, matches_reply, parse_unsolicited_report, KbUnsolicited, MC_CHUNK, MC_PACKET_LEN,
    MC_PID, MC_USAGE, MC_USAGE_PAGE, MC_VID,
};
use crate::win32::{
    self, CancelIo, CloseHandle, CreateEventW, CreateFileW, GetLastError, GetOverlappedResult,
    HidD_SetNumInputBuffers, ReadFile, ResetEvent, WaitForMultipleObjects, WaitForSingleObject,
    WriteFile, ERROR_IO_PENDING, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, OPEN_EXISTING, OVERLAPPED,
    WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use std::ffi::c_void;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub enum McWaitOutcome {
    CommandReady,
    Unsolicited(KbUnsolicited),
    CommandAndUnsolicited(KbUnsolicited),
    Timeout,
    IoError(String),
}

pub struct McTransport {
    handle: HANDLE,
    read_event: HANDLE,
    write_event: HANDLE,
    pub path: String,
    pub product: String,
    pub pending_unsolicited: Vec<KbUnsolicited>,
    bg_read_pending: bool,
    bg_buf: Box<[u8; MC_PACKET_LEN]>,
    bg_ov: Box<OVERLAPPED>,
}

unsafe impl Send for McTransport {}

impl Drop for McTransport {
    fn drop(&mut self) {
        if !self.handle.is_null() && self.handle != INVALID_HANDLE_VALUE {
            self.cancel_bg_read();
            unsafe {
                CancelIo(self.handle);
                CloseHandle(self.handle);
            }
        }
        if !self.read_event.is_null() && self.read_event != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.read_event);
            }
        }
        if !self.write_event.is_null() && self.write_event != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.write_event);
            }
        }
    }
}

impl McTransport {
    pub fn is_device_present() -> bool {
        win32::enumerate_hid_devices(MC_VID, Some(MC_PID))
            .iter()
            .any(|d| {
                d.usage_page == MC_USAGE_PAGE
                    && d.usage == MC_USAGE
                    && d.output_len == MC_PACKET_LEN
            })
    }

    pub fn connect() -> Result<Self, String> {
        let candidates = win32::enumerate_hid_devices(MC_VID, Some(MC_PID));
        let node = candidates
            .into_iter()
            .find(|d| {
                d.usage_page == MC_USAGE_PAGE
                    && d.usage == MC_USAGE
                    && d.output_len == MC_PACKET_LEN
            })
            .ok_or_else(|| "Không tìm thấy bàn phím MCHOSE Mix 87-III (3837:300D)".to_string())?;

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
            let err = unsafe { GetLastError() };
            return Err(format!("Không mở được cổng HID bàn phím (mã {})", err));
        }

        let read_event = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
        let write_event = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
        if read_event.is_null() || write_event.is_null() {
            unsafe {
                if !read_event.is_null() {
                    CloseHandle(read_event);
                }
                if !write_event.is_null() {
                    CloseHandle(write_event);
                }
                CloseHandle(handle);
            }
            return Err("Không tạo được Win32 HID event cho bàn phím".into());
        }

        unsafe {
            HidD_SetNumInputBuffers(handle, 64);
        }

        Ok(Self {
            handle,
            read_event,
            write_event,
            path: node.path,
            product: if node.product.is_empty() {
                "MCHOSE Mix 87-III".into()
            } else {
                node.product
            },
            pending_unsolicited: Vec::new(),
            bg_read_pending: false,
            bg_buf: Box::new([0u8; MC_PACKET_LEN]),
            bg_ov: Box::new(OVERLAPPED {
                internal: 0,
                internal_high: 0,
                offset: 0,
                offset_high: 0,
                h_event: std::ptr::null_mut(),
            }),
        })
    }

    fn cancel_bg_read(&mut self) {
        if self.bg_read_pending {
            let mut dummy: u32 = 0;
            let got = unsafe {
                CancelIo(self.handle);
                let g = GetOverlappedResult(self.handle, self.bg_ov.as_mut(), &mut dummy, 1);
                ResetEvent(self.read_event);
                g
            };
            self.bg_read_pending = false;
            if got != 0 && dummy > 0 {
                if let Some(u) = parse_unsolicited_report(self.bg_buf.as_slice()) {
                    self.pending_unsolicited.push(u);
                }
            }
        }
    }

    fn write_report(&mut self, pkt: &[u8; MC_PACKET_LEN], timeout_ms: u32) -> Result<(), String> {
        unsafe {
            ResetEvent(self.write_event);
        }
        let mut ov = OVERLAPPED {
            internal: 0,
            internal_high: 0,
            offset: 0,
            offset_high: 0,
            h_event: self.write_event,
        };
        let mut written: u32 = 0;
        let ok = unsafe {
            WriteFile(
                self.handle,
                pkt.as_ptr() as *const c_void,
                MC_PACKET_LEN as u32,
                &mut written,
                &mut ov,
            )
        };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            if err != ERROR_IO_PENDING {
                return Err(format!("WriteFile HID bàn phím lỗi (mã {})", err));
            }
            let wait = unsafe { WaitForSingleObject(self.write_event, timeout_ms) };
            if wait != WAIT_OBJECT_0 {
                unsafe {
                    CancelIo(self.handle);
                    let mut dummy: u32 = 0;
                    let _ = GetOverlappedResult(self.handle, &mut ov, &mut dummy, 1);
                }
                return Err("Hết thời gian ghi lệnh xuống bàn phím".into());
            }
            if unsafe { GetOverlappedResult(self.handle, &mut ov, &mut written, 0) } == 0 {
                let err2 = unsafe { GetLastError() };
                return Err(format!("GetOverlappedResult write lỗi (mã {})", err2));
            }
        }
        Ok(())
    }

    fn read_report(&mut self, timeout_ms: u32) -> Result<Option<[u8; MC_PACKET_LEN]>, String> {
        unsafe {
            ResetEvent(self.read_event);
        }
        let mut ov = OVERLAPPED {
            internal: 0,
            internal_high: 0,
            offset: 0,
            offset_high: 0,
            h_event: self.read_event,
        };
        let mut buf = [0u8; MC_PACKET_LEN];
        let mut read_len: u32 = 0;
        let ok = unsafe {
            ReadFile(
                self.handle,
                buf.as_mut_ptr() as *mut c_void,
                MC_PACKET_LEN as u32,
                &mut read_len,
                &mut ov,
            )
        };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            if err != ERROR_IO_PENDING {
                return Err(format!("ReadFile HID bàn phím lỗi (mã {})", err));
            }
            let wait = unsafe { WaitForSingleObject(self.read_event, timeout_ms) };
            if wait == WAIT_TIMEOUT {
                let mut late_len: u32 = 0;
                let completed = unsafe {
                    CancelIo(self.handle);
                    GetOverlappedResult(self.handle, &mut ov, &mut late_len, 1)
                };
                if completed != 0 && late_len > 0 {
                    return Ok(Some(buf));
                }
                return Ok(None);
            }
            if wait != WAIT_OBJECT_0 {
                let mut late_len: u32 = 0;
                let completed = unsafe {
                    CancelIo(self.handle);
                    GetOverlappedResult(self.handle, &mut ov, &mut late_len, 1)
                };
                if completed != 0 && late_len > 0 {
                    return Ok(Some(buf));
                }
                return Err("Chờ phản hồi HID bàn phím thất bại".into());
            }
            if unsafe { GetOverlappedResult(self.handle, &mut ov, &mut read_len, 0) } == 0 {
                let err2 = unsafe { GetLastError() };
                return Err(format!("GetOverlappedResult read lỗi (mã {})", err2));
            }
        }
        if read_len == 0 {
            return Ok(None);
        }
        Ok(Some(buf))
    }

    /// Sends one 64-byte framed `glw` request and waits for its matching `0xAA` response (up to 3 attempts).
    pub fn exchange(
        &mut self,
        cmd: u8,
        offset: u16,
        write_payload: Option<&[u8]>,
        read_len: u8,
    ) -> Result<Vec<u8>, String> {
        self.cancel_bg_read();
        let pkt = build_packet(cmd, offset, write_payload, read_len)?;
        let expected_len = pkt[5];

        let mut last_err = String::new();
        for attempt in 0..3 {
            if let Err(e) = self.write_report(&pkt, 600) {
                last_err = e;
                std::thread::sleep(Duration::from_millis(15));
                continue;
            }
            let started = Instant::now();
            while started.elapsed() < Duration::from_millis(900) {
                let rem =
                    (900u64.saturating_sub(started.elapsed().as_millis() as u64)).max(1) as u32;
                match self.read_report(rem) {
                    Ok(Some(rep)) => {
                        if let Some(payload) = matches_reply(&rep, cmd, expected_len, offset) {
                            return Ok(payload.to_vec());
                        }
                        if let Some(u) = parse_unsolicited_report(&rep) {
                            self.pending_unsolicited.push(u);
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        last_err = e;
                        break;
                    }
                }
            }
            if attempt < 2 {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        if last_err.is_empty() {
            Err(format!("Bàn phím không phản hồi lệnh 0x{:02X}", cmd))
        } else {
            Err(last_err)
        }
    }

    pub fn read_area(&mut self, cmd: u8, offset: u16, size: usize) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(size);
        let mut pos = 0usize;
        while pos < size {
            let chunk = (size - pos).min(MC_CHUNK);
            let got = self.exchange(cmd, offset + pos as u16, None, chunk as u8)?;
            if got.len() < chunk {
                return Err(format!(
                    "Bàn phím trả về thiếu dữ liệu cho lệnh 0x{:02X} ({}/{} byte)",
                    cmd,
                    got.len(),
                    chunk
                ));
            }
            out.extend_from_slice(&got[..chunk]);
            pos += chunk;
        }
        Ok(out)
    }

    pub fn aligned_chunk_len(record_size: usize) -> usize {
        if record_size == 0 || record_size > MC_CHUNK {
            MC_CHUNK
        } else {
            (MC_CHUNK / record_size) * record_size
        }
    }

    pub fn write_area_aligned(
        &mut self,
        cmd: u8,
        offset: u16,
        bytes: &[u8],
        record_size: usize,
    ) -> Result<(), String> {
        if bytes.is_empty() {
            return Ok(());
        }
        let chunk = Self::aligned_chunk_len(record_size);
        let mut p = 0usize;
        while p < bytes.len() {
            let mut start = p;
            if bytes.len() - p < chunk && p > 0 && bytes.len().is_multiple_of(record_size.max(1)) {
                start = bytes.len() - chunk;
            }
            let end = (start + chunk).min(bytes.len());
            self.exchange(cmd, offset + start as u16, Some(&bytes[start..end]), 0)?;
            p += chunk;
        }
        Ok(())
    }

    pub fn write_area(&mut self, cmd: u8, offset: u16, bytes: &[u8]) -> Result<(), String> {
        self.write_area_aligned(cmd, offset, bytes, 1)
    }

    pub fn write_area_diff(
        &mut self,
        cmd: u8,
        offset: u16,
        prev: &[u8],
        next: &[u8],
        record_size: usize,
    ) -> Result<usize, String> {
        if prev.len() != next.len() || record_size == 0 || record_size > MC_CHUNK {
            self.write_area_aligned(cmd, offset, next, record_size)?;
            return Ok(next.len().div_ceil(Self::aligned_chunk_len(record_size)));
        }
        let per_pkt = (MC_CHUNK / record_size) * record_size;
        let mut changed_offsets = Vec::new();
        let mut r_off = 0usize;
        while r_off + record_size <= next.len() {
            if prev[r_off..r_off + record_size] != next[r_off..r_off + record_size] {
                changed_offsets.push(r_off);
            }
            r_off += record_size;
        }
        if changed_offsets.is_empty() {
            return Ok(0);
        }

        let mut packets = 0usize;
        let mut i = 0usize;
        while i < changed_offsets.len() {
            let start = changed_offsets[i];
            let mut end = start + record_size;
            while i + 1 < changed_offsets.len()
                && changed_offsets[i + 1] + record_size - start <= per_pkt
            {
                i += 1;
                end = changed_offsets[i] + record_size;
            }
            i += 1;
            self.exchange(cmd, offset + start as u16, Some(&next[start..end]), 0)?;
            packets += 1;
        }
        Ok(packets)
    }

    /// Event-driven wait on BOTH worker wake handle and pending HID input report (0% idle CPU).
    pub fn wait_event_or_report(&mut self, wake_event: HANDLE, timeout_ms: u32) -> McWaitOutcome {
        if !self.bg_read_pending {
            unsafe {
                ResetEvent(self.read_event);
            }
            self.bg_buf.fill(0);
            *self.bg_ov = OVERLAPPED {
                internal: 0,
                internal_high: 0,
                offset: 0,
                offset_high: 0,
                h_event: self.read_event,
            };
            let mut read_len: u32 = 0;
            let ok = unsafe {
                ReadFile(
                    self.handle,
                    self.bg_buf.as_mut_ptr() as *mut c_void,
                    MC_PACKET_LEN as u32,
                    &mut read_len,
                    self.bg_ov.as_mut(),
                )
            };
            if ok != 0 {
                if let Some(u) = parse_unsolicited_report(self.bg_buf.as_slice()) {
                    return McWaitOutcome::Unsolicited(u);
                }
                return McWaitOutcome::Timeout;
            }
            let err = unsafe { GetLastError() };
            if err != ERROR_IO_PENDING {
                return McWaitOutcome::IoError(format!("ReadFile lỗi (mã {})", err));
            }
            self.bg_read_pending = true;
        }

        let handles = [wake_event, self.read_event];
        let wait = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, timeout_ms) };
        if wait == WAIT_OBJECT_0 {
            // Wake command signaled; check if read ALSO completed simultaneously
            let mut transferred: u32 = 0;
            let got = unsafe {
                GetOverlappedResult(self.handle, self.bg_ov.as_mut(), &mut transferred, 0)
            };
            if got != 0 && transferred > 0 {
                self.bg_read_pending = false;
                if let Some(u) = parse_unsolicited_report(self.bg_buf.as_slice()) {
                    return McWaitOutcome::CommandAndUnsolicited(u);
                }
            }
            McWaitOutcome::CommandReady
        } else if wait == WAIT_OBJECT_0 + 1 {
            self.bg_read_pending = false;
            let mut transferred: u32 = 0;
            let got = unsafe {
                GetOverlappedResult(self.handle, self.bg_ov.as_mut(), &mut transferred, 0)
            };
            if got == 0 || transferred == 0 {
                let err = unsafe { GetLastError() };
                return McWaitOutcome::IoError(format!("Ngắt kết nối HID (mã {})", err));
            }
            if let Some(u) = parse_unsolicited_report(self.bg_buf.as_slice()) {
                McWaitOutcome::Unsolicited(u)
            } else {
                McWaitOutcome::Timeout
            }
        } else if wait == WAIT_TIMEOUT {
            McWaitOutcome::Timeout
        } else {
            McWaitOutcome::IoError("WaitForMultipleObjects lỗi".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_aligned_chunk_len_matches_glw_records() {
        assert_eq!(McTransport::aligned_chunk_len(1), 56);
        assert_eq!(McTransport::aligned_chunk_len(3), 54);
        assert_eq!(McTransport::aligned_chunk_len(6), 54);
        assert_eq!(McTransport::aligned_chunk_len(8), 56);
        assert_eq!(McTransport::aligned_chunk_len(24), 48);
        assert_eq!(McTransport::aligned_chunk_len(0), 56);
        assert_eq!(McTransport::aligned_chunk_len(64), 56);
    }
}
