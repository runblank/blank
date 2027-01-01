//! The kinds of parts that a screen can have.

use blank_whatsapp::FlowPartKind;

/// What a kind is called.
pub fn kind_name(kind: FlowPartKind) -> &'static str {
    match kind {
        FlowPartKind::LargeHeading => "Large heading",
        FlowPartKind::SmallHeading => "Small heading",
        FlowPartKind::Body => "Body",
        FlowPartKind::Caption => "Caption",
        FlowPartKind::Image => "Image",
        FlowPartKind::ShortAnswer => "Short answer",
        FlowPartKind::Paragraph => "Paragraph",
        FlowPartKind::DatePicker => "Date picker",
        FlowPartKind::Calendar => "Calendar",
        FlowPartKind::SingleChoice => "Single choice",
        FlowPartKind::MultipleChoice => "Multiple choice",
        FlowPartKind::Dropdown => "Dropdown",
        FlowPartKind::OptIn => "Opt-in",
        FlowPartKind::Photos => "Photos",
        FlowPartKind::Documents => "Documents",
    }
}

/// Whether somebody answers it with files.
pub fn takes_files(kind: FlowPartKind) -> bool {
    matches!(kind, FlowPartKind::Photos | FlowPartKind::Documents)
}
