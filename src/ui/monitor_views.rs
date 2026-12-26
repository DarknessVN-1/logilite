use super::theme::*;
use super::widgets::*;
use super::{AppUiState, UiOutputAction};
use crate::monitor::picture::{
    preset_label, MonitorSetting, PictureLocks, COLOR_TEMPS, COLOR_TEMP_USER, CROSSHAIRS,
    MAX_PERCENT, PRESETS, PROFILE_DAILY, PROFILE_NAMES,
};
use crate::monitor::tone::MAX_SOFT_DIM;
use crate::monitor::worker::MonitorCommand;
use egui::{Align, Layout};
use std::time::{Duration, Instant};

const RESTORE_CONFIRM_WINDOW: Duration = Duration::from_secs(6);
const VALUE_LABEL_WIDTH: f32 = 44.0;
const SLIDER_LABEL_WIDTH: f32 = 118.0;

type SliderSetting = fn(u8) -> MonitorSetting;

fn send(state: &mut AppUiState, actions: &mut Vec<UiOutputAction>, setting: MonitorSetting) {
    setting.store_in(&mut state.mon_draft);
    state.mon_edited_at = Some(Instant::now());
    actions.push(UiOutputAction::Monitor(MonitorCommand::Set(setting)));
}

fn divider(ui: &mut egui::Ui) {
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);
}

fn slider_row(ui: &mut egui::Ui, enabled: bool, label: &str, value: u8, max: u8) -> Option<u8> {
    let mut next = f32::from(value);
    let changed = ui
        .add_enabled_ui(enabled, |ui| {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(SLIDER_LABEL_WIDTH, CONTROL_HEIGHT),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_min_width(SLIDER_LABEL_WIDTH);
                        ui.label(plain_text(label, 13.0, TEXT_SECONDARY));
                    },
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(VALUE_LABEL_WIDTH, CONTROL_HEIGHT),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.set_min_width(VALUE_LABEL_WIDTH);
                            ui.label(sb_text(&value.to_string(), 14.0, TEXT_PRIMARY));
                        },
                    );
                    machined_fader(ui, label, &mut next, 0.0..=f32::from(max), 1.0)
                })
                .inner
            })
            .inner
        })
        .inner;
    changed.then_some(next.round() as u8)
}

fn render_notice(state: &AppUiState, ui: &mut egui::Ui) {
    let notice = if !state.mon_snap.connected {
        Some("Chưa kết nối được màn hình ASUS. Bật màn hình, kiểm tra DDC/CI trong menu OSD Setup rồi nhấn Đọc lại.")
    } else if state.mon_draft.hdr {
        Some("Màn hình đang ở HDR nên tự khóa các mục hình ảnh. Tắt HDR trong Windows để chỉnh.")
    } else {
        None
    };
    if let Some(text) = notice {
        industrial_card(ui, 14, |ui| {
            ui.label(plain_text(text, 13.0, STATUS_AMBER));
        });
        ui.add_space(10.0);
    }
}

fn can_edit_picture(state: &AppUiState) -> bool {
    state.mon_snap.connected && !state.mon_draft.hdr && !state.busy_monitor_blocks_input()
}

