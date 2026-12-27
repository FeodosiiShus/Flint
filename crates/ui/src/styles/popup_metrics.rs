use gpui::{Pixels, px};

use crate::GLASS_RADIUS_MEDIUM;

const MENU_VERTICAL_PADDING: f32 = 7.;
const MENU_EDGE_PADDING: Pixels = px(5.);

pub const POPOVER_Y_PADDING: Pixels = px(MENU_VERTICAL_PADDING * 2.);
pub const POPOVER_VERTICAL_PADDING: Pixels = px(MENU_VERTICAL_PADDING);
/// With the border of 1 px, the content of a popover starts 12 px from its edges.
pub const POPOVER_CONTENT_PADDING: Pixels = px(11.);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PopupSurfaceMetrics {
    pub corner_radius: Pixels,
    pub border_width: Pixels,
}

pub const POPUP_SURFACE_METRICS: PopupSurfaceMetrics = PopupSurfaceMetrics {
    corner_radius: crate::SurfaceKind::Popup.standard().corner_radius,
    border_width: crate::SurfaceKind::Popup.standard().border_width,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PopupRowStyle {
    #[default]
    List,
    Picker,
    Menu,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PopupRowMetrics {
    pub pill_height: Pixels,
    pub pill_inset_x: Pixels,
    pub pill_inset_y: Pixels,
    pub pill_radius: Pixels,
    pub content_padding_x: Pixels,
}

impl PopupRowMetrics {
    pub const fn for_style(style: PopupRowStyle) -> Self {
        match style {
            PopupRowStyle::List => Self {
                pill_height: crate::LIST_ROW_HEIGHT,
                pill_inset_x: crate::SIDEBAR_INSET,
                pill_inset_y: px(0.),
                pill_radius: crate::SELECTED_ROW_RADIUS,
                content_padding_x: px(8.),
            },
            PopupRowStyle::Picker | PopupRowStyle::Menu => Self {
                pill_height: crate::LIST_ROW_HEIGHT,
                pill_inset_x: px(5.),
                pill_inset_y: px(0.),
                // Concentric with the 12 px popup, like macOS 26's menu selection.
                pill_radius: px(6.),
                content_padding_x: px(8.),
            },
        }
    }

    pub fn row_height(&self) -> Pixels {
        self.pill_height + self.pill_inset_y * 2.
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PopupMenuMetrics {
    pub vertical_padding: Pixels,
    pub icon_column_width: Pixels,
    pub icon_column_gap: Pixels,
    pub separator_height: Pixels,
    pub separator_line_offset: Pixels,
    pub separator_line_thickness: Pixels,
    pub separator_inset: Pixels,
}

pub const POPUP_MENU_METRICS: PopupMenuMetrics = PopupMenuMetrics {
    vertical_padding: MENU_EDGE_PADDING,
    icon_column_width: px(16.),
    icon_column_gap: px(8.),
    separator_height: px(13.),
    separator_line_offset: px(6.),
    separator_line_thickness: px(1.),
    separator_inset: px(13.),
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PopupListMetrics {
    pub vertical_padding: Pixels,
}

pub const POPUP_LIST_METRICS: PopupListMetrics = PopupListMetrics {
    vertical_padding: px(8.),
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TooltipMetrics {
    pub corner_radius: Pixels,
    pub padding_top: Pixels,
    pub padding_x: Pixels,
    pub padding_bottom: Pixels,
    pub max_text_width: Pixels,
}

pub const TOOLTIP_METRICS: TooltipMetrics = TooltipMetrics {
    corner_radius: GLASS_RADIUS_MEDIUM,
    padding_top: px(7.),
    padding_x: px(11.),
    padding_bottom: px(7.),
    max_text_width: px(250.),
};
pub const TOOLTIP_OUTER_PADDING_X: Pixels = px(12.);
