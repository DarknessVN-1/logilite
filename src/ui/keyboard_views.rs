use super::theme::*;
use super::widgets::*;
use super::{AdvKeySubMode, AppUiState, UiOutputAction};
use crate::keyboard::layout::{
    key_name_by_matrix, KEY_A, KEY_D, KEY_PICKER_OPTIONS, KEY_RT_BTN, KEY_S, KEY_W,
    LIGHTING_EFFECTS, MIX87_KEYS, POLLING_RATES, SWITCH_TYPES, WASD_KEYS,
};
use crate::keyboard::protocol::{
    assign_socd_pair_clean, decode_hid_picker_code, encode_hid_key_entry, extract_socd_pairs,
    key_entry_label, macro_event_label, macro_play_mode_to_ui, make_macro_event_for_hid,
    rt_mm_bounds, ui_to_macro_play_mode, unlink_existing_socd_partner, KbMacroEvent, MAX_KEYS,
    MAX_MACROS,
};
use crate::keyboard::worker::KbCommand;
use egui::{Align, Color32, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use std::time::Instant;

// =============================================================================
// TAB 1: ACTUATION & RAPID TRIGGER + LIVE TRAVEL
// =============================================================================

const KEYMAP_COLUMN_GAP: f32 = 14.0;

pub fn render_actuation_rt(
    state: &mut AppUiState,
    ui: &mut egui::Ui,
    actions: &mut Vec<UiOutputAction>,
) {
    state.kb_selected_keys.retain(|&k| k != KEY_RT_BTN);
    industrial_card(ui, 14, |ui| {
        ui.horizontal(|ui| {
            let sel_names: Vec<&str> = state
                .kb_selected_keys
                .iter()
                .take(4)
                .map(|&idx| key_name_by_matrix(idx))
                .collect();
            let sel_summary = if state.kb_selected_keys.is_empty() {
                "chưa chọn phím".to_string()
            } else if state.kb_selected_keys.len() > 4 {
                format!(
                    "{} phím ({}…)",
                    state.kb_selected_keys.len(),
                    sel_names.join(", ")
                )
            } else {
                format!(
                    "{} phím ({})",
                    state.kb_selected_keys.len(),
                    sel_names.join(", ")
                )
            };

            ui.label(plain_text("Chọn phím cần chỉnh", 12.0, TEXT_MUTED));
            ui.add_space(6.0);
            ui.label(sb_text(
                &format!("Đang chọn: {}", sel_summary),
                12.0,
                ACCENT_SIGNAL,
            ));

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if choice_chip(ui, "Bỏ chọn", false) {
                    state.kb_selected_keys.clear();
                }
                if choice_chip(ui, "Tất cả", state.kb_selected_keys.len() >= 87) {
                    state.kb_selected_keys = MIX87_KEYS
                        .iter()
                        .filter(|k| k.matrix_idx != KEY_RT_BTN)
                        .map(|k| k.matrix_idx)
                        .collect();
                }
                let is_wasd = state.kb_selected_keys.len() == 4
                    && WASD_KEYS.iter().all(|k| state.kb_selected_keys.contains(k));
                if choice_chip(ui, "WASD", is_wasd) {
                    state.kb_selected_keys = WASD_KEYS.to_vec();
                }
            });
        });

        ui.add_space(8.0);
        let socd_pairs = state.kb_socd_pairs();
        let live_key = state.kb_last_travel.and_then(|(idx, depth, _, at)| {
            if at.elapsed().as_millis() < 900 {
                Some((idx, depth))
            } else {
                None
            }
        });

        paint_mix87_matrix(
            ui,
            MatrixPaintArgs {
                mode: MatrixMode::ActuationRt,
                selected_keys: &mut state.kb_selected_keys,
                triggers: &state.kb_draft_triggers,
                layer_keys: &state.kb_draft_layers[0],
                default_layer_keys: &state.kb_snap.defaults_layers[0],
                per_key_rgb: &mut state.kb_draft_colors,
                brush_rgb: state.kb_rgb_brush,
                rgb_drag_paint: &mut state.kb_rgb_drag_paint,
                socd_pairs: &socd_pairs,
                dks_slots: &state.kb_draft_dks,
                mt_slots: &state.kb_draft_mt,
                tgl_slots: &state.kb_draft_tgl,
                live_travel: live_key,
            },
        );
    });

    ui.add_space(8.0);

    // Bottom Row: Actuation & RT Controls (left ~62%) + Live Travel & Toggles (right ~38%)
    let primary_idx = state
        .kb_selected_keys
        .first()
        .copied()
        .filter(|&k| (k as usize) < state.kb_draft_triggers.len())
        .unwrap_or(KEY_W) as usize;
    let mut trig = state
        .kb_draft_triggers
        .get(primary_idx)
        .copied()
        .unwrap_or_default();
    let has_selection = !state.kb_selected_keys.is_empty();

    let total_w = ui.available_width();
    let gap = 14.0_f32;
    let left_w = ((total_w - gap) * 0.62).max(420.0);
    let right_w = (total_w - gap - left_w).max(250.0);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;

        // Left: Actuation + RT sliders
        ui.allocate_ui_with_layout(
            Vec2::new(left_w, 250.0),
            Layout::top_down(Align::Min),
            |ui| {
                industrial_card(ui, 12, |ui| {
                    let mut act_mm = trig.actuation_mm();
                    ui.horizontal(|ui| {
                        ui.label(card_title("Điểm kích hoạt"));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(sb_text(&format!("{:.2} mm", act_mm), 18.0, ACCENT_SIGNAL));
                        });
                    });
                    ui.add_space(4.0);

                    let mut act_changed = false;
                    let mut mode_changed = false;
                    let mut prec_changed: Option<u8> = None;
                    let mut rt_press_changed = false;
                    let mut rt_rel_changed = false;
                    let mut dz_top_changed = false;
                    let mut dz_bot_changed = false;
                    let mut sw_changed = false;

                    if machined_fader(ui, "actuation_fader", &mut act_mm, 0.04..=3.40, 0.01)
                        && has_selection
                    {
                        trig.set_actuation_mm(act_mm);
                        act_changed = true;
                    }

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let mut rt_mode = (trig.key_mode & 0x0F).min(2) as usize;
                        ui.label(sb_text("Rapid Trigger", 12.5, TEXT_PRIMARY));
                        ui.add_space(4.0);
                        if segmented_bar(ui, &["Tắt", "RT", "Liên tục"], &mut rt_mode, 52.0)
                            && has_selection
                        {
                            trig.key_mode = rt_mode as u8;
                            mode_changed = true;
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mut prec = (trig.press_precision as usize).min(2);
                            if segmented_bar(ui, &["0.01", "0.005", "0.001"], &mut prec, 44.0)
                                && has_selection
                            {
                                let p_u8 = prec as u8;
                                let pm = trig.rt_press_mm();
                                let rm = trig.rt_release_mm();
                                trig.set_rt_press_mm(pm, p_u8);
                                trig.set_rt_release_mm(rm, p_u8);
                                prec_changed = Some(p_u8);
                            }
                        });
                    });

                    ui.add_space(8.0);
                    let prec = trig.press_precision.min(2);
                    let rel_prec = trig.release_precision.min(2);
                    let step_for = |p: u8| match p {
                        1 => 0.005_f32,
                        2 => 0.001_f32,
                        _ => 0.01_f32,
                    };
                    let (p_min, p_max_hw) = rt_mm_bounds(prec);
                    let (r_min, r_max_hw) = rt_mm_bounds(rel_prec);
                    let box_w = ((ui.available_width() - 10.0) * 0.5).floor().max(160.0);

                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.allocate_ui_with_layout(
                            Vec2::new(box_w, 84.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                recessed_well(ui, 8, |ui| {
                                    let mut rt_press = trig.rt_press_mm();
                                    ui.horizontal(|ui| {
                                        ui.label(plain_text("Độ nhạy nhấn", 12.0, TEXT_MUTED));
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(sb_text(
                                                    &format!("{:.3} mm", rt_press),
                                                    12.5,
                                                    TEXT_PRIMARY,
                                                ));
                                            },
                                        );
                                    });
                                    if machined_fader(
                                        ui,
                                        "rt_press",
                                        &mut rt_press,
                                        p_min..=p_max_hw.min(2.00),
                                        step_for(prec),
                                    ) && has_selection
                                    {
                                        trig.set_rt_press_mm(rt_press, prec);
                                        rt_press_changed = true;
                                    }
                                    let mut dz_top = (trig.press_deadzone as f32) / 100.0;
                                    ui.horizontal(|ui| {
                                        ui.label(plain_text(
                                            &format!("Deadzone trên: {:.2} mm", dz_top),
                                            12.0,
                                            TEXT_MUTED,
                                        ));
                                    });
                                    if machined_fader(ui, "dz_top", &mut dz_top, 0.0..=1.00, 0.01)
                                        && has_selection
                                    {
                                        trig.press_deadzone = (dz_top * 100.0).round() as u8;
                                        dz_top_changed = true;
                                    }
                                });
                            },
                        );
                        ui.add_space(10.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(box_w, 84.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                recessed_well(ui, 8, |ui| {
                                    let mut rt_rel = trig.rt_release_mm();
                                    ui.horizontal(|ui| {
                                        ui.label(plain_text("Độ nhạy nhả", 12.0, TEXT_MUTED));
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(sb_text(
                                                    &format!("{:.3} mm", rt_rel),
                                                    12.5,
                                                    TEXT_PRIMARY,
                                                ));
                                            },
                                        );
                                    });
                                    if machined_fader(
                                        ui,
                                        "rt_release",
                                        &mut rt_rel,
                                        r_min..=r_max_hw.min(2.00),
                                        step_for(rel_prec),
                                    ) && has_selection
                                    {
                                        trig.set_rt_release_mm(rt_rel, rel_prec);
                                        rt_rel_changed = true;
                                    }
                                    let mut dz_bot = (trig.release_deadzone as f32) / 100.0;
                                    ui.horizontal(|ui| {
                                        ui.label(plain_text(
                                            &format!("Deadzone dưới: {:.2} mm", dz_bot),
                                            12.0,
                                            TEXT_MUTED,
                                        ));
                                    });
                                    if machined_fader(ui, "dz_bot", &mut dz_bot, 0.0..=1.00, 0.01)
                                        && has_selection
                                    {
                                        trig.release_deadzone = (dz_bot * 100.0).round() as u8;
                                        dz_bot_changed = true;
                                    }
                                });
                            },
                        );
                    });

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(plain_text("Nhanh", 12.0, TEXT_MUTED));
                        for &p_mm in &[0.10_f32, 0.30, 0.50, 1.20, 2.00] {
                            let active = (trig.actuation_mm() - p_mm).abs() < 0.015;
                            if choice_chip(ui, &format!("{:.1}", p_mm), active) && has_selection {
                                trig.set_actuation_mm(p_mm);
                                act_changed = true;
                            }
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mut sw = trig.switch_type;
                            let sw_lbl = crate::keyboard::layout::switch_type_label(sw);
                            egui::ComboBox::from_id_salt("kb_switch_type")
                                .selected_text(format!("Switch: {}", sw_lbl))
                                .width(138.0)
                                .show_ui(ui, |ui| {
                                    for &(name, id) in SWITCH_TYPES {
                                        if ui.selectable_value(&mut sw, id, name).changed()
                                            && has_selection
                                        {
                                            trig.switch_type = sw;
                                            sw_changed = true;
                                        }
                                    }
                                });
                        });
                    });

                    if act_changed
                        || mode_changed
                        || prec_changed.is_some()
                        || rt_press_changed
                        || rt_rel_changed
                        || dz_top_changed
                        || dz_bot_changed
                        || sw_changed
                    {
                        for &k in &state.kb_selected_keys {
                            let ki = k as usize;
                            if ki < state.kb_draft_triggers.len() {
                                let dst = &mut state.kb_draft_triggers[ki];
                                if sw_changed {
                                    dst.switch_type = trig.switch_type;
                                }
                                if mode_changed {
                                    dst.key_mode = trig.key_mode;
                                }
                                if act_changed {
                                    dst.actuation_raw = trig.actuation_raw;
                                }
                                if let Some(p_u8) = prec_changed {
                                    let pm = dst.rt_press_mm();
                                    let rm = dst.rt_release_mm();
                                    dst.set_rt_press_mm(pm, p_u8);
                                    dst.set_rt_release_mm(rm, p_u8);
                                }
                                if rt_press_changed {
                                    dst.press_precision = trig.press_precision;
                                    dst.rt_press_raw = trig.rt_press_raw;
                                }
                                if rt_rel_changed {
                                    dst.release_precision = trig.release_precision;
                                    dst.rt_release_raw = trig.rt_release_raw;
                                }
                                if dz_top_changed {
                                    dst.press_deadzone = trig.press_deadzone;
                                }
                                if dz_bot_changed {
                                    dst.release_deadzone = trig.release_deadzone;
                                }
                            }
                        }
                    }
                });
            },
        );

        ui.add_space(gap);

        // Right: Live Travel Meter + Tachyon / Bottom RT / Debug Live Travel Stream
        ui.allocate_ui_with_layout(
            Vec2::new(right_w, 250.0),
            Layout::top_down(Align::Min),
            |ui| {
                industrial_card(ui, 12, |ui| {
                    let live_display = state.kb_last_travel.and_then(|(idx, depth, _, at)| {
                        if at.elapsed().as_secs() < 5 {
                            Some((idx, depth))
                        } else {
                            None
                        }
                    });

                    ui.horizontal(|ui| {
                        ui.label(card_title("Hành trình trực tiếp"));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let readout = if let Some((idx, depth_um)) = live_display {
                                format!(
                                    "{} · {:.2} mm",
                                    key_name_by_matrix(idx),
                                    (depth_um as f32) / 1000.0
                                )
                            } else {
                                "Chờ nhấn phím".into()
                            };
                            ui.label(sb_text(
                                &readout,
                                12.5,
                                if live_display.is_some() {
                                    STATUS_GREEN
                                } else {
                                    TEXT_MUTED
                                },
                            ));
                        });
                    });
                    ui.add_space(8.0);

                    // Recessed Travel Gauge with ACT marker
                    recessed_well(ui, 10, |ui| {
                        let act_mm = trig.actuation_mm();
                        ui.label(sb_text(
                            &format!("Kích hoạt {:.2} mm", act_mm),
                            12.0,
                            ACCENT_SIGNAL,
                        ));
                        ui.add_space(4.0);
                        let w = ui.available_width().max(120.0);
                        let (bar_rect, _) =
                            ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::hover());
                        let painter = ui.painter();
                        painter.rect(
                            bar_rect,
                            CONTROL_RADIUS,
                            BG_CONTROL,
                            Stroke::new(1.0_f32, BORDER_SUBTLE),
                            StrokeKind::Inside,
                        );
                        if let Some((_, depth_um)) = live_display {
                            let ratio = ((depth_um as f32) / 3400.0).clamp(0.0, 1.0);
                            let fill_w = (bar_rect.width() * ratio).max(0.0);
                            if fill_w > 1.0 {
                                painter.rect_filled(
                                    Rect::from_min_size(
                                        bar_rect.min,
                                        Vec2::new(fill_w, bar_rect.height()),
                                    ),
                                    CONTROL_RADIUS,
                                    STATUS_GREEN,
                                );
                            }
                        }
                        let act_x =
                            bar_rect.left() + ((act_mm / 3.40).clamp(0.0, 1.0) * bar_rect.width());
                        painter.line_segment(
                            [
                                Pos2::new(act_x, bar_rect.top() - 2.0),
                                Pos2::new(act_x, bar_rect.bottom() + 2.0),
                            ],
                            Stroke::new(2.0_f32, ACCENT_SIGNAL),
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(plain_text("0.00", 12.0, TEXT_MUTED));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(plain_text("3.40 mm", 12.0, TEXT_MUTED));
                            });
                        });
                    });

                    ui.add_space(10.0);

                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_max_width((ui.available_width() - 48.0).max(120.0));
                            ui.label(sb_text("Chế độ Cuồng nộ (Tachyon)", 13.0, TEXT_PRIMARY));
                            ui.label(
                                RichText::new("Giảm độ trễ quét tối đa 0.08 ms")
                                    .size(12.0)
                                    .color(TEXT_MUTED),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            hardware_toggle(ui, &mut state.kb_draft_func.tachyon_mode);
                        });
                    });
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_max_width((ui.available_width() - 48.0).max(120.0));
                            ui.label(sb_text("Rapid Trigger chạm đáy", 13.0, TEXT_PRIMARY));
                            ui.label(
                                RichText::new("Nhả ngay lập tức khi rời điểm đáy 3.4 mm")
                                    .size(12.0)
                                    .color(TEXT_MUTED),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            hardware_toggle(ui, &mut state.kb_draft_func.bottom_rt);
                        });
                    });
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_max_width((ui.available_width() - 48.0).max(120.0));
                            ui.label(sb_text("Cảm biến hành trình trực tiếp", 13.0, TEXT_PRIMARY));
                            ui.label(
                                RichText::new("Luồng đo 0.01 mm thời gian thực")
                                    .size(12.0)
                                    .color(TEXT_MUTED),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mut live = state.kb_live_travel_enabled;
                            if hardware_toggle(ui, &mut live) {
                                state.kb_live_travel_enabled = live;
                                state.kb_pending_debug_toggle = Some((live, Instant::now()));
                                actions.push(UiOutputAction::SetLiveTravel(live));
                            }
                        });
                    });
                });
            },
        );
    });
}

