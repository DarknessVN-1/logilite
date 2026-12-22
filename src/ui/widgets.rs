use super::theme::*;
use crate::keyboard::layout::{find_key_geom, KEY_FN, KEY_RT_BTN, MIX87_KEYS};
use crate::keyboard::protocol::{key_entry_label, DksSlot, KeyTrigger, MtSlot, SocdPair, TglSlot};
use egui::{
    Align, Color32, CornerRadius, FontFamily, FontId, Frame, Layout, Margin, Pos2, Rect, RichText,
    Sense, Stroke, StrokeKind, Vec2,
};
use std::ops::RangeInclusive;

pub fn industrial_card(ui: &mut egui::Ui, padding: i8, add_contents: impl FnOnce(&mut egui::Ui)) {
    Frame::new()
        .fill(BG_PANEL)
        .corner_radius(CARD_RADIUS)
        .inner_margin(Margin::same(padding))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = ITEM_SPACING;
            add_contents(ui);
        });
}

pub fn recessed_well(ui: &mut egui::Ui, padding: i8, add_contents: impl FnOnce(&mut egui::Ui)) {
    Frame::new()
        .fill(BG_WELL)
        .corner_radius(CONTROL_RADIUS)
        .inner_margin(Margin::same(padding))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
}

pub fn status_badge(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) {
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_string(), FontId::new(12.5, family_semibold()), fg);
    let size = galley.size() + Vec2::new(20.0, 8.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same((size.y * 0.5) as u8), bg);
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, fg);
}

pub fn hardware_toggle(ui: &mut egui::Ui, on: &mut bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(40.0, 22.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let clicked = resp.clicked();
    if clicked {
        *on = !*on;
    }

    let anim = ui.ctx().animate_bool_responsive(resp.id, *on);
    let off_fill = if resp.hovered() {
        BORDER_STRONG
    } else {
        BG_CONTROL_HOVER
    };
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        CornerRadius::same(11),
        off_fill.lerp_to_gamma(ACCENT_SIGNAL, anim),
    );
    let thumb_x = egui::lerp((rect.left() + 11.0)..=(rect.right() - 11.0), anim);
    painter.circle_filled(Pos2::new(thumb_x, rect.center().y), 8.0, Color32::WHITE);
    clicked
}

pub fn paint_fader_thumb(painter: &egui::Painter, center: Pos2, resp: &egui::Response) {
    let active = resp.hovered() || resp.dragged();
    if active {
        painter.circle_filled(center, 13.0, ACCENT_SIGNAL.linear_multiply(0.25));
    }
    painter.circle(
        center,
        8.0,
        Color32::WHITE,
        Stroke::new(2.5_f32, ACCENT_SIGNAL),
    );
}

pub fn machined_fader(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash,
    value: &mut f32,
    range: RangeInclusive<f32>,
    step: f32,
) -> bool {
    ui.push_id(id_salt, |ui| {
        let min = *range.start();
        let max = *range.end();
        let span = (max - min).max(0.0001);
        let avail_w = ui.available_width().max(120.0);
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(avail_w, 22.0), Sense::click_and_drag());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);

        let mut changed = false;
        let pad = 9.0_f32;
        let track_left = rect.left() + pad;
        let track_right = (rect.right() - pad).max(track_left + 10.0);
        let track_w = track_right - track_left;

        if (resp.clicked() || resp.dragged()) && resp.interact_pointer_pos().is_some() {
            let px = resp.interact_pointer_pos().unwrap().x;
            let t = ((px - track_left) / track_w).clamp(0.0, 1.0);
            let mut raw = min + t * span;
            if step > 0.0 {
                raw = ((raw - min) / step).round() * step + min;
            }
            raw = raw.clamp(min, max);
            if (raw - *value).abs() > 0.00001 {
                *value = raw;
                changed = true;
            }
        }

        let t = ((*value - min) / span).clamp(0.0, 1.0);
        let cy = rect.center().y;
        let thumb_x = track_left + t * track_w;

        let painter = ui.painter();
        let groove = Rect::from_min_max(
            Pos2::new(track_left, cy - 2.0),
            Pos2::new(track_right, cy + 2.0),
        );
        painter.rect_filled(groove, CornerRadius::same(2), BG_CONTROL);

        let fill = Rect::from_min_max(
            Pos2::new(track_left, cy - 2.0),
            Pos2::new(thumb_x, cy + 2.0),
        );
        painter.rect_filled(fill, CornerRadius::same(2), ACCENT_SIGNAL);

        paint_fader_thumb(painter, Pos2::new(thumb_x, cy), &resp);
        changed
    })
    .inner
}

