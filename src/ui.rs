use crate::config::{self, AppConfig};
use crate::device::{BatteryInfo, DeviceSnapshot, HwCommand, SUPPORTED_WRITE_PROFILE_FORMAT};
use crate::profile::{
    dpi_step_at, report_rate_hz, report_rate_latency_label, snap_dpi, ButtonBinding, DpiRange, Lod,
    OnboardProfile, ProfileDirectory, SpecialAction, SurfaceMode, HID_KEY_CHOICES, REPORT_RATES_HZ,
};
use crate::tray::{TrayProfileItem, TrayViewState};
use crate::win32;
use egui::{
    Align, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Layout,
    Margin, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

// =============================================================================
// Obsidian Precision Hardware Studio Palette (Synced with Figma "LogiLite Tokens")
// =============================================================================
const BG_CANVAS: Color32 = Color32::from_rgb(10, 10, 12); // #0A0A0C
const BG_RAIL: Color32 = Color32::from_rgb(17, 17, 20); // #111114
const BG_SURFACE: Color32 = Color32::from_rgb(22, 22, 26); // #16161A
const BG_CONTROL: Color32 = Color32::from_rgb(30, 30, 36); // #1E1E24
const BG_RECESSED: Color32 = Color32::from_rgb(14, 14, 18); // #0E0E12
const BORDER_SUBTLE: Color32 = Color32::from_rgb(36, 36, 43); // #24242B
const BORDER_STRONG: Color32 = Color32::from_rgb(52, 52, 63); // #34343F
const TEXT_PRIMARY: Color32 = Color32::from_rgb(250, 250, 250); // #FAFAFA
const TEXT_SECONDARY: Color32 = Color32::from_rgb(161, 161, 170); // #A1A1AA
const TEXT_MUTED: Color32 = Color32::from_rgb(113, 113, 122); // #71717A
const TEXT_ON_WHITE: Color32 = Color32::from_rgb(10, 10, 12); // #0A0A0C
const ACCENT_WHITE: Color32 = Color32::from_rgb(244, 244, 246); // #F4F4F6
const ACCENT_BLUE: Color32 = Color32::from_rgb(59, 130, 246); // #3B82F6
const ACCENT_BLUE_DIM: Color32 = Color32::from_rgb(23, 37, 66); // #172542
const STATUS_GREEN: Color32 = Color32::from_rgb(34, 197, 94); // #22C55E
const STATUS_GREEN_DIM: Color32 = Color32::from_rgb(17, 41, 27); // #11291B
const STATUS_AMBER: Color32 = Color32::from_rgb(245, 158, 11); // #F59E0B
const STATUS_AMBER_DIM: Color32 = Color32::from_rgb(46, 34, 13); // #2E220D
const STATUS_RED: Color32 = Color32::from_rgb(239, 68, 68); // #EF4444
const STATUS_RED_DIM: Color32 = Color32::from_rgb(50, 18, 22); // #321216

const STAGE_DOTS: [Color32; 5] = [
    Color32::from_rgb(59, 130, 246),  // Blue
    Color32::from_rgb(34, 197, 94),   // Green
    Color32::from_rgb(245, 158, 11),  // Amber
    Color32::from_rgb(168, 85, 247),  // Purple
    Color32::from_rgb(244, 114, 182), // Rose
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    DpiSensor,
    Buttons,
    Scroll,
    DeviceSystem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonActionCategory {
    Mouse,
    DpiProfile,
    Media,
    Keyboard,
}

#[derive(Debug, Clone)]
pub enum UiOutputAction {
    Hw(HwCommand),
    HideToTray,
    QuitApp,
    SyncTray,
}

pub struct AppUiState {
    pub config: AppConfig,
    pub snapshot: DeviceSnapshot,
    pub draft_dir: Option<ProfileDirectory>,
    pub draft_profiles: Vec<OnboardProfile>,
    pub selected_slot: u8,
    pub selected_stage: usize,
    pub selected_button: usize,
    pub action_cat: ButtonActionCategory,
    pub active_tab: ActiveTab,
    pub busy: bool,
    pub autostart_enabled: bool,
    pub win_scroll_lines: u32,
    pub last_battery_sync: Option<Instant>,
    pub toast: Option<(bool, String, Instant)>,
    pub confirm_restore_factory: Option<Instant>,
    pub show_diagnostics: bool,
}

impl Default for AppUiState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppUiState {
    pub fn new() -> Self {
        Self {
            config: config::load_config(),
            snapshot: DeviceSnapshot::default(),
            draft_dir: None,
            draft_profiles: Vec::new(),
            selected_slot: 1,
            selected_stage: 0,
            selected_button: 3, // Default focus M4
            action_cat: ButtonActionCategory::Mouse,
            active_tab: ActiveTab::DpiSensor,
            busy: false,
            autostart_enabled: win32::is_autostart_enabled(),
            win_scroll_lines: win32::get_windows_scroll_lines(),
            last_battery_sync: None,
            toast: None,
            confirm_restore_factory: None,
            show_diagnostics: false,
        }
    }

    pub fn select_slot(&mut self, slot: u8) {
        let s = slot.clamp(1, 5);
        self.selected_slot = s;
        if let Some(p) = self.draft_profiles.iter().find(|p| p.slot == s) {
            self.selected_stage = (p.default_dpi_idx as usize).min(4);
        }
    }

    pub fn apply_snapshot(&mut self, snap: DeviceSnapshot) {
        let had_profiles = !self.draft_profiles.is_empty();
        let prev_hw_slot = self.snapshot.active_profile_slot;
        let dirty = self.has_unsaved_changes();
        if snap.battery.is_some() && !snap.is_sleeping {
            self.last_battery_sync = Some(Instant::now());
        }
        self.snapshot = snap.clone();
        if !had_profiles || !dirty {
            self.draft_dir = snap.directory.clone();
            self.draft_profiles = snap.profiles.clone();
            let hw_slot_changed = had_profiles && snap.active_profile_slot != prev_hw_slot;
            if hw_slot_changed
                || !self
                    .draft_profiles
                    .iter()
                    .any(|p| p.slot == self.selected_slot)
            {
                self.selected_slot = snap.active_profile_slot.clamp(1, 5);
            }
            if let Some(p) = self
                .draft_profiles
                .iter()
                .find(|p| p.slot == self.selected_slot)
            {
                let preferred = if self.selected_slot == snap.active_profile_slot {
                    snap.active_dpi_idx as usize
                } else {
                    p.default_dpi_idx as usize
                };
                self.selected_stage = preferred.min(4);
            }
        }
    }

    pub fn apply_battery_update(
        &mut self,
        battery: Option<BatteryInfo>,
        is_sleeping: bool,
        is_wired: bool,
        connected: bool,
    ) {
        self.snapshot.battery = battery;
        self.snapshot.is_sleeping = is_sleeping;
        self.snapshot.is_wired = is_wired;
        self.snapshot.connected = connected;
        if battery.is_some() && !is_sleeping {
            self.last_battery_sync = Some(Instant::now());
        }
    }

    pub fn set_toast(&mut self, is_error: bool, message: String) {
        self.toast = Some((is_error, message, Instant::now()));
    }

    pub fn has_unsaved_changes(&self) -> bool {
        if self.draft_profiles.is_empty() || self.snapshot.profiles.is_empty() {
            return false;
        }
        if self.draft_dir != self.snapshot.directory {
            return true;
        }
        self.draft_profiles != self.snapshot.profiles
    }

    pub fn build_tray_state(&self) -> TrayViewState {
        let mut items = Vec::new();
        let dir_enabled = self
            .snapshot
            .directory
            .as_ref()
            .map(|d| d.enabled)
            .unwrap_or([true, false, false, false, false]);

        for p in &self.snapshot.profiles {
            let idx = (p.slot as usize).saturating_sub(1).min(4);
            items.push(TrayProfileItem {
                slot: p.slot,
                name: self.config.profile_names[idx].clone(),
                enabled: dir_enabled[idx],
                dpi: p.active_default_dpi(),
                rate_hz: report_rate_hz(p.wireless_rate_idx),
            });
        }

        let active_prof = self
            .snapshot
            .profiles
            .iter()
            .find(|p| p.slot == self.snapshot.active_profile_slot);

        let active_dpi = active_prof
            .map(|p| {
                let st_i = (self.snapshot.active_dpi_idx as usize).min(4);
                if p.stages[st_i].enabled {
                    p.stages[st_i].dpi_x
                } else {
                    p.active_default_dpi()
                }
            })
            .unwrap_or(800);

        let active_rate_idx = active_prof
            .map(|p| {
                if self.snapshot.is_wired {
                    p.wired_rate_idx
                } else {
                    p.wireless_rate_idx
                }
            })
            .unwrap_or(self.snapshot.live_report_rate_idx);

        let supported_rate_mask = if self.snapshot.is_wired {
            self.snapshot.supported_wired_rate_mask
        } else {
            self.snapshot.supported_wireless_rate_mask
        };

        TrayViewState {
            model_name: if self.snapshot.connected || !self.snapshot.raw_name.is_empty() {
                self.snapshot.display_name.clone()
            } else {
                "LogiLite".into()
            },
            connected: self.snapshot.connected,
            is_sleeping: self.snapshot.is_sleeping,
            battery_pct: self.snapshot.battery.map(|b| b.percent),
            charging: self
                .snapshot
                .battery
                .map(|b| b.charging.is_charging())
                .unwrap_or(false),
            charging_label: self
                .snapshot
                .battery
                .map(|b| b.charging.label_vi().to_string())
                .unwrap_or_else(|| "Chưa rõ".into()),
            active_slot: self.snapshot.active_profile_slot,
            active_dpi,
            active_rate_idx,
            supported_rate_mask,
            surface_mode: self.snapshot.surface_mode,
            profiles: items,
        }
    }

    pub fn render(&mut self, ctx: &egui::Context) -> Vec<UiOutputAction> {
        let mut actions = Vec::new();

        if let Some((_, _, at)) = &self.toast {
            let ttl = Duration::from_secs(6);
            let elapsed = at.elapsed();
            if elapsed >= ttl {
                self.toast = None;
            } else {
                ctx.request_repaint_after(ttl - elapsed);
            }
        }

        if let Some(at) = self.confirm_restore_factory {
            let ttl = Duration::from_secs(5);
            let elapsed = at.elapsed();
            if elapsed >= ttl {
                self.confirm_restore_factory = None;
            } else {
                ctx.request_repaint_after(ttl - elapsed);
            }
        }

        let is_dirty = self.has_unsaved_changes();

        // Left Navigation Rail (224px)
        egui::SidePanel::left("obsidian_nav_rail")
            .exact_width(224.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(BG_RAIL)
                    .inner_margin(Margin::symmetric(14, 16))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                self.render_nav_rail(ui, is_dirty, &mut actions);
            });

        // Bottom subtle status bar (34px)
        egui::TopBottomPanel::bottom("obsidian_footer")
            .frame(
                Frame::new()
                    .fill(BG_CANVAS)
                    .inner_margin(Margin::symmetric(20, 7))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                self.render_footer(ui, is_dirty, &mut actions);
            });

        // Top Bar (56px)
        egui::TopBottomPanel::top("obsidian_top_bar")
            .frame(
                Frame::new()
                    .fill(BG_CANVAS)
                    .inner_margin(Margin::symmetric(24, 11))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                self.render_top_bar(ui, is_dirty, &mut actions);
            });

        // Main Workspace Canvas
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(BG_CANVAS)
                    .inner_margin(Margin::symmetric(24, 20)),
            )
            .show(ctx, |ui| {
                self.render_main_view(ui, &mut actions);
            });

        actions
    }

    // =========================================================================
    // LEFT NAVIGATION RAIL (Brand, Battery Telemetry, 4 Views, 5 Onboard Slots)
    // =========================================================================
    fn render_nav_rail(
        &mut self,
        ui: &mut egui::Ui,
        is_dirty: bool,
        actions: &mut Vec<UiOutputAction>,
    ) {
        // Brand & Mouse Model
        ui.horizontal(|ui| {
            let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
            ui.painter().circle_filled(dot_r.center(), 4.0, ACCENT_BLUE);
            ui.label(sb_text("LOGILITE", 14.0, TEXT_PRIMARY));
        });
        let short_model = if self.snapshot.raw_name.trim().is_empty() {
            "Chưa kết nối thiết bị".to_string()
        } else if self.snapshot.display_name.contains("SUPERLIGHT 2 DEX") {
            "PRO X SUPERLIGHT 2 DEX".to_string()
        } else if self.snapshot.display_name.contains("SUPERLIGHT 2") {
            "PRO X SUPERLIGHT 2".to_string()
        } else {
            self.snapshot.raw_name.trim().to_string()
        };
        ui.label(RichText::new(short_model).size(11.0).color(TEXT_MUTED));
        ui.add_space(12.0);

        // Battery Telemetry Card (clickable for instant battery sync)
        let bat_card = Frame::new()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (st_dot, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                    let dot_col = if !self.snapshot.connected {
                        STATUS_RED
                    } else if self.snapshot.is_sleeping {
                        STATUS_AMBER
                    } else if self
                        .snapshot
                        .battery
                        .is_some_and(|b| b.charging.is_charging())
                    {
                        ACCENT_BLUE
                    } else {
                        STATUS_GREEN
                    };
                    ui.painter().circle_filled(st_dot.center(), 3.0, dot_col);

                    let conn_lbl = if !self.snapshot.connected {
                        "OFFLINE"
                    } else if self.snapshot.is_wired {
                        "USB-C"
                    } else if self.snapshot.is_sleeping {
                        "ĐANG NGỦ"
                    } else {
                        "LIGHTSPEED"
                    };
                    ui.label(sb_text(conn_lbl, 11.0, TEXT_SECONDARY));

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (pct_str, pct_col) = match self.snapshot.battery {
                            Some(b) if b.charging.is_charging() => {
                                (format!("{}% Sạc", b.percent), ACCENT_BLUE)
                            }
                            Some(b) if b.percent >= 50 => {
                                (format!("{}%", b.percent), STATUS_GREEN)
                            }
                            Some(b) if b.percent >= 20 => {
                                (format!("{}%", b.percent), STATUS_AMBER)
                            }
                            Some(b) => (format!("{}%", b.percent), STATUS_RED),
                            None => ("--".into(), TEXT_MUTED),
                        };
                        ui.label(
                            RichText::new(pct_str)
                                .monospace()
                                .strong()
                                .size(12.0)
                                .color(pct_col),
                        );
                    });
                });

                ui.add_space(7.0);
                // 4px clean progress track
                let (track_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
                ui.painter()
                    .rect_filled(track_rect, CornerRadius::same(2), BG_RECESSED);
                if let Some(b) = self.snapshot.battery {
                    let frac = (b.percent as f32 / 100.0).clamp(0.03, 1.0);
                    let fill_col = if b.charging.is_charging() {
                        ACCENT_BLUE
                    } else if b.percent >= 50 {
                        STATUS_GREEN
                    } else if b.percent >= 20 {
                        STATUS_AMBER
                    } else {
                        STATUS_RED
                    };
                    let fill_rect = Rect::from_min_size(
                        track_rect.min,
                        Vec2::new(track_rect.width() * frac, 4.0),
                    );
                    ui.painter()
                        .rect_filled(fill_rect, CornerRadius::same(2), fill_col);
                }
            });

        let bat_tip = match (self.snapshot.battery, self.last_battery_sync) {
            (Some(b), Some(t)) => format!(
                "{} • Cập nhật {} giây trước\nNhấn để cập nhật trạng thái pin ngay",
                b.charging.label_vi(),
                t.elapsed().as_secs()
            ),
            (Some(b), None) => format!(
                "{}\nNhấn để cập nhật trạng thái pin ngay",
                b.charging.label_vi()
            ),
            _ => "Nhấn để kiểm tra kết nối và cập nhật pin ngay".into(),
        };
        if bat_card
            .response
            .interact(Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(bat_tip)
            .clicked()
            && !self.busy
        {
            actions.push(UiOutputAction::Hw(HwCommand::PollBattery));
        }

        ui.add_space(14.0);

        // 4 Navigation Items
        let nav_items = [
            (ActiveTab::DpiSensor, "Cảm biến & DPI"),
            (ActiveTab::Buttons, "Phím bấm"),
            (ActiveTab::Scroll, "Con lăn"),
            (ActiveTab::DeviceSystem, "Thiết bị & Hệ thống"),
        ];
        for (tab, label) in nav_items {
            let is_act = self.active_tab == tab;
            let row_resp = Frame::new()
                .fill(if is_act { BG_CONTROL } else { Color32::TRANSPARENT })
                .stroke(if is_act {
                    Stroke::new(1.0_f32, BORDER_STRONG)
                } else {
                    Stroke::NONE
                })
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (d, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        ui.painter().circle_filled(
                            d.center(),
                            3.5,
                            if is_act { ACCENT_BLUE } else { TEXT_MUTED },
                        );
                        ui.add_space(4.0);
                        ui.label(if is_act {
                            sb_text(label, 13.0, TEXT_PRIMARY)
                        } else {
                            RichText::new(label).size(13.0).color(TEXT_SECONDARY)
                        });
                    });
                });
            if row_resp
                .response
                .interact(Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.active_tab = tab;
            }
            ui.add_space(3.0);
        }

        // Bottom Onboard Slots Switcher
        let remaining_h = (ui.available_height() - 220.0).max(12.0);
        ui.add_space(remaining_h);

        ui.horizontal(|ui| {
            ui.label(sb_text("BỘ NHỚ CHUỘT", 10.5, TEXT_MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let oob_lbl = if self.snapshot.onboard_mode {
                    "TRONG CHUỘT"
                } else {
                    "PHẦN MỀM"
                };
                ui.label(
                    RichText::new(oob_lbl)
                        .monospace()
                        .size(10.0)
                        .color(if self.snapshot.onboard_mode {
                            STATUS_GREEN
                        } else {
                            STATUS_AMBER
                        }),
                );
            });
        });
        ui.add_space(6.0);

        if self.draft_profiles.is_empty() {
            ui.label(
                RichText::new("Đang đọc 5 slot từ chuột...")
                    .size(11.5)
                    .color(TEXT_MUTED),
            );
        } else {
            for i in 0..self.draft_profiles.len() {
                let slot = self.draft_profiles[i].slot;
                let slot_idx = (slot as usize).saturating_sub(1).min(4);
                let is_sel = self.selected_slot == slot;
                let is_hw = self.snapshot.active_profile_slot == slot;
                let enabled = self
                    .draft_dir
                    .as_ref()
                    .map(|d| d.enabled[slot_idx])
                    .unwrap_or(slot == 1);

                let mut checkbox_clicked = false;
                let resp = Frame::new()
                    .fill(if is_sel { BG_SURFACE } else { Color32::TRANSPARENT })
                    .stroke(if is_sel {
                        Stroke::new(1.0_f32, BORDER_STRONG)
                    } else {
                        Stroke::NONE
                    })
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("P{}", slot))
                                    .monospace()
                                    .strong()
                                    .size(11.0)
                                    .color(if is_hw {
                                        STATUS_GREEN
                                    } else if is_sel {
                                        ACCENT_BLUE
                                    } else {
                                        TEXT_MUTED
                                    }),
                            );
                            let name = &self.config.profile_names[slot_idx];
                            ui.add(
                                egui::Label::new(if is_sel {
                                    sb_text(name, 12.0, TEXT_PRIMARY)
                                } else {
                                    RichText::new(name).size(12.0).color(if enabled {
                                        TEXT_SECONDARY
                                    } else {
                                        TEXT_MUTED
                                    })
                                })
                                .truncate(),
                            );

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if slot > 1 {
                                    if let Some(dir) = self.draft_dir.as_mut() {
                                        let mut en = dir.enabled[slot_idx];
                                        let cb = ui
                                            .checkbox(&mut en, "")
                                            .on_hover_text("Bật / Tắt chế độ này trên chuột");
                                        if cb.clicked() || cb.changed() {
                                            checkbox_clicked = true;
                                        }
                                        if cb.changed() {
                                            dir.enabled[slot_idx] = en;
                                        }
                                    }
                                }
                                let p = &self.draft_profiles[i];
                                let meta = if enabled {
                                    let hz = report_rate_hz(p.wireless_rate_idx);
                                    let hz_s = if hz >= 1000 {
                                        format!("{}K", hz / 1000)
                                    } else {
                                        format!("{}", hz)
                                    };
                                    format!("{}•{}", p.active_default_dpi(), hz_s)
                                } else {
                                    "Tắt".into()
                                };
                                ui.label(
                                    RichText::new(meta)
                                        .monospace()
                                        .size(10.5)
                                        .color(TEXT_MUTED),
                                );
                            });
                        });
                    });

                if !checkbox_clicked
                    && resp
                        .response
                        .interact(Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                {
                    self.selected_slot = slot;
                    self.selected_stage =
                        (self.draft_profiles[i].default_dpi_idx as usize).min(4);
                    // Also trigger hardware profile switch if slot is enabled and not active
                    if enabled && !is_hw && !is_dirty {
                        actions.push(UiOutputAction::Hw(HwCommand::SwitchProfile(slot)));
                    }
                }
                ui.add_space(2.0);
            }
        }
    }

    // =========================================================================
    // TOP HEADER BAR (56px: Title + Profile Chip + Primary/Secondary Actions)
    // =========================================================================
    fn render_top_bar(
        &mut self,
        ui: &mut egui::Ui,
        is_dirty: bool,
        actions: &mut Vec<UiOutputAction>,
    ) {
        let mut config_changed = false;
        ui.horizontal(|ui| {
            let title = match self.active_tab {
                ActiveTab::DpiSensor => "Cảm biến & DPI",
                ActiveTab::Buttons => "Gán nút chuột",
                ActiveTab::Scroll => "Con lăn & Chống cuộn nhầm",
                ActiveTab::DeviceSystem => "Thiết bị & Hệ thống",
            };
            ui.label(sb_text(title, 16.0, TEXT_PRIMARY));
            ui.add_space(6.0);

            // Compact inline-editable Profile chip
            let slot_idx = (self.selected_slot as usize).saturating_sub(1).min(4);
            Frame::new()
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("P{}:", self.selected_slot))
                                .monospace()
                                .size(11.5)
                                .color(ACCENT_BLUE),
                        );
                        let ed = egui::TextEdit::singleline(
                            &mut self.config.profile_names[slot_idx],
                        )
                        .desired_width(110.0)
                        .frame(false)
                        .font(FontId::proportional(12.0))
                        .text_color(TEXT_SECONDARY);
                        if ui.add(ed).changed() {
                            config_changed = true;
                        }
                    });
                });

            // Quick switch hardware active pill if inspecting a non-active slot
            let is_hw_active = self.snapshot.active_profile_slot == self.selected_slot;
            let slot_enabled = self
                .draft_dir
                .as_ref()
                .map(|d| d.enabled[slot_idx])
                .unwrap_or(self.selected_slot == 1);
            if self.snapshot.connected && !self.draft_profiles.is_empty() {
                if is_hw_active {
                    status_pill(ui, "Đang chạy trên chuột", STATUS_GREEN, STATUS_GREEN_DIM);
                } else if slot_enabled
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new("Kích hoạt chế độ này")
                                    .size(11.5)
                                    .color(ACCENT_BLUE),
                            )
                            .fill(ACCENT_BLUE_DIM)
                            .stroke(Stroke::new(1.0_f32, ACCENT_BLUE.linear_multiply(0.6)))
                            .corner_radius(CornerRadius::same(6)),
                        )
                        .clicked()
                {
                    actions.push(UiOutputAction::Hw(HwCommand::SwitchProfile(
                        self.selected_slot,
                    )));
                }
            }

            // Right Actions
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let save_label = if self.busy {
                    "Đang ghi..."
                } else if is_dirty {
                    "Lưu vào chuột •"
                } else {
                    "Lưu vào chuột"
                };

                let save_btn = egui::Button::new(
                    sb_text(
                        save_label,
                        12.5,
                        if is_dirty || !self.draft_profiles.is_empty() {
                            TEXT_ON_WHITE
                        } else {
                            TEXT_MUTED
                        },
                    ),
                )
                .fill(if is_dirty {
                    ACCENT_WHITE
                } else if !self.draft_profiles.is_empty() {
                    Color32::from_rgb(228, 228, 232)
                } else {
                    BG_CONTROL
                })
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(8))
                .min_size(Vec2::new(136.0, 32.0));

                if ui
                    .add_enabled(!self.busy && !self.draft_profiles.is_empty(), save_btn)
                    .clicked()
                {
                    if let Some(dir) = self.draft_dir.clone() {
                        let active_dpi = self
                            .draft_profiles
                            .iter()
                            .find(|p| p.slot == self.selected_slot)
                            .map(|p| p.default_dpi_idx)
                            .unwrap_or(0);
                        actions.push(UiOutputAction::Hw(HwCommand::SaveProfiles {
                            directory: dir,
                            profiles: self.draft_profiles.clone(),
                            active_slot: self.selected_slot,
                            active_dpi_idx: active_dpi,
                        }));
                    }
                }

                if is_dirty
                    && !self.busy
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new("Hoàn tác").size(12.5).color(STATUS_AMBER),
                            )
                            .fill(STATUS_AMBER_DIM)
                            .stroke(Stroke::new(1.0_f32, STATUS_AMBER.linear_multiply(0.5)))
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(82.0, 32.0)),
                        )
                        .on_hover_text("Hủy các chỉnh sửa chưa lưu và quay về cấu hình hiện trên chuột")
                        .clicked()
                {
                    self.draft_dir = self.snapshot.directory.clone();
                    self.draft_profiles = self.snapshot.profiles.clone();
                    self.set_toast(false, "Đã hoàn tác các thay đổi chưa lưu".into());
                }

                ui.add_space(2.0);

                if ui
                    .add(
                        egui::Button::new(RichText::new("Ẩn khay").size(12.5).color(TEXT_PRIMARY))
                            .fill(BG_CONTROL)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(82.0, 32.0)),
                    )
                    .on_hover_text("Thu xuống khay hệ thống (0% CPU/GPU, giải phóng toàn bộ VRAM)")
                    .clicked()
                {
                    actions.push(UiOutputAction::HideToTray);
                }

                if ui
                    .add_enabled(
                        !self.busy,
                        egui::Button::new(RichText::new("Đọc lại").size(12.5).color(TEXT_PRIMARY))
                            .fill(BG_CONTROL)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(78.0, 32.0)),
                    )
                    .clicked()
                {
                    self.draft_profiles.clear();
                    actions.push(UiOutputAction::Hw(HwCommand::RefreshAll));
                }
            });
        });

        if config_changed {
            let _ = config::save_config(&self.config);
            actions.push(UiOutputAction::SyncTray);
        }
    }

    // =========================================================================
    // CENTER WORKSPACE DISPATCHER
    // =========================================================================
    fn render_main_view(&mut self, ui: &mut egui::Ui, actions: &mut Vec<UiOutputAction>) {
        if self.draft_profiles.is_empty()
            && !matches!(self.active_tab, ActiveTab::DeviceSystem | ActiveTab::Scroll)
        {
            if let Some(desc) = self
                .snapshot
                .onboard_desc
                .filter(|d| self.snapshot.connected && d.profile_format_id != SUPPORTED_WRITE_PROFILE_FORMAT)
            {
                obsidian_card(ui, 28, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(16.0);
                        ui.label(sb_text(
                            &format!(
                                "{} đang chạy ở chế độ Chỉ Đọc An Toàn",
                                self.snapshot.display_name
                            ),
                            16.0,
                            TEXT_PRIMARY,
                        ));
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!(
                                "Chuột này sử dụng định dạng bộ nhớ 0x{:02X} (LogiLite hiện hỗ trợ ghi đầy đủ cho định dạng 0x{:02X} như PRO X SUPERLIGHT 2). Để bảo vệ bộ nhớ chuột, tính năng chỉnh sửa DPI/Phím đã được khóa an toàn.",
                                desc.profile_format_id, SUPPORTED_WRITE_PROFILE_FORMAT
                            ))
                            .size(12.5)
                            .color(TEXT_SECONDARY),
                        );
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(
                                "Bạn vẫn có thể dùng theo dõi % pin thời gian thực trên khay hệ thống, Chế độ bề mặt di chuột, Tốc độ cuộn Windows và Sao lưu gốc.",
                            )
                            .size(12.0)
                            .color(TEXT_MUTED),
                        );
                        ui.add_space(16.0);
                        if ui
                            .add(
                                egui::Button::new(sb_text(
                                    "Mở Thiết bị & Hệ thống",
                                    12.5,
                                    TEXT_ON_WHITE,
                                ))
                                .fill(ACCENT_WHITE)
                                .corner_radius(CornerRadius::same(8))
                                .min_size(Vec2::new(176.0, 34.0)),
                            )
                            .clicked()
                        {
                            self.active_tab = ActiveTab::DeviceSystem;
                        }
                        ui.add_space(16.0);
                    });
                });
                return;
            }
            obsidian_card(ui, 28, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(16.0);
                    ui.label(sb_text(
                        "Chưa đọc được cấu hình từ chuột Logitech",
                        16.0,
                        TEXT_PRIMARY,
                    ));
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "Kiểm tra đầu thu Lightspeed (hoặc cáp USB-C), sau đó di chuyển nhẹ chuột để đánh thức khỏi chế độ ngủ.",
                        )
                        .size(12.5)
                        .color(TEXT_SECONDARY),
                    );
                    ui.add_space(16.0);
                    if ui
                        .add(
                            egui::Button::new(sb_text("Kết nối lại ngay", 12.5, TEXT_ON_WHITE))
                                .fill(ACCENT_WHITE)
                                .corner_radius(CornerRadius::same(8))
                                .min_size(Vec2::new(150.0, 34.0)),
                        )
                        .clicked()
                    {
                        actions.push(UiOutputAction::Hw(HwCommand::RefreshAll));
                    }
                    ui.add_space(16.0);
                });
            });
            return;
        }

        egui::ScrollArea::vertical()
            .id_salt("obsidian_main_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| match self.active_tab {
                ActiveTab::DpiSensor => self.render_view_dpi_sensor(ui, actions),
                ActiveTab::Buttons => self.render_view_buttons(ui),
                ActiveTab::Scroll => self.render_view_scroll(ui, actions),
                ActiveTab::DeviceSystem => self.render_view_device_system(ui, actions),
            });
    }

    // =========================================================================
    // VIEW 1: CẢM BIẾN & DPI (Segmented Rate/LOD + Master-Detail 5-Stage DPI)
    // =========================================================================
    fn render_view_dpi_sensor(&mut self, ui: &mut egui::Ui, actions: &mut Vec<UiOutputAction>) {
        let Some(p_idx) = self
            .draft_profiles
            .iter()
            .position(|p| p.slot == self.selected_slot)
        else {
            return;
        };

        let wireless_mask = self.snapshot.supported_wireless_rate_mask;
        let wired_mask = self.snapshot.supported_wired_rate_mask;
        let is_active_slot = self.snapshot.active_profile_slot == self.selected_slot;
        let live_dpi_idx = self.snapshot.active_dpi_idx;
        let mut config_changed = false;

        // Top 2-Column Row: Polling Rate + LOD/XY
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let total_w = ui.available_width();
            let gap = 16.0;
            let right_w = 290.0_f32.min(total_w * 0.35);
            let left_w = (total_w - right_w - gap).max(320.0);

            // Left Card: Polling Rate Segmented Control
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, 146.0),
                Layout::top_down(Align::Min),
                |ui| {
                    obsidian_card(ui, 16, |ui| {
                        ui.set_min_height(112.0);
                        let prof = &mut self.draft_profiles[p_idx];
                    ui.horizontal(|ui| {
                        ui.label(sb_text(
                            "Tần số phản hồi (Polling Rate)",
                            13.0,
                            TEXT_PRIMARY,
                        ));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let cur_hz = report_rate_hz(prof.wireless_rate_idx);
                            let cur_lat = report_rate_latency_label(prof.wireless_rate_idx);
                            ui.label(
                                RichText::new(format!("{} Hz • {}", cur_hz, cur_lat))
                                    .monospace()
                                    .strong()
                                    .size(12.0)
                                    .color(ACCENT_BLUE),
                            );
                        });
                    });
                    ui.add_space(10.0);

                    let rate_labels = ["125", "250", "500", "1K", "2K", "4K", "8K"];
                    let mut sel_rate = prof.wireless_rate_idx as usize;
                    if segmented_control(ui, &rate_labels, &mut sel_rate, Some(wireless_mask), true) {
                        prof.wireless_rate_idx = sel_rate as u8;
                        if prof.sync_wired_rate {
                            prof.wired_rate_idx = (sel_rate as u8).min(3);
                        }
                    }

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let mut sync = prof.sync_wired_rate;
                        if ui
                            .checkbox(
                                &mut sync,
                                RichText::new("Đồng bộ tối đa 1000 Hz khi cắm cáp USB-C")
                                    .size(11.5)
                                    .color(TEXT_MUTED),
                            )
                            .changed()
                        {
                            prof.sync_wired_rate = sync;
                            if sync {
                                prof.wired_rate_idx = prof.wireless_rate_idx.min(3);
                            }
                        }

                        if !prof.sync_wired_rate {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                for idx in (0..4usize).rev() {
                                    if (wired_mask & (1 << idx)) == 0 {
                                        continue;
                                    }
                                    let sel = prof.wired_rate_idx == idx as u8;
                                    if ui
                                        .selectable_label(sel, format!("{}Hz", REPORT_RATES_HZ[idx]))
                                        .clicked()
                                    {
                                        prof.wired_rate_idx = idx as u8;
                                    }
                                }
                            });
                        } else if prof.wireless_rate_idx >= 5 {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new("Hao pin cao hơn")
                                        .size(11.0)
                                        .color(STATUS_AMBER),
                                );
                            });
                        }
                    });
                    });
                },
            );

            ui.add_space(gap);

            // Right Card: LOD + Split XY Toggle
            ui.allocate_ui_with_layout(
                Vec2::new(right_w, 146.0),
                Layout::top_down(Align::Min),
                |ui| {
                    obsidian_card(ui, 16, |ui| {
                        ui.set_min_height(112.0);
                        let st_i = self.selected_stage.min(4);
                    let mut applied_lod: Option<Lod> = None;
                    ui.horizontal(|ui| {
                        ui.label(sb_text("Độ cao nhận bề mặt (LOD)", 13.0, TEXT_PRIMARY));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Áp mọi mức")
                                            .size(11.0)
                                            .color(TEXT_SECONDARY),
                                    )
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                    .corner_radius(CornerRadius::same(5)),
                                )
                                .on_hover_text("Áp dụng mức LOD đang chọn cho cả 5 stage DPI")
                                .clicked()
                            {
                                let lod = self.draft_profiles[p_idx].stages[st_i].lod;
                                for s in &mut self.draft_profiles[p_idx].stages {
                                    s.lod = lod;
                                }
                                applied_lod = Some(lod);
                            }
                        });
                    });
                    if let Some(lod) = applied_lod {
                        self.set_toast(
                            false,
                            format!("Đã áp LOD {} cho tất cả mức DPI", lod.label_vi()),
                        );
                    }
                    ui.add_space(10.0);

                    let prof = &mut self.draft_profiles[p_idx];
                    let mut lod_idx = match prof.stages[st_i].lod {
                        Lod::Low => 0,
                        Lod::Medium => 1,
                        Lod::High => 2,
                    };
                    if segmented_control(ui, &["Thấp", "Trung bình", "Cao"], &mut lod_idx, None, true) {
                        prof.stages[st_i].lod = match lod_idx {
                            0 => Lod::Low,
                            2 => Lod::High,
                            _ => Lod::Medium,
                        };
                    }

                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Tách riêng DPI trục X / Y")
                                .size(11.5)
                                .color(TEXT_SECONDARY),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mut split = self.config.split_xy_dpi;
                            if toggle_switch(ui, &mut split) {
                                self.config.split_xy_dpi = split;
                                config_changed = true;
                                if !split {
                                    for st in &mut self.draft_profiles[p_idx].stages {
                                        st.dpi_y = st.dpi_x;
                                    }
                                }
                            }
                        });
                    });
                    });
                },
            );
        });

        ui.add_space(16.0);

        // Master-Detail 5-Stage DPI Card
        let dpi_ranges = &self.snapshot.dpi_ranges;
        obsidian_card(ui, 18, |ui| {
            let prof = &mut self.draft_profiles[p_idx];
            ui.horizontal(|ui| {
                ui.label(sb_text(
                    "Các mức DPI (lưu trong chuột)",
                    13.0,
                    TEXT_PRIMARY,
                ));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new("Chọn một mức bên dưới để tinh chỉnh chi tiết")
                            .size(11.5)
                            .color(TEXT_MUTED),
                    );
                });
            });
            ui.add_space(12.0);

            // 5 Stage Selector Chips Strip
            let gap = 10.0;
            let chip_w = ((ui.available_width() - gap * 4.0) / 5.0).floor().max(100.0);
            let enabled_count = prof.enabled_stage_count();

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for i in 0..5usize {
                    let st = prof.stages[i];
                    let is_sel = self.selected_stage == i;
                    let is_def = prof.default_dpi_idx == i as u8;
                    let is_shift = prof.shift_dpi_idx == i as u8;
                    let is_live = is_active_slot && st.enabled && live_dpi_idx == i as u8;
                    let dot_col = if st.enabled { STAGE_DOTS[i] } else { TEXT_MUTED };

                    let mut chip_clicked = false;
                    ui.allocate_ui_with_layout(
                        Vec2::new(chip_w, 68.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            let resp = Frame::new()
                                .fill(if is_sel { BG_CONTROL } else { BG_RECESSED })
                                .stroke(Stroke::new(
                                    if is_sel { 1.5_f32 } else { 1.0_f32 },
                                    if is_sel { ACCENT_BLUE } else { BORDER_SUBTLE },
                                ))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(12, 10))
                                .show(ui, |ui| {
                                    ui.set_width((chip_w - 24.0).max(60.0));
                                    ui.horizontal(|ui| {
                                        let (d, _) =
                                            ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                                        ui.painter().circle_filled(d.center(), 3.2, dot_col);
                                        ui.label(
                                            RichText::new(format!("Mức {}", i + 1))
                                                .size(11.0)
                                                .color(TEXT_SECONDARY),
                                        );
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if is_live {
                                                ui.label(sb_text("Đang dùng", 10.0, STATUS_GREEN));
                                            } else if is_def {
                                                ui.label(sb_text("Mặc định", 10.0, STATUS_GREEN));
                                            } else if is_shift {
                                                ui.label(sb_text("Shift", 10.0, STATUS_AMBER));
                                            }
                                        });
                                    });
                                    ui.add_space(4.0);
                                    let dpi_str = if st.enabled {
                                        if self.config.split_xy_dpi && st.dpi_x != st.dpi_y {
                                            format!("{}×{}", st.dpi_x, st.dpi_y)
                                        } else {
                                            format!("{} DPI", st.dpi_x)
                                        }
                                    } else {
                                        "Đã tắt".into()
                                    };
                                    ui.label(
                                        RichText::new(dpi_str)
                                            .monospace()
                                            .strong()
                                            .size(15.0)
                                            .color(if !st.enabled {
                                                TEXT_MUTED
                                            } else if is_sel {
                                                TEXT_PRIMARY
                                            } else {
                                                TEXT_SECONDARY
                                            }),
                                    );
                                });

                            if resp
                                .response
                                .interact(Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                chip_clicked = true;
                            }
                        },
                    );
                    if chip_clicked {
                        self.selected_stage = i;
                    }
                    if i < 4 {
                        ui.add_space(gap);
                    }
                }
            });

            ui.add_space(14.0);

            // Hero Precision Editor Box for `selected_stage`
            let si = self.selected_stage.min(4);
            Frame::new()
                .fill(BG_RECESSED)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(22, 20))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());

                    if !prof.stages[si].enabled {
                        ui.vertical_centered(|ui| {
                            ui.add_space(18.0);
                            ui.label(sb_text(
                                &format!("Mức DPI {} hiện đang tắt", si + 1),
                                15.0,
                                TEXT_PRIMARY,
                            ));
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("Bật mức này để thêm một cấp DPI mới khi chuyển vòng bằng nút chuột.")
                                    .size(12.0)
                                    .color(TEXT_SECONDARY),
                            );
                            ui.add_space(12.0);
                            if ui
                                .add(
                                    egui::Button::new(sb_text(
                                        &format!("Bật Mức {}", si + 1),
                                        12.5,
                                        TEXT_ON_WHITE,
                                    ))
                                    .fill(ACCENT_WHITE)
                                    .corner_radius(CornerRadius::same(8))
                                    .min_size(Vec2::new(130.0, 34.0)),
                                )
                                .clicked()
                            {
                                prof.stages[si].enabled = true;
                            }
                            ui.add_space(18.0);
                        });
                        return;
                    }

                    // Top Hero Readout + Stage Action Pills
                    ui.horizontal(|ui| {
                        let cur_x = prof.stages[si].dpi_x;
                        let cur_y = prof.stages[si].dpi_y;
                        let hero_val = if self.config.split_xy_dpi && cur_x != cur_y {
                            format!("{} × {}", cur_x, cur_y)
                        } else {
                            format!("{}", cur_x)
                        };
                        ui.label(
                            RichText::new(hero_val)
                                .monospace()
                                .strong()
                                .size(38.0)
                                .color(TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new("DPI")
                                .strong()
                                .size(14.0)
                                .color(TEXT_MUTED),
                        );
                        ui.add_space(10.0);

                        // Exact input DragValue + adaptive Stepper buttons (always >= hardware step)
                        let mut dx_val = prof.stages[si].dpi_x;
                        let hw_step = dpi_step_at(dx_val, dpi_ranges);
                        let btn_delta = 50u16.max(hw_step);
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(format!("-{}", btn_delta))
                                        .size(11.5)
                                        .color(TEXT_PRIMARY),
                                )
                                .fill(BG_CONTROL)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(6))
                                .min_size(Vec2::new(42.0, 28.0)),
                            )
                            .clicked()
                        {
                            let v = snap_dpi(dx_val.saturating_sub(btn_delta), dpi_ranges);
                            prof.stages[si].dpi_x = v;
                            if !self.config.split_xy_dpi {
                                prof.stages[si].dpi_y = v;
                            }
                        }

                        if ui
                            .add(
                                egui::DragValue::new(&mut dx_val)
                                    .range(100..=44000)
                                    .speed(hw_step.max(5) as f64),
                            )
                            .changed()
                        {
                            let v = snap_dpi(dx_val, dpi_ranges);
                            prof.stages[si].dpi_x = v;
                            if !self.config.split_xy_dpi {
                                prof.stages[si].dpi_y = v;
                            }
                        }

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(format!("+{}", btn_delta))
                                        .size(11.5)
                                        .color(TEXT_PRIMARY),
                                )
                                .fill(BG_CONTROL)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(6))
                                .min_size(Vec2::new(42.0, 28.0)),
                            )
                            .clicked()
                        {
                            let v = snap_dpi(dx_val.saturating_add(btn_delta), dpi_ranges);
                            prof.stages[si].dpi_x = v;
                            if !self.config.split_xy_dpi {
                                prof.stages[si].dpi_y = v;
                            }
                        }

                        // Right-aligned role pills
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if enabled_count > 1
                                && ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Tắt mức")
                                                .size(11.5)
                                                .color(STATUS_RED),
                                        )
                                        .fill(STATUS_RED_DIM)
                                        .stroke(Stroke::new(
                                            1.0_f32,
                                            STATUS_RED.linear_multiply(0.45),
                                        ))
                                        .corner_radius(CornerRadius::same(6))
                                        .min_size(Vec2::new(68.0, 28.0)),
                                    )
                                    .clicked()
                            {
                                prof.stages[si].enabled = false;
                                if let Some(first) = prof.stages.iter().position(|s| s.enabled) {
                                    if prof.default_dpi_idx == si as u8 {
                                        prof.default_dpi_idx = first as u8;
                                    }
                                    if prof.shift_dpi_idx == si as u8 {
                                        prof.shift_dpi_idx = first as u8;
                                    }
                                    self.selected_stage = first;
                                }
                                return;
                            }

                            if is_active_slot {
                                let is_live = live_dpi_idx == si as u8;
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(if is_live {
                                                "Đang chạy"
                                            } else {
                                                "Kích hoạt ngay"
                                            })
                                            .size(11.5)
                                            .color(if is_live {
                                                STATUS_GREEN
                                            } else {
                                                TEXT_PRIMARY
                                            }),
                                        )
                                        .fill(if is_live {
                                            STATUS_GREEN_DIM
                                        } else {
                                            BG_CONTROL
                                        })
                                        .stroke(Stroke::new(
                                            1.0_f32,
                                            if is_live {
                                                STATUS_GREEN.linear_multiply(0.5)
                                            } else {
                                                BORDER_SUBTLE
                                            },
                                        ))
                                        .corner_radius(CornerRadius::same(6))
                                        .min_size(Vec2::new(92.0, 28.0)),
                                    )
                                    .clicked()
                                {
                                    actions.push(UiOutputAction::Hw(HwCommand::SetActiveDpiStage(
                                        si as u8,
                                    )));
                                }
                            }

                            let is_shift = prof.shift_dpi_idx == si as u8;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("DPI Shift")
                                            .size(11.5)
                                            .color(if is_shift {
                                                STATUS_AMBER
                                            } else {
                                                TEXT_SECONDARY
                                            }),
                                    )
                                    .fill(if is_shift {
                                        STATUS_AMBER_DIM
                                    } else {
                                        BG_CONTROL
                                    })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if is_shift {
                                            STATUS_AMBER
                                        } else {
                                            BORDER_SUBTLE
                                        },
                                    ))
                                    .corner_radius(CornerRadius::same(6))
                                    .min_size(Vec2::new(74.0, 28.0)),
                                )
                                .clicked()
                            {
                                prof.shift_dpi_idx = si as u8;
                            }

                            let is_def = prof.default_dpi_idx == si as u8;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Đặt làm Mặc định")
                                            .size(11.5)
                                            .color(if is_def {
                                                TEXT_PRIMARY
                                            } else {
                                                TEXT_SECONDARY
                                            }),
                                    )
                                    .fill(if is_def {
                                        ACCENT_BLUE_DIM
                                    } else {
                                        BG_CONTROL
                                    })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if is_def {
                                            ACCENT_BLUE
                                        } else {
                                            BORDER_SUBTLE
                                        },
                                    ))
                                    .corner_radius(CornerRadius::same(6))
                                    .min_size(Vec2::new(118.0, 28.0)),
                                )
                                .clicked()
                            {
                                prof.default_dpi_idx = si as u8;
                            }
                        });
                    });

                    if !prof.stages[si].enabled {
                        return;
                    }

                    ui.add_space(14.0);

                    // Sleek Custom-Painted Logarithmic DPI Slider (Axis X or Unified)
                    let label_x = if self.config.split_xy_dpi {
                        Some("Trục X (Ngang)")
                    } else {
                        None
                    };
                    let mut dpi_x = prof.stages[si].dpi_x;
                    if precision_dpi_slider(ui, ("dpi_x", p_idx, si), label_x, &mut dpi_x, dpi_ranges)
                    {
                        prof.stages[si].dpi_x = dpi_x;
                        if !self.config.split_xy_dpi {
                            prof.stages[si].dpi_y = dpi_x;
                        }
                    }

                    if self.config.split_xy_dpi {
                        ui.add_space(10.0);
                        let mut dpi_y = prof.stages[si].dpi_y;
                        if precision_dpi_slider(
                            ui,
                            ("dpi_y", p_idx, si),
                            Some("Trục Y (Dọc)"),
                            &mut dpi_y,
                            dpi_ranges,
                        ) {
                            prof.stages[si].dpi_y = dpi_y;
                        }
                    }

                    ui.add_space(14.0);

                    // Quick DPI Presets
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Chọn nhanh:")
                                .size(12.0)
                                .color(TEXT_SECONDARY),
                        );
                        ui.add_space(4.0);
                        for &preset in &[400u16, 800, 1200, 1600, 2400, 3200] {
                            let is_cur = prof.stages[si].dpi_x == preset;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!("{}", preset))
                                            .monospace()
                                            .strong()
                                            .size(12.0)
                                            .color(if is_cur {
                                                TEXT_ON_WHITE
                                            } else {
                                                TEXT_PRIMARY
                                            }),
                                    )
                                    .fill(if is_cur { ACCENT_WHITE } else { BG_CONTROL })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if is_cur {
                                            ACCENT_WHITE
                                        } else {
                                            BORDER_SUBTLE
                                        },
                                    ))
                                    .corner_radius(CornerRadius::same(6))
                                    .min_size(Vec2::new(56.0, 28.0)),
                                )
                                .clicked()
                            {
                                prof.stages[si].dpi_x = preset;
                                if !self.config.split_xy_dpi {
                                    prof.stages[si].dpi_y = preset;
                                }
                            }
                        }
                    });
                });
        });

        if config_changed {
            let _ = config::save_config(&self.config);
        }
    }

    // =========================================================================
    // VIEW 2: PHÍM BẤM (GPX2 Studio Illustration + List + Categorized Picker)
    // =========================================================================
    fn render_view_buttons(&mut self, ui: &mut egui::Ui) {
        let Some(p_idx) = self
            .draft_profiles
            .iter()
            .position(|p| p.slot == self.selected_slot)
        else {
            return;
        };

        let has_left = self.draft_profiles[p_idx].has_left_click();
        if !has_left {
            Frame::new()
                .fill(STATUS_RED_DIM)
                .stroke(Stroke::new(1.0_f32, STATUS_RED))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(sb_text(
                        "Cảnh báo an toàn: Phải có ít nhất 1 nút gán 'Chuột trái (Left Click)' trước khi lưu vào bộ nhớ chuột.",
                        12.5,
                        Color32::from_rgb(254, 202, 202),
                    ));
                });
            ui.add_space(12.0);
        }

        let total_w = ui.available_width();
        let gap = 16.0;
        let left_w = 340.0_f32.min(total_w * 0.40);
        let right_w = (total_w - left_w - gap).max(360.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            // Left: GPX Superlight 2 Vector Studio Stage
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, 550.0),
                Layout::top_down(Align::Min),
                |ui| {
                    obsidian_card(ui, 18, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(sb_text(
                            "SƠ ĐỒ 5 NÚT G PRO X SUPERLIGHT 2",
                            11.0,
                            TEXT_MUTED,
                        ));
                        ui.add_space(8.0);
                        let (rect, _) = ui.allocate_exact_size(
                            Vec2::new((left_w - 36.0).max(240.0), 420.0),
                            Sense::hover(),
                        );
                        self.paint_gpx2_studio_mouse(ui, rect, p_idx);
                        ui.add_space(8.0);
                        let b = self.selected_button.min(4);
                        let bnames = [
                            "1. Chuột trái (Left)",
                            "2. Chuột phải (Right)",
                            "3. Con lăn (Middle)",
                            "4. Nút hông sau (Back / M4)",
                            "5. Nút hông trước (Forward / M5)",
                        ];
                        ui.label(sb_text(
                            &format!("Đang chọn: {}", bnames[b]),
                            12.0,
                            ACCENT_BLUE,
                        ));
                    });
                    });
                },
            );

            ui.add_space(gap);

            // Right: 5-Button Selector + Categorized Action Picker
            ui.allocate_ui_with_layout(
                Vec2::new(right_w, 550.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.vertical(|ui| {
                    let button_names = [
                        "1. Chuột trái (Left)",
                        "2. Chuột phải (Right)",
                        "3. Con lăn (Middle)",
                        "4. Nút hông sau (M4)",
                        "5. Nút hông trước (M5)",
                    ];

                    obsidian_card(ui, 14, |ui| {
                        for b in 0..5 {
                            let sel = self.selected_button == b;
                            let cur_lbl = self.draft_profiles[p_idx].buttons[b].label_vi();
                            let resp = Frame::new()
                                .fill(if sel { BG_CONTROL } else { BG_RECESSED })
                                .stroke(Stroke::new(
                                    if sel { 1.5_f32 } else { 1.0_f32 },
                                    if sel { ACCENT_BLUE } else { BORDER_SUBTLE },
                                ))
                                .corner_radius(CornerRadius::same(7))
                                .inner_margin(Margin::symmetric(12, 9))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(sb_text(button_names[b], 12.5, TEXT_PRIMARY));
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.label(
                                                RichText::new(cur_lbl).size(12.0).color(if sel {
                                                    ACCENT_BLUE
                                                } else {
                                                    TEXT_SECONDARY
                                                }),
                                            );
                                        });
                                    });
                                });
                            if resp
                                .response
                                .interact(Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.selected_button = b;
                            }
                            if b < 4 {
                                ui.add_space(5.0);
                            }
                        }
                    });

                    ui.add_space(14.0);

                    // Categorized Action Picker Card
                    obsidian_card(ui, 16, |ui| {
                        let b = self.selected_button.min(4);
                        ui.label(sb_text(
                            &format!("CHỌN HÀNH ĐỘNG CHO NÚT #{}", b + 1),
                            11.5,
                            TEXT_MUTED,
                        ));
                        ui.add_space(10.0);

                        let mut cat_idx = match self.action_cat {
                            ButtonActionCategory::Mouse => 0,
                            ButtonActionCategory::DpiProfile => 1,
                            ButtonActionCategory::Media => 2,
                            ButtonActionCategory::Keyboard => 3,
                        };
                        if segmented_control(
                            ui,
                            &["Chuột & Cuộn", "DPI & Chế độ", "Media", "Phím tắt"],
                            &mut cat_idx,
                            None,
                            true,
                        ) {
                            self.action_cat = match cat_idx {
                                1 => ButtonActionCategory::DpiProfile,
                                2 => ButtonActionCategory::Media,
                                3 => ButtonActionCategory::Keyboard,
                                _ => ButtonActionCategory::Mouse,
                            };
                        }

                        ui.add_space(12.0);
                        let binding = &mut self.draft_profiles[p_idx].buttons[b];

                        match self.action_cat {
                            ButtonActionCategory::Mouse => {
                                ui.horizontal_wrapped(|ui| {
                                    for (lbl, target) in [
                                        ("Chuột trái", ButtonBinding::LEFT_CLICK),
                                        ("Chuột phải", ButtonBinding::RIGHT_CLICK),
                                        ("Chuột giữa", ButtonBinding::MIDDLE_CLICK),
                                        ("Back (M4)", ButtonBinding::BACK),
                                        ("Forward (M5)", ButtonBinding::FORWARD),
                                        ("Cuộn lên", ButtonBinding::Special(SpecialAction::ScrollUp)),
                                        ("Cuộn xuống", ButtonBinding::Special(SpecialAction::ScrollDown)),
                                        ("Cuộn ngang trái", ButtonBinding::Special(SpecialAction::TiltLeft)),
                                        ("Cuộn ngang phải", ButtonBinding::Special(SpecialAction::TiltRight)),
                                        ("Tắt nút", ButtonBinding::Special(SpecialAction::Disabled)),
                                    ] {
                                        if pill_choice(ui, lbl, *binding == target) {
                                            *binding = target;
                                        }
                                    }
                                });
                            }
                            ButtonActionCategory::DpiProfile => {
                                ui.horizontal_wrapped(|ui| {
                                    for act in [
                                        SpecialAction::CycleDpi,
                                        SpecialAction::NextDpi,
                                        SpecialAction::PrevDpi,
                                        SpecialAction::DefaultDpi,
                                        SpecialAction::ShiftDpi,
                                        SpecialAction::CycleProfile,
                                        SpecialAction::NextProfile,
                                        SpecialAction::PrevProfile,
                                    ] {
                                        let target = ButtonBinding::Special(act);
                                        if pill_choice(ui, act.label_vi(), *binding == target) {
                                            *binding = target;
                                        }
                                    }
                                });
                            }
                            ButtonActionCategory::Media => {
                                ui.horizontal_wrapped(|ui| {
                                    for (lbl, usage) in [
                                        ("Phát / Tạm dừng", 0x00CDu16),
                                        ("Bài kế tiếp", 0x00B5),
                                        ("Bài trước", 0x00B6),
                                        ("Tắt tiếng (Mute)", 0x00E2),
                                        ("Tăng âm lượng", 0x00E9),
                                        ("Giảm âm lượng", 0x00EA),
                                    ] {
                                        let target = ButtonBinding::Consumer(usage);
                                        if pill_choice(ui, lbl, *binding == target) {
                                            *binding = target;
                                        }
                                    }
                                });
                            }
                            ButtonActionCategory::Keyboard => {
                                let (mut cur_mods, mut cur_key) = match *binding {
                                    ButtonBinding::Keyboard { mods, key } => (mods, key),
                                    _ => (0u8, 0x04u8),
                                };
                                let mut kb_changed = false;
                                ui.horizontal(|ui| {
                                    let mut ctrl = (cur_mods & 0x01) != 0;
                                    let mut shift = (cur_mods & 0x02) != 0;
                                    let mut alt = (cur_mods & 0x04) != 0;
                                    let mut win = (cur_mods & 0x08) != 0;
                                    if ui.checkbox(&mut ctrl, "Ctrl").changed() {
                                        kb_changed = true;
                                    }
                                    if ui.checkbox(&mut shift, "Shift").changed() {
                                        kb_changed = true;
                                    }
                                    if ui.checkbox(&mut alt, "Alt").changed() {
                                        kb_changed = true;
                                    }
                                    if ui.checkbox(&mut win, "Win").changed() {
                                        kb_changed = true;
                                    }
                                    cur_mods = (ctrl as u8)
                                        | ((shift as u8) << 1)
                                        | ((alt as u8) << 2)
                                        | ((win as u8) << 3);
                                });
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    let sel_key_name = crate::profile::hid_key_name(cur_key);
                                    egui::ComboBox::from_id_salt(("hid_key_pick", p_idx, b))
                                    .selected_text(format!("Phím: {}", sel_key_name))
                                    .width(160.0)
                                    .show_ui(ui, |ui| {
                                        for &(code, name) in HID_KEY_CHOICES {
                                            if ui.selectable_value(&mut cur_key, code, name).changed()
                                            {
                                                kb_changed = true;
                                            }
                                        }
                                    });
                                    if ui
                                        .add(
                                            egui::Button::new(sb_text(
                                                "Áp dụng phím tắt",
                                                12.0,
                                                TEXT_ON_WHITE,
                                            ))
                                            .fill(ACCENT_WHITE)
                                            .corner_radius(CornerRadius::same(6)),
                                        )
                                        .clicked()
                                    {
                                        kb_changed = true;
                                    }
                                });
                                if kb_changed {
                                    *binding = ButtonBinding::Keyboard {
                                        mods: cur_mods,
                                        key: cur_key,
                                    };
                                }
                            }
                        }

                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(
                                "Bảo vệ an toàn: luôn giữ ít nhất 1 nút là Chuột trái trước khi lưu vào chuột.",
                            )
                            .size(11.0)
                            .color(TEXT_MUTED),
                        );
                    });
                });
            });
        });
    }

    fn paint_gpx2_studio_mouse(&mut self, ui: &mut egui::Ui, rect: Rect, p_idx: usize) {
        let painter = ui.painter();
        let cx = rect.center().x + 12.0;
        let cy = rect.center().y;

        // Subtle sculpted GPX Superlight 2 silhouette built with smooth rounded shape + tapered waist
        let body = Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(152.0, 290.0));
        // Outer ambient rim
        painter.rect(
            body.expand(2.0),
            CornerRadius::same(76),
            Color32::from_rgb(18, 18, 22),
            Stroke::new(1.0_f32, BORDER_SUBTLE),
            StrokeKind::Outside,
        );
        // Main obsidian shell
        painter.rect(
            body,
            CornerRadius::same(74),
            Color32::from_rgb(28, 28, 35),
            Stroke::new(1.5_f32, BORDER_STRONG),
            StrokeKind::Inside,
        );

        // Button split & palm arch lines
        painter.line_segment(
            [Pos2::new(cx, body.top() + 8.0), Pos2::new(cx, body.top() + 122.0)],
            Stroke::new(1.5_f32, Color32::from_rgb(42, 42, 52)),
        );
        painter.line_segment(
            [
                Pos2::new(body.left() + 8.0, body.top() + 124.0),
                Pos2::new(body.right() - 8.0, body.top() + 124.0),
            ],
            Stroke::new(1.2_f32, Color32::from_rgb(38, 38, 48)),
        );

        // Scroll wheel + milled notches
        let wheel = Rect::from_center_size(Pos2::new(cx, body.top() + 62.0), Vec2::new(20.0, 50.0));
        painter.rect(
            wheel,
            CornerRadius::same(10),
            BG_RECESSED,
            Stroke::new(
                1.5_f32,
                if self.selected_button == 2 {
                    ACCENT_BLUE
                } else {
                    BORDER_STRONG
                },
            ),
            StrokeKind::Inside,
        );
        for dy in [-12.0_f32, -4.0, 4.0, 12.0] {
            painter.line_segment(
                [
                    Pos2::new(cx - 5.0, wheel.center().y + dy),
                    Pos2::new(cx + 5.0, wheel.center().y + dy),
                ],
                Stroke::new(1.2_f32, BORDER_STRONG),
            );
        }

        // Subtle Logitech G emblem at palm
        let g_center = Pos2::new(cx, body.bottom() - 64.0);
        painter.circle_stroke(
            g_center,
            15.0,
            Stroke::new(1.5_f32, BORDER_STRONG),
        );
        painter.circle_filled(g_center, 3.0, ACCENT_BLUE.linear_multiply(0.75));

        // Sculpted side buttons M4 & M5
        let m5_y = cy - 28.0;
        let m4_y = cy + 20.0;
        for (btn_idx, sy) in [(4usize, m5_y), (3usize, m4_y)] {
            let sel = self.selected_button == btn_idx;
            let sr = Rect::from_center_size(Pos2::new(body.left() - 2.0, sy), Vec2::new(8.0, 38.0));
            painter.rect(
                sr,
                CornerRadius::same(4),
                if sel { ACCENT_BLUE } else { BG_CONTROL },
                Stroke::new(1.0_f32, if sel { ACCENT_WHITE } else { BORDER_STRONG }),
                StrokeKind::Outside,
            );
        }

        // 5 interactive hotspots with clean leader lines
        let hotspots: [(usize, Pos2, Pos2, &str); 5] = [
            (
                0,
                Pos2::new(cx - 40.0, body.top() + 56.0),
                Pos2::new(body.left() - 34.0, body.top() + 42.0),
                "1",
            ),
            (
                1,
                Pos2::new(cx + 40.0, body.top() + 56.0),
                Pos2::new(body.right() + 26.0, body.top() + 42.0),
                "2",
            ),
            (
                2,
                Pos2::new(cx, body.top() + 62.0),
                Pos2::new(cx, body.top() - 24.0),
                "3",
            ),
            (
                3,
                Pos2::new(body.left() - 5.0, m4_y),
                Pos2::new(body.left() - 38.0, m4_y + 10.0),
                "4",
            ),
            (
                4,
                Pos2::new(body.left() - 5.0, m5_y),
                Pos2::new(body.left() - 38.0, m5_y - 10.0),
                "5",
            ),
        ];

        for &(btn_idx, anchor, badge_pos, num) in &hotspots {
            let is_sel = self.selected_button == btn_idx;
            painter.line_segment(
                [anchor, badge_pos],
                Stroke::new(
                    1.2_f32,
                    if is_sel {
                        ACCENT_BLUE
                    } else {
                        BORDER_STRONG
                    },
                ),
            );
            painter.circle_filled(
                anchor,
                3.0,
                if is_sel { ACCENT_BLUE } else { TEXT_MUTED },
            );

            let hit = Rect::from_center_size(badge_pos, Vec2::splat(28.0));
            let resp = ui
                .interact(hit, egui::Id::new(("gpx2_btn", p_idx, btn_idx)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                self.selected_button = btn_idx;
            }

            let fill = if is_sel {
                ACCENT_BLUE
            } else if resp.hovered() {
                BG_CONTROL
            } else {
                BG_RECESSED
            };
            let stroke_col = if is_sel {
                ACCENT_WHITE
            } else if resp.hovered() {
                ACCENT_BLUE
            } else {
                BORDER_STRONG
            };
            painter.circle(badge_pos, 12.0, fill, Stroke::new(1.5_f32, stroke_col));
            painter.text(
                badge_pos,
                egui::Align2::CENTER_CENTER,
                num,
                FontId::proportional(12.0),
                TEXT_PRIMARY,
            );
        }
    }

    // =========================================================================
    // VIEW 3: CON LĂN & CHỐNG CUỘN NHẦM (BHOP Hardware Filter + Windows Scroll)
    // =========================================================================
    fn render_view_scroll(&mut self, ui: &mut egui::Ui, actions: &mut Vec<UiOutputAction>) {
        // Card 1: Hardware Anti-Accidental Scroll / BHOP Filter (0x80E0 + Profile byte 37)
        obsidian_card(ui, 18, |ui| {
            let bhop_state = self
                .draft_profiles
                .iter()
                .find(|p| p.slot == self.selected_slot)
                .and_then(|p| p.bhop_timeout_ms);
            ui.horizontal(|ui| {
                ui.label(sb_text("CHỐNG CUỘN NHẦM KHI CHƠI GAME (BHOP)", 11.5, TEXT_MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(ms) = bhop_state {
                        status_pill(
                            ui,
                            &format!("Đang bật • {} ms", ms),
                            ACCENT_BLUE,
                            ACCENT_BLUE_DIM,
                        );
                    } else {
                        status_pill(ui, "Đang tắt", TEXT_MUTED, BG_CONTROL);
                    }
                });
            });
            ui.add_space(12.0);

            if let Some(p_idx) = self
                .draft_profiles
                .iter()
                .position(|p| p.slot == self.selected_slot)
            {
                let mut bhop_enabled = self.draft_profiles[p_idx].bhop_timeout_ms.is_some();
                let mut cur_ms = self.draft_profiles[p_idx].bhop_timeout_ms.unwrap_or(200);
                let mut changed_live = false;

                setting_row(
                    ui,
                    &format!("Lọc nấc cuộn vô tình (Chế độ P{})", self.selected_slot),
                    "Bỏ qua nấc cuộn đơn vô tình khi cầm hoặc nhấc chuột (hữu ích khi gán nhảy vào con lăn trong CS2 / Valorant). Chỉ nhận cuộn khi có nấc thứ hai trong khoảng thời gian đã chọn.",
                    |ui| {
                        if toggle_switch(ui, &mut bhop_enabled) {
                            if bhop_enabled {
                                self.draft_profiles[p_idx].bhop_timeout_ms = Some(cur_ms);
                            } else {
                                self.draft_profiles[p_idx].bhop_timeout_ms = None;
                            }
                            changed_live = true;
                        }
                    },
                );

                if bhop_enabled {
                    ui.add_space(12.0);
                    Frame::new()
                        .fill(BG_RECESSED)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(sb_text(
                                    "Thời gian chờ nấc cuộn thứ hai",
                                    12.5,
                                    TEXT_PRIMARY,
                                ));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!("{} ms", cur_ms))
                                            .monospace()
                                            .strong()
                                            .size(13.0)
                                            .color(ACCENT_BLUE),
                                    );
                                });
                            });
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                for &ms in &[100u16, 200, 300, 400, 500, 600, 800, 1000] {
                                    if pill_choice(ui, &format!("{} ms", ms), cur_ms == ms) {
                                        cur_ms = ms;
                                        self.draft_profiles[p_idx].bhop_timeout_ms = Some(ms);
                                        changed_live = true;
                                    }
                                }
                            });
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(
                                    "Nhấn 'Lưu vào chuột' ở góc trên phải để lưu cứng cài đặt này vào bộ nhớ chuột.",
                                )
                                .size(11.0)
                                .color(TEXT_MUTED),
                            );
                        });
                }

                // If mouse is currently in Software/Host mode, also apply live immediately
                if changed_live
                    && self.snapshot.connected
                    && self.snapshot.supports_bhop
                    && !self.snapshot.onboard_mode
                    && !self.busy
                {
                    actions.push(UiOutputAction::Hw(HwCommand::SetLiveBhop(
                        self.draft_profiles[p_idx].bhop_timeout_ms,
                    )));
                }
            } else {
                ui.label(
                    RichText::new(
                        "Kết nối chuột để bật/tắt tính năng Chống cuộn nhầm (BHOP) lưu trong từng chế độ của chuột.",
                    )
                    .size(12.0)
                    .color(TEXT_MUTED),
                );
            }
        });

        ui.add_space(14.0);

        // Card 2: Windows Scroll Speed (Live OS setting via Win32 SystemParametersInfoW)
        obsidian_card(ui, 18, |ui| {
            ui.label(sb_text("TỐC ĐỘ CUỘN CON LĂN TRÊN WINDOWS", 11.5, TEXT_MUTED));
            ui.add_space(12.0);

            let is_page = self.win_scroll_lines == win32::WHEEL_PAGESCROLL;
            let mut mode_idx = if is_page { 1 } else { 0 };

            setting_row(
                ui,
                "Kiểu cuộn con lăn",
                "Áp dụng ngay lập tức cho trình duyệt, tài liệu và toàn bộ ứng dụng trên Windows",
                |ui| {
                    if segmented_control_compact(
                        ui,
                        &["Cuộn theo dòng", "Cuộn cả trang"],
                        &mut mode_idx,
                        116.0,
                    ) {
                        let next = if mode_idx == 1 {
                            win32::WHEEL_PAGESCROLL
                        } else {
                            3
                        };
                        match win32::set_windows_scroll_lines(next) {
                            Ok(()) => {
                                self.win_scroll_lines = next;
                                self.set_toast(
                                    false,
                                    if mode_idx == 1 {
                                        "Đã bật cuộn từng trang trên Windows".into()
                                    } else {
                                        "Đã chuyển về cuộn 3 dòng mỗi nấc trên Windows".into()
                                    },
                                );
                            }
                            Err(e) => self.set_toast(true, e),
                        }
                    }
                },
            );

            if !is_page {
                ui.add_space(12.0);
                Frame::new()
                    .fill(BG_RECESSED)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let mut lines = self.win_scroll_lines.clamp(1, 20);
                        let mut apply_lines = false;

                        ui.horizontal(|ui| {
                            ui.label(sb_text("Số dòng cuộn mỗi nấc", 12.5, TEXT_PRIMARY));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.allocate_ui_with_layout(
                                    Vec2::new(140.0, 26.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("-").size(13.0).color(TEXT_PRIMARY),
                                                )
                                                .fill(BG_CONTROL)
                                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                                .corner_radius(CornerRadius::same(6))
                                                .min_size(Vec2::new(30.0, 26.0)),
                                            )
                                            .clicked()
                                            && lines > 1
                                        {
                                            lines -= 1;
                                            apply_lines = true;
                                        }

                                        ui.label(
                                            RichText::new(format!("{} dòng", lines))
                                                .monospace()
                                                .strong()
                                                .size(13.0)
                                                .color(ACCENT_BLUE),
                                        );

                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("+").size(13.0).color(TEXT_PRIMARY),
                                                )
                                                .fill(BG_CONTROL)
                                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                                .corner_radius(CornerRadius::same(6))
                                                .min_size(Vec2::new(30.0, 26.0)),
                                            )
                                            .clicked()
                                            && lines < 20
                                        {
                                            lines += 1;
                                            apply_lines = true;
                                        }
                                    },
                                );
                            });
                        });

                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new("Chọn nhanh:")
                                    .size(12.0)
                                    .color(TEXT_SECONDARY),
                            );
                            for &preset in &[1u32, 3, 5, 6, 8, 10, 12] {
                                let lbl = if preset == 3 {
                                    "3 (Mặc định)".to_string()
                                } else {
                                    format!("{} dòng", preset)
                                };
                                if pill_choice(ui, &lbl, lines == preset) {
                                    lines = preset;
                                    apply_lines = true;
                                }
                            }
                        });

                        if apply_lines {
                            match win32::set_windows_scroll_lines(lines) {
                                Ok(()) => {
                                    self.win_scroll_lines = lines;
                                    self.set_toast(
                                        false,
                                        format!("Đã đặt tốc độ cuộn Windows: {} dòng / nấc", lines),
                                    );
                                }
                                Err(e) => self.set_toast(true, e),
                            }
                        }
                    });
            }
        });

        ui.add_space(14.0);

        // Card 3: Quick Middle Click (Scroll Wheel Press) Action
        if let Some(p_idx) = self
            .draft_profiles
            .iter()
            .position(|p| p.slot == self.selected_slot)
        {
            obsidian_card(ui, 18, |ui| {
                ui.horizontal(|ui| {
                    ui.label(sb_text("NÚT NHẤN CON LĂN (CHUỘT GIỮA)", 11.5, TEXT_MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Tùy chỉnh đầy đủ →")
                                        .size(11.5)
                                        .color(ACCENT_BLUE),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.selected_button = 2;
                            self.active_tab = ActiveTab::Buttons;
                        }
                    });
                });
                ui.add_space(8.0);
                let cur_lbl = self.draft_profiles[p_idx].buttons[2].label_vi();
                ui.label(
                    RichText::new(format!("Chức năng hiện tại: {}", cur_lbl))
                        .size(12.5)
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(10.0);
                let binding = &mut self.draft_profiles[p_idx].buttons[2];
                ui.horizontal_wrapped(|ui| {
                    for (lbl, target) in [
                        ("Chuột giữa (Mặc định)", ButtonBinding::MIDDLE_CLICK),
                        ("Phát / Tạm dừng", ButtonBinding::Consumer(0x00CD)),
                        ("Tắt tiếng (Mute)", ButtonBinding::Consumer(0x00E2)),
                        ("Chuyển vòng DPI", ButtonBinding::Special(SpecialAction::CycleDpi)),
                        ("Tắt nút", ButtonBinding::Special(SpecialAction::Disabled)),
                    ] {
                        if pill_choice(ui, lbl, *binding == target) {
                            *binding = target;
                        }
                    }
                });
            });
        }
    }

    // =========================================================================
    // VIEW 4: THIẾT BỊ & HỆ THỐNG (Gaming Surface, Onboard, Sleep, Tray, Backup)
    // =========================================================================
    fn render_view_device_system(&mut self, ui: &mut egui::Ui, actions: &mut Vec<UiOutputAction>) {
        // Card 1: Sensor Surface Mode, LIGHTFORCE info, Onboard Memory & Sleep
        obsidian_card(ui, 18, |ui| {
            ui.label(sb_text("CẢM BIẾN & PHẦN CỨNG CHUỘT", 11.5, TEXT_MUTED));
            ui.add_space(12.0);

            if let Some(surface_mode) = self.snapshot.surface_mode {
                setting_row(
                    ui,
                    "Chế độ bề mặt di chuột (Gaming Surface)",
                    "Tối ưu mắt đọc theo bề mặt lót chuột (vải, nhựa cứng hoặc kính) — áp dụng ngay lập tức",
                    |ui| {
                        let mut cur = match surface_mode {
                            SurfaceMode::Auto => 0,
                            SurfaceMode::On => 1,
                            SurfaceMode::Off => 2,
                        };
                        if segmented_control_compact(
                            ui,
                            &["Tự động", "Bật", "Tắt"],
                            &mut cur,
                            68.0,
                        ) && !self.busy
                        {
                            let target = match cur {
                                0 => SurfaceMode::Auto,
                                1 => SurfaceMode::On,
                                _ => SurfaceMode::Off,
                            };
                            actions.push(UiOutputAction::Hw(HwCommand::SetSurfaceMode(target)));
                        }
                    },
                );

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(10.0);
            }

            // Honest, plain-Vietnamese status row for LIGHTFORCE switches
            setting_row(
                ui,
                "Công tắc quang-cơ LIGHTFORCE",
                "Hoạt động tự động theo firmware chuột. Tùy chọn chuyển sâu Hybrid / Optical Only là kênh nội bộ đóng của Logitech nên chỉ đổi được trong G HUB.",
                |ui| {
                    ui.allocate_ui_with_layout(
                        Vec2::new(118.0, 26.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            status_pill(ui, "Firmware quản lý", TEXT_SECONDARY, BG_CONTROL);
                        },
                    );
                },
            );

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(10.0);

            setting_row(
                ui,
                "Lưu cấu hình trong bộ nhớ chuột",
                "Chuột tự nhớ DPI, tần số phản hồi, chống cuộn nhầm và phím bấm — tắt app vẫn giữ nguyên",
                |ui| {
                    let mut oob = self.snapshot.onboard_mode;
                    if toggle_switch(ui, &mut oob) && !self.busy {
                        actions.push(UiOutputAction::Hw(HwCommand::SetOnboardMode(oob)));
                    }
                },
            );

            if let Some(p_idx) = self
                .draft_profiles
                .iter()
                .position(|p| p.slot == self.selected_slot)
            {
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(10.0);
                let prof = &mut self.draft_profiles[p_idx];
                setting_row(
                    ui,
                    &format!("Tự nghỉ tiết kiệm pin (Chế độ P{})", prof.slot),
                    "Tự giảm công suất hoặc vào chế độ ngủ sâu khi không di chuyển chuột",
                    |ui| {
                        ui.allocate_ui_with_layout(
                            Vec2::new(244.0, 28.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.label(RichText::new("Nghỉ nhẹ:").size(12.0).color(TEXT_SECONDARY));
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut prof.power_save_sec)
                                            .range(10..=600)
                                            .speed(5)
                                            .suffix(" s"),
                                    )
                                    .changed()
                                    && prof.power_off_sec < prof.power_save_sec.max(60)
                                {
                                    prof.power_off_sec = prof.power_save_sec.max(60);
                                }
                                ui.add_space(10.0);
                                ui.label(RichText::new("Ngủ sâu:").size(12.0).color(TEXT_SECONDARY));
                                let min_deep = prof.power_save_sec.max(60);
                                ui.add(
                                    egui::DragValue::new(&mut prof.power_off_sec)
                                        .range(min_deep..=1800)
                                        .speed(10)
                                        .suffix(" s"),
                                );
                            },
                        );
                    },
                );
            }
        });

        ui.add_space(14.0);

        // Card 2: System Tray & Windows Startup
        obsidian_card(ui, 18, |ui| {
            ui.label(sb_text("KHAY HỆ THỐNG & WINDOWS", 11.5, TEXT_MUTED));
            ui.add_space(12.0);

            setting_row(
                ui,
                "Thu gọn xuống khay hệ thống khi đóng cửa sổ",
                "Hiển thị % pin trực tiếp trên thanh Taskbar, không tốn CPU/GPU khi ẩn cửa sổ",
                |ui| {
                    let mut min_tray = self.config.minimize_to_tray;
                    if toggle_switch(ui, &mut min_tray) {
                        self.config.minimize_to_tray = min_tray;
                        let _ = config::save_config(&self.config);
                    }
                },
            );

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(10.0);

            setting_row(
                ui,
                "Khởi động cùng Windows",
                "Tự động chạy thu gọn ở khay hệ thống khi bật máy tính",
                |ui| {
                    let mut auto = self.autostart_enabled;
                    if toggle_switch(ui, &mut auto) {
                        match win32::set_autostart(auto) {
                            Ok(()) => {
                                self.autostart_enabled = auto;
                                self.set_toast(
                                    false,
                                    if auto {
                                        "Đã bật khởi động cùng Windows".into()
                                    } else {
                                        "Đã tắt khởi động cùng Windows".into()
                                    },
                                );
                            }
                            Err(e) => self.set_toast(true, e),
                        }
                    }
                },
            );
        });

        ui.add_space(14.0);

        // Card 3: Backup, Export/Import & Technical Info
        obsidian_card(ui, 18, |ui| {
            ui.label(sb_text("SAO LƯU & KHÔI PHỤC", 11.5, TEXT_MUTED));
            ui.add_space(10.0);

            if let Some(bpath) = &self.snapshot.factory_backup_path {
                ui.label(
                    RichText::new(format!(
                        "Bản sao lưu gốc đã lưu an toàn tại: {}",
                        config::display_safe_path(bpath)
                    ))
                    .size(11.5)
                    .color(STATUS_GREEN),
                );
                ui.add_space(8.0);
            }

            let export_path = config::app_data_dir()
                .join("profiles")
                .join(format!("profile_{}.json", self.selected_slot));

            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !self.draft_profiles.is_empty(),
                        egui::Button::new(
                            RichText::new("Xuất cấu hình (.json)")
                                .size(12.0)
                                .color(TEXT_PRIMARY),
                        )
                        .fill(BG_CONTROL)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(146.0, 32.0)),
                    )
                    .clicked()
                {
                    if let Some(prof) = self
                        .draft_profiles
                        .iter()
                        .find(|p| p.slot == self.selected_slot)
                    {
                        let idx = (self.selected_slot as usize).saturating_sub(1).min(4);
                        match config::export_profile_to_file(
                            &export_path,
                            &self.config.profile_names[idx],
                            prof,
                        ) {
                            Ok(()) => self.set_toast(
                                false,
                                format!(
                                    "Đã xuất cấu hình ra {}",
                                    config::display_safe_path(&export_path)
                                ),
                            ),
                            Err(e) => self.set_toast(true, e),
                        }
                    }
                }

                if ui
                    .add_enabled(
                        export_path.exists() && !self.draft_profiles.is_empty(),
                        egui::Button::new(
                            RichText::new("Nhập cấu hình (.json)")
                                .size(12.0)
                                .color(TEXT_PRIMARY),
                        )
                        .fill(BG_CONTROL)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(146.0, 32.0)),
                    )
                    .clicked()
                {
                    match config::import_profile_from_file(&export_path) {
                        Ok(imp) => {
                            if let Some(target) = self
                                .draft_profiles
                                .iter_mut()
                                .find(|p| p.slot == self.selected_slot)
                            {
                                let orig_raw = target.raw.clone();
                                let slot = target.slot;
                                *target = imp.profile;
                                target.slot = slot;
                                if orig_raw.len() == 255 {
                                    target.raw = orig_raw;
                                }
                                let idx = (slot as usize).saturating_sub(1).min(4);
                                self.config.profile_names[idx] = imp.name;
                                let _ = config::save_config(&self.config);
                                self.set_toast(
                                    false,
                                    "Đã nhập cấu hình từ tệp JSON (nhấn Lưu vào chuột để áp dụng)".into(),
                                );
                            }
                        }
                        Err(e) => self.set_toast(true, e),
                    }
                }

                if ui
                    .add_enabled(
                        self.snapshot.rom_profile_raw.is_some() && !self.draft_profiles.is_empty(),
                        egui::Button::new(
                            RichText::new("Đặt lại mặc định")
                                .size(12.0)
                                .color(TEXT_PRIMARY),
                        )
                        .fill(BG_CONTROL)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(136.0, 32.0)),
                    )
                    .clicked()
                {
                    if let Some(rom) = self.snapshot.rom_profile_raw.clone() {
                        if let Ok(mut fp) = OnboardProfile::from_bytes(self.selected_slot, rom) {
                            fp.slot = self.selected_slot;
                            if let Some(target) = self
                                .draft_profiles
                                .iter_mut()
                                .find(|p| p.slot == self.selected_slot)
                            {
                                *target = fp;
                                self.set_toast(
                                    false,
                                    format!(
                                        "Đã đặt lại mặc định cho Chế độ P{} (nhấn Lưu vào chuột để áp dụng)",
                                        self.selected_slot
                                    ),
                                );
                            }
                        }
                    }
                }

                if self.confirm_restore_factory.is_some() {
                    if ui
                        .add_enabled(
                            !self.busy && self.snapshot.factory_backup_path.is_some(),
                            egui::Button::new(sb_text(
                                "Xác nhận khôi phục?",
                                12.0,
                                TEXT_PRIMARY,
                            ))
                            .fill(STATUS_RED)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(7))
                            .min_size(Vec2::new(152.0, 32.0)),
                        )
                        .clicked()
                    {
                        self.confirm_restore_factory = None;
                        actions.push(UiOutputAction::Hw(HwCommand::RestoreFactoryAll));
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Hủy").size(12.0).color(TEXT_SECONDARY))
                                .fill(BG_CONTROL)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(7))
                                .min_size(Vec2::new(56.0, 32.0)),
                        )
                        .clicked()
                    {
                        self.confirm_restore_factory = None;
                    }
                } else if ui
                    .add_enabled(
                        !self.busy && self.snapshot.factory_backup_path.is_some(),
                        egui::Button::new(
                            RichText::new("Khôi phục bản sao lưu gốc")
                                .size(12.0)
                                .color(STATUS_AMBER),
                        )
                        .fill(STATUS_AMBER_DIM)
                        .stroke(Stroke::new(1.0_f32, STATUS_AMBER.linear_multiply(0.5)))
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(172.0, 32.0)),
                    )
                    .clicked()
                {
                    self.confirm_restore_factory = Some(Instant::now());
                }
            });

            ui.add_space(10.0);
            ui.collapsing("Thông tin kỹ thuật (Nâng cao)", |ui| {
                ui.label(
                    RichText::new(format!(
                        "Thiết bị: {} ({}) | Mã thiết bị: {} | USB PID: 0x{:04X} | Wireless PID: 0x{:04X}",
                        self.snapshot.display_name,
                        self.snapshot.raw_name,
                        self.snapshot.unit_id,
                        self.snapshot.wired_pid,
                        self.snapshot.wireless_pid
                    ))
                    .monospace()
                    .size(11.0)
                    .color(TEXT_MUTED),
                );
                ui.label(
                    RichText::new(format!(
                        "Firmware: {} | HID++ v{}.{} | Features: {} | Transport PID: 0x{:04X}",
                        self.snapshot.fw_label,
                        self.snapshot.protocol_major,
                        self.snapshot.protocol_minor,
                        self.snapshot.feature_count,
                        self.snapshot.transport_pid
                    ))
                    .monospace()
                    .size(11.0)
                    .color(TEXT_MUTED),
                );
                if let Some((s0, s1)) = self.snapshot.mode_status_raw {
                    let (c0, c1) = self.snapshot.mode_config_raw.unwrap_or((0, 0));
                    ui.label(
                        RichText::new(format!(
                            "Gaming Surface (0x8090): {:?} | status=({:02X}, {:02X}) cfg=({:02X}, {:02X}) | BHOP (0x80E0): live={:?}",
                            self.snapshot.surface_mode,
                            s0,
                            s1,
                            c0,
                            c1,
                            self.snapshot.live_bhop_timeout_ms
                        ))
                        .monospace()
                        .size(11.0)
                        .color(TEXT_MUTED),
                    );
                }
                if !self.snapshot.sector_crcs.is_empty() {
                    let crc_str: Vec<String> = self
                        .snapshot
                        .sector_crcs
                        .iter()
                        .map(|(sec, crc, ok)| {
                            format!(
                                "0x{:04X}:0x{:04X}({})",
                                sec,
                                crc,
                                if *ok { "OK" } else { "BAD" }
                            )
                        })
                        .collect();
                    ui.label(
                        RichText::new(format!("CRC16 bộ nhớ: {}", crc_str.join("  ")))
                            .monospace()
                            .size(11.0)
                            .color(TEXT_MUTED),
                    );
                }
            });
        });
    }

    // =========================================================================
    // FOOTER STATUS STRIP
    // =========================================================================
    fn render_footer(
        &mut self,
        ui: &mut egui::Ui,
        is_dirty: bool,
        actions: &mut Vec<UiOutputAction>,
    ) {
        ui.horizontal(|ui| {
            if let Some((is_err, msg, _)) = &self.toast {
                let col = if *is_err { STATUS_RED } else { STATUS_GREEN };
                ui.label(sb_text(msg, 12.0, col));
            } else if is_dirty {
                ui.label(
                    RichText::new(
                        "Bạn có thay đổi chưa lưu — nhấn 'Lưu vào chuột' ở góc trên phải để áp dụng.",
                    )
                    .size(11.5)
                    .color(STATUS_AMBER),
                );
            } else {
                ui.label(
                    RichText::new("LogiLite • Kết nối trực tiếp • Không chạy dịch vụ nền")
                        .size(11.0)
                        .color(TEXT_MUTED),
                );
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("Thoát hẳn").size(11.5).color(STATUS_RED))
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::new(1.0_f32, STATUS_RED.linear_multiply(0.45)))
                            .corner_radius(CornerRadius::same(6)),
                    )
                    .clicked()
                {
                    actions.push(UiOutputAction::QuitApp);
                }
            });
        });
    }
}

