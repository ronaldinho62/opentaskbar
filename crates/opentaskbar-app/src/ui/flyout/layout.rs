// Legacy Win32/DirectComposition/GPUI FFI glue; new unsafe blocks must carry SAFETY comments.
#![allow(clippy::undocumented_unsafe_blocks)]
use crate::ui::flyout::*;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
};

#[derive(Clone, Copy)]
pub struct HitTarget {
    pub(crate) id: u32,
    pub(crate) rect: RECT,
    pub(crate) menu_id: u32,
    pub(crate) is_slider: bool,
    /// C2 `SeekSlider`: draggable timeline emitting `LiveEvent::Seek`.
    pub(crate) is_seek: bool,
    /// C2 `TextInput`: click focuses an in-place editor.
    pub(crate) is_text: bool,
    /// Rows sharing a group can be dragged into a new order (`LiveEvent::Reorder`);
    /// their order in the target list is their order in the group.
    pub(crate) drag_group: Option<u32>,
}

impl HitTarget {
    pub(crate) const fn click(id: u32, rect: RECT) -> Self {
        Self::with_menu(id, id, rect)
    }

    pub(crate) const fn with_menu(id: u32, menu_id: u32, rect: RECT) -> Self {
        Self {
            id,
            rect,
            menu_id,
            is_slider: false,
            is_seek: false,
            is_text: false,
            drag_group: None,
        }
    }

    pub(crate) const fn slider(id: u32, rect: RECT, is_seek: bool) -> Self {
        Self {
            id,
            rect,
            menu_id: id,
            is_slider: true,
            is_seek,
            is_text: false,
            drag_group: None,
        }
    }

    pub(crate) const fn text(id: u32, rect: RECT) -> Self {
        Self {
            id,
            rect,
            menu_id: id,
            is_slider: false,
            is_seek: false,
            is_text: true,
            drag_group: None,
        }
    }

    pub(crate) const fn reorderable(id: u32, group: u32, rect: RECT) -> Self {
        Self {
            drag_group: Some(group),
            ..Self::click(id, rect)
        }
    }
}

pub fn matching_target_index(targets: &[HitTarget], old: HitTarget) -> Option<usize> {
    targets.iter().position(|target| {
        target.id == old.id
            && target.is_slider == old.is_slider
            && target.is_seek == old.is_seek
            && target.is_text == old.is_text
    })
}

pub fn next_keyboard_target(
    targets: &[HitTarget],
    current: Option<usize>,
    backwards: bool,
    live: bool,
) -> Option<usize> {
    let count = targets.len();
    if count == 0 {
        return None;
    }
    let mut index = current.filter(|&index| index < count);
    for _ in 0..count {
        let next = match (index, backwards) {
            (Some(index), false) => (index + 1) % count,
            (Some(index), true) => (index + count - 1) % count,
            (None, false) => 0,
            (None, true) => count - 1,
        };
        if !targets[next].is_slider || live {
            return Some(next);
        }
        index = Some(next);
    }
    None
}

#[derive(Debug, PartialEq)]
pub enum KeyboardTargetAction {
    Activate(u32),
    Edit(u32),
    Adjust { id: u32, ratio: f32, seek: bool },
}

pub fn keyboard_target_action(
    target: HitTarget,
    key: u16,
    spec: &FlyoutSpec,
    live: bool,
) -> Option<KeyboardTargetAction> {
    if target.is_slider {
        if !live {
            return None;
        }
        let delta = match key {
            VK_LEFT | VK_DOWN => -0.05,
            VK_RIGHT | VK_UP => 0.05,
            _ => return None,
        };
        let ratio = if target.is_seek {
            spec.blocks.iter().find_map(|block| match block {
                FlyoutBlock::SeekSlider { id, ratio, .. } if *id == target.id => Some(*ratio),
                _ => None,
            })?
        } else {
            audio_slider_ratio(spec, target.id)?
        };
        if !ratio.is_finite() {
            return None;
        }
        return Some(KeyboardTargetAction::Adjust {
            id: target.id,
            ratio: (ratio + delta).clamp(0.0, 1.0),
            seek: target.is_seek,
        });
    }
    if target.is_text {
        return (key == VK_RETURN).then_some(KeyboardTargetAction::Edit(target.id));
    }
    if !matches!(key, VK_RETURN | VK_SPACE) {
        return None;
    }
    Some(KeyboardTargetAction::Activate(target.id))
}

/// Current ratio of the `AudioSliderSection` whose slider id is `id`.
fn audio_slider_ratio(spec: &FlyoutSpec, id: u32) -> Option<f32> {
    spec.blocks.iter().find_map(|block| match block {
        FlyoutBlock::AudioSliderSection {
            slider_id, ratio, ..
        } if *slider_id == id => Some(*ratio),
        _ => None,
    })
}

/// Next ratio after a wheel step from a live current ratio, or `None` when the
/// value would not change (clamped at the ends).
pub fn wheel_next_ratio(current: f32, step: f32, wheel_delta: i16) -> Option<f32> {
    let current = current.clamp(0.0, 1.0);
    let next = (current + step * f32::from(wheel_delta) / 120.0).clamp(0.0, 1.0);
    (next.is_finite() && (next - current).abs() > f32::EPSILON).then_some(next)
}

/// `(top, bottom)` of each row of a drag group, in content pixels.
pub(crate) fn group_rows(targets: &[HitTarget], group: u32) -> Vec<(i32, i32)> {
    targets
        .iter()
        .filter(|target| target.drag_group == Some(group))
        .map(|target| (target.rect.top, target.rect.bottom))
        .collect()
}

/// Where row `from` lands when dropped at content `y`: the number of other rows
/// whose middle is above the pointer.
pub fn reorder_drop_index(rows: &[(i32, i32)], from: usize, y: i32) -> usize {
    rows.iter()
        .enumerate()
        .filter(|&(index, &(top, bottom))| index != from && (top + bottom) / 2 < y)
        .count()
}

/// Content y of the line that shows where row `from` would land at index `to`;
/// `None` when it would not move.
pub fn reorder_line_y(rows: &[(i32, i32)], from: usize, to: usize, gap: i32) -> Option<i32> {
    let &(top, bottom) = rows.get(to)?;
    match to.cmp(&from) {
        std::cmp::Ordering::Less => Some(top - gap / 2),
        std::cmp::Ordering::Greater => Some(bottom + gap / 2),
        std::cmp::Ordering::Equal => None,
    }
}

