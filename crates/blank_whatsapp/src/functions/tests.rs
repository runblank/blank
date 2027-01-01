//! The example of every function in the library reads into its type, and nothing else does.

use serde_json::{Value, json};

use crate::{Function, Shape};

use super::*;

#[track_caller]
fn reads<F: Function>(example: Value) {
    let read = |value: Value| {
        serde_json::from_value::<F::With>(value).map(|with| serde_json::to_value(&with).unwrap())
    };
    let written = read(example.clone()).unwrap_or_else(|wrong| panic!("{}: {wrong}", F::NAME));
    assert_eq!(read(written.clone()).unwrap(), written, "{}", F::NAME);
    let mut unknown = example;
    unknown["something else"] = json!(1);
    assert!(read(unknown).is_err(), "{} takes anything", F::NAME);
}

#[test]
fn examples_of_the_library() {
    reads::<SendMessage>(
        json!({"to": "Ella Moore", "text": "Hi Ella, the handles arrive on Tuesday. Shall we come on Wednesday?", "add": {"buttons": ["Wednesday is fine", "Another day"]}}),
    );
    reads::<SendTemplate>(
        json!({"to": "Chris Miller", "template": "invoice_due", "values": {"1": "Chris", "2": "1042", "3": "₹18,400", "4": "January 5"}}),
    );
    reads::<SendAgain>(json!({"message": "m_2203"}));
    reads::<MarkMessage>(json!({"message": "m_2231", "do": "react", "emoji": "👍"}));
    reads::<ChangePerson>(json!({"chat": "Owen Shaw", "do": "block"}));
    reads::<FindReadyTemplate>(json!({"words": "payment reminder"}));
    reads::<SaveTemplate>(
        json!({"name": "visit_reminder", "language": "English", "category": "Utility", "text": "Hi {{1}}, we're coming on {{2}} at {{3}} to measure your kitchen. Does that still suit you?", "samples": {"1": "Ella", "2": "January 5", "3": "10:30 am"}, "parts": {"buttons": [{"kind": "reply", "text": "Yes"}, {"kind": "reply", "text": "Another day"}]}}),
    );
    reads::<SubmitTemplate>(json!({"name": "visit_reminder", "language": "English"}));
    reads::<ChangeTemplate>(json!({"name": "visit_reminder", "do": "duplicate"}));
    reads::<DeleteTemplate>(json!({"names": ["holi_offer_2025"]}));
    reads::<CompareTemplates>(
        json!({"first": "new_year_kitchen_offer", "second": "january_kitchens", "days": 30}),
    );
    reads::<SaveTemplateGroup>(
        json!({"name": "New year", "templates": ["new_year_kitchen_offer", "new_year_kitchen_last_days"]}),
    );
    reads::<DeleteTemplateGroup>(json!({"name": "New year"}));
    reads::<SaveCampaign>(
        json!({"name": "New year kitchens", "template": "new_year_kitchen_offer", "from": "Sales", "audience": {"list": "Customers", "filters": {"last_order": {"to": "2026-09-30"}}}, "values": {"1": {"column": "first_name"}, "2": {"text": "15%"}, "3": {"text": "January 31"}}}),
    );
    reads::<StartCampaign>(json!({"campaign": "New year kitchens", "at": "2027-01-02 10:00"}));
    reads::<ChangeCampaign>(json!({"campaign": "New year kitchens", "do": "move to drafts"}));
    reads::<EndCampaign>(json!({"campaign": "Winter reading list"}));
    reads::<SendRest>(json!({"campaign": "New year kitchens"}));
    reads::<SetOffers>(json!({"template": "new_year_kitchen_offer", "highest_price": 0.75}));
    reads::<AskToCall>(
        json!({"to": "Ella Moore", "text": "Hi Ella, can we call you about the wardrobe door?"}),
    );
    reads::<SetCalls>(
        json!({"number": "Service", "special_days": [{"day": "2027-01-14", "hours": []}]}),
    );
    reads::<SetPhoneSystem>(
        json!({"number": "Service", "server": "calls.hillside.example", "port": 5061}),
    );
    reads::<SaveFlow>(
        json!({"name": "Service visit", "answers_go_to": "Jobs", "screens": [{"title": "The problem", "button": "Continue", "parts": [{"kind": "single choice", "ask": "What needs fixing?", "options": ["Tap", "Door or drawer", "Light", "Something else"], "must": true, "column": "Item"}]}, {"title": "Day and place", "button": "Send", "parts": [{"kind": "date picker", "ask": "Which day suits you?", "must": true, "column": "Day"}]}]}),
    );
    reads::<PublishFlow>(json!({"name": "Service visit"}));
    reads::<RemoveFlow>(json!({"name": "Old visit form"}));
    reads::<SaveGroup>(
        json!({"name": "Corner Bakery, counter", "number": "Service", "about": "Dates and photos for the new counter.", "joining": "people you approve"}),
    );
    reads::<SendGroupLink>(json!({"group": "Harbor Cafe, new kitchen", "to": ["Ella Moore"]}));
    reads::<ChangeMembers>(
        json!({"group": "Harbor Cafe, new kitchen", "people": ["Noah Reed"], "do": "approve"}),
    );
    reads::<DeleteGroup>(json!({"group": "Old shop fitting"}));
    reads::<SetCatalog>(
        json!({"list": "Products", "columns": {"name": "name", "price": "price", "picture": "photo", "stock": "in_stock"}, "orders_go_to": "Orders", "show_on": ["Sales"]}),
    );
    reads::<AskForPayment>(
        json!({"to": "Dana Wells", "text": "Thank you for your order. You can pay here.", "order": "1081", "items": [{"name": "Open shelf, walnut, 90 cm", "quantity": 1, "price": 3200}]}),
    );
    reads::<ChangeOrder>(json!({"order": "1081", "state": "Shipped"}));
    reads::<Refund>(json!({"order": "1081", "amount": 400}));
    reads::<AskProductReview>(json!({"product": "HK-121"}));
    reads::<RemovePaymentAccount>(json!({"account": "Shop UPI"}));
    reads::<SetBusinessDetails>(
        json!({"legal_name": "Hillside Kitchens Private Limited", "kind": "Private company"}),
    );
    reads::<SaveLink>(
        json!({"name": "Van", "number": "Sales", "first_message": "Hi, I saw your van and would like to know more."}),
    );
    reads::<SetNewChat>(
        json!({"number": "Service", "questions": ["What does a repair cost?", "When can you come?"]}),
    );
    reads::<SaveAdGreeting>(
        json!({"name": "Wardrobes, January", "number": "Sales", "text": "Hi. Thanks for asking about our wardrobes.", "questions": ["What does it cost?"]}),
    );
    reads::<SaveSignupLink>(
        json!({"name": "Website", "number": "Sales", "sign_up_for": "New kitchens and wardrobes, once a month.", "message": "Thank you for signing up.", "save_in": "Subscribers", "privacy_policy": "https://hillside.example/privacy"}),
    );
    reads::<RemoveLink>(json!({"kind": "link", "name": "Old shop window"}));
    reads::<SaveNumber>(
        json!({"number": "Service", "profile": {"about": "Open Monday to Saturday"}}),
    );
    reads::<SetUsername>(json!({"number": "Service", "username": "hillside.kitchens"}));
    reads::<AskBlueTick>(json!({"number": "Service"}));
    reads::<SetStorage>(json!({"number": "Service", "keep_in": "India"}));
    reads::<AskPerson>(
        json!({"step": "add money", "about": "Shop", "why": "Shop can't send anything until you add money at Meta."}),
    );
}

/// What a field of a function may hold, and whether it is needed.
#[track_caller]
fn field(name: &str, without: &[&str], path: &str) -> (bool, Shape) {
    let mut shape = (function(name).unwrap().takes)(without);
    let mut needed = true;
    for name in path.split('.') {
        let field = shape.fields().iter().find(|field| field.name == name);
        let field = field
            .unwrap_or_else(|| panic!("no {name} of {path}"))
            .clone();
        (needed, shape) = (field.needed, field.shape);
    }
    (needed, shape)
}

#[test]
fn what_a_function_takes_is_read_off_its_type() {
    let form = ["content"];
    assert_eq!(field("send_message", &form, "to"), (true, Shape::Text));
    assert!(!field("send_message", &form, "text").0);
    let options = field("send_message", &form, "add.list.sections.options");
    assert!(options.0 && matches!(options.1, Shape::List(_)));
    assert!(!field("send_message", &form, "add.list").0);
    let (needed, what) = field("mark_message", &[], "do");
    assert!(needed && matches!(what, Shape::OneOf(words) if words.contains(&"react")));
}
