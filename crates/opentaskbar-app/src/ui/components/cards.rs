use crate::ui::components::*;
use gpui::{Context, Render, Window};

/// iOS grouped inset section header + rounded container card with hairline dividers.
pub fn section_card(theme: &UiTheme, title: impl Into<SharedString>, rows: Vec<AnyElement>) -> Div {
    let mut card = div()
        .w_full()
        .flex()
        .flex_col()
        .rounded(px(PANEL_RADIUS))
        .bg(rgba(theme.surface))
        .border(px(theme.border_width))
        .border_color(rgba(theme.border));

    let count = rows.len();
    for (idx, row) in rows.into_iter().enumerate() {
        card = card.child(row);
        if idx + 1 < count {
            card = card.child(div().h(px(1.0)).mx(px(ROW_INSET)).bg(rgba(theme.separator)));
        }
    }

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(spacing::LG))
        .child(
            div()
                .px(px(spacing::SM))
                .text_size(px(fonts::scaled_size(13.0)))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgba(theme.text_secondary))
                .child(title.into()),
        )
        .child(card)
}

/// Concise two-column setting row with strict `min_w_0` + `shrink_0` anti-overflow protection.
///
/// Thin wrapper for the ~100 rows that are not search targets: no element id, no highlight,
/// no scroll anchor. Searchable rows use [`setting_row_with_id`] instead.
pub fn setting_row(
    theme: &UiTheme,
    icon: Option<&'static str>,
    title: impl Into<SharedString>,
    control: impl IntoElement,
) -> Div {
    setting_row_inner(theme, false, icon, title, None, control)
}

/// Setting row with an inline subtitle description kept inside the same card cell so section
/// hairline dividers never split a control from its explanation.
pub fn setting_row_desc(
    theme: &UiTheme,
    icon: Option<&'static str>,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: impl IntoElement,
) -> Div {
    setting_row_inner(theme, false, icon, title, Some(description.into()), control)
}

/// Searchable variant of [`setting_row`].
///
/// `id` is the stable id shared with the Settings search catalog. When `highlighted` is true
/// the row gets a tinted background plus a left accent bar so the jumped-to control is
/// obvious. `anchor` is a [`ScrollAnchor`] tied to the Settings scroll handle; attaching it
/// lets GPUI scroll to this row even though it is nested several levels inside a section card.
pub fn setting_row_with_id(
    id: impl Into<SharedString>,
    theme: &UiTheme,
    anchor: Option<ScrollAnchor>,
    highlighted: bool,
    icon: Option<&'static str>,
    title: impl Into<SharedString>,
    control: impl IntoElement,
) -> gpui::Stateful<Div> {
    let id: SharedString = id.into();
    // `anchor_scroll` lives on `StatefulInteractiveElement`, so the element id comes first.
    setting_row_inner(theme, highlighted, icon, title, None, control)
        .id(id)
        .anchor_scroll(anchor)
}

/// Searchable setting row with an inline subtitle description.
#[allow(clippy::too_many_arguments)]
pub fn setting_row_with_id_desc(
    id: impl Into<SharedString>,
    theme: &UiTheme,
    anchor: Option<ScrollAnchor>,
    highlighted: bool,
    icon: Option<&'static str>,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: impl IntoElement,
) -> gpui::Stateful<Div> {
    let id: SharedString = id.into();
    setting_row_inner(
        theme,
        highlighted,
        icon,
        title,
        Some(description.into()),
        control,
    )
    .id(id)
    .anchor_scroll(anchor)
}

/// Wraps a dependent control row to visually dim it when its parent toggle is turned off.
pub fn dim_when(disabled: bool, element: impl IntoElement) -> Div {
    let wrap = div().w_full();
    if disabled {
        wrap.opacity(0.46).child(element)
    } else {
        wrap.child(element)
    }
}

/// Dimmed dependent setting with a focusable `?` affordance to its right.
///
/// `reason` must come from the actual controlling state (for example "Turn on
/// Dynamic Island above to change this"), never from a guessed cause. The native
/// tooltip shows on hover; the badge is keyboard focusable with a visible focus ring
/// so keyboard users can discover it and read the tooltip text with assistive tools.
pub fn disabled_hint(
    id: impl Into<gpui::ElementId>,
    theme: &UiTheme,
    disabled: bool,
    reason: impl Into<SharedString>,
    element: impl IntoElement,
) -> Div {
    if !disabled {
        return div().w_full().child(element);
    }
    let reason: SharedString = reason.into();
    let tooltip_text = reason.clone();
    let tooltip_theme = *theme;
    let hover = theme.surface_hover;
    let badge = div()
        .id(id.into())
        .tab_index(0)
        .flex_shrink_0()
        .size(px(18.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(9.0))
        .border_1()
        .border_color(rgba(theme.border))
        .bg(rgba(theme.surface_muted))
        .text_size(px(fonts::scaled_size(11.0)))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgba(theme.text_secondary))
        .cursor_pointer()
        .hover(move |style| style.bg(rgba(hover)))
        .tooltip(move |_, cx| {
            cx.new(|_| DisabledHintTooltip {
                text: tooltip_text.clone(),
                theme: tooltip_theme,
            })
            .into()
        })
        .child("?");
    div()
        .w_full()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(spacing::MD))
        .child(div().flex_1().min_w_0().opacity(0.46).child(element))
        .child(badge)
}