/// How far a pressed row must move before it is dragged rather than clicked.
pub(crate) const ROW_DRAG_THRESHOLD_DIPS: f32 = 4.0;

/// Width of a `CheckRow`'s tick box hit area, at the row's right edge.
pub(crate) const CHECK_BOX_HIT_DIPS: f32 = 38.0;
/// Width of a `CheckRow`'s delete button hit area, just left of the tick box.
pub(crate) const CHECK_DELETE_HIT_DIPS: f32 = 30.0;

/// How long a scrolling label rests at each end before moving on.
const MARQUEE_HOLD_SECS: f32 = 0.8;
/// How fast a scrolling label moves, in DIPs per second.
const MARQUEE_DIPS_PER_SEC: f32 = 30.0;

/// How far a hovered label that is `overflow` DIPs too wide has scrolled left after
/// `elapsed`: it rests at the start, scrolls to its end, rests there and starts over.
pub fn marquee_offset_dips(overflow: f32, elapsed: Duration) -> f32 {
    if !overflow.is_finite() || overflow <= 0.0 {
        return 0.0;
    }
    let travel = overflow / MARQUEE_DIPS_PER_SEC;
    let cycle = travel + 2.0 * MARQUEE_HOLD_SECS;
    let at = elapsed.as_secs_f32() % cycle;
    ((at - MARQUEE_HOLD_SECS) * MARQUEE_DIPS_PER_SEC).clamp(0.0, overflow)
}

#[inline]
pub const fn rect_i32(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}

/// Null-terminated, empty-safe wrapper around `user32!DrawTextW` (kept for unit test coverage).
#[cfg(test)]
pub unsafe fn draw_gdi_text(hdc: HDC, text: &str, rc: &mut RECT, format: u32) {
    if text.is_empty() {
        return;
    }
    let mut buf: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let len = (buf.len() - 1) as i32;
    unsafe {
        DrawTextW(hdc, buf.as_mut_ptr(), len, rc, format);
    }
}

#[cfg(test)]
pub fn rgb(r: u8, g: u8, b: u8) -> u32 {
    u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16)
}

#[cfg(test)]
pub fn blend_rgb(from: u32, to: u32, t: f32) -> u32 {
    let channel = |shift: u32| {
        let a = ((from >> shift) & 0xff) as f32;
        let b = ((to >> shift) & 0xff) as f32;
        ((a + (b - a) * t.clamp(0.0, 1.0)).round() as u32) & 0xff
    };
    rgb(channel(0) as u8, channel(8) as u8, channel(16) as u8)
}

