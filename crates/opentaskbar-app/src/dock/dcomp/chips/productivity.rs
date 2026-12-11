//! Dynamic Island productivity widgets: compact capsules and expanded cards for
//! World Clock (flip clock), Sticky Notes, Clipboard History and Keep Awake.
//! Flat surfaces, 1 DIP hairlines and the accent only on the primary control.

use crate::dock::dcomp::*;
use crate::dock::dynamic_island::IslandDetailLayout;
use crate::widgets::island_productivity::{ProductivityChip, ProductivityDetail};
use windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush;

type Rect = (f32, f32, f32, f32);

const NOTE_GLYPH: &str = "\u{E70B}";
const CLIPBOARD_GLYPH: &str = "\u{E8C8}";
const AWAKE_GLYPH: &str = "\u{EC32}";
const CHECK_GLYPH: &str = "\u{E73E}";
const MONO_FAMILY: &str = "Cascadia Mono";

/// Theme colors shared by the compact capsules and expanded cards.
struct Theme {
    base: Rgb,
    primary: Rgb,
    secondary: Rgb,
    accent: Rgb,
    ok: Rgb,
    warm: Rgb,
    tile: Rgb,
    tile_text: Rgb,
    hinge: (Rgb, f32),
    is_dark: bool,
}

impl Theme {
    fn new(is_dark: bool) -> Self {
        let pal = design::active_palette(is_dark);
        Self {
            base: if is_dark {
                (0xff, 0xff, 0xff)
            } else {
                (0x0f, 0x14, 0x1e)
            },
            primary: pal.text_primary,
            secondary: pal.text_secondary,
            accent: pal.accent,
            ok: pal.success,
            warm: pal.warning,
            tile: if is_dark {
                (0x2b, 0x2e, 0x35)
            } else {
                (0x23, 0x26, 0x2d)
            },
            tile_text: (0xf3, 0xf4, 0xf6),
            hinge: ((0x00, 0x00, 0x00), if is_dark { 0.7 } else { 0.55 }),
            is_dark,
        }
    }

    /// Neutral wash: `0.05` rows, `0.09` tracks and tiles, `0.07` hairlines.
    fn wash(&self, alpha: f32) -> D2D1_COLOR_F {
        let alpha = if self.is_dark { alpha } else { alpha * 0.9 };
        color_rgba(self.base.0, self.base.1, self.base.2, alpha)
    }
}

fn to_rect(r: Rect) -> D2D_RECT_F {
    rect(r.0, r.1, r.2, r.3)
}

/// Paints the productivity drawing calls with one device context and engine.
struct Painter<'a> {
    engine: &'a DcompEngine,
    dc: &'a ID2D1DeviceContext,
    ink: Theme,
}

