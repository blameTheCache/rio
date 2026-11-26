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

/// Which button a point is over.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum QuitButton {
    Close,
    Cancel,
}

#[derive(Default)]
pub struct ConfirmQuit {
    active: bool,
    /// Custom: button rects from the last render, logical px [x, y, w, h].
    buttons: std::cell::Cell<Option<([f32; 4], [f32; 4])>>,
    hover: std::cell::Cell<Option<QuitButton>>,
}

impl ConfirmQuit {
    #[inline]
    pub fn is_active(&self) -> bool {
        self.active
    }

    #[inline]
    pub fn set_active(&mut self, active: bool) {
        self.active = active;
        if !active {
            self.buttons.set(None);
            self.hover.set(None);
        }
    }

    /// Button under a point in logical px, if any.
    pub fn hit(&self, x: f32, y: f32) -> Option<QuitButton> {
        let (close, cancel) = self.buttons.get()?;
        let inside = |r: [f32; 4]| x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3];
        if inside(close) {
            Some(QuitButton::Close)
        } else if inside(cancel) {
            Some(QuitButton::Cancel)
        } else {
            None
        }
    }

    /// Update hover state; returns true if it changed (needs a redraw).
    pub fn set_hover(&self, button: Option<QuitButton>) -> bool {
        let changed = self.hover.get() != button;
        self.hover.set(button);
        changed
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

        let fg = to_u8(colors.foreground);
        let muted = to_u8(mix(colors.background, colors.foreground, 0.62));
        let label = to_u8(mix(colors.background, colors.foreground, 0.80));
        let heading = DrawOpts { font_size: 17.0, color: fg, ..DrawOpts::default() };
        let body = DrawOpts { font_size: 13.0, color: muted, ..DrawOpts::default() };
        let btn_text = DrawOpts { font_size: 13.0, color: label, ..DrawOpts::default() };
        let yes = DrawOpts { font_size: 13.0, color: to_u8(colors.accent_yes), ..DrawOpts::default() };
        let no = DrawOpts { font_size: 13.0, color: to_u8(colors.accent_no), ..DrawOpts::default() };

        // Size the card to the widest line so both side margins match.
        let pad = 24.0;
        let gap = 10.0; // between buttons
        let bpad = 12.0; // inside a button, left/right
        let bh = 28.0; // button height
        let (heading_w, body_w, yes_w, no_w) = {
            let ui = sugarloaf.text_mut();
            (
                ui.measure(HEADING, &heading),
                ui.measure(BODY, &body),
                ui.measure(KEY_YES, &yes) + ui.measure(LABEL_YES, &btn_text) + bpad * 2.0,
                ui.measure(KEY_NO, &no) + ui.measure(LABEL_NO, &btn_text) + bpad * 2.0,
            )
        };
        let keys_w = yes_w + gap + no_w;
        let card_w = (heading_w.max(body_w).max(keys_w) + pad * 2.0)
            .ceil()
            .min(win_w - 32.0);
        let card_h = 128.0;
        let x = ((win_w - card_w) / 2.0).round();
        let y = ((win_h - card_h) / 2.0).round();
        // Soft drop shadow (stacked translucent rounded rects) instead of a
        // 1px outline: the outline went thin/blurry on the curved corners at
        // fractional scaling and made the card look chipped. Centred and
        // faint per layer, so every edge fades out evenly.
        const RADIUS: f32 = 12.0;
        for i in 1..=10 {
            let spread = i as f32 * 1.6;
            sugarloaf.rounded_rect(
                None,
                x - spread,
                y - spread + 1.0,
                card_w + spread * 2.0,
                card_h + spread * 2.0,
                [0.0, 0.0, 0.0, 0.028],
                0.0,
                RADIUS + spread,
                21,
            );
        }
        let card = mix(colors.background, colors.foreground, 0.09);
        sugarloaf.rounded_rect(None, x, y, card_w, card_h, card, 0.0, RADIUS, 22);

        // Buttons, right-aligned: [y close] [n / esc cancel]. Clickable;
        // hover tints them (close towards the theme's red).
        let by = y + card_h - pad + 4.0 - bh;
        let yes_x = x + card_w - pad - keys_w;
        let no_x = yes_x + yes_w + gap;
        let hover = self.hover.get();
        let btn_base = mix(colors.background, colors.foreground, 0.15);
        let yes_bg = if hover == Some(QuitButton::Close) {
            mix(btn_base, colors.accent_yes, 0.30)
        } else {
            btn_base
        };
        let no_bg = if hover == Some(QuitButton::Cancel) {
            mix(btn_base, colors.accent_no, 0.25)
        } else {
            btn_base
        };
        sugarloaf.rounded_rect(None, yes_x, by, yes_w, bh, yes_bg, 0.0, 7.0, 23);
        sugarloaf.rounded_rect(None, no_x, by, no_w, bh, no_bg, 0.0, 7.0, 23);
        self.buttons
            .set(Some(([yes_x, by, yes_w, bh], [no_x, by, no_w, bh])));

        let ui = sugarloaf.text_mut();
        ui.draw(x + pad, y + 18.0, HEADING, &heading);
        ui.draw(x + pad, y + 49.5, BODY, &body);
        let row = by + 5.5;
        let mut cx = yes_x + bpad;
        cx += ui.draw(cx, row, KEY_YES, &yes);
        ui.draw(cx, row, LABEL_YES, &btn_text);
        let mut cx = no_x + bpad;
        cx += ui.draw(cx, row, KEY_NO, &no);
        ui.draw(cx, row, LABEL_NO, &btn_text);
    }
}