// =============================================================================
// REUSABLE OBSIDIAN STUDIO WIDGETS & HELPERS
// =============================================================================

fn sb_text(s: &str, size: f32, color: Color32) -> RichText {
    RichText::new(s)
        .family(FontFamily::Name("semibold".into()))
        .size(size)
        .color(color)
}

fn obsidian_card<R>(ui: &mut egui::Ui, pad: i8, add_contents: impl FnOnce(&mut egui::Ui) -> R) {
    Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(pad))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui)
        });
}

fn status_pill(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) {
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, fg.linear_multiply(0.45)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(sb_text(text, 11.0, fg));
        });
}

fn setting_row(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    right_ctrl: impl FnOnce(&mut egui::Ui),
) {
    let row_w = ui.available_width();
    let text_max_w = (row_w - 270.0).max(240.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_max_width(text_max_w);
            ui.label(sb_text(title, 13.0, TEXT_PRIMARY));
            ui.add_space(2.0);
            ui.add(
                egui::Label::new(RichText::new(subtitle).size(11.5).color(TEXT_SECONDARY)).wrap(),
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            right_ctrl(ui);
        });
    });
}

fn pill_choice(ui: &mut egui::Ui, label: &str, selected: bool) -> bool {
    ui.add(
        egui::Button::new(if selected {
            sb_text(label, 12.0, TEXT_ON_WHITE)
        } else {
            RichText::new(label).size(12.0).color(TEXT_PRIMARY)
        })
        .fill(if selected { ACCENT_WHITE } else { BG_CONTROL })
        .stroke(Stroke::new(
            1.0_f32,
            if selected {
                ACCENT_WHITE
            } else {
                BORDER_SUBTLE
            },
        ))
        .corner_radius(CornerRadius::same(6))
        .min_size(Vec2::new(72.0, 30.0)),
    )
    .clicked()
}

