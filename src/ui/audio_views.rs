use super::theme::*;
use super::widgets::*;
use super::{AppUiState, UiOutputAction};
use crate::dac::eq::{
    BandKind, EqBand, EqTuning, BUILT_IN_NAMES, MAX_FREQ_HZ, MAX_GAIN_DB, MAX_PREAMP_DB,
    MIN_FREQ_HZ, MIN_GAIN_DB, MIN_PREAMP_DB, MIN_Q, PROFILE_VALORANT,
};
use crate::dac::options::{DacOption, FILTER_LABELS, MAX_BALANCE};
use crate::dac::store::{MAX_NAME_CHARS, MAX_PROFILES};
use crate::dac::worker::DacCommand;
use egui::{Align, Align2, FontId, Layout, Pos2, Rect, Sense, Stroke, Vec2};
use std::time::Instant;

const GRAPH_HEIGHT: f32 = 250.0;
const GRAPH_MAX_DB: f64 = 12.0;
const GRAPH_MIN_DB: f64 = -15.0;
const GRAPH_AXIS_WIDTH: f32 = 30.0;
const GRAPH_AXIS_HEIGHT: f32 = 18.0;
const GRAPH_DB_LINES: [i8; 9] = [12, 9, 6, 3, 0, -3, -6, -9, -12];
const GRAPH_FREQ_LINES: [(f64, &str); 9] = [
    (50.0, "50"),
    (100.0, "100"),
    (200.0, "200"),
    (500.0, "500"),
    (1000.0, "1k"),
    (2000.0, "2k"),
    (5000.0, "5k"),
    (10_000.0, "10k"),
    (15_000.0, "15k"),
];
const HANDLE_RADIUS: f32 = 9.0;
const HANDLE_GRAB_SIZE: f32 = 24.0;
const NUMBER_WIDTH: f32 = 22.0;
const REGION_WIDTH: f32 = 148.0;
const KIND_WIDTH: f32 = 92.0;
const FREQ_WIDTH: f32 = 84.0;
const Q_WIDTH: f32 = 66.0;
const GAIN_WIDTH: f32 = 76.0;
const GAIN_STEP_DB: f64 = 0.1;
const NAME_FIELD_WIDTH: f32 = 170.0;
const REGIONS: [(u16, &str); 6] = [
    (80, "Rung và nổ"),
    (300, "Ù, độ nặng bước chân"),
    (1500, "Thân tiếng súng"),
    (3000, "Tiếng đế giày"),
    (4000, "Độ rõ nét"),
    (7500, "Độ chói tiếng súng"),
];
const LOW_SHELF_REGION: &str = "Toàn bộ tiếng trầm";
const TOP_REGION: &str = "Định hướng, độ thoáng";

fn region_label(band: &EqBand) -> &'static str {
    match band.kind {
        BandKind::LowShelf => LOW_SHELF_REGION,
        BandKind::HighShelf => TOP_REGION,
        BandKind::Peak => REGIONS
            .iter()
            .find(|(limit, _)| band.freq_hz < *limit)
            .map_or(TOP_REGION, |(_, label)| label),
    }
}

fn fixed_cell(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, CONTROL_HEIGHT),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_width(width);
            add(ui);
        },
    );
}

fn parse_number(text: &str) -> Option<f64> {
    let cleaned: String = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            ',' => '.',
            '−' => '-',
            other => other,
        })
        .collect();
    cleaned.parse().ok()
}

fn typed_value<'a, N: egui::emath::Numeric>(
    value: &'a mut N,
    range: std::ops::RangeInclusive<N>,
) -> egui::DragValue<'a> {
    egui::DragValue::new(value)
        .range(range)
        .clamp_existing_to_range(false)
        .update_while_editing(false)
        .custom_parser(parse_number)
}

fn round_to(value: f64, step: f64) -> f64 {
    (value / step).round() * step
}

struct GraphScale {
    plot: Rect,
}