// =============================================================================
// TAB 2: ADVANCED KEYS (SOCD · DKS · MT · TGL)
// =============================================================================

pub fn toggle_dks_point_mask(mask: u16, shift: u16, field_mask: u16, checked: bool) -> u16 {
    (mask & !field_mask) | if checked { 1u16 << shift } else { 0 }
}

pub fn toggle_keymap_modifier(entry: [u8; 3], next_low_mods: u8) -> [u8; 3] {
    let upper = if entry[0] == 16 { entry[1] & 0xF0 } else { 0 };
    let next_mods = upper | (next_low_mods & 0x0F);
    let base_key = if entry[0] == 16 && entry[2] != 0 && !(224..=231).contains(&entry[2]) {
        entry[2]
    } else {
        0
    };
    if base_key != 0 {
        [16, next_mods, base_key]
    } else if next_mods != 0 {
        [16, next_mods, 0]
    } else {
        [255, 0, 0]
    }
}

pub fn find_key_using_slot(layer0: &[[u8; 3]], kind: u8, slot: u8) -> Option<u8> {
    MIX87_KEYS.iter().find_map(|k| {
        let e = layer0
            .get(k.matrix_idx as usize)
            .copied()
            .unwrap_or([255, 0, 0]);
        (e[0] == kind && e[1] == slot).then_some(k.matrix_idx)
    })
}

fn matrix_key_picker_combo(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash,
    cur_matrix: &mut u8,
) -> bool {
    let mut changed = false;
    let cur_lbl = format!("{} (#{})", key_name_by_matrix(*cur_matrix), *cur_matrix);
    egui::ComboBox::from_id_salt(id)
        .selected_text(cur_lbl)
        .width(104.0)
        .show_ui(ui, |ui| {
            for k in MIX87_KEYS.iter().filter(|k| k.matrix_idx != KEY_RT_BTN) {
                if ui
                    .selectable_value(
                        cur_matrix,
                        k.matrix_idx,
                        format!("{} (#{})", k.label(), k.matrix_idx),
                    )
                    .changed()
                {
                    changed = true;
                }
            }
        });
    changed
}

fn hid_picker_combo(ui: &mut egui::Ui, id: impl std::hash::Hash, entry: &mut [u8; 3]) {
    let is_empty = matches!(entry[0], 0 | 255);
    let lbl = if is_empty {
        "Trống".into()
    } else {
        key_entry_label(*entry)
    };
    egui::ComboBox::from_id_salt(id)
        .selected_text(lbl)
        .width(120.0)
        .show_ui(ui, |ui| {
            if ui.selectable_label(is_empty, "Trống (Clear)").clicked() {
                *entry = [255, 0, 0];
            }
            for &(code, name) in KEY_PICKER_OPTIONS {
                let encoded = encode_hid_key_entry(0, code);
                if ui.selectable_label(*entry == encoded, name).clicked() {
                    *entry = encoded;
                }
            }
        });
}

