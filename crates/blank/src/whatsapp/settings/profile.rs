//! What customers see of the business.

use blank_protocol::{
    call,
    whatsapp::{ByName, NumberFound},
};
use blank_ui::{PickChoice, PickList, PickListEvent, PickListSize};
use blank_whatsapp::{
    business_categories,
    rules::numbers::{
        LONGEST_ABOUT, LONGEST_ADDRESS, LONGEST_DESCRIPTION, LONGEST_EMAIL, LONGEST_WEBSITE,
    },
};
use gpui::{
    Context, Div, Entity, IntoElement, Render, Subscription, Task, Window, div, prelude::*, px,
};

use crate::whatsapp::{
    Frame, PlaceView,
    parts::{FormArea, FormCell, FormText, Notice, NoticeSign, form_page, form_section},
};

/// The business profile of one number.
pub struct ProfileView {
    frame: Frame,
    number: String,
    /// How the number stands, once the server has said.
    was: Option<NumberFound>,
    form: Option<Form>,
    _reading: Option<Task<()>>,
}

/// The fields, made when the window first draws what the server said.
struct Form {
    name: Entity<FormText>,
    category: Entity<PickList>,
    about: Entity<FormText>,
    description: Entity<FormArea>,
    email: Entity<FormText>,
    address: Entity<FormText>,
    websites: [Entity<FormText>; 2],
    _heard: Vec<Subscription>,
}

impl ProfileView {
    pub fn new(number: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            frame,
            number,
            was: None,
            form: None,
            _reading: None,
        };
        this.read(cx);
        this
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let asked = ByName {
            name: self.number.clone(),
        };
        let store = self.frame.store().map(|store| store.read(cx));
        let asked = store.and_then(|store| store.whatsapp_ask::<call::WhatsAppNumber>(asked, cx));
        let Some(asked) = asked else {
            return;
        };
        self._reading = Some(cx.spawn(async move |this, cx| {
            if let Ok(Some(found)) = asked.await {
                this.update(cx, |this, cx| {
                    this.was = Some(found);
                    cx.notify();
                })
                .ok();
            }
        }));
    }

    /// Makes the fields with what the profile holds now.
    fn make_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(was) = self.was.as_ref().map(|was| was.profile.clone()) else {
            return;
        };
        let mut heard = Vec::new();
        let mut field =
            |text: &str, max: usize, counted, window: &mut Window, cx: &mut Context<Self>| {
                let field = cx.new(|cx| {
                    let mut field = match counted {
                        true => FormText::counted(max, window, cx),
                        false => {
                            FormText::with_input(window, cx, |input| input.with_max_length(max))
                        }
                    };
                    field.set_text(text, cx);
                    field
                });
                heard.push(cx.observe(&field, |_, _, cx| cx.notify()));
                field
            };
        let name = was.name_in_review.as_ref().unwrap_or(&was.name);
        let website = |at: usize| was.websites.get(at).cloned().unwrap_or_default();
        let name = field(name, LONGEST_ADDRESS, false, window, cx);
        let about = field(&was.about, LONGEST_ABOUT, true, window, cx);
        let email = field(&was.email, LONGEST_EMAIL, false, window, cx);
        let address = field(&was.address, LONGEST_ADDRESS, true, window, cx);
        let websites = [0, 1].map(|at| field(&website(at), LONGEST_WEBSITE, false, window, cx));
        let description = cx.new(|cx| {
            let mut area = FormArea::new(128.0, LONGEST_DESCRIPTION, window, cx);
            area.set_text(&was.description, cx);
            area
        });
        heard.push(cx.observe(&description, |_, _, cx| cx.notify()));
        let category = cx.new(|cx| {
            let choices = business_categories().map(|kind| PickChoice::new(kind, kind));
            PickList::new(window, cx)
                .with_size(PickListSize::Tall)
                .with_no_none()
                .with_choices(choices.collect())
                .with_chosen(was.category.clone())
        });
        heard.push(cx.subscribe(&category, |_, _, _: &PickListEvent, cx| cx.notify()));
        self.form = Some(Form {
            name,
            category,
            about,
            description,
            email,
            address,
            websites,
            _heard: heard,
        });
    }
}

impl PlaceView for ProfileView {}

impl ProfileView {
    /// The sections of the form.
    fn sections(&self, form: &Form, cx: &mut Context<Self>) -> [Div; 3] {
        let old = self.was.as_ref().map(|was| was.profile.name.clone());
        let now = form.name.read(cx).text(cx).trim().to_string();
        let in_review = old.filter(|old| *old != now && !now.is_empty()).map(|old| {
            let words = format!("Meta checks a new name first. Until then, customers see {old}.");
            div()
                .mt(px(8.0))
                .child(Notice::new(words).sign(NoticeSign::Clock))
        });
        let website = |at: usize, label| FormCell::new(label).child(form.websites[at].clone());
        [
            form_section(true, cx)
                .child(
                    FormCell::new("Name customers see")
                        .child(form.name.clone())
                        .children(in_review),
                )
                .child(FormCell::new("Category").child(form.category.clone())),
            form_section(false, cx)
                .child(
                    FormCell::new("About")
                        .optional()
                        .columns(4)
                        .child(form.about.clone()),
                )
                .child(
                    FormCell::new("Description")
                        .optional()
                        .columns(4)
                        .child(form.description.clone()),
                ),
            form_section(false, cx)
                .child(FormCell::new("Email").child(form.email.clone()))
                .child(
                    FormCell::new("Address")
                        .optional()
                        .child(form.address.clone()),
                )
                .child(website(0, "Website"))
                .child(website(1, "Second website").optional()),
        ]
    }
}

impl Render for ProfileView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.form.is_none() {
            self.make_form(window, cx);
        }
        let page = div().flex().flex_1().min_h_0();
        let Some(form) = &self.form else {
            return page;
        };
        page.child(form_page().children(self.sections(form, cx)))
    }
}
