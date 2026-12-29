//! The sign-in screen shown in place of the whole window while nobody is signed in.

use std::fmt;
use std::sync::{Arc, OnceLock};

use blank_protocol::SignInFailure;
use blank_theme::{ActiveTheme, ThemeColors, ThemeMode};
use blank_ui::motion::{Appear, OPEN, QUICK, Side};
use blank_ui::{Button, Logo, TextStyles, WorkingRing, WorkingRingSize};
use gpui::{
    AnyElement, BoxShadow, Context, Div, EventEmitter, FontWeight, Image, ImageFormat, IntoElement,
    Render, SharedString, Window, div, img, linear_color_stop, linear_gradient, prelude::*, px,
};

/// Why the last sign-in attempt did not get through, as the sign-in screen says it. It
/// has no `Debug` that prints its words, so that another account's email is never printed
/// by accident.
#[derive(Clone, PartialEq, Eq)]
pub enum SignInProblem {
    /// The sign-in service could not be reached.
    Unreachable,
    /// The service refused the code, the wait was given up, or it took too long.
    DidNotFinish,
    /// The workspace belongs to another account.
    OtherOwner {
        /// That account's email, when known.
        email: Option<String>,
    },
    /// Blank could not open the person's browser.
    Browser,
}

impl fmt::Debug for SignInProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SignInProblem::Unreachable => f.write_str("SignInProblem::Unreachable"),
            SignInProblem::DidNotFinish => f.write_str("SignInProblem::DidNotFinish"),
            SignInProblem::OtherOwner { .. } => f.write_str("SignInProblem::OtherOwner"),
            SignInProblem::Browser => f.write_str("SignInProblem::Browser"),
        }
    }
}

impl SignInProblem {
    /// The problem a failed attempt's standing names.
    pub fn from_failure(failure: &SignInFailure) -> SignInProblem {
        match failure {
            SignInFailure::Unreachable => SignInProblem::Unreachable,
            SignInFailure::Refused => SignInProblem::DidNotFinish,
            SignInFailure::OtherOwner { email } => SignInProblem::OtherOwner {
                email: email.clone(),
            },
        }
    }

    /// The line the sign-in screen shows above its button.
    pub fn line(&self) -> String {
        match self {
            SignInProblem::Unreachable => {
                "Blank could not reach the sign-in service. Check your internet connection and try again."
                    .to_string()
            }
            SignInProblem::DidNotFinish => "Signing in did not finish. Try again.".to_string(),
            SignInProblem::OtherOwner { email: Some(email) } => {
                format!("This workspace belongs to {email}. Sign in with that account.")
            }
            SignInProblem::OtherOwner { email: None } => {
                "This workspace belongs to another account. Sign in with that account."
                    .to_string()
            }
            SignInProblem::Browser => "Blank could not open your browser. Try again.".to_string(),
        }
    }
}

/// What the sign-in view shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInScreen {
    /// Ask the person to sign in, with one line above the button when an attempt failed.
    SignIn {
        /// The problem shown above the button, when one is.
        problem: Option<SignInProblem>,
    },
    /// Wait for the person to finish signing in in their browser.
    Waiting,
}

/// What the sign-in view tells the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignInEvent {
    /// `Sign in` was clicked.
    SignIn,
    /// `Open the browser again` was clicked.
    OpenBrowserAgain,
    /// `Cancel` was clicked.
    Cancel,
}

/// The screen shown before anything else while nobody is signed in.
pub struct SignInView {
    screen: SignInScreen,
    /// Which drawing of the screen is shown, so a change of screen slides once.
    screen_gen: u64,
    /// The side the newest screen slides in from.
    screen_from: Side,
    /// Whether the newest screen should slide in.
    screen_animate: bool,
}

impl EventEmitter<SignInEvent> for SignInView {}

impl Default for SignInView {
    fn default() -> Self {
        Self::new()
    }
}

