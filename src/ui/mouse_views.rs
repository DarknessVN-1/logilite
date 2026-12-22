use super::theme::*;
use super::widgets::*;
use super::{AppUiState, ButtonActionCategory, UiOutputAction};
use crate::config;
use crate::mouse::device::HwCommand;
use crate::mouse::profile::{
    dpi_step_down, dpi_step_up, report_rate_hz, report_rate_latency_label, snap_dpi, ButtonBinding,
    DpiRange, LightforceMode, Lod, OnboardProfile, SpecialAction, SurfaceMode, DEFAULT_SECTOR_SIZE,
    HID_KEY_CHOICES,
};
use crate::win32;
use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, RichText, Sense,
    Stroke, StrokeKind, Vec2,
};
use std::time::Instant;

fn apply_mouse_kb_binding(mods: u8, key: u8) -> ButtonBinding {
    if key == 0 && mods == 0 {
        ButtonBinding::Special(SpecialAction::Disabled)
    } else {
        ButtonBinding::Keyboard { mods, key }
    }
}

fn dpi_to_norm(dpi: u16) -> f32 {
    let min_l = 100.0_f32.ln();
    let max_l = 44000.0_f32.ln();
    let cur = (dpi.clamp(100, 44000) as f32).ln();
    ((cur - min_l) / (max_l - min_l)).clamp(0.0, 1.0)
}

fn norm_to_dpi(t: f32, ranges: &[DpiRange]) -> u16 {
    let min_l = 100.0_f32.ln();
    let max_l = 44000.0_f32.ln();
    let raw = (min_l + t.clamp(0.0, 1.0) * (max_l - min_l)).exp().round() as u16;
    snap_dpi(raw, ranges)
}

fn hero2_dpi_fader(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash,
    dpi: &mut u16,
    ranges: &[DpiRange],
) -> bool {
    ui.push_id(id_salt, |ui| {
        let avail_w = ui.available_width().max(240.0);
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(avail_w, 26.0), Sense::click_and_drag());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);

        let pad = 8.0_f32;
        let left = rect.left() + pad;
        let right = (rect.right() - pad).max(left + 20.0);
        let width = right - left;
        let mut changed = false;

        if (resp.clicked() || resp.dragged()) && resp.interact_pointer_pos().is_some() {
            let px = resp.interact_pointer_pos().unwrap().x;
            let t = ((px - left) / width).clamp(0.0, 1.0);
            let snapped = norm_to_dpi(t, ranges);
            if snapped != *dpi {
                *dpi = snapped;
                changed = true;
            }
        }

        let t = dpi_to_norm(*dpi);
        let cy = rect.center().y;
        let thumb_x = left + t * width;

        let painter = ui.painter();
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(left, cy - 2.0), Pos2::new(right, cy + 2.0)),
            CornerRadius::same(2),
            BG_CONTROL,
        );
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(left, cy - 2.0), Pos2::new(thumb_x, cy + 2.0)),
            CornerRadius::same(1),
            ACCENT_SIGNAL,
        );
        paint_fader_thumb(painter, Pos2::new(thumb_x, cy), &resp);

        changed
    })
    .inner
}