impl GraphScale {
    const LOW: f64 = MIN_FREQ_HZ as f64;
    const HIGH: f64 = MAX_FREQ_HZ as f64;

    fn x_of(&self, freq: f64) -> f32 {
        let position = (freq / Self::LOW).log(Self::HIGH / Self::LOW);
        self.plot.left() + self.plot.width() * position as f32
    }

    fn y_of(&self, db: f64) -> f32 {
        let db = db.clamp(GRAPH_MIN_DB, GRAPH_MAX_DB);
        let position = (GRAPH_MAX_DB - db) / (GRAPH_MAX_DB - GRAPH_MIN_DB);
        self.plot.top() + self.plot.height() * position as f32
    }

    fn position(&self, band: &EqBand) -> Pos2 {
        Pos2::new(
            self.x_of(f64::from(band.freq_hz)),
            self.y_of(band.gain_db()),
        )
    }

    fn moved(&self, mut band: EqBand, to: Pos2) -> EqBand {
        let x = f64::from((to.x - self.plot.left()) / self.plot.width()).clamp(0.0, 1.0);
        let y = f64::from((to.y - self.plot.top()) / self.plot.height()).clamp(0.0, 1.0);
        let freq = Self::LOW * (Self::HIGH / Self::LOW).powf(x);
        let step = 10f64.powf(freq.log10().floor() - 2.0).max(1.0);
        let gain = GRAPH_MAX_DB - y * (GRAPH_MAX_DB - GRAPH_MIN_DB);
        band.freq_hz = round_to(freq, step).clamp(Self::LOW, Self::HIGH) as u16;
        band.set_gain_db(round_to(gain, GAIN_STEP_DB).clamp(MIN_GAIN_DB, MAX_GAIN_DB));
        band.within_dac_limits()
    }
}

