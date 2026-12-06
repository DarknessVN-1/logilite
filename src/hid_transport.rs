use crate::config::Language;
use crate::win32::{
    self, CancelIo, CloseHandle, CreateEventW, CreateFileW, GetLastError, GetOverlappedResult,
    HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid, HidD_GetPreparsedData,
    HidD_SetNumInputBuffers, HidP_GetCaps, ReadFile, ResetEvent, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
    WaitForMultipleObjects, WaitForSingleObject, WriteFile, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
    ERROR_IO_PENDING, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, GENERIC_READ,
    GENERIC_WRITE, GUID, HANDLE, HIDD_ATTRIBUTES, HIDP_CAPS, INVALID_HANDLE_VALUE, OPEN_EXISTING,
    OVERLAPPED, PHIDP_PREPARSED_DATA, SP_DEVICE_INTERFACE_DATA, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use std::ffi::c_void;
use std::fmt;
use std::time::{Duration, Instant};

pub const LOGITECH_VID: u16 = 0x046D;

pub const KNOWN_RECEIVER_PIDS: &[u16] = &[
    0xC550, // Lightspeed / newer receiver
    0xC54E, // Lightspeed receiver
    0xC54D, // Lightspeed 8K/4K Receiver (GPX Superlight 2 / DEX / G309)
    0xC54B, // Lightspeed receiver
    0xC548, // Logi Bolt
    0xC547, // Lightspeed Receiver (GPX Superlight 1 / G502 X)
    0xC545, // Lightspeed receiver
    0xC541, // Lightspeed receiver
    0xC53F, // Lightspeed Receiver (G304 / G305)
    0xC53A, // Powerplay
    0xC539, // Lightspeed Receiver (G Pro Wireless / G903)
    0xC537, 0xC52B, // Unifying
];

#[derive(Debug, Clone)]
pub enum HidppError {
    NoDeviceFound,
    IoError(String),
    Timeout,
    DeviceSleeping,
    ProtocolError(u8),
}

impl HidppError {
    pub fn message(&self, lang: Language) -> String {
        match (self, lang) {
            (HidppError::NoDeviceFound, Language::Vi) => {
                "Không tìm thấy chuột hoặc đầu thu Logitech (VID 046D)".into()
            }
            (HidppError::NoDeviceFound, Language::En) => {
                "No Logitech mouse or receiver found (VID 046D)".into()
            }
            (HidppError::IoError(s), Language::Vi) => format!("Lỗi giao tiếp HID: {}", s),
            (HidppError::IoError(s), Language::En) => format!("HID I/O error: {}", s),
            (HidppError::Timeout, Language::Vi) => "Hết thời gian chờ phản hồi từ chuột".into(),
            (HidppError::Timeout, Language::En) => "Timed out waiting for mouse response".into(),
            (HidppError::DeviceSleeping, Language::Vi) => {
                "Chuột đang ở chế độ ngủ hoặc tắt nguồn".into()
            }
            (HidppError::DeviceSleeping, Language::En) => "Mouse is asleep or powered off".into(),
            (HidppError::ProtocolError(code), _) => {
                let desc = match code {
                    0x01 => "Unknown",
                    0x02 => "InvalidArgument",
                    0x03 => "OutOfRange",
                    0x04 => "HardwareError",
                    0x05 => match lang {
                        Language::Vi => "LogitechInternal (Onboard Mode đang khóa ghi trực tiếp)",
                        Language::En => "LogitechInternal (Locked by Onboard Mode)",
                    },
                    0x06 => "InvalidFeatureIndex",
                    0x07 => "InvalidFunctionId",
                    0x08 => "Busy / DeviceOffline",
                    0x09 => "Unsupported",
                    _ => "Other",
                };
                match lang {
                    Language::Vi => format!("Lỗi HID++ 2.0 (0x{:02X}: {})", code, desc),
                    Language::En => format!("HID++ 2.0 error (0x{:02X}: {})", code, desc),
                }
            }
        }
    }
}

impl fmt::Display for HidppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message(Language::Vi))
    }
}