pub fn render_picture(
    state: &mut AppUiState,
    ui: &mut egui::Ui,
    actions: &mut Vec<UiOutputAction>,
) {
    render_notice(state, ui);
    let enabled = can_edit_picture(state);
    let locks = PictureLocks::for_preset(state.mon_draft.picture.preset);

    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Chế độ GameVisual"));
        ui.label(plain_text(
            "Màn hình nhớ riêng thiết lập của từng chế độ.",
            12.5,
            TEXT_MUTED,
        ));
        ui.add_space(8.0);
        ui.add_enabled_ui(enabled, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (preset, label) in PRESETS {
                    let active = state.mon_draft.picture.preset == preset;
                    if choice_chip(ui, label, active) && !active {
                        send(state, actions, MonitorSetting::Preset(preset));
                    }
                }
            });
        });
    });
    ui.add_space(10.0);

    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Ánh sáng"));
        ui.add_space(6.0);
        let picture = state.mon_draft.picture;
        if let Some(v) = slider_row(
            ui,
            enabled && state.mon_draft.blue_light == 0,
            "Độ sáng",
            picture.brightness,
            MAX_PERCENT,
        ) {
            send(state, actions, MonitorSetting::Brightness(v));
        }
        if let Some(v) = slider_row(ui, enabled, "Tương phản", picture.contrast, MAX_PERCENT) {
            send(state, actions, MonitorSetting::Contrast(v));
        }
        divider(ui);
        ui.add_enabled_ui(enabled, |ui| {
            setting_row(
                ui,
                "Tương phản động (ASCR)",
                "Tự đổi độ sáng đèn nền theo cảnh. Nên tắt khi chơi game.",
                |ui| {
                    let mut ascr = picture.ascr;
                    if hardware_toggle(ui, &mut ascr) {
                        send(state, actions, MonitorSetting::Ascr(ascr));
                    }
                },
            );
        });
    });
    ui.add_space(10.0);

    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Màu sắc"));
        ui.add_space(6.0);
        let picture = state.mon_draft.picture;
        if let Some(v) = slider_row(
            ui,
            enabled && !locks.saturation,
            "Độ bão hòa",
            picture.saturation,
            MAX_PERCENT,
        ) {
            send(state, actions, MonitorSetting::Saturation(v));
        }
        if locks.saturation {
            ui.label(plain_text(
                &format!("Chế độ {} khóa độ bão hòa.", preset_label(picture.preset)),
                12.5,
                TEXT_MUTED,
            ));
        }
        divider(ui);
        ui.add_enabled_ui(enabled && !locks.color_temp, |ui| {
            ui.horizontal(|ui| {
                ui.label(sb_text("Nhiệt màu", 13.0, TEXT_PRIMARY));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let labels = COLOR_TEMPS.map(|(_, label)| label);
                    let mut idx = COLOR_TEMPS
                        .iter()
                        .position(|(id, _)| *id == picture.color_temp)
                        .unwrap_or(usize::MAX);
                    if segmented_bar(ui, &labels, &mut idx, 90.0) {
                        send(
                            state,
                            actions,
                            MonitorSetting::ColorTemp(COLOR_TEMPS[idx].0),
                        );
                    }
                });
            });
        });
        if picture.color_temp == COLOR_TEMP_USER && !locks.color_temp {
            ui.add_space(4.0);
            let gains: [(&str, SliderSetting); 3] = [
                ("Kênh đỏ", MonitorSetting::RedGain),
                ("Kênh xanh lá", MonitorSetting::GreenGain),
                ("Kênh xanh dương", MonitorSetting::BlueGain),
            ];
            for (channel, (label, setting)) in gains.into_iter().enumerate() {
                if let Some(v) =
                    slider_row(ui, enabled, label, picture.rgb_gain[channel], MAX_PERCENT)
                {
                    send(state, actions, setting(v));
                }
            }
        }
        divider(ui);
        ui.add_enabled_ui(enabled, |ui| {
            setting_row(
                ui,
                "Lọc ánh sáng xanh",
                "Khi bật, màn hình tự chuyển sang chế độ Racing và khóa độ sáng.",
                |ui| {
                    let mut level = usize::from(state.mon_draft.blue_light);
                    if segmented_bar(ui, &["Tắt", "1", "2", "3", "4"], &mut level, 36.0) {
                        send(state, actions, MonitorSetting::BlueLight(level as u8));
                    }
                },
            );
        });
    });
    ui.add_space(10.0);
    render_soft_tone(state, ui, actions, enabled);
}