fn paint_grid(painter: &egui::Painter, scale: &GraphScale, axis_bottom: f32) {
    let font = FontId::proportional(11.0);
    let plot = scale.plot;
    for db in GRAPH_DB_LINES {
        let y = scale.y_of(f64::from(db));
        let color = if db == 0 {
            BORDER_STRONG
        } else {
            BORDER_SUBTLE
        };
        painter.hline(plot.x_range(), y, Stroke::new(1.0_f32, color));
        painter.text(
            Pos2::new(plot.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            if db > 0 {
                format!("+{db}")
            } else {
                db.to_string()
            },
            font.clone(),
            TEXT_MUTED,
        );
    }
    for (freq, label) in GRAPH_FREQ_LINES {
        let x = scale.x_of(freq);
        painter.vline(x, plot.y_range(), Stroke::new(1.0_f32, BORDER_SUBTLE));
        painter.text(
            Pos2::new(x, axis_bottom),
            Align2::CENTER_BOTTOM,
            label,
            font.clone(),
            TEXT_MUTED,
        );
    }
}

fn paint_handle(painter: &egui::Painter, center: Pos2, idx: usize, active: bool, strong: bool) {
    let (fill, text) = if active {
        (ACCENT_SIGNAL, TEXT_ON_ACCENT)
    } else {
        (BG_CONTROL, TEXT_SECONDARY)
    };
    let ring = if strong { TEXT_PRIMARY } else { BG_PANEL };
    painter.circle(center, HANDLE_RADIUS, fill, Stroke::new(1.5_f32, ring));
    painter.text(
        center,
        Align2::CENTER_CENTER,
        idx + 1,
        FontId::new(11.0, family_semibold()),
        text,
    );
}

fn drag_handle(
    ui: &mut egui::Ui,
    scale: &GraphScale,
    idx: usize,
    band: &EqBand,
) -> (egui::Response, Option<EqBand>) {
    let center = scale.position(band);
    let grab = Rect::from_center_size(center, Vec2::splat(HANDLE_GRAB_SIZE));
    let id = egui::Id::new(("eq_handle", idx));
    let resp = ui
        .interact(grab, id, Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::Grab);
    let offset_id = id.with("offset");
    if resp.drag_started() {
        let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(center);
        ui.data_mut(|data| data.insert_temp(offset_id, center - origin));
    }
    let moved = resp
        .interact_pointer_pos()
        .filter(|_| resp.dragged())
        .map(|pointer| {
            let offset = ui.data(|data| data.get_temp::<Vec2>(offset_id));
            scale.moved(*band, pointer + offset.unwrap_or_default())
        })
        .filter(|next| next != band);
    (resp, moved)
}

fn curve_editor(
    ui: &mut egui::Ui,
    tuning: &EqTuning,
    selected: &mut Option<usize>,
) -> Option<(usize, EqBand)> {
    let size = Vec2::new(ui.available_width(), GRAPH_HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let scale = GraphScale {
        plot: Rect::from_min_max(
            Pos2::new(rect.left() + GRAPH_AXIS_WIDTH, rect.top() + 4.0),
            Pos2::new(rect.right() - 10.0, rect.bottom() - GRAPH_AXIS_HEIGHT),
        ),
    };
    let mut edit = None;
    let mut hovered = None;
    for (idx, band) in tuning.bank.bands.iter().enumerate() {
        let (resp, moved) = drag_handle(ui, &scale, idx, band);
        if resp.clicked() || resp.drag_started() {
            *selected = Some(idx);
        }
        if resp.hovered() || resp.dragged() {
            hovered = Some(idx);
        }
        if let Some(next) = moved {
            edit = Some((idx, next));
        }
    }

    let painter = ui.painter();
    paint_grid(painter, &scale, rect.bottom());
    let points: Vec<Pos2> = tuning
        .bank
        .curve()
        .map(|(freq, db)| Pos2::new(scale.x_of(freq), scale.y_of(db)))
        .collect();
    painter.line(points, Stroke::new(2.0_f32, ACCENT_SIGNAL));
    let strong = |idx: usize| Some(idx) == hovered || Some(idx) == *selected;
    let mut order: Vec<usize> = (0..tuning.bank.bands.len()).collect();
    order.sort_by_key(|idx| (strong(*idx), tuning.bank.bands[*idx].gain_raw != 0));
    for idx in order {
        let band = &tuning.bank.bands[idx];
        let center = scale.position(band);
        paint_handle(painter, center, idx, band.gain_raw != 0, strong(idx));
    }
    edit
}

fn band_row(ui: &mut egui::Ui, idx: usize, band: EqBand, selected: bool) -> Option<EqBand> {
    let mut next = band;
    let active = band.gain_raw != 0;
    let color = if active { TEXT_PRIMARY } else { TEXT_MUTED };
    ui.push_id(("eq_band", idx), |ui| {
        ui.horizontal(|ui| {
            fixed_cell(ui, NUMBER_WIDTH, |ui| {
                let color = if selected { ACCENT_SIGNAL } else { color };
                ui.label(sb_text(&(idx + 1).to_string(), 13.0, color));
            });
            fixed_cell(ui, REGION_WIDTH, |ui| {
                ui.label(plain_text(region_label(&band), 13.0, color));
            });
            fixed_cell(ui, KIND_WIDTH, |ui| {
                egui::ComboBox::from_id_salt("kind")
                    .width(KIND_WIDTH - 8.0)
                    .selected_text(band.kind.label())
                    .show_ui(ui, |ui| {
                        for kind in BandKind::ALL {
                            if ui
                                .selectable_label(band.kind == kind, kind.label())
                                .clicked()
                                && band.kind != kind
                            {
                                next.set_kind(kind);
                            }
                        }
                    });
            });
            fixed_cell(ui, FREQ_WIDTH, |ui| {
                let mut freq = band.freq_hz;
                let speed = (f64::from(freq) * 0.01).max(1.0);
                let field = typed_value(&mut freq, MIN_FREQ_HZ..=MAX_FREQ_HZ)
                    .speed(speed)
                    .suffix(" Hz");
                if ui.add(field).changed() {
                    next.freq_hz = freq;
                }
            });
            fixed_cell(ui, Q_WIDTH, |ui| {
                let mut q = band.q();
                let field = typed_value(&mut q, MIN_Q..=band.kind.max_q())
                    .speed(0.02)
                    .fixed_decimals(2)
                    .prefix("Q ");
                if ui.add(field).changed() {
                    next.set_q(q);
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut gain = band.gain_db();
                ui.allocate_ui_with_layout(
                    egui::vec2(GAIN_WIDTH, CONTROL_HEIGHT),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        ui.set_min_width(GAIN_WIDTH);
                        let field = typed_value(&mut gain, MIN_GAIN_DB..=MAX_GAIN_DB)
                            .speed(0.05)
                            .min_decimals(1)
                            .max_decimals(2)
                            .suffix(" dB");
                        if ui.add(field).changed() {
                            next.set_gain_db(gain);
                        }
                    },
                );
                let mut slider = band.gain_db() as f32;
                let range = MIN_GAIN_DB as f32..=MAX_GAIN_DB as f32;
                if machined_fader(ui, "gain", &mut slider, range, GAIN_STEP_DB as f32) {
                    next.set_gain_db(round_to(f64::from(slider), GAIN_STEP_DB));
                }
            });
        });
    });
    (next != band).then(|| next.within_dac_limits())
}

fn preamp_note(tuning: &EqTuning) -> (String, egui::Color32) {
    let safe = tuning.bank.safe_preamp_db();
    if tuning.bank.preamp_db > safe {
        let text = format!("Tiếng lớn có thể bị vỡ. Nên để {safe} dB hoặc thấp hơn.");
        (text, STATUS_AMBER)
    } else if tuning.auto_preamp {
        let text = "Tự hạ vừa đủ để phần tăng không làm vỡ tiếng.".into();
        (text, TEXT_MUTED)
    } else {
        let text = format!("Đang chỉnh tay. Từ {safe} dB trở xuống là không vỡ tiếng.");
        (text, TEXT_MUTED)
    }
}

fn preamp_row(ui: &mut egui::Ui, tuning: &mut EqTuning) -> bool {
    let before = *tuning;
    ui.horizontal(|ui| {
        ui.label(sb_text("Âm lượng tổng (preamp)", 13.0, TEXT_PRIMARY));
        ui.add_space(6.0);
        let mut preamp = tuning.bank.preamp_db;
        let field = typed_value(&mut preamp, MIN_PREAMP_DB..=MAX_PREAMP_DB)
            .speed(0.1)
            .suffix(" dB");
        if ui.add(field).changed() {
            tuning.set_preamp_db(preamp);
        }
        ui.add_space(6.0);
        let mut auto = tuning.auto_preamp;
        if hardware_toggle(ui, &mut auto) {
            tuning.set_auto_preamp(auto);
        }
        ui.label(plain_text("Tự động", 13.0, TEXT_SECONDARY));
    });
    let (note, color) = preamp_note(tuning);
    ui.label(plain_text(&note, 12.5, color));
    *tuning != before
}

fn render_missing_dac(state: &AppUiState, ui: &mut egui::Ui) {
    if state.dac_snap.connected {
        return;
    }
    industrial_card(ui, 14, |ui| {
        ui.label(plain_text(
            "Chưa thấy TRN Black Pearl. DAC này chỉ hiện ra khi đã cắm tai nghe vào.",
            13.0,
            STATUS_AMBER,
        ));
    });
    ui.add_space(10.0);
}

fn push_live(state: &mut AppUiState, actions: &mut Vec<UiOutputAction>, cmd: DacCommand) {
    state.dac_edited_at = Some(Instant::now());
    actions.push(UiOutputAction::Dac(cmd));
}

pub fn render_eq(state: &mut AppUiState, ui: &mut egui::Ui, actions: &mut Vec<UiOutputAction>) {
    render_missing_dac(state, ui);
    let enabled = state.dac_snap.connected && !state.dac_command_pending;
    let mut tuning = state.dac_draft;

    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Đường EQ"));
        ui.label(plain_text(
            "Kéo các điểm để chỉnh. EQ chạy ngay trong Black Pearl nên không đụng vào game.",
            12.5,
            TEXT_MUTED,
        ));
        ui.add_space(8.0);
        ui.add_enabled_ui(enabled, |ui| {
            if let Some((idx, band)) =
                curve_editor(ui, &state.dac_draft, &mut state.dac_selected_band)
            {
                tuning.set_band(idx, band);
            }
            ui.add_space(8.0);
            preamp_row(ui, &mut tuning);
        });
    });
    ui.add_space(10.0);

    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Các dải"));
        ui.label(plain_text(
            "Kéo hoặc bấm vào số để gõ. Riêng Dải cao, DAC chỉ tăng được ít khi tần số thấp nên app tự dừng ở mức tối đa.",
            12.5,
            TEXT_MUTED,
        ));
        ui.add_space(6.0);
        ui.add_enabled_ui(enabled, |ui| {
            for idx in 0..state.dac_draft.bank.bands.len() {
                let band = state.dac_draft.bank.bands[idx];
                let selected = state.dac_selected_band == Some(idx);
                if let Some(next) = band_row(ui, idx, band, selected) {
                    state.dac_selected_band = Some(idx);
                    tuning.set_band(idx, next);
                }
            }
        });
    });
    if tuning != state.dac_draft {
        state.dac_draft = tuning;
        push_live(state, actions, DacCommand::SetTuning(tuning));
    }
    ui.add_space(10.0);
    render_profile_card(state, ui, actions, enabled);
    ui.add_space(10.0);
    render_game_card(state, ui, actions, enabled);
}