fn restore_default_l0_key(state: &mut AppUiState, matrix_idx: u8) {
    let idx = matrix_idx as usize;
    if idx < state.kb_draft_layers[0].len() && state.kb_draft_layers[0][idx][0] == 148 {
        unlink_existing_socd_partner(
            &mut state.kb_draft_layers[0],
            &mut state.kb_draft_triggers,
            idx,
        );
    }
    if idx < state.kb_draft_layers[0].len() {
        if let Some(def) = state.kb_snap.defaults_layers[0]
            .get(idx)
            .copied()
            .filter(|d| !matches!(d[0], 0 | 255))
        {
            state.kb_draft_layers[0][idx] = def;
        } else if let Some(geom) = crate::keyboard::layout::find_key_geom(matrix_idx) {
            state.kb_draft_layers[0][idx] = geom.default_entry();
        }
    }
    if idx < state.kb_draft_triggers.len() {
        state.kb_draft_triggers[idx].socd_priority = 0;
    }
}

pub fn render_advanced_keys(state: &mut AppUiState, ui: &mut egui::Ui) {
    // 4-card submode switcher
    let total_w = ui.available_width();
    let gap = 10.0_f32;
    let cw = ((total_w - gap * 3.0) / 4.0).max(160.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (mode, title, sub) in [
            (
                AdvKeySubMode::Socd,
                "SOCD / Snap Tap",
                "Ưu tiên phím đối nghịch A/D",
            ),
            (
                AdvKeySubMode::Dks,
                "DKS 4 điểm",
                "Gán 4 hành động theo độ sâu",
            ),
            (AdvKeySubMode::Mt, "Mod-Tap (MT)", "Nhấn nhanh vs Giữ lâu"),
            (
                AdvKeySubMode::Tgl,
                "Toggle (TGL)",
                "Bấm bật / bấm tắt giữ phím",
            ),
        ] {
            let active = state.kb_adv_mode == mode;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(cw, 54.0), Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                state.kb_adv_mode = mode;
            }
            let painter = ui.painter();
            painter.rect(
                rect,
                CARD_RADIUS,
                if active { ACCENT_SIGNAL_DIM } else { BG_PANEL },
                Stroke::new(
                    1.0_f32,
                    if active {
                        STATUS_AMBER
                    } else if resp.hovered() {
                        BORDER_STRONG
                    } else {
                        BORDER_SUBTLE
                    },
                ),
                StrokeKind::Inside,
            );
            painter.text(
                Pos2::new(rect.left() + 12.0, rect.top() + 19.0),
                egui::Align2::LEFT_CENTER,
                title,
                FontId::new(12.5, family_semibold()),
                if active { STATUS_AMBER } else { TEXT_PRIMARY },
            );
            painter.text(
                Pos2::new(rect.left() + 12.0, rect.top() + 37.0),
                egui::Align2::LEFT_CENTER,
                sub,
                FontId::new(12.0, egui::FontFamily::Proportional),
                TEXT_MUTED,
            );
        }
    });

    ui.add_space(8.0);

    let left_w = ((total_w - 14.0) * 0.64).max(430.0);
    let right_w = (total_w - 14.0 - left_w).max(250.0);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;

        // Left Configurator
        ui.allocate_ui_with_layout(Vec2::new(left_w, 500.0), Layout::top_down(Align::Min), |ui| {
            industrial_card(ui, 16, |ui| match state.kb_adv_mode {
                AdvKeySubMode::Socd => {
                    ui.horizontal(|ui| {
                        ui.label(card_title("Cặp phím SOCD"));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(sb_text(
                                "Dừng tâm tức thì (CS2, Valorant)",
                                12.0,
                                STATUS_AMBER,
                            ));
                        });
                    });
                    ui.add_space(10.0);

                    recessed_well(ui, 14, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(plain_text("Phím 1", 12.0, TEXT_MUTED));
                            matrix_key_picker_combo(ui, "socd_k1", &mut state.kb_socd_pick_key1);

                            ui.label(sb_text("↔", 14.0, STATUS_AMBER));

                            ui.label(plain_text("Phím 2", 12.0, TEXT_MUTED));
                            matrix_key_picker_combo(ui, "socd_k2", &mut state.kb_socd_pick_key2);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if choice_chip(
                                    ui,
                                    "A/D",
                                    state.kb_socd_pick_key1 == KEY_A
                                        && state.kb_socd_pick_key2 == KEY_D,
                                ) {
                                    state.kb_socd_pick_key1 = KEY_A;
                                    state.kb_socd_pick_key2 = KEY_D;
                                }
                                if choice_chip(
                                    ui,
                                    "W/S",
                                    state.kb_socd_pick_key1 == KEY_W
                                        && state.kb_socd_pick_key2 == KEY_S,
                                ) {
                                    state.kb_socd_pick_key1 = KEY_W;
                                    state.kb_socd_pick_key2 = KEY_S;
                                }
                            });
                        });
                    });

                    ui.add_space(8.0);
                    ui.label(plain_text(
                        "Khi nhấn cả hai phím cùng lúc",
                        12.0,
                        TEXT_MUTED,
                    ));
                    ui.add_space(6.0);

                    let k1_lbl = key_name_by_matrix(state.kb_socd_pick_key1);
                    let k2_lbl = key_name_by_matrix(state.kb_socd_pick_key2);
                    let opts = [
                        (0u8, "Ưu tiên phím nhấn sau cùng (Last Input)".to_string(), format!("Nhấn {} khi đang giữ {} sẽ cắt {} ngay để dừng tâm tức thì.", k2_lbl, k1_lbl, k1_lbl)),
                        (3u8, "Trung lập (Neutral / Triệt tiêu)".to_string(), format!("Giữ cả {} và {} cùng lúc sẽ đứng yên hoàn toàn.", k1_lbl, k2_lbl)),
                        (1u8, format!("Ưu tiên Phím 1 ({})", k1_lbl), format!("Phím {} luôn thắng khi giữ cả hai.", k1_lbl)),
                        (2u8, format!("Ưu tiên Phím 2 ({})", k2_lbl), format!("Phím {} luôn thắng khi giữ cả hai.", k2_lbl)),
                    ];

                    for (code, title, desc) in &opts {
                        let sel = state.kb_socd_pick_prio == *code;
                        let w = ui.available_width();
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 52.0), Sense::click());
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if resp.clicked() {
                            state.kb_socd_pick_prio = *code;
                        }
                        let painter = ui.painter();
                        painter.rect(
                            rect,
                            CARD_RADIUS,
                            if sel { ACCENT_SIGNAL_DIM } else { BG_WELL },
                            Stroke::new(1.0_f32, if sel { ACCENT_SIGNAL } else { BORDER_SUBTLE }),
                            StrokeKind::Inside,
                        );
                        let dot = Rect::from_min_size(Pos2::new(rect.left() + 12.0, rect.center().y - 5.0), Vec2::splat(10.0));
                        painter.rect(
                            dot,
                            CONTROL_RADIUS,
                            if sel { ACCENT_SIGNAL } else { Color32::TRANSPARENT },
                            Stroke::new(1.0_f32, if sel { ACCENT_SIGNAL } else { BORDER_STRONG }),
                            StrokeKind::Inside,
                        );
                        painter.text(
                            Pos2::new(rect.left() + 32.0, rect.top() + 17.0),
                            egui::Align2::LEFT_CENTER,
                            title,
                            FontId::new(13.0, family_semibold()),
                            TEXT_PRIMARY,
                        );
                        painter.text(
                            Pos2::new(rect.left() + 32.0, rect.top() + 35.0),
                            egui::Align2::LEFT_CENTER,
                            desc,
                            FontId::new(12.0, egui::FontFamily::Proportional),
                            TEXT_MUTED,
                        );
                        ui.add_space(6.0);
                    }

                    ui.add_space(6.0);
                    if action_button_primary(
                        ui,
                        state.kb_socd_pick_key1 != state.kb_socd_pick_key2,
                        "Lưu cặp SOCD",
                        220.0,
                    ) {
                        assign_socd_pair_clean(
                            &mut state.kb_draft_layers[0],
                            &mut state.kb_draft_triggers,
                            state.kb_socd_pick_key1,
                            state.kb_socd_pick_key2,
                            state.kb_socd_pick_prio,
                        );
                    }
                }
                AdvKeySubMode::Dks => {
                    ui.label(card_title("Phím 4 điểm (DKS)"));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(sb_text("Phím nguồn:", 13.0, TEXT_PRIMARY));
                        if matrix_key_picker_combo(ui, "dks_key", &mut state.kb_dks_target_key) {
                            if let Some(&e) = state.kb_draft_layers[0].get(state.kb_dks_target_key as usize) {
                                if e[0] == 144 && (e[1] as usize) < state.kb_draft_dks.len() {
                                    state.kb_selected_dks_slot = e[1] as usize;
                                }
                            }
                        }
                        ui.add_space(10.0);
                        ui.label(sb_text("Slot DKS:", 13.0, TEXT_PRIMARY));
                        let sel_tag = if let Some(k) = find_key_using_slot(
                            &state.kb_draft_layers[0],
                            144,
                            state.kb_selected_dks_slot as u8,
                        ) {
                            format!("DKS #{} ({})", state.kb_selected_dks_slot + 1, key_name_by_matrix(k))
                        } else {
                            format!("DKS #{}", state.kb_selected_dks_slot + 1)
                        };
                        egui::ComboBox::from_id_salt("dks_slot")
                            .selected_text(sel_tag)
                            .width(124.0)
                            .show_ui(ui, |ui| {
                                for s in 0..state.kb_draft_dks.len() {
                                    let opt_tag = if let Some(k) =
                                        find_key_using_slot(&state.kb_draft_layers[0], 144, s as u8)
                                    {
                                        format!("DKS #{} ({})", s + 1, key_name_by_matrix(k))
                                    } else {
                                        format!("DKS #{}", s + 1)
                                    };
                                    ui.selectable_value(&mut state.kb_selected_dks_slot, s, opt_tag);
                                }
                            });
                    });
                    ui.add_space(10.0);
                    let slot = &mut state.kb_draft_dks[state.kb_selected_dks_slot];
                    recessed_well(ui, 12, |ui| {
                        ui.horizontal(|ui| {
                            let defaults = [10u8, 30, 30, 10];
                            for (pi, lbl) in ["Nhấn nhẹ", "Chạm đáy", "Bắt đầu nhả", "Thả hết"].iter().enumerate() {
                                let eff = if slot.points[pi] == 0 {
                                    defaults[pi]
                                } else {
                                    slot.points[pi]
                                };
                                let mut mm = (eff as f32) / 10.0;
                                ui.vertical(|ui| {
                                    ui.label(plain_text(&format!("{}: {:.1}mm", lbl, mm), 12.0, TEXT_MUTED));
                                    if ui
                                        .add(
                                            egui::DragValue::new(&mut mm)
                                                .range(0.4..=3.4)
                                                .clamp_existing_to_range(false)
                                                .speed(0.1),
                                        )
                                        .changed()
                                    {
                                        for (di, dp) in slot.points.iter_mut().enumerate() {
                                            if *dp == 0 {
                                                *dp = defaults[di];
                                            }
                                        }
                                        slot.points[pi] = (mm * 10.0).round().clamp(4.0, 34.0) as u8;
                                    }
                                });
                            }
                        });
                        ui.add_space(8.0);
                        for (ai, action) in slot.actions.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(sb_text(&format!("Hành động {}:", ai + 1), 12.0, TEXT_SECONDARY));
                                hid_picker_combo(ui, ("dks_act", state.kb_selected_dks_slot, ai), &mut action.key);
                                for (shift, field_mask, tag) in [
                                    (0u16, 0x0007u16, "Đ1"),
                                    (3u16, 0x0038u16, "Đáy"),
                                    (6u16, 0x01C0u16, "Nhả"),
                                    (9u16, 0x0200u16, "Hết"),
                                ] {
                                    let mut checked = (action.mask & field_mask) != 0;
                                    if ui.checkbox(&mut checked, tag).changed() {
                                        for (di, dp) in slot.points.iter_mut().enumerate() {
                                            if *dp == 0 {
                                                *dp = [10, 30, 30, 10][di];
                                            }
                                        }
                                        action.mask = toggle_dks_point_mask(
                                            action.mask,
                                            shift,
                                            field_mask,
                                            checked,
                                        );
                                    }
                                }
                            });
                        }
                    });
                    ui.add_space(10.0);
                    let dks_ready = slot
                        .actions
                        .iter()
                        .any(|a| !matches!(a.key[0], 0 | 255) && a.mask != 0);
                    if action_button_primary(ui, dks_ready, "Gán DKS vào phím", 230.0) {
                        let k = state.kb_dks_target_key as usize;
                        if k < state.kb_draft_layers[0].len() {
                            if state.kb_draft_layers[0][k][0] == 148 {
                                unlink_existing_socd_partner(
                                    &mut state.kb_draft_layers[0],
                                    &mut state.kb_draft_triggers,
                                    k,
                                );
                            }
                            state.kb_draft_layers[0][k] = [144, state.kb_selected_dks_slot as u8, 0];
                        }
                    }
                }
                AdvKeySubMode::Mt => {
                    ui.label(card_title("Mod-Tap: nhấn nhanh / giữ lâu"));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(sb_text("Phím nguồn:", 13.0, TEXT_PRIMARY));
                        if matrix_key_picker_combo(ui, "mt_key", &mut state.kb_mt_target_key) {
                            if let Some(&e) = state.kb_draft_layers[0].get(state.kb_mt_target_key as usize) {
                                if e[0] == 146 && (e[1] as usize) < state.kb_draft_mt.len() {
                                    state.kb_selected_mt_slot = e[1] as usize;
                                    state.kb_mt_hold_ds = e[2].clamp(5, 100);
                                }
                            }
                        }
                        ui.add_space(10.0);
                        ui.label(sb_text("Slot MT:", 13.0, TEXT_PRIMARY));
                        let sel_tag = if let Some(k) = find_key_using_slot(
                            &state.kb_draft_layers[0],
                            146,
                            state.kb_selected_mt_slot as u8,
                        ) {
                            format!("MT #{} ({})", state.kb_selected_mt_slot + 1, key_name_by_matrix(k))
                        } else {
                            format!("MT #{}", state.kb_selected_mt_slot + 1)
                        };
                        egui::ComboBox::from_id_salt("mt_slot")
                            .selected_text(sel_tag)
                            .width(124.0)
                            .show_ui(ui, |ui| {
                                for s in 0..state.kb_draft_mt.len() {
                                    let opt_tag = if let Some(k) =
                                        find_key_using_slot(&state.kb_draft_layers[0], 146, s as u8)
                                    {
                                        format!("MT #{} ({})", s + 1, key_name_by_matrix(k))
                                    } else {
                                        format!("MT #{}", s + 1)
                                    };
                                    ui.selectable_value(&mut state.kb_selected_mt_slot, s, opt_tag);
                                }
                            });
                    });
                    ui.add_space(10.0);
                    let mt = &mut state.kb_draft_mt[state.kb_selected_mt_slot];
                    recessed_well(ui, 12, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(sb_text("Nhấn nhanh (Tap):", 13.0, TEXT_PRIMARY));
                            hid_picker_combo(ui, ("mt_tap", state.kb_selected_mt_slot), &mut mt.tap_key);
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(sb_text("Giữ lâu (Hold):", 13.0, TEXT_PRIMARY));
                            hid_picker_combo(ui, ("mt_hold", state.kb_selected_mt_slot), &mut mt.hold_key);
                        });
                        ui.add_space(8.0);
                        let mut hold_ms = (state.kb_mt_hold_ds as f32) * 10.0;
                        ui.horizontal(|ui| {
                            ui.label(sb_text("Ngưỡng thời gian giữ:", 13.0, TEXT_PRIMARY));
                            ui.label(sb_text(&format!("{} ms", hold_ms.round() as u16), 13.0, ACCENT_SIGNAL));
                        });
                        if machined_fader(ui, "mt_delay", &mut hold_ms, 50.0..=1000.0, 10.0) {
                            state.kb_mt_hold_ds = (hold_ms / 10.0).round().clamp(5.0, 100.0) as u8;
                            let k = state.kb_mt_target_key as usize;
                            if let Some(entry) = state.kb_draft_layers[0].get_mut(k) {
                                if entry[0] == 146 && entry[1] == state.kb_selected_mt_slot as u8 {
                                    entry[2] = state.kb_mt_hold_ds;
                                }
                            }
                        }
                    });
                    ui.add_space(10.0);
                    let mt_ready = !matches!(mt.tap_key[0], 0 | 255)
                        && !matches!(mt.hold_key[0], 0 | 255);
                    if action_button_primary(ui, mt_ready, "Gán Mod-Tap vào phím", 240.0) {
                        let k = state.kb_mt_target_key as usize;
                        if k < state.kb_draft_layers[0].len() {
                            if state.kb_draft_layers[0][k][0] == 148 {
                                unlink_existing_socd_partner(
                                    &mut state.kb_draft_layers[0],
                                    &mut state.kb_draft_triggers,
                                    k,
                                );
                            }
                            state.kb_draft_layers[0][k] =
                                [146, state.kb_selected_mt_slot as u8, state.kb_mt_hold_ds];
                        }
                    }
                }
                AdvKeySubMode::Tgl => {
                    ui.label(card_title("Toggle: bấm để giữ, bấm lại để nhả"));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(sb_text("Phím nguồn:", 13.0, TEXT_PRIMARY));
                        if matrix_key_picker_combo(ui, "tgl_key", &mut state.kb_tgl_target_key) {
                            if let Some(&e) = state.kb_draft_layers[0].get(state.kb_tgl_target_key as usize) {
                                if e[0] == 145 && (e[1] as usize) < state.kb_draft_tgl.len() {
                                    state.kb_selected_tgl_slot = e[1] as usize;
                                }
                            }
                        }
                        ui.add_space(10.0);
                        ui.label(sb_text("Slot TGL:", 13.0, TEXT_PRIMARY));
                        let sel_tag = if let Some(k) = find_key_using_slot(
                            &state.kb_draft_layers[0],
                            145,
                            state.kb_selected_tgl_slot as u8,
                        ) {
                            format!("TGL #{} ({})", state.kb_selected_tgl_slot + 1, key_name_by_matrix(k))
                        } else {
                            format!("TGL #{}", state.kb_selected_tgl_slot + 1)
                        };
                        egui::ComboBox::from_id_salt("tgl_slot")
                            .selected_text(sel_tag)
                            .width(124.0)
                            .show_ui(ui, |ui| {
                                for s in 0..state.kb_draft_tgl.len() {
                                    let opt_tag = if let Some(k) =
                                        find_key_using_slot(&state.kb_draft_layers[0], 145, s as u8)
                                    {
                                        format!("TGL #{} ({})", s + 1, key_name_by_matrix(k))
                                    } else {
                                        format!("TGL #{}", s + 1)
                                    };
                                    ui.selectable_value(&mut state.kb_selected_tgl_slot, s, opt_tag);
                                }
                            });
                    });
                    ui.add_space(10.0);
                    let tgl = &mut state.kb_draft_tgl[state.kb_selected_tgl_slot];
                    recessed_well(ui, 12, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(sb_text("Phím giữ liên tục:", 13.0, TEXT_PRIMARY));
                            hid_picker_combo(ui, ("tgl_act", state.kb_selected_tgl_slot), &mut tgl.key);
                        });
                    });
                    ui.add_space(10.0);
                    let tgl_ready = !matches!(tgl.key[0], 0 | 255);
                    if action_button_primary(ui, tgl_ready, "Gán Toggle vào phím", 240.0) {
                        let k = state.kb_tgl_target_key as usize;
                        if k < state.kb_draft_layers[0].len() {
                            if state.kb_draft_layers[0][k][0] == 148 {
                                unlink_existing_socd_partner(
                                    &mut state.kb_draft_layers[0],
                                    &mut state.kb_draft_triggers,
                                    k,
                                );
                            }
                            state.kb_draft_layers[0][k] = [145, state.kb_selected_tgl_slot as u8, 0];
                        }
                    }
                }
            });
        });

        ui.add_space(14.0);

        // Right: Active Advanced Slots Roster
        ui.allocate_ui_with_layout(Vec2::new(right_w, 500.0), Layout::top_down(Align::Min), |ui| {
            industrial_card(ui, 16, |ui| {
                ui.label(card_title("Đang gán (Layer 0)"));
                ui.add_space(10.0);

                let mut to_clear: Vec<u8> = Vec::new();
                let mut edit_socd: Option<(u8, u8, u8)> = None;
                let mut edit_adv: Option<(AdvKeySubMode, u8, u8, u8)> = None;
                let socd_pairs = state.kb_socd_pairs();
                for (i, p) in socd_pairs.iter().enumerate() {
                    let prio_s = match p.priority {
                        1 => format!("Ưu tiên {}", key_name_by_matrix(p.key1_idx)),
                        2 => format!("Ưu tiên {}", key_name_by_matrix(p.key2_idx)),
                        3 => "Neutral".into(),
                        _ => "Last Input".into(),
                    };
                    recessed_well(ui, 10, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(sb_text(
                                &format!(
                                    "SOCD {}: {} ↔ {}",
                                    i + 1,
                                    key_name_by_matrix(p.key1_idx),
                                    key_name_by_matrix(p.key2_idx)
                                ),
                                12.5,
                                STATUS_AMBER,
                            ));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if choice_chip(ui, "XÓA", false) {
                                    to_clear.push(p.key1_idx);
                                    to_clear.push(p.key2_idx);
                                }
                                if choice_chip(ui, "SỬA", false) {
                                    edit_socd = Some((p.key1_idx, p.key2_idx, p.priority));
                                }
                            });
                        });
                        ui.label(RichText::new(prio_s).size(12.0).color(TEXT_MUTED));
                    });
                    ui.add_space(6.0);
                }

                for (k, &entry) in state.kb_draft_layers[0].iter().enumerate().take(MAX_KEYS) {
                    let tag = match entry[0] {
                        144 => Some((format!("DKS #{}", entry[1] + 1), STATUS_VIOLET, AdvKeySubMode::Dks)),
                        146 => Some((format!("MT #{}", entry[1] + 1), ACCENT_SIGNAL_HOVER, AdvKeySubMode::Mt)),
                        145 => Some((format!("TGL #{}", entry[1] + 1), STATUS_GREEN, AdvKeySubMode::Tgl)),
                        _ => None,
                    };
                    if let Some((lbl, col, mode)) = tag {
                        recessed_well(ui, 10, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(sb_text(
                                    &format!("{}  {}", lbl, key_name_by_matrix(k as u8)),
                                    12.5,
                                    col,
                                ));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if choice_chip(ui, "XÓA", false) {
                                        to_clear.push(k as u8);
                                    }
                                    if choice_chip(ui, "SỬA", false) {
                                        edit_adv = Some((mode, k as u8, entry[1], entry[2]));
                                    }
                                });
                            });
                        });
                        ui.add_space(6.0);
                    }
                }

                if let Some((k1, k2, prio)) = edit_socd {
                    state.kb_adv_mode = AdvKeySubMode::Socd;
                    state.kb_socd_pick_key1 = k1;
                    state.kb_socd_pick_key2 = k2;
                    state.kb_socd_pick_prio = prio;
                }
                if let Some((mode, key_idx, slot, extra)) = edit_adv {
                    state.kb_adv_mode = mode;
                    match mode {
                        AdvKeySubMode::Dks => {
                            state.kb_dks_target_key = key_idx;
                            state.kb_selected_dks_slot =
                                (slot as usize).min(state.kb_draft_dks.len().saturating_sub(1));
                        }
                        AdvKeySubMode::Mt => {
                            state.kb_mt_target_key = key_idx;
                            state.kb_selected_mt_slot =
                                (slot as usize).min(state.kb_draft_mt.len().saturating_sub(1));
                            state.kb_mt_hold_ds = extra.clamp(5, 100);
                        }
                        AdvKeySubMode::Tgl => {
                            state.kb_tgl_target_key = key_idx;
                            state.kb_selected_tgl_slot =
                                (slot as usize).min(state.kb_draft_tgl.len().saturating_sub(1));
                        }
                        AdvKeySubMode::Socd => {}
                    }
                }

                for idx in to_clear {
                    restore_default_l0_key(state, idx);
                }

                if socd_pairs.is_empty()
                    && !state.kb_draft_layers[0]
                        .iter()
                        .any(|e| matches!(e[0], 144..=146))
                {
                    ui.label(
                        RichText::new("Chưa có phím nâng cao nào được gán. Hãy chọn cặp phím bên trái để kích hoạt.")
                            .size(12.5)
                            .color(TEXT_MUTED),
                    );
                }
            });
        });
    });
}

