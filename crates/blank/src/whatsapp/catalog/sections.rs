//! The window in which products are put into sections, over the window that asks for them.

use blank_ui::{Button, icons, sizes::CONTROL_HEIGHT};
use blank_whatsapp::{
    Product, ProductSection, Refusal,
    rules::message::{LONGEST_OPTION, MOST_PRODUCTS},
};
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, Render,
    ScrollHandle, Subscription, Window, div, prelude::*, px,
};

use super::{
    chosen::{MOST_SECTIONS, chosen_row, section_box, under_sections},
    picker::{Many, ProductPicker, ProductsChosen},
};
use crate::{
    actions::Dismiss,
    whatsapp::{
        Frame,
        chats::Files,
        parts::{Dialog, FormCell, FormText},
        write::rows::more_button,
    },
};

const WIDTH: f32 = 560.0;
const HEIGHT: f32 = 560.0;

/// What a [`SectionsWindow`] tells its owner.
pub enum SectionsEvent {
    /// These sections were chosen. Close the window.
    Done(Vec<ProductSection>),
    /// It was closed without a choice.
    Closed,
}

struct Section {
    title: Entity<FormText>,
    products: Vec<Product>,
    _heard: Subscription,
}

/// The window "Products". Draw it anywhere, it lies over everything.
pub struct SectionsWindow {
    frame: Frame,
    files: Entity<Files>,
    focus: FocusHandle,
    sections: Vec<Section>,
    /// What opens under the section that was clicked last, with the place of the section.
    picker: Option<(usize, Entity<ProductPicker>, Subscription)>,
    scroll: ScrollHandle,
    _drawn: Subscription,
}

impl EventEmitter<SectionsEvent> for SectionsWindow {}

impl Focusable for SectionsWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SectionsWindow {
    /// With these sections, or an empty one. `files` hands out the small pictures.
    pub fn new(
        frame: Frame,
        files: Entity<Files>,
        sections: Vec<ProductSection>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let drawn = cx.observe(&files, |_, _, cx| cx.notify());
        let mut this = Self {
            frame,
            files,
            focus: cx.focus_handle(),
            sections: Vec::new(),
            picker: None,
            scroll: ScrollHandle::new(),
            _drawn: drawn,
        };
        for section in sections {
            this.add(section, window, cx);
        }
        if this.sections.is_empty() {
            this.add(ProductSection::default(), window, cx);
        }
        this
    }

    fn add(&mut self, section: ProductSection, window: &mut Window, cx: &mut Context<Self>) {
        let title = cx.new(|cx| {
            let mut title =
                FormText::with_input(window, cx, |input| input.with_max_length(LONGEST_OPTION));
            title.set_text(&section.title, cx);
            title.count_to(LONGEST_OPTION).in_dialog()
        });
        let heard = cx.subscribe(&title, |_, _, _, cx| cx.notify());
        self.sections.push(Section {
            title,
            products: section.products,
            _heard: heard,
        });
        cx.notify();
    }

    fn remove(&mut self, place: usize, cx: &mut Context<Self>) {
        self.sections.remove(place);
        self.picker = None;
        cx.notify();
    }

    fn count(&self) -> usize {
        self.sections
            .iter()
            .map(|section| section.products.len())
            .sum()
    }

    fn has_title(&self, place: usize, cx: &App) -> bool {
        let title = self.sections[place].title.read(cx);
        !title.text(cx).trim().is_empty()
    }

    /// Every section has products, and a title once there are several.
    fn is_done(&self, cx: &App) -> bool {
        let several = self.sections.len() > 1;
        let mut sections = self.sections.iter().enumerate();
        sections
            .all(|(place, it)| !it.products.is_empty() && (!several || self.has_title(place, cx)))
    }

    /// Opens the products under the button of a section, or closes them.
    fn choose(
        &mut self,
        place: usize,
        click: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.picker.as_ref().is_none_or(|(of, ..)| *of != place) {
            let (frame, files) = (self.frame.clone(), self.files.clone());
            let picker = cx.new(|cx| ProductPicker::new(frame, files, CONTROL_HEIGHT, window, cx));
            let heard = cx.subscribe(&picker, move |this, _, event: &ProductsChosen, cx| {
                this.sections[place].products.clone_from(&event.0);
                cx.notify();
            });
            self.picker = Some((place, picker, heard));
        }
        let chosen = self.sections[place].products.clone();
        let others = self.count() - chosen.len();
        let many = Many {
            least: 1,
            most: Some(MOST_PRODUCTS.saturating_sub(others)),
        };
        if let Some((_, picker, _)) = &self.picker {
            picker.update(cx, |picker, cx| {
                picker.toggle(chosen, Some(many), click, window, cx);
            });
        }
        cx.notify();
    }