fn render_profile_card(
    state: &mut AppUiState,
    ui: &mut egui::Ui,
    actions: &mut Vec<UiOutputAction>,
    enabled: bool,
) {
    let active = state.dac_snap.active_profile;
    let own = active >= BUILT_IN_NAMES.len();
    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Profile EQ"));
        ui.add_space(8.0);
        ui.label(sb_text("Tên profile", 13.0, TEXT_PRIMARY));
        ui.label(plain_text(
            "Tạo mới sẽ lấy đúng EQ đang nghe, profile hiện tại giữ nguyên.",
            12.5,
            TEXT_MUTED,
        ));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_enabled(
                enabled,
                egui::TextEdit::singleline(&mut state.dac_name_input)
                    .hint_text("Ví dụ: Nghe nhạc")
                    .desired_width(NAME_FIELD_WIDTH)
                    .char_limit(MAX_NAME_CHARS),
            );
            let named = enabled && !state.dac_name_input.trim().is_empty();
            let room = state.dac_snap.profiles.len() < MAX_PROFILES;
            if action_button_secondary(ui, named && room, "Tạo mới", 84.0) {
                actions.push(UiOutputAction::Dac(DacCommand::CreateProfile(
                    state.dac_name_input.clone(),
                )));
            }
            if own && action_button_secondary(ui, named, "Đổi tên", 84.0) {
                actions.push(UiOutputAction::Dac(DacCommand::RenameProfile(
                    active,
                    state.dac_name_input.clone(),
                )));
            }
        });
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);
        let title = format!("EQ {}", state.dac_snap.active_name());
        let desc = if own {
            "Xóa profile này rồi quay về EQ Gốc."
        } else if active == PROFILE_VALORANT {
            "Về bản LogiLite chỉnh sẵn cho Kefine Quatio nozzle bạc."
        } else {
            "Về đúng EQ có trong DAC lúc LogiLite thấy lần đầu."
        };
        setting_row(ui, &title, desc, |ui| {
            if own {
                if action_button_danger(ui, enabled, "Xóa", 84.0)
                    && state.confirm_discard(true, "Nhấn Xóa lần nữa để xóa hẳn profile này.")
                {
                    actions.push(UiOutputAction::Dac(DacCommand::DeleteProfile(active)));
                }
            } else if action_button_secondary(ui, enabled, "Đặt lại", 84.0)
                && state.confirm_discard(
                    true,
                    "Nhấn Đặt lại lần nữa để bỏ mọi chỉnh sửa của profile này.",
                )
            {
                actions.push(UiOutputAction::Dac(DacCommand::ResetProfile(active)));
            }
        });
    });
}