impl std::error::Error for HidppError {}

#[derive(Debug, Clone)]
pub struct HidCandidate {
    pub path: String,
    pub vid: u16,
    pub pid: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub in_len: u16,
    pub out_len: u16,
    pub is_receiver: bool,
}

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[derive(Debug, Clone)]
pub enum WaitOutcome {
    CommandReady,
    CommandAndReport([u8; 20]),
    Report([u8; 20]),
    Timeout,
    IoError(String),
}

pub struct HidTransport {
    handle: HANDLE,
    read_event: HANDLE,
    write_event: HANDLE,
    pub path: String,
    pub vid: u16,
    pub pid: u16,
    pub is_receiver: bool,
    next_sw_id: u8,
    last_io: Option<Instant>,
}

unsafe impl Send for HidTransport {}

impl Drop for HidTransport {
    fn drop(&mut self) {
        if !self.handle.is_null() && self.handle != INVALID_HANDLE_VALUE {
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

impl HidTransport {
    pub fn enumerate_logitech_long_channels() -> Vec<HidCandidate> {
        let mut results = Vec::new();
        let mut guid = GUID::default();
        unsafe {
            HidD_GetHidGuid(&mut guid);
        }

        let hdev = unsafe {
            SetupDiGetClassDevsW(
                &guid,
                std::ptr::null(),
                std::ptr::null_mut(),
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            )
        };
        if hdev.is_null() || hdev == INVALID_HANDLE_VALUE {
            return results;
        }

        let mut idx = 0u32;
        loop {
            let mut did = SP_DEVICE_INTERFACE_DATA {
                cb_size: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                interface_class_guid: GUID::default(),
                flags: 0,
                reserved: 0,
            };
            let ok = unsafe {
                SetupDiEnumDeviceInterfaces(hdev, std::ptr::null_mut(), &guid, idx, &mut did)
            };
            if ok == 0 {
                break;
            }
            idx += 1;

            let mut req_size = 0u32;
            unsafe {
                SetupDiGetDeviceInterfaceDetailW(
                    hdev,
                    &mut did,
                    std::ptr::null_mut(),
                    0,
                    &mut req_size,
                    std::ptr::null_mut(),
                );
            }
            if req_size < 8 {
                continue;
            }
            let mut buf = vec![0u8; req_size as usize];
            // On 64-bit Windows, SP_DEVICE_INTERFACE_DETAIL_DATA_W.cbSize == 8
            let cb_detail: u32 = if std::mem::size_of::<usize>() == 8 {
                8
            } else {
                6
            };
            buf[0..4].copy_from_slice(&cb_detail.to_le_bytes());

            let detail_ok = unsafe {
                SetupDiGetDeviceInterfaceDetailW(
                    hdev,
                    &mut did,
                    buf.as_mut_ptr() as *mut c_void,
                    req_size,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if detail_ok == 0 {
                continue;
            }

            // DevicePath UTF-16LE starts at byte offset 4
            let path_bytes = &buf[4..];
            let mut u16s = Vec::with_capacity(path_bytes.len() / 2);
            for &[lo, hi] in path_bytes.as_chunks::<2>().0 {
                let v = u16::from_le_bytes([lo, hi]);
                if v == 0 {
                    break;
                }
                u16s.push(v);
            }
            let path = String::from_utf16_lossy(&u16s);
            if !path.to_ascii_lowercase().contains("vid_046d") {
                continue;
            }

            let wide = win32::to_wide_null(&path);
            let h = unsafe {
                CreateFileW(
                    wide.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    std::ptr::null_mut(),
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED,
                    std::ptr::null_mut(),
                )
            };
            if h.is_null() || h == INVALID_HANDLE_VALUE {
                continue;
            }
            let _guard = OwnedHandle(h);

            let mut attrs = HIDD_ATTRIBUTES {
                size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
                ..Default::default()
            };
            if unsafe { HidD_GetAttributes(h, &mut attrs) } == 0 {
                continue;
            }
            if attrs.vendor_id != LOGITECH_VID {
                continue;
            }

            let mut ppd: PHIDP_PREPARSED_DATA = std::ptr::null_mut();
            let mut caps = HIDP_CAPS::default();
            if unsafe { HidD_GetPreparsedData(h, &mut ppd) } != 0 {
                unsafe {
                    HidP_GetCaps(ppd, &mut caps);
                    HidD_FreePreparsedData(ppd);
                }
            } else {
                continue;
            }

            if caps.usage_page >= 0xFF00
                && caps.output_report_byte_length == 20
                && caps.input_report_byte_length == 20
            {
                let is_receiver = KNOWN_RECEIVER_PIDS.contains(&attrs.product_id)
                    || (attrs.product_id & 0xFF00) == 0xC500;
                results.push(HidCandidate {
                    path,
                    vid: attrs.vendor_id,
                    pid: attrs.product_id,
                    usage_page: caps.usage_page,
                    usage: caps.usage,
                    in_len: caps.input_report_byte_length,
                    out_len: caps.output_report_byte_length,
                    is_receiver,
                });
            }
        }

        unsafe {
            SetupDiDestroyDeviceInfoList(hdev);
        }

        // Prefer direct wired mouse connections first, then Lightspeed receivers
        results.sort_by_key(|c| (c.is_receiver, c.pid));
        results
    }

    pub fn open(cand: &HidCandidate) -> Result<Self, HidppError> {
        let wide = win32::to_wide_null(&cand.path);
        let h = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null_mut(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                std::ptr::null_mut(),
            )
        };
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            let err = unsafe { GetLastError() };
            return Err(HidppError::IoError(format!(
                "CreateFileW failed (code {}) for {}",
                err, cand.path
            )));
        }
        unsafe {
            HidD_SetNumInputBuffers(h, 128);
        }
        let read_event = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
        if read_event.is_null() {
            unsafe { CloseHandle(h) };
            return Err(HidppError::IoError("CreateEventW (read) failed".into()));
        }
        let write_event = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
        if write_event.is_null() {
            unsafe {
                CloseHandle(read_event);
                CloseHandle(h);
            }
            return Err(HidppError::IoError("CreateEventW (write) failed".into()));
        }
        Ok(Self {
            handle: h,
            read_event,
            write_event,
            path: cand.path.clone(),
            vid: cand.vid,
            pid: cand.pid,
            is_receiver: cand.is_receiver,
            next_sw_id: 0x08,
            last_io: None,
        })
    }

    fn alloc_sw_id(&mut self) -> u8 {
        let id = self.next_sw_id;
        self.next_sw_id = if self.next_sw_id >= 0x0E {
            0x08
        } else {
            self.next_sw_id + 1
        };
        id
    }

    /// Non-blocking drain of already-queued HID++ input reports so stale packets
    /// never cause request mismatches or timeouts.
    pub fn drain_pending_reports(&self, max_packets: usize) -> Vec<[u8; 20]> {
        let mut drained = Vec::new();
        for _ in 0..max_packets {
            match self.read_overlapped(0) {
                Ok(pkt) => drained.push(pkt),
                Err(_) => break,
            }
        }
        drained
    }

    /// Sleeps with 0% CPU until either `cmd_event` is signaled, an unsolicited HID++
    /// report arrives from the mouse/receiver, or `timeout_ms` expires.
    pub fn wait_event_or_report(&self, cmd_event: HANDLE, timeout_ms: u32) -> WaitOutcome {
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
        let mut buf = [0u8; 20];
        let mut read_n = 0u32;
        let ok = unsafe {
            ReadFile(
                self.handle,
                buf.as_mut_ptr() as *mut c_void,
                buf.len() as u32,
                &mut read_n,
                &mut ov,
            )
        };
        if ok != 0 {
            return if read_n >= 4 {
                WaitOutcome::Report(buf)
            } else {
                WaitOutcome::Timeout
            };
        }
        let err = unsafe { GetLastError() };
        if err != ERROR_IO_PENDING {
            return WaitOutcome::IoError(format!("ReadFile error {}", err));
        }

        let handles = [cmd_event, self.read_event];
        let wait = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, timeout_ms) };
        if wait == WAIT_OBJECT_0 + 1 {
            let res = unsafe { GetOverlappedResult(self.handle, &mut ov, &mut read_n, 1) };
            if res == 0 {
                let err2 = unsafe { GetLastError() };
                return WaitOutcome::IoError(format!("Read Overlapped error {}", err2));
            }
            return if read_n >= 4 {
                WaitOutcome::Report(buf)
            } else {
                WaitOutcome::Timeout
            };
        }

        // Cancel pending read and MUST wait for overlapped completion before `ov`/`buf` drop.
        unsafe {
            CancelIo(self.handle);
        }
        let res = unsafe { GetOverlappedResult(self.handle, &mut ov, &mut read_n, 1) };
        if wait == WAIT_OBJECT_0 {
            if res != 0 && read_n >= 4 {
                WaitOutcome::CommandAndReport(buf)
            } else {
                WaitOutcome::CommandReady
            }
        } else if wait == WAIT_TIMEOUT {
            if res != 0 && read_n >= 4 {
                WaitOutcome::Report(buf)
            } else {
                WaitOutcome::Timeout
            }
        } else {
            WaitOutcome::IoError(format!("WaitForMultipleObjects failed ({})", wait))
        }
    }

    pub fn request(
        &mut self,
        dev_idx: u8,
        feat_idx: u8,
        func_id: u8,
        params: &[u8],
        timeout_ms: u64,
    ) -> Result<[u8; 20], HidppError> {
        let mut ignored = Vec::new();
        self.request_collecting(dev_idx, feat_idx, func_id, params, timeout_ms, &mut ignored)
    }

    pub fn request_collecting(
        &mut self,
        dev_idx: u8,
        feat_idx: u8,
        func_id: u8,
        params: &[u8],
        timeout_ms: u64,
        unsolicited: &mut Vec<[u8; 20]>,
    ) -> Result<[u8; 20], HidppError> {
        // Drain stale queued reports after idle periods so consecutive sector/feature transfers
        // avoid unnecessary ReadFile + CancelIo kernel round-trips.
        if self
            .last_io
            .is_none_or(|t| t.elapsed() > Duration::from_millis(250))
        {
            let drained = self.drain_pending_reports(32);
            for pkt in drained {
                if matches!(pkt[0], 0x10 | 0x11)
                    && ((pkt[3] & 0x0F) == 0 || pkt[2] == 0x40 || pkt[2] == 0x41)
                {
                    unsolicited.push(pkt);
                }
            }
        }

        let sw_id = self.alloc_sw_id();
        let mut pkt = [0u8; 20];
        pkt[0] = 0x11;
        pkt[1] = dev_idx;
        pkt[2] = feat_idx;
        pkt[3] = ((func_id & 0x0F) << 4) | (sw_id & 0x0F);
        let copy_len = params.len().min(16);
        pkt[4..4 + copy_len].copy_from_slice(&params[..copy_len]);

        self.write_overlapped(&pkt, 500)?;
        self.last_io = Some(Instant::now());

        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        loop {
            let rem_ms = deadline
                .saturating_duration_since(Instant::now())
                .as_millis() as u32;
            if rem_ms == 0 {
                break;
            }
            let slice_ms = rem_ms.clamp(1, 250);
            match self.read_overlapped(slice_ms) {
                Ok(rbuf) => {
                    self.last_io = Some(Instant::now());
                    if !matches!(rbuf[0], 0x10 | 0x11) {
                        continue;
                    }
                    let dev_matches =
                        rbuf[1] == dev_idx || (!self.is_receiver && rbuf[1] == (dev_idx ^ 0xFF));
                    if !dev_matches {
                        continue;
                    }
                    // HID++ 2.0 Error frame: [0x11, dev, 0xFF, feat_idx, (func<<4)|sw_id, err_code]
                    if rbuf[2] == 0xFF
                        && rbuf[3] == feat_idx
                        && (rbuf[4] & 0x0F) == sw_id
                        && (rbuf[4] >> 4) == (func_id & 0x0F)
                    {
                        let code = rbuf[5];
                        if code == 0x08 {
                            return Err(HidppError::DeviceSleeping);
                        }
                        return Err(HidppError::ProtocolError(code));
                    }
                    // HID++ 1.0 Receiver Error (often returned when wireless device is asleep/off)
                    if rbuf[2] == 0x8F {
                        if matches!(rbuf[5], 0x08 | 0x09 | 0x0B) {
                            return Err(HidppError::DeviceSleeping);
                        }
                        if rbuf[3] == feat_idx && rbuf[4] == pkt[3] {
                            return Err(HidppError::ProtocolError(rbuf[5]));
                        }
                    }
                    // Normal HID++ 2.0 response matching feature index, function ID, and software ID
                    if rbuf[2] == feat_idx
                        && (rbuf[3] & 0x0F) == sw_id
                        && (rbuf[3] >> 4) == (func_id & 0x0F)
                    {
                        return Ok(rbuf);
                    }
                    // Preserve unsolicited broadcasts (sw_id == 0 or receiver link notifications)
                    if (rbuf[3] & 0x0F) == 0 || rbuf[2] == 0x40 || rbuf[2] == 0x41 {
                        unsolicited.push(rbuf);
                    }
                }
                Err(HidppError::Timeout) => continue,
                Err(e) => return Err(e),
            }
        }
        Err(HidppError::Timeout)
    }

    fn write_overlapped(&self, pkt: &[u8; 20], timeout_ms: u32) -> Result<(), HidppError> {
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
        let mut written = 0u32;
        let ok = unsafe {
            WriteFile(
                self.handle,
                pkt.as_ptr() as *const c_void,
                pkt.len() as u32,
                &mut written,
                &mut ov,
            )
        };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            if err != ERROR_IO_PENDING {
                return Err(HidppError::IoError(format!("WriteFile error {}", err)));
            }
            let wait = unsafe { WaitForSingleObject(self.write_event, timeout_ms) };
            if wait != WAIT_OBJECT_0 {
                unsafe {
                    CancelIo(self.handle);
                    let mut dummy = 0u32;
                    GetOverlappedResult(self.handle, &mut ov, &mut dummy, 1);
                }
                return Err(HidppError::Timeout);
            }
            let res = unsafe { GetOverlappedResult(self.handle, &mut ov, &mut written, 1) };
            if res == 0 {
                let err2 = unsafe { GetLastError() };
                return Err(HidppError::IoError(format!(
                    "Write Overlapped error {}",
                    err2
                )));
            }
        }
        Ok(())
    }