impl SignInView {
    /// A sign-in view that asks the person to sign in.
    pub fn new() -> Self {
        Self {
            screen: SignInScreen::SignIn { problem: None },
            screen_gen: 0,
            screen_from: Side::Right,
            screen_animate: false,
        }
    }

    /// Shows `screen`.
    pub fn show(&mut self, screen: SignInScreen, cx: &mut Context<Self>) {
        let was_waiting = matches!(self.screen, SignInScreen::Waiting);
        let now_waiting = matches!(screen, SignInScreen::Waiting);
        if was_waiting != now_waiting {
            self.screen_gen = self.screen_gen.wrapping_add(1);
            self.screen_from = if now_waiting { Side::Right } else { Side::Left };
            self.screen_animate = true;
        }
        self.screen = screen;
        cx.notify();
    }

    /// The screen the view holds, as last shown.
    pub fn screen(&self) -> &SignInScreen {
        &self.screen
    }

    /// The screen asking the person to sign in, with a problem's sentence below the
    /// button when an attempt failed.
    fn sign_in(
        &self,
        problem: &Option<SignInProblem>,
        layout: Layout,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = cx.theme().colors;
        let button = Button::new("sign-in", "Sign in")
            .large()
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SignInEvent::SignIn)));
        let after_button: AnyElement = match problem {
            Some(problem) => {
                let line = problem.line();
                Appear::new(
                    SharedString::from(format!("sign-in-problem-{line}")),
                    div()
                        .mt(px(16.0))
                        .max_w(px(520.0))
                        .text_body()
                        .text_color(colors.bad)
                        .child(line),
                )
                .duration(QUICK)
                .into_any_element()
            }
            None => div()
                .mt(px(16.0))
                .text_body()
                .text_color(colors.hint)
                .child("Opens in your browser.")
                .into_any_element(),
        };
        let words = words()
            .child(headline(colors, layout))
            .child(line(
                "Describe your business. Blank builds the rest.",
                colors,
                layout,
            ))
            .child(div().mt(px(layout.button_gap())).child(button))
            .child(after_button);
        self.frame(words, colors, cx.theme().mode, layout)
    }

    /// The screen waiting for the person to finish in their browser.
    fn waiting(&self, layout: Layout, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let open_again = Button::new("sign-in-open-browser", "Open the browser again")
            .large()
            .plain()
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SignInEvent::OpenBrowserAgain)));
        let cancel = Button::new("sign-in-cancel", "Cancel")
            .large()
            .quiet()
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SignInEvent::Cancel)));
        let (line_size, line_height) = layout.line();
        let words = words()
            .child(headline(colors, layout))
            .child(
                div()
                    .mt(px(26.0))
                    .flex()
                    .items_start()
                    .gap(px(12.0))
                    .text_size(px(line_size))
                    .line_height(px(line_height))
                    .text_color(colors.soft)
                    .child(
                        div()
                            .h(px(line_height))
                            .flex()
                            .flex_none()
                            .items_center()
                            .child(WorkingRing::new(WorkingRingSize::Small)),
                    )
                    .child("Waiting for your browser. This window continues by itself."),
            )
            .child(
                div()
                    .mt(px(layout.button_gap()))
                    .flex()
                    .gap(px(12.0))
                    .child(open_again)
                    .child(cancel),
            );
        self.frame(words, colors, cx.theme().mode, layout)
    }

    /// The logo, `words` block, icon and bottom line on the window.
    fn frame(&self, words: Div, colors: ThemeColors, mode: ThemeMode, layout: Layout) -> Div {
        let mut page = div().relative().size_full().child(
            div()
                .absolute()
                .top(px(layout.logo_top()))
                .left(px(layout.left()))
                .child(Logo::new().height(LOGO_HEIGHT)),
        );
        page = if layout.block_under_logo() {
            page.child(
                div()
                    .absolute()
                    .top(px(layout.logo_top() + LOGO_HEIGHT + 24.0))
                    .left(px(layout.left()))
                    .child(words),
            )
        } else {
            page.child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .items_start()
                    .pl(px(layout.left()))
                    .child(
                        div()
                            .flex_none()
                            .mb(px(48.0))
                            .h(px(layout.block_height()))
                            .child(words),
                    ),
            )
        };
        if let Some(icon) = app_icon(colors, mode, layout) {
            page = page.child(icon);
        }
        if layout.show_footer() {
            page = page.child(
                div()
                    .absolute()
                    .left(px(layout.left()))
                    .right(px(28.0))
                    .bottom(px(22.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_body()
                    .text_color(colors.hint)
                    .child(format!("Blank {}", blank_core::APP_VERSION))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(20.0))
                            .child(link(
                                "sign-in-privacy",
                                "Privacy",
                                "https://runblank.com/privacy",
                                colors,
                            ))
                            .child(link(
                                "sign-in-terms",
                                "Terms",
                                "https://runblank.com/terms",
                                colors,
                            )),
                    ),
            );
        }
        page
    }
}