fn render_game_card(
    state: &mut AppUiState,
    ui: &mut egui::Ui,
    actions: &mut Vec<UiOutputAction>,
    enabled: bool,
) {
    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Valorant"));
        ui.add_space(8.0);
        ui.add_enabled_ui(enabled, |ui| {
            setting_row(
                ui,
                "Tự bật EQ khi mở Valorant",
                "Mở game thì sang EQ Valorant, đóng game thì về EQ cũ.",
                |ui| {
                    let mut auto = state.dac_snap.auto_switch;
                    if hardware_toggle(ui, &mut auto) {
                        state.dac_snap.auto_switch = auto;
                        actions.push(UiOutputAction::Dac(DacCommand::SetAutoSwitch(auto)));
                    }
                },
            );
        });
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);
        setting_row(
            ui,
            "Cài trong game",
            "Để loa là Stereo, bật HRTF, tắt âm thanh không gian của Windows. Theo Riot, HRTF chỉ có ở tiếng bước chân và nạp đạn, nên tiếng súng chỉ nghe ra trái hay phải.",
            |_| {},
        );
    });
}

fn option_block(ui: &mut egui::Ui, title: &str, desc: &str, control: impl FnOnce(&mut egui::Ui)) {
    ui.label(sb_text(title, 13.0, TEXT_PRIMARY));
    ui.label(plain_text(desc, 12.5, TEXT_MUTED));
    ui.add_space(4.0);
    control(ui);
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);
}

