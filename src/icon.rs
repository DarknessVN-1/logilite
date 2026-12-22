const SUBSAMPLES: usize = 8;

const TILE_BRAND: Tile = Tile([255, 126, 66], [238, 60, 12]);
const TILE_GOOD: Tile = Tile([74, 222, 128], [34, 197, 94]);
const TILE_MEDIUM: Tile = Tile([253, 200, 50], [245, 166, 24]);
const TILE_LOW: Tile = Tile([239, 68, 68], [205, 30, 30]);
const TILE_CHARGING: Tile = Tile([59, 130, 246], [29, 88, 220]);
const TILE_IDLE: Tile = Tile([92, 101, 117], [66, 74, 89]);

const INK_DARK: [u8; 3] = [8, 16, 12];
const INK_LIGHT: [u8; 3] = [255, 255, 255];
const INK_IDLE: [u8; 3] = [232, 235, 240];

const GOOD_PERCENT: u8 = 50;
const MEDIUM_PERCENT: u8 = 20;

#[derive(Clone, Copy)]
struct Tile([u8; 3], [u8; 3]);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatteryIcon {
    Level(u8),
    Charging(Option<u8>),
    Idle(Option<u8>),
}

impl BatteryIcon {
    pub fn from_status(
        percent: Option<u8>,
        charging: bool,
        is_sleeping: bool,
        connected: bool,
    ) -> Self {
        let percent = percent.map(|p| p.min(100));
        match percent {
            _ if !connected || is_sleeping => Self::Idle(percent),
            _ if charging => Self::Charging(percent),
            Some(p) => Self::Level(p),
            None => Self::Idle(None),
        }
    }
}

pub fn render_app_icon(size: usize) -> Vec<u8> {
    let mut canvas = Canvas::new(size);
    canvas.fill_tile(TILE_BRAND);
    canvas.draw_mouse(INK_LIGHT, TILE_BRAND.1);
    canvas.rgba
}

pub fn render_battery_icon(icon: BatteryIcon, size: usize) -> Vec<u8> {
    let (tile, ink, percent) = match icon {
        BatteryIcon::Level(p) if p >= GOOD_PERCENT => (TILE_GOOD, INK_DARK, Some(p)),
        BatteryIcon::Level(p) if p >= MEDIUM_PERCENT => (TILE_MEDIUM, INK_DARK, Some(p)),
        BatteryIcon::Level(p) => (TILE_LOW, INK_LIGHT, Some(p)),
        BatteryIcon::Charging(p) => (TILE_CHARGING, INK_LIGHT, p),
        BatteryIcon::Idle(p) => (TILE_IDLE, INK_IDLE, p),
    };
    let mut canvas = Canvas::new(size);
    canvas.fill_tile(tile);
    match percent {
        Some(p) => canvas.draw_number(p.min(100), ink),
        None => canvas.draw_mouse(ink, tile.1),
    }
    canvas.rgba
}

struct Canvas {
    size: usize,
    rgba: Vec<u8>,
}

impl Canvas {
    fn new(size: usize) -> Self {
        Self {
            size,
            rgba: vec![0; size * size * 4],
        }
    }

    fn fill_tile(&mut self, tile: Tile) {
        let size = self.size as f32;
        let area = Area::new(0.0, 0.0, size, size);
        let span = (size - 1.0).max(1.0);
        self.paint(
            area,
            |y| {
                let t = y as f32 / span;
                std::array::from_fn(|c| {
                    let (a, b) = (tile.0[c] as f32, tile.1[c] as f32);
                    (a + (b - a) * t).round() as u8
                })
            },
            |x, y| in_rounded_rect(x, y, size, size, size * 0.22),
        );
    }

