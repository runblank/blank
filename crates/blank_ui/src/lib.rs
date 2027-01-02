//! Reusable GPUI UI primitives and layout components for `blank`.

pub mod back_link;
pub mod button;
pub mod calendar;
pub mod chip;
pub mod date_picker;
pub mod field;
pub mod fonts;
pub mod icons;
pub mod key_hint;
pub mod logo;
pub mod long_text;
pub mod mark;
pub mod motion;
pub mod number_field;
pub mod pick_list;
pub mod sidebar;
pub mod sizes;
pub mod text;
pub mod text_input;
pub mod tick_box;
pub mod top_bar;
pub mod view_header;
pub mod working_ring;

pub mod badge;

pub mod empty_state;

pub mod level_slider;
pub mod row_menu;
pub mod scrollbar;
pub mod segmented;

pub mod toast;

pub mod bar_chart;
mod charts;
mod day_chart;
pub mod line_chart;
pub mod number_tile;
pub mod progress_bar;
pub mod ring_chart;
pub mod share_chart;
pub mod tooltip;
pub mod whatsapp;

pub use back_link::BackLink;
pub use button::{Button, ButtonVariant};
pub use calendar::{Calendar, CalendarEvent};
pub use chip::{Chip, ChipTone};
pub use date_picker::{DatePicker, DatePickerEvent};
pub use field::{FieldSize, bind_field_keys};
pub use fonts::{UI_FONT, load_fonts, ui_font_features};
pub use key_hint::KeyHint;
pub use logo::Logo;
pub use long_text::{LongTextInput, LongTextInputEvent};
pub use mark::{Mark, MarkKind};
pub use number_field::{NumberField, NumberFieldEvent};
pub use pick_list::{PickChoice, PickList, PickListEvent, PickListSize};
pub use sidebar::{
    Sidebar, SidebarContent, SidebarEvent, SidebarGroup, SidebarNote, SidebarRow,
    bind_sidebar_keys, logo_strip,
};
pub use text::TextStyles;
pub use text_input::{TextInput, TextInputEvent, bind_text_input_keys, field_box};
pub use tick_box::{TickBox, TickBoxEvent, bind_control_keys};
pub use top_bar::{StepState, TopBar, TopBarBounds, TopBarMark, TopBarNotice, TopBarStep};
pub use view_header::{HeaderScope, ViewHeader};
pub use working_ring::{RunningRing, WorkingRing, WorkingRingSize};

pub use badge::{Badge, BadgeTone};

pub use empty_state::EmptyState;

pub use row_menu::{RowMenu, RowMenuEvent, RowMenuItem, bind_row_menu_keys};
pub use scrollbar::Scrollbar;

pub use level_slider::{LevelSlider, LevelSliderEvent};
pub use segmented::{Segmented, SegmentedEvent};

pub use toast::{ShownToast, Toast, ToastEvent, ToastHolder, ToastQueue, ToastTone};

pub use bar_chart::BarChart;
pub use charts::{ChartColor, ChartSeries, ChartTarget, FigureFormat};
pub use day_chart::DayChart;
pub use line_chart::LineChart;
pub use number_tile::{NumberTile, TileTone};
pub use progress_bar::{ProgressBar, ProgressLine};
pub use ring_chart::RingChart;
pub use share_chart::ShareChart;
pub use tooltip::{TOOLTIP_DELAY, Tooltip, TooltipExt};

/// Common UI imports for view crates.
pub mod prelude {
    pub use crate::{
        Badge, BadgeTone, EmptyState, RowMenu, RowMenuEvent, RowMenuItem, ShownToast, Toast,
        ToastEvent, ToastHolder, ToastQueue, ToastTone, Tooltip, TooltipExt, bind_row_menu_keys,
    };
    pub use crate::{
        BarChart, ChartColor, ChartSeries, ChartTarget, FigureFormat, LineChart, NumberTile,
        ProgressBar, RingChart, ShareChart, TileTone,
    };
    pub use crate::{
        Button, ButtonVariant, DatePicker, DatePickerEvent, FieldSize, HeaderScope, KeyHint, Logo,
        LongTextInput, LongTextInputEvent, Mark, MarkKind, NumberField, NumberFieldEvent,
        StepState, TextInput, TextInputEvent, TextStyles, TopBar, TopBarMark, TopBarNotice,
        TopBarStep, UI_FONT, ViewHeader, WorkingRing, WorkingRingSize, bind_field_keys,
        bind_text_input_keys, field_box, load_fonts, ui_font_features,
    };
    pub use crate::{Chip, ChipTone};
    pub use crate::{PickChoice, PickList, PickListEvent, PickListSize};
    pub use crate::{TickBox, TickBoxEvent, bind_control_keys};
    pub use blank_theme::{ActiveTheme, Theme, ThemeMode};
}