// =============================================================================
// TAB 3: KEYMAP (4 LAYERS) + 16-SLOT MACRO EDITOR
// =============================================================================

pub fn render_keymap_macro(state: &mut AppUiState, ui: &mut egui::Ui) {
    industrial_card(ui, 14, |ui| {
        ui.horizontal(|ui| {
            ui.label(card_title("Layer"));
            ui.add_space(8.0);
            let mut layer = (state.kb_active_layer as usize).min(3);
            if segmented_bar(
                ui,
                &["Win (L0)", "FN (L1)", "Mac (L2)", "Mac FN (L3)"],
                &mut layer,
                82.0,
            ) {
                state.kb_active_layer = layer as u8;
            }
        });
        ui.add_space(8.0);

        let cur_l = (state.kb_active_layer as usize).min(3);
        let socd = extract_socd_pairs(&state.kb_draft_layers[0], &state.kb_draft_triggers);
        paint_mix87_matrix(
            ui,
            MatrixPaintArgs {
                mode: MatrixMode::Keymap(cur_l as u8),
                selected_keys: &mut state.kb_selected_keys,
                triggers: &state.kb_draft_triggers,
                layer_keys: &state.kb_draft_layers[cur_l],
                default_layer_keys: &state.kb_snap.defaults_layers[cur_l],
                per_key_rgb: &mut state.kb_draft_colors,
                brush_rgb: state.kb_rgb_brush,
                rgb_drag_paint: &mut state.kb_rgb_drag_paint,
                socd_pairs: &socd,
                dks_slots: &state.kb_draft_dks,
                mt_slots: &state.kb_draft_mt,
                tgl_slots: &state.kb_draft_tgl,
                live_travel: None,
            },
        );
    });

    ui.add_space(8.0);

    let total_w = ui.available_width();
    let half_w = ((total_w - KEYMAP_COLUMN_GAP) * 0.5).max(320.0);
    let sel_key = state.kb_selected_keys.first().copied().unwrap_or(KEY_W);
    let cur_l = (state.kb_active_layer as usize).min(3);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        // Left: Key Remapper
        ui.allocate_ui_with_layout(
            Vec2::new(half_w, 360.0),
            Layout::top_down(Align::Min),
            |ui| {
                industrial_card(ui, 14, |ui| {
                    let k_idx = sel_key as usize;
                    let cur_entry = state.kb_draft_layers[cur_l]
                        .get(k_idx)
                        .copied()
                        .unwrap_or([255, 0, 0]);
                    ui.horizontal(|ui| {
                        ui.label(card_title(&format!(
                            "Gán lại phím {} (L{})",
                            key_name_by_matrix(sel_key),
                            cur_l
                        )));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(sb_text(&key_entry_label(cur_entry), 12.5, ACCENT_SIGNAL));
                        });
                    });
                    ui.add_space(8.0);

                    ui.horizontal_wrapped(|ui| {
                        let mut entry = cur_entry;
                        let mut modified = false;
                        let mut mods = if entry[0] == 16 { entry[1] } else { 0 };
                        let mut code = decode_hid_picker_code(entry);
                        let mut c = (mods & 1) != 0;
                        let mut s = (mods & 2) != 0;
                        let mut a = (mods & 4) != 0;
                        let mut w = (mods & 8) != 0;
                        let mut chk_changed = false;
                        if ui.checkbox(&mut c, "Ctrl").changed() {
                            chk_changed = true;
                        }
                        if ui.checkbox(&mut s, "Shift").changed() {
                            chk_changed = true;
                        }
                        if ui.checkbox(&mut a, "Alt").changed() {
                            chk_changed = true;
                        }
                        if ui.checkbox(&mut w, "Win").changed() {
                            chk_changed = true;
                        }
                        if chk_changed {
                            let next_low = u8::from(c)
                                | (u8::from(s) << 1)
                                | (u8::from(a) << 2)
                                | (u8::from(w) << 3);
                            entry = toggle_keymap_modifier(cur_entry, next_low);
                            mods = if entry[0] == 16 { entry[1] } else { 0 };
                            code = decode_hid_picker_code(entry);
                            modified = true;
                        }

                        let cur_hid = decode_hid_picker_code(entry);
                        let picker_text = if entry[0] == 16 && (code != 0 || mods != 0) {
                            format!("Phím: {}", key_entry_label(entry))
                        } else {
                            "Chọn phím...".into()
                        };
                        egui::ComboBox::from_id_salt("kb_remap_hid")
                            .selected_text(picker_text)
                            .width(150.0)
                            .show_ui(ui, |ui| {
                                for &(kc, kname) in KEY_PICKER_OPTIONS {
                                    if ui.selectable_label(cur_hid == kc, kname).clicked() {
                                        code = kc;
                                        entry = if (224..=231).contains(&code) {
                                            encode_hid_key_entry(0, code)
                                        } else {
                                            encode_hid_key_entry(mods, code)
                                        };
                                        modified = true;
                                    }
                                }
                            });
                        if modified && k_idx < state.kb_draft_layers[cur_l].len() {
                            if cur_l == 0 && state.kb_draft_layers[0][k_idx][0] == 148 {
                                unlink_existing_socd_partner(
                                    &mut state.kb_draft_layers[0],
                                    &mut state.kb_draft_triggers,
                                    k_idx,
                                );
                            }
                            state.kb_draft_layers[cur_l][k_idx] = entry;
                        }
                    });

                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        for (lbl, e) in [
                            ("FN1", [240u8, 255, 1]),
                            ("FN2", [240, 255, 2]),
                            ("Âm lượng +", [48, 0xE9, 0]),
                            ("Âm lượng -", [48, 0xEA, 0]),
                            ("Phát/Dừng", [48, 0xCD, 0]),
                            ("Tắt tiếng", [48, 0xE2, 0]),
                            ("Chuột Trái", [32, 1, 0]),
                            ("Chuột Phải", [32, 2, 0]),
                            ("Chuột Giữa", [32, 4, 0]),
                            ("Cuộn Lên", [33, 0, 1]),
                            ("Cuộn Xuống", [33, 0, 255]),
                            ("Vô hiệu hóa", [255, 0, 0]),
                        ] {
                            if choice_chip(ui, lbl, cur_entry == e)
                                && k_idx < state.kb_draft_layers[cur_l].len()
                            {
                                if cur_l == 0 && state.kb_draft_layers[0][k_idx][0] == 148 {
                                    unlink_existing_socd_partner(
                                        &mut state.kb_draft_layers[0],
                                        &mut state.kb_draft_triggers,
                                        k_idx,
                                    );
                                }
                                state.kb_draft_layers[cur_l][k_idx] = e;
                            }
                        }
                    });

                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        let m_cur = if cur_entry[0] == 112 {
                            (cur_entry[1] as usize).min(MAX_MACROS - 1)
                        } else {
                            state.kb_selected_macro.min(MAX_MACROS - 1)
                        };
                        let mut m_pick = m_cur;
                        ui.label(plain_text("Macro", 12.0, TEXT_MUTED));
                        egui::ComboBox::from_id_salt("kb_remap_macro_pick")
                            .selected_text(format!("Macro #{}", m_pick + 1))
                            .width(108.0)
                            .show_ui(ui, |ui| {
                                for s in 0..MAX_MACROS {
                                    let is_assigned_here =
                                        cur_entry[0] == 112 && cur_entry[1] as usize == s;
                                    if ui
                                        .selectable_label(
                                            is_assigned_here,
                                            format!("Macro #{}", s + 1),
                                        )
                                        .clicked()
                                        && k_idx < state.kb_draft_layers[cur_l].len()
                                    {
                                        if cur_l == 0 && state.kb_draft_layers[0][k_idx][0] == 148 {
                                            unlink_existing_socd_partner(
                                                &mut state.kb_draft_layers[0],
                                                &mut state.kb_draft_triggers,
                                                k_idx,
                                            );
                                        }
                                        m_pick = s;
                                        state.kb_selected_macro = s;
                                        state.kb_draft_layers[cur_l][k_idx] = [112, s as u8, 0];
                                    }
                                }
                            });
                        if action_button_secondary(ui, true, "Gán Macro", 92.0)
                            && k_idx < state.kb_draft_layers[cur_l].len()
                        {
                            if cur_l == 0 && state.kb_draft_layers[0][k_idx][0] == 148 {
                                unlink_existing_socd_partner(
                                    &mut state.kb_draft_layers[0],
                                    &mut state.kb_draft_triggers,
                                    k_idx,
                                );
                            }
                            state.kb_draft_layers[cur_l][k_idx] = [112, m_pick as u8, 0];
                        }
                        if action_button_secondary(ui, true, "Khôi phục mặc định", 148.0)
                            && k_idx < state.kb_draft_layers[cur_l].len()
                        {
                            if cur_l == 0 {
                                restore_default_l0_key(state, sel_key);
                            } else {
                                state.kb_draft_layers[cur_l][k_idx] = state.kb_snap.defaults_layers
                                    [cur_l]
                                    .get(k_idx)
                                    .copied()
                                    .unwrap_or([255, 0, 0]);
                            }
                        }
                    });
                });
            },
        );

        ui.add_space(KEYMAP_COLUMN_GAP);

        // Right: 16-Slot Macro Editor
        ui.allocate_ui_with_layout(
            Vec2::new(half_w, 360.0),
            Layout::top_down(Align::Min),
            |ui| {
                industrial_card(ui, 14, |ui| {
                    let m_idx = state.kb_selected_macro.min(MAX_MACROS - 1);
                    ui.horizontal(|ui| {
                        ui.label(card_title("Soạn macro"));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            egui::ComboBox::from_id_salt("kb_macro_slot")
                                .selected_text(format!(
                                    "Macro #{} ({} bước)",
                                    m_idx + 1,
                                    state.kb_draft_macros[m_idx].events.len()
                                ))
                                .width(146.0)
                                .show_ui(ui, |ui| {
                                    for s in 0..MAX_MACROS {
                                        ui.selectable_value(
                                            &mut state.kb_selected_macro,
                                            s,
                                            format!(
                                                "Macro #{} ({} bước)",
                                                s + 1,
                                                state.kb_draft_macros[s].events.len()
                                            ),
                                        );
                                    }
                                });
                        });
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(plain_text("Chế độ phát", 12.0, TEXT_MUTED));
                        let mut pmode =
                            macro_play_mode_to_ui(state.kb_draft_macros[m_idx].play_mode);
                        if segmented_bar(
                            ui,
                            &["Chạy 1 lần", "Giữ lặp", "Bấm bật/tắt"],
                            &mut pmode,
                            78.0,
                        ) {
                            state.kb_draft_macros[m_idx].play_mode = ui_to_macro_play_mode(pmode);
                        }
                    });

                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        egui::ComboBox::from_id_salt("macro_add_key")
                            .selected_text(crate::keyboard::layout::hid_usage_short_label(
                                state.kb_new_macro_key,
                            ))
                            .width(108.0)
                            .show_ui(ui, |ui| {
                                for &(kc, kname) in KEY_PICKER_OPTIONS {
                                    ui.selectable_value(&mut state.kb_new_macro_key, kc, kname);
                                }
                            });
                        ui.label(plain_text("Trễ ms:", 12.0, TEXT_MUTED));
                        ui.add(
                            egui::DragValue::new(&mut state.kb_new_macro_delay)
                                .range(5..=2000)
                                .speed(5),
                        );
                        if action_button_primary(ui, true, "+ Thêm phím", 104.0) {
                            let d = state.kb_new_macro_delay.max(5);
                            if state.kb_draft_macros[m_idx].events.is_empty()
                                && state.kb_draft_macros[m_idx].play_mode == 0
                            {
                                state.kb_draft_macros[m_idx].play_mode = 1;
                            }
                            state.kb_draft_macros[m_idx]
                                .events
                                .push(make_macro_event_for_hid(state.kb_new_macro_key, true, d));
                            state.kb_draft_macros[m_idx]
                                .events
                                .push(make_macro_event_for_hid(state.kb_new_macro_key, false, d));
                        }
                        if action_button_danger(
                            ui,
                            !state.kb_draft_macros[m_idx].events.is_empty(),
                            "Xóa hết",
                            74.0,
                        ) {
                            state.kb_draft_macros[m_idx].events.clear();
                        }
                    });

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(plain_text("Thêm chuột", 12.0, TEXT_MUTED));
                        let d = state.kb_new_macro_delay.max(5);
                        if choice_chip(ui, "+ Chuột Trái", false) {
                            if state.kb_draft_macros[m_idx].events.is_empty()
                                && state.kb_draft_macros[m_idx].play_mode == 0
                            {
                                state.kb_draft_macros[m_idx].play_mode = 1;
                            }
                            state.kb_draft_macros[m_idx].events.push(KbMacroEvent {
                                kind: 3,
                                code: 1,
                                down: true,
                                delay_ms: d,
                            });
                            state.kb_draft_macros[m_idx].events.push(KbMacroEvent {
                                kind: 3,
                                code: 1,
                                down: false,
                                delay_ms: d,
                            });
                        }
                        if choice_chip(ui, "+ Chuột Phải", false) {
                            if state.kb_draft_macros[m_idx].events.is_empty()
                                && state.kb_draft_macros[m_idx].play_mode == 0
                            {
                                state.kb_draft_macros[m_idx].play_mode = 1;
                            }
                            state.kb_draft_macros[m_idx].events.push(KbMacroEvent {
                                kind: 3,
                                code: 2,
                                down: true,
                                delay_ms: d,
                            });
                            state.kb_draft_macros[m_idx].events.push(KbMacroEvent {
                                kind: 3,
                                code: 2,
                                down: false,
                                delay_ms: d,
                            });
                        }
                    });

                    ui.add_space(6.0);
                    let mut remove_idx = None;
                    let mut swap_up = None;
                    let mut swap_down = None;
                    let ev_count = state.kb_draft_macros[m_idx].events.len();
                    recessed_well(ui, 8, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(126.0)
                            .show(ui, |ui| {
                                if ev_count == 0 {
                                    ui.label(
                                        RichText::new(
                                            "Macro trống — thêm phím ở trên rồi bấm Lưu vào phím.",
                                        )
                                        .size(12.5)
                                        .color(TEXT_MUTED),
                                    );
                                }
                                for (ei, ev) in
                                    state.kb_draft_macros[m_idx].events.iter_mut().enumerate()
                                {
                                    ui.horizontal(|ui| {
                                        ui.label(plain_text(
                                            &format!(
                                                "{:02}. {} [{}]",
                                                ei + 1,
                                                macro_event_label(ev),
                                                if ev.down { "Nhấn" } else { "NHẢ" }
                                            ),
                                            12.0,
                                            if ev.down {
                                                STATUS_GREEN
                                            } else {
                                                TEXT_SECONDARY
                                            },
                                        ));
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if ui.small_button("×").clicked() {
                                                    remove_idx = Some(ei);
                                                }
                                                if ui
                                                    .add_enabled(
                                                        ei + 1 < ev_count,
                                                        egui::Button::new("↓").small(),
                                                    )
                                                    .clicked()
                                                {
                                                    swap_down = Some(ei);
                                                }
                                                if ui
                                                    .add_enabled(
                                                        ei > 0,
                                                        egui::Button::new("↑").small(),
                                                    )
                                                    .clicked()
                                                {
                                                    swap_up = Some(ei);
                                                }
                                                let mut d = ev.delay_ms;
                                                if ui
                                                    .add(
                                                        egui::DragValue::new(&mut d)
                                                            .range(4..=30000)
                                                            .clamp_existing_to_range(false)
                                                            .speed(5)
                                                            .suffix(" ms"),
                                                    )
                                                    .changed()
                                                {
                                                    ev.delay_ms = d.clamp(4, 30000);
                                                }
                                            },
                                        );
                                    });
                                }
                            });
                    });
                    if let Some(ri) = remove_idx {
                        state.kb_draft_macros[m_idx].events.remove(ri);
                    } else if let Some(ui_idx) = swap_up {
                        state.kb_draft_macros[m_idx].events.swap(ui_idx - 1, ui_idx);
                    } else if let Some(di_idx) = swap_down {
                        state.kb_draft_macros[m_idx].events.swap(di_idx, di_idx + 1);
                    }
                });
            },
        );
    });
}

