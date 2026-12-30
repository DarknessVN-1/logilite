#![allow(non_camel_case_types, non_snake_case, dead_code)]

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;

pub type BOOL = i32;
pub type DWORD = u32;
pub type UINT = u32;
pub type WORD = u16;
pub type LONG = i32;
pub type LPARAM = isize;
pub type WPARAM = usize;
pub type LRESULT = isize;
pub type HANDLE = *mut c_void;
pub type HWND = *mut c_void;
pub type HINSTANCE = *mut c_void;
pub type HMODULE = *mut c_void;
pub type HICON = *mut c_void;
pub type HCURSOR = *mut c_void;
pub type HBRUSH = *mut c_void;
pub type HMENU = *mut c_void;
pub type HBITMAP = *mut c_void;
pub type HDC = *mut c_void;
pub type HKEY = *mut c_void;
pub type HMONITOR = *mut c_void;
pub type MONITORENUMPROC = unsafe extern "system" fn(HMONITOR, HDC, *mut RECT, LPARAM) -> BOOL;
pub type HGDIOBJ = *mut c_void;
pub type HDEVINFO = *mut c_void;
pub type PHIDP_PREPARSED_DATA = *mut c_void;
pub type WNDPROC = unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT;

pub const INVALID_HANDLE_VALUE: HANDLE = -1isize as HANDLE;

pub const GENERIC_READ: DWORD = 0x8000_0000;
pub const GENERIC_WRITE: DWORD = 0x4000_0000;
pub const FILE_SHARE_READ: DWORD = 0x0000_0001;
pub const FILE_SHARE_WRITE: DWORD = 0x0000_0002;
pub const OPEN_EXISTING: DWORD = 3;
pub const FILE_FLAG_OVERLAPPED: DWORD = 0x4000_0000;

pub const ERROR_FILE_NOT_FOUND: DWORD = 2;
pub const ERROR_PIPE_BUSY: DWORD = 231;
pub const ERROR_NO_DATA: DWORD = 232;
pub const ERROR_BROKEN_PIPE: DWORD = 109;
pub const ERROR_PIPE_CONNECTED: DWORD = 535;
pub const ERROR_FILE_EXISTS: DWORD = 80;
pub const ERROR_ALREADY_EXISTS: DWORD = 183;
pub const ERROR_IO_PENDING: DWORD = 997;

pub const PIPE_ACCESS_DUPLEX: DWORD = 0x0000_0003;
pub const PIPE_TYPE_BYTE: DWORD = 0x0000_0000;
pub const PIPE_READMODE_BYTE: DWORD = 0x0000_0000;
pub const PIPE_WAIT: DWORD = 0x0000_0000;
pub const PIPE_REJECT_REMOTE_CLIENTS: DWORD = 0x0000_0008;
pub const PIPE_UNLIMITED_INSTANCES: DWORD = 255;

pub const MOVEFILE_REPLACE_EXISTING: DWORD = 0x0000_0001;
pub const MOVEFILE_WRITE_THROUGH: DWORD = 0x0000_0008;
pub const REG_OPTION_NON_VOLATILE: DWORD = 0;
pub const WAIT_OBJECT_0: DWORD = 0;
pub const WAIT_TIMEOUT: DWORD = 258;

pub const DIGCF_PRESENT: DWORD = 0x0000_0002;
pub const DIGCF_DEVICEINTERFACE: DWORD = 0x0000_0010;

pub const WM_NULL: UINT = 0x0000;
pub const WM_DESTROY: UINT = 0x0002;
pub const WM_CLOSE: UINT = 0x0010;
pub const WM_COMMAND: UINT = 0x0111;
pub const WM_TIMER: UINT = 0x0113;
pub const WM_LBUTTONUP: UINT = 0x0202;
pub const WM_LBUTTONDBLCLK: UINT = 0x0203;
pub const WM_RBUTTONUP: UINT = 0x0205;
pub const WM_POWERBROADCAST: UINT = 0x0218;
pub const WM_DEVICECHANGE: UINT = 0x0219;
pub const WM_SETTINGCHANGE: UINT = 0x001A;
pub const WM_DISPLAYCHANGE: UINT = 0x007E;
pub const SM_CXSMICON: i32 = 49;
pub const ENUM_CURRENT_SETTINGS: DWORD = 0xFFFF_FFFF;
pub const TH32CS_SNAPPROCESS: DWORD = 0x0000_0002;
const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;
pub const WM_CONTEXTMENU: UINT = 0x007B;
pub const WM_APP: UINT = 0x8000;
pub const WM_USER: UINT = 0x0400;

pub const SW_SHOW: i32 = 5;
pub const SW_RESTORE: i32 = 9;

pub const DBT_DEVNODES_CHANGED: usize = 0x0007;
pub const DBT_DEVICEARRIVAL: usize = 0x8000;
pub const DBT_DEVICEREMOVECOMPLETE: usize = 0x8004;
pub const PBT_APMRESUMESUSPEND: usize = 0x0007;
pub const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;