/// Recessed segmented control bar (signal vermilion active button), tightly sized to its buttons.
pub fn segmented_bar(
    ui: &mut egui::Ui,
    labels: &[&str],
    selected: &mut usize,
    item_min_w: f32,
) -> bool {
    let mut changed = false;
    let mut widths = [item_min_w; 8];
    let mut total_w = 0.0_f32;
    let count = labels.len().min(widths.len());
    let side_padding = 2.0 * ui.spacing().button_padding.x;
    for (idx, &lbl) in labels.iter().take(count).enumerate() {
        let text_w = ui.fonts(|f| {
            f.layout_no_wrap(
                lbl.to_string(),
                FontId::new(12.5, family_semibold()),
                TEXT_PRIMARY,
            )
            .size()
            .x
        });
        let w = item_min_w.max((text_w + side_padding).ceil());
        widths[idx] = w;
        total_w += w;
    }
    total_w += 3.0 * (count.saturating_sub(1) as f32);

    Frame::new()
        .fill(BG_WELL)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CONTROL_RADIUS)
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(total_w, CONTROL_HEIGHT),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    ui.spacing_mut().button_padding.y = 2.0;
                    for (idx, &lbl) in labels.iter().enumerate() {
                        let active = *selected == idx;
                        let fill = if active {
                            ACCENT_SIGNAL
                        } else {
                            Color32::TRANSPARENT
                        };
                        let fg = if active {
                            TEXT_ON_ACCENT
                        } else {
                            TEXT_SECONDARY
                        };
                        let w = widths.get(idx).copied().unwrap_or(item_min_w);
                        let btn = egui::Button::new(if active {
                            sb_text(lbl, 12.5, fg)
                        } else {
                            RichText::new(lbl).size(12.5).color(fg)
                        })
                        .fill(fill)
                        .stroke(Stroke::NONE)
                        .corner_radius(CONTROL_RADIUS)
                        .min_size(Vec2::new(w, CONTROL_HEIGHT));
                        if ui
                            .add(btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                            && *selected != idx
                        {
                            *selected = idx;
                            changed = true;
                        }
                    }
                },
            );
        });
    changed
}

/// Crisp rectangular choice button (used for presets & options).
pub fn choice_chip(ui: &mut egui::Ui, label: &str, active: bool) -> bool {
    let btn = egui::Button::new(if active {
        sb_text(label, 13.0, TEXT_PRIMARY)
    } else {
        plain_text(label, 12.5, TEXT_SECONDARY)
    })
    .fill(if active {
        ACCENT_SIGNAL_DIM
    } else {
        BG_CONTROL
    })
    .stroke(Stroke::new(
        1.0_f32,
        if active { ACCENT_SIGNAL } else { BG_CONTROL },
    ))
    .corner_radius(CONTROL_RADIUS)
    .min_size(Vec2::new(48.0, 26.0));
    ui.add(btn)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn add_action_button(ui: &mut egui::Ui, enabled: bool, button: egui::Button<'_>) -> bool {
    let add = |ui: &mut egui::Ui| {
        ui.add_enabled(enabled, button)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    };
    if ui.layout().is_horizontal() {
        add(ui)
    } else {
        ui.horizontal(add).inner
    }
}

pub fn action_button_primary(ui: &mut egui::Ui, enabled: bool, label: &str, min_w: f32) -> bool {
    let btn = egui::Button::new(sb_text(
        label,
        13.0,
        if enabled { TEXT_ON_ACCENT } else { TEXT_MUTED },
    ))
    .fill(if enabled { ACCENT_SIGNAL } else { BG_CONTROL })
    .stroke(Stroke::new(
        1.0_f32,
        if enabled {
            ACCENT_SIGNAL_HOVER
        } else {
            BORDER_SUBTLE
        },
    ))
    .corner_radius(CONTROL_RADIUS)
    .min_size(Vec2::new(min_w, 30.0));
    add_action_button(ui, enabled, btn)
}

pub fn action_button_secondary(ui: &mut egui::Ui, enabled: bool, label: &str, min_w: f32) -> bool {
    let btn = egui::Button::new(sb_text(
        label,
        12.5,
        if enabled { TEXT_PRIMARY } else { TEXT_MUTED },
    ))
    .fill(BG_CONTROL)
    .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
    .corner_radius(CONTROL_RADIUS)
    .min_size(Vec2::new(min_w, 30.0));
    add_action_button(ui, enabled, btn)
}

pub fn action_button_danger(ui: &mut egui::Ui, enabled: bool, label: &str, min_w: f32) -> bool {
    let btn = egui::Button::new(sb_text(
        label,
        12.5,
        if enabled { STATUS_RED } else { TEXT_MUTED },
    ))
    .fill(STATUS_RED_DIM)
    .stroke(Stroke::new(1.0_f32, STATUS_RED_LINE))
    .corner_radius(CONTROL_RADIUS)
    .min_size(Vec2::new(min_w, 30.0));
    add_action_button(ui, enabled, btn)
}

pub fn setting_row(
    ui: &mut egui::Ui,
    title: &str,
    desc: &str,
    control: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_max_width((ui.available_width() - 180.0).max(200.0));
            ui.label(sb_text(title, 13.0, TEXT_PRIMARY));
            if !desc.is_empty() {
                ui.label(RichText::new(desc).size(12.5).color(TEXT_MUTED));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            control(ui);
        });
    });
}