    fn done(&mut self, cx: &mut Context<Self>) {
        let sections = self.sections.iter().map(|section| ProductSection {
            title: section.title.read(cx).text(cx).trim().to_string(),
            products: section.products.clone(),
        });
        let sections = sections.collect();
        cx.emit(SectionsEvent::Done(sections));
    }

    fn section(&self, place: usize, cx: &mut Context<Self>) -> AnyElement {
        let section = &self.sections[place];
        let several = self.sections.len() > 1;
        let untitled = several && !section.products.is_empty() && !self.has_title(place, cx);
        section
            .title
            .update(cx, |title, cx| title.set_bad(untitled, cx));
        let why = "Give every section a title when there's more than one.";
        let why = untitled.then(|| Refusal::at("title", why));
        let title = FormCell::new("Section").close().mistakes(&why);
        let cross = several.then(|| {
            Button::new(("remove-section", place), "Remove section")
                .quiet()
                .icon_only(icons::X)
                .on_click(cx.listener(move |this, _, _, cx| this.remove(place, cx)))
        });
        let this = cx.weak_entity();
        let rows = section.products.iter().enumerate();
        let rows = rows.map(|(row, product)| {
            let this = this.clone();
            let remove = move |_: &mut Window, cx: &mut App| {
                let take_out = |this: &mut Self, cx: &mut Context<Self>| {
                    this.sections[place].products.remove(row);
                    cx.notify();
                };
                this.update(cx, take_out).ok();
            };
            chosen_row(&format!("{place}.{row}"), &self.files, product, remove, cx)
        });
        let rows: Vec<_> = rows.collect();
        let full = self.count() >= MOST_PRODUCTS && section.products.is_empty();
        let more = more_button(&format!("products-{place}"), "Add products", full, cx);
        let more = more.when(!full, |this| {
            this.on_click(cx.listener(move |this, click, window, cx| {
                this.choose(place, click, window, cx);
            }))
        });
        let picker = self.picker.as_ref().filter(|(of, ..)| *of == place);
        let picker = picker.map(|(_, picker, _)| picker.clone());
        let more = div().relative().child(more).children(picker);
        let lines = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(rows)
            .child(div().flex().ml(px(-8.0)).child(more));
        let title = title.child(section.title.clone());
        let section = section_box(title, cross, lines, cx);
        section.flex_none().into_any_element()
    }
}

impl Render for SectionsWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.sections.len();
        let sections: Vec<AnyElement> = (0..count).map(|place| self.section(place, cx)).collect();
        let add = Button::new("add-section", "Add section")
            .plain()
            .icon(icons::PLUS)
            .disabled(count >= MOST_SECTIONS)
            .on_click(cx.listener(|this, _, window, cx| {
                this.add(ProductSection::default(), window, cx);
                this.scroll.scroll_to_bottom();
            }));
        let this = cx.weak_entity();
        let close = move |_: &mut Window, cx: &mut App| {
            this.update(cx, |_, cx| cx.emit(SectionsEvent::Closed)).ok();
        };
        let cancel = close.clone();
        let dialog = Dialog::new("Products", &self.focus, close)
            .size(WIDTH, HEIGHT)
            .child(
                div()
                    .id("sections")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap(px(16.0))
                    .py(px(16.0))
                    .px(px(18.0))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(sections)
                    .child(under_sections(add, self.count(), MOST_PRODUCTS, cx).flex_none()),
            )
            .footer(div().flex_1())
            .footer(
                Button::new("sections-cancel", "Cancel")
                    .plain()
                    .on_click(move |_, window, cx| cancel(window, cx)),
            )
            .footer(
                Button::new("sections-done", "Done")
                    .disabled(!self.is_done(cx))
                    .on_click(cx.listener(|this, _, _, cx| this.done(cx))),
            );
        // Escape is for this window alone, not for the one below it.
        div()
            .on_action(cx.listener(|_, _: &Dismiss, _, cx| cx.emit(SectionsEvent::Closed)))
            .child(dialog)
    }
}