// =============================================================================
// TAB 4: RGB LIGHTING & PER-KEY STUDIO
// =============================================================================

pub fn render_lighting_rgb(state: &mut AppUiState, ui: &mut egui::Ui) {
    // Card 1: Per-Key RGB Interactive Matrix
    industrial_card(ui, 14, |ui| {
        ui.horizontal(|ui| {
            ui.label(card_title("Màu từng phím"));
            ui.add_space(8.0);
            let [br, bg, bb] = state.kb_rgb_brush;
            let (sw, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
            ui.painter()
                .rect_filled(sw, CONTROL_RADIUS, Color32::from_rgb(br, bg, bb));
            ui.label(sb_text(
                &format!("Cọ #{:02X}{:02X}{:02X}", br, bg, bb),
                12.0,
                ACCENT_SIGNAL,
            ));
            ui.add_space(6.0);
            ui.label(plain_text(
                "Nhấn để tô/tắt · Chuột phải xóa",
                12.0,
                TEXT_MUTED,
            ));

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if choice_chip(ui, "Tắt hết LED", false) {
                    state.kb_draft_colors.fill([0, 0, 0]);
                    state.kb_draft_func.rgb.effect = 0;
                }
                if choice_chip(ui, "Tô tất cả", false) {
                    for k in MIX87_KEYS {
                        let ki = k.matrix_idx as usize;
                        if ki < state.kb_draft_colors.len() {
                            state.kb_draft_colors[ki] = state.kb_rgb_brush;
                        }
                    }
                    state.kb_draft_func.rgb.effect = 0;
                    if state.kb_draft_func.rgb.brightness == 0 && state.kb_rgb_brush != [0, 0, 0] {
                        state.kb_draft_func.rgb.brightness = 100;
                    }
                }
            });
        });
        ui.add_space(8.0);

        let socd = state.kb_socd_pairs();
        let painted = paint_mix87_matrix(
            ui,
            MatrixPaintArgs {
                mode: MatrixMode::PerKeyRgb,
                selected_keys: &mut state.kb_selected_keys,
                triggers: &state.kb_draft_triggers,
                layer_keys: &state.kb_draft_layers[0],
                default_layer_keys: &state.kb_snap.defaults_layers[0],
                per_key_rgb: &mut state.kb_draft_colors,
                brush_rgb: state.kb_rgb_brush,
                rgb_drag_paint: &mut state.kb_rgb_drag_paint,
                socd_pairs: &socd,
                dks_slots: &state.kb_draft_dks,
                mt_slots: &state.kb_draft_mt,
                tgl_slots: &state.kb_draft_tgl,
                live_travel: None,
            },
        );
        if painted {
            state.kb_draft_func.rgb.effect = 0;
            if state.kb_draft_func.rgb.brightness == 0
                && state.kb_draft_colors.iter().any(|c| *c != [0, 0, 0])
            {
                state.kb_draft_func.rgb.brightness = 100;
            }
        }
    });

    ui.add_space(8.0);

    let total_w = ui.available_width();
    let gap = 14.0_f32;
    let left_w = ((total_w - gap) * 0.58).max(380.0);
    let right_w = (total_w - gap - left_w).max(260.0);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;

        // Left: 23 Effects + OFF grid
        ui.allocate_ui_with_layout(
            Vec2::new(left_w, 250.0),
            Layout::top_down(Align::Min),
            |ui| {
                industrial_card(ui, 12, |ui| {
                    ui.label(card_title("Hiệu ứng"));
                    ui.add_space(8.0);
                    ui.spacing_mut().button_padding.x = 2.0;
                    let cell_w = ((ui.available_width() - 15.0) / 4.0).max(90.0);
                    egui::Grid::new("rgb_effects_grid")
                        .spacing(Vec2::new(5.0, 5.0))
                        .show(ui, |ui| {
                            let is_off = state.kb_draft_func.rgb.brightness == 0
                                || state.kb_draft_func.rgb.effect == 255;
                            for (idx, &(eff_id, name)) in LIGHTING_EFFECTS.iter().enumerate() {
                                let active = if eff_id == 255 {
                                    is_off
                                } else {
                                    !is_off && state.kb_draft_func.rgb.effect == eff_id
                                };
                                let btn = egui::Button::new(if active {
                                    sb_text(name, 12.0, TEXT_PRIMARY)
                                } else {
                                    RichText::new(name).size(12.0).color(TEXT_SECONDARY)
                                })
                                .fill(if active { ACCENT_SIGNAL_DIM } else { BG_WELL })
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if active { ACCENT_SIGNAL } else { BORDER_SUBTLE },
                                ))
                                .corner_radius(CONTROL_RADIUS)
                                .truncate();
                                if ui
                                    .add_sized([cell_w, 26.0], btn)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    if eff_id == 255 {
                                        state.kb_draft_func.rgb.brightness = 0;
                                        if state.kb_draft_func.rgb.effect == 255 {
                                            state.kb_draft_func.rgb.effect = 3;
                                        }
                                    } else {
                                        state.kb_draft_func.rgb.effect = eff_id;
                                        if state.kb_draft_func.rgb.brightness == 0 {
                                            state.kb_draft_func.rgb.brightness = 100;
                                        }
                                    }
                                }
                                if idx % 4 == 3 {
                                    ui.end_row();
                                }
                            }
                        });
                });
            },
        );

        ui.add_space(gap);

        // Right: Swatches + Brightness + Speed + Rainbow
        ui.allocate_ui_with_layout(
            Vec2::new(right_w, 250.0),
            Layout::top_down(Align::Min),
            |ui| {
                industrial_card(ui, 12, |ui| {
                    ui.label(card_title("Màu và thông số"));
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        let presets: [[u8; 3]; 7] = [
                            [254, 3, 3],
                            [255, 79, 23],
                            [245, 166, 35],
                            [34, 197, 94],
                            [56, 189, 248],
                            [168, 85, 247],
                            [242, 239, 233],
                        ];
                        for [r, g, b] in presets {
                            let is_cur = state.kb_rgb_brush == [r, g, b];
                            let (sr, resp) =
                                ui.allocate_exact_size(Vec2::new(30.0, 22.0), Sense::click());
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            if resp.clicked() {
                                state.kb_rgb_brush = [r, g, b];
                                state.kb_draft_func.rgb.r = r;
                                state.kb_draft_func.rgb.g = g;
                                state.kb_draft_func.rgb.b = b;
                                state.kb_draft_func.rgb.rainbow = false;
                            }
                            ui.painter().rect(
                                sr,
                                CONTROL_RADIUS,
                                Color32::from_rgb(r, g, b),
                                Stroke::new(
                                    if is_cur { 2.0_f32 } else { 1.0_f32 },
                                    if is_cur { TEXT_PRIMARY } else { BORDER_STRONG },
                                ),
                                StrokeKind::Inside,
                            );
                        }
                    });

                    ui.add_space(8.0);
                    let mut bri = state.kb_draft_func.rgb.brightness as f32;
                    ui.horizontal(|ui| {
                        ui.label(plain_text("Độ sáng", 12.0, TEXT_MUTED));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(sb_text(
                                &format!("{}%", bri.round() as u8),
                                12.5,
                                TEXT_PRIMARY,
                            ));
                        });
                    });
                    if machined_fader(ui, "rgb_bri", &mut bri, 0.0..=100.0, 5.0) {
                        state.kb_draft_func.rgb.brightness = bri.round() as u8;
                        if state.kb_draft_func.rgb.brightness > 0
                            && state.kb_draft_func.rgb.effect == 255
                        {
                            state.kb_draft_func.rgb.effect = 3;
                        }
                    }

                    ui.add_space(4.0);
                    let mut spd = state.kb_draft_func.rgb.speed as f32;
                    ui.horizontal(|ui| {
                        ui.label(plain_text("Tốc độ hiệu ứng", 12.0, TEXT_MUTED));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(sb_text(
                                &format!("{} / 5", (spd.round() as u8) + 1),
                                12.5,
                                TEXT_PRIMARY,
                            ));
                        });
                    });
                    if machined_fader(ui, "rgb_spd", &mut spd, 0.0..=4.0, 1.0) {
                        state.kb_draft_func.rgb.speed = spd.round() as u8;
                    }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(sb_text("Đa sắc (Rainbow)", 12.5, TEXT_PRIMARY));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            hardware_toggle(ui, &mut state.kb_draft_func.rgb.rainbow);
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label(sb_text("Đảo chiều sóng", 12.5, TEXT_PRIMARY));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            hardware_toggle(ui, &mut state.kb_draft_func.rgb.direction);
                        });
                    });

                    ui.add_space(6.0);
                    recessed_well(ui, 8, |ui| {
                        let rgb = &mut state.kb_draft_func.rgb;
                        ui.horizontal(|ui| {
                            ui.label(sb_text(
                                &format!("#{:02X}{:02X}{:02X}", rgb.r, rgb.g, rgb.b),
                                12.5,
                                ACCENT_SIGNAL,
                            ));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut rgb.b)
                                            .range(0..=255)
                                            .prefix("B:"),
                                    )
                                    .changed()
                                {
                                    state.kb_rgb_brush = [rgb.r, rgb.g, rgb.b];
                                    rgb.rainbow = false;
                                }
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut rgb.g)
                                            .range(0..=255)
                                            .prefix("G:"),
                                    )
                                    .changed()
                                {
                                    state.kb_rgb_brush = [rgb.r, rgb.g, rgb.b];
                                    rgb.rainbow = false;
                                }
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut rgb.r)
                                            .range(0..=255)
                                            .prefix("R:"),
                                    )
                                    .changed()
                                {
                                    state.kb_rgb_brush = [rgb.r, rgb.g, rgb.b];
                                    rgb.rainbow = false;
                                }
                            });
                        });
                    });
                });
            },
        );
    });
}