pub fn render_dpi_sensor(
    state: &mut AppUiState,
    ui: &mut egui::Ui,
    actions: &mut Vec<UiOutputAction>,
) {
    let Some(p_idx) = state
        .draft_profiles
        .iter()
        .position(|p| p.slot == state.selected_slot)
    else {
        industrial_card(ui, 18, |ui| {
            ui.label(sb_text(
                "Đang chờ đồng bộ bộ nhớ chuột...",
                13.0,
                TEXT_SECONDARY,
            ));
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Đánh thức hoặc cắm cáp USB-C cho PRO X SUPERLIGHT 2 rồi nhấn Đọc lại.",
                )
                .size(12.5)
                .color(TEXT_MUTED),
            );
        });
        return;
    };

    let active_and_synced = state.mouse_snap.connected
        && !state.busy_mouse
        && state.selected_slot == state.mouse_snap.active_profile_slot
        && !state.mouse_has_unsaved_changes();
    let is_wired = state.mouse_snap.is_wired;

    // Top Row: Polling Rate (left ~62%) + LOD & Split XY (right ~38%)
    let total_w = ui.available_width();
    let gap = 14.0_f32;
    let left_w = ((total_w - gap) * 0.62).max(400.0);
    let right_w = (total_w - gap - left_w).max(240.0);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;

        ui.allocate_ui_with_layout(
            Vec2::new(left_w, 128.0),
            Layout::top_down(Align::Min),
            |ui| {
                industrial_card(ui, 14, |ui| {
                    let rate_idx = if is_wired {
                        state.draft_profiles[p_idx].wired_rate_idx
                    } else {
                        state.draft_profiles[p_idx].wireless_rate_idx
                    };
                    let hz = report_rate_hz(rate_idx);
                    let lat = report_rate_latency_label(rate_idx);
                    ui.horizontal(|ui| {
                        ui.label(card_title("Tần số phản hồi"));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(sb_text(
                                &format!("{} Hz · {}", hz, lat),
                                12.5,
                                ACCENT_SIGNAL,
                            ));
                        });
                    });
                    ui.add_space(10.0);

                    let rate_labels = ["125", "250", "500", "1K", "2K", "4K", "8K"];
                    let mask = if is_wired {
                        state.mouse_snap.supported_wired_rate_mask
                    } else {
                        state.mouse_snap.supported_wireless_rate_mask
                    };

                    Frame::new()
                        .fill(BG_WELL)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CONTROL_RADIUS)
                        .inner_margin(Margin::same(3))
                        .show(ui, |ui| {
                            let inner_w = ui.available_width();
                            let cell_w = ((inner_w - 18.0) / 7.0).max(34.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 3.0;
                                for (i, &lbl) in rate_labels.iter().enumerate() {
                                    let supported = (mask & (1 << i)) != 0;
                                    let active = rate_idx as usize == i;
                                    let btn = egui::Button::new(if active {
                                        sb_text(lbl, 12.5, TEXT_ON_ACCENT)
                                    } else {
                                        plain_text(
                                            lbl,
                                            12.5,
                                            if supported {
                                                TEXT_SECONDARY
                                            } else {
                                                TEXT_MUTED
                                            },
                                        )
                                    })
                                    .fill(if active {
                                        ACCENT_SIGNAL
                                    } else {
                                        Color32::TRANSPARENT
                                    })
                                    .stroke(Stroke::NONE)
                                    .corner_radius(CONTROL_RADIUS)
                                    .min_size(Vec2::new(cell_w, 28.0));

                                    if ui
                                        .add_enabled(supported, btn)
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                        && !active
                                    {
                                        if is_wired {
                                            let p = &mut state.draft_profiles[p_idx];
                                            p.wired_rate_idx = i as u8;
                                            p.sync_wired_rate =
                                                p.wired_rate_idx == p.wireless_rate_idx.min(3);
                                        } else {
                                            state.draft_profiles[p_idx].wireless_rate_idx = i as u8;
                                            if state.draft_profiles[p_idx].sync_wired_rate {
                                                state.draft_profiles[p_idx].wired_rate_idx =
                                                    (i as u8).min(3);
                                            }
                                        }
                                        if active_and_synced {
                                            actions.push(UiOutputAction::Mouse(
                                                HwCommand::QuickSetPollingRate(i as u8),
                                            ));
                                        }
                                    }
                                }
                            });
                        });

                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let mut limit_1k = state.draft_profiles[p_idx].sync_wired_rate;
                        if hardware_toggle(ui, &mut limit_1k) {
                            state.draft_profiles[p_idx].sync_wired_rate = limit_1k;
                            if limit_1k {
                                state.draft_profiles[p_idx].wired_rate_idx =
                                    state.draft_profiles[p_idx].wireless_rate_idx.min(3);
                            }
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Đồng bộ tối đa 1000 Hz khi cắm dây USB-C")
                                .size(12.5)
                                .color(TEXT_SECONDARY),
                        );
                        if hz >= 2000 {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(plain_text("Hao pin cao hơn", 12.0, STATUS_AMBER));
                            });
                        }
                    });
                });
            },
        );

        ui.add_space(gap);

        ui.allocate_ui_with_layout(
            Vec2::new(right_w, 128.0),
            Layout::top_down(Align::Min),
            |ui| {
                industrial_card(ui, 14, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(card_title("Độ cao nhấc chuột (LOD)"));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(plain_text("Mọi mức DPI", 12.0, TEXT_MUTED));
                        });
                    });
                    ui.add_space(10.0);

                    let lod = state.draft_profiles[p_idx].stages[state.selected_stage.min(4)].lod;
                    let mut lod_idx = match lod {
                        Lod::Low => 0,
                        Lod::Medium => 1,
                        Lod::High => 2,
                    };
                    let seg_w = ((ui.available_width() - 20.0) / 3.0).max(58.0);
                    if segmented_bar(ui, &["Thấp", "Trung bình", "Cao"], &mut lod_idx, seg_w) {
                        let target_lod = match lod_idx {
                            0 => Lod::Low,
                            1 => Lod::Medium,
                            _ => Lod::High,
                        };
                        for st in &mut state.draft_profiles[p_idx].stages {
                            st.lod = target_lod;
                        }
                    }

                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Tách riêng DPI trục X / Y")
                                .size(12.5)
                                .color(TEXT_SECONDARY),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mut split = state.config.split_xy_dpi;
                            if hardware_toggle(ui, &mut split) {
                                state.config.split_xy_dpi = split;
                                if !split {
                                    for st in &mut state.draft_profiles[p_idx].stages {
                                        st.dpi_y = st.dpi_x;
                                    }
                                }
                                state.mark_config_dirty();
                            }
                        });
                    });
                });
            },
        );
    });

    ui.add_space(14.0);

    // Main Card: 5 DPI Stages + HERO 2 Precision Fader
    industrial_card(ui, 16, |ui| {
        ui.horizontal(|ui| {
            ui.label(card_title("Các mức DPI"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(plain_text("Chọn một mức để tinh chỉnh", 12.0, TEXT_MUTED));
            });
        });
        ui.add_space(10.0);

        let st_avail = ui.available_width();
        let st_gap = 8.0_f32;
        let card_w = ((st_avail - st_gap * 4.0) / 5.0).max(96.0);
        let active_idx = state.draft_profiles[p_idx].default_dpi_idx as usize;
        let hw_active_dpi_idx =
            active_and_synced.then_some(state.mouse_snap.active_dpi_idx as usize);

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = st_gap;
            for i in 0..5usize {
                let stage = state.draft_profiles[p_idx].stages[i];
                let selected = state.selected_stage == i;
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, 64.0), Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.clicked() {
                    state.selected_stage = i;
                    if stage.enabled && active_and_synced && hw_active_dpi_idx != Some(i) {
                        actions.push(UiOutputAction::Mouse(HwCommand::SetActiveDpiStage(i as u8)));
                    }
                }

                let fill = if selected { BG_CONTROL } else { BG_WELL };
                let stroke = if selected {
                    ACCENT_SIGNAL
                } else if resp.hovered() {
                    BORDER_STRONG
                } else {
                    BORDER_SUBTLE
                };
                let painter = ui.painter();
                painter.rect(
                    rect,
                    CARD_RADIUS,
                    fill,
                    Stroke::new(1.0_f32, stroke),
                    StrokeKind::Inside,
                );

                painter.text(
                    Pos2::new(rect.left() + 10.0, rect.top() + 18.0),
                    egui::Align2::LEFT_CENTER,
                    format!("Mức {}", i + 1),
                    FontId::new(12.0, family_semibold()),
                    if selected { ACCENT_SIGNAL } else { TEXT_MUTED },
                );

                let (status_str, status_col) = if stage.enabled && hw_active_dpi_idx == Some(i) {
                    ("Đang dùng", STATUS_GREEN)
                } else if stage.enabled && active_idx == i {
                    ("Mặc định", STATUS_AMBER)
                } else if stage.enabled {
                    ("Bật", TEXT_SECONDARY)
                } else {
                    ("—", TEXT_MUTED)
                };
                painter.text(
                    Pos2::new(rect.right() - 10.0, rect.top() + 18.0),
                    egui::Align2::RIGHT_CENTER,
                    status_str,
                    FontId::new(12.0, family_semibold()),
                    status_col,
                );

                let val_str = if stage.enabled {
                    if state.config.split_xy_dpi && stage.dpi_x != stage.dpi_y {
                        format!("{}/{}", stage.dpi_x, stage.dpi_y)
                    } else {
                        format!("{} DPI", stage.dpi_x)
                    }
                } else {
                    "Đã tắt".into()
                };
                painter.text(
                    Pos2::new(rect.left() + 10.0, rect.bottom() - 19.0),
                    egui::Align2::LEFT_CENTER,
                    &val_str,
                    FontId::new(13.5, family_semibold()),
                    if stage.enabled {
                        TEXT_PRIMARY
                    } else {
                        TEXT_MUTED
                    },
                );
            }
        });

        ui.add_space(12.0);

        let sel = state.selected_stage.min(4);
        let stage = state.draft_profiles[p_idx].stages[sel];
        let step_down = dpi_step_down(stage.dpi_x, &state.mouse_snap.dpi_ranges);
        let step_up = dpi_step_up(stage.dpi_x, &state.mouse_snap.dpi_ranges);
        let is_default_stage = state.draft_profiles[p_idx].default_dpi_idx == sel as u8;
        let is_shift_stage = state.draft_profiles[p_idx].shift_dpi_idx == sel as u8;
        let enabled_count = state.draft_profiles[p_idx].enabled_stage_count();

        recessed_well(ui, 16, |ui| {
            ui.horizontal(|ui| {
                ui.label(sb_text(&format!("{}", stage.dpi_x), 30.0, TEXT_PRIMARY));
                ui.add_space(4.0);
                ui.label(plain_text("DPI", 13.0, TEXT_MUTED));
                ui.add_space(12.0);

                if choice_chip(ui, &format!("-{}", step_down), false) {
                    let next = snap_dpi(
                        stage.dpi_x.saturating_sub(step_down),
                        &state.mouse_snap.dpi_ranges,
                    );
                    state.draft_profiles[p_idx].stages[sel].dpi_x = next;
                    if !state.config.split_xy_dpi {
                        state.draft_profiles[p_idx].stages[sel].dpi_y = next;
                    }
                }
                let mut edit_x = state.draft_profiles[p_idx].stages[sel].dpi_x;
                if ui
                    .add(
                        egui::DragValue::new(&mut edit_x)
                            .range(100..=44000)
                            .clamp_existing_to_range(false)
                            .speed(step_up as f64),
                    )
                    .changed()
                {
                    let next = snap_dpi(edit_x, &state.mouse_snap.dpi_ranges);
                    state.draft_profiles[p_idx].stages[sel].dpi_x = next;
                    if !state.config.split_xy_dpi {
                        state.draft_profiles[p_idx].stages[sel].dpi_y = next;
                    }
                }
                if choice_chip(ui, &format!("+{}", step_up), false) {
                    let next = snap_dpi(
                        stage.dpi_x.saturating_add(step_up),
                        &state.mouse_snap.dpi_ranges,
                    );
                    state.draft_profiles[p_idx].stages[sel].dpi_x = next;
                    if !state.config.split_xy_dpi {
                        state.draft_profiles[p_idx].stages[sel].dpi_y = next;
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut st_enabled = stage.enabled;
                    let can_toggle = !st_enabled || enabled_count > 1;
                    let lbl = if st_enabled {
                        "Đang bật"
                    } else {
                        "Bật mức"
                    };
                    let btn = egui::Button::new(sb_text(
                        lbl,
                        12.0,
                        if st_enabled {
                            STATUS_GREEN
                        } else {
                            TEXT_SECONDARY
                        },
                    ))
                    .fill(if st_enabled {
                        STATUS_GREEN_DIM
                    } else {
                        BG_CONTROL
                    })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if st_enabled {
                            STATUS_GREEN_LINE
                        } else {
                            BORDER_STRONG
                        },
                    ))
                    .corner_radius(CONTROL_RADIUS)
                    .min_size(Vec2::new(82.0, 28.0));
                    if ui.add_enabled(can_toggle, btn).clicked() {
                        st_enabled = !st_enabled;
                        state.draft_profiles[p_idx].stages[sel].enabled = st_enabled;
                        if !st_enabled {
                            let fallback = state.draft_profiles[p_idx]
                                .stages
                                .iter()
                                .position(|s| s.enabled)
                                .unwrap_or(0) as u8;
                            if state.draft_profiles[p_idx].default_dpi_idx == sel as u8 {
                                state.draft_profiles[p_idx].default_dpi_idx = fallback;
                            }
                            if state.draft_profiles[p_idx].shift_dpi_idx == sel as u8 {
                                state.draft_profiles[p_idx].shift_dpi_idx = fallback;
                            }
                        }
                    }

                    let shift_btn = egui::Button::new(sb_text(
                        "DPI Shift",
                        12.0,
                        if is_shift_stage {
                            STATUS_AMBER
                        } else {
                            TEXT_SECONDARY
                        },
                    ))
                    .fill(if is_shift_stage {
                        STATUS_AMBER_DIM
                    } else {
                        BG_CONTROL
                    })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if is_shift_stage {
                            STATUS_AMBER
                        } else {
                            BORDER_SUBTLE
                        },
                    ))
                    .corner_radius(CONTROL_RADIUS)
                    .min_size(Vec2::new(82.0, 28.0));
                    if ui.add_enabled(stage.enabled, shift_btn).clicked() {
                        state.draft_profiles[p_idx].shift_dpi_idx = sel as u8;
                    }

                    let def_btn = egui::Button::new(sb_text(
                        if is_default_stage {
                            "Mặc định"
                        } else {
                            "Đặt mặc định"
                        },
                        12.0,
                        if is_default_stage {
                            TEXT_ON_ACCENT
                        } else {
                            TEXT_PRIMARY
                        },
                    ))
                    .fill(if is_default_stage {
                        ACCENT_SIGNAL
                    } else {
                        BG_CONTROL
                    })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if is_default_stage {
                            ACCENT_SIGNAL_HOVER
                        } else {
                            BORDER_STRONG
                        },
                    ))
                    .corner_radius(CONTROL_RADIUS)
                    .min_size(Vec2::new(104.0, 28.0));
                    if ui.add_enabled(stage.enabled, def_btn).clicked() {
                        state.draft_profiles[p_idx].default_dpi_idx = sel as u8;
                    }
                });
            });

            ui.add_space(10.0);

            let mut cur_x = stage.dpi_x;
            if hero2_dpi_fader(
                ui,
                ("hero2_x", p_idx, sel),
                &mut cur_x,
                &state.mouse_snap.dpi_ranges,
            ) {
                state.draft_profiles[p_idx].stages[sel].dpi_x = cur_x;
                if !state.config.split_xy_dpi {
                    state.draft_profiles[p_idx].stages[sel].dpi_y = cur_x;
                }
            }

            // Scale labels beneath fader
            ui.horizontal(|ui| {
                let ticks = [100u16, 400, 800, 1600, 3200, 10000, 20000, 44000];
                let w = ui.available_width();
                let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 14.0), Sense::hover());
                let painter = ui.painter();
                for &tk in &ticks {
                    let norm = dpi_to_norm(tk);
                    let tx = (rect.left() + 8.0) + norm * (rect.width() - 16.0);
                    let align = if tk == 100 {
                        egui::Align2::LEFT_CENTER
                    } else if tk == 44000 {
                        egui::Align2::RIGHT_CENTER
                    } else {
                        egui::Align2::CENTER_CENTER
                    };
                    painter.text(
                        Pos2::new(tx, rect.center().y),
                        align,
                        tk.to_string(),
                        FontId::new(12.0, egui::FontFamily::Proportional),
                        if (cur_x as i32 - tk as i32).abs() < 40 {
                            ACCENT_SIGNAL
                        } else {
                            TEXT_MUTED
                        },
                    );
                }
            });

            if state.config.split_xy_dpi {
                ui.add_space(8.0);
                let mut cur_y = stage.dpi_y;
                ui.horizontal(|ui| {
                    ui.label(plain_text("Trục Y", 12.0, TEXT_MUTED));
                    ui.label(sb_text(&format!("{} DPI", cur_y), 13.0, ACCENT_SIGNAL));
                });
                if hero2_dpi_fader(
                    ui,
                    ("hero2_y", p_idx, sel),
                    &mut cur_y,
                    &state.mouse_snap.dpi_ranges,
                ) {
                    state.draft_profiles[p_idx].stages[sel].dpi_y = cur_y;
                }
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(plain_text("Chọn nhanh", 12.0, TEXT_MUTED));
                ui.add_space(6.0);
                for &preset in &[400u16, 800, 1200, 1600, 2400, 3200] {
                    if choice_chip(ui, &preset.to_string(), stage.dpi_x == preset) {
                        let snapped = snap_dpi(preset, &state.mouse_snap.dpi_ranges);
                        state.draft_profiles[p_idx].stages[sel].dpi_x = snapped;
                        if !state.config.split_xy_dpi {
                            state.draft_profiles[p_idx].stages[sel].dpi_y = snapped;
                        }
                    }
                }
            });

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(plain_text(
                    &format!("HERO 2, 100 đến 44.000 DPI, bước nhảy {} DPI", step_up),
                    12.0,
                    TEXT_MUTED,
                ));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(plain_text("Lưu trong bộ nhớ chuột", 12.0, TEXT_MUTED));
                });
            });
        });
    });
}

