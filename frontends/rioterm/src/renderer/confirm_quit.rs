// Copyright (c) 2023-present, Raphael Amorim.
//
// This source code is licensed under the MIT license found in the
// LICENSE file in the root directory of this source tree.

use rio_backend::sugarloaf::text::DrawOpts;
use rio_backend::sugarloaf::Sugarloaf;

// Custom: themed card instead of the plain black strip.
const HEADING: &str = "Close Rio?";
const BODY: &str = "All sessions in this window will be closed.";
const KEY_YES: &str = "y";
const LABEL_YES: &str = " close";
const KEY_NO: &str = "n / esc";
const LABEL_NO: &str = " cancel";

/// Colours taken from the active theme.
pub struct QuitColors {
    pub background: [f32; 4],
    pub foreground: [f32; 4],
    pub accent_yes: [f32; 4],
    pub accent_no: [f32; 4],
}

fn mix(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        1.0,
    ]
}

fn to_u8(c: [f32; 4]) -> [u8; 4] {
    [
        (c[0].clamp(0.0, 1.0) * 255.0) as u8,
        (c[1].clamp(0.0, 1.0) * 255.0) as u8,
        (c[2].clamp(0.0, 1.0) * 255.0) as u8,
        255,
    ]
}

#[derive(Default)]
pub struct ConfirmQuit {
    active: bool,
}

impl ConfirmQuit {
    #[inline]
    pub fn is_active(&self) -> bool {
        self.active
    }

    #[inline]
    pub fn set_active(&mut self, active: bool) {
        self.active = active;
    }

    /// `dimensions` is `(window_width, window_height, scale_factor)`,
    /// matching the other overlays' `render` signature.
    pub fn render(
        &self,
        sugarloaf: &mut Sugarloaf,
        dimensions: (f32, f32, f32),
        colors: &QuitColors,
    ) {
        if !self.active {
            return;
        }

        let (width, height, scale) = dimensions;
        let win_w = width / scale;
        let win_h = height / scale;

        // Scrim over the whole window so the card stands out.
        sugarloaf.rect(None, 0.0, 0.0, win_w, win_h, [0.0, 0.0, 0.0, 0.45], 0.0, 20);

        let card_w = 380.0_f32.min(win_w - 32.0);
        let card_h = 124.0;
        let x = ((win_w - card_w) / 2.0).round();
        let y = ((win_h - card_h) / 2.0).round();
        let border = mix(colors.background, colors.foreground, 0.22);
        let card = mix(colors.background, colors.foreground, 0.06);
        sugarloaf.rounded_rect(None, x - 1.0, y - 1.0, card_w + 2.0, card_h + 2.0, border, 0.0, 11.0, 21);
        sugarloaf.rounded_rect(None, x, y, card_w, card_h, card, 0.0, 10.0, 22);

        let fg = to_u8(colors.foreground);
        let muted = to_u8(mix(colors.background, colors.foreground, 0.62));
        let heading = DrawOpts { font_size: 17.0, color: fg, ..DrawOpts::default() };
        let body = DrawOpts { font_size: 13.0, color: muted, ..DrawOpts::default() };
        let yes = DrawOpts { font_size: 13.0, color: to_u8(colors.accent_yes), ..DrawOpts::default() };
        let no = DrawOpts { font_size: 13.0, color: to_u8(colors.accent_no), ..DrawOpts::default() };

        let pad = 20.0;
        let ui = sugarloaf.text_mut();
        ui.draw(x + pad, y + 18.0, HEADING, &heading);
        ui.draw(x + pad, y + 50.0, BODY, &body);
        let row = y + 86.0;
        let mut cx = x + pad;
        cx += ui.draw(cx, row, KEY_YES, &yes);
        cx += ui.draw(cx, row, LABEL_YES, &body);
        cx += 24.0;
        cx += ui.draw(cx, row, KEY_NO, &no);
        ui.draw(cx, row, LABEL_NO, &body);
    }
}