/// A bottom-line link that opens `address` in the person's browser.
fn link(
    id: &'static str,
    label: &'static str,
    address: &'static str,
    colors: ThemeColors,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor_pointer()
        .text_body()
        .text_color(colors.hint)
        .hover(move |style| style.text_color(colors.ink))
        .on_click(move |_, _, cx| cx.open_url(address))
        .child(label)
}

/// The app icon's picture at the size the window gives it, with its shadow behind.
fn app_icon(colors: ThemeColors, mode: ThemeMode, layout: Layout) -> Option<Div> {
    let (tile, right_edge) = layout.icon()?;
    let side = tile / 0.8;
    let margin = (side - tile) / 2.0;
    let right = right_edge - margin;
    let shadows = if mode == ThemeMode::Dark {
        vec![BoxShadow::new(px(0.0), px(50.0), colors.sign_in_shade).blur_radius(px(70.0))]
    } else {
        vec![
            BoxShadow::new(px(0.0), px(44.0), colors.sign_in_shade).blur_radius(px(54.0)),
            BoxShadow::new(px(0.0), px(8.0), colors.sign_in_shade_near).blur_radius(px(14.0)),
        ]
    };
    let picture = div()
        .relative()
        .size(px(side))
        .child(
            div()
                .absolute()
                .top(px(margin))
                .left(px(margin))
                .size(px(tile))
                .rounded(px(tile * 0.225))
                .shadow(shadows),
        )
        .child(img(app_icon_image()).size(px(side)));
    Some(
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .items_end()
            .pr(px(right))
            .child(div().mb(px(16.0)).child(picture)),
    )
}

/// The app icon's 1024 px picture.
fn app_icon_image() -> Arc<Image> {
    static IMAGE: OnceLock<Arc<Image>> = OnceLock::new();
    IMAGE
        .get_or_init(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../assets/brand/icon_512x512@2x.png").to_vec(),
            ))
        })
        .clone()
}

/// The words block at the left edge.
fn words() -> Div {
    div().flex().flex_col().items_start()
}

/// Height of the lockup at the top left.
const LOGO_HEIGHT: f32 = 30.0;

/// The measures the screen takes at the window's size.
#[derive(Clone, Copy)]
struct Layout {
    width: f32,
    height: f32,
}