/// Compact right-aligned segmented control that tightly hugs its buttons in LTR order.
fn segmented_control_compact(
    ui: &mut egui::Ui,
    labels: &[&str],
    selected: &mut usize,
    item_w: f32,
) -> bool {
    let mut changed = false;
    let n = labels.len().max(1) as f32;
    let inner_w = n * item_w + (n - 1.0) * 4.0;
    Frame::new()
        .fill(BG_RECESSED)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(inner_w, 28.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (i, &lbl) in labels.iter().enumerate() {
                        let is_act = *selected == i;
                        let fill = if is_act {
                            ACCENT_WHITE
                        } else {
                            Color32::TRANSPARENT
                        };
                        let fg = if is_act {
                            TEXT_ON_WHITE
                        } else {
                            TEXT_SECONDARY
                        };
                        let btn = egui::Button::new(if is_act {
                            sb_text(lbl, 12.0, fg)
                        } else {
                            RichText::new(lbl).size(12.0).color(fg)
                        })
                        .fill(fill)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(6))
                        .min_size(Vec2::new(item_w, 28.0));
                        if ui
                            .add(btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                            && !is_act
                        {
                            *selected = i;
                            changed = true;
                        }
                    }
                },
            );
        });
    changed
}

/// Recessed segmented control pill bar matching the Figma `SegmentedControl` token spec.
/// Always forces Left-to-Right layout internally so items never reverse inside `right_to_left` rows.
fn segmented_control(
    ui: &mut egui::Ui,
    labels: &[&str],
    selected: &mut usize,
    enabled_mask: Option<u16>,
    stretch_full: bool,
) -> bool {
    let mut changed = false;
    Frame::new()
        .fill(BG_RECESSED)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            let n = labels.len().max(1) as f32;
            let avail = ui.available_width();
            let stretch = stretch_full && avail > n * 48.0 && n >= 2.0;
            let item_w = if stretch {
                ((avail - (n - 1.0) * 4.0) / n).floor().max(36.0)
            } else {
                0.0
            };

            ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (i, &lbl) in labels.iter().enumerate() {
                    let is_en = enabled_mask
                        .map(|m| (m & (1u16 << i)) != 0)
                        .unwrap_or(true);
                    let is_act = *selected == i;
                    let fill = if is_act {
                        ACCENT_WHITE
                    } else {
                        Color32::TRANSPARENT
                    };
                    let fg = if is_act {
                        TEXT_ON_WHITE
                    } else if is_en {
                        TEXT_SECONDARY
                    } else {
                        TEXT_MUTED
                    };
                    let mut btn = egui::Button::new(if is_act {
                        sb_text(lbl, 12.0, fg)
                    } else {
                        RichText::new(lbl).size(12.0).color(fg)
                    })
                    .fill(fill)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(6));
                    if stretch {
                        btn = btn.min_size(Vec2::new(item_w, 28.0));
                    } else {
                        btn = btn.min_size(Vec2::new(68.0, 28.0));
                    }
                    if ui
                        .add_enabled(is_en, btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                        && !is_act
                    {
                        *selected = i;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Custom-painted 38x20 pill toggle switch.
fn toggle_switch(ui: &mut egui::Ui, on: &mut bool) -> bool {
    let size = Vec2::new(38.0, 20.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let clicked = resp.clicked();
    if clicked {
        *on = !*on;
    }

    let bg = if *on { ACCENT_BLUE } else { BG_CONTROL };
    let border = if resp.hovered() || *on {
        ACCENT_BLUE
    } else {
        BORDER_STRONG
    };
    ui.painter()
        .rect(rect, CornerRadius::same(10), bg, Stroke::new(1.0_f32, border), StrokeKind::Inside);

    let thumb_x = if *on {
        rect.right() - 10.0
    } else {
        rect.left() + 10.0
    };
    ui.painter().circle_filled(
        Pos2::new(thumb_x, rect.center().y),
        7.0,
        TEXT_PRIMARY,
    );
    clicked
}

/// Custom-painted logarithmic DPI slider (`100..=44000`) snapped to HERO 2 step sizes.
fn precision_dpi_slider(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash,
    axis_label: Option<&str>,
    dpi: &mut u16,
    ranges: &[DpiRange],
) -> bool {
    let mut changed = false;
    if let Some(lbl) = axis_label {
        ui.horizontal(|ui| {
            ui.label(sb_text(lbl, 11.5, TEXT_SECONDARY));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut val = *dpi;
                let step = dpi_step_at(val, ranges);
                if ui
                    .add(
                        egui::DragValue::new(&mut val)
                            .range(100..=44000)
                            .speed(step.max(5) as f64)
                            .suffix(" DPI"),
                    )
                    .changed()
                {
                    let snapped = snap_dpi(val, ranges);
                    if snapped != *dpi {
                        *dpi = snapped;
                        changed = true;
                    }
                }
            });
        });
        ui.add_space(4.0);
    }

    let min_log = 100.0_f32.ln();
    let max_log = 44000.0_f32.ln();

    let (track_wrap, resp) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 22.0),
        Sense::click_and_drag(),
    );
    let _ = ui.interact(track_wrap, egui::Id::new(id_salt), Sense::hover());

    let track_rect = Rect::from_center_size(
        track_wrap.center(),
        Vec2::new((track_wrap.width() - 16.0).max(40.0), 6.0),
    );

    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - track_rect.left()) / track_rect.width()).clamp(0.0, 1.0);
            let raw = (min_log + t * (max_log - min_log)).exp().round() as u16;
            let snapped = snap_dpi(raw, ranges);
            if snapped != *dpi {
                *dpi = snapped;
                changed = true;
            }
        }
    }

    let t = (((*dpi as f32).clamp(100.0, 44000.0).ln() - min_log) / (max_log - min_log))
        .clamp(0.0, 1.0);
    let handle_x = track_rect.left() + t * track_rect.width();

    let painter = ui.painter();
    painter.rect_filled(track_rect, CornerRadius::same(3), BG_CONTROL);
    let fill_rect = Rect::from_min_max(
        track_rect.min,
        Pos2::new(handle_x, track_rect.max.y),
    );
    painter.rect_filled(fill_rect, CornerRadius::same(3), ACCENT_BLUE);

    let handle_center = Pos2::new(handle_x, track_rect.center().y);
    painter.circle(
        handle_center,
        if resp.hovered() || resp.dragged() { 8.5 } else { 7.5 },
        ACCENT_WHITE,
        Stroke::new(2.0_f32, ACCENT_BLUE),
    );

    // Scale labels underneath placed at exact logarithmic coordinates
    let (tick_rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 16.0), Sense::hover());
    for &(val, t_lbl) in &[
        (100.0_f32, "100"),
        (400.0, "400"),
        (800.0, "800"),
        (1600.0, "1600"),
        (3200.0, "3200"),
        (10000.0, "10000"),
        (44000.0, "44000"),
    ] {
        let tf = ((val.ln() - min_log) / (max_log - min_log)).clamp(0.0, 1.0);
        let tx = track_rect.left() + tf * track_rect.width();
        let align = if val <= 100.0 {
            egui::Align2::LEFT_TOP
        } else if val >= 44000.0 {
            egui::Align2::RIGHT_TOP
        } else {
            egui::Align2::CENTER_TOP
        };
        ui.painter().text(
            Pos2::new(tx, tick_rect.top() + 2.0),
            align,
            t_lbl,
            FontId::monospace(10.0),
            TEXT_MUTED,
        );
    }

    changed
}