// =============================================================================
// TAB 2: 5-BUTTON SCHEMATIC + ACTION PICKER
// =============================================================================

pub fn render_buttons(state: &mut AppUiState, ui: &mut egui::Ui) {
    let Some(p_idx) = state
        .draft_profiles
        .iter()
        .position(|p| p.slot == state.selected_slot)
    else {
        industrial_card(ui, 18, |ui| {
            ui.label(sb_text(
                "Đang chờ đồng bộ bộ nhớ chuột...",
                13.0,
                TEXT_SECONDARY,
            ));
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Đánh thức hoặc cắm cáp USB-C cho PRO X SUPERLIGHT 2 rồi nhấn Đọc lại.",
                )
                .size(12.5)
                .color(TEXT_MUTED),
            );
        });
        return;
    };

    if !state.draft_profiles[p_idx].has_left_click() {
        Frame::new()
            .fill(STATUS_RED_DIM)
            .stroke(Stroke::new(1.0_f32, STATUS_RED))
            .corner_radius(CARD_RADIUS)
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(sb_text(
                    "Cảnh báo an toàn: Phải có ít nhất 1 nút gán 'Chuột trái (Left Click)' trước khi lưu vào bộ nhớ chuột.",
                    13.0,
                    Color32::from_rgb(254, 202, 202),
                ));
            });
        ui.add_space(10.0);
    }

    let total_w = ui.available_width();
    let gap = 14.0;
    let left_w = 340.0_f32.min(total_w * 0.40);
    let right_w = (total_w - left_w - gap).max(360.0);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;

        ui.allocate_ui_with_layout(
            Vec2::new(left_w, 530.0),
            Layout::top_down(Align::Min),
            |ui| {
                industrial_card(ui, 16, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(plain_text("Nhấn vào nút để chọn", 12.0, TEXT_MUTED));
                        ui.add_space(8.0);
                        let (rect, _) = ui.allocate_exact_size(
                            Vec2::new((left_w - 32.0).max(240.0), 400.0),
                            Sense::hover(),
                        );
                        paint_gpx2_schematic(state, ui, rect, p_idx);
                        ui.add_space(8.0);
                        let b = state.selected_button.min(4);
                        let bnames = [
                            "1. Chuột trái (Left)",
                            "2. Chuột phải (Right)",
                            "3. Con lăn (Middle)",
                            "4. Nút hông sau (Back / M4)",
                            "5. Nút hông trước (Forward / M5)",
                        ];
                        ui.label(sb_text(
                            &format!("Đang chọn: {}", bnames[b]),
                            12.5,
                            ACCENT_SIGNAL,
                        ));
                    });
                });
            },
        );

        ui.add_space(gap);

        ui.allocate_ui_with_layout(
            Vec2::new(right_w, 530.0),
            Layout::top_down(Align::Min),
            |ui| {
                industrial_card(ui, 16, |ui| {
                    ui.label(card_title("Các nút bấm"));
                    ui.add_space(8.0);

                    let names = [
                        "1. Chuột trái",
                        "2. Chuột phải",
                        "3. Con lăn",
                        "4. Back (M4)",
                        "5. Forward (M5)",
                    ];
                    for i in 0..5usize {
                        let sel = state.selected_button == i;
                        let cur_lbl = state.draft_profiles[p_idx].buttons[i].label();
                        let w = ui.available_width();
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(w, 34.0), Sense::click());
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if resp.clicked() {
                            state.selected_button = i;
                        }
                        let painter = ui.painter();
                        painter.rect(
                            rect,
                            CONTROL_RADIUS,
                            if sel { ACCENT_SIGNAL_DIM } else { BG_WELL },
                            Stroke::new(
                                1.0_f32,
                                if sel {
                                    ACCENT_SIGNAL
                                } else if resp.hovered() {
                                    BORDER_STRONG
                                } else {
                                    BORDER_SUBTLE
                                },
                            ),
                            StrokeKind::Inside,
                        );
                        painter.text(
                            Pos2::new(rect.left() + 12.0, rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            names[i],
                            FontId::new(13.0, family_semibold()),
                            TEXT_PRIMARY,
                        );
                        painter.text(
                            Pos2::new(rect.right() - 12.0, rect.center().y),
                            egui::Align2::RIGHT_CENTER,
                            &cur_lbl,
                            FontId::new(12.5, egui::FontFamily::Proportional),
                            if sel { ACCENT_SIGNAL } else { TEXT_SECONDARY },
                        );
                        ui.add_space(4.0);
                    }

                    ui.add_space(10.0);
                    ui.label(card_title("Gán chức năng"));
                    ui.add_space(6.0);

                    let mut cat_idx = match state.action_cat {
                        ButtonActionCategory::Mouse => 0,
                        ButtonActionCategory::DpiProfile => 1,
                        ButtonActionCategory::Media => 2,
                        ButtonActionCategory::Keyboard => 3,
                    };
                    if segmented_bar(
                        ui,
                        &["Chuột", "DPI / Profile", "Media", "Phím tắt"],
                        &mut cat_idx,
                        82.0,
                    ) {
                        state.action_cat = match cat_idx {
                            0 => ButtonActionCategory::Mouse,
                            1 => ButtonActionCategory::DpiProfile,
                            2 => ButtonActionCategory::Media,
                            _ => ButtonActionCategory::Keyboard,
                        };
                    }

                    ui.add_space(10.0);
                    let b = state.selected_button.min(4);
                    let binding = &mut state.draft_profiles[p_idx].buttons[b];

                    recessed_well(ui, 12, |ui| match state.action_cat {
                        ButtonActionCategory::Mouse => {
                            ui.horizontal_wrapped(|ui| {
                                let items = [
                                    ("Chuột trái", ButtonBinding::LEFT_CLICK),
                                    ("Chuột phải", ButtonBinding::RIGHT_CLICK),
                                    ("Chuột giữa", ButtonBinding::MIDDLE_CLICK),
                                    ("Back (M4)", ButtonBinding::BACK),
                                    ("Forward (M5)", ButtonBinding::FORWARD),
                                    ("Cuộn lên", ButtonBinding::Special(SpecialAction::ScrollUp)),
                                    (
                                        "Cuộn xuống",
                                        ButtonBinding::Special(SpecialAction::ScrollDown),
                                    ),
                                    ("Cuộn trái", ButtonBinding::Special(SpecialAction::TiltLeft)),
                                    (
                                        "Cuộn phải",
                                        ButtonBinding::Special(SpecialAction::TiltRight),
                                    ),
                                    ("Tắt nút", ButtonBinding::Special(SpecialAction::Disabled)),
                                ];
                                for (lbl, target) in items {
                                    if choice_chip(ui, lbl, *binding == target) {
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
                                    if choice_chip(ui, act.label(), *binding == target) {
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
                                    ("Tắt tiếng", 0x00E2),
                                    ("Tăng âm lượng", 0x00E9),
                                    ("Giảm âm lượng", 0x00EA),
                                ] {
                                    let target = ButtonBinding::Consumer(usage);
                                    if choice_chip(ui, lbl, *binding == target) {
                                        *binding = target;
                                    }
                                }
                            });
                        }
                        ButtonActionCategory::Keyboard => {
                            let is_kb_binding = matches!(*binding, ButtonBinding::Keyboard { .. });
                            let (mut cur_mods, mut cur_key) = match *binding {
                                ButtonBinding::Keyboard { mods, key } => (mods, key),
                                _ => (0u8, 0u8),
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
                                cur_mods = (cur_mods & 0xF0)
                                    | (ctrl as u8)
                                    | ((shift as u8) << 1)
                                    | ((alt as u8) << 2)
                                    | ((win as u8) << 3);
                            });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                let combo_text = if is_kb_binding && cur_key != 0 {
                                    format!(
                                        "Phím: {}",
                                        crate::mouse::profile::hid_key_name(cur_key)
                                    )
                                } else if is_kb_binding && cur_mods != 0 {
                                    crate::mouse::profile::format_hid_shortcut(cur_mods, 0)
                                } else {
                                    "Chọn phím...".into()
                                };
                                egui::ComboBox::from_id_salt(("hid_key_pick", p_idx, b))
                                    .selected_text(combo_text)
                                    .width(170.0)
                                    .show_ui(ui, |ui| {
                                        for &(code, name) in HID_KEY_CHOICES {
                                            if ui
                                                .selectable_label(
                                                    is_kb_binding && cur_key == code,
                                                    name,
                                                )
                                                .clicked()
                                            {
                                                cur_key = code;
                                                kb_changed = true;
                                            }
                                        }
                                    });
                                let can_apply = cur_key != 0 || cur_mods != 0;
                                if action_button_primary(ui, can_apply, "Áp dụng phím tắt", 130.0)
                                {
                                    kb_changed = true;
                                }
                            });
                            if kb_changed {
                                *binding = apply_mouse_kb_binding(cur_mods, cur_key);
                            }
                        }
                    });
                });
            },
        );
    });
}