fn render_soft_tone(
    state: &mut AppUiState,
    ui: &mut egui::Ui,
    actions: &mut Vec<UiOutputAction>,
    enabled: bool,
) {
    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Đường cong màu của LogiLite"));
        ui.label(plain_text(
            "Chạy trên card đồ họa, màn hình không có sẵn. Tự gỡ khi thoát hẳn LogiLite.",
            12.5,
            TEXT_MUTED,
        ));
        ui.add_space(6.0);
        let tone = state.mon_draft.picture.tone;
        let rows: [(&str, &str, u8, u8, SliderSetting); 3] = [
            (
                "Soi góc tối",
                "Nâng vùng tối nhưng giữ nguyên màu đen, khác với Shadow Boost.",
                tone.shadow,
                MAX_PERCENT,
                MonitorSetting::SoftShadow,
            ),
            (
                "Độ sâu màu",
                "Hạ vùng trung gian để phim có khối và màu đậm hơn.",
                tone.depth,
                MAX_PERCENT,
                MonitorSetting::SoftDepth,
            ),
            (
                "Giảm sáng thêm",
                "Tối hơn cả mức 0 của màn hình, hợp dùng ban đêm.",
                tone.dim,
                MAX_SOFT_DIM,
                MonitorSetting::SoftDim,
            ),
        ];
        for (label, desc, value, max, setting) in rows {
            if let Some(v) = slider_row(ui, enabled, label, value, max) {
                send(state, actions, setting(v));
            }
            ui.label(plain_text(desc, 12.5, TEXT_MUTED));
            ui.add_space(4.0);
        }
    });
}

pub fn render_gaming(state: &mut AppUiState, ui: &mut egui::Ui, actions: &mut Vec<UiOutputAction>) {
    render_notice(state, ui);
    let enabled = can_edit_picture(state);
    let locks = PictureLocks::for_preset(state.mon_draft.picture.preset);

    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Chuyển động"));
        ui.add_space(8.0);
        let (now, best) = (state.mon_snap.refresh_hz, state.mon_snap.max_refresh_hz);
        let desc = if now < best {
            format!(
                "Màn hình chạy được {} Hz. Đổi trong Cài đặt Windows, Màn hình, Nâng cao.",
                best
            )
        } else {
            "Đang ở mức cao nhất của cổng kết nối này.".to_string()
        };
        setting_row(ui, "Tần số quét", &desc, |ui| {
            if now < best {
                status_badge(ui, &format!("{} Hz", now), STATUS_AMBER, STATUS_AMBER_DIM);
            } else {
                status_badge(ui, &format!("{} Hz", now), STATUS_GREEN, STATUS_GREEN_DIM);
            }
        });
        divider(ui);
        setting_row(
            ui,
            "Đồng bộ khung hình (VRR)",
            "FreeSync và G-SYNC Compatible. Đổi trong menu của màn hình.",
            |ui| {
                let label = if state.mon_draft.vrr {
                    "Đang bật"
                } else {
                    "Đang tắt"
                };
                status_badge(ui, label, TEXT_SECONDARY, BG_CONTROL);
            },
        );
        divider(ui);
        ui.add_enabled_ui(enabled, |ui| {
            setting_row(
                ui,
                "OverDrive",
                "Mức cao giảm vệt mờ. Nếu thấy viền sáng sau vật chuyển động, hạ một mức.",
                |ui| {
                    let mut idx = usize::from(state.mon_draft.picture.overdrive)
                        .checked_sub(1)
                        .unwrap_or(usize::MAX);
                    if segmented_bar(ui, &["1", "2", "3", "4", "5"], &mut idx, 36.0) {
                        send(state, actions, MonitorSetting::Overdrive(idx as u8 + 1));
                    }
                },
            );
        });
    });
    ui.add_space(10.0);

    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Tầm nhìn"));
        ui.add_space(8.0);
        ui.add_enabled_ui(enabled && !locks.shadow_boost, |ui| {
            setting_row(
                ui,
                "Shadow Boost",
                "Làm sáng góc tối để dễ thấy địch. Mức cao làm màu đen bạc đi.",
                |ui| {
                    let mut level = usize::from(state.mon_draft.picture.shadow_boost);
                    let labels = ["Tắt", "1", "2", "3", "Tự động"];
                    if segmented_bar(ui, &labels, &mut level, 36.0) {
                        send(state, actions, MonitorSetting::ShadowBoost(level as u8));
                    }
                },
            );
        });
    });
    ui.add_space(10.0);

    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Tự động"));
        ui.add_space(8.0);
        ui.add_enabled_ui(state.mon_snap.connected, |ui| {
            setting_row(
                ui,
                "Tự đổi profile theo ứng dụng",
                "Mở Valorant thì sang profile Valorant. Mở VLC, mpv, MPC, PotPlayer hoặc Media Player thì sang Xem phim. Đóng lại thì về profile cũ.",
                |ui| {
                    let mut enabled = state.mon_snap.auto_switch;
                    if hardware_toggle(ui, &mut enabled) {
                        state.mon_snap.auto_switch = enabled;
                        actions.push(UiOutputAction::Monitor(MonitorCommand::SetAutoSwitch(
                            enabled,
                        )));
                    }
                },
            );
        });
    });
    ui.add_space(10.0);

    let overlay_enabled = state.mon_snap.connected && !state.busy_monitor_blocks_input();
    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Lớp phủ GamePlus"));
        ui.label(plain_text(
            "Do màn hình tự vẽ, không đụng vào game. Một số giải đấu cấm tâm ngắm kiểu này.",
            12.5,
            TEXT_MUTED,
        ));
        ui.add_space(8.0);
        ui.add_enabled_ui(overlay_enabled, |ui| {
            ui.label(sb_text("Tâm ngắm", 13.0, TEXT_PRIMARY));
            ui.horizontal_wrapped(|ui| {
                for (id, label) in CROSSHAIRS {
                    let active = state.mon_draft.crosshair == id;
                    if choice_chip(ui, label, active) && !active {
                        send(state, actions, MonitorSetting::Crosshair(id));
                    }
                }
            });
            divider(ui);
            setting_row(ui, "Bộ đếm FPS", "", |ui| {
                let mut mode = usize::from(state.mon_draft.fps_counter);
                if segmented_bar(ui, &["Tắt", "Số", "Biểu đồ"], &mut mode, 64.0) {
                    send(state, actions, MonitorSetting::FpsCounter(mode as u8));
                }
            });
        });
    });
}