    fn draw_mouse(&mut self, ink: [u8; 3], cutout: [u8; 3]) {
        let size = self.size as f32;
        let body_w = even(size * 0.5);
        let body_h = even(size * 0.74);
        let body = Area::centered(size, body_w, body_h);
        self.paint(
            body,
            |_| ink,
            |x, y| in_rounded_rect(x, y, body_w, body_h, body_w * 0.5),
        );

        let wheel_w = even(size * 0.11);
        let wheel_h = (body_h * 0.28).round();
        let wheel_y = (body_h * 0.17).round();
        let wheel = Area::new((size - wheel_w) * 0.5, body.y + wheel_y, wheel_w, wheel_h);
        self.paint(
            wheel,
            |_| cutout,
            |x, y| in_rounded_rect(x, y, wheel_w, wheel_h, wheel_w * 0.5),
        );
    }

    fn draw_number(&mut self, value: u8, ink: [u8; 3]) {
        let size = self.size as f32;
        let height = 2.0 * (size * 0.36).round();
        let top = (size - height) * 0.5;

        if value >= 100 {
            let stroke = (size * 0.1).round().max(2.0);
            let gap = (size / 16.0).floor().max(1.0);
            let margin = if size <= 16.0 { 0.0 } else { gap };
            let one_w = stroke + (size / 16.0).round().max(1.0);
            let zero_w = ((size - 2.0 * margin - one_w - 2.0 * gap) * 0.5).floor();
            let total = one_w + 2.0 * (gap + zero_w);
            let mut x = ((size - total) * 0.5).floor();
            for (digit, width) in [(1, one_w), (0, zero_w), (0, zero_w)] {
                self.draw_digit(digit, Area::new(x, top, width, height), stroke, ink);
                x += width + gap;
            }
            return;
        }

        let stroke = (size * 0.13).round().max(2.0);
        let margin = (size / 16.0).round().max(1.0);
        let gap = 2.0 * (size / 32.0).round().max(1.0);
        let width = ((size - 2.0 * margin - gap) * 0.5).floor();
        if value < 10 {
            let width = even(width + 1.0);
            let cell = Area::new((size - width) * 0.5, top, width, height);
            self.draw_digit(value, cell, stroke, ink);
            return;
        }
        let left = (size - 2.0 * width - gap) * 0.5;
        self.draw_digit(value / 10, Area::new(left, top, width, height), stroke, ink);
        let right = left + width + gap;
        self.draw_digit(
            value % 10,
            Area::new(right, top, width, height),
            stroke,
            ink,
        );
    }

    fn draw_digit(&mut self, digit: u8, cell: Area, stroke: f32, ink: [u8; 3]) {
        let glyph = Glyph {
            w: cell.w,
            h: cell.h,
            t: stroke,
        };
        self.paint(cell, |_| ink, |x, y| glyph.contains(digit, x, y));
    }

    fn paint(
        &mut self,
        area: Area,
        color_at_row: impl Fn(usize) -> [u8; 3],
        contains: impl Fn(f32, f32) -> bool,
    ) {
        let limit = self.size as f32;
        let x_range = area.x.max(0.0) as usize..(area.x + area.w).ceil().min(limit) as usize;
        let y_range = area.y.max(0.0) as usize..(area.y + area.h).ceil().min(limit) as usize;
        let step = 1.0 / SUBSAMPLES as f32;
        for py in y_range {
            let color = color_at_row(py);
            for px in x_range.clone() {
                let mut hits = 0;
                for sy in 0..SUBSAMPLES {
                    let y = py as f32 + (sy as f32 + 0.5) * step - area.y;
                    for sx in 0..SUBSAMPLES {
                        let x = px as f32 + (sx as f32 + 0.5) * step - area.x;
                        hits += contains(x, y) as usize;
                    }
                }
                if hits > 0 {
                    let coverage = hits as f32 / (SUBSAMPLES * SUBSAMPLES) as f32;
                    self.blend(px, py, color, coverage);
                }
            }
        }
    }

