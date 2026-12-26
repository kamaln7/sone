use gpui::{
    AnyElement, Bounds, Div, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use sone_kit::{theme::Theme, vm::Flag};
use sone_ui::{
    legend::{Caps, caps},
    tooltip::Tooltip,
};

use crate::{frame::place, text};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub word: &'static str,
    pub tooltip: Option<SharedString>,
}

const GAP_AFTER_NAME: f32 = 8.;
const GAP_BETWEEN_FLAGS: f32 = 7.;

pub struct Header<'a> {
    pub name: SharedString,
    pub center_x: Option<Pixels>,
    pub others: Option<SharedString>,
    pub size: Pixels,
    pub line_height: Pixels,
    pub status: Option<Status>,
    pub flags: &'a [Flag],
}

impl Header<'_> {
    /// Draws the row, with the name in whatever `wrap` makes of it.
    pub fn draw(
        &self,
        bounds: Bounds<Pixels>,
        theme: &Theme,
        window: &Window,
        wrap: impl FnOnce(Div) -> AnyElement,
    ) -> Div {
        let status = self.status.as_ref().map_or(px(0.), |status| {
            px(GAP_BETWEEN_FLAGS) + text::caps_width(status.word, Caps::Flag, window).ceil()
        });
        let widths: Vec<Pixels> = self
            .flags
            .iter()
            .map(|flag| text::caps_width(flag.into_str(), Caps::Flag, window).ceil())
            .collect();
        let others = self
            .others
            .as_ref()
            .map(|s| SharedString::from(format!(" {s}")));
        let members = others.as_ref().map_or(px(0.), |s| {
            text::prose_width(&[(s, FontWeight::MEDIUM)], self.size, window).ceil()
        });
        let name = if self.center_x.is_some() || !widths.is_empty() {
            text::prose_width(&[(&self.name, FontWeight::SEMIBOLD)], self.size, window)
        } else {
            px(0.)
        };
        let kept = text::flags_that_fit(
            f32::from(bounds.size.width),
            f32::from(name),
            f32::from(members),
            f32::from(status),
            &widths.iter().copied().map(f32::from).collect::<Vec<_>>(),
        );
        let last_gap = if kept > 0 && self.status.is_none() {
            px(GAP_BETWEEN_FLAGS)
        } else {
            px(0.)
        };
        let flags_w = widths[..kept]
            .iter()
            .map(|width| *width + px(GAP_BETWEEN_FLAGS))
            .sum::<Pixels>()
            - last_gap;
        let available = bounds.size.width - px(GAP_AFTER_NAME) - status - flags_w;
        let mut room_w = available - members;
        if self.center_x.is_some() {
            room_w = room_w.max(name.min(px(text::NAME_KEEPS))).min(available);
        }
        let room = text::fit(&self.name, room_w, self.size, FontWeight::SEMIBOLD, window);
        let mut title = self.title(room, others, theme);
        if let Some(center) = self.center_x {
            // Center in the window, stopping short of the back key and status labels.
            let width = name.ceil() + members;
            let inset = (center - bounds.left() - width / 2.)
                .clamp(px(0.), (available - width).max(px(0.)));
            title = title.ml(inset).relative().top(px(0.5));
        }
        let flags = self.flags[..kept]
            .iter()
            .rev()
            .map(|flag| caps(Caps::Flag, flag.into_str(), theme.ink_2).into_any_element());
        place(div(), bounds)
            .flex()
            .items_center()
            .gap(px(GAP_AFTER_NAME))
            .child(div().flex_1().min_w(px(0.)).flex().child(wrap(title)))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(GAP_BETWEEN_FLAGS))
                    .children(flags)
                    .children(
                        self.status
                            .as_ref()
                            .map(|status| status_flag(status, theme)),
                    ),
            )
    }

    fn title(&self, room: SharedString, others: Option<SharedString>, theme: &Theme) -> Div {
        let label = |primary| {
            if primary {
                div().flex_none()
            } else {
                div().min_w(px(0.)).truncate()
            }
        };
        div()
            .flex_1()
            .flex()
            .min_w(px(0.))
            .whitespace_nowrap()
            .text_size(self.size)
            .line_height(self.line_height)
            .child(
                label(self.center_x.is_some())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.ink)
                    .child(room),
            )
            .children(others.map(|others| {
                label(self.center_x.is_none())
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.ink_2)
                    .child(others)
            }))
    }
}

fn status_flag(status: &Status, theme: &Theme) -> AnyElement {
    let flag = caps(Caps::Flag, status.word, theme.ink_2);
    match status.tooltip.clone() {
        Some(text) => div()
            .id("status-flag")
            .child(flag)
            .tooltip(Tooltip::text(text))
            .into_any_element(),
        None => flag.into_any_element(),
    }
}
