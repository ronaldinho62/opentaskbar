//! Pure physical-pixel placement for popups anchored to a dock or screen point.

use crate::settings::DockEdge;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScreenRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl ScreenRect {
    #[must_use]
    pub const fn width(self) -> i32 {
        self.right - self.left
    }

    #[must_use]
    pub const fn height(self) -> i32 {
        self.bottom - self.top
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupSide {
    Above,
    Below,
    Left,
    Right,
}

impl PopupSide {
    /// The side of a dock where an outward-opening popup belongs.
    #[must_use]
    pub const fn outward_from(edge: DockEdge) -> Self {
        match edge {
            DockEdge::Bottom | DockEdge::Unknown => Self::Above,
            DockEdge::Left => Self::Right,
            DockEdge::Right => Self::Left,
        }
    }

    #[must_use]
    const fn opposite(self) -> Self {
        match self {
            Self::Above => Self::Below,
            Self::Below => Self::Above,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

/// Alignment on the axis perpendicular to the popup's opening direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupAlignment {
    Start,
    Center,
    End,
    /// Align the popup's leading edge to a screen coordinate, such as a cursor.
    At(i32),
    /// Align the popup's trailing edge to a screen coordinate, such as a cursor.
    Before(i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacementRequest {
    pub anchor: ScreenRect,
    pub work_area: ScreenRect,
    pub popup_width: i32,
    pub popup_height: i32,
    pub preferred_side: PopupSide,
    pub alignment: PopupAlignment,
    pub gap: i32,
    pub margin: i32,
    pub flip_when_needed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacementResult {
    pub rect: ScreenRect,
    pub side: PopupSide,
    pub exceeds_work_area: bool,
}

fn available_before(anchor_start: i32, work_start: i32, margin: i32, gap: i32) -> i32 {
    anchor_start
        .saturating_sub(work_start)
        .saturating_sub(margin)
        .saturating_sub(gap)
        .max(0)
}

fn available_after(anchor_end: i32, work_end: i32, margin: i32, gap: i32) -> i32 {
    work_end
        .saturating_sub(anchor_end)
        .saturating_sub(margin)
        .saturating_sub(gap)
        .max(0)
}

fn side_room(request: PlacementRequest, side: PopupSide) -> i32 {
    match side {
        PopupSide::Above => available_before(
            request.anchor.top,
            request.work_area.top,
            request.margin,
            request.gap,
        ),
        PopupSide::Below => available_after(
            request.anchor.bottom,
            request.work_area.bottom,
            request.margin,
            request.gap,
        ),
        PopupSide::Left => available_before(
            request.anchor.left,
            request.work_area.left,
            request.margin,
            request.gap,
        ),
        PopupSide::Right => available_after(
            request.anchor.right,
            request.work_area.right,
            request.margin,
            request.gap,
        ),
    }
}

fn side_extent(request: PlacementRequest, side: PopupSide) -> i32 {
    match side {
        PopupSide::Above | PopupSide::Below => request.popup_height,
        PopupSide::Left | PopupSide::Right => request.popup_width,
    }
}

fn choose_side(request: PlacementRequest) -> PopupSide {
    if !request.flip_when_needed {
        return request.preferred_side;
    }
    let preferred = request.preferred_side;
    let opposite = preferred.opposite();
    let preferred_room = side_room(request, preferred);
    let opposite_room = side_room(request, opposite);
    let extent = side_extent(request, preferred);
    if preferred_room >= extent || opposite_room < extent {
        preferred
    } else {
        opposite
    }
}

fn aligned_start(
    anchor_start: i32,
    anchor_end: i32,
    popup_extent: i32,
    alignment: PopupAlignment,
) -> i32 {
    match alignment {
        PopupAlignment::Start => anchor_start,
        PopupAlignment::Center => anchor_start + (anchor_end - anchor_start - popup_extent) / 2,
        PopupAlignment::End => anchor_end - popup_extent,
        PopupAlignment::At(position) => position,
        PopupAlignment::Before(position) => position - popup_extent,
    }
}

fn clamp_axis(value: i32, work_start: i32, work_end: i32, popup_extent: i32, margin: i32) -> i32 {
    let min = work_start.saturating_add(margin);
    let max = work_end
        .saturating_sub(margin)
        .saturating_sub(popup_extent)
        .max(min);
    value.clamp(min, max)
}

/// Places a popup in physical pixels and optionally flips it to the opposite
/// side when that side can contain it. The caller supplies monitor geometry and
/// DPI-scaled spacing, keeping this calculation deterministic and platform-free.
#[must_use]
pub fn place_popup(request: PlacementRequest) -> PlacementResult {
    let side = choose_side(request);
    let gap = request.gap.max(0);
    let margin = request.margin.max(0);
    let width = request.popup_width.max(1);
    let height = request.popup_height.max(1);
    let anchor = request.anchor;
    let work = request.work_area;

    let (raw_x, raw_y) = match side {
        PopupSide::Above => (
            aligned_start(anchor.left, anchor.right, width, request.alignment),
            anchor.top.saturating_sub(gap).saturating_sub(height),
        ),
        PopupSide::Below => (
            aligned_start(anchor.left, anchor.right, width, request.alignment),
            anchor.bottom.saturating_add(gap),
        ),
        PopupSide::Left => (
            anchor.left.saturating_sub(gap).saturating_sub(width),
            aligned_start(anchor.top, anchor.bottom, height, request.alignment),
        ),
        PopupSide::Right => (
            anchor.right.saturating_add(gap),
            aligned_start(anchor.top, anchor.bottom, height, request.alignment),
        ),
    };
    let left = clamp_axis(raw_x, work.left, work.right, width, margin);
    let top = clamp_axis(raw_y, work.top, work.bottom, height, margin);
    let right = left.saturating_add(width);
    let bottom = top.saturating_add(height);
    let inset = margin.saturating_mul(2);
    let exceeds_work_area = width > work.width().saturating_sub(inset).max(0)
        || height > work.height().saturating_sub(inset).max(0);

    PlacementResult {
        rect: ScreenRect {
            left,
            top,
            right,
            bottom,
        },
        side,
        exceeds_work_area,
    }
}