// =============================================================================
// Interactive 88-Key + RT MCHOSE Mix 87-III Matrix Canvas
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatrixMode {
    ActuationRt,
    Keymap(u8),
    PerKeyRgb,
}

pub struct MatrixPaintArgs<'a> {
    pub mode: MatrixMode,
    pub selected_keys: &'a mut Vec<u8>,
    pub triggers: &'a [KeyTrigger],
    pub layer_keys: &'a [[u8; 3]],
    pub default_layer_keys: &'a [[u8; 3]],
    pub per_key_rgb: &'a mut Vec<[u8; 3]>,
    pub brush_rgb: [u8; 3],
    pub rgb_drag_paint: &'a mut Option<[u8; 3]>,
    pub socd_pairs: &'a [SocdPair],
    pub dks_slots: &'a [DksSlot],
    pub mt_slots: &'a [MtSlot],
    pub tgl_slots: &'a [TglSlot],
    pub live_travel: Option<(u8, u16)>,
}

pub fn apply_per_key_rgb_input(
    cell: &mut [u8; 3],
    brush: [u8; 3],
    drag_paint: &mut Option<[u8; 3]>,
    pressed: bool,
    down: bool,
    hovered: bool,
    secondary_clicked: bool,
) -> bool {
    if pressed && hovered {
        let target = if *cell == brush && brush != [0, 0, 0] {
            [0, 0, 0]
        } else {
            brush
        };
        *drag_paint = Some(target);
        if *cell != target {
            *cell = target;
            return true;
        }
        return false;
    }
    if down && !pressed && hovered {
        if let Some(target) = *drag_paint {
            if *cell != target {
                *cell = target;
                return true;
            }
        }
    }
    if secondary_clicked && *cell != [0, 0, 0] {
        *cell = [0, 0, 0];
        return true;
    }
    false
}