pub fn render_system(state: &mut AppUiState, ui: &mut egui::Ui, actions: &mut Vec<UiOutputAction>) {
    render_notice(state, ui);
    let enabled = state.mon_snap.connected && !state.busy_monitor_blocks_input();

    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Loa màn hình"));
        ui.add_space(6.0);
        if let Some(v) = slider_row(ui, enabled, "Âm lượng", state.mon_draft.volume, MAX_PERCENT)
        {
            send(state, actions, MonitorSetting::Volume(v));
        }
        divider(ui);
        ui.add_enabled_ui(enabled, |ui| {
            setting_row(ui, "Tắt tiếng", "", |ui| {
                let mut muted = state.mon_draft.muted;
                if hardware_toggle(ui, &mut muted) {
                    send(state, actions, MonitorSetting::Muted(muted));
                }
            });
        });
    });
    ui.add_space(10.0);

    let can_apply = can_edit_picture(state);
    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Profile và khôi phục"));
        ui.add_space(8.0);
        for (idx, name) in PROFILE_NAMES.iter().enumerate() {
            let factory = if idx == PROFILE_DAILY {
                "Về đúng hình ảnh lúc LogiLite thấy màn hình lần đầu."
            } else {
                "Về các giá trị LogiLite chọn sẵn."
            };
            setting_row(ui, name, factory, |ui| {
                if action_button_secondary(ui, can_apply, "Đặt lại", 84.0) {
                    actions.push(UiOutputAction::Monitor(MonitorCommand::ResetProfile(idx)));
                }
            });
            divider(ui);
        }
        let armed = state
            .confirm_restore_monitor
            .is_some_and(|at| at.elapsed() <= RESTORE_CONFIRM_WINDOW);
        setting_row(
            ui,
            "Trả màn hình về ban đầu",
            "Hoàn lại mọi chế độ GameVisual mà LogiLite đã chỉnh.",
            |ui| {
                let label = if armed {
                    "Nhấn lần nữa để trả về"
                } else {
                    "Khôi phục"
                };
                if action_button_danger(ui, can_apply, label, 110.0) {
                    if armed {
                        state.confirm_restore_monitor = None;
                        actions.push(UiOutputAction::Monitor(MonitorCommand::RestoreOriginals));
                    } else {
                        state.confirm_restore_monitor = Some(Instant::now());
                        ui.ctx().request_repaint_after(RESTORE_CONFIRM_WINDOW);
                    }
                }
            },
        );
    });
}