/// Shared slider track + filled bar + halo + circular thumb painter (`AudioSliderSection` & `SeekSlider`).
///
/// `hot_t` is the animated hover/drag intensity in `0.0..=1.0`; the thumb radius interpolates
/// between the resting and hot sizes so the growth never snaps. The thumb centre comes from
/// [`thumb_geometry`], the same function used for hit-testing.
#[allow(clippy::too_many_arguments)]
pub fn draw_slider_track(
    d2d: &DcD2d,
    left: f32,
    width: f32,
    mid_y: f32,
    ratio: f32,
    hot_t: f32,
    dpi: f32,
    track_col: D2D1_COLOR_F,
    fill_col: D2D1_COLOR_F,
    ring_col: D2D1_COLOR_F,
    thumb_core: D2D1_COLOR_F,
    thumb_halo: D2D1_COLOR_F,
) {
    let sf = |v: f32| v * dpi;
    let tr_h = sf(5.0).max(4.0);
    let tr_r = tr_h * 0.5;
    d2d.fill_rrect(
        left,
        mid_y - tr_r,
        left + width,
        mid_y + tr_r,
        tr_r,
        track_col,
    );
    let fill_w = width * ratio.clamp(0.0, 1.0);
    if fill_w > sf(2.0) {
        d2d.fill_rrect(
            left,
            mid_y - tr_r,
            left + fill_w,
            mid_y + tr_r,
            tr_r,
            fill_col,
        );
    }
    let hot_t = if hot_t.is_finite() {
        hot_t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let thumb = thumb_geometry(ratio, width, thumb_radius_px(hot_t, dpi));
    let thumb_r = thumb.radius;
    if hot_t > 0.0 {
        d2d.fill_circle(
            left + thumb.center,
            mid_y,
            thumb_r + sf(3.5) * hot_t,
            thumb_halo,
        );
    }
    d2d.fill_circle(left + thumb.center, mid_y, thumb_r, thumb_core);
    d2d.stroke_circle(
        left + thumb.center,
        mid_y,
        thumb_r,
        ring_col,
        sf(1.6).max(1.2),
    );
}

/// Resting thumb radius (5.5 DIP) and hot thumb radius (6.5 DIP) blended by `hot_t`.
pub fn thumb_radius_px(hot_t: f32, dpi: f32) -> f32 {
    let hot_t = if hot_t.is_finite() {
        hot_t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    (5.5 + (6.5 - 5.5) * hot_t) * dpi
}

/// Thumb centre and radius for a track of `width` physical pixels. The centre follows the
/// fill edge exactly and is inset by the radius at both ends, so the painted thumb and the
/// hit-test (`slider_ratio_at`) can never diverge; a track narrower than the thumb collapses
/// to its midpoint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThumbGeometry {
    /// Offset of the thumb centre from the track's left edge (physical pixels).
    pub center: f32,
    pub radius: f32,
}

pub fn thumb_geometry(ratio: f32, width: f32, radius: f32) -> ThumbGeometry {
    let width = if width.is_finite() {
        width.max(0.0)
    } else {
        0.0
    };
    let radius = if radius.is_finite() {
        radius.max(0.0)
    } else {
        0.0
    };
    let ratio = if ratio.is_finite() {
        ratio.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if width <= radius * 2.0 {
        return ThumbGeometry {
            center: width * 0.5,
            radius: radius.min(width * 0.5),
        };
    }
    ThumbGeometry {
        center: (width * ratio).clamp(radius, width - radius),
        radius,
    }
}

/// Pointer x (physical pixels, relative to the track) → ratio in `0.0..=1.0`, derived from the
/// same thumb inset the painter uses.
pub fn slider_ratio_at(x: f32, width: f32, radius: f32) -> f32 {
    let width = if width.is_finite() {
        width.max(0.0)
    } else {
        0.0
    };
    if width <= radius * 2.0 || !x.is_finite() {
        return 0.0;
    }
    ((x - radius) / (width - radius * 2.0)).clamp(0.0, 1.0)
}

/// Physical resting thumb radius used for slider hit-testing (see [`thumb_geometry`]).
pub fn hover_radius_px(dpi: f32) -> f32 {
    thumb_radius_px(0.0, dpi)
}

/// Linear eased progress of a hover animation: `elapsed_ms` over `duration_ms`, clamped.
pub fn hover_progress(hot: bool, current: f32, elapsed_ms: f32, duration_ms: u32) -> f32 {
    let target = if hot { 1.0 } else { 0.0 };
    let current = if current.is_finite() {
        current.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if duration_ms == 0 {
        return target;
    }
    let step = (elapsed_ms / duration_ms as f32).clamp(0.0, 1.0);
    if target > current {
        (current + step).min(target)
    } else {
        (current - step).max(target)
    }
}

/// Background-app row: `[app | pin | stop | close]`.
///
/// Three 30 DIP square action pills are separated by 5 DIP gaps; a gap belongs
/// to no target. `stop` force-terminates the owning process (`PROCESS_TERMINATE`)
/// while `close` sends `WM_CLOSE` for a graceful shutdown — both stay visible so
/// the user can pick the explicit stop action restored in the tray flyout.
pub fn app_row_targets(left: i32, right: i32, top: i32, dpi: f32) -> [RECT; 4] {
    let action_w = (30.0 * dpi).round() as i32;
    let gap = (5.0 * dpi).round() as i32;
    let bottom = top + (42.0 * dpi).round() as i32;
    let pin_left = right - action_w * 3 - gap * 2;
    let stop_left = right - action_w * 2 - gap;
    let close_left = right - action_w;
    [
        (left, pin_left),
        (pin_left, stop_left - gap),
        (stop_left, close_left - gap),
        (close_left, right),
    ]
    .map(|(left, right)| RECT {
        left,
        top,
        right,
        bottom,
    })
}

pub fn is_single_pua_glyph(s: &str) -> Option<char> {
    let mut chars = s.chars();
    let ch = chars.next()?;
    if chars.next().is_none() && (0xE000..=0xF8FF).contains(&(ch as u32)) {
        Some(ch)
    } else {
        None
    }
}

pub fn is_audio_input_label(label: &str) -> bool {
    label == loc::t("AudioInput") || label.eq_ignore_ascii_case("input")
}

/// Column count and per-tile width for `ToggleGrid`/`IconToggleGrid`.
/// Drops from 2 columns to 1 column on narrow flyouts so tiles never overflow `content_w`.
pub fn toggle_grid_layout(content_w: i32, gap: i32, min_tile_w: i32) -> (usize, i32) {
    let two_col_w = (content_w - gap) / 2;
    if two_col_w >= min_tile_w {
        (2, two_col_w)
    } else {
        (1, content_w.max(1))
    }
}

/// Computes the right-hand badge column width (in physical pixels) for
/// `FlyoutBlock::ActionRow`, clamped to `[52 DIP, content_wf * 0.44]` so
/// localized count labels (e.g. `"2 uygulama"`, `"2 applications"`,
/// `"2 aplicaciones"`) render without ellipsis while keeping the title bounded.
#[must_use]
pub fn action_row_badge_width(badge: &str, content_wf: f32, dpi: f32) -> f32 {
    let min_w = 52.0 * dpi;
    let max_w = (content_wf * 0.44).max(min_w);
    let font_px = design::fonts::scaled_size(11.0 * dpi).max(9.0);
    let mut advance_em = 0.0_f32;
    for ch in badge.chars() {
        advance_em += if ch.is_ascii_whitespace() {
            0.34
        } else if matches!(
            ch,
            'i' | 'l' | 'I' | '!' | '.' | ',' | ':' | ';' | '|' | '\'' | '1'
        ) {
            0.42
        } else if matches!(ch, 'm' | 'w' | 'M' | 'W' | '@' | '%' | '—') {
            0.85
        } else if ch.is_ascii() {
            0.62
        } else if (ch as u32) >= 0x2E80 {
            1.05
        } else {
            0.66
        };
    }
    let estimated = advance_em * font_px + 10.0 * dpi;
    estimated.clamp(min_w, max_w)
}

/// Vertical advance (physical px) of one `FlyoutBlock` in both `layout_flyout` and `paint`.
/// Keeping layout and viewport culling on a single helper ensures culled rows stay pixel-exact.
#[must_use]
pub fn block_height_px(block: &FlyoutBlock, dpi: f32) -> i32 {
    block_height_px_for_width(block, dpi, (320.0 * dpi).round() as i32)
}

/// Vertical advance (physical px) of an `AudioSliderSection` card, shared by
/// `layout_flyout`, `paint` and `block_height_px_for_width` so scrolled/culled
/// cards stay pixel-exact with their `HitTarget` rects: a 58 DIP compact card
/// with a 5 DIP gap, otherwise a 21 DIP channel header + 64 DIP card + 6 DIP gap.
#[must_use]
pub fn audio_slider_section_height_px(compact: bool, dpi: f32) -> i32 {
    let s = |v: f32| (v * dpi).round() as i32;
    if compact {
        s(58.0) + s(5.0)
    } else {
        s(21.0) + s(64.0) + s(6.0)
    }
}

#[must_use]
pub fn block_height_px_for_width(block: &FlyoutBlock, dpi: f32, content_w: i32) -> i32 {
    let s = |v: f32| (v * dpi).round() as i32;
    match block {
        FlyoutBlock::Hero { caption, large, .. } => {
            let val_h = if *large { s(46.0) } else { s(34.0) };
            val_h + if caption.is_some() { s(22.0) } else { s(6.0) }
        }
        FlyoutBlock::HeroHeader { .. } => s(52.0),
        FlyoutBlock::CalendarGrid { .. } => s(30.0) + s(8.0) + s(20.0) + 6 * s(32.0) + s(6.0),
        FlyoutBlock::AudioSliderSection { compact, .. } => {
            audio_slider_section_height_px(*compact, dpi)
        }
        FlyoutBlock::MetricTiles(tiles) => {
            let rows = tiles.len().div_ceil(2) as i32;
            rows * s(48.0) + (rows - 1).max(0) * s(8.0) + s(6.0)
        }
        FlyoutBlock::BadgeRow { .. } => s(38.0) + s(4.0),
        FlyoutBlock::CheckRow { text, .. } => check_row_height_px(text, dpi, content_w) + s(4.0),
        FlyoutBlock::StatusHeader { .. } => s(28.0) + s(6.0),
        FlyoutBlock::ToggleGrid(tiles) => {
            let (cols, _) = toggle_grid_layout(content_w, s(8.0), s(80.0));
            let rows = tiles.len().div_ceil(cols) as i32;
            rows * s(52.0) + (rows - 1).max(0) * s(8.0) + s(6.0)
        }
        FlyoutBlock::IconToggleGrid(tiles) => {
            let (cols, _) = toggle_grid_layout(content_w, s(8.0), s(80.0));
            let rows = tiles.len().div_ceil(cols) as i32;
            rows * s(56.0) + (rows - 1).max(0) * s(8.0) + s(6.0)
        }
        FlyoutBlock::GlyphStatRow { .. } => s(30.0),
        FlyoutBlock::GlyphActionRow { subtitle, .. } => {
            (if subtitle.is_some() { s(44.0) } else { s(38.0) }) + s(5.0)
        }
        FlyoutBlock::StatRow { .. } => s(24.0),
        FlyoutBlock::ProgressBar {
            label, value_text, ..
        } => {
            if label.is_empty() && value_text.is_empty() {
                s(16.0)
            } else {
                s(34.0)
            }
        }
        FlyoutBlock::ActionRow { subtitle, .. } => {
            (if subtitle.is_some() { s(42.0) } else { s(34.0) }) + s(4.0)
        }
        FlyoutBlock::AppRow { .. } => s(42.0) + s(3.0),
        FlyoutBlock::ButtonBar(_) => s(34.0) + s(6.0),
        FlyoutBlock::SeekSlider { .. } => s(44.0),
        FlyoutBlock::TextInput { .. } => s(56.0),
        FlyoutBlock::Chart { .. } => s(80.0),
        FlyoutBlock::Image { size_dips, .. } => s(image_size_dips(*size_dips)) + s(8.0),
        FlyoutBlock::IconBar { buttons } => {
            if buttons.is_empty() {
                0
            } else {
                let cols = buttons.len().min(4) as i32;
                let rows = buttons.len().div_ceil(cols as usize) as i32;
                rows * s(48.0) + (rows - 1).max(0) * s(6.0) + s(6.0)
            }
        }
        FlyoutBlock::Separator => s(14.0),
        FlyoutBlock::Note(text) => note_height_px(text, dpi, content_w),
        FlyoutBlock::InfoRow { value, .. } => info_row_height_px(value, dpi, content_w),
        FlyoutBlock::BlankRows(rows) => s(30.0) * *rows as i32,
    }
}

/// Base text sizes (before the user's font size) of a `Note`, an `InfoRow`
/// label and an `InfoRow` value, in DIPs.
pub const NOTE_TEXT_DIPS: f32 = 11.5;
pub const INFO_LABEL_TEXT_DIPS: f32 = 11.0;
pub const INFO_VALUE_TEXT_DIPS: f32 = 12.5;
pub const NOTE_TEXT_WEIGHT: DWRITE_FONT_WEIGHT = DWRITE_FONT_WEIGHT_NORMAL;
pub const INFO_VALUE_TEXT_WEIGHT: DWRITE_FONT_WEIGHT = DWRITE_FONT_WEIGHT_SEMI_BOLD;
/// Lines a wrapped block may take; longer text is trimmed on the last one.
const MAX_WRAPPED_LINES: i32 = 6;

/// Height in DIPs of one line of `size_dips` text at the user's font size,
/// with DirectWrite's default spacing.
#[must_use]
pub fn text_line_dips(size_dips: f32) -> f32 {
    (design::fonts::scaled_size(size_dips) * 1.35).ceil()
}

/// Lines `text` takes when wrapped to `width_px` at the user's font size,
/// measured by DirectWrite as paint draws it. Without DirectWrite it falls
/// back to an estimate that errs long, so text may get room but is not cut.
#[must_use]
pub fn wrapped_line_count(
    text: &str,
    size_dips: f32,
    weight: DWRITE_FONT_WEIGHT,
    width_px: i32,
    dpi: f32,
) -> i32 {
    let measured = design::d2d::wrapped_line_count(text, size_dips * dpi, weight, width_px as f32);
    let lines = measured.map_or_else(
        || {
            let width_dips = (width_px as f32 / dpi).max(1.0);
            let text_dips = crate::ui::menu::estimate_text_width_dips(
                text,
                design::fonts::scaled_size(size_dips),
            ) * 1.15;
            (text_dips / width_dips).ceil() as i32
        },
        |lines| i32::try_from(lines).unwrap_or(MAX_WRAPPED_LINES),
    );
    lines.clamp(1, MAX_WRAPPED_LINES)
}

/// Height of a `Note`: its wrapped lines plus 8 DIPs (24 DIPs for one line
/// at the default font size).
#[must_use]
pub fn note_height_px(text: &str, dpi: f32, content_w: i32) -> i32 {
    let lines = wrapped_line_count(text, NOTE_TEXT_DIPS, NOTE_TEXT_WEIGHT, content_w, dpi);
    ((8.0 + lines as f32 * text_line_dips(NOTE_TEXT_DIPS)) * dpi).round() as i32
}

/// Text size of a `CheckRow`.
pub const CHECK_TEXT_DIPS: f32 = 12.5;
/// Room left of a `CheckRow`'s text for its drag handle.
pub(crate) const CHECK_HANDLE_DIPS: f32 = 30.0;

/// Width of a `CheckRow`'s text column: the row minus the drag handle on the
/// left and the delete button and tick box on the right.
#[must_use]
pub fn check_row_text_width_px(content_w: i32, dpi: f32) -> i32 {
    let reserved = CHECK_HANDLE_DIPS + CHECK_DELETE_HIT_DIPS + CHECK_BOX_HIT_DIPS;
    (content_w - (reserved * dpi).round() as i32).max(1)
}

/// Height of a `CheckRow`: 38 DIPs for one line, growing with each wrapped line
/// so the whole item stays readable.
#[must_use]
pub fn check_row_height_px(text: &str, dpi: f32, content_w: i32) -> i32 {
    let lines = wrapped_line_count(
        text,
        CHECK_TEXT_DIPS,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        check_row_text_width_px(content_w, dpi),
        dpi,
    );
    let dips = (lines as f32 * text_line_dips(CHECK_TEXT_DIPS) + 18.0).max(38.0);
    (dips * dpi).round() as i32
}

/// Height of an `InfoRow`: the label line, the wrapped value and a gap.
#[must_use]
pub fn info_row_height_px(value: &str, dpi: f32, content_w: i32) -> i32 {
    let lines = wrapped_line_count(
        value,
        INFO_VALUE_TEXT_DIPS,
        INFO_VALUE_TEXT_WEIGHT,
        content_w,
        dpi,
    );
    let dips = text_line_dips(INFO_LABEL_TEXT_DIPS)
        + lines as f32 * text_line_dips(INFO_VALUE_TEXT_DIPS)
        + 6.0;
    (dips * dpi).round() as i32
}

/// Returns `true` when a block spanning `[block_top, block_bottom)` overlaps the
/// visible scroll clip `[clip_top, clip_bottom)`. Offscreen rows are skipped during paint.
#[must_use]
pub fn block_intersects_viewport(
    block_top: i32,
    block_bottom: i32,
    clip_top: i32,
    clip_bottom: i32,
) -> bool {
    block_bottom > clip_top && block_top < clip_bottom
}

/// Computes the layout height and content-space hit targets for `spec`.
pub fn layout_flyout(spec: &FlyoutSpec, width_px: i32, dpi: f32) -> (i32, i32, Vec<HitTarget>) {
    let s = |v: f32| (v * dpi).round() as i32;
    let pad = s(FLYOUT_PAD_DIPS);
    // Equal 16 DIP margins on both sides (the scrollbar overlays the right margin).
    let content_right_pad = pad;
    let has_header = !spec.title.is_empty();
    let header_h = if !has_header {
        0
    } else if spec.subtitle.is_some() {
        s(42.0)
    } else {
        s(24.0)
    };
    let content_top_px = if has_header {
        pad + header_h + s(8.0)
    } else {
        pad
    };

    let mut y = content_top_px;
    let mut targets = Vec::new();
    let content_w = (width_px - pad - content_right_pad).max(s(120.0));

    for block in &spec.blocks {
        match block {
            FlyoutBlock::Hero { caption, large, .. } => {
                let val_h = if *large { s(46.0) } else { s(34.0) };
                y += val_h + if caption.is_some() { s(22.0) } else { s(6.0) };
            }
            FlyoutBlock::HeroHeader { .. } => {
                y += s(52.0);
            }
            FlyoutBlock::CalendarGrid {
                prev_year_id,
                prev_month_id,
                title_id,
                next_month_id,
                next_year_id,
                day_id_base,
                ..
            } => {
                let nav_h = s(30.0);
                let btn_w = s(28.0);
                let gap = s(2.0);
                let left = pad;
                let right = pad + content_w;
                for (id, bl, br) in [
                    (*prev_year_id, left, left + btn_w),
                    (*prev_month_id, left + btn_w + gap, left + btn_w * 2 + gap),
                    (
                        *title_id,
                        left + btn_w * 2 + gap * 2,
                        right - btn_w * 2 - gap * 2,
                    ),
                    (*next_month_id, right - btn_w * 2 - gap, right - btn_w - gap),
                    (*next_year_id, right - btn_w, right),
                ] {
                    targets.push(HitTarget::click(id, rect_i32(bl, y, br, y + nav_h)));
                }
                y += nav_h + s(8.0);
                // Weekday labels row
                y += s(20.0);
                // 6 rows x 7 cols of 32px day cells
                let cell_w = content_w / 7;
                let cell_h = s(32.0);
                for cell in 0..42i32 {
                    let cx = pad + (cell % 7) * cell_w;
                    let cy = y + (cell / 7) * cell_h;
                    targets.push(HitTarget::click(
                        day_id_base + cell as u32,
                        rect_i32(
                            cx + s(2.0),
                            cy + s(2.0),
                            cx + cell_w - s(2.0),
                            cy + cell_h - s(2.0),
                        ),
                    ));
                }
                y += 6 * cell_h + s(6.0);
            }
            FlyoutBlock::AudioSliderSection {
                mute_id,
                device_id,
                slider_id,
                compact,
                ..
            } => {
                if *compact {
                    let mute_sz = s(24.0);
                    let row_top = y + s(29.0);
                    let mute_l = pad + s(8.0);
                    targets.push(HitTarget::click(
                        *mute_id,
                        rect_i32(mute_l, row_top, mute_l + mute_sz, row_top + mute_sz),
                    ));
                    let slider_l = mute_l + mute_sz + s(8.0);
                    let slider_r = pad + content_w - s(10.0);
                    targets.push(HitTarget::slider(
                        *slider_id,
                        rect_i32(slider_l, row_top, slider_r, row_top + mute_sz),
                        false,
                    ));
                    y += audio_slider_section_height_px(true, dpi);
                } else {
                    let card_top = y + s(21.0);
                    if let Some(device_id) = *device_id {
                        targets.push(HitTarget::click(
                            device_id,
                            rect_i32(pad, card_top, pad + content_w, card_top + s(30.0)),
                        ));
                    }
                    let mute_sz = s(26.0);
                    let row_top = card_top + s(32.0);
                    let mute_l = pad + s(8.0);
                    targets.push(HitTarget::click(
                        *mute_id,
                        rect_i32(mute_l, row_top, mute_l + mute_sz, row_top + mute_sz),
                    ));
                    let slider_l = mute_l + mute_sz + s(8.0);
                    let slider_r = pad + content_w - s(10.0);
                    targets.push(HitTarget::slider(
                        *slider_id,
                        rect_i32(slider_l, row_top, slider_r, row_top + mute_sz),
                        false,
                    ));
                    y += audio_slider_section_height_px(false, dpi);
                }
            }
            FlyoutBlock::MetricTiles(tiles) => {
                let rows = tiles.len().div_ceil(2) as i32;
                let tile_h = s(48.0);
                let gap = s(8.0);
                y += rows * tile_h + (rows - 1).max(0) * gap + s(6.0);
            }
            FlyoutBlock::BadgeRow { id, .. } => {
                let h = s(38.0);
                targets.push(HitTarget::click(
                    *id,
                    rect_i32(pad, y, pad + content_w, y + h),
                ));
                y += h + s(4.0);
            }
            FlyoutBlock::CheckRow {
                id,
                check_id,
                delete_id,
                group,
                text,
                ..
            } => {
                let h = check_row_height_px(text, dpi, content_w);
                // The tick box and delete button come first so they win the hit
                // test over the row.
                let right = pad + content_w;
                let box_l = right - s(CHECK_BOX_HIT_DIPS);
                let delete_l = box_l - s(CHECK_DELETE_HIT_DIPS);
                targets.push(HitTarget::click(
                    *check_id,
                    rect_i32(box_l, y, right, y + h),
                ));
                targets.push(HitTarget::click(
                    *delete_id,
                    rect_i32(delete_l, y, box_l, y + h),
                ));
                targets.push(HitTarget::reorderable(
                    *id,
                    *group,
                    rect_i32(pad, y, delete_l, y + h),
                ));
                y += h + s(4.0);
            }
            FlyoutBlock::StatusHeader { action_id, .. } => {
                let h = s(28.0);
                if let Some(id) = *action_id {
                    let bw = s(64.0);
                    targets.push(HitTarget::click(
                        id,
                        rect_i32(pad + content_w - bw, y, pad + content_w, y + h),
                    ));
                }
                y += h + s(6.0);
            }
            FlyoutBlock::ToggleGrid(tiles) => {
                let tile_h = s(52.0);
                let gap = s(8.0);
                let (cols, tw) = toggle_grid_layout(content_w, gap, s(80.0));
                let rows = tiles.len().div_ceil(cols) as i32;
                for (i, (id, _, _, _)) in tiles.iter().enumerate() {
                    let left = pad + (i % cols) as i32 * (tw + gap);
                    let top = y + (i / cols) as i32 * (tile_h + gap);
                    targets.push(HitTarget::click(
                        *id,
                        rect_i32(left, top, left + tw, top + tile_h),
                    ));
                }
                y += rows * tile_h + (rows - 1).max(0) * gap + s(6.0);
            }
            FlyoutBlock::IconToggleGrid(tiles) => {
                let tile_h = s(56.0);
                let gap = s(8.0);
                let (cols, tw) = toggle_grid_layout(content_w, gap, s(80.0));
                let rows = tiles.len().div_ceil(cols) as i32;
                for (i, (id, _, _, _, _)) in tiles.iter().enumerate() {
                    let left = pad + (i % cols) as i32 * (tw + gap);
                    let top = y + (i / cols) as i32 * (tile_h + gap);
                    targets.push(HitTarget::click(
                        *id,
                        rect_i32(left, top, left + tw, top + tile_h),
                    ));
                }
                y += rows * tile_h + (rows - 1).max(0) * gap + s(6.0);
            }
            FlyoutBlock::GlyphStatRow { .. } => y += s(30.0),
            FlyoutBlock::GlyphActionRow { id, subtitle, .. } => {
                let h = if subtitle.is_some() { s(44.0) } else { s(38.0) };
                targets.push(HitTarget::click(
                    *id,
                    rect_i32(pad, y, pad + content_w, y + h),
                ));
                y += h + s(5.0);
            }
            FlyoutBlock::StatRow { .. } => y += s(24.0),
            FlyoutBlock::ProgressBar {
                label, value_text, ..
            } => {
                y += if label.is_empty() && value_text.is_empty() {
                    s(16.0)
                } else {
                    s(34.0)
                };
            }
            FlyoutBlock::ActionRow { id, subtitle, .. } => {
                let h = if subtitle.is_some() { s(42.0) } else { s(34.0) };
                targets.push(HitTarget::click(
                    *id,
                    rect_i32(pad, y, pad + content_w, y + h),
                ));
                y += h + s(4.0);
            }
            FlyoutBlock::AppRow {
                id: menu_id,
                pin_id,
                stop_id,
                close_id,
                ..
            } => {
                let rects = app_row_targets(pad, pad + content_w, y, dpi);
                for (id, rect) in [Some(*menu_id), Some(*pin_id), *stop_id, *close_id]
                    .into_iter()
                    .zip(rects)
                {
                    if let Some(id) = id {
                        targets.push(HitTarget::with_menu(id, *menu_id, rect));
                    }
                }
                y += s(42.0) + s(3.0);
            }
            FlyoutBlock::ButtonBar(buttons) => {
                let h = s(34.0);
                let count = buttons.len().max(1) as i32;
                let gap = s(6.0);
                let bw = ((content_w - gap * (count - 1)) / count).max(s(40.0));
                for (i, (id, _, _)) in buttons.iter().enumerate() {
                    let left = pad + (i as i32) * (bw + gap);
                    targets.push(HitTarget::click(*id, rect_i32(left, y, left + bw, y + h)));
                }
                y += h + s(6.0);
            }
            // ---- C2 blocks ----
            FlyoutBlock::SeekSlider { id, .. } => {
                let track_top = y + s(20.0);
                targets.push(HitTarget::slider(
                    *id,
                    rect_i32(pad, track_top, pad + content_w, track_top + s(18.0)),
                    true,
                ));
                y += s(44.0);
            }
            FlyoutBlock::TextInput { id, .. } => {
                let box_top = y + s(18.0);
                targets.push(HitTarget::text(
                    *id,
                    rect_i32(pad, box_top, pad + content_w, box_top + s(32.0)),
                ));
                y += s(56.0);
            }
            FlyoutBlock::Chart { .. } => y += s(80.0),
            FlyoutBlock::Image { size_dips, .. } => y += s(image_size_dips(*size_dips)) + s(8.0),
            FlyoutBlock::IconBar { buttons } => {
                if !buttons.is_empty() {
                    let cols = buttons.len().min(4) as i32;
                    let gap = s(6.0);
                    let bw = ((content_w - gap * (cols - 1)) / cols).max(s(44.0));
                    let bh = s(48.0);
                    for (i, (id, _, _, _)) in buttons.iter().enumerate() {
                        let left = pad + (i as i32 % cols) * (bw + gap);
                        let top = y + (i as i32 / cols) * (bh + gap);
                        targets.push(HitTarget::click(
                            *id,
                            rect_i32(left, top, left + bw, top + bh),
                        ));
                    }
                    let rows = buttons.len().div_ceil(cols as usize) as i32;
                    y += rows * bh + (rows - 1).max(0) * gap + s(6.0);
                }
            }
            FlyoutBlock::Separator => y += s(14.0),
            FlyoutBlock::Note(text) => y += note_height_px(text, dpi, content_w),
            FlyoutBlock::InfoRow { value, .. } => {
                y += info_row_height_px(value, dpi, content_w);
            }
            FlyoutBlock::BlankRows(rows) => y += s(30.0) * *rows as i32,
        }
    }
    // A trailing button bar sits on the outer padding, so drop its inter-block gap
    // to keep the footer padding equal to the header/side padding.
    if matches!(spec.blocks.last(), Some(FlyoutBlock::ButtonBar(_))) {
        y -= s(6.0);
    }
    (content_top_px, (y - content_top_px).max(s(24.0)), targets)
}

/// Width of the trailing value in a label/value row of `row_w`. The value
/// keeps all of `value_w` (its measured text width) unless that would leave
/// the label less than the smaller of its own width `label_w` and
/// `label_share` of the row; whatever text does not fit is then trimmed.
pub fn row_value_width(row_w: f32, label_w: f32, value_w: f32, label_share: f32) -> f32 {
    let label_floor = label_w.min(row_w * label_share);
    value_w.min((row_w - label_floor).max(0.0))
}

#[cfg(test)]
mod value_width_tests {
    use super::*;

    #[test]
    fn notes_grow_a_line_at_a_time_and_stop_at_six() {
        let width = 300;
        let note_line = text_line_dips(NOTE_TEXT_DIPS);
        assert_eq!(
            note_height_px("Short", 1.0, width),
            (8.0 + note_line) as i32
        );
        let long = "Graphics and temperature readings appear only when Windows reports them.";
        let lines = wrapped_line_count(long, NOTE_TEXT_DIPS, NOTE_TEXT_WEIGHT, width, 1.0);
        assert!(lines >= 2);
        assert_eq!(
            note_height_px(long, 1.0, width),
            (8.0 + lines as f32 * note_line) as i32
        );
        assert_eq!(
            wrapped_line_count(&"word ".repeat(400), 11.5, NOTE_TEXT_WEIGHT, width, 1.0),
            6
        );
        // The same text takes the same lines at any scale.
        assert_eq!(
            lines,
            wrapped_line_count(long, NOTE_TEXT_DIPS, NOTE_TEXT_WEIGHT, width * 2, 2.0)
        );
        // A value that fits on one line gets one line, with no room left over.
        assert_eq!(
            info_row_height_px("ASUS ROG STRIX X670E-A GAMING WIFI", 1.0, 400),
            info_row_height_px("64 GB", 1.0, 400)
        );
        // Each line is at least as tall as DirectWrite's line for that size.
        assert!(text_line_dips(INFO_VALUE_TEXT_DIPS) >= 12.5 * 1.3);
    }

    #[test]
    fn values_keep_their_width_and_take_room_from_the_label() {
        // Both fit: the value keeps its own width.
        assert_eq!(row_value_width(300.0, 60.0, 150.0, 0.3), 150.0);
        // A long value takes room from a long label, down to its share.
        assert_eq!(row_value_width(300.0, 200.0, 250.0, 0.3), 210.0);
        // A short label never gives up its own width.
        assert_eq!(row_value_width(300.0, 30.0, 290.0, 0.3), 270.0);
        // Nothing is left for a value wider than the whole row.
        assert_eq!(row_value_width(10.0, 50.0, 40.0, 1.0), 0.0);
    }
}

#[cfg(test)]
mod height_parity_tests {
    use super::*;

    fn audio_block(id_base: u32, compact: bool) -> FlyoutBlock {
        FlyoutBlock::AudioSliderSection {
            label: "Speakers".to_owned(),
            device_name: "Output".to_owned(),
            value_text: "50%".to_owned(),
            ratio: 0.5,
            muted: false,
            mute_id: id_base,
            device_id: None,
            slider_id: id_base + 1,
            icon: None,
            compact,
        }
    }

    #[test]
    fn audio_slider_height_matches_layout_for_compact_and_full() {
        for dpi in [1.0_f32, 1.25, 1.5, 2.0] {
            let s = |v: f32| (v * dpi).round() as i32;
            for compact in [true, false] {
                let expected = if compact {
                    s(58.0) + s(5.0)
                } else {
                    s(21.0) + s(64.0) + s(6.0)
                };
                assert_eq!(audio_slider_section_height_px(compact, dpi), expected);
                let block = audio_block(10, compact);
                let width_px = (314.0 * dpi).round() as i32;
                let pad = s(FLYOUT_PAD_DIPS);
                let content_w = (width_px - pad - pad).max(s(120.0));
                assert_eq!(
                    block_height_px_for_width(&block, dpi, content_w),
                    expected,
                    "compact={compact} dpi={dpi}"
                );
                let spec = FlyoutSpec {
                    atmosphere: None,
                    title: String::new(),
                    subtitle: None,
                    width_dips: 314.0,
                    blocks: vec![block],
                };
                let (_, content_h, _) = layout_flyout(&spec, width_px, dpi);
                assert_eq!(content_h, expected, "compact={compact} dpi={dpi}");
            }
        }
    }

    #[test]
    fn layout_content_height_equals_block_height_sum_for_every_block_kind() {
        let dpi = 1.5_f32;
        let s = |v: f32| (v * dpi).round() as i32;
        let width_px = (314.0 * dpi).round() as i32;
        let pad = s(FLYOUT_PAD_DIPS);
        let content_w = (width_px - pad - pad).max(s(120.0));
        let blocks = vec![
            FlyoutBlock::Hero {
                value: "00:13.45".to_owned(),
                caption: Some("caption".to_owned()),
                centered: true,
                large: true,
                right_meta: Some("meta".to_owned()),
            },
            FlyoutBlock::HeroHeader {
                glyph: 0xE7F5,
                glyph_color: (10, 10, 10),
                title: "header".to_owned(),
                subtitle: Some("sub".to_owned()),
                right_value: Some("42".to_owned()),
            },
            FlyoutBlock::MetricTiles(vec![
                ("a".to_owned(), "1".to_owned()),
                ("b".to_owned(), "2".to_owned()),
                ("c".to_owned(), "3".to_owned()),
            ]),
            FlyoutBlock::BadgeRow {
                id: 1,
                code: "EN".to_owned(),
                title: "English".to_owned(),
                active: true,
            },
            FlyoutBlock::StatusHeader {
                title: "status".to_owned(),
                status_label: "ok".to_owned(),
                status_color: (1, 2, 3),
                action_id: Some(2),
                action_label: Some("go".to_owned()),
            },
            FlyoutBlock::ToggleGrid(vec![
                (3, "t1".to_owned(), "on".to_owned(), true),
                (4, "t2".to_owned(), "off".to_owned(), false),
                (5, "t3".to_owned(), "off".to_owned(), false),
            ]),
            FlyoutBlock::IconToggleGrid(vec![
                (6, 0xE713, "i1".to_owned(), "on".to_owned(), true),
                (7, 0xE714, "i2".to_owned(), "off".to_owned(), false),
            ]),
            FlyoutBlock::GlyphStatRow {
                glyph: 0xE706,
                glyph_color: (5, 5, 5),
                icon: None,
                label: "label".to_owned(),
                detail: Some("detail".to_owned()),
                value: "value".to_owned(),
            },
            FlyoutBlock::GlyphActionRow {
                id: 8,
                glyph: 0xE8B7,
                glyph_color: (6, 6, 6),
                title: "title".to_owned(),
                subtitle: Some("sub".to_owned()),
                badge: Some("badge".to_owned()),
            },
            FlyoutBlock::StatRow {
                label: "label".to_owned(),
                value: "value".to_owned(),
            },
            FlyoutBlock::ProgressBar {
                label: "progress".to_owned(),
                value_text: "10%".to_owned(),
                ratio: 0.1,
                tone: BarTone::Accent,
            },
            FlyoutBlock::ActionRow {
                id: 9,
                title: "action".to_owned(),
                subtitle: None,
                badge: None,
                icon: None,
                destructive: false,
            },
            FlyoutBlock::AppRow {
                id: 10,
                title: "app".to_owned(),
                icon: None,
                pin_id: 11,
                pinned: false,
                stop_id: Some(12),
                close_id: Some(13),
            },
            // A non-trailing ButtonBar keeps its inter-block gap.
            FlyoutBlock::ButtonBar(vec![(14, "ok".to_owned(), true)]),
            FlyoutBlock::SeekSlider {
                id: 15,
                label: "seek".to_owned(),
                position_secs: 10,
                duration_secs: 60,
                ratio: 0.2,
            },
            FlyoutBlock::TextInput {
                id: 16,
                label: "input".to_owned(),
                value: "42".to_owned(),
                numeric: true,
                min: 0.0,
                max: 10.0,
            },
            FlyoutBlock::Chart {
                label: "chart".to_owned(),
                series: vec![("series".to_owned(), vec![1.0, 2.0])],
                accent: (7, 7, 7),
            },
            FlyoutBlock::Image {
                glyph: 0xE9AA,
                path: None,
                pixels: None,
                size_dips: 48.0,
                centered: false,
            },
            FlyoutBlock::IconBar {
                buttons: vec![
                    (17, "b1".to_owned(), 0xE71D, true),
                    (18, "b2".to_owned(), 0xE71E, false),
                    (19, "b3".to_owned(), 0xE71F, false),
                    (20, "b4".to_owned(), 0xE720, false),
                    (21, "b5".to_owned(), 0xE721, false),
                ],
            },
            FlyoutBlock::Separator,
            FlyoutBlock::Note("note".to_owned()),
            FlyoutBlock::Note("a long note that wraps onto more than one line ".repeat(3)),
            FlyoutBlock::InfoRow {
                label: "Processor".to_owned(),
                value: "AMD Ryzen 9 7950X3D 16-Core Processor with a long name".to_owned(),
            },
            audio_block(30, true),
            audio_block(32, false),
        ];
        let spec = FlyoutSpec {
            atmosphere: None,
            title: "Title".to_owned(),
            subtitle: None,
            width_dips: 314.0,
            blocks,
        };
        let (_, content_h, _) = layout_flyout(&spec, width_px, dpi);
        let summed: i32 = spec
            .blocks
            .iter()
            .map(|block| block_height_px_for_width(block, dpi, content_w))
            .sum();
        assert_eq!(summed, content_h);
    }

    #[test]
    fn audio_rows_keep_hit_targets_aligned_with_cumulative_heights() {
        let dpi = 1.25_f32;
        let s = |v: f32| (v * dpi).round() as i32;
        let width_px = (314.0 * dpi).round() as i32;
        let pad = s(FLYOUT_PAD_DIPS);
        let content_w = (width_px - pad - pad).max(s(120.0));
        let header = FlyoutBlock::StatusHeader {
            title: "Mixer".to_owned(),
            status_label: "ok".to_owned(),
            status_color: (1, 2, 3),
            action_id: None,
            action_label: None,
        };
        let blocks = vec![
            header,
            audio_block(40, true),
            audio_block(42, true),
            audio_block(44, false),
            audio_block(46, true),
            FlyoutBlock::BadgeRow {
                id: 99,
                code: "X".to_owned(),
                title: "last row".to_owned(),
                active: false,
            },
        ];
        let spec = FlyoutSpec {
            atmosphere: None,
            title: String::new(),
            subtitle: None,
            width_dips: 314.0,
            blocks: blocks.clone(),
        };
        let (content_top, content_h, targets) = layout_flyout(&spec, width_px, dpi);
        let heights: Vec<i32> = blocks
            .iter()
            .map(|block| block_height_px_for_width(block, dpi, content_w))
            .collect();
        let summed: i32 = heights.iter().sum();
        assert_eq!(summed, content_h);
        // The trailing BadgeRow hit target must start exactly after the four
        // audio cards: this rect is what `hit_at` matches once the flyout is
        // scrolled to the bottom, so paint and hit-testing stay in lockstep.
        let expected_top = content_top + heights.iter().take(5).sum::<i32>();
        match targets.iter().find(|target| target.id == 99) {
            Some(badge) => assert_eq!(badge.rect.top, expected_top),
            None => panic!("badge hit target missing"),
        }
    }
}