pub const NIM_ADD: DWORD = 0x0000_0000;
pub const NIM_MODIFY: DWORD = 0x0000_0001;
pub const NIM_DELETE: DWORD = 0x0000_0002;

pub const NIF_MESSAGE: UINT = 0x0000_0001;
pub const NIF_ICON: UINT = 0x0000_0002;
pub const NIF_TIP: UINT = 0x0000_0004;
pub const NIF_INFO: UINT = 0x0000_0010;
pub const NIN_BALLOONUSERCLICK: UINT = 0x0405;

pub const MF_STRING: UINT = 0x0000_0000;
pub const MF_GRAYED: UINT = 0x0000_0001;
pub const MF_DISABLED: UINT = 0x0000_0002;
pub const MF_CHECKED: UINT = 0x0000_0008;
pub const MF_POPUP: UINT = 0x0000_0010;
pub const MF_SEPARATOR: UINT = 0x0000_0800;

pub const TPM_LEFTALIGN: UINT = 0x0000;
pub const TPM_BOTTOMALIGN: UINT = 0x0020;
pub const TPM_RIGHTBUTTON: UINT = 0x0002;
pub const TPM_RETURNCMD: UINT = 0x0100;
pub const TPM_NONOTIFY: UINT = 0x0080;

pub const GWLP_USERDATA: i32 = -21;

pub const BI_RGB: DWORD = 0;
pub const DIB_RGB_COLORS: UINT = 0;

