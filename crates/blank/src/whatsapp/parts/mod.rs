//! The parts that many WhatsApp screens share. Each is made once, here.

pub mod amount;
pub mod ask;
pub mod asked;
pub mod card_chips;
pub mod choice_card;
pub mod column;
pub mod day_menu;
pub mod dialog;
pub mod emoji;
pub mod figure_table;
pub mod figure_tile;
pub mod file_field;
pub mod filter;
pub mod filter_chip;
pub mod filter_menu;
pub mod filter_row;
pub mod find_field;
pub mod form_area;
pub mod form_cell;
pub mod form_frame;
pub mod form_text;
pub mod found;
pub mod list_bar;
pub mod menu;
pub mod menu_line;
pub mod mistakes;
pub mod moment_fields;
pub mod month;
pub mod notice;
pub mod page_marks;
pub mod pages;
pub mod phone;
pub mod phone_number;
pub mod popup;
pub mod sample_products;
pub mod share_bar;
pub mod side_panel;
pub mod state_mark;
pub mod steps;
pub mod switch;
pub mod table;
pub mod taps;
pub mod template_chooser;
pub mod tick;
pub mod trouble;
pub mod value_fields;
mod value_input;
pub mod variables;
pub mod when;
pub mod why;

pub use ask::ask;
pub use asked::{
    day_read, day_written, filter_asked, list_asked, query_asked, values_asked, values_offered,
};
pub use card_chips::{CardChips, CardClick};
pub use choice_card::choice_card;
pub use column::{ColumnWidth, TableColumn, TableOrder};
pub use day_menu::{DayChosen, DayMenu};
pub use dialog::{Close, Dialog};
pub use emoji::{EmojiMenu, EmojiPicked};
pub use figure_table::FigureTable;
pub use figure_tile::figure_tile;
pub use file_field::FileField;
pub use filter::{DaySpan, Filter, FilterValue, Picked, SpanChoice};
pub use filter_row::{FilterEvent, FilterRow};
pub use find_field::{FindEvent, FindField, FindKey, find_box};
pub use form_area::FormArea;
pub use form_cell::{FORM_SIDE, FormCell, form_page, form_section};
pub use form_frame::{FieldLook, FormFieldEvent, form_count, form_frame};
pub use form_text::FormText;
pub use found::found;
pub use list_bar::{bar_choices, filter_bar, list_bar, list_count};
pub use menu::{Menu, MenuEvent};
pub use menu_line::{MenuChoice, MenuLine};
pub use mistakes::Mistakes;
pub use moment_fields::moment_written;
pub use notice::{Notice, NoticeSign};
pub use pages::{Pages, PagesEvent};
pub use phone::{
    Pictures, phone, phone_side, phone_side_over, pictures_of, sent_phone, template_phone,
};
pub use phone_number::written_phone;
pub use popup::{popup_frame, popup_under, popup_words, pressed_at};
pub use share_bar::share_bar;
pub use side_panel::{SIDE_PANEL_WIDTH, SidePanel, reason_box};
pub use state_mark::{StateMark, StateTone};
pub use steps::numbered_steps;
pub use switch::{Switch, Switched};
pub use table::{RowTick, Table, TableEvent};
pub use taps::tap_words;
pub use template_chooser::{
    ChooseFor, ChooserEvent, Judge, Reading, SendingTo, TakenTemplate, TemplateChooser,
    TemplateSource, greet, greeted_slots, template_slots, template_with, wrong_values,
};
pub use tick::{Tick, popup_line, tick_box, tick_mark};
pub use trouble::{Help, Trouble, ask_for_review};
pub use value_fields::{ValueEvent, ValueFields, ValueSlot};
pub use value_input::ValueKind;
pub use variables::{next_variable, variable_name};
pub use when::{When, short_date};
pub use why::why_words;