fn balance_label(balance: i8) -> String {
    match balance {
        0 => "Giữa".into(),
        b if b < 0 => format!("Trái {}", -b),
        b => format!("Phải {b}"),
    }
}

pub fn render_dac(state: &mut AppUiState, ui: &mut egui::Ui, actions: &mut Vec<UiOutputAction>) {
    render_missing_dac(state, ui);
    let enabled = state.dac_snap.connected && !state.dac_command_pending;
    let Some(options) = state.dac_options_draft else {
        if state.dac_snap.connected {
            industrial_card(ui, 16, |ui| {
                ui.label(plain_text(
                    "DAC chưa trả lời về phần cài đặt. EQ vẫn dùng bình thường. Nhấn Đọc lại để thử lại.",
                    13.0,
                    STATUS_AMBER,
                ));
            });
        }
        return;
    };
    let mut change = None;

    industrial_card(ui, 16, |ui| {
        ui.label(card_title("Cài đặt DAC"));
        ui.label(plain_text(
            "Dùng chung cho mọi profile. Chỉnh là có tác dụng ngay và DAC tự nhớ.",
            12.5,
            TEXT_MUTED,
        ));
        ui.add_space(10.0);
        ui.add_enabled_ui(enabled, |ui| {
            option_block(
                ui,
                "Mức khuếch đại (Gain)",
                "Low hợp với IEM như Quatio. High to hơn hẳn, dành cho tai nghe khó kéo.",
                |ui| {
                    let mut choice = usize::from(options.high_gain);
                    if segmented_bar(ui, &["Low", "High"], &mut choice, 84.0) {
                        let high = choice == 1;
                        if state.confirm_discard(
                            high,
                            "High sẽ to hơn hẳn. Vặn nhỏ âm lượng Windows rồi nhấn High lần nữa.",
                        ) {
                            change = Some(DacOption::HighGain(high));
                        }
                    }
                },
            );
            option_block(
                ui,
                "Kiểu khuếch đại",
                "Class-H tiết kiệm điện, hợp khi cắm điện thoại. Cắm máy tính thì để Class-AB.",
                |ui| {
                    let mut choice = usize::from(options.class_ab);
                    if segmented_bar(ui, &["Class-H", "Class-AB"], &mut choice, 84.0) {
                        change = Some(DacOption::ClassAb(choice == 1));
                    }
                },
            );
            option_block(
                ui,
                "Bộ lọc số",
                "LL là trễ thấp, hợp chơi game. PC giữ pha đều hơn. Khác biệt rất khó nghe ra.",
                |ui| {
                    let mut choice = usize::from(options.filter);
                    if segmented_bar(ui, &FILTER_LABELS, &mut choice, 76.0) {
                        change = Some(DacOption::Filter(choice as u8));
                    }
                },
            );
            option_block(
                ui,
                "Cân bằng trái phải",
                "Lệch khỏi giữa sẽ làm sai hướng tiếng súng. Chỉ chỉnh khi hai tai nghe không đều.",
                |ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let centered = options.balance == 0;
                            if action_button_secondary(ui, enabled && !centered, "Về giữa", 84.0)
                            {
                                change = Some(DacOption::Balance(0));
                            }
                            fixed_cell(ui, GAIN_WIDTH, |ui| {
                                ui.label(sb_text(
                                    &balance_label(options.balance),
                                    13.5,
                                    TEXT_PRIMARY,
                                ));
                            });
                            let mut balance = f32::from(options.balance);
                            let limit = f32::from(MAX_BALANCE);
                            if machined_fader(ui, "balance", &mut balance, -limit..=limit, 1.0) {
                                change = Some(DacOption::Balance(balance.round() as i8));
                            }
                        });
                    });
                },
            );
        });
        setting_row(
            ui,
            "Trả về như ban đầu",
            "Đưa cả bốn mục về đúng lúc LogiLite thấy DAC lần đầu.",
            |ui| {
                if action_button_secondary(ui, enabled, "Đặt lại", 84.0) {
                    actions.push(UiOutputAction::Dac(DacCommand::ResetOptions));
                }
            },
        );
    });
    if let Some(option) = change {
        state.dac_options_draft = Some(options.with(option));
        push_live(state, actions, DacCommand::SetOption(option));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scale() -> GraphScale {
        GraphScale {
            plot: Rect::from_min_size(Pos2::new(30.0, 4.0), Vec2::new(700.0, 228.0)),
        }
    }

    #[test]
    fn test_typed_numbers_accept_a_decimal_comma() {
        assert_eq!(parse_number(" 2,5"), Some(2.5));
        assert_eq!(parse_number("−3.25"), Some(-3.25));
        assert_eq!(parse_number("12 000"), Some(12_000.0));
        assert_eq!(parse_number("abc"), None);
    }

    #[test]
    fn test_dragging_a_point_lands_where_it_is_drawn() {
        let scale = scale();
        let start = EqBand::new(BandKind::Peak, 1000, 1.0, 0.0);
        let wanted = EqBand::new(BandKind::Peak, 3500, 1.0, 4.5);
        let moved = scale.moved(start, scale.position(&wanted));
        assert!((i32::from(moved.freq_hz) - 3500).abs() <= 10);
        assert_eq!(moved.gain_raw, wanted.gain_raw);
        let corner = scale.moved(start, Pos2::new(9000.0, -500.0));
        assert_eq!(
            (corner.freq_hz, corner.gain_db()),
            (MAX_FREQ_HZ, MAX_GAIN_DB)
        );
        let other = scale.moved(start, Pos2::new(-500.0, 9000.0));
        assert_eq!((other.freq_hz, other.gain_db()), (MIN_FREQ_HZ, MIN_GAIN_DB));
    }

    #[test]
    fn test_dragging_a_high_shelf_never_leaves_the_dac_limits() {
        let scale = scale();
        let shelf = EqBand::new(BandKind::HighShelf, 9000, 0.7, 3.0);
        for x in (0..700).step_by(25) {
            let moved = scale.moved(shelf, Pos2::new(30.0 + x as f32, 10.0));
            assert!(moved.coefficients().is_some());
        }
    }
}