pub const HKEY_CURRENT_USER: HKEY = 0x8000_0001usize as HKEY;
pub const KEY_READ: DWORD = 0x0002_0019;
pub const KEY_WRITE: DWORD = 0x0002_0006;
pub const REG_SZ: DWORD = 1;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GUID {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

#[repr(C)]
pub struct SP_DEVICE_INTERFACE_DATA {
    pub cb_size: DWORD,
    pub interface_class_guid: GUID,
    pub flags: DWORD,
    pub reserved: usize,
}

#[repr(C)]
#[derive(Default)]
pub struct HIDD_ATTRIBUTES {
    pub size: DWORD,
    pub vendor_id: u16,
    pub product_id: u16,
    pub version_number: u16,
}

#[repr(C)]
#[derive(Default)]
pub struct HIDP_CAPS {
    pub usage: u16,
    pub usage_page: u16,
    pub input_report_byte_length: u16,
    pub output_report_byte_length: u16,
    pub feature_report_byte_length: u16,
    pub reserved: [u16; 17],
    pub number_link_collection_nodes: u16,
    pub number_input_button_caps: u16,
    pub number_input_value_caps: u16,
    pub number_input_data_indices: u16,
    pub number_output_button_caps: u16,
    pub number_output_value_caps: u16,
    pub number_output_data_indices: u16,
    pub number_feature_button_caps: u16,
    pub number_feature_value_caps: u16,
    pub number_feature_data_indices: u16,
}

#[repr(C)]
pub struct OVERLAPPED {
    pub internal: usize,
    pub internal_high: usize,
    pub offset: DWORD,
    pub offset_high: DWORD,
    pub h_event: HANDLE,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct POINT {
    pub x: LONG,
    pub y: LONG,
}

#[repr(C)]
pub struct MSG {
    pub hwnd: HWND,
    pub message: UINT,
    pub w_param: WPARAM,
    pub l_param: LPARAM,
    pub time: DWORD,
    pub pt: POINT,
}

#[repr(C)]
pub struct WNDCLASSEXW {
    pub cb_size: UINT,
    pub style: UINT,
    pub lpfn_wnd_proc: Option<WNDPROC>,
    pub cb_cls_extra: i32,
    pub cb_wnd_extra: i32,
    pub h_instance: HINSTANCE,
    pub h_icon: HICON,
    pub h_cursor: HCURSOR,
    pub h_br_background: HBRUSH,
    pub lpsz_menu_name: *const u16,
    pub lpsz_class_name: *const u16,
    pub h_icon_sm: HICON,
}

#[repr(C)]
pub struct NOTIFYICONDATAW {
    pub cb_size: DWORD,
    pub hwnd: HWND,
    pub u_id: UINT,
    pub u_flags: UINT,
    pub u_callback_message: UINT,
    pub h_icon: HICON,
    pub sz_tip: [u16; 128],
    pub dw_state: DWORD,
    pub dw_state_mask: DWORD,
    pub sz_info: [u16; 256],
    pub u_timeout_or_version: UINT,
    pub sz_info_title: [u16; 64],
    pub dw_info_flags: DWORD,
    pub guid_item: GUID,
    pub h_balloon_icon: HICON,
}

#[repr(C)]
pub struct BITMAPINFOHEADER {
    pub bi_size: DWORD,
    pub bi_width: LONG,
    pub bi_height: LONG,
    pub bi_planes: WORD,
    pub bi_bit_count: WORD,
    pub bi_compression: DWORD,
    pub bi_size_image: DWORD,
    pub bi_x_pels_per_meter: LONG,
    pub bi_y_pels_per_meter: LONG,
    pub bi_clr_used: DWORD,
    pub bi_clr_important: DWORD,
}

#[repr(C)]
pub struct RGBQUAD {
    pub rgb_blue: u8,
    pub rgb_green: u8,
    pub rgb_red: u8,
    pub rgb_reserved: u8,
}

#[repr(C)]
pub struct BITMAPINFO {
    pub bmi_header: BITMAPINFOHEADER,
    pub bmi_colors: [RGBQUAD; 1],
}

#[repr(C)]
pub struct ICONINFO {
    pub f_icon: BOOL,
    pub x_hotspot: DWORD,
    pub y_hotspot: DWORD,
    pub hbm_mask: HBITMAP,
    pub hbm_color: HBITMAP,
}

#[repr(C)]
#[derive(Default)]
pub struct PROCESS_MEMORY_COUNTERS_EX {
    pub cb: DWORD,
    pub page_fault_count: DWORD,
    pub peak_working_set_size: usize,
    pub working_set_size: usize,
    pub quota_peak_paged_pool_usage: usize,
    pub quota_paged_pool_usage: usize,
    pub quota_peak_non_paged_pool_usage: usize,
    pub quota_non_paged_pool_usage: usize,
    pub pagefile_usage: usize,
    pub peak_pagefile_usage: usize,
    pub private_usage: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct RECT {
    pub left: LONG,
    pub top: LONG,
    pub right: LONG,
    pub bottom: LONG,
}

#[repr(C)]
pub struct MONITORINFOEXW {
    pub cb_size: DWORD,
    pub rc_monitor: RECT,
    pub rc_work: RECT,
    pub dw_flags: DWORD,
    pub sz_device: [u16; 32],
}

#[repr(C)]
pub struct DISPLAY_DEVICEW {
    pub cb: DWORD,
    pub device_name: [u16; 32],
    pub device_string: [u16; 128],
    pub state_flags: DWORD,
    pub device_id: [u16; 128],
    pub device_key: [u16; 128],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DEVMODEW {
    pub dm_device_name: [u16; 32],
    pub dm_spec_version: WORD,
    pub dm_driver_version: WORD,
    pub dm_size: WORD,
    pub dm_driver_extra: WORD,
    pub dm_fields: DWORD,
    pub dm_position: POINT,
    pub dm_display_orientation: DWORD,
    pub dm_display_fixed_output: DWORD,
    pub dm_color: i16,
    pub dm_duplex: i16,
    pub dm_y_resolution: i16,
    pub dm_tt_option: i16,
    pub dm_collate: i16,
    pub dm_form_name: [u16; 32],
    pub dm_log_pixels: WORD,
    pub dm_bits_per_pel: DWORD,
    pub dm_pels_width: DWORD,
    pub dm_pels_height: DWORD,
    pub dm_display_flags: DWORD,
    pub dm_display_frequency: DWORD,
    pub dm_icm: [DWORD; 8],
}

#[repr(C)]
pub struct PROCESSENTRY32W {
    pub dw_size: DWORD,
    pub cnt_usage: DWORD,
    pub process_id: DWORD,
    pub default_heap_id: usize,
    pub module_id: DWORD,
    pub cnt_threads: DWORD,
    pub parent_process_id: DWORD,
    pub pri_class_base: LONG,
    pub dw_flags: DWORD,
    pub sz_exe_file: [u16; 260],
}

#[repr(C, packed(1))]
#[derive(Clone, Copy)]
pub struct PHYSICAL_MONITOR {
    pub handle: HANDLE,
    pub description: [u16; 128],
}

#[link(name = "dxva2")]
extern "system" {
    pub fn GetNumberOfPhysicalMonitorsFromHMONITOR(
        h_monitor: HMONITOR,
        pdw_number: *mut DWORD,
    ) -> BOOL;
    pub fn GetPhysicalMonitorsFromHMONITOR(
        h_monitor: HMONITOR,
        dw_array_size: DWORD,
        p_array: *mut PHYSICAL_MONITOR,
    ) -> BOOL;
    pub fn DestroyPhysicalMonitor(h_monitor: HANDLE) -> BOOL;
    pub fn GetVCPFeatureAndVCPFeatureReply(
        h_monitor: HANDLE,
        code: u8,
        code_type: *mut DWORD,
        current: *mut DWORD,
        maximum: *mut DWORD,
    ) -> BOOL;
    pub fn SetVCPFeature(h_monitor: HANDLE, code: u8, value: DWORD) -> BOOL;
}

#[link(name = "hid")]
extern "system" {
    pub fn HidD_GetHidGuid(hid_guid: *mut GUID);
    pub fn HidD_GetAttributes(hid_device_object: HANDLE, attributes: *mut HIDD_ATTRIBUTES) -> u8;
    pub fn HidD_GetPreparsedData(
        hid_device_object: HANDLE,
        preparsed_data: *mut PHIDP_PREPARSED_DATA,
    ) -> u8;
    pub fn HidD_FreePreparsedData(preparsed_data: PHIDP_PREPARSED_DATA) -> u8;
    pub fn HidP_GetCaps(preparsed_data: PHIDP_PREPARSED_DATA, capabilities: *mut HIDP_CAPS)
        -> LONG;
    pub fn HidD_SetNumInputBuffers(hid_device_object: HANDLE, number_buffers: DWORD) -> u8;
    pub fn HidD_GetProductString(
        hid_device_object: HANDLE,
        buffer: *mut c_void,
        buffer_length: DWORD,
    ) -> u8;
}

#[link(name = "setupapi")]
extern "system" {
    pub fn SetupDiGetClassDevsW(
        class_guid: *const GUID,
        enumerator: *const u16,
        hwnd_parent: HWND,
        flags: DWORD,
    ) -> HDEVINFO;
    pub fn SetupDiEnumDeviceInterfaces(
        device_info_set: HDEVINFO,
        device_info_data: *mut c_void,
        interface_class_guid: *const GUID,
        member_index: DWORD,
        device_interface_data: *mut SP_DEVICE_INTERFACE_DATA,
    ) -> BOOL;
    pub fn SetupDiGetDeviceInterfaceDetailW(
        device_info_set: HDEVINFO,
        device_interface_data: *mut SP_DEVICE_INTERFACE_DATA,
        device_interface_detail_data: *mut c_void,
        device_interface_detail_data_size: DWORD,
        required_size: *mut DWORD,
        device_info_data: *mut c_void,
    ) -> BOOL;
    pub fn SetupDiDestroyDeviceInfoList(device_info_set: HDEVINFO) -> BOOL;
}

#[link(name = "kernel32")]
extern "system" {
    pub fn CreateFileW(
        file_name: *const u16,
        desired_access: DWORD,
        share_mode: DWORD,
        security_attributes: *mut c_void,
        creation_disposition: DWORD,
        flags_and_attributes: DWORD,
        template_file: HANDLE,
    ) -> HANDLE;
    pub fn CloseHandle(h_object: HANDLE) -> BOOL;
    pub fn WriteFile(
        h_file: HANDLE,
        lp_buffer: *const c_void,
        n_number_of_bytes_to_write: DWORD,
        lp_number_of_bytes_written: *mut DWORD,
        lp_overlapped: *mut OVERLAPPED,
    ) -> BOOL;
    pub fn ReadFile(
        h_file: HANDLE,
        lp_buffer: *mut c_void,
        n_number_of_bytes_to_read: DWORD,
        lp_number_of_bytes_read: *mut DWORD,
        lp_overlapped: *mut OVERLAPPED,
    ) -> BOOL;
    pub fn CreateNamedPipeW(
        lp_name: *const u16,
        dw_open_mode: DWORD,
        dw_pipe_mode: DWORD,
        n_max_instances: DWORD,
        n_out_buffer_size: DWORD,
        n_in_buffer_size: DWORD,
        n_default_time_out: DWORD,
        lp_security_attributes: *mut c_void,
    ) -> HANDLE;
    pub fn ConnectNamedPipe(h_named_pipe: HANDLE, lp_overlapped: *mut OVERLAPPED) -> BOOL;
    pub fn DisconnectNamedPipe(h_named_pipe: HANDLE) -> BOOL;
    pub fn WaitNamedPipeW(lp_named_pipe_name: *const u16, n_time_out: DWORD) -> BOOL;
    pub fn FlushFileBuffers(h_file: HANDLE) -> BOOL;
    pub fn CreateEventW(
        lp_event_attributes: *mut c_void,
        b_manual_reset: BOOL,
        b_initial_state: BOOL,
        lp_name: *const u16,
    ) -> HANDLE;
    pub fn SetEvent(h_event: HANDLE) -> BOOL;
    pub fn ResetEvent(h_event: HANDLE) -> BOOL;
    pub fn WaitForSingleObject(h_handle: HANDLE, dw_milliseconds: DWORD) -> DWORD;
    pub fn WaitForMultipleObjects(
        n_count: DWORD,
        lp_handles: *const HANDLE,
        b_wait_all: BOOL,
        dw_milliseconds: DWORD,
    ) -> DWORD;
    pub fn GetOverlappedResult(
        h_file: HANDLE,
        lp_overlapped: *mut OVERLAPPED,
        lp_number_of_bytes_transferred: *mut DWORD,
        b_wait: BOOL,
    ) -> BOOL;
    pub fn CancelIo(h_file: HANDLE) -> BOOL;
    pub fn CancelIoEx(h_file: HANDLE, lp_overlapped: *mut OVERLAPPED) -> BOOL;
    pub fn GetCurrentProcess() -> HANDLE;
    pub fn K32GetProcessMemoryInfo(
        process: HANDLE,
        ppsmem_counters: *mut PROCESS_MEMORY_COUNTERS_EX,
        cb: DWORD,
    ) -> BOOL;
    pub fn SetProcessWorkingSetSize(
        h_process: HANDLE,
        dw_minimum_working_set_size: usize,
        dw_maximum_working_set_size: usize,
    ) -> BOOL;
    pub fn CreateMutexW(
        lp_mutex_attributes: *mut c_void,
        b_initial_owner: BOOL,
        lp_name: *const u16,
    ) -> HANDLE;
    pub fn CreateToolhelp32Snapshot(dw_flags: DWORD, process_id: DWORD) -> HANDLE;
    pub fn Process32FirstW(h_snapshot: HANDLE, entry: *mut PROCESSENTRY32W) -> BOOL;
    pub fn Process32NextW(h_snapshot: HANDLE, entry: *mut PROCESSENTRY32W) -> BOOL;
    pub fn GetLastError() -> DWORD;
    pub fn GetModuleHandleW(lp_module_name: *const u16) -> HMODULE;
    pub fn GetModuleFileNameW(h_module: HMODULE, lp_filename: *mut u16, n_size: DWORD) -> DWORD;
    pub fn MoveFileExW(
        lp_existing_file_name: *const u16,
        lp_new_file_name: *const u16,
        dw_flags: DWORD,
    ) -> BOOL;
}

#[link(name = "user32")]
extern "system" {
    pub fn RegisterClassExW(lpwcx: *const WNDCLASSEXW) -> WORD;
    pub fn CreateWindowExW(
        dw_ex_style: DWORD,
        lp_class_name: *const u16,
        lp_window_name: *const u16,
        dw_style: DWORD,
        x: i32,
        y: i32,
        n_width: i32,
        n_height: i32,
        hwnd_parent: HWND,
        h_menu: HMENU,
        h_instance: HINSTANCE,
        lp_param: *mut c_void,
    ) -> HWND;
    pub fn EnumDisplayMonitors(
        hdc: HDC,
        lprc_clip: *const RECT,
        lpfn_enum: MONITORENUMPROC,
        dw_data: LPARAM,
    ) -> BOOL;
    pub fn GetMonitorInfoW(h_monitor: HMONITOR, lpmi: *mut MONITORINFOEXW) -> BOOL;
    pub fn EnumDisplayDevicesW(
        lp_device: *const u16,
        i_dev_num: DWORD,
        lp_display_device: *mut DISPLAY_DEVICEW,
        dw_flags: DWORD,
    ) -> BOOL;
    pub fn EnumDisplaySettingsW(
        lpsz_device_name: *const u16,
        i_mode_num: DWORD,
        lp_dev_mode: *mut DEVMODEW,
    ) -> BOOL;
    pub fn DestroyWindow(hwnd: HWND) -> BOOL;
    pub fn DefWindowProcW(hwnd: HWND, msg: UINT, w_param: WPARAM, l_param: LPARAM) -> LRESULT;
    pub fn GetMessageW(
        lp_msg: *mut MSG,
        hwnd: HWND,
        w_msg_filter_min: UINT,
        w_msg_filter_max: UINT,
    ) -> BOOL;
    pub fn TranslateMessage(lp_msg: *const MSG) -> BOOL;
    pub fn DispatchMessageW(lp_msg: *const MSG) -> LRESULT;
    pub fn PostMessageW(hwnd: HWND, msg: UINT, w_param: WPARAM, l_param: LPARAM) -> BOOL;
    pub fn PostQuitMessage(n_exit_code: i32);
    pub fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> HWND;
    pub fn IsIconic(hwnd: HWND) -> BOOL;
    pub fn GetDpiForWindow(hwnd: HWND) -> UINT;
    pub fn GetSystemMetricsForDpi(n_index: i32, dpi: UINT) -> i32;
    pub fn SetProcessDpiAwarenessContext(value: isize) -> BOOL;
    pub fn ShowWindow(hwnd: HWND, n_cmd_show: i32) -> BOOL;
    pub fn CreatePopupMenu() -> HMENU;
    pub fn AppendMenuW(
        h_menu: HMENU,
        u_flags: UINT,
        u_id_new_item: usize,
        lp_new_item: *const u16,
    ) -> BOOL;
    pub fn TrackPopupMenu(
        h_menu: HMENU,
        u_flags: UINT,
        x: i32,
        y: i32,
        n_reserved: i32,
        hwnd: HWND,
        prc_rect: *const c_void,
    ) -> BOOL;
    pub fn DestroyMenu(h_menu: HMENU) -> BOOL;
    pub fn GetCursorPos(lp_point: *mut POINT) -> BOOL;
    pub fn SetForegroundWindow(hwnd: HWND) -> BOOL;
    pub fn CreateIconIndirect(piconinfo: *const ICONINFO) -> HICON;
    pub fn DestroyIcon(h_icon: HICON) -> BOOL;
    pub fn GetWindowLongPtrW(hwnd: HWND, n_index: i32) -> isize;
    pub fn SetWindowLongPtrW(hwnd: HWND, n_index: i32, dw_new_long: isize) -> isize;
    pub fn SystemParametersInfoW(
        ui_action: UINT,
        ui_param: UINT,
        pv_param: *mut c_void,
        f_win_ini: UINT,
    ) -> BOOL;
    pub fn RegisterWindowMessageW(lp_string: *const u16) -> UINT;
    pub fn SetTimer(
        hwnd: HWND,
        n_id_event: usize,
        u_elapse: UINT,
        lp_timer_func: *const c_void,
    ) -> usize;
    pub fn KillTimer(hwnd: HWND, u_id_event: usize) -> BOOL;
}

#[link(name = "gdi32")]
extern "system" {
    pub fn CreateDIBSection(
        hdc: HDC,
        pbmi: *const BITMAPINFO,
        usage: UINT,
        ppv_bits: *mut *mut c_void,
        h_section: HANDLE,
        offset: DWORD,
    ) -> HBITMAP;
    pub fn CreateBitmap(
        n_width: i32,
        n_height: i32,
        n_planes: UINT,
        n_bit_count: UINT,
        lp_bits: *const c_void,
    ) -> HBITMAP;
    pub fn CreateDCW(
        driver: *const u16,
        device: *const u16,
        port: *const u16,
        dev_mode: *const DEVMODEW,
    ) -> HDC;
    pub fn DeleteDC(hdc: HDC) -> BOOL;
    pub fn GetDeviceGammaRamp(hdc: HDC, ramp: *mut c_void) -> BOOL;
    pub fn SetDeviceGammaRamp(hdc: HDC, ramp: *const c_void) -> BOOL;
    pub fn DeleteObject(ho: HGDIOBJ) -> BOOL;
}

#[link(name = "shell32")]
extern "system" {
    pub fn Shell_NotifyIconW(dw_message: DWORD, lp_data: *const NOTIFYICONDATAW) -> BOOL;
}

#[link(name = "advapi32")]
extern "system" {
    pub fn RegCreateKeyExW(
        h_key: HKEY,
        lp_sub_key: *const u16,
        reserved: DWORD,
        lp_class: *mut u16,
        dw_options: DWORD,
        sam_desired: DWORD,
        lp_security_attributes: *mut c_void,
        phk_result: *mut HKEY,
        lpdw_disposition: *mut DWORD,
    ) -> LONG;
    pub fn RegOpenKeyExW(
        h_key: HKEY,
        lp_sub_key: *const u16,
        ul_options: DWORD,
        sam_desired: DWORD,
        phk_result: *mut HKEY,
    ) -> LONG;
    pub fn RegQueryValueExW(
        h_key: HKEY,
        lp_value_name: *const u16,
        lp_reserved: *mut DWORD,
        lp_type: *mut DWORD,
        lp_data: *mut u8,
        lpcb_data: *mut DWORD,
    ) -> LONG;
    pub fn RegSetValueExW(
        h_key: HKEY,
        lp_value_name: *const u16,
        reserved: DWORD,
        dw_type: DWORD,
        lp_data: *const u8,
        cb_data: DWORD,
    ) -> LONG;
    pub fn RegDeleteValueW(h_key: HKEY, lp_value_name: *const u16) -> LONG;
    pub fn RegCloseKey(h_key: HKEY) -> LONG;
}

/// Owned Win32 `HANDLE` closed automatically on drop.
pub struct OwnedHandle(pub HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

unsafe impl Send for OwnedHandle {}

pub fn enable_per_monitor_dpi() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn path_to_wide_null(path: &std::path::Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn current_exe_path() -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let len =
        unsafe { GetModuleFileNameW(std::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32) };
    if len == 0 || len as usize >= buf.len() {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

/// Spawns another instance of `logilite.exe` (for `--ui` or `--minimized` daemon) without a console window.
pub fn spawn_self_with_args(args: &[&str]) -> Result<u32, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Không tìm thấy exe hiện tại: {}", e))?;
    let child = std::process::Command::new(exe)
        .args(args)
        .spawn()
        .map_err(|e| format!("Không khởi chạy được tiến trình con: {}", e))?;
    Ok(child.id())
}

/// Returns `(private_usage_bytes, working_set_bytes)` of the current process.
pub fn current_process_memory_bytes() -> (u64, u64) {
    let mut pmc = PROCESS_MEMORY_COUNTERS_EX {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as DWORD,
        ..Default::default()
    };
    let ok = unsafe {
        K32GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut pmc,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as DWORD,
        )
    };
    if ok != 0 {
        (pmc.private_usage as u64, pmc.working_set_size as u64)
    } else {
        (0, 0)
    }
}

/// Focuses an existing top-level window by exact title. Returns `true` if found.
pub fn focus_window_by_title(title: &str) -> bool {
    let wide = to_wide_null(title);
    let hwnd = unsafe { FindWindowW(std::ptr::null(), wide.as_ptr()) };
    if hwnd.is_null() {
        return false;
    }
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        } else {
            ShowWindow(hwnd, SW_SHOW);
        }
        SetForegroundWindow(hwnd);
    }
    true
}

/// Descriptor returned by `enumerate_hid_devices`.
#[derive(Debug, Clone)]
pub struct HidDeviceNode {
    pub path: String,
    pub path_w: Vec<u16>,
    pub vid: u16,
    pub pid: u16,
    pub version: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub input_len: usize,
    pub output_len: usize,
    pub feature_len: usize,
    pub product: String,
}

/// Enumerates present Win32 HID interfaces matching `target_vid` (and optional `pid_filter`).
pub fn enumerate_hid_devices(target_vid: u16, pid_filter: Option<u16>) -> Vec<HidDeviceNode> {
    let mut results = Vec::new();
    let mut hid_guid = GUID::default();
    unsafe {
        HidD_GetHidGuid(&mut hid_guid);
    }

    let dev_info = unsafe {
        SetupDiGetClassDevsW(
            &hid_guid,
            std::ptr::null(),
            std::ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    };
    if dev_info == INVALID_HANDLE_VALUE || dev_info.is_null() {
        return results;
    }
    struct DevInfoGuard(HDEVINFO);
    impl Drop for DevInfoGuard {
        fn drop(&mut self) {
            unsafe {
                SetupDiDestroyDeviceInfoList(self.0);
            }
        }
    }
    let _guard = DevInfoGuard(dev_info);

    let mut vid_tag_buf = [0u8; 8];
    let vid_tag = {
        use std::io::Write;
        let _ = write!(&mut vid_tag_buf[..], "vid_{:04x}", target_vid);
        std::str::from_utf8(&vid_tag_buf).unwrap_or("")
    };

    let mut index: DWORD = 0;
    loop {
        let mut if_data = SP_DEVICE_INTERFACE_DATA {
            cb_size: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as DWORD,
            interface_class_guid: GUID::default(),
            flags: 0,
            reserved: 0,
        };
        let ok = unsafe {
            SetupDiEnumDeviceInterfaces(
                dev_info,
                std::ptr::null_mut(),
                &hid_guid,
                index,
                &mut if_data,
            )
        };
        index += 1;
        if ok == 0 {
            break;
        }

        let mut required_size: DWORD = 0;
        unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &mut if_data,
                std::ptr::null_mut(),
                0,
                &mut required_size,
                std::ptr::null_mut(),
            );
        }
        if required_size <= 4 || required_size > 4096 {
            continue;
        }

        let mut detail_buf = vec![0u8; required_size as usize];
        let cb_detail: DWORD = if std::mem::size_of::<usize>() == 8 {
            8
        } else {
            6
        };
        detail_buf[..4].copy_from_slice(&cb_detail.to_le_bytes());

        let ok2 = unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &mut if_data,
                detail_buf.as_mut_ptr() as *mut c_void,
                required_size,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if ok2 == 0 {
            continue;
        }

        let mut wide: Vec<u16> = detail_buf[4..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&w| w != 0)
            .collect();
        let path_str = String::from_utf16_lossy(&wide);
        let lower = path_str.to_ascii_lowercase();
        if !lower.contains(vid_tag) {
            continue;
        }
        wide.push(0);

        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null_mut(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            continue;
        }
        let _h_guard = OwnedHandle(handle);

        let mut attrs = HIDD_ATTRIBUTES {
            size: std::mem::size_of::<HIDD_ATTRIBUTES>() as DWORD,
            ..Default::default()
        };
        if unsafe { HidD_GetAttributes(handle, &mut attrs) } == 0 {
            continue;
        }
        if attrs.vendor_id != target_vid {
            continue;
        }
        if let Some(pid) = pid_filter {
            if attrs.product_id != pid {
                continue;
            }
        }

        let mut preparsed: PHIDP_PREPARSED_DATA = std::ptr::null_mut();
        if unsafe { HidD_GetPreparsedData(handle, &mut preparsed) } == 0 || preparsed.is_null() {
            continue;
        }
        let mut caps = HIDP_CAPS::default();
        let status = unsafe { HidP_GetCaps(preparsed, &mut caps) };
        unsafe {
            HidD_FreePreparsedData(preparsed);
        }
        if status < 0 {
            continue;
        }

        let mut prod_buf = [0u16; 128];
        let product =
            if unsafe { HidD_GetProductString(handle, prod_buf.as_mut_ptr() as *mut c_void, 256) }
                != 0
            {
                let len = prod_buf.iter().position(|&c| c == 0).unwrap_or(0);
                String::from_utf16_lossy(&prod_buf[..len])
            } else {
                String::new()
            };

        results.push(HidDeviceNode {
            path: path_str,
            path_w: wide,
            vid: attrs.vendor_id,
            pid: attrs.product_id,
            version: attrs.version_number,
            usage_page: caps.usage_page,
            usage: caps.usage,
            input_len: caps.input_report_byte_length as usize,
            output_len: caps.output_report_byte_length as usize,
            feature_len: caps.feature_report_byte_length as usize,
            product,
        });
    }

    results
}

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE_NAME: &str = "LogiLite";

struct OwnedRegKey(HKEY);

impl Drop for OwnedRegKey {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
}

pub fn is_autostart_enabled() -> bool {
    let subkey = to_wide_null(RUN_SUBKEY);
    let val_name = to_wide_null(RUN_VALUE_NAME);
    let mut hkey: HKEY = std::ptr::null_mut();
    let status =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
    if status != 0 || hkey.is_null() {
        return false;
    }
    let _guard = OwnedRegKey(hkey);
    let mut reg_type: DWORD = 0;
    let mut size: DWORD = 0;
    let q = unsafe {
        RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            std::ptr::null_mut(),
            &mut reg_type,
            std::ptr::null_mut(),
            &mut size,
        )
    };
    q == 0 && reg_type == REG_SZ && size > 2
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let subkey = to_wide_null(RUN_SUBKEY);
    let val_name = to_wide_null(RUN_VALUE_NAME);
    let mut hkey: HKEY = std::ptr::null_mut();
    if enabled {
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                std::ptr::null_mut(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                std::ptr::null_mut(),
                &mut hkey,
                std::ptr::null_mut(),
            )
        };
        if status != 0 || hkey.is_null() {
            return Err(format!("Không mở được Registry Run key (mã {})", status));
        }
        let _guard = OwnedRegKey(hkey);
        let exe = current_exe_path().ok_or("Không xác định được đường dẫn file .exe")?;
        let cmd = format!("\"{}\" --minimized", exe);
        let wide = to_wide_null(&cmd);
        let byte_len = (wide.len() * 2) as DWORD;
        let s = unsafe {
            RegSetValueExW(
                hkey,
                val_name.as_ptr(),
                0,
                REG_SZ,
                wide.as_ptr() as *const u8,
                byte_len,
            )
        };
        if s == 0 {
            Ok(())
        } else {
            Err(format!("Không ghi được Registry Run key (mã {})", s))
        }
    } else {
        let status =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut hkey) };
        if status == 2 {
            return Ok(());
        }
        if status != 0 || hkey.is_null() {
            return Err(format!("Không mở được Registry Run key (mã {})", status));
        }
        let _guard = OwnedRegKey(hkey);
        let s = unsafe { RegDeleteValueW(hkey, val_name.as_ptr()) };
        if s == 0 || s == 2 {
            Ok(())
        } else {
            Err(format!("Không xóa được Registry Run key (mã {})", s))
        }
    }
}