struct DisabledHintTooltip {
    text: SharedString,
    theme: UiTheme,
}

impl Render for DisabledHintTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(280.0))
            .p(px(8.0))
            .rounded(px(6.0))
            .bg(rgba(self.theme.popover_bg))
            .border_1()
            .border_color(rgba(self.theme.border))
            .text_size(px(fonts::scaled_size(11.5)))
            .text_color(rgba(self.theme.text_primary))
            .child(self.text.clone())
    }
}

pub fn setting_row_inner(
    theme: &UiTheme,
    highlighted: bool,
    icon: Option<&'static str>,
    title: impl Into<SharedString>,
    description: Option<SharedString>,
    control: impl IntoElement,
) -> Div {
    let mut left = div()
        .flex_1()
        .min_w(px(150.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .overflow_hidden();

    if let Some(g) = icon {
        left = left.child(
            div()
                .size(px(SETTING_ICON_SLOT))
                .rounded(px(CONTROL_RADIUS))
                .bg(rgba(theme.accent_soft))
                .flex()
                .items_center()
                .justify_center()
                .child(icon_glyph(g, SETTING_ICON_GLYPH, theme.accent)),
        );
    }

    let mut labels = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(spacing::XS))
        .overflow_hidden()
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_size(px(fonts::scaled_size(13.0)))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgba(theme.text_primary))
                .overflow_hidden()
                .child(title.into()),
        );
    if let Some(desc) = description {
        labels = labels.child(
            div()
                .w_full()
                .min_w_0()
                .max_w(px(SETTING_DESCRIPTION_MAX_WIDTH))
                .text_size(px(fonts::scaled_size(11.0)))
                .text_color(rgba(theme.text_secondary))
                .child(desc),
        );
    }
    left = left.child(labels);

    let mut row = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(spacing::XL))
        .px(px(ROW_INSET))
        .py(px(13.0));

    if highlighted {
        row = row.bg(rgba(theme.accent_soft)).child(
            div()
                .w(px(3.0))
                .h(px(18.0))
                .rounded(px(2.0))
                .bg(rgba(theme.accent))
                .flex_shrink_0(),
        );
    }

    row.child(left).child(
        div()
            .flex_shrink_0()
            .min_w_0()
            .max_w_full()
            .flex()
            .items_center()
            .justify_end()
            .child(control),
    )
}

/// Setting row whose control sits in its own full-width sub-row **below** the title and
/// description instead of beside them.
///
/// Action bars (two or more buttons, a masked secret field plus Save/Clear) are wider than the
/// row's second column, and squeezing them into it pushed them over the row title and onto the
/// next row. Stacking gives the control the whole card width, so `.flex_wrap()` inside it
/// breaks onto new lines instead of spilling over its neighbours.
pub fn setting_row_stack(
    theme: &UiTheme,
    icon: Option<&'static str>,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: impl IntoElement,
) -> Div {
    setting_row_stack_inner(theme, icon, title, Some(description.into()), control)
}

pub fn setting_row_stack_inner(
    theme: &UiTheme,
    icon: Option<&'static str>,
    title: impl Into<SharedString>,
    description: Option<SharedString>,
    control: impl IntoElement,
) -> Div {
    let mut header = div().w_full().min_w_0().flex().items_center().gap(px(10.0));

    if let Some(g) = icon {
        header = header.child(
            div()
                .size(px(SETTING_ICON_SLOT))
                .rounded(px(CONTROL_RADIUS))
                .bg(rgba(theme.accent_soft))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(icon_glyph(g, SETTING_ICON_GLYPH, theme.accent)),
        );
    }

    let mut labels = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(spacing::XS))
        .overflow_hidden()
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_size(px(fonts::scaled_size(13.0)))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgba(theme.text_primary))
                .overflow_hidden()
                .child(title.into()),
        );
    if let Some(desc) = description {
        labels = labels.child(
            div()
                .w_full()
                .min_w_0()
                .max_w(px(SETTING_DESCRIPTION_MAX_WIDTH))
                .text_size(px(fonts::scaled_size(11.0)))
                .text_color(rgba(theme.text_secondary))
                .child(desc),
        );
    }
    header = header.child(labels);

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(spacing::LG))
        .px(px(ROW_INSET))
        .py(px(13.0))
        .child(header)
        .child(div().w_full().min_w_0().child(control))
}

/// Compact badge pill.
pub fn badge(theme: &UiTheme, text: impl Into<SharedString>, accent: bool) -> Div {
    let (bg, fg) = if accent {
        (theme.accent_soft, theme.accent)
    } else {
        (theme.surface_muted, theme.text_secondary)
    };
    div()
        .px(px(7.0))
        .py(px(2.0))
        .rounded(px(999.0))
        .bg(rgba(bg))
        .text_size(px(fonts::scaled_size(11.0)))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgba(fg))
        .flex_shrink_0()
        .child(text.into())
}