// =============================================================================
// TAB 5: MIX 87-III SYSTEM, POLLING RATE, CALIBRATION & FACTORY BACKUP
// =============================================================================

pub fn render_kb_system(
    state: &mut AppUiState,
    ui: &mut egui::Ui,
    actions: &mut Vec<UiOutputAction>,
) {
    industrial_card(ui, 16, |ui| {
        ui.label(card_title("USB và khóa phím"));
        ui.add_space(10.0);

        setting_row(
            ui,
            "Tần số phản hồi USB (Polling Rate)",
            "Dùng chung cho mọi profile. Khi lưu, bàn phím ngắt USB khoảng 1 giây rồi tự kết nối lại.",
            |ui| {
                let mut cur_idx = POLLING_RATES
                    .iter()
                    .position(|&(_, c)| c == state.kb_draft_func.polling_rate_code)
                    .unwrap_or(3);
                if segmented_bar(
                    ui,
                    &["1000 Hz", "2000 Hz", "4000 Hz", "8000 Hz"],
                    &mut cur_idx,
                    74.0,
                ) {
                    state.kb_draft_func.polling_rate_code = POLLING_RATES[cur_idx].1;
                }
            },
        );
        ui.add_space(8.0);

        setting_row(
            ui,
            "Chế độ Hệ điều hành (OS Mode)",
            "Chuyển nhanh bố cục phím Windows hoặc macOS.",
            |ui| {
                let mut os = usize::from(state.kb_draft_func.is_mac_mode());
                if segmented_bar(ui, &["Windows", "macOS"], &mut os, 88.0) {
                    state
                        .kb_draft_func
                        .set_mac_mode(state.kb_snap.active_profile, os == 1);
                }
            },
        );
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            let mut lw = state.kb_draft_func.lock_win;
            if hardware_toggle(ui, &mut lw) {
                state.kb_draft_func.lock_win = lw;
            }
            ui.label(sb_text("Khóa phím Win", 13.0, TEXT_PRIMARY));
            ui.add_space(16.0);

            let mut la = state.kb_draft_func.lock_alt_tab;
            if hardware_toggle(ui, &mut la) {
                state.kb_draft_func.lock_alt_tab = la;
            }
            ui.label(sb_text("Khóa Alt+Tab", 13.0, TEXT_PRIMARY));
            ui.add_space(16.0);

            let mut lf = state.kb_draft_func.lock_alt_f4;
            if hardware_toggle(ui, &mut lf) {
                state.kb_draft_func.lock_alt_f4 = lf;
            }
            ui.label(sb_text("Khóa Alt+F4", 13.0, TEXT_PRIMARY));
        });

        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            let mut deb = state.kb_draft_func.debounce_level as f32;
            ui.label(plain_text("Chống rung", 12.0, TEXT_MUTED));
            if ui
                .add(
                    egui::DragValue::new(&mut deb)
                        .range(0..=7)
                        .clamp_existing_to_range(false),
                )
                .changed()
            {
                state.kb_draft_func.debounce_level = deb.round() as u8;
            }
            ui.add_space(12.0);
            let mut dz_mm = (state.kb_draft_func.global_deadzone as f32) / 100.0;
            ui.label(plain_text("Deadzone chung", 12.0, TEXT_MUTED));
            if ui
                .add(
                    egui::DragValue::new(&mut dz_mm)
                        .range(0.0..=0.50)
                        .clamp_existing_to_range(false)
                        .speed(0.01)
                        .fixed_decimals(2)
                        .suffix(" mm"),
                )
                .changed()
            {
                state.kb_draft_func.global_deadzone =
                    (dz_mm * 100.0).round().clamp(0.0, 50.0) as u8;
            }
            ui.add_space(12.0);
            let mut rts = state.kb_draft_func.rt_smart;
            ui.label(plain_text("Lọc RT Smart", 12.0, TEXT_MUTED));
            if ui
                .add(
                    egui::DragValue::new(&mut rts)
                        .range(0..=20)
                        .clamp_existing_to_range(false),
                )
                .changed()
            {
                state.kb_draft_func.rt_smart = rts;
            }
        });
    });

    ui.add_space(8.0);

    industrial_card(ui, 16, |ui| {
        ui.horizontal(|ui| {
            ui.label(card_title("Hiệu chuẩn cảm biến"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if state.kb_snap.calibrating {
                    status_badge(
                        ui,
                        "Đang hiệu chuẩn: nhấn từng phím xuống hết đáy",
                        STATUS_AMBER,
                        STATUS_AMBER_DIM,
                    );
                }
            });
        });
        ui.add_space(8.0);
        ui.label(
            RichText::new("Nhấn 'Bắt đầu hiệu chuẩn', nhấn hết hành trình từng phím (hoặc phím mới thay switch) rồi bấm 'Hoàn tất hiệu chuẩn'.")
                .size(12.5)
                .color(TEXT_SECONDARY),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let kb_ready = state.kb_snap.connected && !state.busy_keyboard;
            if action_button_primary(
                ui,
                kb_ready && !state.kb_snap.calibrating,
                "Bắt đầu hiệu chuẩn",
                154.0,
            ) {
                actions.push(UiOutputAction::Keyboard(KbCommand::StartCalibration));
            }
            if action_button_secondary(ui, kb_ready, "Bắt đầu lại", 120.0) {
                actions.push(UiOutputAction::Keyboard(KbCommand::RestartCalibration));
            }
            if action_button_secondary(ui, kb_ready, "Hoàn tất hiệu chuẩn", 160.0) {
                actions.push(UiOutputAction::Keyboard(KbCommand::EndCalibration));
            }
        });
    });

    ui.add_space(8.0);

    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Tên profile và bản sao lưu gốc"));
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            let profile_count = state.kb_snap.profile_count.clamp(1, 4) as usize;
            for i in 0..profile_count {
                ui.horizontal(|ui| {
                    ui.label(sb_text(&format!("P{}:", i + 1), 12.5, ACCENT_SIGNAL));
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut state.config.kb_profile_names[i])
                                .desired_width(116.0)
                                .char_limit(24),
                        )
                        .changed()
                    {
                        state.mark_config_dirty();
                    }
                });
            }
        });

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(plain_text(
                &format!(
                    "Board {} · FW {} ({}) · Sao lưu: {}",
                    state.kb_snap.info.board_id,
                    state.kb_snap.info.fw_version,
                    state.kb_snap.info.build_date,
                    state.kb_snap.backup_path_display
                ),
                12.0,
                TEXT_SECONDARY,
            ));
        });
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            let restore_ready = state.kb_snap.connected
                && state.kb_snap.factory_backup_exists
                && !state.busy_keyboard;
            if state.confirm_restore_kb.is_some() {
                if action_button_danger(
                    ui,
                    restore_ready,
                    "Xác nhận khôi phục Mix 87-III gốc?",
                    240.0,
                ) {
                    state.confirm_restore_kb = None;
                    state.force_sync_next_kb_snapshot = true;
                    actions.push(UiOutputAction::Keyboard(KbCommand::RestoreFactoryBackup));
                }
                if action_button_secondary(ui, true, "Hủy", 64.0) {
                    state.confirm_restore_kb = None;
                }
            } else if action_button_secondary(
                ui,
                restore_ready,
                "Khôi phục bản sao lưu gốc Mix 87-III",
                250.0,
            ) {
                state.confirm_restore_kb = Some(Instant::now());
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard::layout::{KEY_A, KEY_CAPS, KEY_W};

    #[test]
    fn test_toggle_keymap_modifier_preserves_right_mods_and_avoids_dead_entries() {
        assert_eq!(toggle_keymap_modifier([16, 0x01, 0], 0x00), [255, 0, 0]);
        assert_eq!(toggle_keymap_modifier([16, 0x11, 0], 0x00), [16, 0x10, 0]);
        assert_eq!(toggle_keymap_modifier([16, 0x01, 6], 0x00), [16, 0, 6]);
        assert_eq!(toggle_keymap_modifier([255, 0, 0], 0x02), [16, 0x02, 0]);
        assert_eq!(toggle_keymap_modifier([48, 0xE9, 0], 0x01), [16, 0x01, 0]);
        assert_eq!(toggle_keymap_modifier([16, 0, 224], 0x00), [255, 0, 0]);
    }

    #[test]
    fn test_find_key_using_slot() {
        let mut layer0 = vec![[255, 0, 0]; MAX_KEYS];
        layer0[KEY_W as usize] = [144, 3, 0];
        layer0[KEY_CAPS as usize] = [146, 2, 18];
        layer0[KEY_A as usize] = [145, 5, 0];

        assert_eq!(find_key_using_slot(&layer0, 144, 3), Some(KEY_W));
        assert_eq!(find_key_using_slot(&layer0, 144, 0), None);
        assert_eq!(find_key_using_slot(&layer0, 146, 2), Some(KEY_CAPS));
        assert_eq!(find_key_using_slot(&layer0, 145, 5), Some(KEY_A));
    }

    #[test]
    fn test_toggle_dks_point_mask_clears_multibit_hold() {
        let mask = 0b00_000_011_000_000u16 | 0b00_000_000_000_111u16;
        let cleared_d1 = toggle_dks_point_mask(mask, 0, 0x0007, false);
        assert_eq!(cleared_d1 & 0x0007, 0);
        assert_ne!(cleared_d1 & 0x01C0, 0);

        let cleared_rel = toggle_dks_point_mask(cleared_d1, 6, 0x01C0, false);
        assert_eq!(cleared_rel, 0);

        let set_bot = toggle_dks_point_mask(cleared_rel, 3, 0x0038, true);
        assert_eq!(set_bot, 1u16 << 3);
    }
}
