use crate::monitor::control::{DdcBus, ASUS_GAMING_ID, VCP_ASUS_ID};
use crate::monitor::tone::{self, SoftTone};
use crate::win32::{
    DestroyPhysicalMonitor, EnumDisplayDevicesW, EnumDisplayMonitors, EnumDisplaySettingsW,
    GetMonitorInfoW, GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR,
    GetVCPFeatureAndVCPFeatureReply, SetVCPFeature, BOOL, DEVMODEW, DISPLAY_DEVICEW, DWORD,
    ENUM_CURRENT_SETTINGS, HANDLE, HDC, HMONITOR, LPARAM, MONITORINFOEXW, PHYSICAL_MONITOR, RECT,
};
use std::time::Duration;

const ASUS_ID_PREFIX: &str = "MONITOR\\AUS";
const IO_ATTEMPTS: usize = 5;
const IO_RETRY_DELAY: Duration = Duration::from_millis(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    NotFound,
    NotResponding,
    Failed(String),
}

pub struct AsusMonitor {
    handle: HANDLE,
    adapter: String,
    pub device_id: String,
    pub model: String,
    pub refresh_hz: u32,
    pub max_refresh_hz: u32,
}

impl Drop for AsusMonitor {
    fn drop(&mut self) {
        unsafe {
            DestroyPhysicalMonitor(self.handle);
        }
    }
}

fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

fn asus_product_id(device_id: &str) -> Option<String> {
    let upper = device_id.to_ascii_uppercase();
    if !upper.starts_with(ASUS_ID_PREFIX) {
        return None;
    }
    upper.split('\\').nth(1).map(str::to_string)
}

unsafe extern "system" fn collect_monitor(
    monitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let list = &mut *(data as *mut Vec<HMONITOR>);
    list.push(monitor);
    1
}

fn list_monitors() -> Vec<HMONITOR> {
    let mut list: Vec<HMONITOR> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            collect_monitor,
            &mut list as *mut Vec<HMONITOR> as LPARAM,
        );
    }
    list
}

fn adapter_name(monitor: HMONITOR) -> Option<[u16; 32]> {
    let mut info: MONITORINFOEXW = unsafe { std::mem::zeroed() };
    info.cb_size = std::mem::size_of::<MONITORINFOEXW>() as DWORD;
    (unsafe { GetMonitorInfoW(monitor, &mut info) } != 0).then_some(info.sz_device)
}

fn find_asus_product(adapter: &[u16; 32]) -> Option<String> {
    for index in 0.. {
        let mut device: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
        device.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as DWORD;
        if unsafe { EnumDisplayDevicesW(adapter.as_ptr(), index, &mut device, 0) } == 0 {
            return None;
        }
        if let Some(product) = asus_product_id(&from_wide(&device.device_id)) {
            return Some(product);
        }
    }
    None
}

fn display_mode(adapter: &[u16; 32], index: DWORD) -> Option<DEVMODEW> {
    let mut mode: DEVMODEW = unsafe { std::mem::zeroed() };
    mode.dm_size = std::mem::size_of::<DEVMODEW>() as u16;
    (unsafe { EnumDisplaySettingsW(adapter.as_ptr(), index, &mut mode) } != 0).then_some(mode)
}

fn refresh_rates(adapter: &[u16; 32]) -> (u32, u32) {
    let Some(current) = display_mode(adapter, ENUM_CURRENT_SETTINGS) else {
        return (0, 0);
    };
    let best = (0..)
        .map_while(|index| display_mode(adapter, index))
        .filter(|mode| {
            mode.dm_pels_width == current.dm_pels_width
                && mode.dm_pels_height == current.dm_pels_height
        })
        .map(|mode| mode.dm_display_frequency)
        .max()
        .unwrap_or(current.dm_display_frequency);
    (
        current.dm_display_frequency,
        best.max(current.dm_display_frequency),
    )
}

fn physical_monitors(monitor: HMONITOR) -> Vec<PHYSICAL_MONITOR> {
    let mut count: DWORD = 0;
    if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count) } == 0 || count == 0 {
        return Vec::new();
    }
    let empty = PHYSICAL_MONITOR {
        handle: std::ptr::null_mut(),
        description: [0; 128],
    };
    let mut list = vec![empty; count as usize];
    if unsafe { GetPhysicalMonitorsFromHMONITOR(monitor, count, list.as_mut_ptr()) } == 0 {
        return Vec::new();
    }
    list
}