pub fn paint_mix87_matrix(ui: &mut egui::Ui, args: MatrixPaintArgs<'_>) -> bool {
    let mut changed = false;
    let total_units_w = 18.5_f32;
    let total_units_h = 7.20_f32;
    let avail_w = ui.available_width().max(540.0);
    let unit_px = (avail_w / total_units_w).clamp(24.0, 38.0);
    let grid_w = total_units_w * unit_px;
    let grid_h = total_units_h * unit_px;

    let mut socd_lut = [false; 128];
    for p in args.socd_pairs {
        if (p.key1_idx as usize) < 128 {
            socd_lut[p.key1_idx as usize] = true;
        }
        if (p.key2_idx as usize) < 128 {
            socd_lut[p.key2_idx as usize] = true;
        }
    }
    let _ = (args.dks_slots, args.mt_slots, args.tgl_slots);

    let (outer_rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, grid_h + 4.0), Sense::hover());
    let origin_x = outer_rect.left() + ((avail_w - grid_w) * 0.5).max(0.0);
    let origin_y = outer_rect.top() + 2.0;

    let ctrl_held = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
    let pointer_pressed = ui.input(|i| i.pointer.primary_pressed());
    let pointer_down = ui.input(|i| i.pointer.primary_down());
    let pointer_pos = ui.input(|i| i.pointer.interact_pos());
    if !pointer_down && !pointer_pressed {
        *args.rgb_drag_paint = None;
    }

    for k in MIX87_KEYS {
        let idx = k.matrix_idx as usize;
        let is_rt_btn = k.matrix_idx == KEY_RT_BTN;
        let y_u = if k.y < 0.5 { k.y } else { k.y - 0.30 };
        let x0 = origin_x + k.x * unit_px + 1.5;
        let y0 = origin_y + y_u * unit_px + 1.5;
        let kw = (k.w * unit_px - 3.0).max(16.0);
        let kh = (k.h * unit_px - 3.0).max(16.0);
        let krect = Rect::from_min_size(Pos2::new(x0, y0), Vec2::new(kw, kh));

        let sense = if args.mode == MatrixMode::PerKeyRgb {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let mut resp = ui.interact(krect, egui::Id::new(("mix87_k", k.matrix_idx)), sense);
        if !(is_rt_btn && args.mode == MatrixMode::ActuationRt) {
            resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }

        match args.mode {
            MatrixMode::PerKeyRgb => {
                if idx < args.per_key_rgb.len() {
                    let in_key = resp.hovered()
                        || pointer_pos
                            .is_some_and(|p| krect.contains(p) && ui.clip_rect().contains(p));
                    if apply_per_key_rgb_input(
                        &mut args.per_key_rgb[idx],
                        args.brush_rgb,
                        args.rgb_drag_paint,
                        pointer_pressed,
                        pointer_down,
                        in_key,
                        resp.secondary_clicked(),
                    ) {
                        changed = true;
                    }
                }
            }
            MatrixMode::ActuationRt => {
                if resp.clicked() && !is_rt_btn {
                    if ctrl_held {
                        if let Some(pos) =
                            args.selected_keys.iter().position(|&x| x == k.matrix_idx)
                        {
                            args.selected_keys.remove(pos);
                        } else {
                            args.selected_keys.push(k.matrix_idx);
                        }
                    } else if args.selected_keys.len() == 1 && args.selected_keys[0] == k.matrix_idx
                    {
                        args.selected_keys.clear();
                    } else {
                        args.selected_keys.clear();
                        args.selected_keys.push(k.matrix_idx);
                    }
                }
            }
            MatrixMode::Keymap(_) => {
                if resp.clicked() {
                    args.selected_keys.clear();
                    args.selected_keys.push(k.matrix_idx);
                }
            }
        }

        let is_sel = args.selected_keys.contains(&k.matrix_idx);
        let l0_entry = args.layer_keys.get(idx).copied().unwrap_or([255, 0, 0]);
        let trig = args.triggers.get(idx).copied().unwrap_or_default();
        let is_socd = (idx < 128 && socd_lut[idx]) || l0_entry[0] == 148;
        let is_dks = l0_entry[0] == 144;
        let is_mt = l0_entry[0] == 146;
        let is_tgl = l0_entry[0] == 145;
        let is_macro = l0_entry[0] == 112;

        let (fill, stroke_col, stroke_w) = match args.mode {
            MatrixMode::PerKeyRgb => {
                let rgb = args.per_key_rgb.get(idx).copied().unwrap_or([254, 3, 3]);
                let led = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                let bg = Color32::from_rgb(
                    18u8.saturating_add(rgb[0] / 9),
                    16u8.saturating_add(rgb[1] / 10),
                    18u8.saturating_add(rgb[2] / 10),
                );
                let sc = if resp.hovered() {
                    TEXT_PRIMARY
                } else if rgb == [0, 0, 0] {
                    BORDER_SUBTLE
                } else {
                    led.linear_multiply(0.85)
                };
                (bg, sc, if resp.hovered() { 1.5_f32 } else { 1.0_f32 })
            }
            MatrixMode::ActuationRt => {
                if is_rt_btn {
                    (
                        ACCENT_SIGNAL,
                        if is_sel {
                            TEXT_PRIMARY
                        } else {
                            ACCENT_SIGNAL_HOVER
                        },
                        if is_sel { 1.6_f32 } else { 1.0_f32 },
                    )
                } else if is_sel {
                    (ACCENT_SIGNAL_DIM, ACCENT_SIGNAL, 1.5_f32)
                } else if is_socd {
                    (STATUS_AMBER_DIM, STATUS_AMBER, 1.2_f32)
                } else if is_dks {
                    (STATUS_VIOLET_DIM, STATUS_VIOLET, 1.2_f32)
                } else if is_mt {
                    (ACCENT_SIGNAL_DIM, ACCENT_SIGNAL_HOVER, 1.0_f32)
                } else if is_tgl {
                    (STATUS_GREEN_DIM, STATUS_GREEN, 1.0_f32)
                } else if resp.hovered() {
                    (BG_CONTROL_HOVER, BORDER_STRONG, 1.0_f32)
                } else {
                    (BG_CONTROL, BG_CONTROL, 1.0_f32)
                }
            }
            MatrixMode::Keymap(layer) => {
                let def_entry = args
                    .default_layer_keys
                    .get(idx)
                    .copied()
                    .filter(|d| !matches!(d[0], 0 | 255))
                    .unwrap_or_else(|| {
                        if layer == 0 {
                            k.default_entry()
                        } else {
                            [255, 0, 0]
                        }
                    });
                let is_custom = l0_entry != def_entry;
                if is_sel {
                    (ACCENT_SIGNAL_DIM, ACCENT_SIGNAL, 1.5_f32)
                } else if is_custom || is_macro {
                    (STATUS_AMBER_DIM, STATUS_AMBER, 1.1_f32)
                } else if resp.hovered() {
                    (BG_CONTROL_HOVER, BORDER_STRONG, 1.0_f32)
                } else {
                    (BG_CONTROL, BG_CONTROL, 1.0_f32)
                }
            }
        };

        let painter = ui.painter();
        painter.rect(
            krect,
            CONTROL_RADIUS,
            fill,
            Stroke::new(stroke_w, stroke_col),
            StrokeKind::Inside,
        );

        // Live key travel depth fill bar when streaming
        if args.mode == MatrixMode::ActuationRt {
            if let Some((live_idx, depth_um)) = args.live_travel {
                if live_idx == k.matrix_idx && depth_um > 20 {
                    let ratio = ((depth_um as f32) / 3400.0).clamp(0.0, 1.0);
                    let fh = (kh - 4.0) * ratio;
                    let bar = Rect::from_min_max(
                        Pos2::new(krect.left() + 2.0, krect.bottom() - 2.0 - fh),
                        Pos2::new(krect.right() - 2.0, krect.bottom() - 2.0),
                    );
                    painter.rect_filled(
                        bar,
                        CornerRadius::same(1),
                        STATUS_GREEN.linear_multiply(0.35),
                    );
                }
            }
        }

        // Top-left key label
        let lbl = k.label();
        let top_color = if is_rt_btn && args.mode == MatrixMode::ActuationRt {
            TEXT_ON_ACCENT
        } else if is_sel {
            TEXT_PRIMARY
        } else {
            TEXT_SECONDARY
        };
        painter.text(
            Pos2::new(krect.left() + 5.0, krect.top() + 2.5),
            egui::Align2::LEFT_TOP,
            lbl,
            FontId::new(if lbl.len() > 3 { 10.0 } else { 12.0 }, family_semibold()),
            top_color,
        );

        match args.mode {
            MatrixMode::PerKeyRgb => {
                let rgb = args.per_key_rgb.get(idx).copied().unwrap_or([254, 3, 3]);
                let led = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                let strip = Rect::from_min_max(
                    Pos2::new(krect.left() + 4.0, krect.bottom() - 5.0),
                    Pos2::new(krect.right() - 4.0, krect.bottom() - 3.0),
                );
                painter.rect_filled(strip, CornerRadius::same(1), led);
            }
            MatrixMode::ActuationRt => {
                if !is_rt_btn {
                    let act = trig.actuation_mm();
                    let act_s = if (act * 10.0).fract().abs() < 0.05 {
                        format!("{:.1}", act)
                    } else {
                        format!("{:.2}", act)
                    };
                    let tag = if is_socd {
                        format!("{} SD", act_s)
                    } else if is_dks {
                        "DKS".into()
                    } else if is_mt {
                        "MT".into()
                    } else if is_tgl {
                        "TGL".into()
                    } else if trig.is_continuous_rt() {
                        format!("{}CRT", act_s)
                    } else if trig.is_rt() {
                        format!("{} RT", act_s)
                    } else {
                        act_s
                    };
                    let tag_col = if is_socd {
                        STATUS_AMBER
                    } else if is_dks {
                        STATUS_VIOLET
                    } else if trig.is_continuous_rt() {
                        ACCENT_SIGNAL
                    } else if trig.is_rt() {
                        ACCENT_SIGNAL_HOVER
                    } else {
                        TEXT_MUTED
                    };
                    let tag_font = if tag.len() > 6 { 9.0 } else { 10.0 };
                    painter.text(
                        Pos2::new(krect.left() + 4.0, krect.bottom() - 2.0),
                        egui::Align2::LEFT_BOTTOM,
                        tag,
                        FontId::new(tag_font, FontFamily::Proportional),
                        tag_col,
                    );
                }
            }
            MatrixMode::Keymap(layer) => {
                let inherited = layer > 0 && matches!(l0_entry[0], 0 | 255);
                if !is_rt_btn && !inherited && l0_entry != k.default_entry() {
                    let short: String = if k.matrix_idx == KEY_FN {
                        "FN".into()
                    } else {
                        key_entry_label(l0_entry).chars().take(6).collect()
                    };
                    painter.text(
                        Pos2::new(krect.left() + 5.0, krect.bottom() - 2.0),
                        egui::Align2::LEFT_BOTTOM,
                        short,
                        FontId::new(10.0, FontFamily::Proportional),
                        if is_sel {
                            ACCENT_SIGNAL_HOVER
                        } else {
                            STATUS_AMBER
                        },
                    );
                }
            }
        }

        if resp.hovered() {
            match args.mode {
                MatrixMode::ActuationRt => {
                    if is_rt_btn {
                        resp.on_hover_text("Nút chuyển nhanh Rapid Trigger phần cứng");
                    } else {
                        let full_name = find_key_geom(k.matrix_idx)
                            .map(|g| g.label())
                            .unwrap_or("?");
                        resp.on_hover_text(format!(
                            "Phím {} (#{}) · Kích hoạt {:.2} mm · RT {:.3}/{:.3} mm",
                            full_name,
                            k.matrix_idx,
                            trig.actuation_mm(),
                            trig.rt_press_mm(),
                            trig.rt_release_mm()
                        ));
                    }
                }
                MatrixMode::PerKeyRgb => {
                    let full_name = find_key_geom(k.matrix_idx)
                        .map(|g| g.label())
                        .unwrap_or("?");
                    let rgb = args.per_key_rgb.get(idx).copied().unwrap_or([254, 3, 3]);
                    let color_desc = if rgb == [0, 0, 0] {
                        "LED TẮT".to_string()
                    } else {
                        format!("LED #{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
                    };
                    resp.on_hover_text(format!(
                        "Phím {} (#{}) · {} · Nhấn tô/tắt · Chuột phải xóa",
                        full_name, k.matrix_idx, color_desc
                    ));
                }
                MatrixMode::Keymap(layer) => {
                    let full_name = find_key_geom(k.matrix_idx)
                        .map(|g| g.label())
                        .unwrap_or("?");
                    let binding = if layer > 0 && matches!(l0_entry[0], 0 | 255) {
                        "Theo L0".to_string()
                    } else {
                        key_entry_label(l0_entry)
                    };
                    resp.on_hover_text(format!(
                        "Phím {} (#{}) · Layer {}: {}",
                        full_name, k.matrix_idx, layer, binding
                    ));
                }
            }
        }
    }

    if !pointer_down {
        *args.rgb_drag_paint = None;
    }

    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_per_key_rgb_click_toggle_drag_and_right_click() {
        let brush = [254, 3, 3];
        let mut drag = None;
        let mut cell_a = [0, 0, 0];
        let mut cell_b = [254, 3, 3];

        assert!(apply_per_key_rgb_input(
            &mut cell_a,
            brush,
            &mut drag,
            true,
            true,
            true,
            false
        ));
        assert_eq!(cell_a, brush);
        assert_eq!(drag, Some(brush));

        assert!(!apply_per_key_rgb_input(
            &mut cell_a,
            brush,
            &mut drag,
            false,
            true,
            true,
            false
        ));
        assert_eq!(cell_a, brush);

        drag = None;
        assert!(apply_per_key_rgb_input(
            &mut cell_a,
            brush,
            &mut drag,
            true,
            true,
            true,
            false
        ));
        assert_eq!(cell_a, [0, 0, 0]);
        assert_eq!(drag, Some([0, 0, 0]));

        assert!(apply_per_key_rgb_input(
            &mut cell_b,
            brush,
            &mut drag,
            false,
            true,
            true,
            false
        ));
        assert_eq!(cell_b, [0, 0, 0]);

        drag = None;
        let mut outside = [0, 0, 0];
        assert!(!apply_per_key_rgb_input(
            &mut outside,
            brush,
            &mut drag,
            false,
            true,
            true,
            false
        ));
        assert_eq!(outside, [0, 0, 0]);

        let mut other = [56, 189, 248];
        assert!(apply_per_key_rgb_input(
            &mut other, brush, &mut drag, false, false, true, true
        ));
        assert_eq!(other, [0, 0, 0]);
    }
}