    fn read_overlapped(&self, timeout_ms: u32) -> Result<[u8; 20], HidppError> {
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
        let mut buf = [0u8; 20];
        let mut read_n = 0u32;
        let ok = unsafe {
            ReadFile(
                self.handle,
                buf.as_mut_ptr() as *mut c_void,
                buf.len() as u32,
                &mut read_n,
                &mut ov,
            )
        };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            if err != ERROR_IO_PENDING {
                return Err(HidppError::IoError(format!("ReadFile error {}", err)));
            }
            let wait = unsafe { WaitForSingleObject(self.read_event, timeout_ms) };
            if wait != WAIT_OBJECT_0 {
                unsafe {
                    CancelIo(self.handle);
                }
                let mut late_n = 0u32;
                let res = unsafe { GetOverlappedResult(self.handle, &mut ov, &mut late_n, 1) };
                if res != 0 && late_n >= 4 {
                    return Ok(buf);
                }
                return Err(HidppError::Timeout);
            }
            let res = unsafe { GetOverlappedResult(self.handle, &mut ov, &mut read_n, 1) };
            if res == 0 {
                let err2 = unsafe { GetLastError() };
                return Err(HidppError::IoError(format!(
                    "Read Overlapped error {}",
                    err2
                )));
            }
        }
        if read_n < 4 {
            return Err(HidppError::Timeout);
        }
        Ok(buf)
    }
}