fn model_name(description: &str, product: &str) -> String {
    if description.to_ascii_uppercase().contains("ASUS") {
        description.trim().to_string()
    } else {
        format!("ASUS {}", product.trim_start_matches("AUS"))
    }
}

impl AsusMonitor {
    pub fn adapter_name(&self) -> String {
        self.adapter.clone()
    }

    pub fn open() -> Result<Self, OpenError> {
        let mut outcome = OpenError::NotFound;
        for monitor in list_monitors() {
            let Some(adapter) = adapter_name(monitor) else {
                continue;
            };
            let Some(product) = find_asus_product(&adapter) else {
                continue;
            };
            outcome = OpenError::NotResponding;
            let (refresh_hz, max_refresh_hz) = refresh_rates(&adapter);
            let mut opened: Vec<Self> = physical_monitors(monitor)
                .into_iter()
                .map(|physical| {
                    let description = physical.description;
                    Self {
                        handle: physical.handle,
                        adapter: from_wide(&adapter),
                        device_id: product.clone(),
                        model: model_name(&from_wide(&description), &product),
                        refresh_hz,
                        max_refresh_hz,
                    }
                })
                .collect();
            if let Some(index) = opened
                .iter_mut()
                .position(|m| m.read(VCP_ASUS_ID) == Ok(ASUS_GAMING_ID))
            {
                return Ok(opened.swap_remove(index));
            }
        }
        Err(outcome)
    }
}

impl DdcBus for AsusMonitor {
    fn read(&mut self, code: u8) -> Result<u16, String> {
        for attempt in 0..IO_ATTEMPTS {
            if attempt > 0 {
                std::thread::sleep(IO_RETRY_DELAY);
            }
            let (mut kind, mut current, mut maximum) = (0, 0, 0);
            let ok = unsafe {
                GetVCPFeatureAndVCPFeatureReply(
                    self.handle,
                    code,
                    &mut kind,
                    &mut current,
                    &mut maximum,
                )
            };
            if ok != 0 {
                return Ok(current as u16);
            }
        }
        Err(format!("Màn hình không trả lời mã 0x{:02X}", code))
    }

    fn write(&mut self, code: u8, value: u16) -> Result<(), String> {
        for attempt in 0..IO_ATTEMPTS {
            if attempt > 0 {
                std::thread::sleep(IO_RETRY_DELAY);
            }
            if unsafe { SetVCPFeature(self.handle, code, value.into()) } != 0 {
                return Ok(());
            }
        }
        Err(format!("Không gửi được mã 0x{:02X} tới màn hình", code))
    }

    fn set_tone(&mut self, tone: SoftTone) -> Result<(), String> {
        tone::apply(&self.adapter, tone)
    }

    fn pause(&mut self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_only_asus_device_ids_are_accepted() {
        assert_eq!(
            asus_product_id("MONITOR\\AUS258A\\{4d36e96e}\\0001").as_deref(),
            Some("AUS258A")
        );
        assert_eq!(asus_product_id("MONITOR\\BOE0D5F\\{4d36e96e}\\0001"), None);
        assert_eq!(asus_product_id(""), None);
    }

    #[test]
    fn test_model_name_falls_back_when_windows_uses_a_generic_driver() {
        assert_eq!(model_name("ASUS VG259Q5A", "AUS258A"), "ASUS VG259Q5A");
        assert_eq!(model_name("Generic PnP Monitor", "AUS258A"), "ASUS 258A");
    }

    #[test]
    fn test_ffi_struct_sizes_match_the_windows_abi() {
        assert_eq!(std::mem::size_of::<DEVMODEW>(), 220);
        assert_eq!(std::mem::size_of::<DISPLAY_DEVICEW>(), 840);
        assert_eq!(std::mem::size_of::<MONITORINFOEXW>(), 104);
        assert_eq!(
            std::mem::size_of::<PHYSICAL_MONITOR>(),
            std::mem::size_of::<HANDLE>() + 256
        );
    }
}