impl Painter<'_> {
    unsafe fn brush(&self, color: D2D1_COLOR_F) -> Result<ID2D1SolidColorBrush> {
        // SAFETY: `dc` is the live render target of the surface being drawn.
        unsafe { self.dc.CreateSolidColorBrush(&raw const color, None) }
    }

    unsafe fn solid(&self, rgb: Rgb, alpha: f32) -> Result<ID2D1SolidColorBrush> {
        // SAFETY: see `brush`.
        unsafe { self.brush(color_rgba(rgb.0, rgb.1, rgb.2, alpha)) }
    }

    unsafe fn fill(&self, r: Rect, radius: f32, color: D2D1_COLOR_F) -> Result<()> {
        // SAFETY: see `brush`.
        unsafe {
            let brush = self.brush(color)?;
            self.dc
                .FillRoundedRectangle(&rrect(r.0, r.1, r.2, r.3, radius), &brush);
        }
        Ok(())
    }

    fn format(&self, size: f32, bold: bool, align: u8) -> Result<IDWriteTextFormat> {
        self.engine.cached_text_format(
            design::fonts::scaled_size(size).min(size * 1.25),
            bold,
            align,
        )
    }

    /// Single-line monospace format for code-like clips.
    unsafe fn mono_format(&self, size: f32) -> Result<IDWriteTextFormat> {
        // SAFETY: plain DirectWrite factory calls on the engine's shared factory.
        unsafe {
            let fmt = self.engine.dwrite_factory.CreateTextFormat(
                &HSTRING::from(MONO_FAMILY),
                None,
                DWRITE_FONT_WEIGHT_MEDIUM,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                design::fonts::scaled_size(size).min(size * 1.25),
                &HSTRING::from(design::fonts::ui_locale().as_str()),
            )?;
            fmt.SetTextAlignment(
                windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            if let Ok(sign) = self.engine.dwrite_factory.CreateEllipsisTrimmingSign(&fmt) {
                let _ = fmt.SetTrimming(&raw const trimming, &sign);
            }
            Ok(fmt)
        }
    }

    /// Draws `text` inside `r` with tabular figures, trimmed with an ellipsis.
    unsafe fn text(
        &self,
        text: &str,
        fmt: &IDWriteTextFormat,
        r: Rect,
        brush: &ID2D1SolidColorBrush,
    ) -> Result<()> {
        if text.is_empty() || r.2 - r.0 < 1.0 || r.3 - r.1 < 1.0 {
            return Ok(());
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: DirectWrite layout drawn onto the live render target.
        unsafe {
            let layout =
                self.engine
                    .dwrite_factory
                    .CreateTextLayout(&wide, fmt, r.2 - r.0, r.3 - r.1)?;
            let _ = layout.SetTypography(
                &self.engine.tnum_typo,
                windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_RANGE {
                    startPosition: 0,
                    length: u32::try_from(wide.len()).unwrap_or(u32::MAX),
                },
            );
            self.dc.DrawTextLayout(
                Vector2 { X: r.0, Y: r.1 },
                &layout,
                brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
        Ok(())
    }

    fn measure(&self, text: &str, fmt: &IDWriteTextFormat) -> f32 {
        self.engine.measure_chip_text(text, fmt, 40.0)
    }

    unsafe fn glyph(&self, glyph: &str, r: Rect, size: f32, color: Rgb, alpha: f32) -> Result<()> {
        // SAFETY: see `brush`.
        unsafe { draw_fluent_str_d2d(self.engine, self.dc, glyph, to_rect(r), size, color, alpha) }
    }

    /// Track-and-knob switch; `on` uses `on_color`.
    unsafe fn switch(&self, r: Rect, on: bool, on_color: Rgb) -> Result<()> {
        let height = r.3 - r.1;
        let radius = height * 0.5;
        // SAFETY: see `brush`.
        unsafe {
            if on {
                self.fill(
                    r,
                    radius,
                    color_rgba(on_color.0, on_color.1, on_color.2, 1.0),
                )?;
            } else {
                self.fill(r, radius, self.ink.wash(0.14))?;
            }
            let knob = radius - 2.0;
            let cx = if on { r.2 - radius } else { r.0 + radius };
            let shadow = self.brush(color_rgba(0, 0, 0, 0.18))?;
            let center = |dy: f32| D2D1_ELLIPSE {
                point: Vector2 {
                    X: cx,
                    Y: r.1 + radius + dy,
                },
                radiusX: knob,
                radiusY: knob,
            };
            self.dc.FillEllipse(&center(0.5), &shadow);
            let white = self.solid((0xff, 0xff, 0xff), 1.0)?;
            self.dc.FillEllipse(&center(0.0), &white);
        }
        Ok(())
    }

    /// 1 DIP separator across `left..right` at `y`.
    unsafe fn hairline(&self, left: f32, right: f32, y: f32) -> Result<()> {
        // SAFETY: see `brush`.
        unsafe {
            let brush = self.brush(self.ink.wash(0.08))?;
            self.dc
                .FillRectangle(&rect(left, y.floor(), right, y.floor() + 1.0), &brush);
        }
        Ok(())
    }

    /// One flip tile: split face, hinge line and centered digits.
    unsafe fn flip_tile(
        &self,
        r: Rect,
        digits: &str,
        fmt: &IDWriteTextFormat,
        radius: f32,
    ) -> Result<()> {
        let (hinge, alpha) = self.ink.hinge;
        // SAFETY: see `brush`.
        unsafe {
            self.fill(
                r,
                radius,
                color_rgba(self.ink.tile.0, self.ink.tile.1, self.ink.tile.2, 1.0),
            )?;
            let ink = self.solid(self.ink.tile_text, 1.0)?;
            self.text(digits, fmt, r, &ink)?;
            let mid = ((r.1 + r.3) * 0.5).floor();
            let line = self.solid(hinge, alpha)?;
            self.dc
                .FillRectangle(&rect(r.0, mid, r.2, mid + 1.0), &line);
        }
        Ok(())
    }
}

impl DcompEngine {
    /// Draws a compact productivity capsule inside `width × height` DIPs.
    ///
    /// # Safety
    /// `dc` must be between `BeginDraw` and `EndDraw` with the DPI transform applied.
    pub(crate) unsafe fn draw_productivity_chip(
        &self,
        dc: &ID2D1DeviceContext,
        chip: &ProductivityChip,
        width: f32,
        height: f32,
        is_dark: bool,
    ) -> Result<()> {
        let p = Painter {
            engine: self,
            dc,
            ink: Theme::new(is_dark),
        };
        let cy = height * 0.5;
        let primary = |alpha| unsafe { p.solid(p.ink.primary, alpha) };
        // SAFETY: every call draws on the caller's live render target.
        unsafe {
            match chip {
                ProductivityChip::FlipClock { hours, minutes, .. } => {
                    let tile_h = (height - 8.0).clamp(16.0, 24.0);
                    let tile_w = (tile_h * 0.625).round();
                    let total = 4.0 * tile_w + 3.0 * 2.0 + 7.0;
                    let mut x = ((width - total) * 0.5).max(0.0);
                    let top = cy - tile_h * 0.5;
                    let fmt = p.format(15.0, true, 0)?;
                    let face = p.ink.wash(0.09);
                    let page = if is_dark {
                        (0x0f, 0x10, 0x13)
                    } else {
                        (0xec, 0xee, 0xf1)
                    };
                    let ink = primary(0.98)?;
                    let colon = p.solid(p.ink.secondary, 0.9)?;
                    for (index, digit) in hours.chars().chain(minutes.chars()).enumerate() {
                        if index == 2 {
                            p.text(
                                ":",
                                &fmt,
                                (x - 1.0, top, x + 8.0, top + tile_h - 1.0),
                                &colon,
                            )?;
                            x += 9.0;
                        }
                        let tile = (x, top, x + tile_w, top + tile_h);
                        p.fill(tile, 4.0, face)?;
                        p.text(&digit.to_string(), &fmt, tile, &ink)?;
                        let mid = ((tile.1 + tile.3) * 0.5).floor();
                        let line = p.solid(page, 0.9)?;
                        dc.FillRectangle(&rect(tile.0, mid, tile.2, mid + 1.0), &line);
                        x += tile_w + 2.0;
                    }
                }
                ProductivityChip::Notes { latest, count } => {
                    p.glyph(
                        NOTE_GLYPH,
                        (12.0, cy - 9.0, 30.0, cy + 9.0),
                        15.0,
                        p.ink.warm,
                        0.96,
                    )?;
                    let badge_fmt = p.format(11.0, true, 0)?;
                    let label = count.to_string();
                    let badge_w = (p.measure(&label, &badge_fmt) + 14.0).max(20.0);
                    let badge = (width - 14.0 - badge_w, cy - 10.0, width - 14.0, cy + 10.0);
                    p.fill(badge, 10.0, p.ink.wash(0.09))?;
                    let muted = p.solid(p.ink.secondary, 0.95)?;
                    p.text(&label, &badge_fmt, badge, &muted)?;
                    p.text(
                        latest,
                        &p.format(13.0, false, 1)?,
                        (38.0, 0.0, badge.0 - 8.0, height),
                        &primary(0.98)?,
                    )?;
                }
                ProductivityChip::Clipboard { latest } => {
                    p.glyph(
                        CLIPBOARD_GLYPH,
                        (12.0, cy - 9.0, 30.0, cy + 9.0),
                        15.0,
                        p.ink.secondary,
                        0.96,
                    )?;
                    p.text(
                        latest,
                        &p.mono_format(12.0)?,
                        (38.0, 0.0, width - 14.0, height),
                        &primary(0.98)?,
                    )?;
                }
                ProductivityChip::Awake { countdown, active } => {
                    let icon = if *active { p.ink.warm } else { p.ink.secondary };
                    p.glyph(
                        AWAKE_GLYPH,
                        (12.0, cy - 9.0, 30.0, cy + 9.0),
                        15.0,
                        icon,
                        0.96,
                    )?;
                    let switch = (width - 14.0 - 26.0, cy - 8.0, width - 14.0, cy + 8.0);
                    p.switch(switch, *active, p.ink.ok)?;
                    let ink = if *active {
                        primary(0.98)?
                    } else {
                        p.solid(p.ink.secondary, 0.95)?
                    };
                    p.text(
                        countdown,
                        &p.format(13.0, true, 1)?,
                        (38.0, 0.0, switch.0 - 8.0, height),
                        &ink,
                    )?;
                }
            }
        }
        Ok(())
    }

    /// Draws an expanded productivity card in panel-local coordinates.
    ///
    /// # Safety
    /// `dc` must be between `BeginDraw` and `EndDraw` with the DPI transform applied.
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn draw_productivity_detail(
        &self,
        dc: &ID2D1DeviceContext,
        detail: &ProductivityDetail,
        title: &str,
        layout: &IslandDetailLayout,
        hovered: Option<usize>,
        pressed: Option<usize>,
        is_dark: bool,
    ) -> Result<()> {
        let p = Painter {
            engine: self,
            dc,
            ink: Theme::new(is_dark),
        };
        let (pl, pt) = (layout.panel.0, layout.panel.1);
        let local = |r: Rect| (r.0 - pl, r.1 - pt, r.2 - pl, r.3 - pt);
        let state_wash = |index: usize| {
            if pressed == Some(index) {
                Some(p.ink.wash(0.09))
            } else if hovered == Some(index) {
                Some(p.ink.wash(0.05))
            } else {
                None
            }
        };
        // SAFETY: every call draws on the caller's live render target.
        unsafe {
            let primary = p.solid(p.ink.primary, 0.98)?;
            let muted = p.solid(p.ink.secondary, 0.95)?;
            p.text(
                title,
                &p.format(13.0, true, 1)?,
                local(layout.title),
                &primary,
            )?;
            let body = p.format(13.0, false, 1)?;
            let meta_right = p.format(12.0, false, 2)?;
            match detail {
                ProductivityDetail::WorldClock { date, cities } => {
                    p.text(date, &meta_right, local(layout.subtitle), &muted)?;
                    let name_fmt = p.format(13.0, true, 0)?;
                    let offset_fmt = p.format(12.0, false, 0)?;
                    for (city, &column) in cities.iter().zip(&layout.rows) {
                        let c = local(column);
                        let tile_w = ((c.2 - c.0 - 12.0) * 0.5).clamp(28.0, 46.0);
                        let tile_h = (tile_w * 56.0 / 46.0).round();
                        let digits = p.format(tile_w * 30.0 / 46.0, true, 0)?;
                        let flip_w = tile_w * 2.0 + 12.0;
                        let left = ((c.0 + c.2 - flip_w) * 0.5).round();
                        let top = c.1;
                        p.flip_tile(
                            (left, top, left + tile_w, top + tile_h),
                            &city.hours,
                            &digits,
                            8.0,
                        )?;
                        let right = left + tile_w + 12.0;
                        p.flip_tile(
                            (right, top, right + tile_w, top + tile_h),
                            &city.minutes,
                            &digits,
                            8.0,
                        )?;
                        let dot = p.solid(p.ink.secondary, 0.8)?;
                        let cx = left + tile_w + 6.0;
                        for dy in [-4.0, 4.0] {
                            let cy = top + tile_h * 0.5 + dy;
                            dc.FillRoundedRectangle(
                                &rrect(cx - 2.0, cy - 2.0, cx + 2.0, cy + 2.0, 2.0),
                                &dot,
                            );
                        }
                        let name_top = top + tile_h + 8.0;
                        p.text(
                            &city.name,
                            &name_fmt,
                            (c.0, name_top, c.2, name_top + 18.0),
                            &primary,
                        )?;
                        p.text(
                            &city.offset,
                            &offset_fmt,
                            (c.0, name_top + 18.0, c.2, name_top + 34.0),
                            &muted,
                        )?;
                    }
                }
                ProductivityDetail::Notes {
                    notes,
                    empty,
                    placeholder,
                    submit,
                } => {
                    let meta_fmt = p.format(12.0, false, 2)?;
                    for (index, (note, &row)) in notes.iter().zip(&layout.rows).enumerate() {
                        let r = local(row);
                        if let Some(wash) = state_wash(index) {
                            p.fill(r, 12.0, wash)?;
                        } else if index > 0 {
                            p.hairline(r.0 + 8.0, r.2 - 8.0, r.1)?;
                        }
                        let meta_w = if note.meta.is_empty() {
                            0.0
                        } else {
                            p.measure(&note.meta, &meta_fmt) + 12.0
                        };
                        p.text(
                            &note.text,
                            &body,
                            (r.0 + 8.0, r.1, r.2 - 8.0 - meta_w, r.3),
                            &primary,
                        )?;
                        p.text(
                            &note.meta,
                            &meta_fmt,
                            (r.2 - 8.0 - meta_w, r.1, r.2 - 8.0, r.3),
                            &muted,
                        )?;
                    }
                    if notes.is_empty() {
                        p.text(empty, &body, local(layout.headline), &muted)?;
                    }
                    if let Some(&compose) = layout.buttons.last() {
                        let index = layout.buttons.len() - 1;
                        let r = local(compose);
                        let wash = if pressed == Some(index) || hovered == Some(index) {
                            p.ink.wash(0.09)
                        } else {
                            p.ink.wash(0.05)
                        };
                        p.fill(r, 12.0, wash)?;
                        let label_fmt = p.format(12.0, true, 0)?;
                        let label = format!("{submit} \u{21B5}");
                        let send_w = p.measure(&label, &label_fmt) + 22.0;
                        let send = (r.2 - 6.0 - send_w, r.1 + 6.0, r.2 - 6.0, r.3 - 6.0);
                        let accent = p.ink.accent;
                        let alpha = if pressed == Some(index) { 0.82 } else { 1.0 };
                        p.fill(send, 8.0, color_rgba(accent.0, accent.1, accent.2, alpha))?;
                        let white = p.solid((0xff, 0xff, 0xff), 1.0)?;
                        p.text(&label, &label_fmt, send, &white)?;
                        p.text(
                            placeholder,
                            &body,
                            (r.0 + 12.0, r.1, send.0 - 8.0, r.3),
                            &muted,
                        )?;
                    }
                }
                ProductivityDetail::Clipboard {
                    clips,
                    empty,
                    copied_label,
                } => {
                    let mono = p.mono_format(12.0)?;
                    let ok_fmt = p.format(12.0, false, 1)?;
                    let ok = p.solid(p.ink.ok, 1.0)?;
                    let ok_w = p.measure(copied_label, &ok_fmt) + 20.0;
                    for (index, (clip, &row)) in clips.iter().zip(&layout.rows).enumerate() {
                        let r = local(row);
                        if let Some(wash) = state_wash(index) {
                            p.fill(r, 12.0, wash)?;
                        } else if index > 0 && state_wash(index - 1).is_none() {
                            p.hairline(r.0 + 8.0, r.2 - 8.0, r.1)?;
                        }
                        let text_right = if clip.copied {
                            r.2 - 12.0 - ok_w
                        } else {
                            r.2 - 8.0
                        };
                        let fmt = if clip.mono { &mono } else { &body };
                        p.text(&clip.text, fmt, (r.0 + 8.0, r.1, text_right, r.3), &primary)?;
                        if clip.copied {
                            let left = r.2 - 8.0 - ok_w;
                            let cy = (r.1 + r.3) * 0.5;
                            p.glyph(
                                CHECK_GLYPH,
                                (left, cy - 7.0, left + 14.0, cy + 7.0),
                                11.0,
                                p.ink.ok,
                                1.0,
                            )?;
                            p.text(
                                copied_label,
                                &ok_fmt,
                                (left + 18.0, r.1, r.2 - 8.0, r.3),
                                &ok,
                            )?;
                        }
                    }
                    if clips.is_empty() {
                        p.text(empty, &body, local(layout.headline), &muted)?;
                    }
                }
                ProductivityDetail::Awake {
                    countdown,
                    active,
                    ends,
                    presets,
                    keep_display_label,
                    keep_display,
                } => {
                    let [time, ends_rect, track, option] = [0, 1, 2, 3].map(|i| {
                        layout
                            .rows
                            .get(i)
                            .copied()
                            .map_or((0.0, 0.0, 0.0, 0.0), local)
                    });
                    let time_ink = if *active { &primary } else { &muted };
                    p.text(countdown, &p.format(32.0, true, 1)?, time, time_ink)?;
                    p.text(ends, &p.format(12.0, false, 1)?, ends_rect, &muted)?;
                    if let Some(&switch) = layout.buttons.first() {
                        p.switch(local(switch), *active, p.ink.accent)?;
                    }
                    p.fill(track, 10.0, p.ink.wash(0.09))?;
                    let pill_fmt = p.format(12.0, false, 0)?;
                    let pill_bold = p.format(12.0, true, 0)?;
                    let selected_fill = if is_dark {
                        color_rgba(0xff, 0xff, 0xff, 0.14)
                    } else {
                        color_rgba(0xff, 0xff, 0xff, 1.0)
                    };
                    for (offset, (preset, &pill)) in presets
                        .iter()
                        .zip(layout.buttons.iter().skip(1))
                        .enumerate()
                    {
                        let r = local(pill);
                        if preset.selected {
                            p.fill(r, 8.0, selected_fill)?;
                            p.text(&preset.label, &pill_bold, r, &primary)?;
                        } else {
                            if let Some(wash) = state_wash(offset + 1) {
                                p.fill(r, 8.0, wash)?;
                            }
                            p.text(&preset.label, &pill_fmt, r, &muted)?;
                        }
                    }
                    p.hairline(option.0, option.2, option.1)?;
                    let row = (option.0, option.1 + 1.0, option.2, option.3);
                    p.text(
                        keep_display_label,
                        &body,
                        (row.0, row.1, row.2 - 52.0, row.3),
                        &primary,
                    )?;
                    let cy = (row.1 + row.3) * 0.5;
                    p.switch(
                        (row.2 - 40.0, cy - 12.0, row.2, cy + 12.0),
                        *keep_display,
                        p.ink.accent,
                    )?;
                }
            }
        }
        Ok(())
    }
}