/// Atomically replaces `dst` with `src` on NTFS using `MoveFileExW`.
pub fn atomic_replace_file(src: &std::path::Path, dst: &std::path::Path) -> Result<(), String> {
    let src_w = path_to_wide_null(src);
    let dst_w = path_to_wide_null(dst);
    let ok = unsafe {
        MoveFileExW(
            src_w.as_ptr(),
            dst_w.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok != 0 {
        Ok(())
    } else {
        let code = unsafe { GetLastError() };
        Err(format!("MoveFileExW lỗi (mã {})", code))
    }
}

/// Atomically moves `src` to `dst` without overwriting an existing destination.
pub fn atomic_create_file_no_overwrite(
    src: &std::path::Path,
    dst: &std::path::Path,
) -> Result<bool, String> {
    let src_w = path_to_wide_null(src);
    let dst_w = path_to_wide_null(dst);
    let ok = unsafe { MoveFileExW(src_w.as_ptr(), dst_w.as_ptr(), MOVEFILE_WRITE_THROUGH) };
    if ok != 0 {
        Ok(true)
    } else {
        let code = unsafe { GetLastError() };
        if code == ERROR_ALREADY_EXISTS || code == ERROR_FILE_EXISTS {
            Ok(false)
        } else {
            Err(format!("MoveFileExW lỗi (mã {})", code))
        }
    }
}

pub const SPI_GETWHEELSCROLLLINES: UINT = 0x0068;
pub const SPI_SETWHEELSCROLLLINES: UINT = 0x0069;
pub const SPIF_UPDATEINIFILE: UINT = 0x01;
pub const SPIF_SENDCHANGE: UINT = 0x02;
pub const WHEEL_PAGESCROLL: u32 = u32::MAX;

/// Reads Windows scroll-wheel lines per detent (`u32::MAX` = 1 trang).
pub fn get_windows_scroll_lines() -> u32 {
    let mut lines: UINT = 3;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWHEELSCROLLLINES,
            0,
            &mut lines as *mut UINT as *mut c_void,
            0,
        )
    };
    if ok != 0 {
        lines
    } else {
        3
    }
}

/// Updates Windows scroll-wheel lines per detent immediately across the OS.
pub fn set_windows_scroll_lines(lines: u32) -> Result<(), String> {
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_SETWHEELSCROLLLINES,
            lines,
            std::ptr::null_mut(),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    };
    if ok != 0 {
        Ok(())
    } else {
        Err("Không thể cập nhật tốc độ cuộn trên Windows".into())
    }
}

/// Trims unused working-set pages back to Windows.
pub fn trim_working_set() {
    unsafe {
        let proc = GetCurrentProcess();
        let _ = SetProcessWorkingSetSize(proc, usize::MAX, usize::MAX);
    }
}
