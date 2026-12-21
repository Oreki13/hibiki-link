//! Stitch's 320 px tray layout, in logical pixels. Use fonts already in Windows.
use super::Row;
use windows_sys::{
    Win32::{Foundation::RECT, Graphics::Gdi::*},
    core::PCWSTR,
    w,
};

pub(super) const WIDTH: f64 = 320.0;

const fn rgb(hex: u32) -> u32 {
    hex.swap_bytes() >> 8
}

pub(super) const BACKGROUND: u32 = rgb(0x1d1b19);
const CARD: u32 = rgb(0x211f1d);
const HIGH: u32 = rgb(0x2b2a27);
const BORDER: u32 = rgb(0x3c4a42);
const TEXT: u32 = rgb(0xe6e2de);
const MUTED: u32 = rgb(0xbbcac0);
const DIM: u32 = rgb(0x85948b);
const GREEN: u32 = rgb(0x5af0b3);
const INK: u32 = rgb(0x003825);
const RED: u32 = rgb(0xffb4ab);

type Font = (PCWSTR, i32, i32);
const BODY: Font = (w!("Segoe UI"), 12, 500);
const TITLE: Font = (w!("Segoe UI"), 12, 600);
const SMALL: Font = (w!("Segoe UI"), 11, 400);
const MONO: Font = (w!("Consolas"), 11, 400);
const ICON: Font = (w!("Segoe MDL2 Assets"), 16, 400);
const MINI: Font = (ICON.0, 13, 400);

pub(super) fn height(row: &Row) -> f64 {
    match row {
        Row::Header(_) => 50.,
        Row::Section => 31.,
        Row::Phone { .. } => 52.,
        Row::Quiet(_) => 60.,
        Row::Dashboard | Row::Settings => 36.,
        Row::Quit => 44.,
        _ => 30.,
    }
}

struct Canvas {
    dc: HDC,
    area: RECT,
    scale: f64,
}

impl Canvas {
    fn px(&self, n: i32) -> i32 {
        (n as f64 * self.scale).round() as i32
    }

    fn rect(&self, [x, y, width, height]: [i32; 4]) -> RECT {
        RECT {
            left: self.area.left + self.px(x),
            top: self.area.top + self.px(y),
            right: self.area.left + self.px(x + width),
            bottom: self.area.top + self.px(y + height),
        }
    }

    fn block(&self, bounds: [i32; 4], radius: i32, fill: u32, stroke: u32) {
        let r = self.rect(bounds);
        let d = self.px(2 * radius);
        // SAFETY: paint selected the DC brush and pen for this draw call.
        unsafe {
            SetDCBrushColor(self.dc, fill);
            SetDCPenColor(self.dc, stroke);
            RoundRect(self.dc, r.left, r.top, r.right, r.bottom, d, d);
        }
    }

    fn text(&self, bounds: [i32; 4], font: Font, color: u32, text: &str) {
        let mut r = self.rect(bounds);
        let mut wide: Vec<_> = text.encode_utf16().collect();
        let mut flags = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS;
        if font.0 == ICON.0 {
            flags |= DT_CENTER;
        }
        // SAFETY: DrawTextW reads the provided number of UTF-16 units. Restore the
        // previous font before deleting our handle, including on a failed draw.
        unsafe {
            let face = CreateFontW(
                -self.px(font.1),
                0,
                0,
                0,
                font.2,
                0,
                0,
                0,
                DEFAULT_CHARSET.into(),
                0,
                0,
                CLEARTYPE_QUALITY.into(),
                0,
                font.0,
            );
            let old = SelectObject(self.dc, face);
            SetTextColor(self.dc, color);
            DrawTextW(self.dc, wide.as_mut_ptr(), wide.len() as i32, &mut r, flags);
            SelectObject(self.dc, old);
            DeleteObject(face);
        }
    }
}