fn cached_font_definitions() -> &'static FontDefinitions {
    static FONTS: OnceLock<FontDefinitions> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut fonts = FontDefinitions::empty();

        let has_segoe = if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
            fonts
                .font_data
                .insert("segoe_ui".into(), Arc::new(FontData::from_owned(bytes)));
            true
        } else {
            false
        };

        let has_segoe_sb = if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\seguisb.ttf") {
            fonts
                .font_data
                .insert("segoe_ui_sb".into(), Arc::new(FontData::from_owned(bytes)));
            true
        } else {
            false
        };

        let has_consolas = if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
            fonts
                .font_data
                .insert("consolas".into(), Arc::new(FontData::from_owned(bytes)));
            true
        } else {
            false
        };

        let mut prop = Vec::new();
        if has_segoe {
            prop.push("segoe_ui".into());
        }
        if has_consolas {
            prop.push("consolas".into());
        }
        fonts.families.insert(FontFamily::Proportional, prop);

        let mut sb = Vec::new();
        if has_segoe_sb {
            sb.push("segoe_ui_sb".into());
        }
        if has_segoe {
            sb.push("segoe_ui".into());
        }
        fonts
            .families
            .insert(FontFamily::Name("semibold".into()), sb);

        let mut mono = Vec::new();
        if has_consolas {
            mono.push("consolas".into());
        }
        if has_segoe {
            mono.push("segoe_ui".into());
        }
        fonts.families.insert(FontFamily::Monospace, mono);

        fonts
    })
}

pub fn configure_fonts_and_style(ctx: &egui::Context) {
    ctx.set_fonts(cached_font_definitions().clone());

    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_CANVAS;
    visuals.panel_fill = BG_CANVAS;
    visuals.extreme_bg_color = BG_RECESSED;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_SECONDARY);
    visuals.widgets.inactive.bg_fill = BG_CONTROL;
    visuals.widgets.inactive.weak_bg_fill = BG_CONTROL;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(38, 38, 46);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    visuals.widgets.active.bg_fill = ACCENT_BLUE_DIM;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT_BLUE);
    visuals.selection.bg_fill = ACCENT_BLUE_DIM;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_BLUE);
    ctx.set_visuals(visuals);
}