fn paint_gpx2_schematic(state: &mut AppUiState, ui: &mut egui::Ui, rect: Rect, p_idx: usize) {
    let painter = ui.painter();
    let cx = rect.center().x + 10.0;
    let cy = rect.center().y;
    let body = Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(146.0, 276.0));

    painter.rect(
        body.expand(2.0_f32),
        CornerRadius::same(72),
        BG_WELL,
        Stroke::new(1.0_f32, BORDER_SUBTLE),
        StrokeKind::Outside,
    );
    painter.rect(
        body,
        CornerRadius::same(70),
        BG_CONTROL,
        Stroke::new(1.5_f32, BORDER_STRONG),
        StrokeKind::Inside,
    );
    painter.line_segment(
        [
            Pos2::new(cx, body.top() + 8.0),
            Pos2::new(cx, body.top() + 116.0),
        ],
        Stroke::new(1.5_f32, BORDER_STRONG),
    );
    painter.line_segment(
        [
            Pos2::new(body.left() + 8.0, body.top() + 118.0),
            Pos2::new(body.right() - 8.0, body.top() + 118.0),
        ],
        Stroke::new(1.2_f32, BORDER_STRONG),
    );

    let wheel = Rect::from_center_size(Pos2::new(cx, body.top() + 58.0), Vec2::new(18.0, 48.0));
    painter.rect(
        wheel,
        CARD_RADIUS,
        BG_WELL,
        Stroke::new(
            1.5_f32,
            if state.selected_button == 2 {
                ACCENT_SIGNAL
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
            Stroke::new(1.0_f32, BORDER_STRONG),
        );
    }

    let g_center = Pos2::new(cx, cy + 54.0);
    painter.circle_stroke(g_center, 14.0, Stroke::new(1.5_f32, BORDER_STRONG));
    painter.circle_filled(g_center, 3.0, ACCENT_SIGNAL);

    let m5_y = cy - 26.0;
    let m4_y = cy + 20.0;
    for (btn_idx, sy) in [(4usize, m5_y), (3usize, m4_y)] {
        let sel = state.selected_button == btn_idx;
        let sr = Rect::from_center_size(Pos2::new(body.left() - 2.0, sy), Vec2::new(8.0, 36.0));
        painter.rect(
            sr,
            CONTROL_RADIUS,
            if sel { ACCENT_SIGNAL } else { BG_CONTROL },
            Stroke::new(1.0_f32, if sel { TEXT_PRIMARY } else { BORDER_STRONG }),
            StrokeKind::Outside,
        );
    }

    let hotspots: [(usize, Pos2, Pos2, &str); 5] = [
        (
            0,
            Pos2::new(cx - 38.0, body.top() + 52.0),
            Pos2::new(body.left() - 32.0, body.top() + 40.0),
            "1",
        ),
        (
            1,
            Pos2::new(cx + 38.0, body.top() + 52.0),
            Pos2::new(body.right() + 26.0, body.top() + 40.0),
            "2",
        ),
        (
            2,
            Pos2::new(cx, body.top() + 58.0),
            Pos2::new(cx, body.top() - 22.0),
            "3",
        ),
        (
            3,
            Pos2::new(body.left() - 5.0, m4_y),
            Pos2::new(body.left() - 36.0, m4_y + 10.0),
            "4",
        ),
        (
            4,
            Pos2::new(body.left() - 5.0, m5_y),
            Pos2::new(body.left() - 36.0, m5_y - 10.0),
            "5",
        ),
    ];

    for &(btn_idx, anchor, badge_pos, num) in &hotspots {
        let is_sel = state.selected_button == btn_idx;
        painter.line_segment(
            [anchor, badge_pos],
            Stroke::new(1.2_f32, if is_sel { ACCENT_SIGNAL } else { BORDER_STRONG }),
        );
        painter.circle_filled(anchor, 3.0, if is_sel { ACCENT_SIGNAL } else { TEXT_MUTED });

        let hit = Rect::from_center_size(badge_pos, Vec2::splat(26.0));
        let resp = ui
            .interact(
                hit,
                egui::Id::new(("gpx2_btn", p_idx, btn_idx)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.clicked() {
            state.selected_button = btn_idx;
        }
        painter.rect(
            Rect::from_center_size(badge_pos, Vec2::splat(22.0)),
            CONTROL_RADIUS,
            if is_sel {
                ACCENT_SIGNAL
            } else if resp.hovered() {
                BG_CONTROL_HOVER
            } else {
                BG_WELL
            },
            Stroke::new(1.0_f32, if is_sel { TEXT_PRIMARY } else { BORDER_STRONG }),
            StrokeKind::Inside,
        );
        painter.text(
            badge_pos,
            egui::Align2::CENTER_CENTER,
            num,
            FontId::new(12.5, family_semibold()),
            if is_sel { TEXT_ON_ACCENT } else { TEXT_PRIMARY },
        );
    }
}

// =============================================================================
// TAB 3: SCROLL WHEEL & BHOP FILTER
// =============================================================================

pub fn render_scroll(state: &mut AppUiState, ui: &mut egui::Ui, actions: &mut Vec<UiOutputAction>) {
    industrial_card(ui, 16, |ui| {
        let bhop_state = state
            .draft_profiles
            .iter()
            .find(|p| p.slot == state.selected_slot)
            .and_then(|p| p.bhop_timeout_ms);
        ui.horizontal(|ui| {
            ui.label(card_title("Chống cuộn nhầm khi chơi game (BHOP)"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(ms) = bhop_state {
                    status_badge(
                        ui,
                        &format!("Đang bật · {} ms", ms),
                        ACCENT_SIGNAL,
                        ACCENT_SIGNAL_DIM,
                    );
                } else {
                    status_badge(ui, "Đang tắt", TEXT_MUTED, BG_WELL);
                }
            });
        });
        ui.add_space(10.0);

        if let Some(p_idx) = state
            .draft_profiles
            .iter()
            .position(|p| p.slot == state.selected_slot)
        {
            let mut bhop_enabled = state.draft_profiles[p_idx].bhop_timeout_ms.is_some();
            let mut cur_ms = state.draft_profiles[p_idx].bhop_timeout_ms.unwrap_or(200);
            let mut changed_live = false;

            setting_row(
                ui,
                &format!("Lọc nấc cuộn vô tình (Profile P{})", state.selected_slot),
                "Bỏ qua nấc cuộn đơn vô tình khi nhấc/đặt chuột; chỉ nhận khi có nấc thứ 2 trong thời gian chờ.",
                |ui| {
                    if hardware_toggle(ui, &mut bhop_enabled) {
                        state.draft_profiles[p_idx].bhop_timeout_ms =
                            if bhop_enabled { Some(cur_ms) } else { None };
                        changed_live = true;
                    }
                },
            );

            if bhop_enabled {
                ui.add_space(10.0);
                recessed_well(ui, 12, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(sb_text(
                            "Thời gian chờ nấc cuộn thứ hai",
                            13.0,
                            TEXT_PRIMARY,
                        ));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(sb_text(&format!("{} ms", cur_ms), 13.0, ACCENT_SIGNAL));
                        });
                    });
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        for &ms in &[100u16, 200, 300, 400, 500, 600, 800, 1000] {
                            if choice_chip(ui, &format!("{} ms", ms), cur_ms == ms) {
                                cur_ms = ms;
                                state.draft_profiles[p_idx].bhop_timeout_ms = Some(ms);
                                changed_live = true;
                            }
                        }
                    });
                });
            }

            if changed_live
                && state.mouse_snap.connected
                && state.mouse_snap.supports_bhop
                && !state.mouse_snap.onboard_mode
                && !state.busy_mouse
                && state.selected_slot == state.mouse_snap.active_profile_slot
            {
                actions.push(UiOutputAction::Mouse(HwCommand::SetLiveBhop(
                    state.draft_profiles[p_idx].bhop_timeout_ms,
                )));
            }
        } else {
            ui.label(
                RichText::new("Kết nối chuột để cấu hình BHOP.")
                    .size(13.0)
                    .color(TEXT_MUTED),
            );
        }
    });

    ui.add_space(14.0);

    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Tốc độ cuộn trên Windows"));
        ui.add_space(10.0);

        let is_page = state.win_scroll_lines == win32::WHEEL_PAGESCROLL;
        let mut mode_idx = if is_page { 1 } else { 0 };
        setting_row(
            ui,
            "Kiểu cuộn con lăn Windows",
            "Áp dụng ngay lập tức cho trình duyệt và mọi cửa sổ trên Windows.",
            |ui| {
                if segmented_bar(
                    ui,
                    &["Cuộn theo dòng", "Cuộn cả trang"],
                    &mut mode_idx,
                    118.0,
                ) {
                    let next = if mode_idx == 1 {
                        win32::WHEEL_PAGESCROLL
                    } else {
                        3
                    };
                    match win32::set_windows_scroll_lines(next) {
                        Ok(()) => {
                            state.win_scroll_lines = next;
                            state.set_toast(false, "Đã cập nhật kiểu cuộn Windows".into());
                        }
                        Err(e) => state.set_toast(true, e),
                    }
                }
            },
        );

        if mode_idx == 0 {
            ui.add_space(10.0);
            recessed_well(ui, 12, |ui| {
                let mut lines = state.win_scroll_lines.clamp(1, 20) as f32;
                ui.horizontal(|ui| {
                    ui.label(sb_text("Số dòng mỗi nấc cuộn", 13.0, TEXT_PRIMARY));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(sb_text(
                            &format!("{} dòng", lines.round() as u32),
                            13.0,
                            ACCENT_SIGNAL,
                        ));
                    });
                });
                ui.add_space(6.0);
                if machined_fader(ui, "win_scroll_lines", &mut lines, 1.0..=20.0, 1.0) {
                    let v = lines.round() as u32;
                    if v != state.win_scroll_lines {
                        match win32::set_windows_scroll_lines(v) {
                            Ok(()) => state.win_scroll_lines = v,
                            Err(e) => state.set_toast(true, e),
                        }
                    }
                }
            });
        }
    });
}