pub(super) fn paint(dc: HDC, area: RECT, scale: f64, row: &Row, selected: bool) {
    let c = Canvas { dc, area, scale };
    let header = matches!(row, Row::Header(_));
    // SAFETY: Windows lends this DC for WM_DRAWITEM. Keep changes local to this row.
    let saved = unsafe {
        let saved = SaveDC(dc);
        IntersectClipRect(dc, area.left, area.top, area.right, area.bottom);
        SetBkMode(dc, TRANSPARENT as i32);
        SelectObject(dc, GetStockObject(DC_PEN));
        let brush = GetStockObject(DC_BRUSH);
        SelectObject(dc, brush);
        SetDCBrushColor(dc, if header { CARD } else { BACKGROUND });
        FillRect(dc, &area, brush);
        saved
    };
    let hover = selected && row.enabled();
    let y = match row {
        Row::Dashboard | Row::Quit => 6,
        _ => 0,
    };
    if matches!(
        row,
        Row::Quiet(_) | Row::Quit | Row::Dashboard | Row::Section
    ) {
        // Include the system menu's extra horizontal padding.
        let line = RECT {
            bottom: area.top + 1,
            ..area
        };
        unsafe {
            SetDCBrushColor(dc, BORDER);
            FillRect(dc, &line, GetStockObject(DC_BRUSH));
        }
    }
    match row {
        Row::Header(count) => {
            c.block([14, 13, 24, 24], 4, GREEN, GREEN);
            c.text([14, 13, 24, 24], ICON, INK, "\u{e71b}");
            c.text([46, 9, 190, 16], TITLE, TEXT, row.label());
            let status = if *count == 0 {
                "Menunggu koneksi"
            } else {
                "Terenkripsi TLS · Aktif"
            };
            c.text([46, 25, 190, 15], MONO, MUTED, status);
            let color = if *count == 0 { DIM } else { GREEN };
            c.block([235, 14, 71, 22], 11, HIGH, BORDER);
            c.block([243, 22, 6, 6], 3, color, color);
            c.text([254, 14, 50, 22], MONO, color, &format!("{count} Aktif"));
        }
        Row::Section => c.text([16, 8, 290, 21], MONO, DIM, row.label()),
        Row::Phone {
            transport,
            battery,
            active,
            ..
        } => {
            let accent = *active || hover;
            let color = if accent { GREEN } else { MUTED };
            if accent {
                let bg = if hover { HIGH } else { CARD };
                c.block([8, 1, 304, 49], 4, bg, bg);
            }
            let tile = if accent { rgb(0x1c503a) } else { HIGH };
            c.block([18, 12, 28, 28], 4, tile, BORDER);
            c.text([18, 12, 28, 28], ICON, color, "\u{e8ea}");
            c.text([56, 9, 166, 17], TITLE, TEXT, row.label());
            c.text([56, 26, 45, 16], MONO, color, transport);
            if let Some((level, charging)) = battery {
                c.text([94, 26, 10, 16], MONO, MUTED, "·");
                // The last Segoe MDL2 battery glyphs are outside the two ranges.
                let code = match (*charging, *level / 10) {
                    (false, 10) => 0xe83f,
                    (true, 9..) => 0xe83e,
                    (false, n) => 0xe850 + u32::from(n),
                    (true, n) => 0xe85a + u32::from(n),
                };
                let glyph = char::from_u32(code).unwrap_or_default();
                c.text([104, 26, 19, 16], MINI, color, &glyph.to_string());
                c.text([126, 26, 50, 16], MONO, MUTED, &format!("{level}%"));
            }
            let (bg, fg, edge) = if accent {
                (GREEN, INK, GREEN)
            } else {
                (HIGH, TEXT, BORDER)
            };
            if row.enabled() {
                c.block([230, 13, 72, 26], 4, bg, edge);
                c.text([235, 13, 20, 26], MINI, fg, "\u{ebc6}");
                c.text([257, 13, 44, 26], SMALL, fg, "Mirror");
            } else {
                c.text([236, 13, 68, 26], SMALL, DIM, "Belum siap");
            }
        }
        Row::Quiet(on) => {
            if hover {
                c.block([6, 6, 308, 50], 4, HIGH, HIGH);
            }
            c.text([14, 6, 18, 50], ICON, MUTED, "\u{e708}");
            c.text([42, 14, 210, 17], BODY, TEXT, row.label());
            c.text(
                [42, 31, 210, 16],
                SMALL,
                MUTED,
                "Sembunyikan popup notifikasi HP",
            );
            let (bg, knob, x) = if *on {
                (GREEN, INK, 289)
            } else {
                (rgb(0x363432), MUTED, 273)
            };
            c.block([270, 21, 36, 20], 10, bg, BORDER);
            c.block([x, 24, 14, 14], 7, knob, knob);
        }
        _ => {
            let (icon, color) = match row {
                Row::Dashboard => ("\u{e71d}", GREEN),
                Row::Pair => ("\u{ed14}", MUTED),
                Row::Settings => ("\u{e713}", MUTED),
                Row::Quit => ("\u{e7e8}", RED),
                _ => ("\u{e772}", MUTED),
            };
            if hover {
                c.block([6, y, 308, 30], 4, HIGH, HIGH);
            }
            c.text([16, y, 18, 30], ICON, color, icon);
            c.text(
                [44, y, 220, 30],
                BODY,
                if matches!(row, Row::Quit) { RED } else { TEXT },
                row.label(),
            );
            if matches!(row, Row::Dashboard) {
                c.text([230, y, 80, 30], MONO, DIM, "Ctrl+Shift+H");
            }
        }
    }
    // SAFETY: paired with SaveDC above.
    unsafe { RestoreDC(dc, saved) };
}