    fn blend(&mut self, x: usize, y: usize, color: [u8; 3], coverage: f32) {
        let offset = (y * self.size + x) * 4;
        let pixel = &mut self.rgba[offset..offset + 4];
        let below = pixel[3] as f32 / 255.0;
        let alpha = coverage + below * (1.0 - coverage);
        for (channel, &ink) in pixel.iter_mut().zip(color.iter()) {
            let mixed = ink as f32 * coverage + *channel as f32 * below * (1.0 - coverage);
            *channel = (mixed / alpha).round() as u8;
        }
        pixel[3] = (alpha * 255.0).round() as u8;
    }
}

#[derive(Clone, Copy)]
struct Area {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Area {
    fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    fn centered(size: f32, w: f32, h: f32) -> Self {
        Self::new((size - w) * 0.5, (size - h) * 0.5, w, h)
    }
}

struct Glyph {
    w: f32,
    h: f32,
    t: f32,
}

impl Glyph {
    fn contains(&self, digit: u8, x: f32, y: f32) -> bool {
        let Self { w, h, t } = *self;
        if x < 0.0 || x > w || y < 0.0 || y > h {
            return false;
        }
        let mid = ((h - t) * 0.5).floor();
        let terminal = t + (h * 0.1).round().max(1.0);
        let left_half = x < w * 0.5;
        match digit {
            0 => self.ring(x, y, 0.0, h),
            1 => {
                let stem = ((w - t) * 0.5 + w * 0.12).round().min(w - t);
                let flag_x = (stem - w * 0.3).max(0.0);
                (x >= stem && x <= stem + t)
                    || self.near_line(x, y, (stem + t * 0.5, t * 0.4), (flag_x, h * 0.24))
            }
            2 => {
                let bowl = mid + t;
                let arc =
                    y <= bowl * 0.5 && (!left_half || y < terminal) && self.ring(x, y, 0.0, bowl);
                arc || y >= h - t
                    || self.near_line(x, y, (w - t * 0.5, bowl * 0.5), (t * 0.5, h - t * 0.5))
            }
            3 => {
                let open = left_half && y > terminal && y < h - terminal;
                let bar = y >= mid && y <= mid + t && x >= w * 0.3 && left_half;
                bar || (!open && self.stacked_rings(x, y, mid))
            }
            4 => {
                let inset = (w * 0.12).round().max(1.0);
                let bar_top = (h * 0.62).round();
                let stem = w - inset - t;
                (x >= stem && x <= stem + t)
                    || (y >= bar_top && y <= bar_top + t)
                    || (y < bar_top + t
                        && self.near_line(
                            x,
                            y,
                            (stem + t * 0.4, t * 0.4),
                            (t * 0.5, bar_top + t * 0.5),
                        ))
            }
            5 => {
                let bowl = mid - (h / 12.0).floor();
                let open = left_half && y > bowl + t && y < h - terminal;
                y <= t
                    || (x <= t && y <= bowl + t)
                    || (y >= bowl && y <= bowl + t && left_half)
                    || (!open && self.ring(x, y, bowl, h))
            }
            6 => self.six(x, y, mid, terminal),
            7 => y <= t || self.near_line(x, y, (w - t * 0.5, t * 0.5), (w * 0.36, h)),
            8 => self.stacked_rings(x, y, mid),
            9 => self.six(w - x, h - y, mid, terminal),
            _ => false,
        }
    }

    fn six(&self, x: f32, y: f32, mid: f32, terminal: f32) -> bool {
        let spine = (x < self.w * 0.5 || y < terminal) && self.ring(x, y, 0.0, self.h);
        spine || self.ring(x, y, mid, self.h)
    }

    fn stacked_rings(&self, x: f32, y: f32, mid: f32) -> bool {
        self.ring(x, y, 0.0, mid + self.t) || self.ring(x, y, mid, self.h)
    }

    fn ring(&self, x: f32, y: f32, top: f32, bottom: f32) -> bool {
        let height = bottom - top;
        let radius = (self.w * 0.48).min(height * 0.5);
        let inner_w = self.w - 2.0 * self.t;
        let inner_h = height - 2.0 * self.t;
        let inner_radius = (radius - self.t).max(inner_w * 0.25);
        in_rounded_rect(x, y - top, self.w, height, radius)
            && !in_rounded_rect(x - self.t, y - top - self.t, inner_w, inner_h, inner_radius)
    }