// =============================================================================
// TAB 4: MOUSE HARDWARE & SYSTEM
// =============================================================================

pub fn render_system(state: &mut AppUiState, ui: &mut egui::Ui, actions: &mut Vec<UiOutputAction>) {
    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Cảm biến và phần cứng"));
        ui.add_space(10.0);

        if let Some(surface_mode) = state.mouse_snap.surface_mode {
            let mut cur = match surface_mode {
                SurfaceMode::Auto => 0,
                SurfaceMode::On => 1,
                SurfaceMode::Off => 2,
            };
            setting_row(
                ui,
                "Chế độ bề mặt di chuột (Gaming Surface)",
                "Tối ưu mắt đọc HERO 2 trên pad vải, nhựa hoặc kính — áp dụng tức thì.",
                |ui| {
                    if segmented_bar(ui, &["Tự động", "Bật", "Tắt"], &mut cur, 72.0)
                        && !state.busy_mouse
                    {
                        let target = match cur {
                            0 => SurfaceMode::Auto,
                            1 => SurfaceMode::On,
                            _ => SurfaceMode::Off,
                        };
                        actions.push(UiOutputAction::Mouse(HwCommand::SetSurfaceMode(target)));
                    }
                },
            );
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
        }

        if let Some(lf_mode) = state.mouse_snap.lightforce_mode {
            let mut cur = match lf_mode {
                LightforceMode::OpticalOnly => 0,
                LightforceMode::Hybrid => 1,
            };
            setting_row(
                ui,
                "Công tắc quang-cơ LIGHTFORCE",
                "Quang học giảm trễ tối đa; Lai (Hybrid) tiết kiệm pin — áp dụng tức thì.",
                |ui| {
                    if segmented_bar(
                        ui,
                        &[
                            LightforceMode::OpticalOnly.short_label(),
                            LightforceMode::Hybrid.short_label(),
                        ],
                        &mut cur,
                        108.0,
                    ) && !state.busy_mouse
                    {
                        let target = if cur == 0 {
                            LightforceMode::OpticalOnly
                        } else {
                            LightforceMode::Hybrid
                        };
                        actions.push(UiOutputAction::Mouse(HwCommand::SetLightforceMode(target)));
                    }
                },
            );
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
        }

        let mut onboard = state.mouse_snap.onboard_mode;
        setting_row(
            ui,
            "Chế độ Bộ nhớ tích hợp (Onboard Memory)",
            "Giữ Profile P1..P5 chạy độc lập trong chuột mà không cần phần mềm.",
            |ui| {
                if hardware_toggle(ui, &mut onboard)
                    && state.mouse_snap.connected
                    && !state.busy_mouse
                {
                    actions.push(UiOutputAction::Mouse(HwCommand::SetOnboardMode(onboard)));
                }
            },
        );

        if let Some(p_idx) = state
            .draft_profiles
            .iter()
            .position(|p| p.slot == state.selected_slot)
        {
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                let mut ps = state.draft_profiles[p_idx].power_save_sec;
                ui.label(plain_text(
                    &format!("Ngủ nhẹ (P{})", state.selected_slot),
                    12.0,
                    TEXT_MUTED,
                ));
                if ui
                    .add(
                        egui::DragValue::new(&mut ps)
                            .range(10..=1800)
                            .clamp_existing_to_range(false)
                            .speed(10)
                            .suffix("s"),
                    )
                    .changed()
                {
                    let clamped_ps = ps.clamp(10, 1800);
                    state.draft_profiles[p_idx].power_save_sec = clamped_ps;
                    if state.draft_profiles[p_idx].power_off_sec < clamped_ps.max(30) {
                        state.draft_profiles[p_idx].power_off_sec = clamped_ps.max(30);
                    }
                }
                ui.add_space(16.0);
                ui.label(plain_text("Ngủ sâu", 12.0, TEXT_MUTED));
                let mut po = state.draft_profiles[p_idx].power_off_sec;
                let min_po = state.draft_profiles[p_idx].power_save_sec.max(30);
                if ui
                    .add(
                        egui::DragValue::new(&mut po)
                            .range(min_po..=3600)
                            .clamp_existing_to_range(false)
                            .speed(30)
                            .suffix("s"),
                    )
                    .changed()
                {
                    state.draft_profiles[p_idx].power_off_sec = po.clamp(min_po, 3600);
                }
            });
        }
    });

    ui.add_space(14.0);

    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Ứng dụng và profile"));
        ui.add_space(10.0);

        setting_row(
            ui,
            "Tự động chạy ngầm cùng Windows",
            "Khởi chạy Daemon nhẹ ~2.5 MB dưới khay hệ thống khi mở máy.",
            |ui| {
                let mut auto = state.autostart_enabled;
                if hardware_toggle(ui, &mut auto) {
                    state.autostart_enabled = auto;
                    actions.push(UiOutputAction::SetAutostart(auto));
                }
            },
        );

        ui.add_space(8.0);
        setting_row(
            ui,
            "Thu gọn về khay hệ thống khi bấm X",
            "Đóng cửa sổ sẽ giải phóng toàn bộ GPU/UI và giữ Daemon ~2 MB chạy nền.",
            |ui| {
                let mut min = state.config.minimize_to_tray;
                if hardware_toggle(ui, &mut min) {
                    state.config.minimize_to_tray = min;
                    state.mark_config_dirty();
                }
            },
        );

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(10.0);
        ui.label(plain_text("Tên profile chuột", 12.0, TEXT_MUTED));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for i in 0..5usize {
                ui.horizontal(|ui| {
                    ui.label(sb_text(&format!("P{}:", i + 1), 12.5, ACCENT_SIGNAL));
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut state.config.profile_names[i])
                            .desired_width(115.0)
                            .char_limit(24),
                    );
                    if resp.changed() {
                        state.mark_config_dirty();
                    }
                });
            }
        });
    });

    ui.add_space(14.0);

    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Sao lưu và khôi phục"));
        ui.add_space(10.0);

        let export_path =
            config::app_data_dir().join(format!("profile_P{}_export.json", state.selected_slot));

        ui.horizontal_wrapped(|ui| {
            if action_button_secondary(
                ui,
                !state.draft_profiles.is_empty(),
                "Xuất Profile (.json)",
                148.0,
            ) {
                if let Some(prof) = state
                    .draft_profiles
                    .iter()
                    .find(|p| p.slot == state.selected_slot)
                {
                    let idx = (state.selected_slot as usize).saturating_sub(1).min(4);
                    match config::export_profile_to_file(
                        &export_path,
                        &state.config.profile_names[idx],
                        prof,
                    ) {
                        Ok(()) => {
                            state.invalidate_export_cache();
                            state.set_toast(
                                false,
                                format!("Đã xuất tới {}", config::display_safe_path(&export_path)),
                            );
                        }
                        Err(e) => state.set_toast(true, e),
                    }
                }
            }

            let import_ready = state.export_file_exists_cached(state.selected_slot)
                && !state.draft_profiles.is_empty();
            if action_button_secondary(ui, import_ready, "Nhập Profile (.json)", 148.0) {
                match config::import_profile_from_file(&export_path) {
                    Ok(mut imp) => {
                        imp.profile.sanitize(&state.mouse_snap.dpi_ranges);
                        if let Some(target) = state
                            .draft_profiles
                            .iter_mut()
                            .find(|p| p.slot == state.selected_slot)
                        {
                            let orig_raw = target.raw.clone();
                            let slot = target.slot;
                            *target = imp.profile;
                            target.slot = slot;
                            if orig_raw.len() >= DEFAULT_SECTOR_SIZE {
                                target.raw = orig_raw;
                            }
                            if target
                                .stages
                                .iter()
                                .any(|s| s.enabled && s.dpi_x != s.dpi_y)
                            {
                                state.config.split_xy_dpi = true;
                            }
                            let idx = (slot as usize).saturating_sub(1).min(4);
                            let clean: String = imp.name.trim().chars().take(24).collect();
                            if !clean.is_empty() {
                                state.config.profile_names[idx] = clean;
                            }
                            state.mark_config_dirty();
                            state.set_toast(
                                false,
                                "Đã nhập Profile JSON (nhấn Lưu vào chuột để áp dụng)".into(),
                            );
                        }
                    }
                    Err(e) => state.set_toast(true, e),
                }
            }

            if action_button_secondary(
                ui,
                state.mouse_snap.rom_profile_raw.is_some() && !state.draft_profiles.is_empty(),
                "Đặt lại mặc định (ROM)",
                164.0,
            ) {
                if let Some(rom) = state.mouse_snap.rom_profile_raw.clone() {
                    if let Ok(mut fp) = OnboardProfile::from_bytes(state.selected_slot, rom) {
                        fp.slot = state.selected_slot;
                        if let Some(target) = state
                            .draft_profiles
                            .iter_mut()
                            .find(|p| p.slot == state.selected_slot)
                        {
                            *target = fp;
                            state.set_toast(
                                false,
                                format!(
                                    "Đã đặt lại mặc định P{} (nhấn Lưu vào chuột để ghi)",
                                    state.selected_slot
                                ),
                            );
                        }
                    }
                }
            }

            if state.confirm_restore_mouse.is_some() {
                if action_button_danger(
                    ui,
                    !state.busy_mouse && state.mouse_snap.factory_backup_path.is_some(),
                    "Xác nhận khôi phục gốc?",
                    168.0,
                ) {
                    state.confirm_restore_mouse = None;
                    state.force_sync_next_mouse_snapshot = true;
                    actions.push(UiOutputAction::Mouse(HwCommand::RestoreFactoryAll));
                }
                if action_button_secondary(ui, true, "Hủy", 64.0) {
                    state.confirm_restore_mouse = None;
                }
            } else if action_button_secondary(
                ui,
                !state.busy_mouse && state.mouse_snap.factory_backup_path.is_some(),
                "Khôi phục bản gốc",
                154.0,
            ) {
                state.confirm_restore_mouse = Some(Instant::now());
            }
        });

        ui.add_space(10.0);
        ui.collapsing("Thông tin kỹ thuật chuột (Nâng cao)", |ui| {
            let pid = if state.mouse_snap.is_wired {
                state.mouse_snap.wired_pid
            } else {
                state.mouse_snap.wireless_pid
            };
            ui.label(plain_text(
                &format!(
                    "HID++ {}.{} · FW: {} · USB PID: 0x{:04X} · Features: {}",
                    state.mouse_snap.protocol_major,
                    state.mouse_snap.protocol_minor,
                    state.mouse_snap.fw_label,
                    pid,
                    state.mouse_snap.feature_count
                ),
                12.5,
                TEXT_SECONDARY,
            ));
            if let Some(bp) = &state.mouse_snap.factory_backup_path {
                ui.label(plain_text(
                    &format!("Sao lưu gốc: {}", config::display_safe_path(bp)),
                    12.5,
                    TEXT_MUTED,
                ));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_apply_mouse_kb_binding_avoids_silent_a_and_empty_keyboard() {
        assert_eq!(
            apply_mouse_kb_binding(0, 0),
            ButtonBinding::Special(SpecialAction::Disabled)
        );
        assert_eq!(
            apply_mouse_kb_binding(0x01, 0),
            ButtonBinding::Keyboard { mods: 0x01, key: 0 }
        );
        assert_eq!(
            apply_mouse_kb_binding(0x01, 0x04),
            ButtonBinding::Keyboard {
                mods: 0x01,
                key: 0x04
            }
        );
    }
}
