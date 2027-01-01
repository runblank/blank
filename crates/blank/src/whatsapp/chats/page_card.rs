//! The small card under a link that the business sent: what the page behind it says of itself,
//! as the customer's phone shows it.

use blank_protocol::whatsapp::WebPage;
use blank_theme::ActiveTheme;
use gpui::{AnyElement, App, FontWeight, SharedString, div, prelude::*, px};

use super::{pieces::picture, said::Around};

/// How large its picture is, and how wide the card gets at most.
const PICTURE: f32 = 64.0;
const WIDEST: f32 = 400.0;

/// The most lines its title and its text get.
const TITLE_LINES: usize = 2;
const TEXT_LINES: usize = 3;

/// The card. A click opens the address, as the link does.
pub fn page_card(page: &WebPage, around: &Around, cx: &App) -> AnyElement {
    let soft = cx.theme().colors.soft;
    let shown = page.picture.as_ref().map(|file| (around.picture)(file));
    let text = (!page.text.is_empty()).then(|| {
        let text = div().line_height(px(17.0)).text_color(soft);
        text.text_ellipsis()
            .line_clamp(TEXT_LINES)
            .child(page.text.clone())
    });
    let address = page.address.clone();
    div()
        .id("page-card")
        .flex()
        .gap(px(10.0))
        .max_w(px(WIDEST))
        .mt(px(7.0))
        .mb(px(3.0))
        .p(px(6.0))
        .rounded(px(5.0))
        .bg(cx.theme().colors.bg)
        .cursor_pointer()
        .on_click(move |_, _, cx| cx.open_url(&address))
        .children(shown.map(|source| picture(source, PICTURE, PICTURE, cx).m_0()))
        .child(
            div()
                .min_w_0()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_ellipsis()
                        .line_clamp(TITLE_LINES)
                        .child(page.title.clone()),
                )
                .children(text)
                .child(
                    div()
                        .mt(px(1.0))
                        .text_size(px(12.0))
                        .text_color(soft)
                        .truncate()
                        .child(website(&page.address)),
                ),
        )
        .into_any_element()
}

/// The website in an address, such as `example.com`.
fn website(address: &str) -> SharedString {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    rest[..end].to_string().into()
}