impl Layout {
    /// The measures at a window `width` and `height`.
    fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }

    /// The left edge everything starts at.
    fn left(&self) -> f32 {
        if self.width >= 1200.0 {
            120.0
        } else if self.width >= 800.0 {
            64.0
        } else {
            32.0
        }
    }

    /// The headline's text size and line height.
    fn headline(&self) -> (f32, f32) {
        if self.width >= 1200.0 {
            (72.0, 75.0)
        } else if self.width >= 800.0 {
            (56.0, 60.0)
        } else {
            (40.0, 44.0)
        }
    }

    /// The line's text size and line height.
    fn line(&self) -> (f32, f32) {
        if self.width >= 800.0 {
            (22.0, 30.0)
        } else {
            (17.0, 24.0)
        }
    }

    /// The gap above the buttons.
    fn button_gap(&self) -> f32 {
        if self.width >= 800.0 { 44.0 } else { 28.0 }
    }

    /// The height of the words block while it asks the person to sign in: the two
    /// headline lines, the line, the button and the small line with the gaps between
    /// them. The block keeps this height in every state, so the headline stays where it
    /// is when the screen changes.
    fn block_height(&self) -> f32 {
        let (_, headline) = self.headline();
        let (_, line) = self.line();
        headline * 2.0 + 26.0 + line + self.button_gap() + 52.0 + 16.0 + 18.0
    }

    /// How far the logo is from the window's top.
    fn logo_top(&self) -> f32 {
        if self.height >= 700.0 { 92.0 } else { 56.0 }
    }

    /// Whether the words block starts under the logo instead of centred.
    fn block_under_logo(&self) -> bool {
        self.height < 560.0
    }

    /// Whether the bottom line shows.
    fn show_footer(&self) -> bool {
        self.height >= 480.0
    }

    /// The icon's tile size and its right edge from the window's right.
    fn icon(&self) -> Option<(f32, f32)> {
        let (tile, right_edge): (f32, f32) = if self.width >= 1200.0 {
            (416.0, 124.0)
        } else if self.width >= 1000.0 {
            (300.0, 80.0)
        } else {
            return None;
        };
        Some((tile.min(self.height / 2.0), right_edge))
    }
}

/// The two-line headline.
fn headline(colors: ThemeColors, layout: Layout) -> Div {
    let (size, line_height) = layout.headline();
    div()
        .flex()
        .flex_col()
        .whitespace_nowrap()
        .text_size(px(size))
        .line_height(px(line_height))
        .font_weight(FontWeight::BOLD)
        .text_color(colors.ink)
        .child("Your whole business.")
        .child("One app.")
}

/// The line under the headline.
fn line(text: &str, colors: ThemeColors, layout: Layout) -> Div {
    let (size, line_height) = layout.line();
    div()
        .mt(px(26.0))
        .text_size(px(size))
        .line_height(px(line_height))
        .text_color(colors.soft)
        .child(text.to_string())
}

impl Render for SignInView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let size = window.viewport_size();
        let layout = Layout::new(f32::from(size.width), f32::from(size.height));
        let ground = linear_gradient(
            180.0,
            linear_color_stop(colors.sign_in_top, 0.0),
            linear_color_stop(colors.sign_in_bottom, 1.0),
        );
        let page = div().relative().size_full().bg(ground);
        let body = match &self.screen {
            SignInScreen::SignIn { problem } => self.sign_in(problem, layout, cx),
            SignInScreen::Waiting => self.waiting(layout, cx),
        };
        page.child(
            Appear::new(("sign-in-body", self.screen_gen), body)
                .from(self.screen_from)
                .distance(20.0)
                .duration(OPEN)
                .skip(!self.screen_animate),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::SignInProblem;

    #[test]
    fn every_problem_has_its_plain_line() {
        let cases = [
            (
                SignInProblem::Unreachable,
                "Blank could not reach the sign-in service. Check your internet connection and try again.",
            ),
            (
                SignInProblem::DidNotFinish,
                "Signing in did not finish. Try again.",
            ),
            (
                SignInProblem::OtherOwner {
                    email: Some("owner@example.com".to_string()),
                },
                "This workspace belongs to owner@example.com. Sign in with that account.",
            ),
            (
                SignInProblem::OtherOwner { email: None },
                "This workspace belongs to another account. Sign in with that account.",
            ),
            (
                SignInProblem::Browser,
                "Blank could not open your browser. Try again.",
            ),
        ];
        for (problem, line) in cases {
            assert_eq!(problem.line(), line);
        }
    }
}