    fn near_line(&self, x: f32, y: f32, from: (f32, f32), to: (f32, f32)) -> bool {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let length_sq = (dx * dx + dy * dy).max(f32::EPSILON);
        let along = (((x - from.0) * dx + (y - from.1) * dy) / length_sq).clamp(0.0, 1.0);
        let (ex, ey) = (x - from.0 - along * dx, y - from.1 - along * dy);
        ex * ex + ey * ey <= self.t * self.t * 0.25
    }
}

fn even(value: f32) -> f32 {
    (value * 0.5).round().max(1.0) * 2.0
}

fn in_rounded_rect(x: f32, y: f32, w: f32, h: f32, radius: f32) -> bool {
    if x < 0.0 || y < 0.0 || x > w || y > h {
        return false;
    }
    let radius = radius.min(w * 0.5).min(h * 0.5);
    let dx = (radius - x).max(x - (w - radius)).max(0.0);
    let dy = (radius - y).max(y - (h - radius)).max(0.0);
    dx * dx + dy * dy <= radius * radius
}

#[cfg(test)]
mod tests {
    use super::*;

    const TASKBAR_SIZES: [usize; 7] = [16, 20, 24, 28, 32, 40, 48];

    fn pixel(rgba: &[u8], size: usize, x: usize, y: usize) -> [u8; 4] {
        let offset = (y * size + x) * 4;
        rgba[offset..offset + 4].try_into().unwrap()
    }

    #[test]
    fn test_every_percent_renders_a_distinct_icon_at_every_size() {
        for size in TASKBAR_SIZES {
            let icons: Vec<Vec<u8>> = (0..=100)
                .map(|p| render_battery_icon(BatteryIcon::Charging(Some(p)), size))
                .collect();
            for (a, icon) in icons.iter().enumerate() {
                assert_eq!(icon.len(), size * size * 4);
                for (b, other) in icons.iter().enumerate().skip(a + 1) {
                    assert_ne!(icon, other, "{a}% and {b}% look identical at {size}px");
                }
            }
        }
    }

    #[test]
    fn test_corners_are_transparent_and_tile_is_opaque() {
        for size in TASKBAR_SIZES {
            for icon in [
                render_app_icon(size),
                render_battery_icon(BatteryIcon::Level(84), size),
            ] {
                assert!(pixel(&icon, size, 0, 0)[3] < 128);
                assert!(pixel(&icon, size, size - 1, size - 1)[3] < 128);
                assert_eq!(pixel(&icon, size, size / 2, 0)[3], 255);
                assert_eq!(pixel(&icon, size, size / 2, size / 2)[3], 255);
            }
        }
    }

    #[test]
    fn test_battery_icon_state_priority() {
        let from = BatteryIcon::from_status;
        assert_eq!(from(Some(84), false, false, true), BatteryIcon::Level(84));
        assert_eq!(
            from(Some(84), true, false, true),
            BatteryIcon::Charging(Some(84))
        );
        assert_eq!(
            from(Some(84), true, true, true),
            BatteryIcon::Idle(Some(84))
        );
        assert_eq!(
            from(Some(84), false, false, false),
            BatteryIcon::Idle(Some(84))
        );
        assert_eq!(from(None, false, false, true), BatteryIcon::Idle(None));
        assert_eq!(from(Some(255), false, false, true), BatteryIcon::Level(100));
    }

    #[test]
    fn test_tile_colour_follows_battery_thresholds() {
        let bottom = |p| pixel(&render_battery_icon(BatteryIcon::Level(p), 32), 32, 16, 31);
        assert_eq!(bottom(50)[..3], TILE_GOOD.1);
        assert_eq!(bottom(49)[..3], TILE_MEDIUM.1);
        assert_eq!(bottom(20)[..3], TILE_MEDIUM.1);
        assert_eq!(bottom(19)[..3], TILE_LOW.1);
    }
}
