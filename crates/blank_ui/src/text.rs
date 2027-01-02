use gpui::{FontWeight, Styled, px};

/// Text style helpers for the v0 type scale.
pub trait TextStyles: Styled + Sized {
    /// First-run titles: 24 px, 30 px line height, semibold.
    fn text_hello(self) -> Self {
        self.text_size(px(24.0))
            .line_height(px(30.0))
            .font_weight(FontWeight::SEMIBOLD)
    }

    /// View and sheet titles: 20 px, 26 px line height, semibold.
    fn text_title(self) -> Self {
        self.text_size(px(20.0))
            .line_height(px(26.0))
            .font_weight(FontWeight::SEMIBOLD)
    }

    /// Names: 13 px, 18 px line height, weight 550, to stand out from the text beside them.
    fn text_name(self) -> Self {
        self.text_size(px(13.0))
            .line_height(px(18.0))
            .font_weight(FontWeight(550.0))
    }

    /// Names, amounts: 13 px, 18 px line height, medium.
    fn text_strong(self) -> Self {
        self.text_size(px(13.0))
            .line_height(px(18.0))
            .font_weight(FontWeight::MEDIUM)
    }

    /// Body text and quoted words: 13 px, 18 px line height, regular.
    fn text_body(self) -> Self {
        self.text_size(px(13.0))
            .line_height(px(18.0))
            .font_weight(FontWeight::NORMAL)
    }

    /// Button labels: 13 px, 18 px line height, medium.
    fn text_button(self) -> Self {
        self.text_size(px(13.0))
            .line_height(px(18.0))
            .font_weight(FontWeight::MEDIUM)
    }

    /// Meta lines, column names, counts: 12 px, 16 px line height, regular.
    fn text_meta(self) -> Self {
        self.text_size(px(12.0))
            .line_height(px(16.0))
            .font_weight(FontWeight::NORMAL)
    }

    /// The plan line of a waiting item: 15 px, 21 px line height, medium.
    fn text_plan(self) -> Self {
        self.text_size(px(15.0))
            .line_height(px(21.0))
            .font_weight(FontWeight::MEDIUM)
    }

    /// A big figure: 21 px, 28 px line height, semibold.
    fn text_figure(self) -> Self {
        self.text_size(px(21.0))
            .line_height(px(28.0))
            .font_weight(FontWeight::SEMIBOLD)
    }
}

impl<T: Styled> TextStyles for T {}
