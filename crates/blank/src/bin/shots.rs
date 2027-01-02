#[cfg(target_os = "macos")]
mod macos {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use anyhow::Result;
    use blank::actions::bind_default_keys;
    use blank::app::{BlankWindow, sidebar::row_key};
    use blank::bar::Bar;
    use blank::file_view::{DownloadFailure, FilePreview, FileState, OpenFailure};
    use blank::first_run::{
        BuildFoot, ChoiceRow, ChooseAction, ChooseState, ConnectState, DESCRIBE_HINT, FirstRunRow,
        FirstRunRowState, FirstRunScreen, FirstRunView, PaneContent, ReadyAnswer,
    };
    use blank::mail_view::MailView;
    use blank::mail_write::{MailDraft, reply_draft};
    use blank::settings::{
        AccountDetails, AiDetails, SettingsPart, SettingsValues, SettingsView, SetupFailure,
        SetupFailureReason, SetupStep,
    };
    use blank::sheet::SheetView;
    use blank::sign_in::{SignInProblem, SignInScreen, SignInView};
    use blank::store::{FirstRunStep, Phase, Store};
    use blank::today::Today;
    use blank::tour::{Spot, TourCard, own_cards};
    use blank::update::{UpdatePhase, UpdateState, UpdateStatus, UpdateSteps};
    use blank::voice_language::LanguageStanding;
    use blank_core::{
        ActionButton, ActionEmail, AiSetup, AiStanding, AiState, AskField, BoardCardRow, BoardPage,
        BoardView, CalendarAdd, CalendarDayPage, CalendarItemRow, CalendarPage,
        CalendarView as ListCalendarView, ColumnKind, DayMove, Fact, FailedSetup, FieldKind,
        FieldSpec, GroupAdd, ItemState, Json, ListColumn, ListEdit, ListPage, ListScope,
        ListSummary, ListViewKind, ListViews, Memory, Place, Proof, ProofLine, ProofTable,
        QuotePiece, SetupFailure as CoreSetupFailure, SetupStep as CoreSetupStep, Sheet,
        SheetField, SheetGroup, SheetRef, SheetRow, SpanColumn, SpanMove, TimelinePage,
        TimelineRow as ListTimelineRow, TimelineView as ListTimelineView, TodayItem, TurnNewest,
        TurnPreview, TurnTab, Workspace, parse_json,
    };
    use blank_editor_wire::FileKind;
    use blank_protocol::{
        AskedWords, MailAttachment, MailFolder, MailKind, MailMessage, MailParty, MailStanding,
        MailThreadLine, Mailbox, Progress, ScheduledAction, ScheduledRow, ScheduledState,
    };
    use blank_theme::{ActiveTheme, Theme, ThemeMode};
    use blank_ui::{
        BackLink, Button, HeaderScope, Logo, Scrollbar, StepState, TextInput, TopBar, TopBarMark,
        TopBarNotice, TopBarStep, UI_FONT, ViewHeader, WorkingRing, WorkingRingSize, field_box,
        icons, sizes::SIDEBAR_WIDTH, ui_font_features,
    };
    use blank_update::{CheckOutcome, CheckedDownload, Install, SelfUpdate, UpdateOffer, Version};
    use gpui::{
        AnyView, AnyWindowHandle, App, AppContext, Context, Entity, Focusable, IntoElement,
        Modifiers, MouseButton, Pixels, Render, ScrollHandle, Size, VisualTestAppContext, Window,
        WindowHandle, div, point, prelude::*, px, size,
    };

    /// The AI the live run's server is told to use: the stand-in that needs no real AI.
    const LIVE_AI: &str = "scripted";

    /// The stand-in AI that starts not installed, for the set-up session that goes through
    /// and for the first-run session.
    const LIVE_FRESH_AI: &str = "scripted_fresh";

    /// The stand-in AI for the set-up session that is stopped: not installed at first, then
    /// its sign-in waits until it is told to stop.
    const LIVE_SIGN_IN_WAITS_AI: &str = "scripted_fresh:sign-in-waits";

    /// The folder the live first-run session builds its workspace in, inside the pictures
    /// folder.
    const FIRST_RUN_WORKSPACE: &str = "first-run-workspace";

    /// The size of the live sessions' window: the sidebar with 1440 × 858 beside it.
    const LIVE_WINDOW: (f32, f32) = (1640.0, 858.0);

    /// Where the button `Set up` sits in Settings in the live window.
    const SET_UP_CLICK: (f32, f32) = (983.0, 116.0);

    /// Where the link `Cancel` sits in Settings in the live window.
    const CANCEL_CLICK: (f32, f32) = (983.0, 128.0);

    /// Where the button `Connect Stand-in` sits in the live window's first-run choice.
    const FIRST_RUN_CONNECT_CLICK: (f32, f32) = (820.0, 558.0);

    /// Where the first offered AI's row sits in the live window's first-run choice.
    const FIRST_RUN_FIRST_ROW_CLICK: (f32, f32) = (820.0, 450.0);

    /// Where the button `Approve workspace` sits in the live window's first run with two
    /// proof rows.
    const FIRST_RUN_APPROVE_CLICK: (f32, f32) = (134.0, 374.0);

    /// Where the `Board` choice of a list's view switch sits in the live window.
    const BOARD_VIEW_CLICK: (f32, f32) = (1245.0, 30.0);

    /// Where the `Calendar` choice of a list's view switch sits in the live window.
    const CALENDAR_VIEW_CLICK: (f32, f32) = (1332.0, 30.0);

    /// Where the `List` choice of a list's view switch sits in the live window.
    const LIST_VIEW_CLICK: (f32, f32) = (1174.0, 30.0);

    /// Where the `Timeline` choice of a list's view switch sits in the live window.
    const TIMELINE_VIEW_CLICK: (f32, f32) = (1335.0, 30.0);

    /// Where the `Months` and `Weeks` choices of a list's timeline sit in the live window.
    const TIMELINE_MONTHS_CLICK: (f32, f32) = (1436.0, 69.0);
    const TIMELINE_WEEKS_CLICK: (f32, f32) = (1369.0, 69.0);

    /// Where the view switch's choices sit when the list also has a timeline, in the live
    /// window.
    const TIMELINE_LIST_CLICK: (f32, f32) = (1080.0, 30.0);
    const TIMELINE_BOARD_CLICK: (f32, f32) = (1152.0, 30.0);
    const TIMELINE_CALENDAR_CLICK: (f32, f32) = (1240.0, 30.0);

    /// The list the first-run stand-in prepares.
    const FIRST_RUN_LIST_NAME: &str = "Orders";

    /// What the first run's stand-in is told to prepare: one new table, one list on it, and a
    /// card named `Your workspace` with two lines.
    const FIRST_RUN_DESCRIBE: &str = r##"stand-in: tool propose_change {"title": "Add a list of orders", "up": "CREATE TABLE org.orders (id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, name text NOT NULL, status text); CREATE VIEW org.order_list AS SELECT o.name AS \"Name\", o.status AS \"Status\", o.id AS order_id FROM org.orders o ORDER BY o.name; COMMENT ON VIEW org.order_list IS '{\"list\": {\"name\": \"Orders\", \"order\": 1}}';", "down": "DROP VIEW org.order_list; DROP TABLE org.orders;", "card": {"name": "Your workspace", "plan": "Add a list of orders with their status.", "lines": [{"name": "Orders", "detail": "Your spreadsheet"}, {"name": "Order status", "detail": "Open or done"}], "tour": [{"today": true, "title": "Approve what waits here", "words": "Changes you ask for wait here, one row each. Nothing happens until you approve a row."}, {"list": "order_list", "title": "Add your orders", "words": "Put each order in with its status. Change the status to done when it ships."}]}}"##;

    /// The four-line reply shown in the bar pictures.
    const REPLY_LINES: &str = concat!(
        "Three invoices are overdue, $8,940 in all.\n",
        "1041 Marlow Bakery, $2,400, due 2 December\n",
        "1038 Kestrel Foods, $4,180, due 28 November\n",
        "1033 Ironwood Storage, $2,360, due 21 November",
    );

    /// The long reply shown in the window pictures.
    const REPLY_LONG: &str = concat!(
        "Crestline Roof has been a customer since March. Here is the year in order.\n\n",
        "In March they asked for a repair after the storm. The job took four days and cost $3,200, and they paid eleven days after the invoice went out.\n\n",
        "In June they signed the yearly inspection plan at $1,450. The first inspection found two loose ridge tiles, which the crew fixed on the same visit at no extra cost.\n\n",
        "In September they asked for a quote to replace the whole north slope. The quote of $18,600 went out on 14 September and they have not answered it. Two reminders were sent, on 1 October and on 3 November.\n\n",
        "In November invoice 1039 for the second inspection, $725, went out. It was due on 5 December and is still unpaid.\n\n",
        "In all they have paid $4,650 this year and owe $725. The open quote is the largest thing waiting, and nobody has called them about it since the last reminder.",
    );

    struct Scene {
        name: &'static str,
        size: (f32, f32),
        build: fn(&mut Window, &mut App) -> AnyView,
        hover: Option<(f32, f32)>,
    }

    /// A scene that is pictured after keys are pressed in it.
    struct KeyScene {
        name: &'static str,
        size: (f32, f32),
        build: fn(&mut Window, &mut App) -> AnyView,
        /// The keys, one after another, as `simulate_keystrokes` reads them.
        keys: &'static str,
    }

    /// A scene that is pictured while the pointer drags from one point to another.
    struct DragScene {
        name: &'static str,
        size: (f32, f32),
        build: fn(&mut Window, &mut App) -> AnyView,
        from: (f32, f32),
        to: (f32, f32),
    }

    struct SceneView(AnyView);

    impl Render for SceneView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            self.0.clone()
        }
    }

    fn sample_workspace() -> Workspace {
        Workspace {
            pages: Vec::new(),
            lists: vec![
                ListSummary {
                    id: "leads".to_string(),
                    name: "Leads".to_string(),
                    count: Some(84),
                    aside: None,
                    scopes: Vec::new(),
                    tiles: Vec::new(),
                    views: Vec::new(),
                    group: None,
                    order: None,
                },
                ListSummary {
                    id: "jobs".to_string(),
                    name: "Jobs".to_string(),
                    count: Some(41),
                    aside: None,
                    scopes: Vec::new(),
                    tiles: Vec::new(),
                    views: Vec::new(),
                    group: None,
                    order: None,
                },
                ListSummary {
                    id: "invoices".to_string(),
                    name: "Invoices".to_string(),
                    count: Some(63),
                    aside: None,
                    scopes: Vec::new(),
                    tiles: Vec::new(),
                    views: Vec::new(),
                    group: None,
                    order: None,
                },
            ],
            day: None,
        }
    }

    fn sample_today() -> Vec<TodayItem> {
        vec![
            TodayItem {
                id: 1,
                state: ItemState::Waiting,
                name: "Crestline Roof".to_string(),
                about: None,
                meta: "Quote signed, 9:12 am".to_string(),
                plan: "Start the job on Jan 1 with Sarah. Send invoice 1052.".to_string(),
                done: Some("Job starts Jan 1 with Sarah. Invoice 1052 sent.".to_string()),
                amount: Some("$6,500".to_string()),
                count: None,
                approved: None,
                refused: None,
                proof: Some(Proof {
                    source: "Email from Tom at Crestline Roof, today at 9:12 am".to_string(),
                    quote: vec![
                        QuotePiece {
                            text: "“Looks good, signed. Let’s ".to_string(),
                            marked: false,
                        },
                        QuotePiece {
                            text: "start Jan 1".to_string(),
                            marked: true,
                        },
                        QuotePiece {
                            text: ". Make sure ".to_string(),
                            marked: false,
                        },
                        QuotePiece {
                            text: "gutters are included".to_string(),
                            marked: true,
                        },
                        QuotePiece {
                            text: " and ".to_string(),
                            marked: false,
                        },
                        QuotePiece {
                            text: "avoid Fridays".to_string(),
                            marked: true,
                        },
                        QuotePiece {
                            text: ".”".to_string(),
                            marked: false,
                        },
                    ],
                    facts: vec![
                        Fact {
                            label: "Starts".to_string(),
                            value: "Jan 1".to_string(),
                        },
                        Fact {
                            label: "Owner".to_string(),
                            value: "Sarah".to_string(),
                        },
                        Fact {
                            label: "Promised".to_string(),
                            value: "Gutters included".to_string(),
                        },
                        Fact {
                            label: "Promised".to_string(),
                            value: "No Friday visits".to_string(),
                        },
                        Fact {
                            label: "Invoice".to_string(),
                            value: "1052 for $6,500".to_string(),
                        },
                    ],
                    lines: Vec::new(),
                    more: None,
                    table: None,
                }),
                step: None,
                for_good: false,
                at: None,
                again: false,
                tour: Vec::new(),
                email: None,
                lines: Vec::new(),
            },
            TodayItem {
                id: 2,
                state: ItemState::Waiting,
                name: "Harbor Plumbing".to_string(),
                about: None,
                meta: "Deposit received, 8:44 am".to_string(),
                plan: "Mark the $2,000 deposit as paid. Open the Q1 pipe inspection for Dev."
                    .to_string(),
                done: Some(
                    "$2,000 deposit marked paid. Q1 pipe inspection opened for Dev.".to_string(),
                ),
                amount: Some("$2,000".to_string()),
                count: None,
                approved: None,
                refused: None,
                proof: Some(Proof {
                    source: "Note you typed, today at 8:44 am".to_string(),
                    quote: vec![
                        QuotePiece {
                            text: "“Harbor ".to_string(),
                            marked: false,
                        },
                        QuotePiece {
                            text: "wired half today, $2,000".to_string(),
                            marked: true,
                        },
                        QuotePiece {
                            text: ". Get them on ".to_string(),
                            marked: false,
                        },
                        QuotePiece {
                            text: "Dev’s schedule".to_string(),
                            marked: true,
                        },
                        QuotePiece {
                            text: ".”".to_string(),
                            marked: false,
                        },
                    ],
                    facts: vec![
                        Fact {
                            label: "Paid".to_string(),
                            value: "$2,000 of $4,000".to_string(),
                        },
                        Fact {
                            label: "Job".to_string(),
                            value: "Q1 pipe inspection".to_string(),
                        },
                        Fact {
                            label: "Owner".to_string(),
                            value: "Dev".to_string(),
                        },
                    ],
                    lines: Vec::new(),
                    more: None,
                    table: None,
                }),
                step: None,
                for_good: false,
                at: None,
                again: false,
                tour: Vec::new(),
                email: None,
                lines: Vec::new(),
            },
            TodayItem {
                id: 3,
                state: ItemState::Held,
                name: "Northstar Co.".to_string(),
                about: None,
                meta: "Reminder held until Dec 20".to_string(),
                plan: "Mike said their accounts payable run clears on Dec 19.".to_string(),
                done: None,
                amount: Some("$8,400".to_string()),
                count: None,
                approved: None,
                refused: None,
                proof: Some(Proof {
                    source: "Call note, Dec 12".to_string(),
                    quote: vec![
                        QuotePiece {
                            text: "“Our AP run clears Dec 19. Please ".to_string(),
                            marked: false,
                        },
                        QuotePiece {
                            text: "don’t resend the invoice before then".to_string(),
                            marked: true,
                        },
                        QuotePiece {
                            text: ".”".to_string(),
                            marked: false,
                        },
                    ],
                    facts: Vec::new(),
                    lines: Vec::new(),
                    more: None,
                    table: None,
                }),
                step: None,
                for_good: false,
                at: None,
                again: false,
                tour: Vec::new(),
                email: None,
                lines: Vec::new(),
            },
            TodayItem {
                id: 4,
                state: ItemState::Waiting,
                name: "14 routine invoices".to_string(),
                about: None,
                meta: "0 anomalies".to_string(),
                plan: "Each one matches a finished job. Open to check any of them.".to_string(),
                done: Some("All 14 sent.".to_string()),
                amount: Some("$28,400".to_string()),
                count: Some(14),
                approved: None,
                refused: None,
                proof: Some(Proof {
                    source: String::new(),
                    quote: Vec::new(),
                    facts: Vec::new(),
                    lines: vec![
                        ProofLine {
                            name: "Alder & Finch Dental".to_string(),
                            detail: "Gutter repair, finished Dec 16".to_string(),
                            amount: "$1,450".to_string(),
                        },
                        ProofLine {
                            name: "Marlow Bakery".to_string(),
                            detail: "Roof inspection, finished Dec 16".to_string(),
                            amount: "$380".to_string(),
                        },
                        ProofLine {
                            name: "Ironwood Storage".to_string(),
                            detail: "Flashing replacement, finished Dec 15".to_string(),
                            amount: "$3,900".to_string(),
                        },
                        ProofLine {
                            name: "Kestrel Foods".to_string(),
                            detail: "Leak repair, finished Dec 15".to_string(),
                            amount: "$1,120".to_string(),
                        },
                        ProofLine {
                            name: "Redwood Solar".to_string(),
                            detail: "Panel mount survey, finished Dec 12".to_string(),
                            amount: "$2,600".to_string(),
                        },
                        ProofLine {
                            name: "Summit HVAC".to_string(),
                            detail: "Curb flashing, finished Dec 12".to_string(),
                            amount: "$2,250".to_string(),
                        },
                    ],
                    more: Some(
                        "8 more, each billed at the agreed rate for a finished job.".to_string(),
                    ),
                    table: None,
                }),
                step: None,
                for_good: false,
                at: None,
                again: false,
                tour: Vec::new(),
                email: None,
                lines: Vec::new(),
            },
            TodayItem {
                id: 5,
                state: ItemState::Waiting,
                name: "New rule".to_string(),
                about: None,
                meta: "You described it at 8:30 am".to_string(),
                plan: "Take a 40% deposit on commercial jobs over $15,000. Tested on a sample job: $18,000 total, $7,200 deposit.".to_string(),
                done: Some("Commercial jobs over $15,000 now take a 40% deposit.".to_string()),
                amount: None,
                count: None,
                approved: None,
                refused: None,
                proof: Some(Proof {
                    source: "You typed, today at 8:30 am".to_string(),
                    quote: vec![
                        QuotePiece {
                            text: "“For ".to_string(),
                            marked: false,
                        },
                        QuotePiece {
                            text: "commercial jobs over 15k".to_string(),
                            marked: true,
                        },
                        QuotePiece {
                            text: ", take a ".to_string(),
                            marked: false,
                        },
                        QuotePiece {
                            text: "40% deposit".to_string(),
                            marked: true,
                        },
                        QuotePiece {
                            text: " before we start.”".to_string(),
                            marked: false,
                        },
                    ],
                    facts: vec![
                        Fact {
                            label: "Applies to".to_string(),
                            value: "Commercial jobs".to_string(),
                        },
                        Fact {
                            label: "Over".to_string(),
                            value: "$15,000".to_string(),
                        },
                        Fact {
                            label: "Deposit".to_string(),
                            value: "40%".to_string(),
                        },
                    ],
                    lines: Vec::new(),
                    more: None,
                    table: None,
                }),
                step: None,
                for_good: false,
                at: None,
                again: false,
                tour: Vec::new(),
                email: None,
                lines: Vec::new(),
            },
            TodayItem {
                id: 6,
                state: ItemState::Approved,
                name: "Bayside Freight".to_string(),
                about: None,
                meta: "Invoice paid, 8:01 am".to_string(),
                plan: "Mark invoice 1038 as paid.".to_string(),
                done: Some("Invoice 1038 marked paid.".to_string()),
                amount: Some("$6,100".to_string()),
                count: None,
                approved: Some("8:05 am".to_string()),
                refused: None,
                proof: None,
                step: None,
                for_good: false,
                at: None,
                again: false,
                tour: Vec::new(),
                email: None,
                lines: Vec::new(),
            },
        ]
    }

    /// The mail screen alone in the room the window gives it.
    struct MailScene {
        view: Entity<MailView>,
    }

    impl Render for MailScene {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;
            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .child(self.view.clone())
        }
    }

    /// The mailbox the mail pictures show.
    fn sample_mailbox(standing: MailStanding) -> Mailbox {
        Mailbox::Connected {
            kind: MailKind::Gmail,
            address: "owner@marlowbakery.test".to_string(),
            unread: 1,
            standing,
        }
    }

    /// The threads the mail pictures show.
    fn sample_mail_lines(now: i64) -> Vec<MailThreadLine> {
        let rows = [
            (
                1,
                "Sam Carter",
                "sam@harborplumbing.test",
                "Roof job",
                "Can we move it to Friday? The rest looks good.",
                1_800,
                false,
            ),
            (
                2,
                "Alex Reed",
                "alex@redwoodsolar.test",
                "Leaking window",
                "Hi, we have a leak above a window. Could you take a look this week?",
                4_500,
                true,
            ),
            (
                3,
                "Dana Wells",
                "dana@marlowbakery.test",
                "Kitchen ceiling",
                "Thank you, the ceiling looks great.",
                26 * 3600,
                false,
            ),
            (
                4,
                "Miller Supplies",
                "orders@ironwoodstorage.test",
                "Order 88",
                "Your tiles will arrive on January 5.",
                5 * 86_400,
                false,
            ),
            (
                5,
                "Harbor Cafe",
                "hello@harborcafe.test",
                "Gutter repair",
                "Sounds good. Any day next week works.",
                9 * 86_400,
                false,
            ),
            (
                6,
                "Oak Street School",
                "office@oakstreetschool.test",
                "Gym roof",
                "We will confirm the date after the board meets.",
                12 * 86_400,
                false,
            ),
            (
                7,
                "City News",
                "news@citynews.test",
                "This week in the city",
                "Road works, markets and what is on this week in the city.",
                14 * 86_400,
                false,
            ),
        ];
        rows.into_iter()
            .map(
                |(id, name, address, subject, preview, ago, unread)| MailThreadLine {
                    id,
                    people: vec![
                        MailParty {
                            name: Some(name.to_string()),
                            address: address.to_string(),
                        },
                        MailParty {
                            name: None,
                            address: "owner@marlowbakery.test".to_string(),
                        },
                    ],
                    subject: subject.to_string(),
                    preview: preview.to_string(),
                    time: now - ago,
                    unread,
                    count: 1,
                    attachments: false,
                },
            )
            .collect()
    }

    /// A mail screen showing `lines` in `folder`.
    fn mail_scene(
        cx: &mut App,
        mailbox: Mailbox,
        folder: MailFolder,
        lines: Vec<MailThreadLine>,
        total: u64,
        selected: Option<i64>,
    ) -> AnyView {
        let view = cx.new(MailView::new);
        view.update(cx, |view, cx| {
            view.show_for_scene(mailbox, folder, lines, total, selected, cx);
        });
        cx.new(|_| MailScene { view }).into()
    }

    fn mail_now() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs() as i64)
            .unwrap_or(0)
    }

    fn mail_inbox(_window: &mut Window, cx: &mut App) -> AnyView {
        let lines = sample_mail_lines(mail_now());
        mail_scene(
            cx,
            sample_mailbox(MailStanding::Connected),
            MailFolder::Inbox,
            lines,
            7,
            Some(1),
        )
    }

    /// An open email whose subject, sender, address and file name are all longer than their
    /// room.
    fn mail_long(_window: &mut Window, cx: &mut App) -> AnyView {
        let link = format!(
            "https://billing.example.com/manage?token={}",
            "a1b2c3d4".repeat(24)
        );
        let from = MailParty {
            name: Some("Harbor Plumbing and Heating Supplies Customer Billing Team".to_string()),
            address: "no-reply-billing-notifications@harborplumbing.test".to_string(),
        };
        let own = MailParty {
            name: None,
            address: "owner@marlowbakery.test".to_string(),
        };
        let found = blank_protocol::MailThreadFound {
            id: 1,
            subject: "Your payment for the yearly plan was processed and your receipt is ready to download from your account".to_string(),
            people: vec![from.clone(), own.clone()],
            messages: vec![blank_protocol::MailMessage {
                id: 1,
                folder: MailFolder::Inbox,
                from,
                to: vec![own],
                cc: Vec::new(),
                bcc: Vec::new(),
                subject: "Your payment".to_string(),
                text: format!("Your payment for the yearly plan has been processed. Click here to manage your plan, change the card we charge or download every receipt from the last twelve months.\n\n{link}\n\nThank you."),
                time: mail_now() - 900,
                read: true,
                attachments: vec![blank_protocol::MailAttachment {
                    id: 1,
                    name: format!("{}.pdf", "Receipt for the yearly plan ".repeat(6).trim()),
                    mime_type: "application/pdf".to_string(),
                    size: 84 * 1024,
                }],
            }],
        };
        let view = cx.new(MailView::new);
        view.update(cx, |view, cx| {
            view.show_for_scene(
                sample_mailbox(MailStanding::Connected),
                MailFolder::Inbox,
                sample_mail_lines(mail_now()),
                7,
                Some(1),
                cx,
            );
            view.preview_thread(found, cx);
        });
        cx.new(|_| MailScene { view }).into()
    }

    fn mail_getting(_window: &mut Window, cx: &mut App) -> AnyView {
        let lines = sample_mail_lines(mail_now());
        mail_scene(
            cx,
            sample_mailbox(MailStanding::Fetching {
                fetched: 1_240,
                total: Some(8_300),
            }),
            MailFolder::Inbox,
            lines,
            8_300,
            None,
        )
    }

    fn leads_columns() -> Vec<ListColumn> {
        vec![
            ListColumn {
                name: "Customer".to_string(),
                label: "Customer".to_string(),
                kind: ColumnKind::Text,
                sheet: None,
                ..Default::default()
            },
            ListColumn {
                name: "Stage".to_string(),
                label: "Stage".to_string(),
                kind: ColumnKind::Text,
                sheet: None,
                ..Default::default()
            },
            ListColumn {
                name: "Next step".to_string(),
                label: "Next step".to_string(),
                kind: ColumnKind::Text,
                sheet: None,
                ..Default::default()
            },
            ListColumn {
                name: "Last contact".to_string(),
                label: "Last contact".to_string(),
                kind: ColumnKind::Date,
                sheet: None,
                ..Default::default()
            },
            ListColumn {
                name: "Signed".to_string(),
                label: "Signed".to_string(),
                kind: ColumnKind::Flag,
                sheet: None,
                ..Default::default()
            },
            ListColumn {
                name: "Value".to_string(),
                label: "Value".to_string(),
                kind: ColumnKind::Number,
                sheet: None,
                ..Default::default()
            },
        ]
    }

    fn sample_leads() -> ListPage {
        let cell = |value: &str| Some(value.to_string());
        ListPage {
            columns: leads_columns(),
            keys: Vec::new(),
            edit: None,
            row_keys: Vec::new(),
            matching: None,
            rows: vec![
                vec![
                    cell("Crestline Roof"),
                    cell("Signed"),
                    cell("Start job on Jan 1"),
                    cell("Dec 18"),
                    cell("true"),
                    cell("$6,500"),
                ],
                vec![
                    cell("Redwood Solar"),
                    cell("Signed"),
                    cell("Two-crew install, 50% deposit"),
                    cell("Dec 17"),
                    cell("true"),
                    cell("$18,200"),
                ],
                vec![
                    cell("Vanguard Cold Storage"),
                    cell("Signed"),
                    cell("Retrofit, invoice on net 15"),
                    cell("Dec 17"),
                    cell("true"),
                    cell("$9,400"),
                ],
                vec![
                    cell("Summit HVAC"),
                    cell("Quote sent"),
                    cell("Opened quote twice, quiet 4 days"),
                    cell("Dec 14"),
                    cell("false"),
                    cell("$14,500"),
                ],
                vec![
                    cell("Ironwood Storage"),
                    cell("Quote sent"),
                    cell("Quote expires Dec 31"),
                    cell("Dec 11"),
                    cell("false"),
                    cell("$22,750"),
                ],
                vec![
                    cell("Kestrel Foods"),
                    cell("Quote sent"),
                    cell("No reply in 15 days"),
                    cell("Dec 3"),
                    cell("false"),
                    cell("$7,800"),
                ],
                vec![
                    cell("Bayside Freight"),
                    cell("Talking"),
                    cell("Asked for a smaller scope"),
                    cell("Dec 16"),
                    cell("false"),
                    cell("$11,200"),
                ],
                vec![
                    cell("Alder & Finch Dental"),
                    cell("New"),
                    cell("Site visit booked for Dec 22"),
                    cell("Dec 15"),
                    cell("false"),
                    cell("$3,900"),
                ],
                vec![
                    cell("Marlow Bakery"),
                    cell("New"),
                    cell("Call back after 3 pm"),
                    cell("Dec 18"),
                    cell("false"),
                    None,
                ],
                vec![
                    cell("Harbor Plumbing"),
                    cell("Deposit paid"),
                    cell("Job opens when approved"),
                    cell("Dec 18"),
                    cell("true"),
                    cell("$4,000"),
                ],
            ],
            look: Default::default(),
            views: Default::default(),
            whatsapp: None,
        }
    }

    /// The sheet shown beside the leads list in its picture.
    fn sample_beside_sheet() -> Sheet {
        let field = |label: &str, value: &str| SheetField {
            label: label.to_string(),
            value: value.to_string(),
            opens: None,
            edit: None,
            missing: false,
        };
        let mut sheet = sample_sheet();
        sheet.title = "Crestline Roof".to_string();
        sheet.sub = "Customer".to_string();
        sheet.row = Some(blank_core::RowRef {
            table: "customers".to_string(),
            key: stored(r#"{"id": 1}"#),
        });
        sheet.fields = vec![
            field("Contact", "Tom Becker"),
            field("Phone", "(512) 555-0142"),
            field("Address", "48 Alder Street"),
            field("Looked after by", "Sarah"),
        ];
        sheet
    }

    /// The record with an arranged layout: two blocks of fields and two groups side by
    /// side, with history and memory under everything.
    fn sample_layout_sheet() -> Sheet {
        let mut sheet = sample_sheet();
        sheet.title = "Northstar Co.".to_string();
        sheet.sub = "Customer, on a monthly retainer since January".to_string();
        sheet.row = Some(blank_core::RowRef {
            table: "customers".to_string(),
            key: stored(r#"{"id": 3}"#),
        });
        sheet.actions = vec![
            bill_action("Send a reminder", "send_reminder", Vec::new()),
            bill_action("Add a note", "add_note", Vec::new()),
        ];
        for field in &mut sheet.fields {
            if field.label == "Pays on" {
                field.value = "The 19th".to_string();
            }
        }
        if let Some(invoice) = sheet.groups.get_mut(1)
            && let Some(row) = invoice.rows.first_mut()
        {
            row.detail = "14 days overdue".to_string();
        }
        let arranged = Sheet::from_json(
            r#"{
                "title": "Arrange",
                "layout": [
                    [
                        {"part": "fields", "name": "Contact details", "width": 260,
                         "rows": [["Contact"], ["Phone"], ["Owner"]]},
                        {"part": "fields", "name": "Billing", "width": 255,
                         "rows": [["Payment terms"], ["Pays on"], ["Open balance"]]},
                        {"part": "group", "name": "Jobs", "width": 410},
                        {"part": "group", "name": "Invoices", "width": 410}
                    ],
                    [{"part": "history"}],
                    [{"part": "memory"}]
                ]
            }"#,
        )
        .expect("the sample layout reads");
        sheet.layout = arranged.layout;
        sheet
    }

    fn sample_sheet() -> Sheet {
        let field = |label: &str, value: &str| SheetField {
            label: label.to_string(),
            value: value.to_string(),
            opens: None,
            edit: None,
            missing: false,
        };
        let row = |name: &str, detail: &str, amount: &str, kind: &str, key: &str| SheetRow {
            name: name.to_string(),
            detail: detail.to_string(),
            amount: amount.to_string(),
            opens: Some(SheetRef {
                kind: kind.to_string(),
                key: key.to_string(),
            }),
        };
        Sheet {
            title: "Northstar Co.".to_string(),
            sub: "Customer, on a monthly retainer since January".to_string(),
            row: None,
            fields: vec![
                field("Contact", "Mike Alvarez"),
                field("Owner", "Sarah"),
                field("Phone", "(512) 555-0142"),
                field("Payment terms", "Net 15"),
                field("Pays on", "The 19th of each month"),
                field("Open balance", "$8,400"),
            ],
            groups: vec![
                SheetGroup {
                    name: "Jobs".to_string(),
                    add: None,
                    rows: vec![
                        row(
                            "December retainer",
                            "3 of 4 milestones done",
                            "Due Dec 22",
                            "job",
                            "17",
                        ),
                        row("Warehouse routing", "Starts Jan 6", "", "job", "21"),
                    ],
                },
                SheetGroup {
                    name: "Invoices".to_string(),
                    add: None,
                    rows: vec![
                        row(
                            "1041",
                            "14 days overdue, reminder held until Dec 20",
                            "$8,400",
                            "invoice",
                            "41",
                        ),
                        row("1036", "Paid Nov 19", "$8,400", "invoice", "36"),
                    ],
                },
            ],
            blocks: Vec::new(),
            actions: Vec::new(),
            emails: Vec::new(),
            whatsapp: Vec::new(),
            layout: None,
            memory: vec![
                Memory {
                    day: "Dec 12".to_string(),
                    source: "Call note".to_string(),
                    quote: vec![
                        QuotePiece {
                            text: "“Our AP run clears Dec 19. Please ".to_string(),
                            marked: false,
                        },
                        QuotePiece {
                            text: "don’t resend the invoice before then".to_string(),
                            marked: true,
                        },
                        QuotePiece {
                            text: ".”".to_string(),
                            marked: false,
                        },
                    ],
                },
                Memory {
                    day: "Dec 8".to_string(),
                    source: "Update from Sarah".to_string(),
                    quote: vec![QuotePiece {
                        text: "“Milestone 3 delivered and approved by their ops team.”".to_string(),
                        marked: false,
                    }],
                },
            ],
        }
    }

    fn sample_job_sheet() -> Sheet {
        let field = |label: &str, value: &str, opens: Option<SheetRef>| SheetField {
            label: label.to_string(),
            value: value.to_string(),
            opens,
            edit: None,
            missing: false,
        };
        Sheet {
            title: "December retainer".to_string(),
            sub: "Job, due Dec 22".to_string(),
            row: None,
            fields: vec![
                field(
                    "Customer",
                    "Northstar Co.",
                    Some(SheetRef {
                        kind: "customer".to_string(),
                        key: "3".to_string(),
                    }),
                ),
                field("Owner", "Sarah", None),
                field("Starts", "Dec 1", None),
                field("Price", "$8,400", None),
                field("Promised", "Monthly report, two site visits", None),
            ],
            groups: vec![SheetGroup {
                name: "Invoices".to_string(),
                add: None,
                rows: vec![SheetRow {
                    name: "1041".to_string(),
                    detail: "14 days overdue".to_string(),
                    amount: "$8,400".to_string(),
                    opens: Some(SheetRef {
                        kind: "invoice".to_string(),
                        key: "41".to_string(),
                    }),
                }],
            }],
            blocks: Vec::new(),
            actions: Vec::new(),
            emails: Vec::new(),
            whatsapp: Vec::new(),
            layout: None,
            memory: vec![Memory {
                day: "Dec 8".to_string(),
                source: "Update from Sarah".to_string(),
                quote: vec![QuotePiece {
                    text: "“Milestone 3 delivered and approved by their ops team.”".to_string(),
                    marked: false,
                }],
            }],
        }
    }

    fn sample_jobs() -> ListPage {
        let cell = |value: &str| Some(value.to_string());
        let key = |job: &str, customer: &str| {
            vec![
                Some(job.to_string()),
                Some(customer.to_string()),
                None,
                None,
                None,
            ]
        };
        ListPage {
            edit: None,
            row_keys: Vec::new(),
            matching: None,
            columns: vec![
                ListColumn {
                    name: "Job".to_string(),
                    label: "Job".to_string(),
                    kind: ColumnKind::Text,
                    sheet: Some("job".to_string()),
                    ..Default::default()
                },
                ListColumn {
                    name: "Customer".to_string(),
                    label: "Customer".to_string(),
                    kind: ColumnKind::Text,
                    sheet: Some("customer".to_string()),
                    ..Default::default()
                },
                ListColumn {
                    name: "Owner".to_string(),
                    label: "Owner".to_string(),
                    kind: ColumnKind::Text,
                    sheet: None,
                    ..Default::default()
                },
                ListColumn {
                    name: "Starts".to_string(),
                    label: "Starts".to_string(),
                    kind: ColumnKind::Date,
                    sheet: None,
                    ..Default::default()
                },
                ListColumn {
                    name: "Price".to_string(),
                    label: "Price".to_string(),
                    kind: ColumnKind::Number,
                    sheet: None,
                    ..Default::default()
                },
            ],
            keys: vec![
                key("1", "1"),
                key("2", "2"),
                key("3", "3"),
                key("4", "4"),
                key("5", "5"),
                key("6", "6"),
            ],
            rows: vec![
                vec![
                    cell("Roof inspection"),
                    cell("Marlow Bakery"),
                    cell("Sarah"),
                    cell("Dec 14"),
                    cell("$380"),
                ],
                vec![
                    cell("Gutter repair"),
                    cell("Alder & Finch Dental"),
                    cell("Dev"),
                    cell("Dec 14"),
                    cell("$1,450"),
                ],
                vec![
                    cell("Leak repair"),
                    cell("Kestrel Foods"),
                    cell("Sarah"),
                    cell("Dec 13"),
                    cell("$1,120"),
                ],
                vec![
                    cell("Flashing replacement"),
                    cell("Ironwood Storage"),
                    cell("Dev"),
                    cell("Dec 13"),
                    cell("$3,900"),
                ],
                vec![
                    cell("Curb flashing"),
                    cell("Summit HVAC"),
                    cell("Sarah"),
                    cell("Dec 10"),
                    cell("$2,250"),
                ],
                vec![
                    cell("December retainer"),
                    cell("Northstar Co."),
                    cell("Sarah"),
                    cell("Nov 19"),
                    cell("$8,400"),
                ],
            ],
            look: Default::default(),
            views: Default::default(),
            whatsapp: None,
        }
    }

    fn blank_window(window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx))
            .into()
    }

    fn tour_cards() -> Vec<TourCard> {
        let mut cards = vec![
            TourCard::new(
                Spot::Row(row_key(&Place::Today)),
                "Approve what waits here",
                "A new job, its invoice and each payment wait here as rows. Nothing happens until you approve a row.",
            ),
            TourCard::new(
                Spot::Row(row_key(&Place::List("leads".to_string()))),
                "Add each new lead",
                "Put every enquiry in as a lead. When its quote is signed, the job and its invoice wait on Today for your approval.",
            ),
            TourCard::new(
                Spot::Row(row_key(&Place::List("jobs".to_string()))),
                "Follow each job",
                "A job shows its start date and who is on it. Mark it done and its invoice is ready to send.",
            ),
            TourCard::new(
                Spot::Row(row_key(&Place::List("invoices".to_string()))),
                "See what is owed",
                "Each invoice shows what is still open. A payment that arrives waits on Today for your approval.",
            ),
        ];
        cards.extend(own_cards(true));
        cards
    }

    fn blank_window_tour(at: usize, window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.set_tour_preview(tour_cards(), at, window, cx);
        });
        view.into()
    }

    fn blank_window_tour_today(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_tour(0, window, cx)
    }

    fn blank_window_tour_tab(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_tour(2, window, cx)
    }

    fn blank_window_tour_email(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_tour(4, window, cx)
    }

    fn blank_window_tour_files(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_tour(6, window, cx)
    }

    fn blank_window_tour_last(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_tour(7, window, cx)
    }

    /// A window whose mailbox is open on the connect screen, for pictures.
    fn blank_window_mail_connect(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.set_mail_preview(blank_protocol::Mailbox::None, cx);
            view.open_mail(cx);
        });
        view.into()
    }

    /// A window showing the file view in `preview`.
    fn file_window(preview: FilePreview, window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| view.set_file_preview(preview, cx));
        view.into()
    }

    fn file_downloading(window: &mut Window, cx: &mut App) -> AnyView {
        file_window(
            FilePreview {
                file_name: "budget.xlsx",
                kind: FileKind::Sheet,
                state: FileState::Downloading {
                    done: 12 * 1_048_576,
                    of: 40 * 1_048_576,
                },
                ai_working: false,
            },
            window,
            cx,
        )
    }

    fn file_download_failed(window: &mut Window, cx: &mut App) -> AnyView {
        file_window(
            FilePreview {
                file_name: "budget.xlsx",
                kind: FileKind::Sheet,
                state: FileState::DownloadFailed(DownloadFailure::Connection),
                ai_working: false,
            },
            window,
            cx,
        )
    }

    fn file_starting(window: &mut Window, cx: &mut App) -> AnyView {
        file_window(
            FilePreview {
                file_name: "budget.xlsx",
                kind: FileKind::Sheet,
                state: FileState::Starting,
                ai_working: false,
            },
            window,
            cx,
        )
    }

    fn file_could_not_open(window: &mut Window, cx: &mut App) -> AnyView {
        file_window(
            FilePreview {
                file_name: "budget.xlsx",
                kind: FileKind::Sheet,
                state: FileState::CouldNotOpen(OpenFailure::Failed),
                ai_working: false,
            },
            window,
            cx,
        )
    }

    fn file_stopped(window: &mut Window, cx: &mut App) -> AnyView {
        file_window(
            FilePreview {
                file_name: "budget.xlsx",
                kind: FileKind::Sheet,
                state: FileState::Stopped,
                ai_working: false,
            },
            window,
            cx,
        )
    }

    fn file_ai_working(window: &mut Window, cx: &mut App) -> AnyView {
        file_window(
            FilePreview {
                file_name: "budget.xlsx",
                kind: FileKind::Sheet,
                state: FileState::Open,
                ai_working: true,
            },
            window,
            cx,
        )
    }

    fn file_reading_only(window: &mut Window, cx: &mut App) -> AnyView {
        file_window(
            FilePreview {
                file_name: "letter.doc",
                kind: FileKind::Word,
                state: FileState::Open,
                ai_working: false,
            },
            window,
            cx,
        )
    }

    fn blank_window_keys(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.focus_handle(cx).focus(window, cx);
        view.into()
    }

    /// A standing the picture tool gives to a window without a store.
    fn standing(
        name: &str,
        state: AiState,
        version: Option<&str>,
        sign_in: Option<&str>,
        setup_page: Option<&str>,
    ) -> AiStanding {
        AiStanding {
            adapter: "claude".to_string(),
            name: name.to_string(),
            state,
            version: version.map(str::to_string),
            sign_in: sign_in.map(str::to_string),
            setup_page: setup_page.map(str::to_string),
        }
    }

    /// Claude Code, installed and signed in.
    fn claude_ready() -> AiStanding {
        standing("Claude Code", AiState::Ready, Some("2.1.348"), None, None)
    }

    /// Claude Code, installed but with nobody signed in.
    fn claude_not_signed_in() -> AiStanding {
        standing(
            "Claude Code",
            AiState::NotSignedIn,
            Some("2.1.348"),
            Some("claude auth login"),
            None,
        )
    }

    /// Claude Code, not installed, with its setup page.
    fn claude_not_installed() -> AiStanding {
        standing(
            "Claude Code",
            AiState::NotInstalled,
            None,
            None,
            Some("https://code.claude.com/docs/en/setup"),
        )
    }

    /// Codex, the second AI offered in the Settings pictures, with how it stands.
    fn codex_standing(state: AiState, version: Option<&str>) -> AiStanding {
        AiStanding {
            adapter: "codex".to_string(),
            name: "Codex".to_string(),
            state,
            version: version.map(str::to_string),
            sign_in: Some("codex login".to_string()),
            setup_page: Some("https://developers.openai.com/codex/cli/".to_string()),
        }
    }

    /// A window without a store, holding `standing`.
    fn blank_window_standing(
        standing: AiStanding,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<BlankWindow> {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| view.set_standing(standing, cx));
        view
    }

    /// Opens Settings on `view` and tells it `standing` is the only AI offered, so a
    /// window picture of Settings shows the AI's logo.
    fn open_window_settings(view: &Entity<BlankWindow>, standing: &AiStanding, cx: &mut App) {
        view.update(cx, |view, cx| {
            view.open_settings(cx);
            let settings = view.settings().cloned();
            if let Some(settings) = settings {
                let adapter = standing.adapter.clone();
                settings.update(cx, |settings, cx| {
                    settings.show_offered(vec![standing.clone()], &adapter, None, cx);
                    settings.open_on(SettingsPart::Ai, cx);
                });
            }
        });
    }

    /// A window without a store, holding `standing` with the keyboard on it.
    fn blank_window_standing_keys(
        standing: AiStanding,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        let view = blank_window_standing(standing.clone(), window, cx);
        open_window_settings(&view, &standing, cx);
        view.focus_handle(cx).focus(window, cx);
        view.into()
    }

    fn blank_window_notice(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_standing(claude_not_signed_in(), window, cx).into()
    }

    /// The window as a person who may not ask the AI sees it: the leads list, no AI notice
    /// and no bar.
    fn blank_window_no_ai(window: &mut Window, cx: &mut App) -> AnyView {
        let view = blank_window_standing(claude_not_signed_in(), window, cx);
        view.update(cx, |view, cx| {
            view.set_ai_allowed(false, cx);
            view.go_to(Place::List("leads".to_string()), cx);
            view.list()
                .clone()
                .update(cx, |list, cx| list.show(sample_leads(), cx));
        });
        view.into()
    }

    fn blank_window_settings_keys(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_standing_keys(claude_ready(), window, cx)
    }

    fn blank_window_settings_not_signed_in_keys(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_standing_keys(claude_not_signed_in(), window, cx)
    }

    fn blank_window_settings_not_installed_keys(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_standing_keys(claude_not_installed(), window, cx)
    }

    /// A window without a store, holding `standing` and `setup` with the keyboard on it.
    fn blank_window_setup_keys(
        standing: AiStanding,
        setup: AiSetup,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        let view = blank_window_standing(standing.clone(), window, cx);
        view.update(cx, |view, cx| view.set_setup(setup, cx));
        open_window_settings(&view, &standing, cx);
        view.focus_handle(cx).focus(window, cx);
        view.into()
    }

    /// A set-up where Blank can install the AI and start its sign-in, with nothing under way
    /// and nothing failed.
    fn setup_available() -> AiSetup {
        AiSetup {
            can_install: true,
            can_sign_in: true,
            step: None,
            failed: None,
            page: None,
        }
    }

    fn blank_window_settings_set_up_keys(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_setup_keys(claude_not_installed(), setup_available(), window, cx)
    }

    fn blank_window_settings_installing_keys(window: &mut Window, cx: &mut App) -> AnyView {
        let setup = AiSetup {
            step: Some(CoreSetupStep::Installing),
            ..setup_available()
        };
        blank_window_setup_keys(claude_not_installed(), setup, window, cx)
    }

    fn blank_window_settings_sign_in_keys(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_setup_keys(claude_not_signed_in(), setup_available(), window, cx)
    }

    fn blank_window_settings_signing_in_keys(window: &mut Window, cx: &mut App) -> AnyView {
        let setup = AiSetup {
            step: Some(CoreSetupStep::SigningIn),
            ..setup_available()
        };
        blank_window_setup_keys(claude_not_signed_in(), setup, window, cx)
    }

    fn blank_window_settings_sign_in_failed_keys(window: &mut Window, cx: &mut App) -> AnyView {
        let setup = AiSetup {
            failed: Some(FailedSetup {
                step: CoreSetupStep::SigningIn,
                why: CoreSetupFailure::TookTooLong,
            }),
            ..setup_available()
        };
        blank_window_setup_keys(claude_not_signed_in(), setup, window, cx)
    }

    /// Opens Settings on Claude Code waiting to sign in at a page on another computer,
    /// with the code box in `code_box` and `code` typed in it when given.
    fn blank_window_settings_ai_page(
        code_box: blank::settings::CodeBox,
        code: Option<&str>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        let standing = claude_not_signed_in();
        let setup = AiSetup {
            step: Some(CoreSetupStep::SigningIn),
            page: Some(blank_core::SignInPage {
                open: "https://claude.ai/oauth/authorize?code=true&state=preview".to_string(),
                back: Some(54545),
                typed: Some(
                    "https://claude.ai/oauth/authorize?code=true&state=preview-code".to_string(),
                ),
            }),
            ..setup_available()
        };
        let view = blank_window_standing(standing.clone(), window, cx);
        view.update(cx, |view, cx| view.set_setup(setup, cx));
        open_window_settings(&view, &standing, cx);
        if let Some(settings) = view.read(cx).settings().cloned() {
            settings.update(cx, |settings, cx| settings.show_code_box(code_box, cx));
            if let Some(code) = code {
                settings.update(cx, |settings, cx| {
                    settings.set_code_text(code, window, cx);
                });
            }
        }
        view.focus_handle(cx).focus(window, cx);
        view.into()
    }

    fn blank_window_settings_ai_code_keys(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_settings_ai_page(
            blank::settings::CodeBox {
                needed: true,
                ..Default::default()
            },
            None,
            window,
            cx,
        )
    }

    fn blank_window_settings_ai_code_typed_keys(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_settings_ai_page(
            blank::settings::CodeBox {
                needed: true,
                ..Default::default()
            },
            Some("482913"),
            window,
            cx,
        )
    }

    fn blank_window_settings_ai_code_blocked_keys(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_settings_ai_page(
            blank::settings::CodeBox {
                port_taken: true,
                ..Default::default()
            },
            None,
            window,
            cx,
        )
    }

    fn blank_window_settings_over_sheet_keys(window: &mut Window, cx: &mut App) -> AnyView {
        let standing = claude_ready();
        let view = blank_window_standing(standing.clone(), window, cx);
        view.update(cx, |view, cx| {
            view.open_sheet(
                SheetRef {
                    kind: "customer".to_string(),
                    key: "3".to_string(),
                },
                cx,
            );
            if let Some(sheet) = view.sheet().cloned() {
                sheet.update(cx, |sheet, cx| sheet.show(sample_sheet(), cx));
            }
        });
        open_window_settings(&view, &standing, cx);
        view.focus_handle(cx).focus(window, cx);
        view.into()
    }

    fn blank_window_settings_not_connected_keys(window: &mut Window, cx: &mut App) -> AnyView {
        let store = cx.new(|_| Store::failed("the folder cannot be written to"));
        let view = cx.new(|cx| BlankWindow::with_store(store, window, cx));
        view.focus_handle(cx).focus(window, cx);
        view.into()
    }

    fn blank_window_day(window: &mut Window, cx: &mut App) -> AnyView {
        let mut workspace = sample_workspace();
        workspace.day = Some("Friday, December 18, 2026".to_string());
        cx.new(|cx| BlankWindow::new(workspace, sample_today(), window, cx))
            .into()
    }

    fn blank_window_name(window: &mut Window, cx: &mut App) -> AnyView {
        let mut items = sample_today();
        items[0].about = Some(SheetRef {
            kind: "customer".to_string(),
            key: "1".to_string(),
        });
        cx.new(|cx| BlankWindow::new(sample_workspace(), items, window, cx))
            .into()
    }

    fn blank_window_list(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("leads".to_string()), cx);
            view.list()
                .clone()
                .update(cx, |list, cx| list.show(sample_leads(), cx));
        });
        view.into()
    }

    fn blank_window_list_keys(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("leads".to_string()), cx);
            view.list()
                .clone()
                .update(cx, |list, cx| list.show(sample_leads(), cx));
        });
        view.focus_handle(cx).focus(window, cx);
        view.into()
    }

    fn blank_window_list_small(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("leads".to_string()), cx);
            view.list()
                .clone()
                .update(cx, |list, cx| list.show(sample_leads(), cx));
        });
        view.into()
    }

    /// Opens the sample leads list with its first row's record open beside it.
    fn blank_window_list_beside(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("leads".to_string()), cx);
        });
        let list = view.read(cx).list().clone();
        list.update(cx, |list, cx| {
            let mut page = sample_leads();
            page.columns[0].sheet = Some("customer".to_string());
            page.keys = page
                .rows
                .iter()
                .map(|_| vec![Some("1".to_string())])
                .collect();
            list.show(page, cx);
        });
        list.update(cx, |list, cx| list.set_picked_row(Some(0), cx));
        view.update(cx, |view, cx| {
            view.open_list_row(
                SheetRef {
                    kind: "customer".to_string(),
                    key: "1".to_string(),
                },
                cx,
            );
        });
        if let Some(sheet) = view.read(cx).sheet().cloned() {
            sheet.update(cx, |sheet, cx| {
                sheet.show(sample_beside_sheet(), cx);
                sheet.preview_history(sample_history_entries(), false, cx);
            });
        }
        view.into()
    }

    /// Opens the sample leads list and shows `reply` in the bar as the answer to `asked`.
    fn list_with_reply(
        asked: &str,
        reply: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<BlankWindow> {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("leads".to_string()), cx);
            view.list()
                .clone()
                .update(cx, |list, cx| list.show(sample_leads(), cx));
            view.bar().clone().update(cx, |bar, cx| {
                bar.set_text(asked, cx);
                bar.set_done(reply, window, cx);
            });
        });
        view
    }

    fn blank_window_reply(window: &mut Window, cx: &mut App) -> AnyView {
        list_with_reply("Which invoices are overdue?", REPLY_LINES, window, cx).into()
    }

    fn blank_window_reply_long(window: &mut Window, cx: &mut App) -> AnyView {
        list_with_reply(
            "What happened with Crestline Roof this year?",
            REPLY_LONG,
            window,
            cx,
        )
        .into()
    }

    fn blank_window_reply_long_keys(window: &mut Window, cx: &mut App) -> AnyView {
        let view = list_with_reply(
            "What happened with Crestline Roof this year?",
            REPLY_LONG,
            window,
            cx,
        );
        view.focus_handle(cx).focus(window, cx);
        view.into()
    }

    /// The sample workspace with its leads split into three processes.
    fn split_workspace() -> Workspace {
        let mut workspace = sample_workspace();
        workspace.lists[0].scopes = vec![
            ListScope {
                name: "Commercial".to_string(),
                count: 31,
                aside: None,
                tiles: Vec::new(),
            },
            ListScope {
                name: "Repairs".to_string(),
                count: 29,
                aside: None,
                tiles: Vec::new(),
            },
            ListScope {
                name: "Renewals".to_string(),
                count: 24,
                aside: None,
                tiles: Vec::new(),
            },
        ];
        workspace
    }

    /// The split sample workspace, with what its leads say beside their title.
    fn aside_workspace() -> Workspace {
        let mut workspace = split_workspace();
        workspace.lists[0].aside = Some("$312,400 open".to_string());
        workspace.lists[0].scopes[0].aside = Some("$118,900 open".to_string());
        workspace
    }

    fn blank_window_list_aside(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(aside_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("leads".to_string()), cx);
            view.list()
                .clone()
                .update(cx, |list, cx| list.show(sample_leads(), cx));
        });
        view.into()
    }

    fn blank_window_list_scopes(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(split_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("leads".to_string()), cx);
            view.list()
                .clone()
                .update(cx, |list, cx| list.show(sample_leads(), cx));
        });
        view.into()
    }

    fn list_scope_window(workspace: Workspace, window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(workspace, sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("leads".to_string()), cx);
            view.choose_scope(Some("Commercial".to_string()), cx);
            let mut page = sample_leads();
            page.rows.retain(|row| {
                matches!(
                    row.first().and_then(|cell| cell.as_deref()),
                    Some(
                        "Redwood Solar"
                            | "Vanguard Cold Storage"
                            | "Summit HVAC"
                            | "Ironwood Storage"
                    )
                )
            });
            view.list()
                .clone()
                .update(cx, |list, cx| list.show(page, cx));
        });
        view.into()
    }

    fn blank_window_list_scope(window: &mut Window, cx: &mut App) -> AnyView {
        list_scope_window(split_workspace(), window, cx)
    }

    fn blank_window_list_aside_scope(window: &mut Window, cx: &mut App) -> AnyView {
        list_scope_window(aside_workspace(), window, cx)
    }

    fn blank_window_list_empty(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("leads".to_string()), cx);
            view.list().clone().update(cx, |list, cx| {
                list.show(
                    ListPage {
                        columns: leads_columns(),
                        rows: Vec::new(),
                        keys: Vec::new(),
                        edit: None,
                        row_keys: Vec::new(),
                        matching: None,
                        look: Default::default(),
                        views: Default::default(),
                        whatsapp: None,
                    },
                    cx,
                )
            });
        });
        view.into()
    }

    fn blank_window_list_failed(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("leads".to_string()), cx);
            view.list()
                .clone()
                .update(cx, |list, cx| list.fail("division by zero", cx));
        });
        view.into()
    }

    fn long_leads() -> ListPage {
        let rows = (1..=500)
            .map(|number| {
                vec![
                    Some(format!("Customer {number}")),
                    Some("Talking".to_string()),
                    Some("Send the updated quote".to_string()),
                    Some("Dec 18".to_string()),
                    Some("false".to_string()),
                    Some("$1,000".to_string()),
                ]
            })
            .collect();
        ListPage {
            columns: leads_columns(),
            rows,
            keys: Vec::new(),
            edit: None,
            row_keys: Vec::new(),
            matching: None,
            look: Default::default(),
            views: Default::default(),
            whatsapp: None,
        }
    }

    fn blank_window_list_long(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("leads".to_string()), cx);
            view.list()
                .clone()
                .update(cx, |list, cx| list.show(long_leads(), cx));
        });
        view.into()
    }

    fn blank_window_list_long_keys(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("leads".to_string()), cx);
            view.list()
                .clone()
                .update(cx, |list, cx| list.show(long_leads(), cx));
        });
        view.focus_handle(cx).focus(window, cx);
        view.into()
    }

    /// Every card of a board, across its columns.
    fn board_card<'a>(board: &'a BoardPage, key: &Json) -> Option<&'a BoardCardRow> {
        board
            .columns
            .iter()
            .flat_map(|column| column.cards.iter())
            .find(|card| card.row_key.as_ref() == Some(key))
    }

    /// The sample leads with a board by stage and the view `view` chosen.
    fn leads_with_board(view: ListViewKind) -> ListPage {
        let mut page = sample_leads();
        page.look.view = view;
        page.views = Box::new(ListViews {
            board: Some(BoardView {
                by: "Stage".to_string(),
                name: Some("Customer".to_string()),
                detail: Some("Next step".to_string()),
                amount: Some("Value".to_string()),
            }),
            calendar: None,
            timeline: None,
        });
        page
    }

    /// The sample leads' rows as a board by stage, with the move menu for each card.
    fn sample_leads_board() -> BoardPage {
        let names = ["New", "Talking", "Quote sent", "Signed", "Deposit paid"];
        let mut columns: Vec<blank_core::BoardColumnPage> = names
            .iter()
            .map(|value| blank_core::BoardColumnPage {
                value: Some(value.to_string()),
                count: 0,
                cards: Vec::new(),
            })
            .collect();
        for (index, row) in sample_leads().rows.iter().enumerate() {
            let card = BoardCardRow {
                column: row[1].clone(),
                name: row[0].clone().unwrap_or_default(),
                detail: row[2].clone().unwrap_or_default(),
                amount: row[5].clone().unwrap_or_default(),
                row_key: Some(stored(&format!(r#"{{"id": {}}}"#, index + 1))),
                opens: None,
            };
            if let Some(column) = columns
                .iter_mut()
                .find(|column| column.value == card.column)
            {
                column.count += 1;
                column.cards.push(card);
            } else {
                columns.push(blank_core::BoardColumnPage {
                    value: card.column.clone(),
                    count: 1,
                    cards: vec![card],
                });
            }
        }
        BoardPage {
            columns,
            move_to: Some(blank_core::BoardMove {
                table: "leads".to_string(),
                column: "process".to_string(),
            }),
        }
    }

    /// A window on the leads list with `page` shown and, when given, its board rows.
    fn views_list_window(
        workspace: Workspace,
        page: ListPage,
        board: Option<BoardPage>,
        search: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(workspace, sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("leads".to_string()), cx);
            let list = view.list().clone();
            list.update(cx, |list, cx| {
                list.show(page, cx);
                if let Some(board) = board {
                    list.show_board(board, cx);
                }
                if !search.is_empty() {
                    list.set_find_for_scene(None, search, Vec::new(), None, false, cx);
                }
            });
        });
        view.into()
    }

    fn blank_window_list_views_list(window: &mut Window, cx: &mut App) -> AnyView {
        views_list_window(
            sample_workspace(),
            leads_with_board(ListViewKind::List),
            None,
            "",
            window,
            cx,
        )
    }

    fn blank_window_list_views_board(window: &mut Window, cx: &mut App) -> AnyView {
        views_list_window(
            sample_workspace(),
            leads_with_board(ListViewKind::Board),
            Some(sample_leads_board()),
            "",
            window,
            cx,
        )
    }

    fn leads_with_board_by(view: ListViewKind, by: &str) -> ListPage {
        let mut page = leads_with_board(view);
        if let Some(board) = page.views.board.as_mut() {
            board.by = by.to_string();
        }
        page
    }

    fn leads_board_named(names: &[&str], total: Option<u64>) -> BoardPage {
        let mut board = sample_leads_board();
        for column in &mut board.columns {
            column
                .cards
                .retain(|card| names.contains(&card.name.as_str()));
            column.count = column.cards.len() as u64;
        }
        if let Some(total) = total
            && let Some(column) = board
                .columns
                .iter_mut()
                .find(|column| !column.cards.is_empty())
        {
            column.count = total;
        }
        board
    }

    fn blank_window_list_views_board_search(window: &mut Window, cx: &mut App) -> AnyView {
        views_list_window(
            sample_workspace(),
            leads_with_board(ListViewKind::Board),
            Some(leads_board_named(
                &["Crestline Roof", "Redwood Solar", "Harbor Plumbing"],
                None,
            )),
            "o",
            window,
            cx,
        )
    }

    fn blank_window_list_views_board_not_set(window: &mut Window, cx: &mut App) -> AnyView {
        let mut board = sample_leads_board();
        let moved_key = stored(r#"{"id": 1}"#);
        if let Some(source) = board.columns.iter_mut().find(|column| {
            column
                .cards
                .iter()
                .any(|card| card.row_key.as_ref() == Some(&moved_key))
        }) {
            let at = source
                .cards
                .iter()
                .position(|card| card.row_key.as_ref() == Some(&moved_key))
                .unwrap_or(0);
            let mut card = source.cards.remove(at);
            card.column = None;
            source.count = source.cards.len() as u64;
            board.columns.insert(
                0,
                blank_core::BoardColumnPage {
                    value: None,
                    count: 1,
                    cards: vec![card],
                },
            );
        }
        views_list_window(
            sample_workspace(),
            leads_with_board(ListViewKind::Board),
            Some(board),
            "",
            window,
            cx,
        )
    }

    fn blank_window_list_views_board_more(window: &mut Window, cx: &mut App) -> AnyView {
        views_list_window(
            sample_workspace(),
            leads_with_board(ListViewKind::Board),
            Some(leads_board_named(
                &["Crestline Roof", "Redwood Solar"],
                Some(1240),
            )),
            "",
            window,
            cx,
        )
    }

    fn blank_window_list_views_board_scopes(window: &mut Window, cx: &mut App) -> AnyView {
        let scopes = ["Commercial", "Repairs", "Renewals"];
        let mut board = sample_leads_board();
        let mut cards: Vec<BoardCardRow> = board
            .columns
            .iter_mut()
            .flat_map(|column| {
                column.cards.iter_mut().for_each(|card| card.column = None);
                std::mem::take(&mut column.cards)
            })
            .collect();
        let order: Vec<String> = sample_leads()
            .rows
            .iter()
            .map(|row| row[0].clone().unwrap_or_default())
            .collect();
        cards.sort_by_key(|card| {
            order
                .iter()
                .position(|name| name == &card.name)
                .unwrap_or(usize::MAX)
        });
        board.columns = scopes
            .iter()
            .map(|name| blank_core::BoardColumnPage {
                value: Some((*name).to_string()),
                count: 0,
                cards: Vec::new(),
            })
            .collect();
        for (index, mut card) in cards.into_iter().enumerate() {
            card.column = Some(scopes[index % scopes.len()].to_string());
            if let Some(column) = board
                .columns
                .iter_mut()
                .find(|column| column.value == card.column)
            {
                column.count += 1;
                column.cards.push(card);
            }
        }
        board.move_to = Some(blank_core::BoardMove {
            table: "leads".to_string(),
            column: "process".to_string(),
        });
        views_list_window(
            split_workspace(),
            leads_with_board_by(ListViewKind::Board, "Process"),
            Some(board),
            "",
            window,
            cx,
        )
    }

    /// A workspace holding only a Jobs list with `count` rows, for the board count pictures.
    fn board_counts_workspace(count: u64) -> Workspace {
        Workspace {
            pages: Vec::new(),
            lists: vec![ListSummary {
                id: "jobs".to_string(),
                name: "Jobs".to_string(),
                count: Some(count),
                aside: None,
                scopes: Vec::new(),
                tiles: Vec::new(),
                views: Vec::new(),
                group: None,
                order: None,
            }],
            day: None,
        }
    }

    /// One card of a column of the board count pictures.
    fn board_count_card(number: u64, column: &str) -> BoardCardRow {
        BoardCardRow {
            column: Some(column.to_string()),
            name: format!("{column} {number}"),
            detail: "North slope replacement".to_string(),
            amount: format!("${}", 1200 + number),
            row_key: Some(stored(&format!(r#"{{"id": "{column}-{number}"}}"#))),
            opens: None,
        }
    }

    /// A board page whose columns hold `(value, count, shown cards)`.
    fn board_with_counts(columns: &[(&str, u64, usize)]) -> BoardPage {
        let columns = columns
            .iter()
            .map(|(value, count, shown)| {
                let cards = (1..=*shown as u64)
                    .map(|number| board_count_card(number, value))
                    .collect();
                blank_core::BoardColumnPage {
                    value: Some((*value).to_string()),
                    count: *count,
                    cards,
                }
            })
            .collect();
        BoardPage {
            columns,
            move_to: Some(blank_core::BoardMove {
                table: "jobs".to_string(),
                column: "stage".to_string(),
            }),
        }
    }

    /// The Jobs list showing `board`, with columns scrolled to cards when asked.
    fn jobs_board_window(
        board: BoardPage,
        scrolls: &[(usize, usize)],
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        let page = leads_with_board(ListViewKind::Board);
        let count: u64 = board.columns.iter().map(|column| column.count).sum();
        let view = cx
            .new(|cx| BlankWindow::new(board_counts_workspace(count), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("jobs".to_string()), cx);
            let list = view.list().clone();
            list.update(cx, |list, cx| {
                list.show(page, cx);
                list.show_board(board, cx);
                for &(column, card) in scrolls {
                    list.scroll_board_column_for_scene(column, card, cx);
                }
            });
        });
        view.into()
    }

    fn blank_window_list_board_counts(window: &mut Window, cx: &mut App) -> AnyView {
        jobs_board_window(
            board_with_counts(&[
                ("Quoted", 640, 50),
                ("Scheduled", 31, 31),
                ("Waiting", 0, 0),
                ("Done", 1204, 50),
            ]),
            &[(0, 43), (3, 43)],
            window,
            cx,
        )
    }

    fn blank_window_list_board_next(window: &mut Window, cx: &mut App) -> AnyView {
        jobs_board_window(
            board_with_counts(&[
                ("Quoted", 640, 100),
                ("Scheduled", 31, 31),
                ("Waiting", 0, 0),
                ("Done", 1204, 50),
            ]),
            &[(0, 50)],
            window,
            cx,
        )
    }

    fn blank_window_list_board_twelve(window: &mut Window, cx: &mut App) -> AnyView {
        jobs_board_window(
            board_with_counts(&[("Quoted", 62, 50), ("Scheduled", 31, 31)]),
            &[(0, 43)],
            window,
            cx,
        )
    }

    fn blank_window_list_no_views(window: &mut Window, cx: &mut App) -> AnyView {
        views_list_window(sample_workspace(), sample_leads(), None, "", window, cx)
    }

    /// A wide list that declares a board, shown on its list partway across.
    fn blank_window_list_views_sideways(window: &mut Window, cx: &mut App) -> AnyView {
        let mut page = sideways_print_orders();
        page.views = Box::new(ListViews {
            board: Some(BoardView {
                by: "Stage".to_string(),
                name: Some("Order".to_string()),
                detail: Some("Notes".to_string()),
                amount: None,
            }),
            calendar: None,
            timeline: None,
        });
        page.look.view = ListViewKind::List;
        let view = print_orders_window(page, window, cx);
        let list = view.read(cx).list().clone();
        list.update(cx, |list, cx| {
            list.scroll_sideways_for_scene(0.5, 1040.0, cx)
        });
        view.into()
    }

    /// The sample jobs as a list that declares a calendar, and optionally a board.
    fn jobs_with_calendar(view: ListViewKind, with_board: bool) -> ListPage {
        let mut page = sample_jobs();
        page.look.view = view;
        page.views = Box::new(ListViews {
            board: with_board.then(|| BoardView {
                by: "Owner".to_string(),
                name: Some("Job".to_string()),
                detail: Some("Customer".to_string()),
                amount: Some("Price".to_string()),
            }),
            calendar: Some(ListCalendarView {
                day: "Starts".to_string(),
                end: None,
                name: Some("Job".to_string()),
                detail: Some("Customer".to_string()),
            }),
            timeline: None,
        });
        let field = |column: &str, kind: FieldKind| FieldSpec {
            column: column.to_string(),
            kind,
            required: false,
            choices: Vec::new(),
        };
        page.columns[3].width = Some(150.0);
        page.edit = Some(ListEdit {
            table: "jobs".to_string(),
            fields: vec![
                Some(field("title", FieldKind::Text)),
                Some(field("customer", FieldKind::Text)),
                Some(field("owner", FieldKind::Text)),
                Some(field("starts_on", FieldKind::Date)),
                Some(field("price", FieldKind::Money)),
            ],
            can_add: true,
            can_delete: true,
        });
        page
    }

    /// Gives test calendar rows their days, each with its true count and the rows that
    /// cover it.
    fn filled_calendar_days(rows: &[CalendarItemRow]) -> Vec<CalendarDayPage> {
        let numbers: Vec<i64> = rows
            .iter()
            .flat_map(|row| {
                let Some(start) = calendar_day_number(&row.day) else {
                    return Vec::new();
                };
                let end = row
                    .end_day
                    .as_deref()
                    .and_then(calendar_day_number)
                    .filter(|end| *end >= start)
                    .unwrap_or(start);
                (start..=end).collect()
            })
            .collect();
        let (Some(min), Some(max)) = (numbers.iter().min().copied(), numbers.iter().max().copied())
        else {
            return Vec::new();
        };
        (min..=max)
            .filter_map(|number| {
                let day = calendar_day_text(number);
                let items: Vec<CalendarItemRow> = rows
                    .iter()
                    .filter(|row| {
                        let Some(start) = calendar_day_number(&row.day) else {
                            return false;
                        };
                        let end = row
                            .end_day
                            .as_deref()
                            .and_then(calendar_day_number)
                            .filter(|end| *end >= start)
                            .unwrap_or(start);
                        (start..=end).contains(&number)
                    })
                    .cloned()
                    .collect();
                (!items.is_empty()).then(|| CalendarDayPage {
                    day,
                    count: items.len() as u64,
                    items,
                })
            })
            .collect()
    }

    /// The sample jobs calendar's rows.
    fn sample_job_rows() -> Vec<CalendarItemRow> {
        let rows: [(&str, Option<&str>, &str, &str); 8] = [
            ("2026-12-14", None, "Roof inspection", "Marlow Bakery"),
            (
                "2026-12-14",
                Some("2:30 pm"),
                "Gutter repair",
                "Alder & Finch Dental",
            ),
            ("2026-12-17", Some("2:00 pm"), "Crestline Roof", "Start job"),
            (
                "2026-12-17",
                Some("9:12 am"),
                "Redwood Solar",
                "Crew install",
            ),
            ("2026-12-21", None, "Leak repair", "Kestrel Foods"),
            (
                "2026-12-21",
                Some("11:00 am"),
                "Storm check",
                "Crestline Roof",
            ),
            (
                "2026-12-23",
                None,
                "Flashing replacement",
                "Ironwood Storage",
            ),
            (
                "2026-12-28",
                Some("3:45 pm"),
                "Gutter guard fit",
                "Ironwood Storage",
            ),
        ];
        rows.into_iter()
            .enumerate()
            .map(|(index, (day, time, name, detail))| CalendarItemRow {
                day: day.to_string(),
                time: time.map(str::to_string),
                minute: None,
                end_day: None,
                end_time: None,
                end_minute: None,
                name: name.to_string(),
                detail: detail.to_string(),
                row_key: Some(stored(&format!(r#"{{"id": {}}}"#, index + 1))),
                opens: Some(SheetRef {
                    kind: "job".to_string(),
                    key: (index + 1).to_string(),
                }),
            })
            .collect()
    }

    /// A list's calendar rows for the sample jobs, with times and row keys.
    fn sample_jobs_calendar(_total: Option<u64>) -> CalendarPage {
        let rows = sample_job_rows();
        CalendarPage {
            days: filled_calendar_days(&rows),
            move_day: Some(DayMove {
                table: "jobs".to_string(),
                column: "starts_on".to_string(),
                time: false,
                end: None,
            }),
            add: Some(CalendarAdd {
                field: "Starts".to_string(),
                column: "starts_on".to_string(),
                time: false,
                end: None,
            }),
        }
    }

    /// A window on the jobs list showing its calendar, which opens on `today`.
    fn calendar_list_window(
        page: ListPage,
        calendar: CalendarPage,
        today: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<BlankWindow> {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("jobs".to_string()), cx);
            let list = view.list().clone();
            list.update(cx, |list, cx| {
                list.set_today_for_scene(today);
                list.show(page, cx);
                list.show_calendar(calendar, cx);
            });
        });
        view
    }

    fn blank_window_list_views_calendar(window: &mut Window, cx: &mut App) -> AnyView {
        calendar_list_window(
            jobs_with_calendar(ListViewKind::Calendar, true),
            sample_jobs_calendar(None),
            "2026-12-20",
            window,
            cx,
        )
        .into()
    }

    fn blank_window_list_views_calendar_only(window: &mut Window, cx: &mut App) -> AnyView {
        calendar_list_window(
            jobs_with_calendar(ListViewKind::Calendar, false),
            sample_jobs_calendar(None),
            "2026-12-20",
            window,
            cx,
        )
        .into()
    }

    fn blank_window_list_views_calendar_more(window: &mut Window, cx: &mut App) -> AnyView {
        calendar_list_window(
            jobs_with_calendar(ListViewKind::Calendar, true),
            sample_jobs_calendar(Some(1240)),
            "2026-12-20",
            window,
            cx,
        )
        .into()
    }

    /// The sample jobs as a list that declares a timeline.
    fn jobs_with_timeline(view: ListViewKind, with_end: bool, with_others: bool) -> ListPage {
        let mut page = sample_jobs();
        page.look.view = view;
        page.views = Box::new(ListViews {
            board: with_others.then(|| BoardView {
                by: "Owner".to_string(),
                name: Some("Job".to_string()),
                detail: Some("Customer".to_string()),
                amount: Some("Price".to_string()),
            }),
            calendar: with_others.then(|| ListCalendarView {
                day: "Starts".to_string(),
                end: None,
                name: Some("Job".to_string()),
                detail: Some("Customer".to_string()),
            }),
            timeline: Some(ListTimelineView {
                start: "Starts".to_string(),
                end: with_end.then(|| "Ends".to_string()),
                name: Some("Job".to_string()),
                detail: Some("Customer".to_string()),
                after: None,
            }),
        });
        page
    }

    /// A list's timeline rows for the sample jobs, from the timeline picture bars.
    fn sample_jobs_timeline(total: Option<u64>, moving: bool) -> TimelinePage {
        let rows = timeline_sample_bars()
            .into_iter()
            .map(|bar| ListTimelineRow {
                id: bar.id,
                start: bar.start,
                start_time: None,
                end: bar.end,
                end_time: None,
                name: bar.name,
                detail: bar.detail,
                after: bar.after,
                row_key: bar.row,
                opens: bar.opens,
            })
            .collect();
        TimelinePage {
            rows,
            move_span: moving.then(|| SpanMove {
                table: "jobs".to_string(),
                start: Some(SpanColumn {
                    column: "starts_on".to_string(),
                    time: false,
                }),
                end: Some(SpanColumn {
                    column: "ends_on".to_string(),
                    time: false,
                }),
            }),
            link: None,
            total,
        }
    }

    /// A window on the jobs list showing its timeline, opening on `today` and at `scale`
    /// when given.
    fn timeline_list_window(
        page: ListPage,
        timeline: TimelinePage,
        scale: Option<&str>,
        today: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<BlankWindow> {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("jobs".to_string()), cx);
            let list = view.list().clone();
            list.update(cx, |list, cx| {
                list.set_today_for_scene(today);
                list.show(page, cx);
                list.show_timeline(timeline, cx);
                if let Some(scale) = scale {
                    list.show_timeline_scale_for_picture(scale, cx);
                }
            });
        });
        view
    }

    fn blank_window_list_views_timeline(window: &mut Window, cx: &mut App) -> AnyView {
        timeline_list_window(
            jobs_with_timeline(ListViewKind::Timeline, true, true),
            sample_jobs_timeline(None, true),
            Some("weeks"),
            "2026-12-20",
            window,
            cx,
        )
        .into()
    }

    fn blank_window_list_views_timeline_days(window: &mut Window, cx: &mut App) -> AnyView {
        timeline_list_window(
            jobs_with_timeline(ListViewKind::Timeline, true, true),
            sample_jobs_timeline(None, true),
            Some("days"),
            "2026-12-20",
            window,
            cx,
        )
        .into()
    }

    fn blank_window_list_views_timeline_months(window: &mut Window, cx: &mut App) -> AnyView {
        timeline_list_window(
            jobs_with_timeline(ListViewKind::Timeline, true, true),
            sample_jobs_timeline(None, true),
            Some("months"),
            "2026-12-20",
            window,
            cx,
        )
        .into()
    }

    fn blank_window_list_views_timeline_only(window: &mut Window, cx: &mut App) -> AnyView {
        timeline_list_window(
            jobs_with_timeline(ListViewKind::Timeline, false, false),
            sample_jobs_timeline(None, false),
            Some("weeks"),
            "2026-12-20",
            window,
            cx,
        )
        .into()
    }

    /// A timeline page of 500 bars with more rows behind it, for the show-more picture.
    fn sample_jobs_timeline_many() -> TimelinePage {
        let rows = (0..500usize)
            .map(|index| {
                let start = 1 + index % 20;
                let end = start + (index * 3) % 10;
                ListTimelineRow {
                    id: Some(format!("job{}", index + 1)),
                    start: Some(format!("2026-12-{start:02}")),
                    start_time: None,
                    end: Some(format!("2026-12-{end:02}")),
                    end_time: None,
                    name: format!("Job {}", index + 1),
                    detail: format!("Customer {}", index % 9 + 1),
                    after: Vec::new(),
                    row_key: Some(
                        parse_json(&format!(r#"{{"id": {}}}"#, index + 1)).expect("a row key"),
                    ),
                    opens: Some(SheetRef {
                        kind: "job".to_string(),
                        key: (index + 1).to_string(),
                    }),
                }
            })
            .collect();
        TimelinePage {
            rows,
            move_span: None,
            link: None,
            total: Some(1640),
        }
    }

    fn blank_window_list_views_timeline_more(window: &mut Window, cx: &mut App) -> AnyView {
        let view = timeline_list_window(
            jobs_with_timeline(ListViewKind::Timeline, true, true),
            sample_jobs_timeline_many(),
            Some("weeks"),
            "2026-12-20",
            window,
            cx,
        );
        view.update(cx, |view, cx| {
            let list = view.list().clone();
            list.update(cx, |list, cx| {
                list.scroll_timeline_rows_for_scene(499, cx);
            });
        });
        view.into()
    }

    fn blank_window_list_links(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("jobs".to_string()), cx);
            view.list()
                .clone()
                .update(cx, |list, cx| list.show(sample_jobs(), cx));
        });
        view.into()
    }

    fn blank_window_sheet(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.open_sheet(
                SheetRef {
                    kind: "customer".to_string(),
                    key: "3".to_string(),
                },
                cx,
            );
            if let Some(sheet) = view.sheet().cloned() {
                sheet.update(cx, |sheet, cx| sheet.show(sample_sheet(), cx));
            }
        });
        view.into()
    }

    fn blank_window_sheet_layout(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.open_sheet(
                SheetRef {
                    kind: "customer".to_string(),
                    key: "3".to_string(),
                },
                cx,
            );
            if let Some(sheet) = view.sheet().cloned() {
                sheet.update(cx, |sheet, cx| {
                    sheet.show(sample_layout_sheet(), cx);
                    sheet.preview_history(sample_history_entries(), false, cx);
                });
            }
        });
        view.into()
    }

    /// Opens the sample leads list with an arranged record open beside it.
    fn blank_window_list_beside_layout(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("leads".to_string()), cx);
        });
        let list = view.read(cx).list().clone();
        list.update(cx, |list, cx| {
            let mut page = sample_leads();
            page.columns[0].sheet = Some("customer".to_string());
            page.keys = page
                .rows
                .iter()
                .map(|_| vec![Some("1".to_string())])
                .collect();
            list.show(page, cx);
        });
        list.update(cx, |list, cx| list.set_picked_row(Some(0), cx));
        view.update(cx, |view, cx| {
            view.open_list_row(
                SheetRef {
                    kind: "customer".to_string(),
                    key: "1".to_string(),
                },
                cx,
            );
        });
        if let Some(sheet) = view.read(cx).sheet().cloned() {
            sheet.update(cx, |sheet, cx| {
                sheet.show(sample_layout_sheet(), cx);
                sheet.preview_history(sample_history_entries(), false, cx);
            });
        }
        view.into()
    }

    fn blank_window_sheet_linked(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.open_sheet(
                SheetRef {
                    kind: "customer".to_string(),
                    key: "3".to_string(),
                },
                cx,
            );
            if let Some(sheet) = view.sheet().cloned() {
                sheet.update(cx, |sheet, cx| sheet.show(sample_sheet(), cx));
            }
            view.open_sheet(
                SheetRef {
                    kind: "job".to_string(),
                    key: "17".to_string(),
                },
                cx,
            );
            if let Some(sheet) = view.sheet().cloned() {
                sheet.update(cx, |sheet, cx| sheet.show(sample_job_sheet(), cx));
            }
        });
        view.into()
    }

    fn blank_window_sheet_small(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.open_sheet(
                SheetRef {
                    kind: "customer".to_string(),
                    key: "3".to_string(),
                },
                cx,
            );
            if let Some(sheet) = view.sheet().cloned() {
                sheet.update(cx, |sheet, cx| sheet.show(sample_sheet(), cx));
            }
        });
        view.into()
    }

    fn blank_window_sheet_missing(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.open_sheet(
                SheetRef {
                    kind: "customer".to_string(),
                    key: "3".to_string(),
                },
                cx,
            );
            if let Some(sheet) = view.sheet().cloned() {
                sheet.update(cx, |sheet, cx| sheet.miss(cx));
            }
        });
        view.into()
    }

    fn blank_window_sheet_failed(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.open_sheet(
                SheetRef {
                    kind: "customer".to_string(),
                    key: "3".to_string(),
                },
                cx,
            );
            if let Some(sheet) = view.sheet().cloned() {
                sheet.update(cx, |sheet, cx| sheet.fail("division by zero", cx));
            }
        });
        view.into()
    }

    fn blank_window_empty(window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|cx| BlankWindow::new(Workspace::default(), Vec::new(), window, cx))
            .into()
    }

    fn blank_window_could_not_open(window: &mut Window, cx: &mut App) -> AnyView {
        let store = cx.new(|_| Store::failed("the folder cannot be written to"));
        cx.new(|cx| BlankWindow::with_store(store, window, cx))
            .into()
    }

    fn blank_window_starting_again(window: &mut Window, cx: &mut App) -> AnyView {
        let store = cx.new(|_| Store::restarting());
        cx.new(|cx| BlankWindow::with_store(store, window, cx))
            .into()
    }

    fn blank_window_approved(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.today().clone().update(cx, |today, cx| {
                today.approve(1, cx);
                today.approve(4, cx);
            });
        });
        view.into()
    }

    fn blank_window_open(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.today().clone().update(cx, |today, cx| {
                today.toggle(1, cx);
            });
        });
        view.into()
    }

    fn blank_window_open_approved(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.today().clone().update(cx, |today, cx| {
                today.approve(1, cx);
                today.toggle(1, cx);
            });
        });
        view.into()
    }

    fn blank_window_batch(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.today().clone().update(cx, |today, cx| {
                today.toggle(4, cx);
            });
        });
        view.into()
    }

    fn blank_window_today_menu(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            let today = view.today().clone();
            today.update(cx, |today, cx| today.open_menu_for_scene(cx));
        });
        view.into()
    }

    /// An action that happens `from_now` seconds from now, or did when it is less than none.
    fn sample_action(id: i64, name: &str, state: ScheduledState, from_now: i64) -> ScheduledAction {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |passed| passed.as_secs() as i64);
        let words = |words: &[&str]| words.iter().map(|word| word.to_string()).collect();
        let table = ProofTable {
            columns: words(&["Service", "Now", "After"]),
            rows: vec![
                words(&["Gutter cleaning", "$180", "$189"]),
                words(&["Roof inspection", "$240", "$252"]),
                words(&["Full gutter install", "$1,400", "$1,470"]),
            ],
            more: Some("33 more services".to_string()),
        };
        let progress = (state == ScheduledState::Running).then(|| Progress {
            done: 212,
            of: 340,
            what: "jobs".to_string(),
        });
        let failed = state == ScheduledState::Failed;
        ScheduledAction {
            row: ScheduledRow {
                id,
                name: name.to_string(),
                state,
                at: now + from_now,
                late: None,
                progress,
            },
            plan: "Change 38 prices in Services.".to_string(),
            why: failed.then(|| "Hours 2026.xlsx was open in another program.".to_string()),
            again: failed,
            undo: state == ScheduledState::Completed,
            asked: Some(AskedWords {
                words: "Raise all my service prices by 5% on January 15 at 9 in the morning."
                    .to_string(),
                by: None,
                at: now - 5_400,
            }),
            approved_at: Some(now - 5_280),
            proof: Some(Proof {
                source: String::new(),
                quote: Vec::new(),
                facts: Vec::new(),
                lines: Vec::new(),
                more: None,
                table: Some(table),
            }),
        }
    }

    /// Actions in every part of the Scheduled page, in the order they stand there.
    fn sample_actions() -> Vec<ScheduledAction> {
        use ScheduledState::{Completed, Failed, Running, Scheduled};
        let day = 86_400;
        vec![
            sample_action(
                1,
                "Fill in warranty dates from the job files",
                Running,
                -600,
            ),
            sample_action(2, "Raise service prices by 5%", Scheduled, 13 * day),
            sample_action(3, "Create the January invoices", Scheduled, 29 * day),
            sample_action(4, "Mark invoice 1038 as paid", Completed, -9_600),
            sample_action(5, "Add December hours to Hours 2026.xlsx", Failed, -day),
            sample_action(6, "Create the December invoices", Completed, -2 * day),
        ]
    }

    /// A window on the Scheduled page with these actions, the one at `opened` beside them.
    fn window_scheduled(
        actions: &[ScheduledAction],
        opened: usize,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<BlankWindow> {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::Scheduled, cx);
            view.scheduled()
                .clone()
                .update(cx, |page, cx| page.show_for_scene(actions, opened, cx));
        });
        view
    }

    fn blank_window_scheduled(window: &mut Window, cx: &mut App) -> AnyView {
        window_scheduled(&sample_actions(), 1, window, cx).into()
    }

    fn blank_window_scheduled_running(window: &mut Window, cx: &mut App) -> AnyView {
        window_scheduled(&sample_actions(), 0, window, cx).into()
    }

    fn blank_window_scheduled_failed(window: &mut Window, cx: &mut App) -> AnyView {
        window_scheduled(&sample_actions(), 4, window, cx).into()
    }

    fn blank_window_scheduled_empty(window: &mut Window, cx: &mut App) -> AnyView {
        window_scheduled(&[], 0, window, cx).into()
    }

    fn blank_window_scheduled_time(window: &mut Window, cx: &mut App) -> AnyView {
        let view = window_scheduled(&sample_actions(), 1, window, cx);
        view.update(cx, |view, cx| {
            let page = view.scheduled().clone();
            page.update(cx, |page, cx| page.open_change_for_scene(window, cx));
        });
        view.into()
    }

    struct TodayStates {
        today: Entity<Today>,
    }

    impl Render for TodayStates {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .child(self.today.clone())
        }
    }

    fn today_states(_window: &mut Window, cx: &mut App) -> AnyView {
        let today = cx.new(|cx| {
            Today::new(vec![
                TodayItem {
                    id: 1,
                    state: ItemState::Waiting,
                    name: "Crestline Roof".to_string(),
                    about: None,
                    meta: "Quote signed, 9:12 am".to_string(),
                    plan: "Start the job on Jan 1 with Sarah. Send invoice 1052.".to_string(),
                    done: None,
                    amount: Some("$6,500".to_string()),
                    count: None,
                    approved: None,
                    refused: None,
                    proof: None,
                    step: None,
                    for_good: false,
                    at: None,
                    again: false,
                    tour: Vec::new(),
                    email: None,
                    lines: Vec::new(),
                },
                TodayItem {
                    id: 2,
                    state: ItemState::NeedsLook,
                    name: "Kestrel Foods".to_string(),
                    about: None,
                    meta: "Invoice 1049".to_string(),
                    plan: "Billed for 14 hours. The job log shows 11.".to_string(),
                    done: None,
                    amount: Some("$1,540".to_string()),
                    count: None,
                    approved: None,
                    refused: None,
                    proof: None,
                    step: None,
                    for_good: false,
                    at: None,
                    again: false,
                    tour: Vec::new(),
                    email: None,
                    lines: Vec::new(),
                },
                TodayItem {
                    id: 3,
                    state: ItemState::Held,
                    name: "Northstar Co.".to_string(),
                    about: None,
                    meta: "Reminder held until Dec 20".to_string(),
                    plan: "Mike said their accounts payable run clears on Dec 19.".to_string(),
                    done: None,
                    amount: Some("$8,400".to_string()),
                    count: None,
                    approved: None,
                    refused: None,
                    proof: None,
                    step: None,
                    for_good: false,
                    at: None,
                    again: false,
                    tour: Vec::new(),
                    email: None,
                    lines: Vec::new(),
                },
                TodayItem {
                    id: 4,
                    state: ItemState::Approved,
                    name: "Bayside Freight".to_string(),
                    about: None,
                    meta: "Invoice paid, 8:01 am".to_string(),
                    plan: "Mark invoice 1038 as paid.".to_string(),
                    done: Some("Invoice 1038 marked paid.".to_string()),
                    amount: Some("$6,100".to_string()),
                    count: None,
                    approved: Some("9:20 am".to_string()),
                    refused: Some(
                        "This is out of date: what it would change has changed since. Ask for it again."
                            .to_string(),
                    ),
                    proof: None,
                    step: None,
                    for_good: false,
                    at: None,
                    again: false,
                    tour: Vec::new(),
                    email: None,
                    lines: Vec::new(),
                },
                TodayItem {
                    id: 5,
                    state: ItemState::Failed,
                    name: "New rule".to_string(),
                    about: None,
                    meta: "You described it at 10:02 am".to_string(),
                    plan: "The test failed on a job with no customer. Nothing was changed."
                        .to_string(),
                    done: None,
                    amount: None,
                    count: None,
                    approved: None,
                    refused: None,
                    proof: None,
                    step: None,
                    for_good: false,
                    at: None,
                    again: false,
                    tour: Vec::new(),
                    email: None,
                    lines: Vec::new(),
                },
                TodayItem {
                    id: 6,
                    state: ItemState::Waiting,
                    name: "14 routine invoices".to_string(),
                    about: None,
                    meta: "0 anomalies".to_string(),
                    plan: "Each one matches a finished job. Open to check any of them.".to_string(),
                    done: Some("All 14 sent.".to_string()),
                    amount: Some("$28,400".to_string()),
                    count: Some(14),
                    approved: None,
                    refused: None,
                    proof: None,
                    step: None,
                    for_good: false,
                    at: None,
                    again: false,
                    tour: Vec::new(),
                    email: None,
                    lines: Vec::new(),
                },
            ], cx)
        });

        cx.new(|_| TodayStates { today }).into()
    }

    struct SheetScene {
        sheet: Entity<SheetView>,
    }

    impl Render for SheetScene {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .child(self.sheet.clone())
        }
    }

    fn sheet_scene(_window: &mut Window, cx: &mut App) -> AnyView {
        let sheet = cx.new(|cx| SheetView::new("Today", cx));
        sheet.update(cx, |sheet, cx| sheet.show(sample_sheet(), cx));
        cx.new(|_| SheetScene { sheet }).into()
    }

    /// Values for a view connected to its server, with the AI in `state`.
    fn connected_ai(
        state: AiState,
        name: &str,
        version: Option<&str>,
        sign_in: Option<&str>,
        setup_url: Option<&str>,
        checking: bool,
    ) -> SettingsValues {
        SettingsValues {
            prices: None,
            connected: true,
            ai: Some(AiDetails {
                name: name.to_string(),
                version: version.map(str::to_string),
                state,
                sign_in: sign_in.map(str::to_string),
                setup_url: setup_url.map(str::to_string),
            }),
            account: None,
            checking,
            can_install: false,
            can_sign_in: false,
            setup: None,
            failure: None,
            starting: false,
            cancelling: false,
            update: UpdateStatus::default(),
        }
    }

    /// Values for a view connected to its server, with the AI in `state` and Blank able to set
    /// the AI up by itself.
    fn setup_ai(
        state: AiState,
        name: &str,
        version: Option<&str>,
        sign_in: Option<&str>,
    ) -> SettingsValues {
        let mut values = connected_ai(state, name, version, sign_in, None, false);
        values.can_install = true;
        values.can_sign_in = true;
        values
    }

    /// A Settings view holding `values`, with `Today` as the place its back link returns to.
    fn settings_view(cx: &mut App, values: SettingsValues) -> Entity<SettingsView> {
        let settings = cx.new(|cx| SettingsView::new("Today", cx));
        let offered = values.ai.as_ref().map(|ai| {
            let adapter = if ai.name == "Stand-in" {
                "scripted"
            } else {
                "claude"
            };
            AiStanding {
                adapter: adapter.to_string(),
                name: ai.name.clone(),
                state: ai.state,
                version: ai.version.clone(),
                sign_in: ai.sign_in.clone(),
                setup_page: ai.setup_url.clone(),
            }
        });
        settings.update(cx, |settings, cx| {
            settings.show(values, cx);
            if let Some(standing) = offered {
                let chosen = standing.adapter.clone();
                settings.show_offered(vec![standing], &chosen, None, cx);
            }
        });
        settings
    }

    /// A Settings view holding `values`, showing `part`, with a mailbox and data state when
    /// given.
    fn settings_view_on(
        cx: &mut App,
        values: SettingsValues,
        part: SettingsPart,
        mail: Option<Mailbox>,
        data: Option<blank::restore::DataState>,
    ) -> Entity<SettingsView> {
        let settings = settings_view(cx, values);
        settings.update(cx, |settings, cx| {
            if let Some(mail) = mail {
                settings.show_mail(Some(mail), cx);
            }
            if let Some(data) = data {
                settings.show_data(Some(data), cx);
            }
            settings.open_on(part, cx);
        });
        settings
    }

    /// Values for a Free workspace with an account, prices and the AI ready.
    fn free_settings_values() -> SettingsValues {
        let mut values = connected_ai(
            AiState::Ready,
            "Claude Code",
            Some("2.1.348"),
            None,
            None,
            false,
        );
        values.account = Some(AccountDetails {
            email: Some("dana@harborplumbing.com".to_string()),
            name: Some("Dana Whitfield".to_string()),
        });
        values.prices = Some(blank::plan::Prices {
            open: true,
            base: 4900,
            seat: 1200,
            included: 1,
        });
        values
    }

    /// A whole Settings scene for a Free workspace showing `part`.
    fn free_settings_scene(
        cx: &mut App,
        part: SettingsPart,
        mail: Option<Mailbox>,
        data: Option<blank::restore::DataState>,
    ) -> AnyView {
        let settings = settings_view_on(cx, free_settings_values(), part, mail, data);
        cx.new(|_| SettingsScene { settings }).into()
    }

    struct SettingsScene {
        settings: Entity<SettingsView>,
    }

    impl Render for SettingsScene {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .child(self.settings.clone())
        }
    }

    /// A whole Settings view holding `values`, showing `part`.
    fn settings_scene_on(cx: &mut App, values: SettingsValues, part: SettingsPart) -> AnyView {
        let settings = settings_view_on(cx, values, part, None, None);
        cx.new(|_| SettingsScene { settings }).into()
    }

    /// A whole Settings view holding `values`, showing the AI part.
    fn settings_scene(cx: &mut App, values: SettingsValues) -> AnyView {
        settings_scene_on(cx, values, SettingsPart::Ai)
    }

    /// The newer Blank version shown in the update pictures.
    const SAMPLE_UPDATE_VERSION: &str = "0.2.0-beta.2";

    /// The newer Blank version shown in the update pictures.
    fn sample_update_version() -> Version {
        Version::parse(SAMPLE_UPDATE_VERSION).expect("a sample version")
    }

    /// A Settings view showing how updating stands in `phase`.
    fn settings_update_scene(cx: &mut App, phase: UpdatePhase) -> AnyView {
        let mut values = connected_ai(
            AiState::Ready,
            "Claude Code",
            Some("2.1.348"),
            None,
            None,
            false,
        );
        values.update = UpdateStatus {
            phase,
            restarting: false,
        };
        settings_scene_on(cx, values, SettingsPart::About)
    }

    fn settings_update_version(_window: &mut Window, cx: &mut App) -> AnyView {
        settings_update_scene(cx, UpdatePhase::NotInstalled)
    }

    fn settings_update_check(_window: &mut Window, cx: &mut App) -> AnyView {
        settings_update_scene(cx, UpdatePhase::Idle)
    }

    fn settings_update_checking(_window: &mut Window, cx: &mut App) -> AnyView {
        settings_update_scene(cx, UpdatePhase::Checking)
    }

    fn settings_update_up_to_date(_window: &mut Window, cx: &mut App) -> AnyView {
        settings_update_scene(cx, UpdatePhase::UpToDate)
    }

    fn settings_update_downloading(_window: &mut Window, cx: &mut App) -> AnyView {
        settings_update_scene(
            cx,
            UpdatePhase::Downloading {
                version: sample_update_version(),
            },
        )
    }

    fn settings_update_ready(_window: &mut Window, cx: &mut App) -> AnyView {
        settings_update_scene(
            cx,
            UpdatePhase::Ready {
                version: sample_update_version(),
            },
        )
    }

    fn settings_update_unreachable(_window: &mut Window, cx: &mut App) -> AnyView {
        settings_update_scene(cx, UpdatePhase::CheckUnreachable)
    }

    fn settings_update_failed(_window: &mut Window, cx: &mut App) -> AnyView {
        settings_update_scene(cx, UpdatePhase::CheckFailed)
    }

    fn settings_update_not_writable(_window: &mut Window, cx: &mut App) -> AnyView {
        settings_update_scene(cx, UpdatePhase::NotWritable)
    }

    /// Stand-in update steps that find and download a newer Blank without a network or an
    /// install.
    fn sample_update_steps() -> UpdateSteps {
        UpdateSteps {
            can_update: SelfUpdate::Possible(Install::Windows),
            check: Arc::new(|| {
                CheckOutcome::Available(UpdateOffer {
                    version: sample_update_version(),
                    target: "x86_64-pc-windows-msvc".to_string(),
                    url: "https://example.invalid/Blank-update.exe".to_string(),
                    size: 1,
                    sha256: "a".repeat(64),
                })
            }),
            download: Arc::new(|offer, _progress, _cancel| {
                Ok(CheckedDownload {
                    version: offer.version.clone(),
                    target: offer.target.clone(),
                    path: PathBuf::from("blank-update"),
                    size: offer.size,
                    sha256: offer.sha256.clone(),
                })
            }),
            install: Arc::new(|_, _| Ok(())),
        }
    }

    /// A window whose top bar shows the update notice for a downloaded newer Blank.
    fn window_update_notice(window: &mut Window, cx: &mut App) -> AnyView {
        let updates = cx.new(|cx| UpdateState::new(sample_update_steps(), cx));
        updates.update(cx, |updates, cx| updates.check_now(cx));
        let view = blank_window_standing(claude_ready(), window, cx);
        view.update(cx, |view, cx| view.set_updates(updates, cx));
        view.into()
    }

    fn settings(window: &mut Window, cx: &mut App) -> AnyView {
        settings_look(window, cx)
    }

    fn settings_not_signed_in(_window: &mut Window, cx: &mut App) -> AnyView {
        settings_scene(
            cx,
            connected_ai(
                AiState::NotSignedIn,
                "Claude Code",
                Some("2.1.348"),
                Some("claude auth login"),
                None,
                false,
            ),
        )
    }

    fn settings_not_installed(_window: &mut Window, cx: &mut App) -> AnyView {
        settings_scene(
            cx,
            connected_ai(
                AiState::NotInstalled,
                "Claude Code",
                None,
                None,
                Some("https://code.claude.com/docs/en/setup"),
                false,
            ),
        )
    }

    fn settings_set_up(_window: &mut Window, cx: &mut App) -> AnyView {
        settings_scene(
            cx,
            setup_ai(AiState::NotInstalled, "Claude Code", None, None),
        )
    }

    fn settings_installing(_window: &mut Window, cx: &mut App) -> AnyView {
        let mut values = setup_ai(AiState::NotInstalled, "Claude Code", None, None);
        values.setup = Some(SetupStep::Installing);
        settings_scene(cx, values)
    }

    fn settings_sign_in(_window: &mut Window, cx: &mut App) -> AnyView {
        settings_scene(
            cx,
            setup_ai(
                AiState::NotSignedIn,
                "Claude Code",
                Some("2.1.348"),
                Some("claude auth login"),
            ),
        )
    }

    fn settings_signing_in(_window: &mut Window, cx: &mut App) -> AnyView {
        let mut values = setup_ai(
            AiState::NotSignedIn,
            "Claude Code",
            Some("2.1.348"),
            Some("claude auth login"),
        );
        values.setup = Some(SetupStep::SigningIn);
        settings_scene(cx, values)
    }

    fn settings_account(_window: &mut Window, cx: &mut App) -> AnyView {
        let mut values = connected_ai(
            AiState::Ready,
            "Claude Code",
            Some("2.1.348"),
            None,
            None,
            false,
        );
        values.account = Some(AccountDetails {
            email: Some("alex@example.com".to_string()),
            name: Some("Alex Morgan".to_string()),
        });
        settings_scene_on(cx, values, SettingsPart::Account)
    }

    fn settings_account_no_name(_window: &mut Window, cx: &mut App) -> AnyView {
        let mut values = connected_ai(
            AiState::Ready,
            "Claude Code",
            Some("2.1.348"),
            None,
            None,
            false,
        );
        values.account = Some(AccountDetails {
            email: Some("alex@example.com".to_string()),
            name: None,
        });
        settings_scene_on(cx, values, SettingsPart::Account)
    }

    fn settings_look(_window: &mut Window, cx: &mut App) -> AnyView {
        free_settings_scene(
            cx,
            SettingsPart::Look,
            Some(sample_mailbox(MailStanding::Connected)),
            Some(blank::restore::DataState::Idle),
        )
    }

    fn settings_voice(_window: &mut Window, cx: &mut App) -> AnyView {
        settings_voice_scene(cx, "en", LanguageStanding::Ready)
    }

    fn settings_voice_downloading(_window: &mut Window, cx: &mut App) -> AnyView {
        settings_voice_scene(cx, "ta", LanguageStanding::Getting { progress: 0.5 })
    }

    fn settings_voice_failed(_window: &mut Window, cx: &mut App) -> AnyView {
        settings_voice_scene(cx, "ta", LanguageStanding::Failed)
    }

    fn settings_voice_scene(cx: &mut App, code: &str, standing: LanguageStanding) -> AnyView {
        let settings = settings_view_on(
            cx,
            free_settings_values(),
            SettingsPart::Voice,
            Some(sample_mailbox(MailStanding::Connected)),
            Some(blank::restore::DataState::Idle),
        );
        settings.update(cx, |settings, cx| {
            settings.preview_voice_language(code, standing, cx)
        });
        cx.new(|_| SettingsScene { settings }).into()
    }

    fn settings_email(_window: &mut Window, cx: &mut App) -> AnyView {
        free_settings_scene(
            cx,
            SettingsPart::Email,
            Some(sample_mailbox(MailStanding::Connected)),
            Some(blank::restore::DataState::Idle),
        )
    }

    fn settings_email_disconnect(_window: &mut Window, cx: &mut App) -> AnyView {
        let settings = settings_view_on(
            cx,
            free_settings_values(),
            SettingsPart::Email,
            Some(sample_mailbox(MailStanding::Connected)),
            Some(blank::restore::DataState::Idle),
        );
        settings.update(cx, |settings, cx| settings.preview_disconnect(cx));
        cx.new(|_| SettingsScene { settings }).into()
    }

    fn settings_email_none(_window: &mut Window, cx: &mut App) -> AnyView {
        free_settings_scene(
            cx,
            SettingsPart::Email,
            Some(Mailbox::None),
            Some(blank::restore::DataState::Idle),
        )
    }

    /// The AI name used in the first-run pictures.
    const FIRST_RUN_AI: &str = "Stand-in";

    /// The time the first-run pictures count from, in seconds since 1970.
    const FIRST_RUN_NOW: u64 = 1_700_000_000;

    /// A FirstRunView holding `screen`.
    fn first_run_view(cx: &mut App, screen: FirstRunScreen) -> Entity<FirstRunView> {
        let view = cx.new(|cx| {
            let mut view = FirstRunView::new();
            view.set_clock(move || FIRST_RUN_NOW, cx);
            view
        });
        view.update(cx, |view, cx| view.show(screen, cx));
        view
    }

    /// The first-run view alone in the room the window gives it.
    struct FirstRunScene {
        view: Entity<FirstRunView>,
    }

    impl Render for FirstRunScene {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .child(self.view.clone())
        }
    }

    /// A first-run view alone holding `screen`.
    fn first_run_scene(cx: &mut App, screen: FirstRunScreen) -> AnyView {
        let view = first_run_view(cx, screen);
        cx.new(|_| FirstRunScene { view }).into()
    }

    /// A first-run view alone holding `screen`, with the bar its Describe screen places under
    /// the words.
    fn first_run_describe_scene(
        window: &mut Window,
        cx: &mut App,
        screen: FirstRunScreen,
    ) -> AnyView {
        let view = first_run_view(cx, screen);
        let bar = cx.new(|cx| Bar::new(window, cx));
        bar.update(cx, |bar, cx| {
            bar.set_frameless(true, cx);
            bar.set_placeholder(Some(DESCRIBE_HINT), cx);
        });
        view.update(cx, |view, cx| view.set_bar(bar.clone(), cx));
        let handle = bar.clone();
        window.defer(cx, move |window, cx| {
            handle.update(cx, |bar, cx| bar.focus_field(window, cx));
        });
        cx.new(|_| FirstRunScene { view }).into()
    }

    /// A SignInView holding `screen`.
    fn sign_in_view(cx: &mut App, screen: SignInScreen) -> Entity<SignInView> {
        let view = cx.new(|_| SignInView::new());
        view.update(cx, |view, cx| view.show(screen, cx));
        view
    }

    /// The sign-in view alone in the room the window gives it.
    struct SignInScene {
        view: Entity<SignInView>,
    }

    impl Render for SignInScene {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .child(self.view.clone())
        }
    }

    /// A sign-in view alone holding `screen`.
    fn sign_in_scene(cx: &mut App, screen: SignInScreen) -> AnyView {
        let view = sign_in_view(cx, screen);
        cx.new(|_| SignInScene { view }).into()
    }

    fn sign_in(_window: &mut Window, cx: &mut App) -> AnyView {
        sign_in_scene(cx, SignInScreen::SignIn { problem: None })
    }

    fn sign_in_waiting(_window: &mut Window, cx: &mut App) -> AnyView {
        sign_in_scene(cx, SignInScreen::Waiting)
    }

    fn sign_in_unreachable(_window: &mut Window, cx: &mut App) -> AnyView {
        sign_in_scene(
            cx,
            SignInScreen::SignIn {
                problem: Some(SignInProblem::Unreachable),
            },
        )
    }

    fn sign_in_did_not_finish(_window: &mut Window, cx: &mut App) -> AnyView {
        sign_in_scene(
            cx,
            SignInScreen::SignIn {
                problem: Some(SignInProblem::DidNotFinish),
            },
        )
    }

    fn sign_in_other_owner(_window: &mut Window, cx: &mut App) -> AnyView {
        sign_in_scene(
            cx,
            SignInScreen::SignIn {
                problem: Some(SignInProblem::OtherOwner { email: None }),
            },
        )
    }

    fn sign_in_other_owner_named(_window: &mut Window, cx: &mut App) -> AnyView {
        sign_in_scene(
            cx,
            SignInScreen::SignIn {
                problem: Some(SignInProblem::OtherOwner {
                    email: Some("owner@example.com".to_string()),
                }),
            },
        )
    }

    fn sign_in_browser(_window: &mut Window, cx: &mut App) -> AnyView {
        sign_in_scene(
            cx,
            SignInScreen::SignIn {
                problem: Some(SignInProblem::Browser),
            },
        )
    }

    /// The eight sample steps of a build, in order.
    const FIRST_RUN_STEPS: [&str; 8] = [
        "Customers",
        "Orders",
        "Products and stock",
        "Invoices and payments",
        "Expenses",
        "Overview page",
        "Rules for low stock",
        "Testing with sample records",
    ];

    /// A row of the first-run rail.
    fn first_run_rail_row(state: FirstRunRowState, words: &str) -> FirstRunRow {
        FirstRunRow {
            state,
            words: words.to_string(),
        }
    }

    /// The sample build's steps, with the first `done` ticked, the next in the now form
    /// when `now` is true, and the rest still later. An extra now row adds `extra` words.
    fn first_run_step_rows(done: usize, now: bool, extra: Option<&str>) -> Vec<FirstRunRow> {
        let mut rows: Vec<FirstRunRow> = FIRST_RUN_STEPS
            .iter()
            .enumerate()
            .map(|(index, name)| {
                let state = if index < done {
                    FirstRunRowState::Done
                } else if index == done && now {
                    FirstRunRowState::Working
                } else {
                    FirstRunRowState::Later
                };
                first_run_rail_row(state, name)
            })
            .collect();
        if let Some(extra) = extra {
            rows.push(first_run_rail_row(FirstRunRowState::Working, extra));
        }
        rows
    }

    /// The foot of a sample build whose clock reads `clock_seconds`.
    fn first_run_foot(progress: f32, count: Option<&str>, clock_seconds: u64) -> BuildFoot {
        BuildFoot {
            progress,
            count: count.map(str::to_string),
            started: Some(FIRST_RUN_NOW - clock_seconds),
            quiet: None,
        }
    }

    /// The foot of a sample build that has been quiet for `quiet_minutes` whole minutes.
    fn first_run_quiet_foot(
        progress: f32,
        count: Option<&str>,
        clock_seconds: u64,
        quiet_minutes: u64,
    ) -> BuildFoot {
        BuildFoot {
            quiet: Some(FIRST_RUN_NOW - quiet_minutes * 60),
            ..first_run_foot(progress, count, clock_seconds)
        }
    }

    /// A tab in a turn's preview of the workspace.
    fn preview_tab(id: &str, name: &str) -> TurnTab {
        TurnTab {
            id: id.to_string(),
            name: name.to_string(),
            group: None,
            order: None,
        }
    }

    /// A preview with a Customers list and an Orders list, the Orders list newest.
    fn preview_two_tabs() -> TurnPreview {
        TurnPreview {
            lists: vec![
                preview_tab("customers", "Customers"),
                preview_tab("orders", "Orders"),
            ],
            pages: Vec::new(),
            newest: Some(TurnNewest::List {
                id: "orders".to_string(),
                columns: vec![
                    "Order".to_string(),
                    "Customer".to_string(),
                    "Placed".to_string(),
                    "Total".to_string(),
                ],
            }),
        }
    }

    /// A preview with the five sample lists, an Overview page, and the Invoices list with
    /// seven columns as the newest.
    fn preview_five_lists_invoices() -> TurnPreview {
        TurnPreview {
            lists: vec![
                preview_tab("customers", "Customers"),
                preview_tab("orders", "Orders"),
                preview_tab("products", "Products"),
                preview_tab("invoices", "Invoices"),
                preview_tab("expenses", "Expenses"),
            ],
            pages: vec![preview_tab("overview", "Overview")],
            newest: Some(TurnNewest::List {
                id: "invoices".to_string(),
                columns: vec![
                    "Invoice".to_string(),
                    "Customer".to_string(),
                    "Issued".to_string(),
                    "Due".to_string(),
                    "Total".to_string(),
                    "Paid".to_string(),
                    "Status".to_string(),
                ],
            }),
        }
    }

    /// A preview with the five sample lists, an Overview page, and the Overview page with
    /// rows of 3, 2 and 4 blocks as the newest.
    fn preview_page_newest() -> TurnPreview {
        TurnPreview {
            lists: vec![
                preview_tab("customers", "Customers"),
                preview_tab("orders", "Orders"),
                preview_tab("products", "Products"),
                preview_tab("invoices", "Invoices"),
                preview_tab("expenses", "Expenses"),
            ],
            pages: vec![preview_tab("overview", "Overview")],
            newest: Some(TurnNewest::Page {
                id: "overview".to_string(),
                rows: vec![3, 2, 4],
            }),
        }
    }

    /// The names of the sample proof lines, all ticked, as the ready screen shows them.
    fn first_run_proof_rows() -> Vec<FirstRunRow> {
        ["Orders", "Order status", "Customers", "Products and stock"]
            .into_iter()
            .map(|name| first_run_rail_row(FirstRunRowState::Done, name))
            .collect()
    }

    fn first_run_connect_checking(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(cx, FirstRunScreen::Connect(ConnectState::Checking))
    }

    fn first_run_connect_offer(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(
            cx,
            FirstRunScreen::Connect(ConnectState::Offer {
                name: FIRST_RUN_AI.to_string(),
                sign_in_only: false,
            }),
        )
    }

    fn first_run_connect_offer_sign_in(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(
            cx,
            FirstRunScreen::Connect(ConnectState::Offer {
                name: FIRST_RUN_AI.to_string(),
                sign_in_only: true,
            }),
        )
    }

    fn first_run_connect_installing(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(
            cx,
            FirstRunScreen::Connect(ConnectState::Installing {
                name: FIRST_RUN_AI.to_string(),
            }),
        )
    }

    fn first_run_connect_signing_in(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(
            cx,
            FirstRunScreen::Connect(ConnectState::SigningIn {
                name: FIRST_RUN_AI.to_string(),
            }),
        )
    }

    fn first_run_connect_failed(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(
            cx,
            FirstRunScreen::Connect(ConnectState::Failed {
                sentence: format!(
                    "Blank could not connect to {FIRST_RUN_AI}. Check that it is installed, then try again."
                ),
            }),
        )
    }

    fn first_run_connect_other(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(
            cx,
            FirstRunScreen::Connect(ConnectState::Other {
                sentence: format!(
                    "{FIRST_RUN_AI} needs a setting that only you can change. Open Settings to check it."
                ),
            }),
        )
    }

    /// One row of the first-run choice between offered AIs.
    fn first_run_choice(adapter: &str, name: &str, status: &str) -> ChoiceRow {
        ChoiceRow {
            adapter: adapter.to_string(),
            name: name.to_string(),
            status: status.to_string(),
        }
    }

    /// The first-run choice with one AI ready and one not installed, the ready one picked.
    fn first_run_choose_ready(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(
            cx,
            FirstRunScreen::Connect(ConnectState::Choose(ChooseState {
                ais: vec![
                    first_run_choice("claude", "Claude Code", "Ready"),
                    first_run_choice("codex", "Codex", "Not installed"),
                ],
                chosen: "claude".to_string(),
                name: "Claude Code".to_string(),
                action: ChooseAction::Continue,
                picking: false,
            })),
        )
    }

    /// The first-run choice with neither AI ready, the not-signed-in one picked.
    fn first_run_choose_neither(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(
            cx,
            FirstRunScreen::Connect(ConnectState::Choose(ChooseState {
                ais: vec![
                    first_run_choice("claude", "Claude Code", "Not signed in"),
                    first_run_choice("codex", "Codex", "Not installed"),
                ],
                chosen: "claude".to_string(),
                name: "Claude Code".to_string(),
                action: ChooseAction::SignIn,
                picking: false,
            })),
        )
    }

    /// The first-run choice with the second AI picked.
    fn first_run_choose_second(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(
            cx,
            FirstRunScreen::Connect(ConnectState::Choose(ChooseState {
                ais: vec![
                    first_run_choice("claude", "Claude Code", "Ready"),
                    first_run_choice("codex", "Codex", "Not installed"),
                ],
                chosen: "codex".to_string(),
                name: "Codex".to_string(),
                action: ChooseAction::Connect,
                picking: false,
            })),
        )
    }

    fn first_run_describe(window: &mut Window, cx: &mut App) -> AnyView {
        first_run_describe_scene(window, cx, FirstRunScreen::Describe { note: None })
    }

    fn first_run_describe_note(window: &mut Window, cx: &mut App) -> AnyView {
        first_run_describe_scene(
            window,
            cx,
            FirstRunScreen::Describe {
                note: Some(
                    "We are Hillside Roofing, six people. We use HubSpot for leads, QuickBooks for invoices and a shared Google Sheet for jobs, and we quote most repairs within a day."
                        .to_string(),
                ),
            },
        )
    }

    fn first_run_build(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(
            cx,
            FirstRunScreen::Build {
                rows: first_run_step_rows(3, true, None),
                foot: Some(first_run_foot(
                    (3.0 + 0.4) / (8.0 + 0.6),
                    Some("3 of 8"),
                    161,
                )),
                pane: PaneContent::Preview {
                    preview: preview_two_tabs(),
                    working: true,
                },
            },
        )
    }

    fn first_run_build_opening(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(
            cx,
            FirstRunScreen::Build {
                rows: vec![first_run_rail_row(
                    FirstRunRowState::Working,
                    "Opening your workspace",
                )],
                foot: None,
                pane: PaneContent::NothingYet { working: true },
            },
        )
    }

    fn first_run_build_noplan(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(
            cx,
            FirstRunScreen::Build {
                rows: vec![first_run_rail_row(
                    FirstRunRowState::Working,
                    "Reading your workspace",
                )],
                foot: Some(first_run_foot(0.04, None, 7)),
                pane: PaneContent::NothingYet { working: true },
            },
        )
    }

    fn first_run_build_all(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(
            cx,
            FirstRunScreen::Build {
                rows: first_run_step_rows(8, false, Some("Looking at the screens")),
                foot: Some(first_run_foot(
                    (8.0 + 0.4) / (8.0 + 0.6),
                    Some("8 of 8"),
                    245,
                )),
                pane: PaneContent::Preview {
                    preview: preview_five_lists_invoices(),
                    working: true,
                },
            },
        )
    }

    fn first_run_build_page(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(
            cx,
            FirstRunScreen::Build {
                rows: first_run_step_rows(5, true, None),
                foot: Some(first_run_foot(
                    (5.0 + 0.4) / (8.0 + 0.6),
                    Some("5 of 8"),
                    203,
                )),
                pane: PaneContent::Preview {
                    preview: preview_page_newest(),
                    working: true,
                },
            },
        )
    }

    fn first_run_build_quiet(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(
            cx,
            FirstRunScreen::Build {
                rows: first_run_step_rows(3, true, None),
                foot: Some(first_run_quiet_foot(
                    (3.0 + 0.4) / (8.0 + 0.6),
                    Some("3 of 8"),
                    245,
                    4,
                )),
                pane: PaneContent::Preview {
                    preview: preview_two_tabs(),
                    working: true,
                },
            },
        )
    }

    /// The rows the Ready screen shows in its pictures.
    fn first_run_ready_rows() -> Vec<FirstRunRow> {
        first_run_proof_rows()
    }

    /// A Ready screen with its box asking for a change.
    fn first_run_ready_screen() -> FirstRunScreen {
        FirstRunScreen::Ready {
            rows: first_run_ready_rows(),
            approving: false,
            pane: PaneContent::NothingYet { working: false },
            changing: false,
            said: false,
            answer: None,
            lit: Vec::new(),
        }
    }

    fn first_run_ready(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(cx, first_run_ready_screen())
    }

    fn first_run_ready_proof(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(
            cx,
            FirstRunScreen::Ready {
                rows: first_run_proof_rows(),
                approving: false,
                pane: PaneContent::NothingYet { working: false },
                changing: false,
                said: false,
                answer: None,
                lit: Vec::new(),
            },
        )
    }

    fn first_run_ready_approving(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(
            cx,
            FirstRunScreen::Ready {
                rows: first_run_ready_rows(),
                approving: true,
                pane: PaneContent::NothingYet { working: false },
                changing: false,
                said: false,
                answer: None,
                lit: Vec::new(),
            },
        )
    }

    fn first_run_ready_small(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_ready(_window, cx)
    }

    fn first_run_ready_tiny(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(cx, first_run_ready_screen())
    }

    /// The Ready screen while a change is being made, with the person's words still in the
    /// box.
    fn first_run_ready_changing(window: &mut Window, cx: &mut App) -> AnyView {
        let screen = FirstRunScreen::Ready {
            rows: first_run_ready_rows(),
            approving: false,
            pane: PaneContent::NothingYet { working: false },
            changing: true,
            said: false,
            answer: None,
            lit: Vec::new(),
        };
        let view = first_run_view(cx, screen);
        view.update(cx, |view, cx| {
            view.set_ready_text("Add a deposit to orders", window, cx);
        });
        cx.new(|_| FirstRunScene { view }).into()
    }

    /// The Ready screen with the AI's answer to the last change under the box.
    fn first_run_ready_answer(_window: &mut Window, cx: &mut App) -> AnyView {
        first_run_scene(
            cx,
            FirstRunScreen::Ready {
                rows: ["Orders", "Order status", "Deposit on orders"]
                    .into_iter()
                    .map(|name| first_run_rail_row(FirstRunRowState::Done, name))
                    .collect(),
                approving: false,
                pane: PaneContent::NothingYet { working: false },
                changing: false,
                said: true,
                answer: Some(ReadyAnswer::Done("Orders now have a deposit.".to_string())),
                lit: Vec::new(),
            },
        )
    }

    /// A window without a store, put on `step` of a first run showing `screen`.
    fn blank_window_first_run(
        step: FirstRunStep,
        screen: FirstRunScreen,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(Workspace::default(), Vec::new(), window, cx));
        view.update(cx, |view, cx| {
            view.set_first_run_clock(move || FIRST_RUN_NOW, cx);
            view.set_first_run(step, screen, window, cx);
        });
        view.into()
    }

    /// Email opened over a first run, with its link back.
    fn window_first_run_mail(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(Workspace::default(), Vec::new(), window, cx));
        view.update(cx, |view, cx| {
            view.set_first_run(
                FirstRunStep::Describe,
                FirstRunScreen::Describe { note: None },
                window,
                cx,
            );
            view.set_mail_preview(blank_protocol::Mailbox::None, cx);
            view.open_mail(cx);
        });
        view.into()
    }

    fn window_first_run_connect(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_first_run(
            FirstRunStep::Connect,
            FirstRunScreen::Connect(ConnectState::Offer {
                name: FIRST_RUN_AI.to_string(),
                sign_in_only: false,
            }),
            window,
            cx,
        )
    }

    fn window_first_run_installing(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_first_run(
            FirstRunStep::Connect,
            FirstRunScreen::Connect(ConnectState::Installing {
                name: FIRST_RUN_AI.to_string(),
            }),
            window,
            cx,
        )
    }

    fn window_first_run_describe(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_first_run(
            FirstRunStep::Describe,
            FirstRunScreen::Describe { note: None },
            window,
            cx,
        )
    }

    fn window_first_run_describe_note(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_first_run(
            FirstRunStep::Describe,
            FirstRunScreen::Describe {
                note: Some(
                    "We are Hillside Roofing, six people. We use HubSpot for leads, QuickBooks for invoices and a shared Google Sheet for jobs, and we quote most repairs within a day."
                        .to_string(),
                ),
            },
            window,
            cx,
        )
    }

    fn window_first_run_build(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_first_run(
            FirstRunStep::Build,
            FirstRunScreen::Build {
                rows: first_run_step_rows(3, true, None),
                foot: Some(first_run_foot(
                    (3.0 + 0.4) / (8.0 + 0.6),
                    Some("3 of 8"),
                    161,
                )),
                pane: PaneContent::Preview {
                    preview: preview_two_tabs(),
                    working: true,
                },
            },
            window,
            cx,
        )
    }

    fn window_first_run_ready(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_first_run(FirstRunStep::Ready, first_run_ready_screen(), window, cx)
    }

    fn window_first_run_ready_tiny(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_first_run(FirstRunStep::Ready, first_run_ready_screen(), window, cx)
    }

    /// A window without a store showing `screen` of signing in.
    fn blank_window_sign_in(screen: SignInScreen, window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(Workspace::default(), Vec::new(), window, cx));
        view.update(cx, |view, cx| view.set_sign_in_screen(screen, cx));
        view.into()
    }

    fn window_sign_in(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_sign_in(SignInScreen::SignIn { problem: None }, window, cx)
    }

    fn window_sign_in_waiting(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_sign_in(SignInScreen::Waiting, window, cx)
    }

    struct SettingsStates {
        rows: Vec<Entity<SettingsView>>,
    }

    impl Render for SettingsStates {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .children(
                    self.rows
                        .iter()
                        .map(|row| row.update(cx, |view, cx| view.row(window, cx))),
                )
        }
    }

    fn settings_states(_window: &mut Window, cx: &mut App) -> AnyView {
        let rows = vec![
            settings_view(
                cx,
                SettingsValues {
                    prices: None,
                    connected: false,
                    ai: None,
                    account: None,
                    checking: false,
                    can_install: false,
                    can_sign_in: false,
                    setup: None,
                    failure: None,
                    starting: false,
                    cancelling: false,
                    update: UpdateStatus::default(),
                },
            ),
            settings_view(
                cx,
                SettingsValues {
                    prices: None,
                    connected: true,
                    ai: None,
                    account: None,
                    checking: false,
                    can_install: false,
                    can_sign_in: false,
                    setup: None,
                    failure: None,
                    starting: false,
                    cancelling: false,
                    update: UpdateStatus::default(),
                },
            ),
            settings_view(
                cx,
                connected_ai(
                    AiState::Ready,
                    "Claude Code",
                    Some("2.1.348"),
                    None,
                    None,
                    false,
                ),
            ),
            settings_view(
                cx,
                connected_ai(AiState::Ready, "Stand-in", None, None, None, false),
            ),
            settings_view(
                cx,
                connected_ai(
                    AiState::Ready,
                    "Claude Code",
                    Some("2.1.348"),
                    None,
                    None,
                    true,
                ),
            ),
            settings_view(
                cx,
                connected_ai(
                    AiState::NotSignedIn,
                    "Claude Code",
                    Some("2.1.348"),
                    Some("claude auth login"),
                    None,
                    false,
                ),
            ),
            settings_view(
                cx,
                connected_ai(
                    AiState::NotSignedIn,
                    "Claude Code",
                    Some("2.1.348"),
                    None,
                    None,
                    false,
                ),
            ),
            settings_view(
                cx,
                connected_ai(
                    AiState::NotSignedIn,
                    "Claude Code",
                    Some("2.1.348"),
                    Some("claude auth login"),
                    None,
                    true,
                ),
            ),
            settings_view(
                cx,
                connected_ai(
                    AiState::NotInstalled,
                    "Claude Code",
                    None,
                    None,
                    Some("https://code.claude.com/docs/en/setup"),
                    false,
                ),
            ),
            settings_view(
                cx,
                connected_ai(
                    AiState::NotInstalled,
                    "Claude Code",
                    None,
                    None,
                    None,
                    false,
                ),
            ),
            settings_view(
                cx,
                connected_ai(
                    AiState::NotInstalled,
                    "Claude Code",
                    None,
                    None,
                    Some("http://example.com/setup"),
                    false,
                ),
            ),
            settings_view(
                cx,
                connected_ai(
                    AiState::Unknown,
                    "Claude Code",
                    Some("2.1.348"),
                    None,
                    None,
                    false,
                ),
            ),
            settings_view(
                cx,
                connected_ai(
                    AiState::Unknown,
                    "Claude Code",
                    Some("2.1.348"),
                    None,
                    None,
                    true,
                ),
            ),
        ];
        cx.new(|_| SettingsStates { rows }).into()
    }

    fn settings_setup_states(_window: &mut Window, cx: &mut App) -> AnyView {
        let name = "Claude Code";
        let installed = Some("2.1.348");
        let line = Some("claude auth login");
        let mut values = Vec::new();
        // 1. Not installed, Blank can install it.
        values.push(setup_ai(AiState::NotInstalled, name, None, None));
        // 2. The same while an ask to start is under way.
        let mut row = setup_ai(AiState::NotInstalled, name, None, None);
        row.starting = true;
        values.push(row);
        // 3. Installing is under way.
        let mut row = setup_ai(AiState::NotInstalled, name, None, None);
        row.setup = Some(SetupStep::Installing);
        values.push(row);
        // 4. The same while an ask to stop is under way.
        let mut row = setup_ai(AiState::NotInstalled, name, None, None);
        row.setup = Some(SetupStep::Installing);
        row.cancelling = true;
        values.push(row);
        // 5. Not installed, and the install failed.
        let mut row = setup_ai(AiState::NotInstalled, name, None, None);
        row.failure = Some(SetupFailure {
            step: SetupStep::Installing,
            reason: SetupFailureReason::Failed,
        });
        values.push(row);
        // 6. Not installed, and the install took too long.
        let mut row = setup_ai(AiState::NotInstalled, name, None, None);
        row.failure = Some(SetupFailure {
            step: SetupStep::Installing,
            reason: SetupFailureReason::TookTooLong,
        });
        values.push(row);
        // 7. Not installed, and the installer could not be started.
        let mut row = setup_ai(AiState::NotInstalled, name, None, None);
        row.failure = Some(SetupFailure {
            step: SetupStep::Installing,
            reason: SetupFailureReason::CouldNotStart,
        });
        values.push(row);
        // 8. Not signed in, Blank can start the sign-in.
        values.push(setup_ai(AiState::NotSignedIn, name, installed, line));
        // 9. The same while an ask to start is under way.
        let mut row = setup_ai(AiState::NotSignedIn, name, installed, line);
        row.starting = true;
        values.push(row);
        // 10. Signing in is under way.
        let mut row = setup_ai(AiState::NotSignedIn, name, installed, line);
        row.setup = Some(SetupStep::SigningIn);
        values.push(row);
        // 11. The same while an ask to stop is under way.
        let mut row = setup_ai(AiState::NotSignedIn, name, installed, line);
        row.setup = Some(SetupStep::SigningIn);
        row.cancelling = true;
        values.push(row);
        let rows = values
            .into_iter()
            .map(|values| settings_view(cx, values))
            .collect();
        cx.new(|_| SettingsStates { rows }).into()
    }

    fn settings_setup_failures(_window: &mut Window, cx: &mut App) -> AnyView {
        let name = "Claude Code";
        let installed = Some("2.1.348");
        let line = Some("claude auth login");
        let mut values = Vec::new();
        // 12. Not signed in, with a line, and the sign-in failed.
        let mut row = setup_ai(AiState::NotSignedIn, name, installed, line);
        row.failure = Some(SetupFailure {
            step: SetupStep::SigningIn,
            reason: SetupFailureReason::Failed,
        });
        values.push(row);
        // 13. The same without a line.
        let mut row = setup_ai(AiState::NotSignedIn, name, installed, None);
        row.failure = Some(SetupFailure {
            step: SetupStep::SigningIn,
            reason: SetupFailureReason::Failed,
        });
        values.push(row);
        // 14. Not signed in, with a line, and the sign-in took too long.
        let mut row = setup_ai(AiState::NotSignedIn, name, installed, line);
        row.failure = Some(SetupFailure {
            step: SetupStep::SigningIn,
            reason: SetupFailureReason::TookTooLong,
        });
        values.push(row);
        // 15. Not signed in, with a line, and the sign-in could not be started.
        let mut row = setup_ai(AiState::NotSignedIn, name, installed, line);
        row.failure = Some(SetupFailure {
            step: SetupStep::SigningIn,
            reason: SetupFailureReason::CouldNotStart,
        });
        values.push(row);
        // 16. Not installed, Blank can install it, and the sign-in failed before.
        let mut row = setup_ai(AiState::NotInstalled, name, None, None);
        row.failure = Some(SetupFailure {
            step: SetupStep::SigningIn,
            reason: SetupFailureReason::Failed,
        });
        values.push(row);
        // 17. Not signed in, Blank can start the sign-in, and the install failed before.
        let mut row = setup_ai(AiState::NotSignedIn, name, installed, line);
        row.failure = Some(SetupFailure {
            step: SetupStep::Installing,
            reason: SetupFailureReason::Failed,
        });
        values.push(row);
        // 18. Ready, with a failed sign-in behind it.
        let mut row = setup_ai(AiState::Ready, name, installed, None);
        row.failure = Some(SetupFailure {
            step: SetupStep::SigningIn,
            reason: SetupFailureReason::Failed,
        });
        values.push(row);
        // 19. Not signed in with a line, Blank cannot start the sign-in, and the sign-in failed.
        let mut row = connected_ai(AiState::NotSignedIn, name, installed, line, None, false);
        row.failure = Some(SetupFailure {
            step: SetupStep::SigningIn,
            reason: SetupFailureReason::Failed,
        });
        values.push(row);
        // 20. Signing in is under way and nothing is known about the AI.
        values.push(SettingsValues {
            prices: None,
            connected: true,
            ai: None,
            account: None,
            checking: false,
            can_install: false,
            can_sign_in: false,
            setup: Some(SetupStep::SigningIn),
            failure: None,
            starting: false,
            cancelling: false,
            update: UpdateStatus::default(),
        });
        let rows = values
            .into_iter()
            .map(|values| settings_view(cx, values))
            .collect();
        cx.new(|_| SettingsStates { rows }).into()
    }

    struct ButtonsGallery;

    impl Render for ButtonsGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;
            let heading = |words: &'static str| {
                div()
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .text_color(colors.soft)
                    .child(words)
            };

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .p(px(24.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .grid()
                        .grid_cols(6)
                        .gap(px(14.0))
                        .items_center()
                        .child(heading("Kind"))
                        .child(heading("Normal"))
                        .child(heading("Disabled"))
                        .child(heading("Working"))
                        .child(heading("With icon"))
                        .child(heading("Icon only"))
                        .child(heading("Main"))
                        .child(Button::new("btn-main", "Approve"))
                        .child(Button::new("btn-main-off", "Approve").disabled(true))
                        .child(Button::new("btn-main-working", "Approving").working(true))
                        .child(Button::new("btn-main-icon", "New lead").icon(icons::PLUS))
                        .child(Button::new("btn-main-icon-only", "").icon_only(icons::PLUS))
                        .child(heading("Plain"))
                        .child(Button::new("btn-plain", "Send invoice").plain())
                        .child(
                            Button::new("btn-plain-off", "Send invoice")
                                .plain()
                                .disabled(true),
                        )
                        .child(
                            Button::new("btn-plain-working", "Sending")
                                .plain()
                                .working(true),
                        )
                        .child(
                            Button::new("btn-plain-icon", "New lead")
                                .plain()
                                .icon(icons::PLUS),
                        )
                        .child(
                            Button::new("btn-plain-icon-only", "")
                                .plain()
                                .icon_only(icons::PLUS),
                        )
                        .child(heading("Quiet"))
                        .child(Button::new("btn-quiet", "Not now").quiet())
                        .child(
                            Button::new("btn-quiet-off", "Not now")
                                .quiet()
                                .disabled(true),
                        )
                        .child(
                            Button::new("btn-quiet-working", "Not now")
                                .quiet()
                                .working(true),
                        )
                        .child(
                            Button::new("btn-quiet-icon", "Filter")
                                .quiet()
                                .icon(icons::PLUS),
                        )
                        .child(
                            Button::new("btn-quiet-icon-only", "")
                                .quiet()
                                .icon_only(icons::PLUS),
                        )
                        .child(heading("Danger"))
                        .child(Button::new("btn-danger", "Delete").danger())
                        .child(
                            Button::new("btn-danger-off", "Delete")
                                .danger()
                                .disabled(true),
                        )
                        .child(
                            Button::new("btn-danger-working", "Deleting")
                                .danger()
                                .working(true),
                        )
                        .child(
                            Button::new("btn-danger-icon", "Delete")
                                .danger()
                                .icon(icons::PLUS),
                        )
                        .child(
                            Button::new("btn-danger-icon-only", "")
                                .danger()
                                .icon_only(icons::PLUS),
                        ),
                )
        }
    }

    fn buttons_gallery(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ButtonsGallery).into()
    }

    struct BackLinkGallery;

    impl Render for BackLinkGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .p(px(24.0))
                .flex()
                .flex_col()
                .gap(px(16.0))
                .child(div().flex().child(BackLink::new("back", "Today")))
        }
    }

    fn back_link_gallery(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| BackLinkGallery).into()
    }

    /// The turning ring alone in both sizes, standing at its start.
    struct RingGallery;

    impl Render for RingGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .p(px(24.0))
                .flex()
                .items_center()
                .gap(px(16.0))
                .child(WorkingRing::new(WorkingRingSize::Large))
                .child(WorkingRing::new(WorkingRingSize::Small))
        }
    }

    fn ring_gallery(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| RingGallery).into()
    }

    /// Blank's logo alone, at its default size and at the smaller size the top bar shows.
    struct LogoGallery;

    impl Render for LogoGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .p(px(24.0))
                .flex()
                .items_center()
                .gap(px(24.0))
                .child(Logo::new())
                .child(Logo::new().height(18.0))
        }
    }

    fn logo_gallery(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| LogoGallery).into()
    }

    struct ViewHeaderGallery;

    impl Render for ViewHeaderGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .child(
                    ViewHeader::new("Leads")
                        .scope(HeaderScope::new("a-all", "All").count("84").chosen(true))
                        .scope(HeaderScope::new("a-commercial", "Commercial").count("31"))
                        .scope(HeaderScope::new("a-repairs", "Repairs").count("29"))
                        .scope(HeaderScope::new("a-renewals", "Renewals").count("24")),
                )
                .child(
                    ViewHeader::new("Leads")
                        .scope(HeaderScope::new("b-all", "All").count("84"))
                        .scope(HeaderScope::new("b-commercial", "Commercial").count("31"))
                        .scope(
                            HeaderScope::new("b-repairs", "Repairs")
                                .count("29")
                                .chosen(true),
                        )
                        .scope(HeaderScope::new("b-renewals", "Renewals").count("24")),
                )
        }
    }

    fn view_header_gallery(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ViewHeaderGallery).into()
    }

    /// Longer than a header has room for, to see it cut short.
    const LONG_ASIDE: &str = "1,200 materials from 4 suppliers, 38 of them out of stock and 112 more running low this week, with more on the way";

    struct ViewHeaderAsideGallery;

    impl Render for ViewHeaderAsideGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .child(ViewHeader::new("Today").aside("Friday, December 18, 2026"))
                .child(
                    ViewHeader::new("Leads")
                        .scope(HeaderScope::new("c-all", "All").count("84").chosen(true))
                        .scope(HeaderScope::new("c-commercial", "Commercial").count("31"))
                        .scope(HeaderScope::new("c-repairs", "Repairs").count("29"))
                        .scope(HeaderScope::new("c-renewals", "Renewals").count("24"))
                        .aside("$312,400 open"),
                )
                .child(ViewHeader::new("Materials").aside(LONG_ASIDE))
        }
    }

    fn view_header_aside_gallery(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ViewHeaderAsideGallery).into()
    }

    /// The two bars shown in the picture of a top bar: one with the logo, the Beta badge
    /// and marks only, then the same bar with a notice at the right end.
    struct TopBarGallery;

    impl Render for TopBarGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .child(top_bar_marks(0))
                .child(div().h(px(8.0)))
                .child(top_bar_marks(1).notice(TopBarNotice::new(
                    ("top-bar-notice", 1usize),
                    "Connect your AI",
                )))
        }
    }

    fn top_bar_marks(bar: usize) -> TopBar {
        TopBar::new()
            .brand()
            .mark(
                TopBarMark::new(("top-bar-today", bar), "Today")
                    .count("4")
                    .pencil_count()
                    .active(true),
            )
            .mark(TopBarMark::new(("top-bar-leads", bar), "Leads").count("84"))
            .mark(TopBarMark::new(("top-bar-jobs", bar), "Jobs").count("41"))
            .mark(TopBarMark::new(("top-bar-invoices", bar), "Invoices").count("63"))
            .settings(false)
    }

    fn top_bar_gallery(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| TopBarGallery).into()
    }

    /// One narrow bar whose marks run out of room before its notice.
    struct TopBarSmallGallery;

    impl Render for TopBarSmallGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .child(
                    top_bar_marks(0)
                        .mark(
                            TopBarMark::new(("top-bar-materials", 0usize), "Materials")
                                .count("1,200"),
                        )
                        .mark(
                            TopBarMark::new(("top-bar-suppliers", 0usize), "Suppliers").count("12"),
                        )
                        .notice(TopBarNotice::new(
                            ("top-bar-small-notice", 0usize),
                            "Connect your AI",
                        )),
                )
        }
    }

    fn top_bar_small_gallery(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| TopBarSmallGallery).into()
    }

    /// The words of the steps shown in the pictures of a top bar with steps.
    const TOP_BAR_STEPS: [&str; 3] = ["Connect", "Describe", "Build"];

    /// The steps shown in the first picture: step 1 is now.
    const TOP_BAR_STEPS_ONE: [StepState; 3] = [StepState::Now, StepState::Later, StepState::Later];

    /// The steps shown in the second picture: step 1 is done and step 2 is now.
    const TOP_BAR_STEPS_TWO: [StepState; 3] = [StepState::Done, StepState::Now, StepState::Later];

    /// The steps shown in the third picture: steps 1 and 2 are done and step 3 is now.
    const TOP_BAR_STEPS_THREE: [StepState; 3] = [StepState::Done, StepState::Done, StepState::Now];

    /// One bar showing a row of steps.
    struct TopBarStepsGallery {
        states: [StepState; 3],
    }

    impl Render for TopBarStepsGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;
            let bar = TOP_BAR_STEPS
                .iter()
                .zip(self.states)
                .fold(TopBar::new().settings(false), |bar, (word, state)| {
                    bar.step(TopBarStep::new(*word).state(state))
                });

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .child(bar)
        }
    }

    /// A bar showing the steps in `states`.
    fn top_bar_steps_gallery(cx: &mut App, states: [StepState; 3]) -> AnyView {
        cx.new(|_| TopBarStepsGallery { states }).into()
    }

    fn top_bar_steps_1(_window: &mut Window, cx: &mut App) -> AnyView {
        top_bar_steps_gallery(cx, TOP_BAR_STEPS_ONE)
    }

    fn top_bar_steps_2(_window: &mut Window, cx: &mut App) -> AnyView {
        top_bar_steps_gallery(cx, TOP_BAR_STEPS_TWO)
    }

    fn top_bar_steps_3(_window: &mut Window, cx: &mut App) -> AnyView {
        top_bar_steps_gallery(cx, TOP_BAR_STEPS_THREE)
    }

    struct FieldGallery {
        placeholder: Entity<TextInput>,
        focused: Entity<TextInput>,
        long: Entity<TextInput>,
        selected: Entity<TextInput>,
    }

    impl Render for FieldGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .p(px(24.0))
                .flex()
                .flex_col()
                .gap(px(16.0))
                .child(field_box(cx).child(self.placeholder.clone()))
                .child(
                    field_box(cx)
                        .border_color(colors.focus)
                        .shadow(vec![
                            gpui::BoxShadow::new(px(0.0), px(0.0), colors.halo)
                                .spread_radius(px(3.0)),
                        ])
                        .child(self.focused.clone()),
                )
                .child(field_box(cx).child(self.long.clone()))
                .child(field_box(cx).child(self.selected.clone()))
        }
    }

    const LONG_SENTENCE: &str = "The invoices from last month were sent on the first working day, and every one of them was paid within thirty days except two that were paid a week late after we sent a reminder with the updated bank details and a copy of the statement.";

    fn field_gallery(window: &mut Window, cx: &mut App) -> AnyView {
        let placeholder =
            cx.new(|cx| TextInput::new(window, cx).with_placeholder("Ask for anything"));
        let focused = cx.new(|cx| TextInput::new(window, cx));
        focused.update(cx, |field, cx| {
            field.set_text("Change payment terms to net 30", cx)
        });
        focused.focus_handle(cx).focus(window, cx);
        let long = cx.new(|cx| TextInput::new(window, cx));
        long.update(cx, |field, cx| field.set_text(LONG_SENTENCE, cx));
        let selected = cx.new(|cx| TextInput::new(window, cx));
        selected.update(cx, |field, cx| {
            field.set_text("Change payment terms to net 30", cx)
        });
        selected.update(cx, |field, cx| field.select_all(cx));

        cx.new(|_| FieldGallery {
            placeholder,
            focused,
            long,
            selected,
        })
        .into()
    }

    struct BarGallery {
        resting: Entity<Bar>,
        typing: Entity<Bar>,
        working: Entity<Bar>,
        done: Entity<Bar>,
        failed: Entity<Bar>,
    }

    impl Render for BarGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .child(self.resting.clone())
                .child(self.typing.clone())
                .child(self.working.clone())
                .child(self.done.clone())
                .child(self.failed.clone())
        }
    }

    fn bar_gallery(window: &mut Window, cx: &mut App) -> AnyView {
        let resting = cx.new(|cx| Bar::new(window, cx));
        let typing = cx.new(|cx| Bar::new(window, cx));
        typing.update(cx, |bar, cx| bar.set_text("signed over $5,000", cx));
        let working = cx.new(|cx| Bar::new(window, cx));
        working.update(cx, |bar, cx| {
            bar.set_text("signed over $5,000", cx);
            bar.set_working("Reading 84 leads", window, cx);
        });
        let done = cx.new(|cx| Bar::new(window, cx));
        done.update(cx, |bar, cx| {
            bar.set_text("signed over $5,000", cx);
            bar.set_done("Showing 3 of 84 leads: signed, over $5,000", window, cx);
        });
        let failed = cx.new(|cx| Bar::new(window, cx));
        failed.update(cx, |bar, cx| {
            bar.set_text("signed over $5,000", cx);
            bar.set_failed(
                "The AI has reached its limit for now. Try again later.",
                window,
                cx,
            );
        });
        typing.update(cx, |bar, cx| bar.focus_field(window, cx));

        cx.new(|_| BarGallery {
            resting,
            typing,
            working,
            done,
            failed,
        })
        .into()
    }

    struct BarReplyScene {
        bar: Entity<Bar>,
    }

    impl Render for BarReplyScene {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .child(self.bar.clone())
        }
    }

    /// One bar showing the four-line reply.
    fn bar_reply_scene(window: &mut Window, cx: &mut App) -> AnyView {
        let bar = cx.new(|cx| Bar::new(window, cx));
        bar.update(cx, |bar, cx| {
            bar.set_text("Which invoices are overdue?", cx);
            bar.set_done(REPLY_LINES, window, cx);
        });
        cx.new(|_| BarReplyScene { bar }).into()
    }

    struct BarBottomScene {
        bar: Entity<Bar>,
    }

    impl Render for BarBottomScene {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .justify_end()
                .child(self.bar.clone())
        }
    }

    /// One bar with text typed in its field.
    fn bar_typed_scene(window: &mut Window, cx: &mut App) -> AnyView {
        let bar = cx.new(|cx| Bar::new(window, cx));
        bar.update(cx, |bar, cx| {
            bar.set_text("signed over $5,000", cx);
            bar.focus_field(window, cx);
        });
        cx.new(|_| BarBottomScene { bar }).into()
    }

    /// One bar with its plus menu open above the plus.
    fn bar_plus_open_scene(window: &mut Window, cx: &mut App) -> AnyView {
        let bar = cx.new(|cx| Bar::new(window, cx));
        bar.update(cx, |bar, cx| bar.preview_plus_menu_open(window, cx));
        cx.new(|_| BarBottomScene { bar }).into()
    }

    /// A wave with a few peaks for the speaking pictures.
    fn sample_wave() -> Vec<f32> {
        (0..49)
            .map(|index| {
                let at = index as f32;
                (0.3 + 0.45 * (at * 0.41).sin().abs()) * (0.45 + 0.55 * at / 48.0)
            })
            .collect()
    }

    /// One bar listening, with some spoken words settled and some still coming in.
    fn bar_listening_scene(window: &mut Window, cx: &mut App) -> AnyView {
        let bar = cx.new(|cx| Bar::new(window, cx));
        let levels = sample_wave();
        bar.update(cx, |bar, cx| {
            bar.set_listening(true, cx);
            bar.start_spoken(cx);
            bar.set_spoken("Send the invoice for ", "the bakery by Friday", cx);
            bar.set_wave(&levels, cx);
            bar.focus_field(window, cx);
        });
        cx.new(|_| BarBottomScene { bar }).into()
    }

    /// One bar getting Tamil ready.
    fn bar_getting_language_scene(window: &mut Window, cx: &mut App) -> AnyView {
        let bar = cx.new(|cx| Bar::new(window, cx));
        let levels = sample_wave();
        bar.update(cx, |bar, cx| {
            bar.set_listening(true, cx);
            bar.set_getting_language("Tamil", cx);
            bar.set_language_progress(0.6, cx);
            bar.set_wave(&levels, cx);
            bar.focus_field(window, cx);
        });
        cx.new(|_| BarBottomScene { bar }).into()
    }

    /// One bar with three lines of words in its field.
    fn bar_three_lines_scene(window: &mut Window, cx: &mut App) -> AnyView {
        let bar = cx.new(|cx| Bar::new(window, cx));
        bar.update(cx, |bar, cx| {
            bar.set_text(
                "Send the invoice for $4,200 to Marlow Bakery, tell them payment is due on \
                 Friday, and remind me to call their office on Friday morning at half past \
                 nine if they still have not replied or paid by then.",
                cx,
            );
            bar.focus_field(window, cx);
        });
        cx.new(|_| BarBottomScene { bar }).into()
    }

    use blank_ui::{
        Badge, BadgeTone, EmptyState, RowMenu, RowMenuItem, TextStyles, Toast, ToastHolder,
        ToastTone, Tooltip, bind_row_menu_keys,
    };

    /// The count badges shown in the badges picture: a count and its tone.
    const BADGES: [(u64, BadgeTone); 5] = [
        (3, BadgeTone::Plain),
        (3, BadgeTone::Prepared),
        (12, BadgeTone::Prepared),
        (120, BadgeTone::Plain),
        (0, BadgeTone::Plain),
    ];

    /// One line of counts beside the word `Today`.
    struct BadgesGallery;

    impl Render for BadgesGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .p(px(24.0))
                .flex()
                .items_center()
                .child(
                    div()
                        .flex()
                        .w_full()
                        .items_center()
                        .justify_center()
                        .gap(px(2.0))
                        .children(BADGES.iter().map(|&(count, tone)| {
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(2.0))
                                .child(div().text_strong().text_color(colors.ink).child("Today"))
                                .child(Badge::new(count).tone(tone))
                        })),
                )
        }
    }

    fn badges_gallery(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| BadgesGallery).into()
    }

    /// Two empty states side by side in equal halves with a hairline between.
    struct EmptyStateGallery;

    impl Render for EmptyStateGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .p(px(24.0))
                .flex()
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_stretch()
                        .child(
                            div().flex_1().min_w_0().h_full().child(
                                EmptyState::new("empty-leads", "No leads yet.")
                                    .hint("Add one below, or paste a list into the bar.")
                                    .action("New lead", |_, _, _| {}),
                            ),
                        )
                        .child(div().flex_none().w(px(1.0)).h_full().bg(colors.line))
                        .child(
                            div().flex_1().min_w_0().h_full().child(
                                EmptyState::new("empty-search", "Nothing matches.")
                                    .hint("Clear the search to see all 84 rows."),
                            ),
                        ),
                )
        }
    }

    fn empty_state_gallery(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| EmptyStateGallery).into()
    }

    /// Two tooltips: one short line and one that wraps.
    struct TooltipGallery;

    impl Render for TooltipGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .p(px(24.0))
                .flex()
                .flex_col()
                .items_start()
                .gap(px(16.0))
                .child(Tooltip::new("Sort by due date"))
                .child(Tooltip::new(
                    "Shown in the list. Hide it here and it stays on the sheet.",
                ))
        }
    }

    fn tooltip_gallery(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| TooltipGallery).into()
    }

    /// The items shown in the row menu pictures.
    fn row_menu_items() -> Vec<RowMenuItem> {
        vec![
            RowMenuItem::new("Open"),
            RowMenuItem::new("Duplicate"),
            RowMenuItem::new("Delete").dangerous(),
            RowMenuItem::new("Archive").disabled(),
        ]
    }

    /// A 40 high row with its row menu at the right end.
    struct RowMenuGallery {
        menu: Entity<RowMenu>,
    }

    impl Render for RowMenuGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .p(px(24.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .h(px(40.0))
                        .child(
                            div()
                                .text_body()
                                .text_color(colors.ink)
                                .child("Crestline Roof"),
                        )
                        .child(self.menu.clone()),
                )
        }
    }

    fn row_menu_gallery(_window: &mut Window, cx: &mut App) -> AnyView {
        let menu = cx.new(|cx| RowMenu::new(row_menu_items(), cx));
        cx.new(|_| RowMenuGallery { menu }).into()
    }

    fn row_menu_open_gallery(window: &mut Window, cx: &mut App) -> AnyView {
        let menu = cx.new(|cx| RowMenu::new(row_menu_items(), cx));
        menu.focus_handle(cx).focus(window, cx);
        cx.new(|_| RowMenuGallery { menu }).into()
    }

    /// A stack of three toasts: good, plain with an action, and bad.
    struct ToastsGallery {
        holder: Entity<ToastHolder>,
    }

    impl Render for ToastsGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .p(px(24.0))
                .flex()
                .flex_col()
                .justify_center()
                .child(self.holder.clone())
        }
    }

    fn toasts_gallery(_window: &mut Window, cx: &mut App) -> AnyView {
        let holder = cx.new(ToastHolder::new);
        holder.update(cx, |holder, cx| {
            holder.push(Toast::new(1, "Saved.").tone(ToastTone::Good), cx);
            holder.push(Toast::new(2, "Row deleted.").action("Undo"), cx);
            holder.push(
                Toast::new(3, "That could not be saved. Nothing was changed.").tone(ToastTone::Bad),
                cx,
            );
        });
        cx.new(|_| ToastsGallery { holder }).into()
    }

    struct ControlsChipsGallery;

    impl Render for ControlsChipsGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .p(px(24.0))
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(blank_ui::Chip::new("To do", blank_ui::ChipTone::Plain))
                .child(blank_ui::Chip::new("Done", blank_ui::ChipTone::Good))
                .child(blank_ui::Chip::new("Due soon", blank_ui::ChipTone::Warn))
                .child(blank_ui::Chip::new("Overdue", blank_ui::ChipTone::Bad))
                .child(blank_ui::Chip::new("Prepared", blank_ui::ChipTone::Ai))
        }
    }

    fn controls_chips(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ControlsChipsGallery).into()
    }

    struct ControlsTickBoxGallery {
        unticked: Entity<blank_ui::TickBox>,
        ticked: Entity<blank_ui::TickBox>,
        focused: Entity<blank_ui::TickBox>,
        disabled_unticked: Entity<blank_ui::TickBox>,
        disabled_ticked: Entity<blank_ui::TickBox>,
    }

    impl Render for ControlsTickBoxGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .p(px(24.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(self.unticked.clone())
                .child(self.ticked.clone())
                .child(self.focused.clone())
                .child(self.disabled_unticked.clone())
                .child(self.disabled_ticked.clone())
        }
    }

    fn controls_tick_box(window: &mut Window, cx: &mut App) -> AnyView {
        let unticked = cx.new(|cx| blank_ui::TickBox::new(cx).with_label("Send a reminder"));
        let ticked = cx.new(|cx| {
            blank_ui::TickBox::new(cx)
                .with_label("Paid")
                .with_ticked(true)
        });
        let focused = cx.new(|cx| blank_ui::TickBox::new(cx).with_label("Reconciled"));
        focused.focus_handle(cx).focus(window, cx);
        let disabled_unticked = cx.new(|cx| {
            blank_ui::TickBox::new(cx)
                .with_label("Locked")
                .with_disabled(true)
        });
        let disabled_ticked = cx.new(|cx| {
            blank_ui::TickBox::new(cx)
                .with_label("Closed")
                .with_ticked(true)
                .with_disabled(true)
        });
        cx.new(|_| ControlsTickBoxGallery {
            unticked,
            ticked,
            focused,
            disabled_unticked,
            disabled_ticked,
        })
        .into()
    }

    fn pick_list_basic_choices() -> Vec<blank_ui::PickChoice> {
        vec![
            blank_ui::PickChoice::new("low", "Low"),
            blank_ui::PickChoice::new("medium", "Medium"),
            blank_ui::PickChoice::new("high", "High"),
            blank_ui::PickChoice::new("urgent", "Urgent"),
        ]
    }

    fn pick_list_many_choices() -> Vec<blank_ui::PickChoice> {
        (1..=20)
            .map(|number| {
                blank_ui::PickChoice::new(format!("choice-{number}"), format!("Choice {number}"))
            })
            .collect()
    }

    struct ControlsPickListClosedGallery {
        chosen: Entity<blank_ui::PickList>,
        empty: Entity<blank_ui::PickList>,
        disabled: Entity<blank_ui::PickList>,
        compact: Entity<blank_ui::PickList>,
    }

    impl Render for ControlsPickListClosedGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;
            let label = |words: &'static str| {
                div()
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .text_color(colors.soft)
                    .child(words)
            };

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .p(px(24.0))
                .flex()
                .flex_col()
                .gap(px(16.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(16.0))
                        .child(div().w(px(240.0)).child(self.chosen.clone()))
                        .child(label("Regular, chosen")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(16.0))
                        .child(div().w(px(240.0)).child(self.empty.clone()))
                        .child(label("Nothing chosen")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(16.0))
                        .child(div().w(px(240.0)).child(self.disabled.clone()))
                        .child(label("Disabled")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(16.0))
                        .child(div().w(px(240.0)).child(self.compact.clone()))
                        .child(label("Compact")),
                )
        }
    }

    fn controls_pick_list(window: &mut Window, cx: &mut App) -> AnyView {
        let chosen = cx.new(|cx| {
            blank_ui::PickList::new(window, cx)
                .with_choices(pick_list_basic_choices())
                .with_chosen("high")
        });
        let empty = cx
            .new(|cx| blank_ui::PickList::new(window, cx).with_choices(pick_list_basic_choices()));
        let disabled = cx.new(|cx| {
            blank_ui::PickList::new(window, cx)
                .with_choices(pick_list_basic_choices())
                .with_chosen("high")
                .with_disabled(true)
        });
        let compact = cx.new(|cx| {
            blank_ui::PickList::new(window, cx)
                .with_choices(pick_list_basic_choices())
                .with_chosen("high")
                .compact()
        });
        cx.new(|_| ControlsPickListClosedGallery {
            chosen,
            empty,
            disabled,
            compact,
        })
        .into()
    }

    struct ControlsPickListSingle {
        list: Entity<blank_ui::PickList>,
    }

    impl Render for ControlsPickListSingle {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .p(px(24.0))
                .flex()
                .flex_col()
                .child(div().w(px(240.0)).child(self.list.clone()))
        }
    }

    fn controls_pick_list_open(window: &mut Window, cx: &mut App) -> AnyView {
        let list = cx.new(|cx| {
            blank_ui::PickList::new(window, cx)
                .with_choices(pick_list_basic_choices())
                .with_chosen("high")
        });
        list.focus_handle(cx).focus(window, cx);
        cx.new(|_| ControlsPickListSingle { list }).into()
    }

    fn controls_pick_list_search(window: &mut Window, cx: &mut App) -> AnyView {
        let list = cx.new(|cx| {
            blank_ui::PickList::new(window, cx)
                .with_choices(vec![
                    blank_ui::PickChoice::new("referred", "Referred"),
                    blank_ui::PickChoice::new("returned", "Returned"),
                    blank_ui::PickChoice::new("review", "Review"),
                ])
                .with_no_none()
                .with_search(true)
        });
        list.update(cx, |list, cx| {
            list.open(window, cx);
            list.set_search_text("re", cx);
        });
        cx.new(|_| ControlsPickListSingle { list }).into()
    }

    fn controls_pick_list_nothing(window: &mut Window, cx: &mut App) -> AnyView {
        let list = cx.new(|cx| {
            blank_ui::PickList::new(window, cx)
                .with_choices(Vec::new())
                .with_search(true)
        });
        list.update(cx, |list, cx| list.open(window, cx));
        cx.new(|_| ControlsPickListSingle { list }).into()
    }

    fn controls_pick_list_long(window: &mut Window, cx: &mut App) -> AnyView {
        let list =
            cx.new(|cx| blank_ui::PickList::new(window, cx).with_choices(pick_list_many_choices()));
        list.update(cx, |list, cx| list.open(window, cx));
        cx.new(|_| ControlsPickListSingle { list }).into()
    }

    fn segmented_repeat_choices() -> Vec<blank_ui::PickChoice> {
        vec![
            blank_ui::PickChoice::new("never", "Never"),
            blank_ui::PickChoice::new("monthly", "Monthly"),
            blank_ui::PickChoice::new("yearly", "Yearly"),
        ]
    }

    struct ControlsSegmentedGallery {
        monthly: Entity<blank_ui::Segmented>,
        never: Entity<blank_ui::Segmented>,
    }

    impl Render for ControlsSegmentedGallery {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .p(px(24.0))
                .flex()
                .flex_col()
                .gap(px(16.0))
                .child(self.monthly.clone())
                .child(div().w(px(260.0)).child(self.never.clone()))
        }
    }

    fn controls_segmented(_window: &mut Window, cx: &mut App) -> AnyView {
        let monthly = cx.new(|cx| {
            blank_ui::Segmented::new(cx)
                .with_choices(segmented_repeat_choices())
                .with_chosen("monthly")
        });
        let never = cx.new(|cx| {
            blank_ui::Segmented::new(cx)
                .with_choices(segmented_repeat_choices())
                .with_chosen("never")
                .full()
        });
        cx.new(|_| ControlsSegmentedGallery { monthly, never })
            .into()
    }

    use blank_ui::{
        BarChart, ChartSeries, FigureFormat, LineChart, NumberTile, ProgressBar, RingChart,
        ShareChart, TileTone,
    };

    /// Four number tiles side by side, the first one under the pointer.
    struct NumberTilesScene;

    impl Render for NumberTilesScene {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .p(px(24.0))
                .flex()
                .flex_row()
                .items_start()
                .gap(px(16.0))
                .child(div().flex_1().min_w_0().child(
                    NumberTile::new("number-tile-open", "Open tasks", "8").on_click(|_, _, _| {}),
                ))
                .child(
                    div().flex_1().min_w_0().child(
                        NumberTile::new("number-tile-unpaid", "Unpaid", "£4,200")
                            .note("2 invoices overdue")
                            .tone(TileTone::Bad),
                    ),
                )
                .child(
                    div().flex_1().min_w_0().child(
                        NumberTile::new("number-tile-won", "Won this month", "£18,600")
                            .note("£3,100 more than November")
                            .tone(TileTone::Good),
                    ),
                )
                .child(div().flex_1().min_w_0().child(NumberTile::new(
                    "number-tile-long",
                    "Longest customer name in the workspace",
                    "£1,234,567,890.00",
                )))
        }
    }

    fn number_tiles(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| NumberTilesScene).into()
    }

    /// Six progress bars, one under another.
    struct ProgressBarsScene;

    impl Render for ProgressBarsScene {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .p(px(24.0))
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(8.0))
                .child(ProgressBar::new("Reddit launch", 3.0, 8.0))
                .child(ProgressBar::new("Website copy", 8.0, 8.0).note("Finished Dec 18"))
                .child(ProgressBar::new("Year target", 1240.0, 5000.0))
                .child(ProgressBar::new("Not started", 0.0, 12.0))
                .child(ProgressBar::new("No tasks yet", 0.0, 0.0))
                .child(ProgressBar::new("Over the plan", 14.0, 10.0))
        }
    }

    fn progress_bars(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ProgressBarsScene).into()
    }

    /// A scrolling area above a scrollbar to show its states.
    struct ScrollbarDemo {
        scroll: ScrollHandle,
        vertical: bool,
        count: usize,
    }

    impl ScrollbarDemo {
        fn new(vertical: bool, count: usize) -> Self {
            Self {
                scroll: ScrollHandle::new(),
                vertical,
                count,
            }
        }

        fn scroll_to(&mut self, fraction: f32, cx: &mut Context<Self>) {
            let max = self.scroll.max_offset();
            let offset = if self.vertical {
                point(px(0.0), -(max.y * fraction))
            } else {
                point(-(max.x * fraction), px(0.0))
            };
            self.scroll.set_offset(offset);
            cx.notify();
        }
    }

    impl Render for ScrollbarDemo {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;
            if self.vertical {
                let rows = (0..self.count).map(|index| {
                    div()
                        .flex_none()
                        .h(px(72.0))
                        .w_full()
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(colors.line)
                        .bg(colors.tile)
                        .flex()
                        .items_center()
                        .px(px(12.0))
                        .text_body()
                        .text_color(colors.soft)
                        .child(format!("Row {}", index + 1))
                });
                return div().size_full().bg(colors.bg).p(px(24.0)).child(
                    div()
                        .flex()
                        .flex_row()
                        .w_full()
                        .h_full()
                        .min_h_0()
                        .child(
                            div()
                                .id("scrollbar-demo-vertical")
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .overflow_y_scroll()
                                .track_scroll(&self.scroll)
                                .children(rows),
                        )
                        .child(Scrollbar::vertical("scrollbar-demo-bar", &self.scroll)),
                );
            }
            let headings = [
                "Quoted",
                "Waiting",
                "Scheduled",
                "In progress",
                "Review",
                "Done",
                "Archived",
            ];
            let columns = (0..self.count).map(|index| {
                let heading = headings.get(index).copied().unwrap_or("More");
                div()
                    .flex_none()
                    .w(px(180.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(colors.line)
                    .bg(colors.tile)
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(div().text_meta().text_color(colors.soft).child(heading))
                    .children((0..4).map(|_| {
                        div()
                            .h(px(52.0))
                            .w_full()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(colors.line)
                            .bg(colors.bg)
                    }))
            });
            div().size_full().bg(colors.bg).p(px(24.0)).child(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .h_full()
                    .min_h_0()
                    .child(
                        div()
                            .id("scrollbar-demo-horizontal")
                            .flex()
                            .flex_row()
                            .items_stretch()
                            .gap(px(14.0))
                            .w_full()
                            .min_w_0()
                            .flex_1()
                            .min_h_0()
                            .overflow_x_scroll()
                            .track_scroll(&self.scroll)
                            .children(columns),
                    )
                    .child(Scrollbar::horizontal("scrollbar-demo-bar", &self.scroll)),
            )
        }
    }

    fn open_scrollbar_demo(
        cx: &mut VisualTestAppContext,
        vertical: bool,
        count: usize,
        width: f32,
        height: f32,
    ) -> Result<WindowHandle<ScrollbarDemo>> {
        let window = cx.open_offscreen_window(size(px(width), px(height)), |_, cx| {
            cx.new(|_| ScrollbarDemo::new(vertical, count))
        })?;
        cx.run_until_parked();
        Ok(window)
    }

    fn save_scrollbar_picture(
        cx: &mut VisualTestAppContext,
        window: WindowHandle<ScrollbarDemo>,
        output_dir: &Path,
        name: &str,
        palette_name: &str,
    ) -> Result<()> {
        let image = cx.capture_screenshot(window.into())?;
        let path = output_dir.join(format!("{name}-{palette_name}.png"));
        image.save(&path)?;
        println!("{} {}x{}", path.display(), image.width(), image.height());
        Ok(())
    }

    fn close_scrollbar_demo(
        cx: &mut VisualTestAppContext,
        window: WindowHandle<ScrollbarDemo>,
    ) -> Result<()> {
        cx.update_window(window.into(), |_, window, _| window.remove_window())?;
        Ok(())
    }

    fn scrollbar_pictures(
        cx: &mut VisualTestAppContext,
        output_dir: &Path,
        palette_name: &str,
    ) -> Result<()> {
        for (name, fraction) in [
            ("scrollbar-start", 0.0),
            ("scrollbar-middle", 0.5),
            ("scrollbar-end", 1.0),
        ] {
            let window = open_scrollbar_demo(cx, false, 7, 720.0, 360.0)?;
            window.update(cx, |demo, _window, cx| demo.scroll_to(fraction, cx))?;
            cx.run_until_parked();
            save_scrollbar_picture(cx, window, output_dir, name, palette_name)?;
            close_scrollbar_demo(cx, window)?;
        }

        let window = open_scrollbar_demo(cx, false, 7, 720.0, 360.0)?;
        cx.simulate_mouse_move(
            window.into(),
            point(px(100.0), px(331.0)),
            None,
            Modifiers::default(),
        );
        cx.run_until_parked();
        save_scrollbar_picture(cx, window, output_dir, "scrollbar-hover", palette_name)?;
        close_scrollbar_demo(cx, window)?;

        let window = open_scrollbar_demo(cx, false, 7, 720.0, 360.0)?;
        cx.simulate_mouse_down(
            window.into(),
            point(px(100.0), px(331.0)),
            MouseButton::Left,
            Modifiers::default(),
        );
        cx.simulate_mouse_move(
            window.into(),
            point(px(268.0), px(20.0)),
            Some(MouseButton::Left),
            Modifiers::default(),
        );
        cx.run_until_parked();
        save_scrollbar_picture(cx, window, output_dir, "scrollbar-dragged", palette_name)?;
        cx.simulate_mouse_up(
            window.into(),
            point(px(268.0), px(20.0)),
            MouseButton::Left,
            Modifiers::default(),
        );
        close_scrollbar_demo(cx, window)?;

        let window = open_scrollbar_demo(cx, false, 3, 720.0, 360.0)?;
        save_scrollbar_picture(cx, window, output_dir, "scrollbar-fits", palette_name)?;
        close_scrollbar_demo(cx, window)?;

        let window = open_scrollbar_demo(cx, true, 7, 360.0, 360.0)?;
        save_scrollbar_picture(cx, window, output_dir, "scrollbar-vertical", palette_name)?;
        close_scrollbar_demo(cx, window)?;
        Ok(())
    }

    /// Pictures a card being dragged over another column and over its own column.
    fn board_drag_pictures(
        cx: &mut VisualTestAppContext,
        output_dir: &Path,
        palette_name: &str,
    ) -> Result<()> {
        for (name, target) in [
            ("board-drag-over", (456.0, 130.0)),
            ("board-drag-own", (160.0, 150.0)),
        ] {
            let window = cx.open_offscreen_window(size(px(1200.0), px(560.0)), |window, cx| {
                let root = board_scene_main(window, cx);
                cx.new(|_| SceneView(root))
            })?;
            cx.run_until_parked();
            let start = point(px(120.0), px(128.0));
            let end = point(px(target.0), px(target.1));
            cx.simulate_mouse_down(
                window.into(),
                start,
                MouseButton::Left,
                Modifiers::default(),
            );
            cx.simulate_mouse_move(
                window.into(),
                point(px(140.0), px(132.0)),
                Some(MouseButton::Left),
                Modifiers::default(),
            );
            cx.simulate_mouse_move(
                window.into(),
                end,
                Some(MouseButton::Left),
                Modifiers::default(),
            );
            cx.run_until_parked();
            let image = cx.capture_screenshot(window.into())?;
            let path = output_dir.join(format!("{name}-{palette_name}.png"));
            image.save(&path)?;
            println!("{} {}x{}", path.display(), image.width(), image.height());
            cx.simulate_mouse_up(window.into(), end, MouseButton::Left, Modifiers::default());
            cx.update_window(window.into(), |_, window, _| window.remove_window())?;
        }
        Ok(())
    }

    /// Pictures a list's calendar with a day opened, the new-row form opened from a day's
    /// plus, and an item being dragged to another day.
    fn list_calendar_pictures(
        cx: &mut VisualTestAppContext,
        output_dir: &Path,
        palette_name: &str,
    ) -> Result<()> {
        let open = |cx: &mut VisualTestAppContext| {
            cx.open_offscreen_window(size(px(1440.0), px(900.0)), |window, cx| {
                let root = blank_window_list_views_calendar(window, cx);
                cx.new(|_| SceneView(root))
            })
        };
        let save = |cx: &mut VisualTestAppContext,
                    window: gpui::AnyWindowHandle,
                    name: &str|
         -> Result<()> {
            let image = cx.capture_screenshot(window)?;
            let path = output_dir.join(format!("{name}-{palette_name}.png"));
            image.save(&path)?;
            println!("{} {}x{}", path.display(), image.width(), image.height());
            Ok(())
        };

        let window = open(cx)?;
        cx.run_until_parked();
        let day = point(px(442.0), px(560.0));
        cx.simulate_mouse_down(window.into(), day, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(window.into(), day, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        save(cx, window.into(), "list-calendar-day-open")?;
        cx.update_window(window.into(), |_, window, _| window.remove_window())?;

        let window = open(cx)?;
        cx.run_until_parked();
        let plus = point(px(806.0), px(429.0));
        cx.simulate_mouse_move(window.into(), plus, None, Modifiers::default());
        cx.run_until_parked();
        cx.simulate_mouse_down(window.into(), plus, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(window.into(), plus, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        save(cx, window.into(), "list-calendar-form-open")?;
        cx.update_window(window.into(), |_, window, _| window.remove_window())?;

        let window = open(cx)?;
        cx.run_until_parked();
        let from = point(px(125.0), px(497.0));
        let to = point(px(522.0), px(526.0));
        cx.simulate_mouse_down(window.into(), from, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(
            window.into(),
            point(px(145.0), px(497.0)),
            Some(MouseButton::Left),
            Modifiers::default(),
        );
        cx.simulate_mouse_move(
            window.into(),
            to,
            Some(MouseButton::Left),
            Modifiers::default(),
        );
        cx.run_until_parked();
        save(cx, window.into(), "list-calendar-drag")?;
        cx.simulate_mouse_up(window.into(), to, MouseButton::Left, Modifiers::default());
        cx.update_window(window.into(), |_, window, _| window.remove_window())?;
        Ok(())
    }

    /// Pictures a wide board's scrollbar at its start and partway along, and a board that
    /// fits with no bar.
    fn board_scroll_pictures(
        cx: &mut VisualTestAppContext,
        output_dir: &Path,
        palette_name: &str,
    ) -> Result<()> {
        let window = cx.open_offscreen_window(size(px(960.0), px(560.0)), |window, cx| {
            let root = board_many_scene(window, cx);
            cx.new(|_| SceneView(root))
        })?;
        cx.run_until_parked();
        let image = cx.capture_screenshot(window.into())?;
        let path = output_dir.join(format!("board-scroll-start-{palette_name}.png"));
        image.save(&path)?;
        println!("{} {}x{}", path.display(), image.width(), image.height());
        cx.simulate_event(
            window.into(),
            gpui::ScrollEvent {
                position: point(px(480.0), px(240.0)),
                delta: gpui::ScrollDelta::Pixels(point(px(-500.0), px(0.0))),
                modifiers: Modifiers::default(),
                touch_phase: gpui::TouchPhase::Moved,
                source: gpui::ScrollSource::Pointer,
            },
        );
        cx.run_until_parked();
        let image = cx.capture_screenshot(window.into())?;
        let path = output_dir.join(format!("board-scroll-mid-{palette_name}.png"));
        image.save(&path)?;
        println!("{} {}x{}", path.display(), image.width(), image.height());
        cx.update_window(window.into(), |_, window, _| window.remove_window())?;

        let window = cx.open_offscreen_window(size(px(1200.0), px(560.0)), |window, cx| {
            let root = board_scene_main(window, cx);
            cx.new(|_| SceneView(root))
        })?;
        cx.run_until_parked();
        let image = cx.capture_screenshot(window.into())?;
        let path = output_dir.join(format!("board-scroll-fits-{palette_name}.png"));
        image.save(&path)?;
        println!("{} {}x{}", path.display(), image.width(), image.height());
        cx.update_window(window.into(), |_, window, _| window.remove_window())?;
        Ok(())
    }

    /// One chart alone on the window background.
    struct ChartScene<F> {
        build: F,
    }

    impl<F> Render for ChartScene<F>
    where
        F: Fn() -> gpui::AnyElement + 'static,
    {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .p(px(24.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex_1()
                        .min_h(px(0.0))
                        .w_full()
                        .min_w_0()
                        .child((self.build)()),
                )
        }
    }

    /// A grid of chart cells with 16 between them.
    struct ChartGridScene<F> {
        build: F,
    }

    impl<F> Render for ChartGridScene<F>
    where
        F: Fn() -> Vec<Vec<gpui::AnyElement>> + 'static,
    {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;
            let rows = (self.build)();

            div()
                .size_full()
                .bg(colors.bg)
                .p(px(24.0))
                .flex()
                .flex_col()
                .gap(px(16.0))
                .children(rows.into_iter().map(|row| {
                    div()
                        .flex_1()
                        .min_h(px(0.0))
                        .w_full()
                        .flex()
                        .flex_row()
                        .gap(px(16.0))
                        .children(row.into_iter().map(|cell| {
                            div().flex_1().min_w_0().h_full().min_h(px(0.0)).child(cell)
                        }))
                }))
        }
    }

    fn chart_bar(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                BarChart::new("Leads by week")
                    .labels(vec!["Nov 23", "Nov 30", "Dec 7", "Dec 14"])
                    .series(vec![
                        ChartSeries::new("New", vec![12.0, 18.0, 9.0, 22.0]),
                        ChartSeries::new("Won", vec![3.0, 5.0, 4.0, 8.0]),
                    ])
                    .into_any_element()
            },
        })
        .into()
    }

    /// Thirty labels with values up to 1,250,000.
    fn chart_bar_visits() -> BarChart {
        let labels: Vec<String> = (1..=30).map(|day| day.to_string()).collect();
        let values = vec![
            520_000.0,
            640_000.0,
            710_000.0,
            680_000.0,
            590_000.0,
            480_000.0,
            430_000.0,
            610_000.0,
            790_000.0,
            880_000.0,
            960_000.0,
            1_010_000.0,
            1_090_000.0,
            1_150_000.0,
            1_050_000.0,
            930_000.0,
            860_000.0,
            910_000.0,
            1_000_000.0,
            1_120_000.0,
            1_200_000.0,
            1_250_000.0,
            1_180_000.0,
            1_070_000.0,
            990_000.0,
            1_140_000.0,
            1_210_000.0,
            1_160_000.0,
            1_080_000.0,
            970_000.0,
        ];
        BarChart::new("Visits by day")
            .labels(labels)
            .series(vec![ChartSeries::new("Visits", values)])
    }

    fn chart_bar_awkward(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartGridScene {
            build: || {
                let campaign_series: Vec<ChartSeries> = (1..=20)
                    .map(|index| {
                        ChartSeries::new(
                            format!("Campaign channel {index}"),
                            vec![index as f64, (index * 2) as f64],
                        )
                    })
                    .collect();
                vec![
                    vec![
                        BarChart::new("Invoices sent")
                            .labels(vec!["Dec"])
                            .series(vec![ChartSeries::new("Sent", vec![4.0])])
                            .into_any_element(),
                        BarChart::new("Refunds")
                            .labels(vec!["Oct", "Nov", "Dec"])
                            .series(vec![ChartSeries::new("Refunds", vec![0.0, 0.0, 0.0])])
                            .into_any_element(),
                        BarChart::new("Profit by month")
                            .labels(vec!["Sep", "Oct", "Nov", "Dec"])
                            .series(vec![ChartSeries::new(
                                "Profit",
                                vec![4200.0, -1350.0, 2800.0, -600.0],
                            )])
                            .format(FigureFormat::new().prefix("£"))
                            .into_any_element(),
                    ],
                    vec![
                        chart_bar_visits().into_any_element(),
                        BarChart::new("Visits by hour")
                            .labels((1..=200).map(|hour| hour.to_string()))
                            .series(vec![ChartSeries::new(
                                "Visits",
                                (1..=200)
                                    .map(|hour| ((hour * 37) % 50 + 10) as f64)
                                    .collect(),
                            )])
                            .into_any_element(),
                        BarChart::new("Total balance")
                            .labels(vec!["Now"])
                            .series(vec![ChartSeries::new(
                                "Balance",
                                vec![1_000_000_000_000_000.0],
                            )])
                            .into_any_element(),
                    ],
                    vec![
                        BarChart::new("Revenue by channel")
                            .labels(vec!["Jan", "Feb"])
                            .series(campaign_series)
                            .into_any_element(),
                    ],
                ]
            },
        })
        .into()
    }

    fn chart_empty(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || BarChart::new("Sales by month").into_any_element(),
        })
        .into()
    }

    fn chart_line(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                LineChart::new("Money in and out")
                    .labels(vec!["Jul", "Aug", "Sep", "Oct", "Nov", "Dec"])
                    .series(vec![
                        ChartSeries::new(
                            "In",
                            vec![8200.0, 9100.0, 7600.0, 10400.0, 11800.0, 12400.0],
                        ),
                        ChartSeries::new(
                            "Out",
                            vec![6900.0, 7200.0, 7900.0, 8100.0, 8600.0, 9300.0],
                        ),
                    ])
                    .format(FigureFormat::new().prefix("£"))
                    .into_any_element()
            },
        })
        .into()
    }

    fn chart_line_awkward(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartGridScene {
            build: || {
                vec![vec![
                    LineChart::new("Sign-ups")
                        .labels(vec!["Dec 20"])
                        .series(vec![ChartSeries::new("Sign-ups", vec![7.0])])
                        .into_any_element(),
                    LineChart::new("Hours logged")
                        .labels(vec!["Mon", "Tue", "Wed", "Thu", "Fri"])
                        .series(vec![ChartSeries::new(
                            "Hours",
                            vec![6.5, 7.0, f64::NAN, 8.0, 5.5],
                        )])
                        .format(FigureFormat::new().decimals(1))
                        .into_any_element(),
                    LineChart::new("Requests by hour")
                        .labels((1..=200).map(|hour| hour.to_string()))
                        .series(vec![ChartSeries::new(
                            "Requests",
                            (1..=200)
                                .map(|hour| ((hour * 17) % 80 + 20) as f64)
                                .collect(),
                        )])
                        .into_any_element(),
                ]]
            },
        })
        .into()
    }

    fn chart_share(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                ShareChart::new("Tasks by status")
                    .labels(vec!["To do", "Doing", "Waiting", "Done"])
                    .series(vec![
                        ChartSeries::new("Tasks", vec![8.0, 3.0, 2.0, 13.0])
                            .shown_texts(vec!["8", "3", "2", "13"]),
                    ])
                    .into_any_element()
            },
        })
        .into()
    }

    fn chart_share_awkward(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartGridScene {
            build: || {
                vec![vec![
                    ShareChart::new("Orders by size")
                        .labels(vec!["A", "B", "C", "D", "E", "F", "G", "H"])
                        .series(vec![ChartSeries::new(
                            "Orders",
                            vec![40.0, 25.0, 12.0, 9.0, 6.0, 4.0, 3.0, 1.0],
                        )])
                        .into_any_element(),
                    ShareChart::new("Paid this month")
                        .labels(vec!["Paid"])
                        .series(vec![ChartSeries::new("Paid", vec![12.0])])
                        .into_any_element(),
                    ShareChart::new("Orders by channel").into_any_element(),
                ]]
            },
        })
        .into()
    }

    /// The three charts of the first pictures one under another in a narrow room.
    struct ChartsSmallScene;

    impl Render for ChartsSmallScene {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .p(px(24.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div().flex_1().min_h(px(0.0)).w_full().min_w_0().child(
                        BarChart::new("Leads by week")
                            .labels(vec!["Nov 23", "Nov 30", "Dec 7", "Dec 14"])
                            .series(vec![
                                ChartSeries::new("New", vec![12.0, 18.0, 9.0, 22.0]),
                                ChartSeries::new("Won", vec![3.0, 5.0, 4.0, 8.0]),
                            ]),
                    ),
                )
                .child(
                    div().flex_1().min_h(px(0.0)).w_full().min_w_0().child(
                        LineChart::new("Money in and out")
                            .labels(vec!["Jul", "Aug", "Sep", "Oct", "Nov", "Dec"])
                            .series(vec![
                                ChartSeries::new(
                                    "In",
                                    vec![8200.0, 9100.0, 7600.0, 10400.0, 11800.0, 12400.0],
                                ),
                                ChartSeries::new(
                                    "Out",
                                    vec![6900.0, 7200.0, 7900.0, 8100.0, 8600.0, 9300.0],
                                ),
                            ])
                            .format(FigureFormat::new().prefix("£")),
                    ),
                )
                .child(
                    div().flex_1().min_h(px(0.0)).w_full().min_w_0().child(
                        ShareChart::new("Tasks by status")
                            .labels(vec!["To do", "Doing", "Waiting", "Done"])
                            .series(vec![
                                ChartSeries::new("Tasks", vec![8.0, 3.0, 2.0, 13.0])
                                    .shown_texts(vec!["8", "3", "2", "13"]),
                            ]),
                    ),
                )
        }
    }

    fn charts_small(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartsSmallScene).into()
    }

    /// A bar chart with one series, across four labels.
    fn chart_ca_bar_one(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                BarChart::new("Jobs by week")
                    .labels(vec!["Sep", "Oct", "Nov", "Dec"])
                    .series(vec![ChartSeries::new("Opened", vec![5.0, 8.0, 6.0, 9.0])])
                    .into_any_element()
            },
        })
        .into()
    }

    /// A bar chart with three named series.
    fn chart_ca_bar_three(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                BarChart::new("Jobs by week")
                    .labels(vec!["Sep", "Oct", "Nov", "Dec"])
                    .series(vec![
                        ChartSeries::new("Started", vec![6.0, 9.0, 7.0, 11.0])
                            .color(blank_ui::ChartColor::Blue),
                        ChartSeries::new("Finished", vec![5.0, 8.0, 8.0, 6.0])
                            .color(blank_ui::ChartColor::Violet),
                        ChartSeries::new("Billed", vec![4.0, 6.0, 5.0, 7.0])
                            .color(blank_ui::ChartColor::Green),
                    ])
                    .into_any_element()
            },
        })
        .into()
    }

    /// A bar chart with six series in the six default colours.
    fn chart_ca_bar_six(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                let names = ["Opened", "Quoted", "Booked", "Started", "Finished", "Paid"];
                let series: Vec<ChartSeries> = names
                    .iter()
                    .enumerate()
                    .map(|(at, name)| {
                        let step = at as f64 + 1.0;
                        ChartSeries::new(
                            *name,
                            vec![step * 2.0, step * 3.5, step * 2.5, step * 4.0],
                        )
                    })
                    .collect();
                BarChart::new("Jobs by stage")
                    .labels(vec!["Sep", "Oct", "Nov", "Dec"])
                    .series(series)
                    .into_any_element()
            },
        })
        .into()
    }

    /// A line chart with three series.
    fn chart_ca_line_three(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                LineChart::new("Money in and out")
                    .labels(vec!["Jul", "Aug", "Sep", "Oct", "Nov", "Dec"])
                    .series(vec![
                        ChartSeries::new(
                            "In",
                            vec![8200.0, 9100.0, 7600.0, 10400.0, 11800.0, 12400.0],
                        ),
                        ChartSeries::new(
                            "Out",
                            vec![6900.0, 7200.0, 7900.0, 8100.0, 8600.0, 9300.0],
                        ),
                        ChartSeries::new(
                            "Net",
                            vec![1300.0, 1900.0, -300.0, 2300.0, 3200.0, 3100.0],
                        ),
                    ])
                    .format(FigureFormat::new().prefix("£"))
                    .into_any_element()
            },
        })
        .into()
    }

    /// A share with four parts in named colours.
    fn chart_ca_share_four(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                ShareChart::new("Tasks by status")
                    .labels(vec!["To do", "Doing", "Waiting", "Done"])
                    .series(vec![
                        ChartSeries::new("Tasks", vec![8.0, 3.0, 2.0, 13.0])
                            .shown_texts(vec!["8", "3", "2", "13"]),
                    ])
                    .colors(vec![
                        Some(blank_ui::ChartColor::Blue),
                        Some(blank_ui::ChartColor::Amber),
                        Some(blank_ui::ChartColor::Violet),
                        Some(blank_ui::ChartColor::Grey),
                    ])
                    .into_any_element()
            },
        })
        .into()
    }

    /// A share with eight parts, the seventh and eighth grey by default.
    fn chart_ca_share_eight(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                let labels = vec!["A", "B", "C", "D", "E", "F", "G", "H"];
                let values = vec![40.0, 25.0, 12.0, 9.0, 6.0, 4.0, 3.0, 1.0];
                let shown = ["40", "25", "12", "9", "6", "4", "3", "1"];
                ShareChart::new("Orders by size")
                    .labels(labels)
                    .series(vec![
                        ChartSeries::new("Orders", values).shown_texts(shown.to_vec()),
                    ])
                    .into_any_element()
            },
        })
        .into()
    }

    /// Six month labels used by the bar chart pictures.
    fn chart_cb_months() -> Vec<&'static str> {
        vec!["Sep", "Oct", "Nov", "Dec", "Jan", "Feb"]
    }

    /// Three stage series for the stacked and sideways bar pictures.
    fn chart_cb_jobs() -> Vec<ChartSeries> {
        vec![
            ChartSeries::new("Started", vec![6.0, 9.0, 7.0, 11.0, 8.0, 10.0]),
            ChartSeries::new("Finished", vec![5.0, 8.0, 8.0, 6.0, 9.0, 7.0]),
            ChartSeries::new("Billed", vec![4.0, 6.0, 5.0, 7.0, 6.0, 8.0]),
        ]
    }

    /// Stacked bars of three series over six months.
    fn chart_cb_stacked(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                BarChart::new("Jobs by month")
                    .labels(chart_cb_months())
                    .series(chart_cb_jobs())
                    .stacked(true)
                    .into_any_element()
            },
        })
        .into()
    }

    /// The stacked chart left side by side because one value is below zero.
    fn chart_cb_stacked_negative(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                BarChart::new("Jobs by month")
                    .labels(chart_cb_months())
                    .series(vec![
                        ChartSeries::new("Started", vec![6.0, 9.0, -3.0, 11.0, 8.0, 10.0]),
                        ChartSeries::new("Finished", vec![5.0, 8.0, 8.0, 6.0, 9.0, 7.0]),
                        ChartSeries::new("Billed", vec![4.0, 6.0, 5.0, 7.0, 6.0, 8.0]),
                    ])
                    .stacked(true)
                    .into_any_element()
            },
        })
        .into()
    }

    /// A bar chart whose target stands above every bar.
    fn chart_cb_target_above(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                BarChart::new("Revenue by month")
                    .labels(chart_cb_months())
                    .series(vec![ChartSeries::new(
                        "Revenue",
                        vec![22000.0, 25000.0, 28000.0, 24000.0, 30000.0, 32000.0],
                    )])
                    .format(FigureFormat::new().prefix("£"))
                    .target(
                        blank_ui::ChartTarget::new(40000.0)
                            .label("Goal")
                            .shown("£40,000"),
                    )
                    .into_any_element()
            },
        })
        .into()
    }

    /// A bar chart whose target crosses among the bars.
    fn chart_cb_target_among(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                BarChart::new("Revenue by month")
                    .labels(chart_cb_months())
                    .series(vec![ChartSeries::new(
                        "Revenue",
                        vec![18000.0, 27000.0, 34000.0, 22000.0, 31000.0, 29000.0],
                    )])
                    .format(FigureFormat::new().prefix("£"))
                    .target(
                        blank_ui::ChartTarget::new(25000.0)
                            .label("Goal")
                            .shown("£25,000"),
                    )
                    .into_any_element()
            },
        })
        .into()
    }

    /// A line chart with a target and the pointer on a point.
    fn chart_cb_line_target(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                LineChart::new("Money in and out")
                    .labels(vec!["Jul", "Aug", "Sep", "Oct", "Nov", "Dec"])
                    .series(vec![
                        ChartSeries::new(
                            "In",
                            vec![8200.0, 9100.0, 7600.0, 10400.0, 11800.0, 12400.0],
                        ),
                        ChartSeries::new(
                            "Out",
                            vec![6900.0, 7200.0, 7900.0, 8100.0, 8600.0, 9300.0],
                        ),
                    ])
                    .format(FigureFormat::new().prefix("£"))
                    .target(
                        blank_ui::ChartTarget::new(11000.0)
                            .label("Goal")
                            .shown("£11,000"),
                    )
                    .into_any_element()
            },
        })
        .into()
    }

    /// Sideways bars of one series with long labels and figures after the ends.
    fn chart_cb_sideways_one(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                let labels = vec![
                    "Acme Construction Ltd",
                    "Brightside Bakery",
                    "Cedar and Pine Interiors",
                    "Dunmore Plumbing Co",
                    "Eastgate Electrical",
                    "Fairview Landscapes",
                    "Greenfield Roofing",
                    "Harbour Print Studio",
                    "Ivory Dental Practice",
                    "Juniper Event Hire",
                ];
                let values = vec![
                    59000.0, 36000.0, 29000.0, 24000.0, 21000.0, 18000.0, 15500.0, 13000.0,
                    11000.0, 9000.0,
                ];
                BarChart::new("Top customers")
                    .labels(labels)
                    .series(vec![ChartSeries::new("Revenue", values)])
                    .format(FigureFormat::new().prefix("£"))
                    .sideways(true)
                    .into_any_element()
            },
        })
        .into()
    }

    /// Sideways bars with three series in each row.
    fn chart_cb_sideways_three(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                BarChart::new("Jobs by month")
                    .labels(chart_cb_months())
                    .series(chart_cb_jobs())
                    .sideways(true)
                    .into_any_element()
            },
        })
        .into()
    }

    /// Sideways bars with the three series stacked end to end.
    fn chart_cb_sideways_stacked(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                BarChart::new("Jobs by month")
                    .labels(chart_cb_months())
                    .series(chart_cb_jobs())
                    .sideways(true)
                    .stacked(true)
                    .into_any_element()
            },
        })
        .into()
    }

    /// Sideways bars with forty labels, leaving out labels to fit the rows.
    fn chart_cb_sideways_forty(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                let labels: Vec<String> = (1..=40).map(|week| format!("Week {week}")).collect();
                let values = |base: i32, step: i32| -> Vec<f64> {
                    (1..=40)
                        .map(|week| (base + ((week * step) % 13)) as f64)
                        .collect()
                };
                BarChart::new("Visits by week")
                    .labels(labels)
                    .series(vec![
                        ChartSeries::new("In", values(18, 7)),
                        ChartSeries::new("Out", values(12, 5)),
                    ])
                    .sideways(true)
                    .into_any_element()
            },
        })
        .into()
    }

    /// Sideways bars with a target line standing upright.
    fn chart_cb_sideways_target(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                BarChart::new("Revenue by month")
                    .labels(chart_cb_months())
                    .series(vec![ChartSeries::new(
                        "Revenue",
                        vec![18000.0, 27000.0, 34000.0, 22000.0, 31000.0, 29000.0],
                    )])
                    .format(FigureFormat::new().prefix("£"))
                    .sideways(true)
                    .target(
                        blank_ui::ChartTarget::new(25000.0)
                            .label("Goal")
                            .shown("£25,000"),
                    )
                    .into_any_element()
            },
        })
        .into()
    }

    /// A bar chart of sixty labels with one series.
    fn chart_cb_bar_sixty_one(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                let labels: Vec<String> = (1..=60).map(|day| format!("Day {day}")).collect();
                let values: Vec<f64> = (1..=60).map(|day| (20 + (day * 37) % 50) as f64).collect();
                BarChart::new("Visits by day")
                    .labels(labels)
                    .series(vec![ChartSeries::new("Visits", values)])
                    .into_any_element()
            },
        })
        .into()
    }

    /// A bar chart of fifty-two labels with two series.
    fn chart_cb_bar_fifty_two(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                let labels: Vec<String> = (1..=52).map(|week| format!("W{week}")).collect();
                let first: Vec<f64> = (1..=52)
                    .map(|week| (30 + (week * 13) % 25) as f64)
                    .collect();
                let second: Vec<f64> = (1..=52).map(|week| (22 + (week * 7) % 19) as f64).collect();
                BarChart::new("Jobs by week")
                    .labels(labels)
                    .series(vec![
                        ChartSeries::new("In", first),
                        ChartSeries::new("Out", second),
                    ])
                    .into_any_element()
            },
        })
        .into()
    }

    /// A line chart with sixty points.
    fn chart_cb_line_sixty(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                let labels: Vec<String> = (1..=60).map(|day| format!("Day {day}")).collect();
                let values: Vec<f64> = (1..=60).map(|day| (40 + (day * 17) % 35) as f64).collect();
                LineChart::new("Visits by day")
                    .labels(labels)
                    .series(vec![ChartSeries::new("Visits", values)])
                    .into_any_element()
            },
        })
        .into()
    }

    /// A ring with four parts, the money coming in.
    fn chart_cc_ring_four(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                RingChart::new("Where the money comes from")
                    .labels(vec!["Repairs", "Installs", "Inspections", "Other"])
                    .series(vec![ChartSeries::new(
                        "Revenue",
                        vec![42000.0, 31000.0, 18000.0, 9000.0],
                    )])
                    .format(FigureFormat::new().prefix("£"))
                    .into_any_element()
            },
        })
        .into()
    }

    /// A ring with eight parts, the seventh and eighth grey by default.
    fn chart_cc_ring_eight(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                let labels = vec!["A", "B", "C", "D", "E", "F", "G", "H"];
                let values = vec![40.0, 25.0, 12.0, 9.0, 6.0, 4.0, 3.0, 1.0];
                RingChart::new("Orders by size")
                    .labels(labels)
                    .series(vec![ChartSeries::new("Orders", values)])
                    .into_any_element()
            },
        })
        .into()
    }

    /// A ring with two parts where one is 97%.
    fn chart_cc_ring_ninety_seven(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                RingChart::new("Invoices paid")
                    .labels(vec!["Paid", "Unpaid"])
                    .series(vec![ChartSeries::new("Invoices", vec![97.0, 3.0])])
                    .into_any_element()
            },
        })
        .into()
    }

    /// A ring 300 px wide, with its key under the ring.
    fn chart_cc_ring_narrow(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                RingChart::new("Tasks by status")
                    .labels(vec!["To do", "Doing", "Waiting", "Done"])
                    .series(vec![
                        ChartSeries::new("Tasks", vec![8.0, 3.0, 2.0, 13.0])
                            .shown_texts(vec!["8", "3", "2", "13"]),
                    ])
                    .into_any_element()
            },
        })
        .into()
    }

    /// A ring with the pointer on its first part and the box beside it.
    fn chart_cc_ring_hover(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || {
                RingChart::new("Where the money comes from")
                    .labels(vec!["Repairs", "Installs", "Inspections", "Other"])
                    .series(vec![ChartSeries::new(
                        "Revenue",
                        vec![42000.0, 31000.0, 18000.0, 9000.0],
                    )])
                    .format(FigureFormat::new().prefix("£"))
                    .into_any_element()
            },
        })
        .into()
    }

    /// A ring with no figures above zero.
    fn chart_cc_ring_empty(_window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| ChartScene {
            build: || RingChart::new("Money by source").into_any_element(),
        })
        .into()
    }

    /// The model and effort lists Claude Code offers in the Settings pictures, with the
    /// chosen model and effort, when there are any.
    fn settings_ai_choices(
        model: Option<&str>,
        effort: Option<&str>,
    ) -> blank::settings::SettingsChoices {
        use blank_core::Named;

        let named = |pairs: &[(&str, &str)]| -> Vec<Named> {
            pairs
                .iter()
                .map(|(id, name)| Named {
                    id: (*id).to_string(),
                    name: (*name).to_string(),
                })
                .collect()
        };
        blank::settings::SettingsChoices {
            models: named(&[
                ("opus", "Opus 5.6"),
                ("fable", "Fable 5.2"),
                ("sonnet", "Sonnet 5.6"),
                ("haiku", "Haiku 5.5"),
            ]),
            efforts: named(&[
                ("low", "Low"),
                ("medium", "Medium"),
                ("high", "High"),
                ("xhigh", "Xhigh"),
                ("max", "Max"),
            ]),
            model: model.map(str::to_string),
            effort: effort.map(str::to_string),
            default_model: Some("opus".to_string()),
            default_effort: Some("medium".to_string()),
            version: Some("0.1.0".to_string()),
        }
    }

    /// A Settings view connected to its server, with `choices` when there are any.
    fn settings_choices_view(
        cx: &mut App,
        choices: Option<blank::settings::SettingsChoices>,
    ) -> Entity<SettingsView> {
        let view = settings_view(
            cx,
            connected_ai(
                AiState::Ready,
                "Claude Code",
                Some("2.1.348"),
                None,
                None,
                false,
            ),
        );
        view.update(cx, |view, cx| view.open_on(SettingsPart::Ai, cx));
        if let Some(choices) = choices {
            view.update(cx, |view, cx| view.show_choice_values(choices, cx));
        }
        view
    }

    fn settings_choices_made(_window: &mut Window, cx: &mut App) -> AnyView {
        let view = settings_choices_view(cx, Some(settings_ai_choices(Some("opus"), Some("high"))));
        cx.new(|_| SettingsScene { settings: view }).into()
    }

    fn settings_choices_none(_window: &mut Window, cx: &mut App) -> AnyView {
        let view = settings_choices_view(cx, Some(settings_ai_choices(None, None)));
        cx.new(|_| SettingsScene { settings: view }).into()
    }

    fn settings_choices_refused(_window: &mut Window, cx: &mut App) -> AnyView {
        let view = settings_choices_view(cx, Some(settings_ai_choices(Some("opus"), Some("high"))));
        view.update(cx, |view, cx| {
            view.refuse_choice(blank::settings::ChoiceRow::Model, cx)
        });
        cx.new(|_| SettingsScene { settings: view }).into()
    }

    fn settings_choices_left_out(_window: &mut Window, cx: &mut App) -> AnyView {
        let view = settings_choices_view(cx, None);
        cx.new(|_| SettingsScene { settings: view }).into()
    }

    fn settings_choices_focus(window: &mut Window, cx: &mut App) -> AnyView {
        let view = settings_choices_view(cx, Some(settings_ai_choices(Some("opus"), Some("high"))));
        view.update(cx, |view, cx| {
            view.focus_choice(blank::settings::ChoiceRow::Model, 3, window, cx)
        });
        cx.new(|_| SettingsScene { settings: view }).into()
    }

    /// The models and effort lists Codex offers in the Settings pictures.
    fn settings_codex_choices(
        model: Option<&str>,
        effort: Option<&str>,
    ) -> blank::settings::SettingsChoices {
        use blank_core::Named;

        let named = |pairs: &[(&str, &str)]| -> Vec<Named> {
            pairs
                .iter()
                .map(|(id, name)| Named {
                    id: (*id).to_string(),
                    name: (*name).to_string(),
                })
                .collect()
        };
        blank::settings::SettingsChoices {
            models: named(&[
                ("gpt-6-luna", "GPT-6-Luna"),
                ("gpt-5.6-luna", "GPT-5.6-Luna"),
            ]),
            efforts: named(&[
                ("low", "Low"),
                ("medium", "Medium"),
                ("high", "High"),
                ("xhigh", "Extra high"),
                ("max", "Max"),
            ]),
            model: model.map(str::to_string),
            effort: effort.map(str::to_string),
            default_model: Some("gpt-6-luna".to_string()),
            default_effort: Some("medium".to_string()),
            version: Some("0.1.0".to_string()),
        }
    }

    /// A Settings view connected to a server that offers both AIs, with `chosen` in use,
    /// `picking` on its way when given, and `choices` for the AI in use.
    fn settings_offered_view(
        cx: &mut App,
        values: SettingsValues,
        offered: Vec<AiStanding>,
        chosen: &str,
        picking: Option<&str>,
        choices: Option<blank::settings::SettingsChoices>,
    ) -> Entity<SettingsView> {
        let view = settings_view(cx, values);
        view.update(cx, |view, cx| {
            view.show_offered(offered, chosen, picking, cx);
            view.open_on(SettingsPart::Ai, cx);
            if let Some(choices) = choices {
                view.show_choice_values(choices, cx);
            }
        });
        view
    }

    fn settings_two_ais(_window: &mut Window, cx: &mut App) -> AnyView {
        let view = settings_offered_view(
            cx,
            connected_ai(
                AiState::Ready,
                "Claude Code",
                Some("2.1.348"),
                None,
                None,
                false,
            ),
            vec![
                claude_ready(),
                codex_standing(AiState::Ready, Some("0.164.0")),
            ],
            "claude",
            None,
            Some(settings_ai_choices(Some("opus"), Some("high"))),
        );
        cx.new(|_| SettingsScene { settings: view }).into()
    }

    fn settings_two_ais_setup(_window: &mut Window, cx: &mut App) -> AnyView {
        let view = settings_offered_view(
            cx,
            connected_ai(
                AiState::Ready,
                "Claude Code",
                Some("2.1.348"),
                None,
                None,
                false,
            ),
            vec![claude_ready(), codex_standing(AiState::NotInstalled, None)],
            "claude",
            None,
            Some(settings_ai_choices(Some("opus"), Some("high"))),
        );
        cx.new(|_| SettingsScene { settings: view }).into()
    }

    fn settings_two_ais_sign_in(_window: &mut Window, cx: &mut App) -> AnyView {
        let view = settings_offered_view(
            cx,
            connected_ai(
                AiState::Ready,
                "Claude Code",
                Some("2.1.348"),
                None,
                None,
                false,
            ),
            vec![
                claude_ready(),
                codex_standing(AiState::NotSignedIn, Some("0.164.0")),
            ],
            "claude",
            None,
            Some(settings_ai_choices(Some("opus"), Some("high"))),
        );
        cx.new(|_| SettingsScene { settings: view }).into()
    }

    fn settings_two_ais_codex(_window: &mut Window, cx: &mut App) -> AnyView {
        let view = settings_offered_view(
            cx,
            setup_ai(
                AiState::NotSignedIn,
                "Codex",
                Some("0.164.0"),
                Some("codex login"),
            ),
            vec![
                claude_ready(),
                codex_standing(AiState::NotSignedIn, Some("0.164.0")),
            ],
            "codex",
            None,
            Some(settings_codex_choices(Some("gpt-5.6-luna"), Some("high"))),
        );
        cx.new(|_| SettingsScene { settings: view }).into()
    }

    fn settings_two_ais_picking(_window: &mut Window, cx: &mut App) -> AnyView {
        let view = settings_offered_view(
            cx,
            connected_ai(
                AiState::Ready,
                "Claude Code",
                Some("2.1.348"),
                None,
                None,
                false,
            ),
            vec![claude_ready(), codex_standing(AiState::NotInstalled, None)],
            "claude",
            Some("codex"),
            Some(settings_ai_choices(Some("opus"), Some("high"))),
        );
        cx.new(|_| SettingsScene { settings: view }).into()
    }

    fn settings_two_ais_small(_window: &mut Window, cx: &mut App) -> AnyView {
        let view = settings_offered_view(
            cx,
            connected_ai(
                AiState::Ready,
                "Claude Code",
                Some("2.1.348"),
                None,
                None,
                false,
            ),
            vec![claude_ready(), codex_standing(AiState::NotInstalled, None)],
            "claude",
            None,
            Some(settings_ai_choices(Some("opus"), Some("high"))),
        );
        cx.new(|_| SettingsScene { settings: view }).into()
    }

    mod controls {
        use super::*;
        use blank_ui::{DatePicker, FieldSize, LongTextInput, NumberField, TextStyles};

        const FIELD_WIDTH: f32 = 220.0;
        const NOTE_WIDTH: f32 = 360.0;

        fn room(cx: &App) -> gpui::Div {
            let colors = cx.theme().colors;
            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .p(px(24.0))
                .flex()
                .flex_col()
        }

        struct DateGallery {
            fields: Vec<(Entity<DatePicker>, &'static str)>,
        }

        impl Render for DateGallery {
            fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let colors = cx.theme().colors;
                room(cx)
                    .gap(px(12.0))
                    .children(self.fields.iter().map(|(field, label)| {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(16.0))
                            .child(div().w(px(FIELD_WIDTH)).child(field.clone()))
                            .child(div().text_meta().text_color(colors.soft).child(*label))
                    }))
            }
        }

        pub(super) fn date_gallery(window: &mut Window, cx: &mut App) -> AnyView {
            let chosen = cx.new(|cx| {
                DatePicker::new(window, cx)
                    .with_today("2026-12-20")
                    .with_day(Some("2026-12-24"))
            });
            let empty = cx.new(|cx| DatePicker::new(window, cx).with_today("2026-12-20"));
            let disabled = cx.new(|cx| {
                DatePicker::new(window, cx)
                    .with_today("2026-12-20")
                    .with_day(Some("2026-12-24"))
                    .disabled(true)
            });
            let compact = cx.new(|cx| {
                DatePicker::new(window, cx)
                    .with_today("2026-12-20")
                    .with_day(Some("2026-12-24"))
                    .with_size(FieldSize::Compact)
            });
            cx.new(|_| DateGallery {
                fields: vec![
                    (chosen, "Chosen day"),
                    (empty, "No day"),
                    (disabled, "Disabled"),
                    (compact, "Compact"),
                ],
            })
            .into()
        }

        struct DateOpenScene {
            picker: Entity<DatePicker>,
        }

        impl Render for DateOpenScene {
            fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                room(cx).child(div().w(px(FIELD_WIDTH)).child(self.picker.clone()))
            }
        }

        pub(super) fn date_open_scene(window: &mut Window, cx: &mut App) -> AnyView {
            let picker = cx.new(|cx| {
                DatePicker::new(window, cx)
                    .with_today("2026-12-20")
                    .with_day(Some("2026-12-24"))
                    .with_clearable(true)
            });
            picker.focus_handle(cx).focus(window, cx);
            cx.new(|_| DateOpenScene { picker }).into()
        }

        struct NumberGallery {
            fields: Vec<Entity<NumberField>>,
        }

        impl Render for NumberGallery {
            fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                room(cx).gap(px(8.0)).children(
                    self.fields
                        .iter()
                        .map(|field| div().w(px(FIELD_WIDTH)).child(field.clone())),
                )
            }
        }

        pub(super) fn number_gallery(window: &mut Window, cx: &mut App) -> AnyView {
            let number = cx.new(|cx| NumberField::new(window, cx).with_value(Some("12400")));
            let decimal = cx.new(|cx| NumberField::new(window, cx).with_value(Some("1200.5")));
            let money = cx.new(|cx| {
                NumberField::new(window, cx)
                    .money("£")
                    .with_value(Some("1200.5"))
            });
            let debt = cx.new(|cx| {
                NumberField::new(window, cx)
                    .money("£")
                    .with_value(Some("-1200.5"))
            });
            let percent = cx.new(|cx| {
                NumberField::new(window, cx)
                    .with_value(Some("12.5"))
                    .with_suffix("%")
            });
            let empty = cx.new(|cx| NumberField::new(window, cx).with_placeholder("Add an amount"));
            let disabled = cx.new(|cx| {
                NumberField::new(window, cx)
                    .with_value(Some("12400"))
                    .disabled(true)
            });
            let compact = cx.new(|cx| {
                NumberField::new(window, cx)
                    .with_value(Some("1200.5"))
                    .with_size(FieldSize::Compact)
            });
            cx.new(|_| NumberGallery {
                fields: vec![
                    number, decimal, money, debt, percent, empty, disabled, compact,
                ],
            })
            .into()
        }

        struct NumberTypingScene {
            field: Entity<NumberField>,
        }

        impl Render for NumberTypingScene {
            fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                room(cx).child(div().w(px(FIELD_WIDTH)).child(self.field.clone()))
            }
        }

        pub(super) fn number_typing_scene(window: &mut Window, cx: &mut App) -> AnyView {
            let field = cx.new(|cx| NumberField::new(window, cx).money("£"));
            field.focus_handle(cx).focus(window, cx);
            cx.new(|_| NumberTypingScene { field }).into()
        }

        struct LongTextGallery {
            fields: Vec<Entity<LongTextInput>>,
        }

        impl Render for LongTextGallery {
            fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                room(cx).gap(px(12.0)).children(
                    self.fields
                        .iter()
                        .map(|field| div().w(px(NOTE_WIDTH)).child(field.clone())),
                )
            }
        }

        pub(super) fn long_text_gallery(window: &mut Window, cx: &mut App) -> AnyView {
            let one = cx.new(|cx| LongTextInput::new(window, cx).with_text("Call back after 3 pm"));
            let three = cx.new(|cx| {
                LongTextInput::new(window, cx)
                    .with_text("Two tiles slipped\nQuote is ready\nto be sent")
            });
            let many = cx.new(|cx| {
                LongTextInput::new(window, cx).with_text(
                    "First note\nSecond note\nThird note\nFourth note\nFifth note\nSixth note\nSeventh note\nEighth note",
                )
            });
            cx.new(|_| LongTextGallery {
                fields: vec![one, three, many],
            })
            .into()
        }

        struct LongTextTypingScene {
            field: Entity<LongTextInput>,
        }

        impl Render for LongTextTypingScene {
            fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                room(cx).child(div().w(px(NOTE_WIDTH)).child(self.field.clone()))
            }
        }

        pub(super) fn long_text_typing_scene(window: &mut Window, cx: &mut App) -> AnyView {
            let field =
                cx.new(|cx| LongTextInput::new(window, cx).with_placeholder("Write a note"));
            field.focus_handle(cx).focus(window, cx);
            cx.new(|_| LongTextTypingScene { field }).into()
        }
    }

    /// Every icon in the Lucide home at 16 px with its name under it.
    fn icons_sheet(_window: &mut Window, cx: &mut App) -> AnyView {
        struct IconsSheet;

        impl Render for IconsSheet {
            fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let colors = cx.theme().colors;
                div()
                    .size_full()
                    .bg(colors.bg)
                    .text_color(colors.ink)
                    .font_family(UI_FONT)
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .font_features(ui_font_features())
                    .p(px(24.0))
                    .grid()
                    .grid_cols(6)
                    .gap(px(16.0))
                    .items_center()
                    .children(icons::ALL.iter().map(|icon| {
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(6.0))
                            .w(px(96.0))
                            .child(
                                gpui::svg()
                                    .data(icon.svg)
                                    .flex_none()
                                    .size(px(16.0))
                                    .text_color(colors.ink),
                            )
                            .child(div().text_meta().text_color(colors.soft).child(icon.name))
                    }))
            }
        }

        cx.new(|_| IconsSheet).into()
    }

    /// Opens the sample leads list with three toasts stacked above the bar.
    fn toasts_over_list(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("leads".to_string()), cx);
            view.list()
                .clone()
                .update(cx, |list, cx| list.show(sample_leads(), cx));
            view.show_toast(
                blank::attention::SAVED,
                ToastTone::Good,
                Some(blank::attention::ToastAction::Undo(7)),
                cx,
            );
            view.show_toast(
                blank::attention::waiting_words(3),
                ToastTone::Plain,
                Some(blank::attention::ToastAction::Show(42)),
                cx,
            );
            view.show_toast(
                "That value is not allowed here. Nothing was saved.",
                ToastTone::Bad,
                None,
                cx,
            );
        });
        view.into()
    }

    /// Today rows with exactly `count` rows that ask a person, for the Today badge pictures.
    fn today_with_asking(count: usize) -> Vec<TodayItem> {
        (1..=count as i64)
            .map(|id| TodayItem {
                id,
                state: ItemState::Waiting,
                name: format!("Row {id}"),
                about: None,
                meta: "Prepared just now".to_string(),
                plan: "Do the thing.".to_string(),
                done: None,
                amount: None,
                count: None,
                approved: None,
                refused: None,
                proof: None,
                step: None,
                for_good: false,
                at: None,
                again: false,
                tour: Vec::new(),
                email: None,
                lines: Vec::new(),
            })
            .collect()
    }

    /// A window whose Today mark has a badge for 3 rows that ask.
    fn today_badge_3(window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|cx| BlankWindow::new(sample_workspace(), today_with_asking(3), window, cx))
            .into()
    }

    /// A window whose Today mark has a badge for 120 rows that ask, shown as 99+.
    fn today_badge_120(window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|cx| BlankWindow::new(sample_workspace(), today_with_asking(120), window, cx))
            .into()
    }

    /// A bar reply for a turn that prepared a row, offering Review.
    fn reply_with_review(window: &mut Window, cx: &mut App) -> AnyView {
        let bar = cx.new(|cx| Bar::new(window, cx));
        bar.update(cx, |bar, cx| {
            bar.set_text("Which invoices are overdue?", cx);
            bar.set_done(REPLY_LINES, window, cx);
            bar.set_review(Some(42), cx);
        });
        cx.new(|_| BarReplyScene { bar }).into()
    }

    /// A bar reply for a turn that prepared nothing, without Review.
    fn reply_without_review(window: &mut Window, cx: &mut App) -> AnyView {
        let bar = cx.new(|cx| Bar::new(window, cx));
        bar.update(cx, |bar, cx| {
            bar.set_text("Which invoices are overdue?", cx);
            bar.set_done(REPLY_LINES, window, cx);
        });
        cx.new(|_| BarReplyScene { bar }).into()
    }

    /// The four working words in four bars, one under another.
    struct WorkingWordsScene {
        bars: Vec<Entity<Bar>>,
    }

    impl Render for WorkingWordsScene {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .children(self.bars.clone())
        }
    }

    /// Four working bars, one with each of the four running words.
    fn bar_working_words(window: &mut Window, cx: &mut App) -> AnyView {
        let mut bars = Vec::new();
        for (status, sent) in [
            (
                "Reading your workspace",
                "Show every lead that signed over $5,000 in the last twelve months, group them by town, and tell me which ones have not been called yet",
            ),
            ("Trying the change", "signed over $5,000"),
            ("Preparing it for Today", "signed over $5,000"),
            ("Thinking", "signed over $5,000"),
        ] {
            let bar = cx.new(|cx| Bar::new(window, cx));
            bar.update(cx, |bar, cx| {
                bar.set_text(sent, cx);
                bar.set_working(status, window, cx);
            });
            bars.push(bar);
        }
        cx.new(|_| WorkingWordsScene { bars }).into()
    }

    /// The first-run Build screen with `Reading your workspace` in its rail.
    fn first_run_build_reading(window: &mut Window, cx: &mut App) -> AnyView {
        blank_window_first_run(
            FirstRunStep::Build,
            FirstRunScreen::Build {
                rows: vec![first_run_rail_row(
                    FirstRunRowState::Working,
                    "Reading your workspace",
                )],
                foot: Some(first_run_foot(0.04, None, 7)),
                pane: PaneContent::NothingYet { working: true },
            },
            window,
            cx,
        )
    }

    /// One sample card's name, one quiet line and a short text at the right.
    type SampleCard = (String, String, String);

    /// One sample card written as plain words.
    type SampleTextCard<'a> = (&'a str, &'a str, &'a str);

    /// One sample column's name, its value and its cards.
    type SampleColumn<'a> = (&'a str, &'a str, &'a [SampleTextCard<'a>]);

    /// Builds a sample board block whose every card opens the `job` sheet and has a row key
    /// so that it can be moved.
    fn board_block(
        title: &str,
        columns: &[SampleColumn<'_>],
        with_move: bool,
    ) -> blank_core::Block {
        let owned = columns
            .iter()
            .map(|(name, value, cards)| {
                (
                    (*name).to_string(),
                    (*value).to_string(),
                    cards
                        .iter()
                        .map(|(card_name, detail, amount)| {
                            (
                                (*card_name).to_string(),
                                (*detail).to_string(),
                                (*amount).to_string(),
                            )
                        })
                        .collect::<Vec<SampleCard>>(),
                )
            })
            .collect::<Vec<(String, String, Vec<SampleCard>)>>();
        board_block_owned(title, &owned, with_move)
    }

    /// Builds a sample board block from owned columns of cards.
    fn board_block_owned(
        title: &str,
        columns: &[(String, String, Vec<SampleCard>)],
        with_move: bool,
    ) -> blank_core::Block {
        let mut column_texts = Vec::new();
        let mut number = 0usize;
        for (column_name, value, cards) in columns {
            let mut card_texts = Vec::new();
            for (name, detail, amount) in cards {
                number += 1;
                let row = format!(r#"{{"id": {number}}}"#);
                let key = number.to_string();
                card_texts.push(format!(
                    r#"{{"name": {name:?}, "detail": {detail:?}, "amount": {amount:?}, "sheet": "job", "key": {key:?}, "row": {row}}}"#
                ));
            }
            let cards = card_texts.join(", ");
            column_texts.push(format!(
                r#"{{"name": {column_name:?}, "value": {value:?}, "cards": [{cards}]}}"#
            ));
        }
        let columns = column_texts.join(", ");
        let move_text = if with_move {
            r#", "move": {"table": "jobs", "column": "stage"}"#
        } else {
            ""
        };
        let json = format!(
            r#"{{"kind": "board", "title": {title:?}, "columns": [{columns}]{move_text}}}"#
        );
        blank_core::Block::from_json(&json).expect("the sample board is a board block")
    }

    /// The first sample board: four columns of roofing jobs, with the move menu when
    /// `with_move` is set.
    fn sample_board(with_move: bool) -> blank_core::Block {
        board_block(
            "Jobs by stage",
            &[
                (
                    "Quoted",
                    "Quoted",
                    &[
                        ("Crestline Roof", "North slope replacement", "$18,600"),
                        ("Kestrel Foods", "Flat roof coating", "$9,400"),
                    ],
                ),
                (
                    "Scheduled",
                    "Scheduled",
                    &[("Harbor Plumbing", "Yearly inspection", "Dec 23")],
                ),
                (
                    "In progress",
                    "In progress",
                    &[
                        ("Bayside Freight", "Gutter repair", "$2,150"),
                        ("Marlow Bakery", "Skylight leak", "$1,380"),
                        ("Redwood Solar", "Panel mounts", "$6,900"),
                    ],
                ),
                (
                    "Done",
                    "Done",
                    &[("Northstar Co.", "Second inspection", "$725")],
                ),
            ],
            with_move,
        )
    }

    /// The scene view that shows a board block alone on the window background with 24
    /// around it, with the keyboard on the board when `focus` is set.
    struct BoardScene {
        /// The board view the scene shows.
        board: Entity<blank::board_view::BoardView>,
    }

    impl Render for BoardScene {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;
            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .p(px(24.0))
                .flex()
                .flex_col()
                .child(self.board.clone())
        }
    }

    /// Puts a board block on a scene's window background with 24 around it.
    fn board_scene(
        block: blank_core::Block,
        focus: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        let board = cx.new(|cx| blank::board_view::BoardView::new(block, cx));
        if focus {
            board.focus_handle(cx).focus(window, cx);
        }
        cx.new(|_| BoardScene { board }).into()
    }

    /// The first board.
    fn board_scene_main(_window: &mut Window, cx: &mut App) -> AnyView {
        board_scene(sample_board(true), false, _window, cx)
    }

    /// Eight columns where one holds thirty cards, so the board scrolls sideways and that
    /// column scrolls down.
    fn board_many_scene(_window: &mut Window, cx: &mut App) -> AnyView {
        let cards = |names: &[&str]| -> Vec<SampleCard> {
            names
                .iter()
                .map(|name| {
                    (
                        (*name).to_string(),
                        "Scheduled visit".to_string(),
                        "$1,200".to_string(),
                    )
                })
                .collect()
        };
        let jobs = (1..=30)
            .map(|number| {
                (
                    format!("Job {number}"),
                    "Scheduled visit".to_string(),
                    "$1,200".to_string(),
                )
            })
            .collect::<Vec<SampleCard>>();
        let columns = vec![
            (
                "Lead".to_string(),
                "Lead".to_string(),
                cards(&["Alder & Finch Dental", "Summit HVAC"]),
            ),
            (
                "Quoted".to_string(),
                "Quoted".to_string(),
                cards(&["Crestline Roof", "Kestrel Foods"]),
            ),
            (
                "Signed".to_string(),
                "Signed".to_string(),
                cards(&["Harbor Plumbing", "Marlow Bakery"]),
            ),
            (
                "Scheduled".to_string(),
                "Scheduled".to_string(),
                cards(&["Northstar Co.", "Bayside Freight"]),
            ),
            ("In progress".to_string(), "In progress".to_string(), jobs),
            (
                "Inspection".to_string(),
                "Inspection".to_string(),
                cards(&["Redwood Solar", "Ironwood Storage"]),
            ),
            (
                "Invoiced".to_string(),
                "Invoiced".to_string(),
                cards(&["Vanguard Cold Storage", "Harbor Plumbing"]),
            ),
            (
                "Paid".to_string(),
                "Paid".to_string(),
                cards(&["Northstar Co.", "Kestrel Foods"]),
            ),
        ];
        let block = board_block_owned("Jobs by stage", &columns, true);
        board_scene(block, false, _window, cx)
    }

    /// Three columns with long names, one card that wraps and cuts to two lines, and one
    /// card with a name only.
    fn board_long_names_scene(_window: &mut Window, cx: &mut App) -> AnyView {
        let block = board_block(
            "Jobs by stage",
            &[
                (
                    "Waiting for the customer to answer the second reminder",
                    "Waiting",
                    &[(
                        "Replace the whole north slope and both dormers after the storm of 14 September, including the ridge tiles",
                        "Crestline Roof asked for the revised quote and a start date in the new year",
                        "$18,600 plus $2,400 for access",
                    )],
                ),
                ("Quoted", "Quoted", &[("Kestrel Foods", "", "")]),
                (
                    "Done",
                    "Done",
                    &[("Northstar Co.", "Second inspection", "$725")],
                ),
            ],
            true,
        );
        board_scene(block, false, _window, cx)
    }

    /// Three columns, the middle one empty.
    fn board_empty_column_scene(_window: &mut Window, cx: &mut App) -> AnyView {
        let block = board_block(
            "Jobs by stage",
            &[
                (
                    "Quoted",
                    "Quoted",
                    &[
                        ("Crestline Roof", "North slope replacement", "$18,600"),
                        ("Kestrel Foods", "Flat roof coating", "$9,400"),
                    ],
                ),
                ("Scheduled", "Scheduled", &[]),
                (
                    "Done",
                    "Done",
                    &[("Northstar Co.", "Second inspection", "$725")],
                ),
            ],
            true,
        );
        board_scene(block, false, _window, cx)
    }

    /// A board without `move`, so its cards have no marks.
    fn board_no_move_scene(_window: &mut Window, cx: &mut App) -> AnyView {
        let block = board_block(
            "Jobs by stage",
            &[
                (
                    "Quoted",
                    "Quoted",
                    &[
                        ("Crestline Roof", "North slope replacement", "$18,600"),
                        ("Kestrel Foods", "Flat roof coating", "$9,400"),
                    ],
                ),
                (
                    "Scheduled",
                    "Scheduled",
                    &[("Harbor Plumbing", "Yearly inspection", "Dec 23")],
                ),
                (
                    "Done",
                    "Done",
                    &[("Northstar Co.", "Second inspection", "$725")],
                ),
            ],
            false,
        );
        board_scene(block, false, _window, cx)
    }

    /// A board with no columns.
    fn board_no_columns_scene(_window: &mut Window, cx: &mut App) -> AnyView {
        let block = board_block("Jobs by stage", &[], true);
        board_scene(block, false, _window, cx)
    }

    /// The first board with the keyboard on it, for the key pictures.
    fn board_keys_scene(window: &mut Window, cx: &mut App) -> AnyView {
        board_scene(sample_board(true), true, window, cx)
    }

    struct CalendarScene {
        calendar: Entity<blank::calendar_view::CalendarView>,
    }

    impl Render for CalendarScene {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;

            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .p(px(24.0))
                .child(self.calendar.clone())
        }
    }

    /// One item of a calendar block picture: its day, name, detail and the sheet it opens.
    fn calendar_item(day: &str, name: &str, detail: &str, key: &str) -> blank_core::CalendarItem {
        blank_core::CalendarItem {
            day: day.to_string(),
            end: None,
            name: name.to_string(),
            detail: detail.to_string(),
            sheet: Some("job".to_string()),
            key: Some(key.to_string()),
            row: None,
        }
    }

    /// The items of the `Visits and due dates` calendar picture.
    fn calendar_busy_items() -> Vec<blank_core::CalendarItem> {
        vec![
            calendar_item(
                "2026-12-03",
                "Kestrel Foods inspection",
                "Site visit, 9:00",
                "1",
            ),
            calendar_item("2026-12-14", "Marlow Bakery skylight", "Leak repair", "2"),
            calendar_item("2026-12-14", "Invoice 1039 due", "£725", "3"),
            calendar_item("2026-12-20", "Crew meeting", "Monday morning", "4"),
            calendar_item(
                "2026-12-22",
                "Crestline Roof quote call",
                "Call Tom at 11:00",
                "5",
            ),
            calendar_item(
                "2026-12-23",
                "Harbor Plumbing inspection",
                "North wing",
                "6",
            ),
            calendar_item(
                "2026-12-23",
                "Bayside Freight gutter repair",
                "East warehouse",
                "7",
            ),
            calendar_item(
                "2026-12-23",
                "Northstar Co. invoice 1041 due",
                "£2,400",
                "8",
            ),
            calendar_item(
                "2026-12-23",
                "Redwood Solar panel mounts",
                "Roof check",
                "9",
            ),
            calendar_item("2026-12-23", "Summit HVAC site visit", "Plant room", "10"),
            calendar_item("2026-12-23", "Ironwood Storage quote", "Follow up", "11"),
            calendar_item(
                "2026-12-24",
                "Alder & Finch Dental roof check for the yearly plan, second visit",
                "Confirm access",
                "12",
            ),
            calendar_item("2026-12-31", "Year-end invoices", "Send reminders", "13"),
        ]
    }

    /// A calendar block with `title` and `items`.
    fn calendar_block(title: &str, items: Vec<blank_core::CalendarItem>) -> blank_core::Block {
        blank_core::Block::Calendar {
            title: title.to_string(),
            items,
        }
    }

    /// A calendar view of `block` with today written `today`, told to take the keyboard when
    /// `focused` is true, with adding and moving turned on as given.
    fn calendar_scene_with(
        block: blank_core::Block,
        today: &str,
        focused: bool,
        add: bool,
        move_items: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        let today = today.to_string();
        let calendar = cx.new(move |cx| {
            let mut calendar = blank::calendar_view::CalendarView::new(&block, &today, cx);
            calendar.set_add_enabled(add, cx);
            calendar.set_move_enabled(move_items, cx);
            calendar
        });
        if focused {
            calendar.focus_handle(cx).focus(window, cx);
        }
        cx.new(|_| CalendarScene { calendar }).into()
    }

    /// A calendar view of `block` with today written `today`, told to take the keyboard when
    /// `focused` is true.
    fn calendar_scene(
        block: blank_core::Block,
        today: &str,
        focused: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        calendar_scene_with(block, today, focused, false, false, window, cx)
    }

    fn calendar_busy(window: &mut Window, cx: &mut App) -> AnyView {
        calendar_scene(
            calendar_block("Visits and due dates", calendar_busy_items()),
            "2026-12-20",
            false,
            window,
            cx,
        )
    }

    /// The items of the `Visits and due dates` pictures when each may be moved to a day.
    fn calendar_movable_items() -> Vec<blank_core::CalendarItem> {
        calendar_busy_items()
            .into_iter()
            .map(|mut item| {
                let key = item.key.clone().unwrap_or_default();
                item.row = Some(parse_json(&format!(r#"{{"id":{key}}}"#)).expect("a row key"));
                item
            })
            .collect()
    }

    fn calendar_move(window: &mut Window, cx: &mut App) -> AnyView {
        calendar_scene_with(
            calendar_block("Visits and due dates", calendar_movable_items()),
            "2026-12-20",
            false,
            false,
            true,
            window,
            cx,
        )
    }

    fn calendar_add_hover(window: &mut Window, cx: &mut App) -> AnyView {
        calendar_scene_with(
            calendar_block("Visits and due dates", calendar_busy_items()),
            "2026-12-20",
            false,
            true,
            false,
            window,
            cx,
        )
    }

    fn calendar_add_open(window: &mut Window, cx: &mut App) -> AnyView {
        calendar_scene_with(
            calendar_block("Visits and due dates", calendar_busy_items()),
            "2026-12-20",
            true,
            true,
            false,
            window,
            cx,
        )
    }

    fn calendar_day_open(window: &mut Window, cx: &mut App) -> AnyView {
        calendar_scene(
            calendar_block("Visits and due dates", calendar_busy_items()),
            "2026-12-20",
            true,
            window,
            cx,
        )
    }

    fn calendar_day_empty(window: &mut Window, cx: &mut App) -> AnyView {
        calendar_scene(
            calendar_block("Visits and due dates", calendar_busy_items()),
            "2026-12-20",
            true,
            window,
            cx,
        )
    }

    fn calendar_empty(window: &mut Window, cx: &mut App) -> AnyView {
        calendar_scene(
            calendar_block("Deliveries", Vec::new()),
            "2026-12-20",
            false,
            window,
            cx,
        )
    }

    /// The items of the `Visits and due dates` picture when its month is November 2026.
    fn calendar_six_weeks_items() -> Vec<blank_core::CalendarItem> {
        let mut items = calendar_busy_items();
        items.push(calendar_item(
            "2026-11-05",
            "Northgate School gutter clean",
            "Main hall roof",
            "14",
        ));
        items.push(calendar_item(
            "2026-11-27",
            "Bayside Freight site survey",
            "East warehouse",
            "15",
        ));
        items
    }

    fn calendar_six_weeks(window: &mut Window, cx: &mut App) -> AnyView {
        calendar_scene(
            calendar_block("Visits and due dates", calendar_six_weeks_items()),
            "2026-11-15",
            false,
            window,
            cx,
        )
    }

    fn calendar_next_month(window: &mut Window, cx: &mut App) -> AnyView {
        calendar_scene(
            calendar_block("Visits and due dates", calendar_busy_items()),
            "2026-12-20",
            true,
            window,
            cx,
        )
    }

    fn calendar_narrow(window: &mut Window, cx: &mut App) -> AnyView {
        calendar_scene(
            calendar_block("Visits and due dates", calendar_busy_items()),
            "2026-12-20",
            false,
            window,
            cx,
        )
    }

    /// The items of the month pictures with bars: one began before the grid, one runs
    /// over a weekend into the next week, and two share days.
    fn calendar_bar_items() -> Vec<blank_core::CalendarItem> {
        let bar = |day: &str, end: &str, name: &str, detail: &str, key: &str| {
            let mut item = calendar_item(day, name, detail, key);
            item.end = Some(end.to_string());
            item
        };
        vec![
            bar(
                "2026-11-25",
                "2026-12-02",
                "Harbor Plumbing yearly inspection",
                "North wing",
                "t4-1",
            ),
            bar(
                "2026-12-09",
                "2026-12-15",
                "Crestline Roof north slope",
                "Crew of three",
                "t4-2",
            ),
            bar(
                "2026-12-14",
                "2026-12-18",
                "Bayside Freight gutter run",
                "East warehouse",
                "t4-3",
            ),
            calendar_item(
                "2026-12-04",
                "Kestrel Foods inspection",
                "Site visit, 9:00",
                "t4-4",
            ),
            calendar_item("2026-12-09", "Invoice 1039 due", "£725", "t4-5"),
            calendar_item(
                "2026-12-15",
                "Crestline Roof site check",
                "Confirm access",
                "t4-6",
            ),
            calendar_item("2026-12-17", "Summit HVAC site visit", "Plant room", "t4-7"),
            calendar_item(
                "2026-12-23",
                "Northstar Co. invoice 1041 due",
                "£2,400",
                "t4-8",
            ),
        ]
    }

    fn calendar_bars(window: &mut Window, cx: &mut App) -> AnyView {
        calendar_scene(
            calendar_block("Visits and due dates", calendar_bar_items()),
            "2026-12-20",
            false,
            window,
            cx,
        )
    }

    fn calendar_bars_keys(window: &mut Window, cx: &mut App) -> AnyView {
        calendar_scene(
            calendar_block("Visits and due dates", calendar_bar_items()),
            "2026-12-20",
            true,
            window,
            cx,
        )
    }

    /// The bar items with a table row behind each, so they may be dragged.
    fn calendar_bar_movable_items() -> Vec<blank_core::CalendarItem> {
        calendar_bar_items()
            .into_iter()
            .map(|mut item| {
                let key = item.key.clone().unwrap_or_default();
                item.row = Some(parse_json(&format!(r#"{{"id":"{key}"}}"#)).expect("a row key"));
                item
            })
            .collect()
    }

    fn calendar_bars_move(window: &mut Window, cx: &mut App) -> AnyView {
        calendar_scene_with(
            calendar_block("Visits and due dates", calendar_bar_movable_items()),
            "2026-12-20",
            false,
            false,
            true,
            window,
            cx,
        )
    }

    fn calendar_bars_more(window: &mut Window, cx: &mut App) -> AnyView {
        let mut items = calendar_bar_items();
        for (key, name, detail) in [
            ("t4-9", "Alder & Finch Dental roof check", "Second visit"),
            ("t4-10", "Ironwood Storage quote", "Follow up"),
            ("t4-11", "Redwood Solar panel mounts", "Roof check"),
        ] {
            items.push(calendar_item("2026-12-15", name, detail, key));
        }
        calendar_scene(
            calendar_block("Visits and due dates", items),
            "2026-12-20",
            false,
            window,
            cx,
        )
    }

    struct WeekScene {
        week: Entity<blank::week_view::WeekView>,
    }

    impl Render for WeekScene {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;
            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .p(px(24.0))
                .child(self.week.clone())
        }
    }

    /// How a picture builds its week.
    struct WeekSetup {
        items: Vec<blank::week_view::WeekItem>,
        today: &'static str,
        now: Option<u16>,
        add: bool,
        move_items: bool,
        stretch: bool,
        show: Option<&'static str>,
    }

    /// A week view in a window, with its settings and a fixed now time.
    fn week_scene(setup: WeekSetup, _window: &mut Window, cx: &mut App) -> AnyView {
        let week = cx.new(move |cx| {
            let mut week = blank::week_view::WeekView::new(setup.today, setup.items, cx);
            if let Some(now) = setup.now {
                week.set_now(now, cx);
            }
            if let Some(day) = setup.show {
                week.show_week(day, cx);
            }
            week.set_add_enabled(setup.add, cx);
            week.set_move_enabled(setup.move_items, cx);
            week.set_stretch_enabled(setup.stretch, cx);
            week
        });
        cx.new(|_| WeekScene { week }).into()
    }

    /// One timed item of a week picture, with a row key and a sheet it opens.
    fn week_item(
        day: &str,
        minute: u16,
        name: &str,
        detail: &str,
        key: &str,
    ) -> blank::week_view::WeekItem {
        blank::week_view::WeekItem {
            row: Some(parse_json(&format!(r#"{{"id":{key}}}"#)).expect("a row key")),
            name: name.to_string(),
            detail: detail.to_string(),
            day: day.to_string(),
            minute: Some(minute),
            time: None,
            end_day: None,
            end_minute: None,
            opens: Some(SheetRef {
                kind: "job".to_string(),
                key: key.to_string(),
            }),
        }
    }

    /// One all-day bar of a week picture, from `day` through `end_day`.
    fn week_bar(
        day: &str,
        end_day: &str,
        name: &str,
        detail: &str,
        key: &str,
    ) -> blank::week_view::WeekItem {
        let mut item = week_item(day, 0, name, detail, key);
        item.minute = None;
        item.end_day = Some(end_day.to_string());
        item
    }

    /// Gives a week item an end on the same day.
    fn week_until(
        mut item: blank::week_view::WeekItem,
        day: &str,
        minute: u16,
    ) -> blank::week_view::WeekItem {
        item.end_day = Some(day.to_string());
        item.end_minute = Some(minute);
        item
    }

    /// The items of the week pictures, with overlaps and two all-day bars.
    fn week_main_items() -> Vec<blank::week_view::WeekItem> {
        vec![
            week_item("2026-12-21", 480, "Crestline Roof", "Site visit", "1"),
            week_item("2026-12-21", 840, "Harbor Plumbing", "Inspection", "2"),
            week_until(
                week_item("2026-12-22", 780, "Marlow Bakery", "Skylight visit", "3"),
                "2026-12-22",
                870,
            ),
            week_until(
                week_item("2026-12-22", 810, "Bayside Freight", "Gutter repair", "4"),
                "2026-12-22",
                900,
            ),
            week_item("2026-12-22", 840, "Redwood Solar", "Panel mounts", "5"),
            week_item("2026-12-23", 552, "Kestrel Foods", "Inspection", "6"),
            week_item("2026-12-23", 945, "Ironwood Storage", "Quote call", "7"),
            week_item("2026-12-24", 660, "Northstar Co.", "Invoice 1041", "8"),
            week_item("2026-12-25", 570, "Alder & Finch", "Roof check", "9"),
            week_bar(
                "2026-12-18",
                "2026-12-22",
                "Northgate School",
                "Gutter clean",
                "10",
            ),
            week_bar(
                "2026-12-22",
                "2026-12-24",
                "Year-end stock check",
                "All depots",
                "11",
            ),
        ]
    }

    fn week_main(window: &mut Window, cx: &mut App) -> AnyView {
        week_scene(
            WeekSetup {
                items: week_main_items(),
                today: "2026-12-23",
                now: Some(630),
                add: false,
                move_items: false,
                stretch: false,
                show: None,
            },
            window,
            cx,
        )
    }

    fn week_add_hover(window: &mut Window, cx: &mut App) -> AnyView {
        week_scene(
            WeekSetup {
                items: week_main_items(),
                today: "2026-12-23",
                now: Some(630),
                add: true,
                move_items: false,
                stretch: false,
                show: None,
            },
            window,
            cx,
        )
    }

    fn week_empty(window: &mut Window, cx: &mut App) -> AnyView {
        week_scene(
            WeekSetup {
                items: Vec::new(),
                today: "2026-12-23",
                now: None,
                add: false,
                move_items: false,
                stretch: false,
                show: Some("2027-01-11"),
            },
            window,
            cx,
        )
    }

    fn week_narrow(window: &mut Window, cx: &mut App) -> AnyView {
        week_scene(
            WeekSetup {
                items: week_main_items(),
                today: "2026-12-23",
                now: Some(630),
                add: false,
                move_items: false,
                stretch: false,
                show: None,
            },
            window,
            cx,
        )
    }

    fn week_move(window: &mut Window, cx: &mut App) -> AnyView {
        week_scene(
            WeekSetup {
                items: week_main_items(),
                today: "2026-12-23",
                now: Some(630),
                add: false,
                move_items: true,
                stretch: false,
                show: None,
            },
            window,
            cx,
        )
    }

    fn week_stretch(window: &mut Window, cx: &mut App) -> AnyView {
        week_scene(
            WeekSetup {
                items: week_main_items(),
                today: "2026-12-23",
                now: Some(630),
                add: false,
                move_items: true,
                stretch: true,
                show: None,
            },
            window,
            cx,
        )
    }

    /// The forty items of the busy week picture, eight overlapping on Wednesday.
    fn week_busy_items() -> Vec<blank::week_view::WeekItem> {
        let mut items = Vec::new();
        for index in 0..8 {
            let key = (index + 1).to_string();
            let name = format!("Crew job {}", index + 1);
            items.push(week_item("2026-12-23", 780, &name, "Site visit", &key));
        }
        let days = [
            "2026-12-21",
            "2026-12-22",
            "2026-12-23",
            "2026-12-24",
            "2026-12-25",
            "2026-12-26",
            "2026-12-27",
        ];
        let names = [
            "Marlow Bakery",
            "Crestline Roof",
            "Redwood Solar",
            "Harbor Plumbing",
        ];
        for index in 0..32 {
            let key = (index + 9).to_string();
            let day = days[index % days.len()];
            let hour = 8 + ((index / days.len()) as u16) * 2;
            let minute = hour * 60 + ((index % 4) as u16) * 15;
            let name = format!("{} {}", names[index % names.len()], index + 1);
            items.push(week_item(day, minute, &name, "On site", &key));
        }
        items
    }

    fn week_busy(window: &mut Window, cx: &mut App) -> AnyView {
        week_scene(
            WeekSetup {
                items: week_busy_items(),
                today: "2026-12-23",
                now: Some(630),
                add: false,
                move_items: false,
                stretch: false,
                show: None,
            },
            window,
            cx,
        )
    }

    /// The sample workspace with an Overview page after Today and before its lists.
    fn overview_workspace() -> Workspace {
        let mut workspace = sample_workspace();
        workspace.pages = vec![blank_core::PageSummary {
            id: "overview".to_string(),
            name: "Overview".to_string(),
            group: None,
            order: None,
        }];
        workspace
    }

    /// A window without a store on the sample workspace's Overview page.
    fn overview_window(window: &mut Window, cx: &mut App) -> Entity<BlankWindow> {
        let view = cx.new(|cx| BlankWindow::new(overview_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::Page("overview".to_string()), cx);
        });
        view
    }

    /// The Overview page shown in the page pictures.
    fn sample_overview_page() -> blank_core::Page {
        let built = r#"{
          "rows": [
            [
              {"kind":"number","label":"Open jobs","value":"12"},
              {"kind":"number","label":"Unpaid","value":"$8,450","note":"3 invoices overdue","tone":"bad"},
              {"kind":"number","label":"Won this month","value":"$48,200","note":"$6,100 more than November","tone":"good"},
              {"kind":"number","label":"Leads waiting","value":"5","opens":{"list":"leads"}}
            ],
            [
              {"kind":"chart","shape":"bar","title":"Jobs by month","labels":["Sep","Oct","Nov","Dec"],
               "series":[{"name":"Started","values":[6,9,7,11]},{"name":"Finished","values":[5,8,8,6]}]},
              {"kind":"chart","shape":"share","title":"Jobs by stage","labels":["Quoted","Scheduled","In progress","Done"],
               "series":[{"name":"Jobs","values":[7,4,5,18]}]}
            ],
            [
              {"kind":"chart","shape":"line","title":"Money in and out","labels":["Jul","Aug","Sep","Oct","Nov","Dec"],
               "series":[{"name":"In","values":[18200,21400,17600,24800,26100,48200]},
                         {"name":"Out","values":[15900,16200,18400,19100,20600,22300]}],
               "format":"FM$999,990"},
              {"kind":"rows","title":"Due this week","rows":[
                 {"name":"Crestline Roof","detail":"North slope quote","amount":"Dec 22","sheet":"job","key":"17"},
                 {"name":"Harbor Plumbing","detail":"Yearly inspection","amount":"Dec 23","sheet":"job","key":"18"},
                 {"name":"Northstar Co.","detail":"Invoice 1041","amount":"$725","sheet":"invoice","key":"1041"},
                 {"name":"Bayside Freight","detail":"Gutter repair","amount":"Dec 24","sheet":"job","key":"19"}
              ]}
            ],
            [
              {"kind":"text","heading":"This week","body":"Two crews are out until Wednesday. Quotes sent after Thursday start in January."}
            ]
          ]
        }"#;
        blank_core::Page::from_json(built).expect("the sample overview page reads")
    }

    fn page_overview(window: &mut Window, cx: &mut App) -> AnyView {
        let view = overview_window(window, cx);
        view.update(cx, |view, cx| {
            view.page()
                .clone()
                .update(cx, |page, cx| page.show(sample_overview_page(), cx));
        });
        view.into()
    }

    /// The Overview page with its clickable number tile, with the keyboard on the window,
    /// for key scenes.
    fn page_number_tile_keys(window: &mut Window, cx: &mut App) -> AnyView {
        let view = overview_window(window, cx);
        view.update(cx, |view, cx| {
            view.page()
                .clone()
                .update(cx, |page, cx| page.show(sample_overview_page(), cx));
            view.focus_handle(cx).focus(window, cx);
        });
        view.into()
    }

    /// The page with a board, a calendar and an action, with the keyboard on the window,
    /// for key scenes.
    fn page_board_keys_scene(window: &mut Window, cx: &mut App) -> AnyView {
        let view = overview_window(window, cx);
        view.update(cx, |view, cx| {
            view.page().clone().update(cx, |page, cx| {
                page.show_on_day(sample_board_calendar_action_page(), Some("2026-12-20"), cx)
            });
            view.focus_handle(cx).focus(window, cx);
        });
        view.into()
    }

    /// The page shown in the page-progress picture.
    fn sample_progress_page() -> blank_core::Page {
        let built = r#"{
          "rows": [[
            {"kind":"progress","label":"North slope replacement","done":3,"of":8},
            {"kind":"progress","label":"Yearly inspections","done":14,"of":14,"note":"Finished Dec 18"},
            {"kind":"rows","title":"Waiting on customers","rows":[]}
          ]]
        }"#;
        blank_core::Page::from_json(built).expect("the sample progress page reads")
    }

    fn page_progress(window: &mut Window, cx: &mut App) -> AnyView {
        let view = overview_window(window, cx);
        view.update(cx, |view, cx| {
            view.page()
                .clone()
                .update(cx, |page, cx| page.show(sample_progress_page(), cx));
        });
        view.into()
    }

    /// The page shown in the page-board-calendar-action picture.
    fn sample_board_calendar_action_page() -> blank_core::Page {
        blank_core::Page {
            rows: vec![vec![
                sample_board(true),
                calendar_block("Visits and due dates", calendar_busy_items()),
                blank_core::Block::Action {
                    label: "Add a lead".to_string(),
                    act: "add_lead".to_string(),
                    email: None,
                    whatsapp: None,
                    ask: Vec::new(),
                },
            ]],
            layout: Vec::new(),
        }
    }

    fn page_board_calendar_action(window: &mut Window, cx: &mut App) -> AnyView {
        let view = overview_window(window, cx);
        view.update(cx, |view, cx| {
            view.page().clone().update(cx, |page, cx| {
                page.show_on_day(sample_board_calendar_action_page(), Some("2026-12-20"), cx)
            });
        });
        view.into()
    }

    /// The page shown in the page-arranged pictures: a narrow figure beside a wide chart
    /// and a short list, with a tall board under them.
    fn sample_arranged_page() -> blank_core::Page {
        let built = r#"{
          "rows": [
            [
              {"kind":"number","label":"Unpaid","value":"$8,450","note":"3 invoices overdue","tone":"bad","width":200},
              {"kind":"chart","shape":"bar","title":"Jobs by month","grow":3,"height":260,
               "labels":["Sep","Oct","Nov","Dec"],
               "series":[{"name":"Started","values":[6,9,7,11]},{"name":"Finished","values":[5,8,8,6]}]},
              {"kind":"rows","title":"Due this week","grow":1,"max_rows":3,"rows":[
                 {"name":"Crestline Roof","detail":"North slope quote","amount":"Dec 22","sheet":"job","key":"17"},
                 {"name":"Harbor Plumbing","detail":"Yearly inspection","amount":"Dec 23","sheet":"job","key":"18"},
                 {"name":"Northstar Co.","detail":"Invoice 1041","amount":"$725","sheet":"invoice","key":"1041"},
                 {"name":"Bayside Freight","detail":"Gutter repair","amount":"Dec 24","sheet":"job","key":"19"}
              ]}
            ],
            [
              {"kind":"board","title":"Jobs by stage","height":470,"column_width":230,"columns":[
                 {"name":"Quoted","value":"Quoted","cards":[
                    {"name":"Crestline Roof","detail":"North slope replacement","amount":"$18,600","sheet":"job","key":"31","row":{"id":31}},
                    {"name":"Kestrel Foods","detail":"Flat roof coating","amount":"$9,400","sheet":"job","key":"32","row":{"id":32}}
                 ]},
                 {"name":"Scheduled","value":"Scheduled","cards":[
                    {"name":"Harbor Plumbing","detail":"Yearly inspection","amount":"Dec 23","sheet":"job","key":"33","row":{"id":33}}
                 ]},
                 {"name":"In progress","value":"In progress","cards":[
                    {"name":"Alder & Finch Dental","detail":"Skylight seals","amount":"$3,800","sheet":"job","key":"34","row":{"id":34}}
                 ]},
                 {"name":"Done","value":"Done","cards":[]}
              ]}
            ]
          ]
        }"#;
        blank_core::Page::from_json(built).expect("the sample arranged page reads")
    }

    fn page_arranged(window: &mut Window, cx: &mut App) -> AnyView {
        let view = overview_window(window, cx);
        view.update(cx, |view, cx| {
            view.page()
                .clone()
                .update(cx, |page, cx| page.show(sample_arranged_page(), cx));
        });
        view.into()
    }

    fn page_empty(window: &mut Window, cx: &mut App) -> AnyView {
        let view = overview_window(window, cx);
        view.update(cx, |view, cx| {
            view.page()
                .clone()
                .update(cx, |page, cx| page.show(blank_core::Page::default(), cx));
        });
        view.into()
    }

    fn page_not_shown(window: &mut Window, cx: &mut App) -> AnyView {
        let view = overview_window(window, cx);
        view.update(cx, |view, cx| {
            view.page().clone().update(cx, |page, cx| page.fail(cx));
        });
        view.into()
    }

    fn page_opening(window: &mut Window, cx: &mut App) -> AnyView {
        overview_window(window, cx).into()
    }

    /// The page shown in the chart-period pictures: a bar chart with three periods and
    /// a line chart with two beside a line chart without any.
    fn sample_chart_periods_page() -> blank_core::Page {
        let built = r#"{
          "rows": [
            [
              {"kind":"chart","shape":"bar","title":"Jobs by month","periods":[
                 {"name":"This year","labels":["Sep","Oct","Nov","Dec"],"series":[{"name":"Started","values":[6,9,7,11]},{"name":"Finished","values":[5,8,8,6]}]},
                 {"name":"Last year","labels":["Sep","Oct","Nov","Dec"],"series":[{"name":"Started","values":[4,7,9,8]},{"name":"Finished","values":[3,6,7,7]}]},
                 {"name":"Two years ago","labels":["Sep","Oct","Nov","Dec"],"series":[{"name":"Started","values":[5,5,8,10]},{"name":"Finished","values":[4,5,6,9]}]}
              ]}
            ],
            [
              {"kind":"chart","shape":"line","title":"Money in and out","periods":[
                 {"name":"This year","labels":["Jul","Aug","Sep","Oct","Nov","Dec"],
                  "series":[{"name":"In","values":[8200,9100,7600,10400,11800,12400]}]},
                 {"name":"Last year","labels":["Jul","Aug","Sep","Oct","Nov","Dec"],
                  "series":[{"name":"In","values":[7300,7800,8100,9200,10100,10900]}]}
              ]},
              {"kind":"chart","shape":"line","title":"Cash balance",
               "labels":["Jul","Aug","Sep","Oct","Nov","Dec"],
               "series":[{"name":"Balance","values":[4200,5100,4800,5900,6400,7100]}]}
            ]
          ]
        }"#;
        blank_core::Page::from_json(built).expect("the sample chart periods page reads")
    }

    fn page_chart_periods(window: &mut Window, cx: &mut App) -> AnyView {
        let view = overview_window(window, cx);
        view.update(cx, |view, cx| {
            view.page()
                .clone()
                .update(cx, |page, cx| page.show(sample_chart_periods_page(), cx));
        });
        view.into()
    }

    fn page_chart_periods_third(window: &mut Window, cx: &mut App) -> AnyView {
        let view = overview_window(window, cx);
        view.update(cx, |view, cx| {
            view.page().clone().update(cx, |page, cx| {
                page.show(sample_chart_periods_page(), cx);
                page.choose_period_for_scene(0, "Two years ago", cx);
            });
        });
        view.into()
    }

    /// The page shown in the chart-title picture: a chart whose title opens the jobs list.
    fn sample_chart_title_page() -> blank_core::Page {
        let built = r#"{
          "rows": [[
            {"kind":"chart","shape":"bar","title":"Jobs by month","opens":{"list":"jobs"},
             "labels":["Sep","Oct","Nov","Dec"],
             "series":[{"name":"Started","values":[6,9,7,11]},{"name":"Finished","values":[5,8,8,6]}]}
          ]]
        }"#;
        blank_core::Page::from_json(built).expect("the sample chart title page reads")
    }

    fn page_chart_title(window: &mut Window, cx: &mut App) -> AnyView {
        let view = overview_window(window, cx);
        view.update(cx, |view, cx| {
            view.page()
                .clone()
                .update(cx, |page, cx| page.show(sample_chart_title_page(), cx));
        });
        view.into()
    }

    /// The page shown in the narrow chart picture: a 240 px chart whose period switch
    /// does not fit beside its title.
    fn sample_narrow_chart_page() -> blank_core::Page {
        let built = r#"{
          "rows": [[
            {"kind":"chart","shape":"bar","title":"Jobs by month","width":240,"periods":[
               {"name":"This year","labels":["Sep","Oct","Nov","Dec"],
                "series":[{"name":"Started","values":[6,9,7,11]},{"name":"Finished","values":[5,8,8,6]}]},
               {"name":"Last year","labels":["Sep","Oct","Nov","Dec"],
                "series":[{"name":"Started","values":[4,7,9,8]},{"name":"Finished","values":[3,6,7,7]}]}
            ]}
          ]]
        }"#;
        blank_core::Page::from_json(built).expect("the sample narrow chart page reads")
    }

    fn page_chart_narrow(window: &mut Window, cx: &mut App) -> AnyView {
        let view = overview_window(window, cx);
        view.update(cx, |view, cx| {
            view.page()
                .clone()
                .update(cx, |page, cx| page.show(sample_narrow_chart_page(), cx));
        });
        view.into()
    }

    fn chart_page_from(
        built: &str,
        period: Option<&str>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        let view = overview_window(window, cx);
        let page = blank_core::Page::from_json(built).expect("the chart picture page reads");
        view.update(cx, |view, cx| {
            view.page().clone().update(cx, |shown, cx| {
                shown.show(page, cx);
                if let Some(name) = period {
                    shown.choose_period_for_scene(0, name, cx);
                }
            });
        });
        view.into()
    }

    const CG_STACKED_PERIODS: &str = r#"{"rows":[[
      {"kind":"chart","shape":"bar","title":"Money in by month","stacked":true,
       "format":"FM$999,990","periods":[
        {"name":"This year","labels":["Sep","Oct","Nov","Dec"],
         "series":[{"name":"Paid","values":[6200,9100,7300,11500],"color":"blue"},{"name":"Unpaid","values":[3400,2100,4600,3200],"color":"amber"}]},
        {"name":"Last year","labels":["Sep","Oct","Nov","Dec"],
         "series":[{"name":"Paid","values":[5100,7800,8600,9800],"color":"blue"},{"name":"Unpaid","values":[2800,3600,3200,4100],"color":"amber"}]},
        {"name":"Two years ago","labels":["Sep","Oct","Nov","Dec"],
         "series":[{"name":"Paid","values":[4800,6200,7500,9000],"color":"blue"},{"name":"Unpaid","values":[2500,3100,3800,4000],"color":"amber"}]}]}
    ]]}"#;
    const CG_SIDEWAYS_ONE: &str = r#"{"rows":[[
      {"kind":"chart","shape":"bar","title":"Top customers","format":"FM$999,999,990",
       "sideways":true,"height":360,
       "labels":["Acme Construction Ltd","Brightside Bakery","Cedar and Pine Interiors",
                 "Dunmore Plumbing Co","Eastgate Electrical","Fairview Landscapes"],
       "series":[{"name":"Revenue","values":[59000,36000,29000,24000,21000,18000]}]}
    ]]}"#;
    const CG_SIDEWAYS_STACKED: &str = r#"{"rows":[[
      {"kind":"chart","shape":"bar","title":"Jobs by month","sideways":true,"stacked":true,
       "height":320,"labels":["Sep","Oct","Nov","Dec","Jan","Feb"],
       "series":[{"name":"Started","values":[6,9,7,11,8,10],"color":"blue"},
                 {"name":"Finished","values":[5,8,8,6,9,7],"color":"green"},
                 {"name":"Billed","values":[4,6,5,7,6,8],"color":"amber"}]}
    ]]}"#;
    const CG_LINE_TARGET: &str = r#"{"rows":[[
      {"kind":"chart","shape":"line","title":"Money due by month","format":"FM$999,999,990",
       "labels":["Sep","Oct","Nov","Dec"],
       "series":[{"name":"Due","values":[12000,18000,15000,26000]}],
       "target":{"value":20000}}
    ]]}"#;
    const CG_PERIOD_TARGET: &str = r#"{"rows":[[
      {"kind":"chart","shape":"bar","title":"Jobs by month","format":"FM999,990",
       "periods":[
        {"name":"This year","labels":["Sep","Oct","Nov","Dec"],
         "series":[{"name":"Started","values":[6,9,7,11]}],"target":{"value":8,"label":"Goal"}},
        {"name":"Last year","labels":["Sep","Oct","Nov","Dec"],
         "series":[{"name":"Started","values":[4,7,9,8]}],"target":{"value":10,"label":"Goal"}}]}
    ]]}"#;
    const CG_RING_SHARE: &str = r#"{"rows":[[
      {"kind":"chart","shape":"ring","title":"Where the money comes from","format":"FM$999,990",
       "labels":["Repairs","Installs","Inspections","Other"],
       "series":[{"name":"Revenue","values":[42000,31000,18000,9000]}],
       "colors":["blue","amber","teal","red"]},
      {"kind":"chart","shape":"share","title":"Where the money comes from","format":"FM$999,990",
       "labels":["Repairs","Installs","Inspections","Other"],
       "series":[{"name":"Revenue","values":[42000,31000,18000,9000]}],
       "colors":["blue","amber","teal","red"],"target":{"value":49000,"label":"Goal"}}
    ]]}"#;
    const CG_UNFIT_SHAPES: &str = r#"{"rows":[[
      {"kind":"chart","shape":"line","title":"Stacked line","stacked":true,"format":"FM999,990",
       "labels":["Sep","Oct","Nov","Dec"],
       "series":[{"name":"Started","values":[6,9,7,11]},
                 {"name":"Finished","values":[5,8,8,6]}]},
      {"kind":"chart","shape":"ring","title":"Sideways ring","sideways":true,"format":"FM999,990",
       "labels":["Paid","Sent"],"series":[{"name":"Invoices","values":[12,4]}],
       "colors":["green","amber"]}
    ]]}"#;

    fn page_chart_cg_stacked_periods(window: &mut Window, cx: &mut App) -> AnyView {
        chart_page_from(CG_STACKED_PERIODS, None, window, cx)
    }

    fn page_chart_cg_sideways_one(window: &mut Window, cx: &mut App) -> AnyView {
        chart_page_from(CG_SIDEWAYS_ONE, None, window, cx)
    }

    fn page_chart_cg_sideways_stacked(window: &mut Window, cx: &mut App) -> AnyView {
        chart_page_from(CG_SIDEWAYS_STACKED, None, window, cx)
    }

    fn page_chart_cg_line_target(window: &mut Window, cx: &mut App) -> AnyView {
        chart_page_from(CG_LINE_TARGET, None, window, cx)
    }

    fn page_chart_cg_period_target(window: &mut Window, cx: &mut App) -> AnyView {
        chart_page_from(CG_PERIOD_TARGET, Some("Last year"), window, cx)
    }

    fn page_chart_cg_ring_share(window: &mut Window, cx: &mut App) -> AnyView {
        chart_page_from(CG_RING_SHARE, None, window, cx)
    }

    fn page_chart_cg_unfit_shapes(window: &mut Window, cx: &mut App) -> AnyView {
        chart_page_from(CG_UNFIT_SHAPES, None, window, cx)
    }

    /// A field spec for the editable order sheet's pictures.
    fn edit_field(column: &str, kind: FieldKind, required: bool, choices: &[&str]) -> FieldSpec {
        FieldSpec {
            column: column.to_string(),
            kind,
            required,
            choices: choices.iter().map(|choice| choice.to_string()).collect(),
        }
    }

    /// One field of the editable order sheet's pictures.
    fn order_field(
        label: &str,
        value: &str,
        opens: Option<SheetRef>,
        edit: Option<FieldSpec>,
    ) -> SheetField {
        SheetField {
            label: label.to_string(),
            value: value.to_string(),
            opens,
            edit,
            missing: false,
        }
    }

    /// The editable sheet of the pictures: one made-up bakery's spring order.
    fn sample_order_sheet() -> Sheet {
        Sheet {
            title: "Spring menu tasting".to_string(),
            sub: "Marlow Bakery, order for April".to_string(),
            row: None,
            fields: vec![
                order_field(
                    "Title",
                    "Spring menu tasting",
                    None,
                    Some(edit_field("title", FieldKind::Text, false, &[])),
                ),
                order_field(
                    "Notes",
                    "Two tiers, lemon and raspberry. Collect Friday at ten.",
                    None,
                    Some(edit_field("notes", FieldKind::LongText, false, &[])),
                ),
                order_field(
                    "Email",
                    "hana@marlowbakery.example",
                    None,
                    Some(edit_field("email", FieldKind::Email, false, &[])),
                ),
                order_field(
                    "Phone",
                    "(512) 555-0164",
                    None,
                    Some(edit_field("phone", FieldKind::Phone, false, &[])),
                ),
                order_field(
                    "Website",
                    "marlowbakery.example",
                    None,
                    Some(edit_field("website", FieldKind::Web, false, &[])),
                ),
                order_field(
                    "Estimate",
                    "£4,200",
                    None,
                    Some(edit_field("estimate", FieldKind::Money, false, &[])),
                ),
                order_field(
                    "Progress",
                    "15%",
                    None,
                    Some(edit_field("progress", FieldKind::Percent, false, &[])),
                ),
                order_field(
                    "Tables",
                    "12",
                    None,
                    Some(edit_field("tables", FieldKind::Number, false, &[])),
                ),
                order_field(
                    "Due",
                    "Dec 1, 2026",
                    None,
                    Some(edit_field("due_on", FieldKind::Date, false, &[])),
                ),
                order_field(
                    "Remind",
                    "Dec 1, 2026, 9:30 am",
                    None,
                    Some(edit_field("remind_at", FieldKind::Moment, false, &[])),
                ),
                order_field(
                    "Stage",
                    "To do",
                    None,
                    Some(edit_field(
                        "stage",
                        FieldKind::Choice,
                        false,
                        &["To do", "In progress", "Done"],
                    )),
                ),
                order_field(
                    "Customer",
                    "Marlow Bakery",
                    Some(SheetRef {
                        kind: "customer".to_string(),
                        key: "3".to_string(),
                    }),
                    Some(edit_field("customer_id", FieldKind::Link, false, &[])),
                ),
                order_field(
                    "Supplier",
                    "",
                    None,
                    Some(edit_field("supplier", FieldKind::Text, false, &[])),
                ),
                order_field(
                    "Paid",
                    "No",
                    None,
                    Some(edit_field("done", FieldKind::Flag, false, &[])),
                ),
            ],
            groups: Vec::new(),
            blocks: Vec::new(),
            actions: Vec::new(),
            emails: Vec::new(),
            whatsapp: Vec::new(),
            layout: None,
            memory: Vec::new(),
        }
    }

    /// A bare sheet of the editable order sheet, put into a state without a server.
    fn order_sheet_scene(
        window: &mut Window,
        cx: &mut App,
        setup: impl FnOnce(&mut SheetView, &mut Window, &mut Context<SheetView>),
    ) -> AnyView {
        let sheet = cx.new(|cx| SheetView::new("Today", cx));
        sheet.update(cx, |sheet, cx| {
            sheet.show(sample_order_sheet(), cx);
            sheet.preview_flag_stored(13, false, cx);
            setup(sheet, window, cx);
        });
        cx.new(|_| SheetScene { sheet }).into()
    }

    /// A one-field sheet with a file field, for the file field's pictures.
    fn sample_file_sheet(value: &str) -> Sheet {
        Sheet {
            title: "Spring menu contract".to_string(),
            sub: "Marlow Bakery".to_string(),
            row: None,
            fields: vec![order_field(
                "Contract",
                value,
                None,
                Some(edit_field("contract", FieldKind::File, false, &[])),
            )],
            groups: Vec::new(),
            blocks: Vec::new(),
            actions: Vec::new(),
            emails: Vec::new(),
            whatsapp: Vec::new(),
            layout: None,
            memory: Vec::new(),
        }
    }

    fn sheet_file_empty(_window: &mut Window, cx: &mut App) -> AnyView {
        let sheet = cx.new(|cx| SheetView::new("Today", cx));
        sheet.update(cx, |sheet, cx| sheet.show(sample_file_sheet(""), cx));
        cx.new(|_| SheetScene { sheet }).into()
    }

    fn sheet_file_present(_window: &mut Window, cx: &mut App) -> AnyView {
        let sheet = cx.new(|cx| SheetView::new("Today", cx));
        sheet.update(cx, |sheet, cx| {
            sheet.show(sample_file_sheet("b7Kq2LmN9pXa/spring-contract.pdf"), cx);
            sheet.preview_file_present(0, cx);
        });
        cx.new(|_| SheetScene { sheet }).into()
    }

    fn stored(text: &str) -> Json {
        parse_json(text).expect("the picture's own JSON reads")
    }

    fn sheet_edit_rest(window: &mut Window, cx: &mut App) -> AnyView {
        order_sheet_scene(window, cx, |sheet, window, cx| {
            sheet.preview_focus_field(11, window, cx)
        })
    }

    fn sheet_edit_text(window: &mut Window, cx: &mut App) -> AnyView {
        order_sheet_scene(window, cx, |sheet, window, cx| {
            sheet.preview_edit(0, stored("\"Spring menu tasting\""), window, cx)
        })
    }

    fn sheet_edit_long_text(window: &mut Window, cx: &mut App) -> AnyView {
        order_sheet_scene(window, cx, |sheet, window, cx| {
            sheet.preview_edit(
                1,
                stored("\"Two tiers, lemon and raspberry. Collect Friday at ten.\""),
                window,
                cx,
            )
        })
    }

    fn sheet_edit_number(window: &mut Window, cx: &mut App) -> AnyView {
        order_sheet_scene(window, cx, |sheet, window, cx| {
            sheet.preview_edit(7, stored("12"), window, cx)
        })
    }

    fn sheet_edit_money(window: &mut Window, cx: &mut App) -> AnyView {
        order_sheet_scene(window, cx, |sheet, window, cx| {
            sheet.preview_edit(5, stored("4200"), window, cx)
        })
    }

    fn sheet_edit_percent(window: &mut Window, cx: &mut App) -> AnyView {
        order_sheet_scene(window, cx, |sheet, window, cx| {
            sheet.preview_edit(6, stored("15"), window, cx)
        })
    }

    fn sheet_edit_date(window: &mut Window, cx: &mut App) -> AnyView {
        order_sheet_scene(window, cx, |sheet, window, cx| {
            sheet.preview_edit(8, stored("\"2026-12-01\""), window, cx);
            sheet.preview_open(window, cx);
        })
    }

    fn sheet_edit_moment(window: &mut Window, cx: &mut App) -> AnyView {
        order_sheet_scene(window, cx, |sheet, window, cx| {
            sheet.preview_edit(9, stored("\"2026-12-01T09:30:00+00:00\""), window, cx)
        })
    }

    fn sheet_edit_choice(window: &mut Window, cx: &mut App) -> AnyView {
        order_sheet_scene(window, cx, |sheet, window, cx| {
            sheet.preview_edit(10, stored("\"To do\""), window, cx);
            sheet.preview_open(window, cx);
        })
    }

    fn sheet_edit_link(window: &mut Window, cx: &mut App) -> AnyView {
        order_sheet_scene(window, cx, |sheet, window, cx| {
            sheet.preview_edit(11, stored("3"), window, cx);
            sheet.preview_link_options(
                vec![
                    ("3".to_string(), "Marlow Bakery".to_string()),
                    ("4".to_string(), "Kestrel Foods".to_string()),
                    ("7".to_string(), "Harbor Plumbing".to_string()),
                ],
                Some("mar"),
                window,
                cx,
            );
        })
    }

    fn sheet_edit_saving(window: &mut Window, cx: &mut App) -> AnyView {
        order_sheet_scene(window, cx, |sheet, window, cx| {
            sheet.preview_saving(
                0,
                stored("\"Spring menu tasting\""),
                "Spring tasting menu",
                window,
                cx,
            )
        })
    }

    fn sheet_edit_refused(window: &mut Window, cx: &mut App) -> AnyView {
        order_sheet_scene(window, cx, |sheet, window, cx| {
            sheet.preview_refused(
                0,
                stored("\"Spring menu tasting\""),
                "Wedding tasting",
                "That value is not allowed here. Nothing was saved.",
                window,
                cx,
            )
        })
    }

    fn window_sheet_edit_900(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.open_sheet(
                SheetRef {
                    kind: "order".to_string(),
                    key: "7".to_string(),
                },
                cx,
            );
            if let Some(sheet) = view.sheet().cloned() {
                sheet.update(cx, |sheet, cx| sheet.show(sample_order_sheet(), cx));
            }
        });
        view.into()
    }

    /// The made-up business's list that a person adds to, deletes from and selects rows in.
    fn print_orders_workspace() -> Workspace {
        Workspace {
            lists: vec![ListSummary {
                id: "print_orders".to_string(),
                name: "Print orders".to_string(),
                count: Some(4),
                aside: None,
                scopes: Vec::new(),
                tiles: Vec::new(),
                views: Vec::new(),
                group: None,
                order: None,
            }],
            pages: Vec::new(),
            day: None,
        }
    }

    /// The columns of the print orders list, one for each kind of edit.
    fn print_order_columns() -> Vec<ListColumn> {
        let text = |name: &str| ListColumn {
            name: name.to_string(),
            label: name.to_string(),
            kind: ColumnKind::Text,
            sheet: None,
            ..Default::default()
        };
        let number = |name: &str| ListColumn {
            name: name.to_string(),
            label: name.to_string(),
            kind: ColumnKind::Number,
            sheet: None,
            ..Default::default()
        };
        vec![
            text("Order"),
            text("Notes"),
            text("Email"),
            text("Phone"),
            text("Website"),
            number("Deposit"),
            number("Progress"),
            number("Copies"),
            ListColumn {
                name: "Due".to_string(),
                label: "Due".to_string(),
                kind: ColumnKind::Date,
                sheet: None,
                ..Default::default()
            },
            ListColumn {
                name: "Remind".to_string(),
                label: "Remind".to_string(),
                kind: ColumnKind::Date,
                sheet: None,
                ..Default::default()
            },
            ListColumn {
                name: "Rush".to_string(),
                label: "Rush".to_string(),
                kind: ColumnKind::Flag,
                sheet: None,
                ..Default::default()
            },
            text("Stage"),
            text("Account"),
        ]
    }

    /// What a person may change by hand in the print orders list.
    fn print_order_edit() -> blank_core::ListEdit {
        let spec = |column: &str,
                    kind: blank_core::FieldKind,
                    required: bool,
                    choices: &[&str]|
         -> Option<blank_core::FieldSpec> {
            Some(blank_core::FieldSpec {
                column: column.to_string(),
                kind,
                required,
                choices: choices.iter().map(|choice| choice.to_string()).collect(),
            })
        };
        blank_core::ListEdit {
            table: "print_orders".to_string(),
            fields: vec![
                spec("order", blank_core::FieldKind::Text, true, &[]),
                spec("notes", blank_core::FieldKind::LongText, false, &[]),
                spec("email", blank_core::FieldKind::Email, false, &[]),
                spec("phone", blank_core::FieldKind::Phone, false, &[]),
                spec("website", blank_core::FieldKind::Web, false, &[]),
                spec("deposit", blank_core::FieldKind::Money, false, &[]),
                spec("progress", blank_core::FieldKind::Percent, false, &[]),
                spec("copies", blank_core::FieldKind::Number, false, &[]),
                spec("due_on", blank_core::FieldKind::Date, false, &[]),
                spec("remind_at", blank_core::FieldKind::Moment, false, &[]),
                spec("rush", blank_core::FieldKind::Flag, false, &[]),
                spec(
                    "stage",
                    blank_core::FieldKind::Choice,
                    false,
                    &["Quote", "Proof", "Press", "Done"],
                ),
                spec("account_id", blank_core::FieldKind::Link, false, &[]),
            ],
            can_add: true,
            can_delete: true,
        }
    }

    /// The sample print orders list, with rows of a made-up business.
    fn sample_print_orders() -> ListPage {
        let cell = |value: &str| Some(value.to_string());
        let row = |order: &str,
                   notes: &str,
                   email: &str,
                   phone: &str,
                   website: &str,
                   deposit: &str,
                   progress: &str,
                   copies: &str,
                   due: &str,
                   remind: &str,
                   rush: &str,
                   stage: &str,
                   account: &str| {
            vec![
                cell(order),
                cell(notes),
                cell(email),
                cell(phone),
                cell(website),
                cell(deposit),
                cell(progress),
                cell(copies),
                cell(due),
                cell(remind),
                cell(rush),
                cell(stage),
                cell(account),
            ]
        };
        ListPage {
            columns: print_order_columns(),
            rows: vec![
                row(
                    "Menu cards for Marlow Bakery",
                    "Two colours, matte finish",
                    "hello@marlowbakery.test",
                    "555-0142",
                    "marlowbakery.test",
                    "120.00",
                    "25",
                    "500",
                    "Dec 22",
                    "Dec 21",
                    "false",
                    "Proof",
                    "Marlow Bakery",
                ),
                row(
                    "Table signs for Kestrel Foods",
                    "Folded card, one colour",
                    "ops@kestrelfoods.test",
                    "555-0188",
                    "kestrelfoods.test",
                    "80.00",
                    "50",
                    "120",
                    "Dec 23",
                    "Dec 22",
                    "true",
                    "Press",
                    "Kestrel Foods",
                ),
                row(
                    "Window banner for Redwood Solar",
                    "Vinyl, hemmed edges",
                    "studio@redwoodsolar.test",
                    "555-0104",
                    "redwoodsolar.test",
                    "60.00",
                    "0",
                    "1",
                    "Dec 28",
                    "Dec 24",
                    "false",
                    "Quote",
                    "Redwood Solar",
                ),
                row(
                    "Flyers for Summit HVAC",
                    "A5 double sided",
                    "team@summithvac.test",
                    "555-0177",
                    "summithvac.test",
                    "90.00",
                    "75",
                    "1000",
                    "Dec 30",
                    "Dec 28",
                    "false",
                    "Press",
                    "Summit HVAC",
                ),
            ],
            keys: Vec::new(),
            edit: Some(print_order_edit()),
            row_keys: vec![
                blank_core::Json::Object(
                    [("id".to_string(), blank_core::Json::from(1))]
                        .into_iter()
                        .collect(),
                ),
                blank_core::Json::Object(
                    [("id".to_string(), blank_core::Json::from(2))]
                        .into_iter()
                        .collect(),
                ),
                blank_core::Json::Object(
                    [("id".to_string(), blank_core::Json::from(3))]
                        .into_iter()
                        .collect(),
                ),
                blank_core::Json::Object(
                    [("id".to_string(), blank_core::Json::from(4))]
                        .into_iter()
                        .collect(),
                ),
            ],
            matching: None,
            look: Default::default(),
            views: Default::default(),
            whatsapp: None,
        }
    }

    /// The sample print orders list with no rows yet.
    fn empty_print_orders() -> ListPage {
        ListPage {
            columns: print_order_columns(),
            rows: Vec::new(),
            keys: Vec::new(),
            edit: Some(print_order_edit()),
            row_keys: Vec::new(),
            matching: None,
            look: Default::default(),
            views: Default::default(),
            whatsapp: None,
        }
    }

    /// The print orders list with the AI's column layout and new-row form layout.
    fn layout_print_orders() -> ListPage {
        let sample = sample_print_orders();
        let picks = [0usize, 11, 3, 2, 1, 5];
        let mut columns: Vec<ListColumn> = picks
            .iter()
            .map(|&index| sample.columns[index].clone())
            .collect();
        columns[0].grow = Some(2.0);
        columns[1].width = Some(110.0);
        columns[2].width = Some(130.0);
        columns[3].width = Some(190.0);
        columns[4].grow = Some(3.0);
        columns[5].width = Some(100.0);
        columns[5].align = Some("right".to_string());
        columns[0].form = Some(
            blank_core::parse_json(
                r#"[
                    [{"column": "Order", "grow": 2}, {"column": "Phone", "width": 150}],
                    [{"column": "Email", "grow": 1},
                     {"column": "Notes", "grow": 2, "lines": 3, "label": "Notes for the shop"}]
                ]"#,
            )
            .expect("the sample form layout is JSON"),
        );
        let rows = sample
            .rows
            .into_iter()
            .map(|row| picks.iter().map(|&index| row[index].clone()).collect())
            .collect();
        let mut edit = sample.edit.expect("the sample print orders are editable");
        let fields = picks
            .iter()
            .map(|&index| edit.fields[index].clone())
            .collect();
        edit.fields = fields;
        ListPage {
            columns,
            rows,
            edit: Some(edit),
            ..Default::default()
        }
    }

    /// The sample print orders list with enough columns and widths to stand wider than its
    /// window.
    fn sideways_print_orders() -> ListPage {
        let sample = sample_print_orders();
        let picks = [0usize, 11, 3, 2, 4, 1, 5, 6, 8, 10];
        let mut columns: Vec<ListColumn> = picks
            .iter()
            .map(|&index| sample.columns[index].clone())
            .collect();
        columns[0].grow = Some(2.0);
        columns[1].width = Some(110.0);
        columns[2].width = Some(130.0);
        columns[3].width = Some(210.0);
        columns[4].width = Some(190.0);
        columns[5].grow = Some(3.0);
        columns[6].width = Some(100.0);
        columns[6].align = Some("right".to_string());
        columns[7].width = Some(80.0);
        columns[7].align = Some("right".to_string());
        columns[8].width = Some(90.0);
        columns[9].width = Some(70.0);
        let rows = sample
            .rows
            .into_iter()
            .map(|row| picks.iter().map(|&index| row[index].clone()).collect())
            .collect();
        let mut edit = sample.edit.expect("the sample print orders are editable");
        edit.fields = picks
            .iter()
            .map(|&index| edit.fields[index].clone())
            .collect();
        ListPage {
            columns,
            rows,
            edit: Some(edit),
            ..Default::default()
        }
    }

    fn sideways_list(window: &mut Window, cx: &mut App) -> AnyView {
        print_orders_window(sideways_print_orders(), window, cx).into()
    }

    fn sideways_list_middle(window: &mut Window, cx: &mut App) -> AnyView {
        let view = print_orders_window(sideways_print_orders(), window, cx);
        let list = view.read(cx).list().clone();
        list.update(cx, |list, cx| {
            list.scroll_sideways_for_scene(0.5, 1040.0, cx)
        });
        view.into()
    }

    fn sideways_list_end(window: &mut Window, cx: &mut App) -> AnyView {
        let view = print_orders_window(sideways_print_orders(), window, cx);
        let list = view.read(cx).list().clone();
        list.update(cx, |list, cx| {
            list.scroll_sideways_for_scene(1.0, 1040.0, cx)
        });
        view.into()
    }

    fn sideways_list_edit(window: &mut Window, cx: &mut App) -> AnyView {
        let view =
            cx.new(|cx| BlankWindow::new(print_orders_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("print_orders".to_string()), cx);
        });
        let list = view.read(cx).list().clone();
        list.update(cx, |list, cx| {
            let mut page = sideways_print_orders();
            page.columns[0].sheet = Some("order".to_string());
            page.keys = page
                .rows
                .iter()
                .map(|_| vec![Some("1".to_string())])
                .collect();
            list.set_list("print_orders", cx);
            list.show(page, cx);
            list.set_picked_row(Some(0), cx);
            list.scroll_sideways_for_scene(0.45, 864.0, cx);
        });
        view.update(cx, |view, cx| {
            view.open_list_row(
                SheetRef {
                    kind: "order".to_string(),
                    key: "1".to_string(),
                },
                cx,
            );
        });
        if let Some(sheet) = view.read(cx).sheet().cloned() {
            sheet.update(cx, |sheet, cx| {
                sheet.show(sample_order_sheet(), cx);
                sheet.preview_edit(0, stored("\"Spring menu tasting\""), window, cx);
            });
        }
        view.into()
    }

    /// Opens the sample print orders list in a window without a store.
    fn print_orders_window(
        page: ListPage,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<BlankWindow> {
        let view =
            cx.new(|cx| BlankWindow::new(print_orders_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("print_orders".to_string()), cx);
            let list = view.list().clone();
            list.update(cx, |list, cx| {
                list.set_list("print_orders", cx);
                list.show(page, cx);
            });
        });
        view
    }

    /// Opens the new-row form in the print orders list and gives it to `with`.
    fn print_orders_form(
        page: ListPage,
        window: &mut Window,
        cx: &mut App,
        with: impl FnOnce(&Entity<blank::list_form::NewRowForm>, &mut App),
    ) -> AnyView {
        let view = print_orders_window(page, window, cx);
        view.update(cx, |view, cx| {
            let list = view.list().clone();
            let form = list.update(cx, |list, cx| {
                list.open_new_row(window, cx);
                list.form().cloned()
            });
            if let Some(form) = form {
                with(&form, cx);
            }
        });
        view.into()
    }

    fn print_orders_rest(window: &mut Window, cx: &mut App) -> AnyView {
        print_orders_window(sample_print_orders(), window, cx).into()
    }

    fn layout_list_rest(window: &mut Window, cx: &mut App) -> AnyView {
        print_orders_window(layout_print_orders(), window, cx).into()
    }

    fn layout_list_form(window: &mut Window, cx: &mut App) -> AnyView {
        print_orders_form(layout_print_orders(), window, cx, |form, cx| {
            form.update(cx, |form, cx| {
                form.fill_for_scene("order", "Business cards for Marlow Bakery", cx);
                form.fill_for_scene("stage", "Proof", cx);
                form.fill_for_scene("phone", "555-0142", cx);
                form.fill_for_scene("email", "hello@marlowbakery.test", cx);
                form.fill_for_scene(
                    "notes",
                    "Two colours, matte finish.\nCollect Thursday before noon.\nAsk for Priya at the counter.",
                    cx,
                );
                form.fill_for_scene("deposit", "120.00", cx);
            });
        })
    }

    fn print_orders_form_open(window: &mut Window, cx: &mut App) -> AnyView {
        print_orders_form(sample_print_orders(), window, cx, |form, cx| {
            form.update(cx, |form, cx| {
                form.fill_for_scene("order", "Business cards for Marlow Bakery", cx);
                form.fill_for_scene("notes", "Two colours, matte finish", cx);
            });
        })
    }

    fn print_orders_form_refused(window: &mut Window, cx: &mut App) -> AnyView {
        print_orders_form(sample_print_orders(), window, cx, |form, cx| {
            form.update(cx, |form, cx| {
                form.fill_for_scene("order", "Menu cards for Marlow Bakery", cx);
                form.fill_for_scene("notes", "Two colours, matte finish", cx);
                form.show_refusal("Another row already has that value. Nothing was saved.", cx);
            });
        })
    }

    fn print_orders_form_needed(window: &mut Window, cx: &mut App) -> AnyView {
        print_orders_form(sample_print_orders(), window, cx, |form, cx| {
            form.update(cx, |form, cx| {
                form.fill_for_scene("notes", "Two colours, matte finish", cx);
                form.mark_missing("order", cx);
            });
        })
    }

    fn print_orders_menu_open(window: &mut Window, cx: &mut App) -> AnyView {
        let view = print_orders_window(sample_print_orders(), window, cx);
        view.update(cx, |view, cx| {
            let list = view.list().clone();
            list.update(cx, |list, cx| list.open_row_menu_for_scene(0, cx));
        });
        view.into()
    }

    fn print_orders_selected(window: &mut Window, cx: &mut App) -> AnyView {
        let view = print_orders_window(sample_print_orders(), window, cx);
        view.update(cx, |view, cx| {
            let list = view.list().clone();
            list.update(cx, |list, cx| {
                list.tick_row(0, cx);
                list.tick_row(1, cx);
                list.tick_row(2, cx);
            });
        });
        view.into()
    }

    fn print_orders_empty(window: &mut Window, cx: &mut App) -> AnyView {
        print_orders_window(empty_print_orders(), window, cx).into()
    }

    fn print_orders_empty_form(window: &mut Window, cx: &mut App) -> AnyView {
        print_orders_form(empty_print_orders(), window, cx, |_, _| {})
    }

    /// The sample print orders list with these columns, in this order.
    fn print_orders_in_order(picks: &[usize]) -> ListPage {
        let sample = sample_print_orders();
        let columns = picks
            .iter()
            .map(|&index| sample.columns[index].clone())
            .collect();
        let rows = sample
            .rows
            .into_iter()
            .map(|row| picks.iter().map(|&index| row[index].clone()).collect())
            .collect();
        let mut edit = sample.edit.expect("the sample print orders are editable");
        edit.fields = picks
            .iter()
            .map(|&index| edit.fields[index].clone())
            .collect();
        ListPage {
            columns,
            rows,
            edit: Some(edit),
            ..Default::default()
        }
    }

    /// Opens the print orders form with starting values and gives it to `with`.
    fn starting_form(
        page: ListPage,
        starting: &[(&str, &str)],
        window: &mut Window,
        cx: &mut App,
        with: impl FnOnce(&Entity<blank::list_form::NewRowForm>, &mut Window, &mut App),
    ) -> AnyView {
        let view = print_orders_window(page, window, cx);
        view.update(cx, |view, cx| {
            let list = view.list().clone();
            let form = list.update(cx, |list, cx| {
                list.open_new_row_with_values(starting, window, cx);
                list.form().cloned()
            });
            if let Some(form) = form {
                with(&form, window, cx);
            }
        });
        view.into()
    }

    /// The sample print orders list starting with `Due`, or with `Remind` when asked.
    fn starting_print_orders(remind_first: bool) -> ListPage {
        let picks: &[usize] = if remind_first {
            &[9, 0, 8, 11, 10, 1]
        } else {
            &[8, 0, 9, 11, 10, 1]
        };
        let mut page = print_orders_in_order(picks);
        page.columns[0].width = Some(if remind_first { 260.0 } else { 170.0 });
        page.columns[1].grow = Some(2.0);
        page.columns[2].width = Some(if remind_first { 170.0 } else { 260.0 });
        page.columns[3].width = Some(120.0);
        page.columns[4].width = Some(80.0);
        page.columns[5].grow = Some(2.0);
        page
    }

    fn starting_form_date(window: &mut Window, cx: &mut App) -> AnyView {
        starting_form(
            starting_print_orders(false),
            &[("Due", "2027-01-05")],
            window,
            cx,
            |_, _, _| {},
        )
    }

    fn starting_form_moment(window: &mut Window, cx: &mut App) -> AnyView {
        starting_form(
            starting_print_orders(true),
            &[("Remind", "2027-01-05")],
            window,
            cx,
            |_, _, _| {},
        )
    }

    fn starting_form_needed(window: &mut Window, cx: &mut App) -> AnyView {
        starting_form(
            starting_print_orders(false),
            &[("Due", "2027-01-05")],
            window,
            cx,
            |form, window, cx| {
                form.update(cx, |form, cx| form.focus_add_for_scene(window, cx));
            },
        )
    }

    /// The editable sheet with the row its history belongs to.
    fn sample_history_sheet() -> Sheet {
        let mut sheet = sample_order_sheet();
        sheet.row = Some(blank_core::RowRef {
            table: "tasks".to_string(),
            key: stored(r#"{"id": 7}"#),
        });
        sheet
    }

    /// Five lines of history, newest first, for the picture tool.
    fn sample_history_entries() -> Vec<blank_core::HistoryEntry> {
        use blank_core::{HistoryChange, HistoryEntry, HistoryWhat, HistoryWho};
        let change = |label: &str, before: &str, after: &str| HistoryChange {
            label: label.to_string(),
            before: before.to_string(),
            after: after.to_string(),
        };
        vec![
            HistoryEntry {
                at: "Dec 19, 9:12 am".to_string(),
                who: HistoryWho::You,
                person: None,
                what: HistoryWhat::Changed,
                changes: vec![change("Tables", "12", "14")],
                others: 0,
            },
            HistoryEntry {
                at: "Dec 18, 4:05 pm".to_string(),
                who: HistoryWho::Ai,
                person: None,
                what: HistoryWhat::Changed,
                changes: vec![
                    change("Stage", "To do", "In progress"),
                    change("Customer", "Marlow Bakery", "Kestrel Foods"),
                ],
                others: 2,
            },
            HistoryEntry {
                at: "Dec 17, 11:40 am".to_string(),
                who: HistoryWho::You,
                person: None,
                what: HistoryWhat::Changed,
                changes: vec![change("Due", "", "Dec 24")],
                others: 0,
            },
            HistoryEntry {
                at: "Dec 16, 2:20 pm".to_string(),
                who: HistoryWho::Undo,
                person: None,
                what: HistoryWhat::Changed,
                changes: vec![change("Tables", "14", "12")],
                others: 0,
            },
            HistoryEntry {
                at: "Dec 15, 10:02 am".to_string(),
                who: HistoryWho::You,
                person: None,
                what: HistoryWhat::Added,
                changes: Vec::new(),
                others: 0,
            },
        ]
    }

    /// Five lines of history, newest first, with lines by the person and by someone else,
    /// for the picture tool.
    fn sample_history_mixed_entries() -> Vec<blank_core::HistoryEntry> {
        use blank_core::{HistoryChange, HistoryEntry, HistoryWhat, HistoryWho};
        let change = |label: &str, before: &str, after: &str| HistoryChange {
            label: label.to_string(),
            before: before.to_string(),
            after: after.to_string(),
        };
        vec![
            HistoryEntry {
                at: "Dec 19, 9:12 am".to_string(),
                who: HistoryWho::You,
                person: None,
                what: HistoryWhat::Changed,
                changes: vec![change("Tables", "12", "14")],
                others: 0,
            },
            HistoryEntry {
                at: "Dec 18, 4:05 pm".to_string(),
                who: HistoryWho::You,
                person: Some("Kim Rivera".to_string()),
                what: HistoryWhat::Changed,
                changes: vec![change("Stage", "To do", "In progress")],
                others: 0,
            },
            HistoryEntry {
                at: "Dec 17, 11:40 am".to_string(),
                who: HistoryWho::Ai,
                person: Some("Kim Rivera".to_string()),
                what: HistoryWhat::Changed,
                changes: vec![change("Due", "", "Dec 24")],
                others: 0,
            },
            HistoryEntry {
                at: "Dec 16, 2:20 pm".to_string(),
                who: HistoryWho::Undo,
                person: Some("Kim Rivera".to_string()),
                what: HistoryWhat::Changed,
                changes: vec![change("Stage", "In progress", "To do")],
                others: 0,
            },
            HistoryEntry {
                at: "Dec 15, 10:02 am".to_string(),
                who: HistoryWho::Ai,
                person: None,
                what: HistoryWhat::Changed,
                changes: vec![change("Tables", "14", "16")],
                others: 0,
            },
        ]
    }

    /// A sheet with five lines of history.
    fn sheet_history_ready(_window: &mut Window, cx: &mut App) -> AnyView {
        let sheet = cx.new(|cx| SheetView::new("Today", cx));
        sheet.update(cx, |sheet, cx| {
            sheet.show(sample_history_sheet(), cx);
            sheet.preview_history(sample_history_entries(), false, cx);
        });
        cx.new(|_| SheetScene { sheet }).into()
    }

    /// The same sheet with `Show more` under its last history line.
    fn sheet_history_more(_window: &mut Window, cx: &mut App) -> AnyView {
        let sheet = cx.new(|cx| SheetView::new("Today", cx));
        sheet.update(cx, |sheet, cx| {
            sheet.show(sample_history_sheet(), cx);
            sheet.preview_history(sample_history_entries(), true, cx);
        });
        cx.new(|_| SheetScene { sheet }).into()
    }

    /// A sheet with nothing in its history yet.
    fn sheet_history_none(_window: &mut Window, cx: &mut App) -> AnyView {
        let sheet = cx.new(|cx| SheetView::new("Today", cx));
        sheet.update(cx, |sheet, cx| {
            sheet.show(sample_history_sheet(), cx);
            sheet.preview_history(Vec::new(), false, cx);
        });
        cx.new(|_| SheetScene { sheet }).into()
    }

    /// A narrow sheet whose long history line wraps.
    fn sheet_history_narrow(window: &mut Window, cx: &mut App) -> AnyView {
        sheet_history_ready(window, cx)
    }

    /// A sheet with lines of history by the person and by someone else.
    fn sheet_history_others(_window: &mut Window, cx: &mut App) -> AnyView {
        let sheet = cx.new(|cx| SheetView::new("Today", cx));
        sheet.update(cx, |sheet, cx| {
            sheet.show(sample_history_sheet(), cx);
            sheet.preview_history(sample_history_mixed_entries(), false, cx);
        });
        cx.new(|_| SheetScene { sheet }).into()
    }

    use blank_core::{Block, Filter, SavedView, SortBy, Tone, ValueCount};

    /// The columns of the support tickets sample list.
    fn ticket_columns() -> Vec<ListColumn> {
        let text = |name: &str| ListColumn {
            name: name.to_string(),
            label: name.to_string(),
            kind: ColumnKind::Text,
            sheet: None,
            ..Default::default()
        };
        vec![
            text("Ticket"),
            text("Priority"),
            ListColumn {
                name: "Due".to_string(),
                label: "Due".to_string(),
                kind: ColumnKind::Date,
                sheet: None,
                ..Default::default()
            },
            ListColumn {
                name: "Amount".to_string(),
                label: "Amount".to_string(),
                kind: ColumnKind::Number,
                sheet: None,
                ..Default::default()
            },
        ]
    }

    /// One row of the support tickets sample list.
    fn ticket_row(
        ticket: &str,
        priority: Option<&str>,
        due: &str,
        amount: &str,
    ) -> Vec<Option<String>> {
        vec![
            Some(ticket.to_string()),
            priority.map(str::to_string),
            Some(due.to_string()),
            Some(amount.to_string()),
        ]
    }

    /// The rows of the support tickets sample list, by ticket name.
    fn ticket_rows() -> Vec<Vec<Option<String>>> {
        vec![
            ticket_row("Gift wrapping request", None, "Dec 29", "25"),
            ticket_row(
                "Invoice missing a discount",
                Some("Medium"),
                "Dec 24",
                "340",
            ),
            ticket_row("Late delivery on order 4821", Some("High"), "Dec 18", "620"),
            ticket_row("Password reset by phone", Some("Low"), "Dec 27", "40"),
            ticket_row("Refund not showing on card", Some("High"), "Dec 21", "180"),
            ticket_row("Wrong size sent for lamp", Some("Medium"), "Dec 22", "95"),
        ]
    }

    /// The support tickets sample list with these rows and match count.
    fn tickets_page(rows: Vec<Vec<Option<String>>>, matching: Option<u64>) -> ListPage {
        ListPage {
            columns: ticket_columns(),
            rows,
            keys: Vec::new(),
            edit: None,
            row_keys: Vec::new(),
            matching,
            look: Default::default(),
            views: Default::default(),
            whatsapp: None,
        }
    }

    /// The support tickets sample list.
    fn sample_tickets() -> ListPage {
        tickets_page(ticket_rows(), None)
    }

    /// The four tiles of the support tickets sample list.
    fn ticket_tiles() -> Vec<Block> {
        vec![
            Block::Number {
                label: "Open tickets".to_string(),
                value: "18".to_string(),
                note: Some("Three need a reply".to_string()),
                tone: None,
                opens: None,
            },
            Block::Number {
                label: "Overdue".to_string(),
                value: "3".to_string(),
                note: Some("Two past due today".to_string()),
                tone: Some(Tone::Bad),
                opens: None,
            },
            Block::Number {
                label: "Solved today".to_string(),
                value: "7".to_string(),
                note: None,
                tone: None,
                opens: None,
            },
            Block::Progress {
                label: "Backlog cleared this week".to_string(),
                done: Json::from(14).as_number().cloned().unwrap(),
                of: Json::from(20).as_number().cloned().unwrap(),
                note: Some("Finished Dec 18".to_string()),
            },
        ]
    }

    /// The filter that keeps high and medium priority tickets.
    fn ticket_priority_values() -> Filter {
        Filter {
            column: "Priority".to_string(),
            keep: vec!["High".to_string(), "Medium".to_string()],
            from: None,
            to: None,
        }
    }

    /// The filter that keeps tickets due in the first part of December.
    fn ticket_due_range() -> Filter {
        Filter {
            column: "Due".to_string(),
            keep: Vec::new(),
            from: Some("2026-12-01".to_string()),
            to: Some("2026-12-24".to_string()),
        }
    }

    /// The three saved views of the support tickets sample list.
    fn ticket_views() -> Vec<SavedView> {
        vec![
            SavedView {
                name: "High priority".to_string(),
                filters: vec![Filter {
                    column: "Priority".to_string(),
                    keep: vec!["High".to_string()],
                    from: None,
                    to: None,
                }],
                sort: None,
            },
            SavedView {
                name: "Due soon".to_string(),
                filters: vec![ticket_due_range()],
                sort: Some(SortBy {
                    column: "Due".to_string(),
                    descending: false,
                }),
            },
            SavedView {
                name: "This week".to_string(),
                filters: vec![ticket_priority_values(), ticket_due_range()],
                sort: Some(SortBy {
                    column: "Amount".to_string(),
                    descending: true,
                }),
            },
        ]
    }

    /// The support tickets sample workspace with its tiles, views and processes.
    fn ticket_workspace(
        tiles: Vec<Block>,
        views: Vec<SavedView>,
        scopes: Vec<ListScope>,
    ) -> Workspace {
        Workspace {
            lists: vec![ListSummary {
                id: "tickets".to_string(),
                name: "Support tickets".to_string(),
                count: Some(340),
                aside: Some("$4,820 open".to_string()),
                scopes,
                tiles,
                views,
                group: None,
                order: None,
            }],
            pages: Vec::new(),
            day: None,
        }
    }

    /// The support tickets sample workspace, split into three processes.
    fn ticket_scoped_workspace() -> Workspace {
        ticket_workspace(
            Vec::new(),
            ticket_views(),
            vec![
                ListScope {
                    name: "Billing".to_string(),
                    count: 120,
                    aside: None,
                    tiles: Vec::new(),
                },
                ListScope {
                    name: "Shipping".to_string(),
                    count: 180,
                    aside: None,
                    tiles: Vec::new(),
                },
                ListScope {
                    name: "Returns".to_string(),
                    count: 40,
                    aside: None,
                    tiles: Vec::new(),
                },
            ],
        )
    }

    /// The support tickets rows, with the biggest amounts first.
    fn ticket_rows_biggest_first() -> Vec<Vec<Option<String>>> {
        let rows = ticket_rows();
        [2, 1, 4, 5, 3, 0]
            .into_iter()
            .filter_map(|index| rows.get(index).cloned())
            .collect()
    }

    /// Opens the support tickets list with no store, readies its rows and sets its finding.
    fn ticket_scene(
        workspace: Workspace,
        page: ListPage,
        setup: impl FnOnce(&Entity<blank::list::ListView>, &mut Window, &mut App),
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(workspace, sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("tickets".to_string()), cx);
            let list = view.list().clone();
            list.update(cx, |list, cx| {
                list.set_list("tickets", cx);
                list.show(page, cx);
            });
            setup(&list, window, cx);
        });
        view.into()
    }

    fn tickets_tiles_scene(window: &mut Window, cx: &mut App) -> AnyView {
        ticket_scene(
            ticket_workspace(ticket_tiles(), Vec::new(), Vec::new()),
            sample_tickets(),
            |_, _, _| {},
            window,
            cx,
        )
    }

    fn tickets_sort_text_scene(window: &mut Window, cx: &mut App) -> AnyView {
        ticket_scene(
            ticket_workspace(Vec::new(), Vec::new(), Vec::new()),
            sample_tickets(),
            |list, _, cx| {
                list.update(cx, |list, cx| {
                    list.set_find_for_scene(
                        Some(SortBy {
                            column: "Ticket".to_string(),
                            descending: false,
                        }),
                        "",
                        Vec::new(),
                        None,
                        false,
                        cx,
                    );
                });
            },
            window,
            cx,
        )
    }

    fn tickets_sort_number_scene(window: &mut Window, cx: &mut App) -> AnyView {
        ticket_scene(
            ticket_workspace(Vec::new(), Vec::new(), Vec::new()),
            tickets_page(ticket_rows_biggest_first(), None),
            |list, _, cx| {
                list.update(cx, |list, cx| {
                    list.set_find_for_scene(
                        Some(SortBy {
                            column: "Amount".to_string(),
                            descending: true,
                        }),
                        "",
                        Vec::new(),
                        None,
                        false,
                        cx,
                    );
                });
            },
            window,
            cx,
        )
    }

    fn tickets_search_scene(window: &mut Window, cx: &mut App) -> AnyView {
        ticket_scene(
            ticket_workspace(Vec::new(), Vec::new(), Vec::new()),
            tickets_page(ticket_rows(), Some(12)),
            |list, _, cx| {
                list.update(cx, |list, cx| {
                    list.set_find_for_scene(None, "delivery", Vec::new(), None, false, cx);
                });
            },
            window,
            cx,
        )
    }

    fn tickets_filter_columns_scene(window: &mut Window, cx: &mut App) -> AnyView {
        ticket_scene(
            ticket_workspace(Vec::new(), Vec::new(), Vec::new()),
            sample_tickets(),
            |list, window, cx| {
                list.update(cx, |list, cx| {
                    list.open_filter_chooser_for_scene(window, cx);
                });
            },
            window,
            cx,
        )
    }

    fn tickets_filter_values_scene(window: &mut Window, cx: &mut App) -> AnyView {
        ticket_scene(
            ticket_workspace(Vec::new(), Vec::new(), Vec::new()),
            sample_tickets(),
            |list, window, cx| {
                list.update(cx, |list, cx| {
                    list.show_filter_values_for_scene(
                        window,
                        "Priority",
                        vec![
                            ValueCount {
                                value: "High".to_string(),
                                count: 12,
                            },
                            ValueCount {
                                value: "Medium".to_string(),
                                count: 8,
                            },
                            ValueCount {
                                value: "Low".to_string(),
                                count: 3,
                            },
                            ValueCount {
                                value: String::new(),
                                count: 1,
                            },
                        ],
                        false,
                        cx,
                    );
                });
            },
            window,
            cx,
        )
    }

    fn tickets_filter_chips_scene(window: &mut Window, cx: &mut App) -> AnyView {
        ticket_scene(
            ticket_workspace(Vec::new(), Vec::new(), Vec::new()),
            sample_tickets(),
            |list, _, cx| {
                list.update(cx, |list, cx| {
                    list.set_find_for_scene(
                        None,
                        "",
                        vec![ticket_priority_values(), ticket_due_range()],
                        None,
                        false,
                        cx,
                    );
                });
            },
            window,
            cx,
        )
    }

    fn tickets_views_scene(window: &mut Window, cx: &mut App) -> AnyView {
        ticket_scene(
            ticket_scoped_workspace(),
            sample_tickets(),
            |list, _, cx| {
                list.update(cx, |list, cx| {
                    list.set_find_for_scene(
                        None,
                        "",
                        vec![Filter {
                            column: "Priority".to_string(),
                            keep: vec!["High".to_string()],
                            from: None,
                            to: None,
                        }],
                        Some("High priority"),
                        false,
                        cx,
                    );
                });
            },
            window,
            cx,
        )
    }

    fn tickets_views_changed_scene(window: &mut Window, cx: &mut App) -> AnyView {
        ticket_scene(
            ticket_scoped_workspace(),
            sample_tickets(),
            |list, _, cx| {
                list.update(cx, |list, cx| {
                    list.set_find_for_scene(
                        None,
                        "",
                        vec![Filter {
                            column: "Priority".to_string(),
                            keep: vec!["High".to_string()],
                            from: None,
                            to: None,
                        }],
                        Some("Due soon"),
                        false,
                        cx,
                    );
                });
            },
            window,
            cx,
        )
    }

    fn tickets_nothing_matches_scene(window: &mut Window, cx: &mut App) -> AnyView {
        ticket_scene(
            ticket_workspace(Vec::new(), Vec::new(), Vec::new()),
            tickets_page(Vec::new(), Some(0)),
            |list, _, cx| {
                list.update(cx, |list, cx| {
                    list.set_find_for_scene(None, "refund", Vec::new(), None, false, cx);
                });
            },
            window,
            cx,
        )
    }

    fn tickets_find_900_scene(window: &mut Window, cx: &mut App) -> AnyView {
        ticket_scene(
            ticket_workspace(ticket_tiles(), ticket_views(), Vec::new()),
            tickets_page(ticket_rows_biggest_first(), Some(12)),
            |list, _, cx| {
                list.update(cx, |list, cx| {
                    list.set_find_for_scene(
                        Some(SortBy {
                            column: "Amount".to_string(),
                            descending: true,
                        }),
                        "delivery",
                        vec![ticket_priority_values(), ticket_due_range()],
                        Some("This week"),
                        false,
                        cx,
                    );
                });
            },
            window,
            cx,
        )
    }

    /// One quiet field of the made-up bill sheets.
    fn bill_field(label: &str, value: &str) -> SheetField {
        SheetField {
            label: label.to_string(),
            value: value.to_string(),
            opens: None,
            edit: None,
            missing: false,
        }
    }

    /// One action button of the made-up bill sheets.
    fn bill_action(label: &str, act: &str, ask: Vec<AskField>) -> ActionButton {
        ActionButton {
            label: label.to_string(),
            act: act.to_string(),
            email: None,
            whatsapp: None,
            ask,
        }
    }

    /// One thing an action of the made-up bill sheets asks for.
    fn bill_ask(
        name: &str,
        label: &str,
        kind: FieldKind,
        required: bool,
        choices: &[&str],
    ) -> AskField {
        AskField {
            name: name.to_string(),
            label: label.to_string(),
            kind,
            required,
            choices: choices.iter().map(|choice| choice.to_string()).collect(),
        }
    }

    /// A made-up bill sheet with the actions it offers.
    fn sample_bill_sheet(actions: Vec<ActionButton>) -> Sheet {
        Sheet {
            title: "Invoice 1041".to_string(),
            sub: "Marlow Bakery, $1,250.00 due Dec 22".to_string(),
            row: None,
            fields: vec![
                bill_field("Customer", "Marlow Bakery"),
                bill_field("Amount", "$1,250.00"),
                bill_field("Status", "Unpaid"),
                bill_field("Due", "Dec 22, 2026"),
            ],
            groups: Vec::new(),
            blocks: Vec::new(),
            actions,
            emails: Vec::new(),
            whatsapp: Vec::new(),
            layout: None,
            memory: Vec::new(),
        }
    }

    /// The bill sheet with two actions.
    fn sample_invoice_sheet() -> Sheet {
        sample_bill_sheet(vec![
            bill_action(
                "Mark as paid",
                "mark_paid",
                vec![bill_ask("paid_on", "Paid on", FieldKind::Date, false, &[])],
            ),
            bill_action("Send a reminder", "send_reminder", Vec::new()),
        ])
    }

    /// The bill sheet whose action asks for a payment of each kind.
    fn sample_payment_sheet() -> Sheet {
        sample_bill_sheet(vec![
            bill_action(
                "Record a payment",
                "record_payment",
                vec![
                    bill_ask("paid_on", "Paid on", FieldKind::Date, false, &[]),
                    bill_ask("amount", "Amount", FieldKind::Money, true, &[]),
                    bill_ask(
                        "method",
                        "Method",
                        FieldKind::Choice,
                        false,
                        &["Card", "Bank transfer", "Cash"],
                    ),
                    bill_ask("note", "Note", FieldKind::LongText, false, &[]),
                ],
            ),
            bill_action("Send a reminder", "send_reminder", Vec::new()),
        ])
    }

    /// The bill sheet with five actions, the last two under the menu.
    fn sample_many_actions_sheet() -> Sheet {
        sample_bill_sheet(vec![
            bill_action("Mark as paid", "mark_paid", Vec::new()),
            bill_action("Send a reminder", "send_reminder", Vec::new()),
            bill_action("Add a note", "add_note", Vec::new()),
            bill_action("Copy invoice", "copy_invoice", Vec::new()),
            bill_action("Void invoice", "void_invoice", Vec::new()),
        ])
    }

    /// The fields a new task of the made-up project sheet fills in.
    fn sample_task_fields() -> Vec<(String, FieldSpec)> {
        vec![
            (
                "Title".to_string(),
                FieldSpec {
                    column: "title".to_string(),
                    kind: FieldKind::Text,
                    required: true,
                    choices: Vec::new(),
                },
            ),
            (
                "Due".to_string(),
                FieldSpec {
                    column: "due_on".to_string(),
                    kind: FieldKind::Date,
                    required: false,
                    choices: Vec::new(),
                },
            ),
            (
                "Stage".to_string(),
                FieldSpec {
                    column: "stage".to_string(),
                    kind: FieldKind::Choice,
                    required: false,
                    choices: vec![
                        "To do".to_string(),
                        "In progress".to_string(),
                        "Done".to_string(),
                    ],
                },
            ),
            (
                "Notes".to_string(),
                FieldSpec {
                    column: "notes".to_string(),
                    kind: FieldKind::LongText,
                    required: false,
                    choices: Vec::new(),
                },
            ),
        ]
    }

    /// A made-up project with a group of tasks that can take a new row.
    fn sample_project_sheet() -> Sheet {
        let row = |name: &str, detail: &str, amount: &str| SheetRow {
            name: name.to_string(),
            detail: detail.to_string(),
            amount: amount.to_string(),
            opens: None,
        };
        Sheet {
            title: "Launch a spring menu".to_string(),
            sub: "Project, Marlow Bakery".to_string(),
            row: None,
            fields: vec![
                bill_field("Status", "In progress"),
                bill_field("Owner", "Sarah"),
                bill_field("Due", "Jan 15, 2027"),
            ],
            groups: vec![SheetGroup {
                name: "Tasks".to_string(),
                add: Some(GroupAdd {
                    list: "task_list".to_string(),
                    set: parse_json(r#"{"project_id": 3}"#).expect("the picture's own JSON reads"),
                }),
                rows: vec![
                    row("Write the launch post", "To do", "Dec 23"),
                    row("Print menu cards", "In progress", "Dec 30"),
                ],
            }],
            blocks: Vec::new(),
            actions: Vec::new(),
            emails: Vec::new(),
            whatsapp: Vec::new(),
            layout: None,
            memory: Vec::new(),
        }
    }

    /// A made-up project whose group of tasks has no rows yet.
    fn sample_empty_group_sheet() -> Sheet {
        Sheet {
            title: "New project".to_string(),
            sub: "Project, Marlow Bakery".to_string(),
            row: None,
            fields: vec![bill_field("Status", "To do"), bill_field("Owner", "Sarah")],
            groups: vec![SheetGroup {
                name: "Tasks".to_string(),
                add: Some(GroupAdd {
                    list: "task_list".to_string(),
                    set: parse_json(r#"{"project_id": 3}"#).expect("the picture's own JSON reads"),
                }),
                rows: Vec::new(),
            }],
            blocks: Vec::new(),
            actions: Vec::new(),
            emails: Vec::new(),
            whatsapp: Vec::new(),
            layout: None,
            memory: Vec::new(),
        }
    }

    /// A bare sheet put into one state without a server.
    fn action_sheet_scene(
        window: &mut Window,
        cx: &mut App,
        sheet_data: Sheet,
        setup: impl FnOnce(&mut SheetView, &mut Window, &mut Context<SheetView>),
    ) -> AnyView {
        let sheet = cx.new(|cx| SheetView::new("Today", cx));
        sheet.update(cx, |sheet, cx| {
            sheet.show(sheet_data, cx);
            setup(sheet, window, cx);
        });
        cx.new(|_| SheetScene { sheet }).into()
    }

    /// The threads the sample record's emails show.
    fn sample_record_email_lines(now: i64) -> Vec<MailThreadLine> {
        let sam = || MailParty {
            name: Some("Sam Carter".to_string()),
            address: "sam@example.com".to_string(),
        };
        let owner = || MailParty {
            name: None,
            address: "owner@example.com".to_string(),
        };
        let line = |id: i64, people: Vec<MailParty>, preview: &str, ago: i64| -> MailThreadLine {
            MailThreadLine {
                id,
                people,
                subject: "Roof job".to_string(),
                preview: preview.to_string(),
                time: now - ago,
                unread: false,
                count: 1,
                attachments: false,
            }
        };
        vec![
            line(
                1,
                vec![sam(), owner()],
                "Can we move it to Friday? The rest looks good.",
                600,
            ),
            line(
                2,
                vec![owner(), sam()],
                "We can start the roof on Thursday, January 7.",
                26 * 3600,
            ),
            line(
                3,
                vec![sam(), owner()],
                "Here are the photos of the roof.",
                5 * 86_400,
            ),
        ]
    }

    /// A customer record with a Send email action and the person's emails with them.
    fn sample_record_emails_sheet() -> Sheet {
        let mut sheet = sample_bill_sheet(vec![ActionButton {
            label: "Send email".to_string(),
            act: String::new(),
            email: Some(ActionEmail {
                to: vec!["sam@example.com".to_string()],
                subject: "Roof job".to_string(),
                text: "Hi Sam,\n\nFriday works. The crew will be there at 8.".to_string(),
            }),
            whatsapp: None,
            ask: Vec::new(),
        }]);
        sheet.title = "Sam Carter".to_string();
        sheet.sub = "Customer since March 2025".to_string();
        sheet.fields = vec![
            bill_field("Phone", "(512) 555-0142"),
            bill_field("Email", "sam@example.com"),
            bill_field("Address", "12 Hill Road"),
            bill_field("Owes", "Nothing"),
        ];
        sheet.emails = vec!["sam@example.com".to_string()];
        sheet
    }

    fn record_emails_scene(window: &mut Window, cx: &mut App) -> AnyView {
        let lines = sample_record_email_lines(mail_now());
        action_sheet_scene(
            window,
            cx,
            sample_record_emails_sheet(),
            move |sheet, _, cx| {
                sheet.preview_emails(lines, 3, false, cx);
            },
        )
    }

    fn sheet_actions_rest(window: &mut Window, cx: &mut App) -> AnyView {
        action_sheet_scene(window, cx, sample_invoice_sheet(), |_, _, _| {})
    }

    fn sheet_actions_menu(window: &mut Window, cx: &mut App) -> AnyView {
        action_sheet_scene(
            window,
            cx,
            sample_many_actions_sheet(),
            |sheet, window, cx| {
                sheet.preview_action_menu_open(window, cx);
            },
        )
    }

    fn sheet_action_form(window: &mut Window, cx: &mut App) -> AnyView {
        action_sheet_scene(window, cx, sample_payment_sheet(), |sheet, window, cx| {
            sheet.preview_open_action("record_payment", window, cx);
            sheet.preview_action_fill("paid_on", "2026-12-20", cx);
            sheet.preview_action_fill("amount", "1250", cx);
        })
    }

    fn sheet_action_form_needed(window: &mut Window, cx: &mut App) -> AnyView {
        action_sheet_scene(window, cx, sample_payment_sheet(), |sheet, window, cx| {
            sheet.preview_open_action("record_payment", window, cx);
            sheet.preview_action_fill("paid_on", "2026-12-20", cx);
            sheet.preview_action_missing("amount", cx);
        })
    }

    fn sheet_action_refused(window: &mut Window, cx: &mut App) -> AnyView {
        action_sheet_scene(window, cx, sample_invoice_sheet(), |sheet, _, cx| {
            sheet.preview_action_refusal("This invoice is already paid.", cx);
        })
    }

    fn sheet_action_form_refused(window: &mut Window, cx: &mut App) -> AnyView {
        action_sheet_scene(window, cx, sample_payment_sheet(), |sheet, window, cx| {
            sheet.preview_open_action("record_payment", window, cx);
            sheet.preview_action_fill("paid_on", "2026-12-20", cx);
            sheet.preview_action_fill("amount", "1250", cx);
            sheet.preview_action_refusal("This invoice is already paid.", cx);
        })
    }

    fn sheet_action_working(window: &mut Window, cx: &mut App) -> AnyView {
        action_sheet_scene(window, cx, sample_invoice_sheet(), |sheet, _, cx| {
            sheet.preview_action_running(cx);
        })
    }

    fn sheet_group_new(window: &mut Window, cx: &mut App) -> AnyView {
        action_sheet_scene(window, cx, sample_project_sheet(), |_, _, _| {})
    }

    fn sheet_group_form(window: &mut Window, cx: &mut App) -> AnyView {
        action_sheet_scene(window, cx, sample_project_sheet(), |sheet, window, cx| {
            sheet.preview_open_group_form(0, "tasks", sample_task_fields(), None, window, cx);
            sheet.preview_fill_group("title", "Send the launch emails", cx);
            sheet.preview_fill_group("due_on", "2027-01-05", cx);
            sheet.preview_fill_group("stage", "In progress", cx);
            sheet.preview_fill_group("notes", "Two hundred invites, plain text.", cx);
        })
    }

    fn sheet_group_layout_form(window: &mut Window, cx: &mut App) -> AnyView {
        action_sheet_scene(window, cx, sample_project_sheet(), |sheet, window, cx| {
            let layout = parse_json(
                r#"[
                    [{"column": "Title", "grow": 2}, {"column": "Due", "width": 150}],
                    [{"column": "Stage", "width": 170},
                     {"column": "Notes", "grow": 2, "lines": 3, "label": "Notes for the crew"}]
                ]"#,
            )
            .expect("the sample form layout is JSON");
            sheet.preview_open_group_form(
                0,
                "tasks",
                sample_task_fields(),
                Some(layout),
                window,
                cx,
            );
            sheet.preview_fill_group("title", "Send the launch emails", cx);
            sheet.preview_fill_group("due_on", "2027-01-05", cx);
            sheet.preview_fill_group("stage", "In progress", cx);
            sheet.preview_fill_group("notes", "Two hundred invites, plain text.", cx);
        })
    }

    fn sheet_group_empty_new(window: &mut Window, cx: &mut App) -> AnyView {
        action_sheet_scene(window, cx, sample_empty_group_sheet(), |_, _, _| {})
    }

    fn window_sheet_action_form_900(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.open_sheet(
                SheetRef {
                    kind: "invoice".to_string(),
                    key: "1041".to_string(),
                },
                cx,
            );
            if let Some(sheet) = view.sheet().cloned() {
                sheet.update(cx, |sheet, cx| {
                    sheet.show(sample_payment_sheet(), cx);
                    sheet.preview_open_action("record_payment", window, cx);
                    sheet.preview_action_fill("paid_on", "2026-12-20", cx);
                    sheet.preview_action_fill("amount", "1250", cx);
                });
            }
        });
        view.into()
    }

    /// The print orders list with a look already applied: an optional column renamed, and
    /// columns hidden.
    fn arranged_print_orders(rename: Option<(&str, &str)>, hide: &[&str]) -> ListPage {
        let mut page = sample_print_orders();
        let mut look = blank_core::ListLook::default();
        if let Some((column, label)) = rename {
            look.labels.insert(column.to_string(), label.to_string());
        }
        for column in hide {
            look.hidden.push((*column).to_string());
        }
        let keep: Vec<usize> = page
            .columns
            .iter()
            .enumerate()
            .filter(|(_, column)| !hide.contains(&column.name.as_str()))
            .map(|(index, _)| index)
            .collect();
        page.columns = keep
            .iter()
            .map(|&index| {
                let mut column = page.columns[index].clone();
                if let Some(label) = look.labels.get(&column.name) {
                    column.label = label.clone();
                }
                column
            })
            .collect();
        page.rows = page
            .rows
            .into_iter()
            .map(|row| {
                keep.iter()
                    .map(|&index| row.get(index).cloned().flatten())
                    .collect()
            })
            .collect();
        if !page.keys.is_empty() {
            page.keys = page
                .keys
                .into_iter()
                .map(|row| {
                    keep.iter()
                        .map(|&index| row.get(index).cloned().flatten())
                        .collect()
                })
                .collect();
        }
        if let Some(edit) = &mut page.edit {
            edit.fields = keep
                .iter()
                .map(|&index| edit.fields.get(index).cloned().flatten())
                .collect();
        }
        page.look = look;
        page
    }

    fn list_column_menu_middle(window: &mut Window, cx: &mut App) -> AnyView {
        let view = print_orders_window(sample_print_orders(), window, cx);
        view.update(cx, |view, cx| {
            let list = view.list().clone();
            list.update(cx, |list, cx| {
                list.open_column_menu_for_scene("Progress", cx)
            });
        });
        view.into()
    }

    fn list_column_menu_first(window: &mut Window, cx: &mut App) -> AnyView {
        let view = print_orders_window(sample_print_orders(), window, cx);
        view.update(cx, |view, cx| {
            let list = view.list().clone();
            list.update(cx, |list, cx| list.open_column_menu_for_scene("Order", cx));
        });
        view.into()
    }

    fn list_column_rename(window: &mut Window, cx: &mut App) -> AnyView {
        let view = print_orders_window(sample_print_orders(), window, cx);
        view.update(cx, |view, cx| {
            let list = view.list().clone();
            list.update(cx, |list, cx| {
                list.start_column_rename_for_scene("Deposit", window, cx)
            });
        });
        view.into()
    }

    fn list_columns_hidden(window: &mut Window, cx: &mut App) -> AnyView {
        let page = arranged_print_orders(None, &["Phone", "Website"]);
        let view = print_orders_window(page, window, cx);
        view.update(cx, |view, cx| {
            let list = view.list().clone();
            list.update(cx, |list, cx| list.open_columns_list_for_scene(window, cx));
        });
        view.into()
    }

    fn list_columns_none(window: &mut Window, cx: &mut App) -> AnyView {
        let view = print_orders_window(sample_print_orders(), window, cx);
        view.update(cx, |view, cx| {
            let list = view.list().clone();
            list.update(cx, |list, cx| list.open_columns_list_for_scene(window, cx));
        });
        view.into()
    }

    fn list_add_column_choice(window: &mut Window, cx: &mut App) -> AnyView {
        let view = print_orders_window(sample_print_orders(), window, cx);
        view.update(cx, |view, cx| {
            let list = view.list().clone();
            list.update(cx, |list, cx| {
                list.open_add_column_form_for_scene(window, cx);
                list.choose_add_column_kind_for_scene("choice", cx);
                list.fill_add_column_for_scene("Priority", "", cx);
            });
        });
        view.into()
    }

    fn list_add_column_name_missing(window: &mut Window, cx: &mut App) -> AnyView {
        let view = print_orders_window(sample_print_orders(), window, cx);
        view.update(cx, |view, cx| {
            let list = view.list().clone();
            list.update(cx, |list, cx| {
                list.open_add_column_form_for_scene(window, cx);
                list.show_add_column_name_missing_for_scene(cx);
            });
        });
        view.into()
    }

    fn list_columns_renamed(window: &mut Window, cx: &mut App) -> AnyView {
        let page = arranged_print_orders(Some(("Order", "Job")), &[]);
        print_orders_window(page, window, cx).into()
    }

    fn list_columns_arranged_toast(window: &mut Window, cx: &mut App) -> AnyView {
        let page = arranged_print_orders(None, &["Website"]);
        let view = print_orders_window(page, window, cx);
        view.update(cx, |view, cx| {
            view.show_toast(
                "Hidden.",
                ToastTone::Good,
                Some(blank::attention::ToastAction::PutBack {
                    list: "print_orders".to_string(),
                    look: blank_core::ListLook::default(),
                }),
                cx,
            );
        });
        view.into()
    }

    /// The support tickets list after a block opens it with a filter, its chip showing.
    fn list_open_filters_scene(window: &mut Window, cx: &mut App) -> AnyView {
        let open = match Block::from_json(
            r#"{"kind":"number","label":"High priority","value":"2","opens":{"list":"tickets","filters":[{"column":"Priority","keep":["High"]}]}}"#,
        )
        .expect("the opening block reads")
        {
            Block::Number {
                opens: Some(open),
                ..
            } => open,
            other => panic!("expected a number block that opens a list, got {other:?}"),
        };
        let rows: Vec<Vec<Option<String>>> = ticket_rows()
            .into_iter()
            .filter(|row| row.get(1).and_then(|cell| cell.as_deref()) == Some("High"))
            .collect();
        let filtered = tickets_page(rows, Some(2));
        let view = cx.new(|cx| {
            BlankWindow::new(
                ticket_workspace(Vec::new(), Vec::new(), Vec::new()),
                sample_today(),
                window,
                cx,
            )
        });
        view.update(cx, |view, cx| {
            view.go_to(Place::List("tickets".to_string()), cx);
            let list = view.list().clone();
            list.update(cx, |list, cx| {
                list.set_list("tickets", cx);
                list.show(sample_tickets(), cx);
            });
            view.open_page_target(open, cx);
            list.update(cx, |list, cx| list.show(filtered, cx));
        });
        view.into()
    }

    struct TimelineScene {
        timeline: Entity<blank::timeline_view::TimelineView>,
    }

    impl Render for TimelineScene {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;
            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .p(px(24.0))
                .child(self.timeline.clone())
        }
    }

    type TimelineRow = (
        usize,
        &'static str,
        &'static str,
        &'static str,
        Option<&'static str>,
        Option<&'static str>,
        &'static [&'static str],
    );

    fn timeline_bars(rows: &[TimelineRow]) -> Vec<blank::timeline_view::TimelineBar> {
        rows.iter()
            .map(
                |(index, id, name, detail, start, end, after)| blank::timeline_view::TimelineBar {
                    row: Some(parse_json(&format!(r#"{{"id": {index}}}"#)).expect("a row key")),
                    id: Some((*id).to_string()),
                    name: (*name).to_string(),
                    detail: (*detail).to_string(),
                    start: start.map(str::to_string),
                    end: end.map(str::to_string),
                    after: after.iter().map(|id| (*id).to_string()).collect(),
                    opens: Some(SheetRef {
                        kind: "job".to_string(),
                        key: index.to_string(),
                    }),
                },
            )
            .collect()
    }

    fn timeline_sample_bars() -> Vec<blank::timeline_view::TimelineBar> {
        timeline_bars(&[
            (
                1,
                "crestline",
                "Crestline Roof",
                "North slope replacement",
                Some("2026-12-14"),
                Some("2026-12-23"),
                &[],
            ),
            (
                2,
                "kestrel",
                "Kestrel Foods",
                "Flat roof coating",
                Some("2026-12-21"),
                Some("2026-12-30"),
                &[],
            ),
            (
                3,
                "harbor",
                "Harbor Plumbing",
                "Yearly inspection",
                Some("2026-12-22"),
                Some("2026-12-22"),
                &[],
            ),
            (
                4,
                "bayside",
                "Bayside Freight",
                "Gutter repair",
                Some("2026-12-15"),
                Some("2026-12-18"),
                &[],
            ),
            (
                5,
                "marlow",
                "Marlow Bakery",
                "Skylight leak",
                Some("2026-12-28"),
                Some("2027-01-08"),
                &[],
            ),
            (
                6,
                "redwood",
                "Redwood Solar",
                "Panel mounts",
                Some("2026-12-19"),
                Some("2026-12-21"),
                &[],
            ),
            (
                7,
                "northstar",
                "Northstar Co.",
                "Second inspection",
                None,
                None,
                &[],
            ),
            (8, "summit", "Summit HVAC", "Site visit", None, None, &[]),
            (
                9,
                "ironwood",
                "Ironwood Storage",
                "Quote follow up",
                Some("2026-12-29"),
                Some("2027-01-05"),
                &[],
            ),
            (
                10,
                "vanguard",
                "Vanguard Cold Storage",
                "Roof replacement",
                Some("2027-01-04"),
                Some("2027-01-15"),
                &["crestline", "kestrel"],
            ),
            (
                11,
                "alder",
                "Alder & Finch Dental",
                "Yearly plan visit",
                Some("2026-12-16"),
                Some("2026-12-29"),
                &[],
            ),
            (
                12,
                "northgate",
                "Northgate School",
                "Gutter clean",
                Some("2026-12-10"),
                Some("2026-12-16"),
                &[],
            ),
        ])
    }

    fn timeline_scale_scene(scale: &'static str, cx: &mut App) -> AnyView {
        timeline_view_scene(timeline_sample_bars(), Some(scale), false, false, cx)
    }

    fn timeline_days_scene(_window: &mut Window, cx: &mut App) -> AnyView {
        timeline_scale_scene("days", cx)
    }

    fn timeline_weeks_scene(_window: &mut Window, cx: &mut App) -> AnyView {
        timeline_scale_scene("weeks", cx)
    }

    fn timeline_months_scene(_window: &mut Window, cx: &mut App) -> AnyView {
        timeline_scale_scene("months", cx)
    }

    fn timeline_view_scene(
        bars: Vec<blank::timeline_view::TimelineBar>,
        scale: Option<&str>,
        moving: bool,
        stretching: bool,
        cx: &mut App,
    ) -> AnyView {
        let scale = scale.map(str::to_string);
        let timeline = cx.new(move |cx| {
            let mut view = blank::timeline_view::TimelineView::new("2026-12-20", "Job", cx);
            view.show(&bars, cx);
            view.set_move_enabled(moving, cx);
            view.set_start_stretch_enabled(stretching, cx);
            view.set_end_stretch_enabled(stretching, cx);
            if let Some(scale) = scale {
                view.show_scale(&scale, cx);
            }
            view
        });
        cx.new(|_| TimelineScene { timeline }).into()
    }

    fn timeline_conflict_scene(_window: &mut Window, cx: &mut App) -> AnyView {
        let bars = timeline_bars(&[
            (
                1,
                "crestline",
                "Crestline Roof",
                "North slope replacement",
                Some("2026-12-08"),
                Some("2026-12-23"),
                &[],
            ),
            (
                2,
                "kestrel",
                "Kestrel Foods",
                "Flat roof coating",
                Some("2026-12-18"),
                Some("2026-12-30"),
                &["crestline"],
            ),
            (
                3,
                "northgate",
                "Northgate School",
                "Gutter clean",
                Some("2027-01-06"),
                Some("2027-01-10"),
                &["kestrel"],
            ),
        ]);
        timeline_view_scene(bars, Some("weeks"), false, false, cx)
    }

    fn timeline_out_of_view_scene(_window: &mut Window, cx: &mut App) -> AnyView {
        let bars = timeline_bars(&[
            (
                1,
                "crestline",
                "Crestline Roof",
                "North slope replacement",
                Some("2026-12-14"),
                Some("2026-12-23"),
                &[],
            ),
            (
                2,
                "kestrel",
                "Kestrel Foods",
                "Flat roof coating",
                Some("2026-12-18"),
                Some("2026-12-30"),
                &[],
            ),
            (
                3,
                "northgate",
                "Northgate School",
                "Gutter clean",
                Some("2026-10-05"),
                Some("2026-10-09"),
                &[],
            ),
            (
                4,
                "vanguard",
                "Vanguard Cold Storage",
                "Roof replacement",
                Some("2027-05-03"),
                Some("2027-05-14"),
                &[],
            ),
        ]);
        timeline_view_scene(bars, Some("weeks"), false, false, cx)
    }

    fn timeline_900_scene(_window: &mut Window, cx: &mut App) -> AnyView {
        timeline_scale_scene("weeks", cx)
    }

    fn timeline_empty_scene(_window: &mut Window, cx: &mut App) -> AnyView {
        timeline_view_scene(Vec::new(), Some("weeks"), false, false, cx)
    }

    fn timeline_many_scene(_window: &mut Window, cx: &mut App) -> AnyView {
        let bars = (0..500usize)
            .map(|index| {
                let month_index = index / 28;
                let within = index % 28;
                let total = 11 + month_index;
                let year = 2026 + total / 12;
                let month = total % 12 + 1;
                let start_day = within % 14 + 1;
                let end_day = start_day + (index * 3) % 14;
                let start = format!("{year:04}-{month:02}-{start_day:02}");
                let end = format!("{year:04}-{month:02}-{end_day:02}");
                blank::timeline_view::TimelineBar {
                    row: Some(parse_json(&format!(r#"{{"id": {index}}}"#)).expect("a row key")),
                    id: Some(format!("job{}", index + 1)),
                    name: format!("Job {}", index + 1),
                    detail: format!("Customer {}", index % 9 + 1),
                    start: Some(start),
                    end: Some(end),
                    after: Vec::new(),
                    opens: None,
                }
            })
            .collect();
        timeline_view_scene(bars, Some("months"), false, false, cx)
    }

    fn timeline_edit_scene(_window: &mut Window, cx: &mut App) -> AnyView {
        timeline_view_scene(timeline_sample_bars(), Some("weeks"), true, true, cx)
    }

    /// The bars of the link pictures: two come after the first, one stands alone.
    fn timeline_link_bars() -> Vec<blank::timeline_view::TimelineBar> {
        timeline_bars(&[
            (
                1,
                "crestline",
                "Crestline Roof",
                "North slope replacement",
                Some("2026-12-14"),
                Some("2026-12-18"),
                &[],
            ),
            (
                2,
                "kestrel",
                "Kestrel Foods",
                "Flat roof coating",
                Some("2026-12-20"),
                Some("2026-12-24"),
                &["crestline"],
            ),
            (
                3,
                "harbor",
                "Harbor Plumbing",
                "Yearly inspection",
                Some("2026-12-27"),
                Some("2026-12-30"),
                &[],
            ),
            (
                4,
                "marlow",
                "Marlow Bakery",
                "Skylight leak",
                Some("2026-12-28"),
                Some("2027-01-02"),
                &["crestline", "kestrel"],
            ),
        ])
    }

    fn timeline_link_scene(_window: &mut Window, cx: &mut App) -> AnyView {
        let bars = timeline_link_bars();
        let timeline = cx.new(move |cx| {
            let mut view = blank::timeline_view::TimelineView::new("2026-12-20", "Job", cx);
            view.show(&bars, cx);
            view.set_link_enabled(true, cx);
            view
        });
        cx.new(|_| TimelineScene { timeline }).into()
    }

    /// One page of the long leads list: `total` matching rows, `per_page` a page.
    fn long_list_page(page_no: usize, per_page: u32, total: u64) -> ListPage {
        let cell = |value: &str| Some(value.to_string());
        let size = u64::from(per_page);
        let pages = total.div_ceil(size.max(1)).max(1);
        let page_no = (page_no as u64).clamp(1, pages);
        let first = (page_no - 1) * size + 1;
        let last = (page_no * size).min(total);
        let rows = (first..=last)
            .map(|number| {
                vec![
                    Some(format!("Customer {number}")),
                    cell("Talking"),
                    cell("Send the updated quote"),
                    cell("Dec 18"),
                    cell("false"),
                    cell("$1,000"),
                ]
            })
            .collect();
        ListPage {
            columns: leads_columns(),
            rows,
            keys: Vec::new(),
            edit: None,
            row_keys: Vec::new(),
            matching: Some(total),
            look: blank_core::ListLook {
                per_page,
                ..Default::default()
            },
            views: Default::default(),
            whatsapp: None,
        }
    }

    /// The sample workspace with the leads list holding `count` rows.
    fn long_leads_workspace(count: u64) -> Workspace {
        let mut workspace = sample_workspace();
        workspace.lists[0].count = Some(count);
        workspace
    }

    /// A window on the leads list showing one page of a long list.
    fn paged_leads_window(
        page: ListPage,
        count: u64,
        page_no: usize,
        search: &str,
        open_pick: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        let view =
            cx.new(|cx| BlankWindow::new(long_leads_workspace(count), sample_today(), window, cx));
        let search = search.to_string();
        view.update(cx, |view, cx| {
            view.go_to(Place::List("leads".to_string()), cx);
            let list = view.list().clone();
            list.update(cx, |list, cx| {
                list.set_page_for_scene(page_no, cx);
                list.show(page, cx);
                if !search.is_empty() {
                    list.set_find_for_scene(None, &search, Vec::new(), None, false, cx);
                }
                if open_pick {
                    list.open_page_size_for_scene(cx);
                }
            });
        });
        view.into()
    }

    fn blank_window_list_pages_one(window: &mut Window, cx: &mut App) -> AnyView {
        paged_leads_window(
            long_list_page(1, 50, 4_120),
            4_120,
            1,
            "",
            false,
            window,
            cx,
        )
    }

    fn blank_window_list_pages_seven(window: &mut Window, cx: &mut App) -> AnyView {
        paged_leads_window(
            long_list_page(7, 50, 4_120),
            4_120,
            7,
            "",
            false,
            window,
            cx,
        )
    }

    fn blank_window_list_pages_last(window: &mut Window, cx: &mut App) -> AnyView {
        paged_leads_window(
            long_list_page(83, 50, 4_120),
            4_120,
            83,
            "",
            false,
            window,
            cx,
        )
    }

    fn blank_window_list_pages_pick(window: &mut Window, cx: &mut App) -> AnyView {
        paged_leads_window(long_list_page(1, 50, 4_120), 4_120, 1, "", true, window, cx)
    }

    fn blank_window_list_pages_search(window: &mut Window, cx: &mut App) -> AnyView {
        paged_leads_window(
            long_list_page(1, 50, 312),
            4_120,
            1,
            "Customer",
            false,
            window,
            cx,
        )
    }

    fn blank_window_list_pages_one_page(window: &mut Window, cx: &mut App) -> AnyView {
        paged_leads_window(long_list_page(1, 50, 41), 41, 1, "", false, window, cx)
    }

    fn blank_window_list_pages_900(window: &mut Window, cx: &mut App) -> AnyView {
        paged_leads_window(
            long_list_page(7, 50, 4_120),
            4_120,
            7,
            "",
            false,
            window,
            cx,
        )
    }

    fn blank_window_list_pages_narrow(window: &mut Window, cx: &mut App) -> AnyView {
        paged_leads_window(
            long_list_page(7, 50, 4_120),
            4_120,
            7,
            "",
            false,
            window,
            cx,
        )
    }

    /// A wide print orders list with more rows than one page holds.
    fn sideways_paged_orders() -> ListPage {
        let mut page = sideways_print_orders();
        let base = page.rows.clone();
        page.rows = (0..50)
            .map(|index| {
                let mut row = base[index % base.len()].clone();
                row[0] = Some(format!("Order {}", index + 1));
                row
            })
            .collect();
        page.keys.clear();
        page.row_keys.clear();
        page.matching = Some(60);
        page.look.per_page = 50;
        page
    }

    fn blank_window_list_pages_sideways(window: &mut Window, cx: &mut App) -> AnyView {
        let mut workspace = print_orders_workspace();
        workspace.lists[0].count = Some(60);
        let view = cx.new(|cx| BlankWindow::new(workspace, sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.go_to(Place::List("print_orders".to_string()), cx);
            let list = view.list().clone();
            list.update(cx, |list, cx| {
                list.set_list("print_orders", cx);
                list.show(sideways_paged_orders(), cx);
                list.scroll_sideways_for_scene(0.5, 1040.0, cx);
            });
        });
        view.into()
    }

    /// The twelve bars of the timeline block pictures: three come after another bar, and
    /// the first of those arrows is bad because its bar starts before the earlier ends.
    const PAGE_TIMELINE_BARS: &str = r#"
        {"name": "Crestline Roof", "detail": "North slope replacement", "start": "2026-12-10",
         "end": "2026-12-23", "id": "crestline", "sheet": "job", "key": "31"},
        {"name": "Kestrel Foods", "detail": "Flat roof coating", "start": "2026-12-16",
         "end": "2026-12-28", "id": "kestrel", "after": "crestline", "sheet": "job", "key": "32"},
        {"name": "Harbor Plumbing", "detail": "Yearly inspection", "start": "2026-12-21",
         "end": "2026-12-23", "id": "harbor", "sheet": "job", "key": "33"},
        {"name": "Bayside Freight", "detail": "Gutter repair", "start": "2026-12-29",
         "end": "2027-01-06", "id": "bayside", "after": "kestrel", "sheet": "job", "key": "34"},
        {"name": "Marlow Bakery", "detail": "Skylight leak", "start": "2026-12-28",
         "end": "2027-01-08", "id": "marlow", "sheet": "job", "key": "35"},
        {"name": "Redwood Solar", "detail": "Panel mounts", "start": "2026-12-19",
         "end": "2026-12-22", "id": "redwood", "sheet": "job", "key": "36"},
        {"name": "Alder & Finch Dental", "detail": "Skylight seals", "start": "2026-12-15",
         "end": "2026-12-24", "id": "alder", "sheet": "job", "key": "37"},
        {"name": "Northgate School", "detail": "Gutter clean", "start": "2026-12-12",
         "end": "2026-12-17", "id": "northgate", "sheet": "job", "key": "38"},
        {"name": "Summit HVAC", "detail": "Plant room visit", "start": "2026-12-24",
         "end": "2026-12-30", "id": "summit", "sheet": "job", "key": "39"},
        {"name": "Ironwood Storage", "detail": "Quote follow up", "start": "2027-01-02",
         "end": "2027-01-12", "id": "ironwood", "after": ["harbor"], "sheet": "job", "key": "40"},
        {"name": "Vanguard Cold Storage", "detail": "Roof replacement", "start": "2027-01-05",
         "end": "2027-01-16", "id": "vanguard", "sheet": "job", "key": "41"},
        {"name": "Northstar Co.", "detail": "Second inspection", "start": "2026-12-22",
         "end": "2026-12-29", "id": "northstar", "sheet": "job", "key": "42"}
    "#;

    /// A timeline block's JSON with `extra` layout keys.
    fn page_timeline_block_json(extra: &str) -> String {
        format!(
            r#"{{"kind": "timeline", "title": "Jobs under way"{extra}, "bars": [{PAGE_TIMELINE_BARS}]}}"#
        )
    }

    /// The page of the main timeline pictures: two figures over twelve bars.
    fn sample_page_timeline() -> blank_core::Page {
        let built = format!(
            r#"{{"rows": [
                [{{"kind": "number", "label": "Open jobs", "value": "12"}},
                 {{"kind": "number", "label": "Unpaid", "value": "$8,450", "note": "3 invoices overdue", "tone": "bad"}}],
                [{}]
            ]}}"#,
            page_timeline_block_json(r#", "height": 600"#)
        );
        blank_core::Page::from_json(&built).expect("the sample timeline page reads")
    }

    /// The page with a timeline block beside a chart in one row.
    fn sample_page_timeline_chart() -> blank_core::Page {
        let built = format!(
            r#"{{"rows": [[
                {},
                {{"kind": "chart", "shape": "bar", "title": "Jobs by month", "grow": 1,
                  "labels": ["Sep", "Oct", "Nov", "Dec"],
                  "series": [{{"name": "Started", "values": [6, 9, 7, 11]}},
                             {{"name": "Finished", "values": [5, 8, 8, 6]}}]}}
            ]]}}"#,
            page_timeline_block_json(r#", "grow": 2, "height": 560"#)
        );
        blank_core::Page::from_json(&built).expect("the sample timeline chart page reads")
    }

    fn page_timeline_window(window: &mut Window, cx: &mut App) -> AnyView {
        let view = overview_window(window, cx);
        view.update(cx, |view, cx| {
            view.page().clone().update(cx, |page, cx| {
                page.show_on_day(sample_page_timeline(), Some("2026-12-20"), cx)
            });
        });
        view.into()
    }

    fn page_timeline_weeks_window(window: &mut Window, cx: &mut App) -> AnyView {
        page_timeline_window(window, cx)
    }

    fn page_timeline_chart_window(window: &mut Window, cx: &mut App) -> AnyView {
        let view = overview_window(window, cx);
        view.update(cx, |view, cx| {
            view.page().clone().update(cx, |page, cx| {
                page.show_on_day(sample_page_timeline_chart(), Some("2026-12-20"), cx)
            });
        });
        view.into()
    }

    /// The sample Jobs list with an end column and time fields, for the calendar pictures.
    fn jobs_time_page() -> ListPage {
        let mut page = jobs_with_calendar(ListViewKind::Calendar, true);
        page.views.calendar.as_mut().expect("a calendar").end = Some("Ends".to_string());
        let field = |column: &str, kind: FieldKind| FieldSpec {
            column: column.to_string(),
            kind,
            required: false,
            choices: Vec::new(),
        };
        page.columns.swap(2, 3);
        for row in &mut page.rows {
            row.swap(2, 3);
            row.truncate(4);
        }
        for keys in &mut page.keys {
            keys.swap(2, 3);
            keys.truncate(4);
        }
        page.columns.truncate(4);
        page.columns[2].width = Some(240.0);
        page.columns[3].name = "Ends".to_string();
        page.columns[3].label = "Ends".to_string();
        page.columns[3].kind = ColumnKind::Date;
        page.columns[3].width = Some(240.0);
        page.edit = Some(ListEdit {
            table: "jobs".to_string(),
            fields: vec![
                Some(field("title", FieldKind::Text)),
                Some(field("customer", FieldKind::Text)),
                Some(field("starts_at", FieldKind::Moment)),
                Some(field("ends_at", FieldKind::Moment)),
            ],
            can_add: true,
            can_delete: true,
        });
        page
    }

    /// The Jobs list's calendar rows for December, with timed rows and two long items.
    fn jobs_time_calendar() -> CalendarPage {
        let mut calendar = sample_jobs_calendar(None);
        let mut items = sample_job_rows();
        calendar.move_day = Some(DayMove {
            table: "jobs".to_string(),
            column: "starts_at".to_string(),
            time: true,
            end: Some(blank_core::SpanColumn {
                column: "ends_at".to_string(),
                time: true,
            }),
        });
        calendar.add = Some(CalendarAdd {
            field: "Starts".to_string(),
            column: "starts_at".to_string(),
            time: true,
            end: Some(blank_core::CalendarAddEnd {
                field: "Ends".to_string(),
                column: "ends_at".to_string(),
                time: true,
            }),
        });
        let minutes = [
            None,
            Some(870),
            Some(840),
            Some(552),
            None,
            Some(660),
            None,
            Some(945),
        ];
        for (item, minute) in items.iter_mut().zip(minutes) {
            item.minute = minute;
            if item.name == "Leak repair" {
                item.end_day = Some("2026-12-23".to_string());
            } else if item.name == "Flashing replacement" {
                item.time = Some("4:00 pm".to_string());
                item.minute = Some(960);
            } else if item.name == "Gutter guard fit" {
                item.time = None;
                item.minute = None;
                item.end_day = Some("2026-12-30".to_string());
            }
        }
        let mut extra = |index: usize,
                         day: &str,
                         minute: u16,
                         time: &str,
                         end_minute: Option<u16>,
                         end_time: Option<&str>,
                         name: &str,
                         detail: &str| {
            items.push(CalendarItemRow {
                day: day.to_string(),
                time: Some(time.to_string()),
                minute: Some(minute),
                end_day: end_minute.map(|_| day.to_string()),
                end_time: end_time.map(str::to_string),
                end_minute,
                name: name.to_string(),
                detail: detail.to_string(),
                row_key: Some(stored(&format!(r#"{{"id": {}}}"#, index + 20))),
                opens: Some(SheetRef {
                    kind: "job".to_string(),
                    key: (index + 20).to_string(),
                }),
            });
        };
        extra(
            0,
            "2026-12-21",
            510,
            "8:30 am",
            Some(660),
            Some("11:00 am"),
            "Harbor Plumbing",
            "Yearly inspection",
        );
        extra(
            1,
            "2026-12-22",
            810,
            "1:30 pm",
            None,
            None,
            "Marlow Bakery",
            "Skylight leak",
        );
        extra(
            2,
            "2026-12-23",
            555,
            "9:15 am",
            Some(645),
            Some("10:45 am"),
            "Redwood Solar",
            "Panel mounts",
        );
        calendar.days = filled_calendar_days(&items);
        calendar
    }

    fn jobs_week_window(form: bool, window: &mut Window, cx: &mut App) -> Entity<BlankWindow> {
        let view = calendar_list_window(
            jobs_time_page(),
            jobs_time_calendar(),
            "2026-12-23",
            window,
            cx,
        );
        let list = view.read(cx).list().clone();
        list.update(cx, |list, cx| {
            list.show_calendar_week_for_picture("2026-12-23", window, cx);
            list.set_calendar_now_for_picture(630, cx);
            if form {
                list.open_new_row_with_values(
                    &[
                        ("Starts", "2026-12-23 9:30 am"),
                        ("Ends", "2026-12-23 10:30 am"),
                    ],
                    window,
                    cx,
                );
            }
        });
        view
    }

    fn blank_window_list_views_calendar_week(window: &mut Window, cx: &mut App) -> AnyView {
        jobs_week_window(false, window, cx).into()
    }

    fn blank_window_list_views_calendar_week_form(window: &mut Window, cx: &mut App) -> AnyView {
        jobs_week_window(true, window, cx).into()
    }

    fn blank_window_list_views_calendar_long(window: &mut Window, cx: &mut App) -> AnyView {
        calendar_list_window(
            jobs_time_page(),
            jobs_time_calendar(),
            "2026-12-23",
            window,
            cx,
        )
        .into()
    }

    /// One day of a test list calendar with `count` rows in all and `shown` rows to read.
    fn calendar_day_with_jobs(
        day: &str,
        count: u64,
        shown: usize,
        first_id: usize,
    ) -> CalendarDayPage {
        let items = (0..shown)
            .map(|index| {
                let minute = 480 + (index as u16 % 8) * 60;
                let time = clock_words(minute);
                let id = first_id + index;
                CalendarItemRow {
                    day: day.to_string(),
                    time: Some(time),
                    minute: Some(minute),
                    end_day: None,
                    end_time: None,
                    end_minute: None,
                    name: format!("Job {}", id + 1),
                    detail: "Crew visit".to_string(),
                    row_key: Some(stored(&format!(r#"{{"id": {}}}"#, id + 100))),
                    opens: Some(SheetRef {
                        kind: "job".to_string(),
                        key: (id + 100).to_string(),
                    }),
                }
            })
            .collect();
        CalendarDayPage {
            day: day.to_string(),
            count,
            items,
        }
    }

    /// A month whose days hold 0, 3, 55 and 1,204 rows, with the day of 55 showing 8
    /// rows or its first 50.
    fn counted_month_calendar(opened: bool) -> CalendarPage {
        let mut page = sample_jobs_calendar(None);
        page.days = vec![
            calendar_day_with_jobs("2026-12-08", 3, 3, 10),
            calendar_day_with_jobs("2026-12-15", 55, if opened { 50 } else { 8 }, 20),
            calendar_day_with_jobs("2026-12-22", 1204, 8, 80),
        ];
        page
    }

    fn blank_window_list_views_calendar_counts(window: &mut Window, cx: &mut App) -> AnyView {
        calendar_list_window(
            jobs_with_calendar(ListViewKind::Calendar, true),
            counted_month_calendar(false),
            "2026-12-20",
            window,
            cx,
        )
        .into()
    }

    fn blank_window_list_views_calendar_counts_open(window: &mut Window, cx: &mut App) -> AnyView {
        let view = calendar_list_window(
            jobs_with_calendar(ListViewKind::Calendar, true),
            counted_month_calendar(true),
            "2026-12-20",
            window,
            cx,
        );
        view.update(cx, |view, cx| {
            let list = view.list().clone();
            list.update(cx, |list, cx| {
                list.open_calendar_day_for_picture("2026-12-15", window, cx);
            });
        });
        view.into()
    }

    /// A week with a day of 180 rows showing its first 50, and 130 more under its bars.
    fn counted_week_calendar() -> CalendarPage {
        let mut calendar = jobs_time_calendar();
        let bar = CalendarItemRow {
            day: "2026-12-21".to_string(),
            time: None,
            minute: None,
            end_day: Some("2026-12-23".to_string()),
            end_time: None,
            end_minute: None,
            name: "Winter stock check".to_string(),
            detail: "All depots".to_string(),
            row_key: Some(stored(r#"{"id": 900}"#)),
            opens: Some(SheetRef {
                kind: "job".to_string(),
                key: "900".to_string(),
            }),
        };
        let mut day_items = vec![bar.clone()];
        for index in 0..49u16 {
            let minute = 360 + index * 20;
            let id = 901 + index;
            day_items.push(CalendarItemRow {
                day: "2026-12-23".to_string(),
                time: Some(clock_words(minute)),
                minute: Some(minute),
                end_day: None,
                end_time: None,
                end_minute: None,
                name: format!("Crew job {}", index + 1),
                detail: "On site".to_string(),
                row_key: Some(stored(&format!(r#"{{"id": {id}}}"#))),
                opens: Some(SheetRef {
                    kind: "job".to_string(),
                    key: id.to_string(),
                }),
            });
        }
        calendar.days = vec![
            CalendarDayPage {
                day: "2026-12-21".to_string(),
                count: 1,
                items: vec![bar.clone()],
            },
            CalendarDayPage {
                day: "2026-12-22".to_string(),
                count: 1,
                items: vec![bar],
            },
            CalendarDayPage {
                day: "2026-12-23".to_string(),
                count: 180,
                items: day_items,
            },
        ];
        calendar
    }

    fn blank_window_list_views_calendar_week_more(window: &mut Window, cx: &mut App) -> AnyView {
        let view = calendar_list_window(
            jobs_time_page(),
            counted_week_calendar(),
            "2026-12-23",
            window,
            cx,
        );
        view.update(cx, |view, cx| {
            let list = view.list().clone();
            list.update(cx, |list, cx| {
                list.show_calendar_week_for_picture("2026-12-23", window, cx);
                list.set_calendar_now_for_picture(630, cx);
            });
        });
        view.into()
    }

    fn sample_calendar_only_page() -> blank_core::Page {
        blank_core::Page {
            rows: vec![vec![calendar_block(
                "Visits and due dates",
                calendar_busy_items(),
            )]],
            layout: Vec::new(),
        }
    }

    fn page_calendar_only(window: &mut Window, cx: &mut App) -> AnyView {
        let view = overview_window(window, cx);
        view.update(cx, |view, cx| {
            view.page().clone().update(cx, |page, cx| {
                page.show_on_day(sample_calendar_only_page(), Some("2026-12-20"), cx)
            });
        });
        view.into()
    }

    fn scenes() -> Vec<Scene> {
        vec![
            Scene {
                name: "mail-inbox",
                size: (1440.0, 900.0),
                build: mail_inbox,
                hover: None,
            },
            Scene {
                name: "mail-long",
                size: (1440.0, 900.0),
                build: mail_long,
                hover: None,
            },
            Scene {
                name: "mail-long-small",
                size: (900.0, 620.0),
                build: mail_long,
                hover: None,
            },
            Scene {
                name: "mail-getting",
                size: (1440.0, 900.0),
                build: mail_getting,
                hover: None,
            },
            Scene {
                name: "window",
                size: (1440.0, 900.0),
                build: blank_window,
                hover: Some((200.0, 22.0)),
            },
            Scene {
                name: "window-name",
                size: (1440.0, 900.0),
                build: blank_window_name,
                hover: Some((70.0, 129.0)),
            },
            Scene {
                name: "window-small",
                size: (640.0, 420.0),
                build: blank_window,
                hover: None,
            },
            Scene {
                name: "window-day",
                size: (1440.0, 900.0),
                build: blank_window_day,
                hover: None,
            },
            Scene {
                name: "window-tour-today",
                size: (1440.0, 900.0),
                build: blank_window_tour_today,
                hover: None,
            },
            Scene {
                name: "window-tour-tab",
                size: (1440.0, 900.0),
                build: blank_window_tour_tab,
                hover: None,
            },
            Scene {
                name: "window-tour-email",
                size: (1440.0, 900.0),
                build: blank_window_tour_email,
                hover: None,
            },
            Scene {
                name: "window-tour-files",
                size: (1440.0, 900.0),
                build: blank_window_tour_files,
                hover: None,
            },
            Scene {
                name: "window-tour-last",
                size: (1440.0, 900.0),
                build: blank_window_tour_last,
                hover: None,
            },
            Scene {
                name: "window-first-run-mail",
                size: (1440.0, 900.0),
                build: window_first_run_mail,
                hover: None,
            },
            Scene {
                name: "window-mail-connect",
                size: (1440.0, 900.0),
                build: blank_window_mail_connect,
                hover: None,
            },
            Scene {
                name: "window-mail-connect-small",
                size: (640.0, 900.0),
                build: blank_window_mail_connect,
                hover: None,
            },
            Scene {
                name: "window-list",
                size: (1440.0, 900.0),
                build: blank_window_list,
                hover: Some((400.0, 270.0)),
            },
            Scene {
                name: "window-list-small",
                size: (640.0, 420.0),
                build: blank_window_list_small,
                hover: None,
            },
            Scene {
                name: "window-list-beside",
                size: (1440.0, 900.0),
                build: blank_window_list_beside,
                hover: None,
            },
            Scene {
                name: "window-sheet-layout",
                size: (1440.0, 900.0),
                build: blank_window_sheet_layout,
                hover: None,
            },
            Scene {
                name: "window-list-beside-layout",
                size: (1440.0, 900.0),
                build: blank_window_list_beside_layout,
                hover: None,
            },
            Scene {
                name: "window-list-beside-900",
                size: (900.0, 900.0),
                build: blank_window_list_beside,
                hover: None,
            },
            Scene {
                name: "window-list-narrow",
                size: (760.0, 520.0),
                build: blank_window_list,
                hover: None,
            },
            Scene {
                name: "window-list-scopes",
                size: (1440.0, 900.0),
                build: blank_window_list_scopes,
                hover: Some((290.0, 82.0)),
            },
            Scene {
                name: "window-list-scope",
                size: (1440.0, 900.0),
                build: blank_window_list_scope,
                hover: None,
            },
            Scene {
                name: "window-list-scopes-small",
                size: (640.0, 420.0),
                build: blank_window_list_scopes,
                hover: None,
            },
            Scene {
                name: "window-list-aside",
                size: (1440.0, 900.0),
                build: blank_window_list_aside,
                hover: None,
            },
            Scene {
                name: "window-list-aside-scope",
                size: (1440.0, 900.0),
                build: blank_window_list_aside_scope,
                hover: None,
            },
            Scene {
                name: "window-list-aside-small",
                size: (640.0, 420.0),
                build: blank_window_list_aside,
                hover: None,
            },
            Scene {
                name: "window-list-empty",
                size: (1440.0, 900.0),
                build: blank_window_list_empty,
                hover: None,
            },
            Scene {
                name: "window-list-failed",
                size: (1440.0, 900.0),
                build: blank_window_list_failed,
                hover: None,
            },
            Scene {
                name: "window-list-long",
                size: (1440.0, 900.0),
                build: blank_window_list_long,
                hover: None,
            },
            Scene {
                name: "window-reply",
                size: (1440.0, 900.0),
                build: blank_window_reply,
                hover: None,
            },
            Scene {
                name: "window-reply-long",
                size: (1440.0, 900.0),
                build: blank_window_reply_long,
                hover: None,
            },
            Scene {
                name: "window-reply-small",
                size: (640.0, 420.0),
                build: blank_window_reply_long,
                hover: None,
            },
            Scene {
                name: "window-list-views-list",
                size: (1440.0, 900.0),
                build: blank_window_list_views_list,
                hover: None,
            },
            Scene {
                name: "window-list-views-board",
                size: (1440.0, 900.0),
                build: blank_window_list_views_board,
                hover: None,
            },
            Scene {
                name: "window-list-views-board-search",
                size: (1440.0, 900.0),
                build: blank_window_list_views_board_search,
                hover: None,
            },
            Scene {
                name: "window-list-views-board-not-set",
                size: (1440.0, 900.0),
                build: blank_window_list_views_board_not_set,
                hover: None,
            },
            Scene {
                name: "window-list-views-board-more",
                size: (1440.0, 900.0),
                build: blank_window_list_views_board_more,
                hover: None,
            },
            Scene {
                name: "window-list-views-board-scopes",
                size: (1440.0, 900.0),
                build: blank_window_list_views_board_scopes,
                hover: None,
            },
            Scene {
                name: "window-list-views-calendar",
                size: (1440.0, 900.0),
                build: blank_window_list_views_calendar,
                hover: None,
            },
            Scene {
                name: "window-list-views-calendar-only",
                size: (1440.0, 900.0),
                build: blank_window_list_views_calendar_only,
                hover: None,
            },
            Scene {
                name: "window-list-views-calendar-more",
                size: (1440.0, 900.0),
                build: blank_window_list_views_calendar_more,
                hover: None,
            },
            Scene {
                name: "window-list-views-calendar-plus",
                size: (1440.0, 900.0),
                build: blank_window_list_views_calendar,
                hover: Some((806.0, 429.0)),
            },
            Scene {
                name: "window-list-views-calendar-900",
                size: (900.0, 900.0),
                build: blank_window_list_views_calendar,
                hover: None,
            },
            Scene {
                name: "window-list-views-timeline",
                size: (1440.0, 900.0),
                build: blank_window_list_views_timeline,
                hover: None,
            },
            Scene {
                name: "window-list-views-timeline-days",
                size: (1440.0, 900.0),
                build: blank_window_list_views_timeline_days,
                hover: None,
            },
            Scene {
                name: "window-list-views-timeline-months",
                size: (1440.0, 900.0),
                build: blank_window_list_views_timeline_months,
                hover: None,
            },
            Scene {
                name: "window-list-views-timeline-more",
                size: (1440.0, 900.0),
                build: blank_window_list_views_timeline_more,
                hover: None,
            },
            Scene {
                name: "window-list-views-timeline-only",
                size: (1440.0, 900.0),
                build: blank_window_list_views_timeline_only,
                hover: None,
            },
            Scene {
                name: "window-list-views-timeline-900",
                size: (900.0, 900.0),
                build: blank_window_list_views_timeline,
                hover: None,
            },
            Scene {
                name: "window-list-views-900",
                size: (900.0, 900.0),
                build: blank_window_list_views_list,
                hover: None,
            },
            Scene {
                name: "window-list-no-views",
                size: (1440.0, 900.0),
                build: blank_window_list_no_views,
                hover: None,
            },
            Scene {
                name: "window-list-views-sideways",
                size: (1040.0, 720.0),
                build: blank_window_list_views_sideways,
                hover: None,
            },
            Scene {
                name: "window-list-links",
                size: (1440.0, 900.0),
                build: blank_window_list_links,
                hover: Some((600.0, 156.0)),
            },
            Scene {
                name: "window-sheet",
                size: (1440.0, 900.0),
                build: blank_window_sheet,
                hover: None,
            },
            Scene {
                name: "window-sheet-linked",
                size: (1440.0, 900.0),
                build: blank_window_sheet_linked,
                hover: Some((160.0, 177.0)),
            },
            Scene {
                name: "window-sheet-small",
                size: (640.0, 420.0),
                build: blank_window_sheet_small,
                hover: None,
            },
            Scene {
                name: "window-sheet-missing",
                size: (1440.0, 900.0),
                build: blank_window_sheet_missing,
                hover: None,
            },
            Scene {
                name: "window-sheet-failed",
                size: (1440.0, 900.0),
                build: blank_window_sheet_failed,
                hover: None,
            },
            Scene {
                name: "window-empty",
                size: (1440.0, 900.0),
                build: blank_window_empty,
                hover: None,
            },
            Scene {
                name: "window-could-not-open",
                size: (1440.0, 900.0),
                build: blank_window_could_not_open,
                hover: None,
            },
            Scene {
                name: "window-starting-again",
                size: (1440.0, 900.0),
                build: blank_window_starting_again,
                hover: None,
            },
            Scene {
                name: "window-notice",
                size: (1440.0, 900.0),
                build: blank_window_notice,
                hover: Some((1350.0, 22.0)),
            },
            Scene {
                name: "window-update-notice",
                size: (1440.0, 900.0),
                build: window_update_notice,
                hover: None,
            },
            Scene {
                name: "window-notice-small",
                size: (640.0, 420.0),
                build: blank_window_notice,
                hover: None,
            },
            Scene {
                name: "window-approved",
                size: (1440.0, 900.0),
                build: blank_window_approved,
                hover: None,
            },
            Scene {
                name: "today-open",
                size: (1440.0, 900.0),
                build: blank_window_open,
                hover: Some((400.0, 440.0)),
            },
            Scene {
                name: "today-open-approved",
                size: (1440.0, 900.0),
                build: blank_window_open_approved,
                hover: None,
            },
            Scene {
                name: "today-batch",
                size: (1440.0, 900.0),
                build: blank_window_batch,
                hover: None,
            },
            Scene {
                name: "today-menu-open",
                size: (1440.0, 900.0),
                build: blank_window_today_menu,
                hover: None,
            },
            Scene {
                name: "scheduled",
                size: (1440.0, 900.0),
                build: blank_window_scheduled,
                hover: None,
            },
            Scene {
                name: "scheduled-small",
                size: (640.0, 420.0),
                build: blank_window_scheduled,
                hover: None,
            },
            Scene {
                name: "scheduled-running",
                size: (1440.0, 900.0),
                build: blank_window_scheduled_running,
                hover: None,
            },
            Scene {
                name: "scheduled-failed",
                size: (1440.0, 900.0),
                build: blank_window_scheduled_failed,
                hover: None,
            },
            Scene {
                name: "scheduled-time",
                size: (1440.0, 900.0),
                build: blank_window_scheduled_time,
                hover: None,
            },
            Scene {
                name: "scheduled-empty",
                size: (1440.0, 900.0),
                build: blank_window_scheduled_empty,
                hover: None,
            },
            Scene {
                name: "today-states",
                size: (960.0, 414.0),
                build: today_states,
                hover: None,
            },
            Scene {
                name: "buttons",
                size: (720.0, 280.0),
                build: buttons_gallery,
                hover: Some((190.0, 68.0)),
            },
            Scene {
                name: "back-link",
                size: (240.0, 72.0),
                build: back_link_gallery,
                hover: Some((60.0, 36.0)),
            },
            Scene {
                name: "ring",
                size: (120.0, 80.0),
                build: ring_gallery,
                hover: None,
            },
            Scene {
                name: "logo",
                size: (280.0, 80.0),
                build: logo_gallery,
                hover: None,
            },
            Scene {
                name: "view-header",
                size: (480.0, 120.0),
                build: view_header_gallery,
                hover: Some((190.0, 38.0)),
            },
            Scene {
                name: "view-header-aside",
                size: (720.0, 180.0),
                build: view_header_aside_gallery,
                hover: None,
            },
            Scene {
                name: "top-bar",
                size: (960.0, 96.0),
                build: top_bar_gallery,
                hover: Some((938.0, 74.0)),
            },
            Scene {
                name: "top-bar-small",
                size: (640.0, 44.0),
                build: top_bar_small_gallery,
                hover: None,
            },
            Scene {
                name: "top-bar-steps-1",
                size: (960.0, 44.0),
                build: top_bar_steps_1,
                hover: None,
            },
            Scene {
                name: "top-bar-steps-2",
                size: (960.0, 44.0),
                build: top_bar_steps_2,
                hover: None,
            },
            Scene {
                name: "top-bar-steps-3",
                size: (960.0, 44.0),
                build: top_bar_steps_3,
                hover: None,
            },
            Scene {
                name: "top-bar-steps-small",
                size: (640.0, 44.0),
                build: top_bar_steps_2,
                hover: None,
            },
            Scene {
                name: "sheet",
                size: (1440.0, 680.0),
                build: sheet_scene,
                hover: Some((300.0, 291.0)),
            },
            Scene {
                name: "settings",
                size: (1440.0, 680.0),
                build: settings,
                hover: None,
            },
            Scene {
                name: "settings-voice",
                size: (1440.0, 680.0),
                build: settings_voice,
                hover: None,
            },
            Scene {
                name: "settings-voice-downloading",
                size: (1440.0, 680.0),
                build: settings_voice_downloading,
                hover: None,
            },
            Scene {
                name: "settings-voice-failed",
                size: (1440.0, 680.0),
                build: settings_voice_failed,
                hover: None,
            },
            Scene {
                name: "settings-not-signed-in",
                size: (1440.0, 680.0),
                build: settings_not_signed_in,
                hover: None,
            },
            Scene {
                name: "settings-not-installed",
                size: (1440.0, 680.0),
                build: settings_not_installed,
                hover: None,
            },
            Scene {
                name: "settings-email",
                size: (1440.0, 680.0),
                build: settings_email,
                hover: None,
            },
            Scene {
                name: "settings-email-disconnect",
                size: (1440.0, 680.0),
                build: settings_email_disconnect,
                hover: None,
            },
            Scene {
                name: "settings-email-none",
                size: (1440.0, 680.0),
                build: settings_email_none,
                hover: None,
            },
            Scene {
                name: "settings-states",
                size: (960.0, 1291.0),
                build: settings_states,
                hover: None,
            },
            Scene {
                name: "settings-small",
                size: (640.0, 420.0),
                build: settings_not_signed_in,
                hover: None,
            },
            Scene {
                name: "settings-set-up",
                size: (1440.0, 680.0),
                build: settings_set_up,
                hover: None,
            },
            Scene {
                name: "settings-update-version",
                size: (1440.0, 520.0),
                build: settings_update_version,
                hover: None,
            },
            Scene {
                name: "settings-update-check",
                size: (1440.0, 520.0),
                build: settings_update_check,
                hover: None,
            },
            Scene {
                name: "settings-update-checking",
                size: (1440.0, 520.0),
                build: settings_update_checking,
                hover: None,
            },
            Scene {
                name: "settings-update-up-to-date",
                size: (1440.0, 520.0),
                build: settings_update_up_to_date,
                hover: None,
            },
            Scene {
                name: "settings-update-downloading",
                size: (1440.0, 520.0),
                build: settings_update_downloading,
                hover: None,
            },
            Scene {
                name: "settings-update-ready",
                size: (1440.0, 520.0),
                build: settings_update_ready,
                hover: None,
            },
            Scene {
                name: "settings-update-unreachable",
                size: (1440.0, 520.0),
                build: settings_update_unreachable,
                hover: None,
            },
            Scene {
                name: "settings-update-failed",
                size: (1440.0, 520.0),
                build: settings_update_failed,
                hover: None,
            },
            Scene {
                name: "settings-update-not-writable",
                size: (1440.0, 520.0),
                build: settings_update_not_writable,
                hover: None,
            },
            Scene {
                name: "settings-installing",
                size: (1440.0, 680.0),
                build: settings_installing,
                hover: None,
            },
            Scene {
                name: "settings-sign-in",
                size: (1440.0, 680.0),
                build: settings_sign_in,
                hover: None,
            },
            Scene {
                name: "settings-signing-in",
                size: (1440.0, 680.0),
                build: settings_signing_in,
                hover: None,
            },
            Scene {
                name: "settings-setup-states",
                size: (960.0, 1203.0),
                build: settings_setup_states,
                hover: None,
            },
            Scene {
                name: "settings-setup-failures",
                size: (960.0, 1092.0),
                build: settings_setup_failures,
                hover: None,
            },
            Scene {
                name: "settings-signing-in-small",
                size: (640.0, 420.0),
                build: settings_signing_in,
                hover: None,
            },
            Scene {
                name: "settings-account",
                size: (1440.0, 820.0),
                build: settings_account,
                hover: None,
            },
            Scene {
                name: "settings-account-no-name",
                size: (1440.0, 820.0),
                build: settings_account_no_name,
                hover: None,
            },
            Scene {
                name: "settings-choices-made",
                size: (1440.0, 680.0),
                build: settings_choices_made,
                hover: None,
            },
            Scene {
                name: "settings-choices-none",
                size: (1440.0, 680.0),
                build: settings_choices_none,
                hover: None,
            },
            Scene {
                name: "settings-choices-refused",
                size: (1440.0, 680.0),
                build: settings_choices_refused,
                hover: None,
            },
            Scene {
                name: "settings-choices-left-out",
                size: (1440.0, 680.0),
                build: settings_choices_left_out,
                hover: None,
            },
            Scene {
                name: "settings-choices-focus",
                size: (1440.0, 680.0),
                build: settings_choices_focus,
                hover: None,
            },
            Scene {
                name: "settings-two-ais",
                size: (1440.0, 820.0),
                build: settings_two_ais,
                hover: None,
            },
            Scene {
                name: "settings-two-ais-codex",
                size: (1440.0, 820.0),
                build: settings_two_ais_codex,
                hover: None,
            },
            Scene {
                name: "settings-two-ais-setup",
                size: (1440.0, 820.0),
                build: settings_two_ais_setup,
                hover: None,
            },
            Scene {
                name: "settings-two-ais-sign-in",
                size: (1440.0, 820.0),
                build: settings_two_ais_sign_in,
                hover: None,
            },
            Scene {
                name: "settings-two-ais-picking",
                size: (1440.0, 820.0),
                build: settings_two_ais_picking,
                hover: None,
            },
            Scene {
                name: "settings-two-ais-small",
                size: (640.0, 820.0),
                build: settings_two_ais_small,
                hover: None,
            },
            Scene {
                name: "field",
                size: (560.0, 300.0),
                build: field_gallery,
                hover: None,
            },
            Scene {
                name: "bar",
                size: (720.0, 420.0),
                build: bar_gallery,
                hover: None,
            },
            Scene {
                name: "bar-typed",
                size: (720.0, 220.0),
                build: bar_typed_scene,
                hover: None,
            },
            Scene {
                name: "bar-plus-open",
                size: (720.0, 320.0),
                build: bar_plus_open_scene,
                hover: None,
            },
            Scene {
                name: "bar-reply",
                size: (720.0, 280.0),
                build: bar_reply_scene,
                hover: None,
            },
            Scene {
                name: "bar-listening",
                size: (720.0, 260.0),
                build: bar_listening_scene,
                hover: None,
            },
            Scene {
                name: "bar-getting-language",
                size: (720.0, 260.0),
                build: bar_getting_language_scene,
                hover: None,
            },
            Scene {
                name: "bar-three-lines",
                size: (720.0, 260.0),
                build: bar_three_lines_scene,
                hover: None,
            },
            Scene {
                name: "controls-chips",
                size: (640.0, 420.0),
                build: controls_chips,
                hover: None,
            },
            Scene {
                name: "controls-tick-box",
                size: (640.0, 420.0),
                build: controls_tick_box,
                hover: None,
            },
            Scene {
                name: "controls-pick-list",
                size: (640.0, 420.0),
                build: controls_pick_list,
                hover: None,
            },
            Scene {
                name: "controls-pick-list-search",
                size: (640.0, 420.0),
                build: controls_pick_list_search,
                hover: None,
            },
            Scene {
                name: "controls-pick-list-nothing",
                size: (640.0, 420.0),
                build: controls_pick_list_nothing,
                hover: None,
            },
            Scene {
                name: "controls-segmented",
                size: (640.0, 200.0),
                build: controls_segmented,
                hover: None,
            },
            Scene {
                name: "sign-in",
                size: (1440.0, 900.0),
                build: sign_in,
                hover: None,
            },
            Scene {
                name: "sign-in-waiting",
                size: (1440.0, 900.0),
                build: sign_in_waiting,
                hover: None,
            },
            Scene {
                name: "sign-in-unreachable",
                size: (1440.0, 900.0),
                build: sign_in_unreachable,
                hover: None,
            },
            Scene {
                name: "sign-in-did-not-finish",
                size: (1440.0, 900.0),
                build: sign_in_did_not_finish,
                hover: None,
            },
            Scene {
                name: "sign-in-other-owner",
                size: (1440.0, 900.0),
                build: sign_in_other_owner,
                hover: None,
            },
            Scene {
                name: "sign-in-other-owner-named",
                size: (1440.0, 900.0),
                build: sign_in_other_owner_named,
                hover: None,
            },
            Scene {
                name: "sign-in-browser",
                size: (1440.0, 900.0),
                build: sign_in_browser,
                hover: None,
            },
            Scene {
                name: "sign-in-1100",
                size: (1100.0, 720.0),
                build: sign_in,
                hover: None,
            },
            Scene {
                name: "sign-in-900",
                size: (900.0, 600.0),
                build: sign_in,
                hover: None,
            },
            Scene {
                name: "sign-in-640",
                size: (640.0, 420.0),
                build: sign_in,
                hover: None,
            },
            Scene {
                name: "first-run-connect-checking",
                size: (1440.0, 900.0),
                build: first_run_connect_checking,
                hover: None,
            },
            Scene {
                name: "first-run-connect-offer",
                size: (1440.0, 900.0),
                build: first_run_connect_offer,
                hover: None,
            },
            Scene {
                name: "first-run-connect-offer-sign-in",
                size: (1440.0, 900.0),
                build: first_run_connect_offer_sign_in,
                hover: None,
            },
            Scene {
                name: "first-run-connect-installing",
                size: (1440.0, 900.0),
                build: first_run_connect_installing,
                hover: None,
            },
            Scene {
                name: "first-run-connect-signing-in",
                size: (1440.0, 900.0),
                build: first_run_connect_signing_in,
                hover: None,
            },
            Scene {
                name: "first-run-connect-failed",
                size: (1440.0, 900.0),
                build: first_run_connect_failed,
                hover: None,
            },
            Scene {
                name: "first-run-connect-other",
                size: (1440.0, 900.0),
                build: first_run_connect_other,
                hover: None,
            },
            Scene {
                name: "first-run-choose-ready",
                size: (1440.0, 900.0),
                build: first_run_choose_ready,
                hover: None,
            },
            Scene {
                name: "first-run-choose-neither",
                size: (1440.0, 900.0),
                build: first_run_choose_neither,
                hover: None,
            },
            Scene {
                name: "first-run-choose-second",
                size: (1440.0, 900.0),
                build: first_run_choose_second,
                hover: None,
            },
            Scene {
                name: "first-run-choose-small",
                size: (640.0, 420.0),
                build: first_run_choose_ready,
                hover: None,
            },
            Scene {
                name: "first-run-describe",
                size: (1440.0, 900.0),
                build: first_run_describe,
                hover: None,
            },
            Scene {
                name: "first-run-describe-note",
                size: (1440.0, 900.0),
                build: first_run_describe_note,
                hover: None,
            },
            Scene {
                name: "first-run-describe-small",
                size: (640.0, 320.0),
                build: first_run_describe,
                hover: None,
            },
            Scene {
                name: "first-run-build",
                size: (1440.0, 900.0),
                build: first_run_build,
                hover: None,
            },
            Scene {
                name: "first-run-build-opening",
                size: (1440.0, 900.0),
                build: first_run_build_opening,
                hover: None,
            },
            Scene {
                name: "first-run-build-noplan",
                size: (1440.0, 900.0),
                build: first_run_build_noplan,
                hover: None,
            },
            Scene {
                name: "first-run-build-all",
                size: (1440.0, 900.0),
                build: first_run_build_all,
                hover: None,
            },
            Scene {
                name: "first-run-build-quiet",
                size: (1440.0, 900.0),
                build: first_run_build_quiet,
                hover: None,
            },
            Scene {
                name: "first-run-build-page",
                size: (1440.0, 900.0),
                build: first_run_build_page,
                hover: None,
            },
            Scene {
                name: "first-run-build-small",
                size: (1024.0, 640.0),
                build: first_run_build,
                hover: None,
            },
            Scene {
                name: "first-run-ready",
                size: (1440.0, 900.0),
                build: first_run_ready,
                hover: None,
            },
            Scene {
                name: "first-run-ready-proof",
                size: (1440.0, 900.0),
                build: first_run_ready_proof,
                hover: None,
            },
            Scene {
                name: "first-run-ready-approving",
                size: (1440.0, 900.0),
                build: first_run_ready_approving,
                hover: None,
            },
            Scene {
                name: "first-run-ready-small",
                size: (1024.0, 640.0),
                build: first_run_ready_small,
                hover: None,
            },
            Scene {
                name: "first-run-ready-tiny",
                size: (640.0, 420.0),
                build: first_run_ready_tiny,
                hover: None,
            },
            Scene {
                name: "first-run-ready-changing",
                size: (1440.0, 900.0),
                build: first_run_ready_changing,
                hover: None,
            },
            Scene {
                name: "first-run-ready-answer",
                size: (1440.0, 900.0),
                build: first_run_ready_answer,
                hover: None,
            },
            Scene {
                name: "window-first-run-connect",
                size: (1440.0, 900.0),
                build: window_first_run_connect,
                hover: None,
            },
            Scene {
                name: "window-first-run-installing",
                size: (1440.0, 900.0),
                build: window_first_run_installing,
                hover: None,
            },
            Scene {
                name: "window-first-run-describe",
                size: (1440.0, 900.0),
                build: window_first_run_describe,
                hover: None,
            },
            Scene {
                name: "window-first-run-describe-note",
                size: (1440.0, 900.0),
                build: window_first_run_describe_note,
                hover: None,
            },
            Scene {
                name: "window-first-run-describe-small",
                size: (640.0, 420.0),
                build: window_first_run_describe,
                hover: None,
            },
            Scene {
                name: "window-first-run-build",
                size: (1440.0, 900.0),
                build: window_first_run_build,
                hover: None,
            },
            Scene {
                name: "window-first-run-build-small",
                size: (1024.0, 640.0),
                build: window_first_run_build,
                hover: None,
            },
            Scene {
                name: "window-first-run-ready",
                size: (1440.0, 900.0),
                build: window_first_run_ready,
                hover: None,
            },
            Scene {
                name: "window-first-run-ready-small",
                size: (1024.0, 640.0),
                build: window_first_run_ready,
                hover: None,
            },
            Scene {
                name: "window-first-run-ready-tiny",
                size: (640.0, 420.0),
                build: window_first_run_ready_tiny,
                hover: None,
            },
            Scene {
                name: "window-sign-in",
                size: (1440.0, 900.0),
                build: window_sign_in,
                hover: None,
            },
            Scene {
                name: "window-sign-in-waiting",
                size: (1440.0, 900.0),
                build: window_sign_in_waiting,
                hover: None,
            },
            Scene {
                name: "badges",
                size: (320.0, 80.0),
                build: badges_gallery,
                hover: None,
            },
            Scene {
                name: "empty-state",
                size: (720.0, 360.0),
                build: empty_state_gallery,
                hover: None,
            },
            Scene {
                name: "tooltip",
                size: (400.0, 140.0),
                build: tooltip_gallery,
                hover: None,
            },
            Scene {
                name: "row-menu",
                size: (360.0, 220.0),
                build: row_menu_gallery,
                hover: Some((324.0, 44.0)),
            },
            Scene {
                name: "toasts",
                size: (560.0, 240.0),
                build: toasts_gallery,
                hover: Some((290.0, 120.0)),
            },
            Scene {
                name: "number-tiles",
                size: (960.0, 160.0),
                build: number_tiles,
                hover: Some((132.0, 72.0)),
            },
            Scene {
                name: "progress-bars",
                size: (480.0, 320.0),
                build: progress_bars,
                hover: None,
            },
            Scene {
                name: "chart-bar",
                size: (720.0, 360.0),
                build: chart_bar,
                hover: None,
            },
            Scene {
                name: "chart-bar-awkward",
                size: (960.0, 640.0),
                build: chart_bar_awkward,
                hover: None,
            },
            Scene {
                name: "chart-empty",
                size: (480.0, 240.0),
                build: chart_empty,
                hover: None,
            },
            Scene {
                name: "chart-line",
                size: (720.0, 360.0),
                build: chart_line,
                hover: None,
            },
            Scene {
                name: "chart-line-awkward",
                size: (960.0, 320.0),
                build: chart_line_awkward,
                hover: None,
            },
            Scene {
                name: "chart-share",
                size: (720.0, 280.0),
                build: chart_share,
                hover: None,
            },
            Scene {
                name: "chart-share-awkward",
                size: (960.0, 280.0),
                build: chart_share_awkward,
                hover: None,
            },
            Scene {
                name: "charts-small",
                size: (260.0, 720.0),
                build: charts_small,
                hover: None,
            },
            Scene {
                name: "chart-ca-bar-one",
                size: (720.0, 360.0),
                build: chart_ca_bar_one,
                hover: Some((350.0, 200.0)),
            },
            Scene {
                name: "chart-ca-bar-three",
                size: (720.0, 360.0),
                build: chart_ca_bar_three,
                hover: Some((400.0, 200.0)),
            },
            Scene {
                name: "chart-ca-bar-six",
                size: (720.0, 360.0),
                build: chart_ca_bar_six,
                hover: Some((650.0, 200.0)),
            },
            Scene {
                name: "chart-ca-line-three",
                size: (720.0, 360.0),
                build: chart_ca_line_three,
                hover: Some((440.0, 200.0)),
            },
            Scene {
                name: "chart-ca-share-four",
                size: (720.0, 280.0),
                build: chart_ca_share_four,
                hover: Some((270.0, 70.0)),
            },
            Scene {
                name: "chart-ca-share-eight",
                size: (720.0, 280.0),
                build: chart_ca_share_eight,
                hover: Some((350.0, 70.0)),
            },
            Scene {
                name: "chart-cb-stacked",
                size: (700.0, 300.0),
                build: chart_cb_stacked,
                hover: Some((350.0, 180.0)),
            },
            Scene {
                name: "chart-cb-stacked-negative",
                size: (700.0, 300.0),
                build: chart_cb_stacked_negative,
                hover: None,
            },
            Scene {
                name: "chart-cb-target-above",
                size: (700.0, 300.0),
                build: chart_cb_target_above,
                hover: None,
            },
            Scene {
                name: "chart-cb-target-among",
                size: (700.0, 300.0),
                build: chart_cb_target_among,
                hover: Some((350.0, 180.0)),
            },
            Scene {
                name: "chart-cb-line-target",
                size: (700.0, 300.0),
                build: chart_cb_line_target,
                hover: Some((435.0, 180.0)),
            },
            Scene {
                name: "chart-cb-sideways-one",
                size: (700.0, 300.0),
                build: chart_cb_sideways_one,
                hover: Some((350.0, 180.0)),
            },
            Scene {
                name: "chart-cb-sideways-three",
                size: (700.0, 300.0),
                build: chart_cb_sideways_three,
                hover: None,
            },
            Scene {
                name: "chart-cb-sideways-stacked",
                size: (700.0, 300.0),
                build: chart_cb_sideways_stacked,
                hover: None,
            },
            Scene {
                name: "chart-cb-sideways-forty",
                size: (700.0, 300.0),
                build: chart_cb_sideways_forty,
                hover: None,
            },
            Scene {
                name: "chart-cb-sideways-target",
                size: (700.0, 300.0),
                build: chart_cb_sideways_target,
                hover: None,
            },
            Scene {
                name: "chart-cb-bar-sixty-one",
                size: (700.0, 300.0),
                build: chart_cb_bar_sixty_one,
                hover: None,
            },
            Scene {
                name: "chart-cb-bar-fifty-two",
                size: (700.0, 300.0),
                build: chart_cb_bar_fifty_two,
                hover: None,
            },
            Scene {
                name: "chart-cb-line-sixty",
                size: (700.0, 300.0),
                build: chart_cb_line_sixty,
                hover: None,
            },
            Scene {
                name: "chart-cc-ring-four",
                size: (520.0, 260.0),
                build: chart_cc_ring_four,
                hover: None,
            },
            Scene {
                name: "chart-cc-ring-eight",
                size: (520.0, 260.0),
                build: chart_cc_ring_eight,
                hover: None,
            },
            Scene {
                name: "chart-cc-ring-ninety-seven",
                size: (520.0, 260.0),
                build: chart_cc_ring_ninety_seven,
                hover: None,
            },
            Scene {
                name: "chart-cc-ring-narrow",
                size: (300.0, 280.0),
                build: chart_cc_ring_narrow,
                hover: None,
            },
            Scene {
                name: "chart-cc-ring-hover",
                size: (520.0, 260.0),
                build: chart_cc_ring_hover,
                hover: Some((187.0, 96.0)),
            },
            Scene {
                name: "chart-cc-ring-empty",
                size: (520.0, 240.0),
                build: chart_cc_ring_empty,
                hover: None,
            },
            Scene {
                name: "controls-date",
                size: (640.0, 420.0),
                build: controls::date_gallery,
                hover: None,
            },
            Scene {
                name: "controls-number",
                size: (640.0, 420.0),
                build: controls::number_gallery,
                hover: None,
            },
            Scene {
                name: "controls-long-text",
                size: (640.0, 420.0),
                build: controls::long_text_gallery,
                hover: None,
            },
            Scene {
                name: "toasts-over-list",
                size: (1440.0, 900.0),
                build: toasts_over_list,
                hover: None,
            },
            Scene {
                name: "today-badge-3",
                size: (960.0, 220.0),
                build: today_badge_3,
                hover: None,
            },
            Scene {
                name: "today-badge-120",
                size: (960.0, 220.0),
                build: today_badge_120,
                hover: None,
            },
            Scene {
                name: "bar-reply-review",
                size: (720.0, 280.0),
                build: reply_with_review,
                hover: None,
            },
            Scene {
                name: "bar-reply-no-review",
                size: (720.0, 280.0),
                build: reply_without_review,
                hover: None,
            },
            Scene {
                name: "bar-working-words",
                size: (720.0, 304.0),
                build: bar_working_words,
                hover: None,
            },
            Scene {
                name: "window-first-run-build-reading",
                size: (1440.0, 900.0),
                build: first_run_build_reading,
                hover: None,
            },
            Scene {
                name: "board",
                size: (1200.0, 560.0),
                build: board_scene_main,
                hover: Some((160.0, 126.0)),
            },
            Scene {
                name: "board-many",
                size: (960.0, 560.0),
                build: board_many_scene,
                hover: None,
            },
            Scene {
                name: "board-long-names",
                size: (1200.0, 560.0),
                build: board_long_names_scene,
                hover: None,
            },
            Scene {
                name: "board-empty-column",
                size: (1200.0, 400.0),
                build: board_empty_column_scene,
                hover: None,
            },
            Scene {
                name: "board-no-move",
                size: (1200.0, 400.0),
                build: board_no_move_scene,
                hover: None,
            },
            Scene {
                name: "board-no-columns",
                size: (1200.0, 400.0),
                build: board_no_columns_scene,
                hover: None,
            },
            Scene {
                name: "calendar-busy",
                size: (1200.0, 760.0),
                build: calendar_busy,
                hover: Some((70.0, 399.0)),
            },
            Scene {
                name: "calendar-add-hover",
                size: (1200.0, 760.0),
                build: calendar_add_hover,
                hover: Some((420.0, 420.0)),
            },
            Scene {
                name: "calendar-empty",
                size: (1200.0, 760.0),
                build: calendar_empty,
                hover: None,
            },
            Scene {
                name: "calendar-six-weeks",
                size: (1200.0, 860.0),
                build: calendar_six_weeks,
                hover: None,
            },
            Scene {
                name: "calendar-narrow",
                size: (640.0, 760.0),
                build: calendar_narrow,
                hover: None,
            },
            Scene {
                name: "calendar-bars",
                size: (1200.0, 960.0),
                build: calendar_bars,
                hover: None,
            },
            Scene {
                name: "calendar-bars-more",
                size: (1200.0, 960.0),
                build: calendar_bars_more,
                hover: None,
            },
            Scene {
                name: "week-main",
                size: (1440.0, 900.0),
                build: week_main,
                hover: None,
            },
            Scene {
                name: "week-add-hover",
                size: (1440.0, 900.0),
                build: week_add_hover,
                hover: Some((932.0, 316.0)),
            },
            Scene {
                name: "week-empty",
                size: (1440.0, 900.0),
                build: week_empty,
                hover: None,
            },
            Scene {
                name: "week-narrow",
                size: (900.0, 900.0),
                build: week_narrow,
                hover: None,
            },
            Scene {
                name: "week-busy",
                size: (1440.0, 900.0),
                build: week_busy,
                hover: None,
            },
            Scene {
                name: "page-overview",
                size: (1440.0, 900.0),
                build: page_overview,
                hover: Some((900.0, 596.0)),
            },
            Scene {
                name: "page-overview-narrow",
                size: (640.0, 900.0),
                build: page_overview,
                hover: None,
            },
            Scene {
                name: "page-progress",
                size: (1440.0, 420.0),
                build: page_progress,
                hover: None,
            },
            Scene {
                name: "page-board-calendar-action",
                size: (1440.0, 900.0),
                build: page_board_calendar_action,
                hover: None,
            },
            Scene {
                name: "page-arranged",
                size: (1440.0, 900.0),
                build: page_arranged,
                hover: None,
            },
            Scene {
                name: "page-arranged-narrow",
                size: (640.0, 900.0),
                build: page_arranged,
                hover: None,
            },
            Scene {
                name: "page-empty",
                size: (1440.0, 900.0),
                build: page_empty,
                hover: None,
            },
            Scene {
                name: "page-not-shown",
                size: (1440.0, 900.0),
                build: page_not_shown,
                hover: None,
            },
            Scene {
                name: "page-opening",
                size: (1440.0, 900.0),
                build: page_opening,
                hover: None,
            },
            Scene {
                name: "page-chart-periods",
                size: (1440.0, 900.0),
                build: page_chart_periods,
                hover: None,
            },
            Scene {
                name: "page-chart-periods-third",
                size: (1440.0, 900.0),
                build: page_chart_periods_third,
                hover: None,
            },
            Scene {
                name: "page-chart-title",
                size: (1440.0, 900.0),
                build: page_chart_title,
                hover: Some((65.0, 120.0)),
            },
            Scene {
                name: "page-chart-narrow",
                size: (640.0, 480.0),
                build: page_chart_narrow,
                hover: None,
            },
            Scene {
                name: "page-chart-cg-stacked-periods",
                size: (1440.0, 420.0),
                build: page_chart_cg_stacked_periods,
                hover: Some((685.0, 250.0)),
            },
            Scene {
                name: "page-chart-cg-sideways-one",
                size: (1440.0, 560.0),
                build: page_chart_cg_sideways_one,
                hover: Some((620.0, 280.0)),
            },
            Scene {
                name: "page-chart-cg-sideways-stacked",
                size: (1440.0, 520.0),
                build: page_chart_cg_sideways_stacked,
                hover: None,
            },
            Scene {
                name: "page-chart-cg-line-target",
                size: (1440.0, 420.0),
                build: page_chart_cg_line_target,
                hover: None,
            },
            Scene {
                name: "page-chart-cg-period-target",
                size: (1440.0, 420.0),
                build: page_chart_cg_period_target,
                hover: None,
            },
            Scene {
                name: "page-chart-cg-ring-share",
                size: (1440.0, 460.0),
                build: page_chart_cg_ring_share,
                hover: None,
            },
            Scene {
                name: "page-chart-cg-unfit-shapes",
                size: (1440.0, 460.0),
                build: page_chart_cg_unfit_shapes,
                hover: None,
            },
            Scene {
                name: "sheet-edit",
                size: (1440.0, 560.0),
                build: sheet_edit_rest,
                hover: Some((200.0, 165.0)),
            },
            Scene {
                name: "sheet-file-empty",
                size: (1440.0, 560.0),
                build: sheet_file_empty,
                hover: None,
            },
            Scene {
                name: "sheet-file-present",
                size: (1440.0, 560.0),
                build: sheet_file_present,
                hover: None,
            },
            Scene {
                name: "sheet-edit-text",
                size: (1440.0, 560.0),
                build: sheet_edit_text,
                hover: None,
            },
            Scene {
                name: "sheet-edit-long-text",
                size: (1440.0, 560.0),
                build: sheet_edit_long_text,
                hover: None,
            },
            Scene {
                name: "sheet-edit-number",
                size: (1440.0, 560.0),
                build: sheet_edit_number,
                hover: None,
            },
            Scene {
                name: "sheet-edit-money",
                size: (1440.0, 560.0),
                build: sheet_edit_money,
                hover: None,
            },
            Scene {
                name: "sheet-edit-percent",
                size: (1440.0, 560.0),
                build: sheet_edit_percent,
                hover: None,
            },
            Scene {
                name: "sheet-edit-date",
                size: (1440.0, 560.0),
                build: sheet_edit_date,
                hover: None,
            },
            Scene {
                name: "sheet-edit-moment",
                size: (1440.0, 560.0),
                build: sheet_edit_moment,
                hover: None,
            },
            Scene {
                name: "sheet-edit-choice",
                size: (1440.0, 560.0),
                build: sheet_edit_choice,
                hover: None,
            },
            Scene {
                name: "sheet-edit-link",
                size: (1440.0, 560.0),
                build: sheet_edit_link,
                hover: None,
            },
            Scene {
                name: "sheet-edit-saving",
                size: (1440.0, 560.0),
                build: sheet_edit_saving,
                hover: None,
            },
            Scene {
                name: "sheet-edit-refused",
                size: (1440.0, 560.0),
                build: sheet_edit_refused,
                hover: None,
            },
            Scene {
                name: "window-sheet-edit-900",
                size: (900.0, 640.0),
                build: window_sheet_edit_900,
                hover: None,
            },
            Scene {
                name: "list-hand-rest",
                size: (1440.0, 900.0),
                build: print_orders_rest,
                hover: None,
            },
            Scene {
                name: "list-hand-form",
                size: (1440.0, 900.0),
                build: print_orders_form_open,
                hover: None,
            },
            Scene {
                name: "list-hand-form-refusal",
                size: (1440.0, 900.0),
                build: print_orders_form_refused,
                hover: None,
            },
            Scene {
                name: "list-hand-form-needed",
                size: (1440.0, 900.0),
                build: print_orders_form_needed,
                hover: None,
            },
            Scene {
                name: "list-hand-menu-open",
                size: (1440.0, 900.0),
                build: print_orders_menu_open,
                hover: Some((400.0, 150.0)),
            },
            Scene {
                name: "list-hand-selected",
                size: (1440.0, 900.0),
                build: print_orders_selected,
                hover: None,
            },
            Scene {
                name: "list-hand-empty",
                size: (1440.0, 900.0),
                build: print_orders_empty,
                hover: None,
            },
            Scene {
                name: "list-hand-empty-form",
                size: (1440.0, 900.0),
                build: print_orders_empty_form,
                hover: None,
            },
            Scene {
                name: "list-hand-form-900",
                size: (900.0, 900.0),
                build: print_orders_form_open,
                hover: None,
            },
            Scene {
                name: "list-form-start-date",
                size: (1440.0, 900.0),
                build: starting_form_date,
                hover: None,
            },
            Scene {
                name: "list-form-start-moment",
                size: (1440.0, 900.0),
                build: starting_form_moment,
                hover: None,
            },
            Scene {
                name: "list-layout",
                size: (1440.0, 900.0),
                build: layout_list_rest,
                hover: None,
            },
            Scene {
                name: "list-layout-form",
                size: (1440.0, 900.0),
                build: layout_list_form,
                hover: None,
            },
            Scene {
                name: "list-layout-760",
                size: (760.0, 900.0),
                build: layout_list_rest,
                hover: None,
            },
            Scene {
                name: "list-layout-form-760",
                size: (760.0, 900.0),
                build: layout_list_form,
                hover: None,
            },
            Scene {
                name: "list-sideways-start",
                size: (1040.0, 720.0),
                build: sideways_list,
                hover: None,
            },
            Scene {
                name: "list-sideways-middle",
                size: (1040.0, 720.0),
                build: sideways_list_middle,
                hover: None,
            },
            Scene {
                name: "list-sideways-end",
                size: (1040.0, 720.0),
                build: sideways_list_end,
                hover: None,
            },
            Scene {
                name: "list-sideways-narrow",
                size: (620.0, 720.0),
                build: sideways_list,
                hover: None,
            },
            Scene {
                name: "list-sideways-edit",
                size: (1440.0, 900.0),
                build: sideways_list_edit,
                hover: None,
            },
            Scene {
                name: "sheet-history",
                size: (1440.0, 760.0),
                build: sheet_history_ready,
                hover: None,
            },
            Scene {
                name: "sheet-history-more",
                size: (1440.0, 800.0),
                build: sheet_history_more,
                hover: None,
            },
            Scene {
                name: "sheet-history-none",
                size: (1440.0, 680.0),
                build: sheet_history_none,
                hover: None,
            },
            Scene {
                name: "sheet-history-narrow",
                size: (620.0, 900.0),
                build: sheet_history_narrow,
                hover: None,
            },
            Scene {
                name: "list-tiles",
                size: (1440.0, 900.0),
                build: tickets_tiles_scene,
                hover: None,
            },
            Scene {
                name: "list-sort-text",
                size: (1440.0, 900.0),
                build: tickets_sort_text_scene,
                hover: None,
            },
            Scene {
                name: "list-sort-number",
                size: (1440.0, 900.0),
                build: tickets_sort_number_scene,
                hover: None,
            },
            Scene {
                name: "list-search",
                size: (1440.0, 900.0),
                build: tickets_search_scene,
                hover: None,
            },
            Scene {
                name: "list-filter-columns",
                size: (1440.0, 900.0),
                build: tickets_filter_columns_scene,
                hover: None,
            },
            Scene {
                name: "list-filter-values",
                size: (1440.0, 900.0),
                build: tickets_filter_values_scene,
                hover: None,
            },
            Scene {
                name: "list-filter-chips",
                size: (1440.0, 900.0),
                build: tickets_filter_chips_scene,
                hover: None,
            },
            Scene {
                name: "list-views",
                size: (1440.0, 900.0),
                build: tickets_views_scene,
                hover: None,
            },
            Scene {
                name: "list-views-changed",
                size: (1440.0, 900.0),
                build: tickets_views_changed_scene,
                hover: None,
            },
            Scene {
                name: "list-nothing-matches",
                size: (1440.0, 900.0),
                build: tickets_nothing_matches_scene,
                hover: None,
            },
            Scene {
                name: "list-find-900",
                size: (900.0, 900.0),
                build: tickets_find_900_scene,
                hover: None,
            },
            Scene {
                name: "record-emails",
                size: (1440.0, 900.0),
                build: record_emails_scene,
                hover: None,
            },
            Scene {
                name: "sheet-actions-rest",
                size: (1440.0, 620.0),
                build: sheet_actions_rest,
                hover: None,
            },
            Scene {
                name: "sheet-actions-menu",
                size: (1440.0, 620.0),
                build: sheet_actions_menu,
                hover: None,
            },
            Scene {
                name: "sheet-action-form",
                size: (1440.0, 780.0),
                build: sheet_action_form,
                hover: None,
            },
            Scene {
                name: "sheet-action-form-needed",
                size: (1440.0, 760.0),
                build: sheet_action_form_needed,
                hover: None,
            },
            Scene {
                name: "sheet-action-refused",
                size: (1440.0, 620.0),
                build: sheet_action_refused,
                hover: None,
            },
            Scene {
                name: "sheet-action-form-refused",
                size: (1440.0, 780.0),
                build: sheet_action_form_refused,
                hover: None,
            },
            Scene {
                name: "sheet-action-working",
                size: (1440.0, 620.0),
                build: sheet_action_working,
                hover: None,
            },
            Scene {
                name: "sheet-group-new",
                size: (1440.0, 900.0),
                build: sheet_group_new,
                hover: None,
            },
            Scene {
                name: "sheet-group-form",
                size: (1440.0, 900.0),
                build: sheet_group_form,
                hover: None,
            },
            Scene {
                name: "sheet-group-layout-form",
                size: (1440.0, 900.0),
                build: sheet_group_layout_form,
                hover: None,
            },
            Scene {
                name: "sheet-group-empty-new",
                size: (1440.0, 620.0),
                build: sheet_group_empty_new,
                hover: None,
            },
            Scene {
                name: "window-sheet-action-form-900",
                size: (900.0, 640.0),
                build: window_sheet_action_form_900,
                hover: None,
            },
            Scene {
                name: "list-column-menu-middle",
                size: (1440.0, 900.0),
                build: list_column_menu_middle,
                hover: None,
            },
            Scene {
                name: "list-column-menu-first",
                size: (1440.0, 900.0),
                build: list_column_menu_first,
                hover: None,
            },
            Scene {
                name: "list-column-rename",
                size: (1440.0, 900.0),
                build: list_column_rename,
                hover: None,
            },
            Scene {
                name: "list-columns-hidden",
                size: (1440.0, 900.0),
                build: list_columns_hidden,
                hover: None,
            },
            Scene {
                name: "list-columns-none",
                size: (1440.0, 900.0),
                build: list_columns_none,
                hover: None,
            },
            Scene {
                name: "list-add-column-choice",
                size: (1440.0, 900.0),
                build: list_add_column_choice,
                hover: None,
            },
            Scene {
                name: "list-add-column-name-missing",
                size: (1440.0, 900.0),
                build: list_add_column_name_missing,
                hover: None,
            },
            Scene {
                name: "list-columns-renamed",
                size: (1440.0, 900.0),
                build: list_columns_renamed,
                hover: None,
            },
            Scene {
                name: "list-columns-arranged-toast",
                size: (1440.0, 900.0),
                build: list_columns_arranged_toast,
                hover: None,
            },
            Scene {
                name: "sheet-history-others",
                size: (1440.0, 800.0),
                build: sheet_history_others,
                hover: None,
            },
            Scene {
                name: "window-no-ai",
                size: (1440.0, 900.0),
                build: blank_window_no_ai,
                hover: None,
            },
            Scene {
                name: "window-file-downloading",
                size: (1440.0, 900.0),
                build: file_downloading,
                hover: None,
            },
            Scene {
                name: "window-file-download-failed",
                size: (1440.0, 900.0),
                build: file_download_failed,
                hover: Some((720.0, 520.0)),
            },
            Scene {
                name: "window-file-starting",
                size: (1440.0, 900.0),
                build: file_starting,
                hover: None,
            },
            Scene {
                name: "window-file-could-not-open",
                size: (1440.0, 900.0),
                build: file_could_not_open,
                hover: None,
            },
            Scene {
                name: "window-file-stopped",
                size: (1440.0, 900.0),
                build: file_stopped,
                hover: Some((720.0, 500.0)),
            },
            Scene {
                name: "window-file-ai-working",
                size: (1440.0, 900.0),
                build: file_ai_working,
                hover: None,
            },
            Scene {
                name: "window-file-reading-only",
                size: (1440.0, 900.0),
                build: file_reading_only,
                hover: None,
            },
            Scene {
                name: "icons",
                size: (760.0, 300.0),
                build: icons_sheet,
                hover: None,
            },
            Scene {
                name: "list-open-filters",
                size: (1440.0, 900.0),
                build: list_open_filters_scene,
                hover: None,
            },
            Scene {
                name: "window-list-board-counts",
                size: (1440.0, 900.0),
                build: blank_window_list_board_counts,
                hover: None,
            },
            Scene {
                name: "window-list-board-next",
                size: (1440.0, 900.0),
                build: blank_window_list_board_next,
                hover: None,
            },
            Scene {
                name: "window-list-board-twelve",
                size: (1440.0, 900.0),
                build: blank_window_list_board_twelve,
                hover: None,
            },
            Scene {
                name: "timeline-days",
                size: (1440.0, 900.0),
                build: timeline_days_scene,
                hover: None,
            },
            Scene {
                name: "timeline-weeks",
                size: (1440.0, 900.0),
                build: timeline_weeks_scene,
                hover: None,
            },
            Scene {
                name: "timeline-months",
                size: (1440.0, 900.0),
                build: timeline_months_scene,
                hover: None,
            },
            Scene {
                name: "timeline-conflict",
                size: (1440.0, 900.0),
                build: timeline_conflict_scene,
                hover: None,
            },
            Scene {
                name: "timeline-out-of-view",
                size: (1440.0, 900.0),
                build: timeline_out_of_view_scene,
                hover: None,
            },
            Scene {
                name: "timeline-hover",
                size: (1440.0, 900.0),
                build: timeline_weeks_scene,
                hover: Some((524.4, 186.0)),
            },
            Scene {
                name: "timeline-900",
                size: (900.0, 900.0),
                build: timeline_900_scene,
                hover: None,
            },
            Scene {
                name: "timeline-many",
                size: (1440.0, 900.0),
                build: timeline_many_scene,
                hover: None,
            },
            Scene {
                name: "timeline-empty",
                size: (1440.0, 900.0),
                build: timeline_empty_scene,
                hover: None,
            },
            Scene {
                name: "window-list-pages-one",
                size: (1440.0, 900.0),
                build: blank_window_list_pages_one,
                hover: None,
            },
            Scene {
                name: "window-list-pages-seven",
                size: (1440.0, 900.0),
                build: blank_window_list_pages_seven,
                hover: None,
            },
            Scene {
                name: "window-list-pages-last",
                size: (1440.0, 900.0),
                build: blank_window_list_pages_last,
                hover: None,
            },
            Scene {
                name: "window-list-pages-pick",
                size: (1440.0, 900.0),
                build: blank_window_list_pages_pick,
                hover: None,
            },
            Scene {
                name: "window-list-pages-search",
                size: (1440.0, 900.0),
                build: blank_window_list_pages_search,
                hover: None,
            },
            Scene {
                name: "window-list-pages-one-page",
                size: (1440.0, 900.0),
                build: blank_window_list_pages_one_page,
                hover: None,
            },
            Scene {
                name: "window-list-pages-sideways",
                size: (1040.0, 720.0),
                build: blank_window_list_pages_sideways,
                hover: None,
            },
            Scene {
                name: "window-list-pages-900",
                size: (900.0, 900.0),
                build: blank_window_list_pages_900,
                hover: None,
            },
            Scene {
                name: "window-list-pages-narrow",
                size: (560.0, 720.0),
                build: blank_window_list_pages_narrow,
                hover: None,
            },
            Scene {
                name: "page-timeline",
                size: (1440.0, 900.0),
                build: page_timeline_window,
                hover: None,
            },
            Scene {
                name: "page-timeline-weeks",
                size: (1440.0, 900.0),
                build: page_timeline_weeks_window,
                hover: None,
            },
            Scene {
                name: "page-timeline-chart",
                size: (1440.0, 900.0),
                build: page_timeline_chart_window,
                hover: None,
            },
            Scene {
                name: "page-timeline-sheet",
                size: (1440.0, 900.0),
                build: page_timeline_window,
                hover: Some((430.0, 325.0)),
            },
            Scene {
                name: "timeline-link-dot",
                size: (1440.0, 900.0),
                build: timeline_link_scene,
                hover: Some((452.4, 114.0)),
            },
            Scene {
                name: "window-list-views-calendar-week",
                size: (1440.0, 900.0),
                build: blank_window_list_views_calendar_week,
                hover: None,
            },
            Scene {
                name: "window-list-views-calendar-week-form",
                size: (1440.0, 900.0),
                build: blank_window_list_views_calendar_week_form,
                hover: None,
            },
            Scene {
                name: "window-list-views-calendar-week-900",
                size: (900.0, 900.0),
                build: blank_window_list_views_calendar_week,
                hover: None,
            },
            Scene {
                name: "window-list-views-calendar-long",
                size: (1440.0, 900.0),
                build: blank_window_list_views_calendar_long,
                hover: None,
            },
            Scene {
                name: "window-page-calendar",
                size: (1440.0, 900.0),
                build: page_calendar_only,
                hover: None,
            },
            Scene {
                name: "list-calendar-counts",
                size: (1440.0, 900.0),
                build: blank_window_list_views_calendar_counts,
                hover: None,
            },
            Scene {
                name: "list-calendar-counts-open",
                size: (1440.0, 900.0),
                build: blank_window_list_views_calendar_counts_open,
                hover: None,
            },
            Scene {
                name: "list-calendar-week-more",
                size: (1440.0, 900.0),
                build: blank_window_list_views_calendar_week_more,
                hover: None,
            },
        ]
        .into_iter()
        .chain(cloud_scenes())
        .chain(c11_scenes())
        .chain(reading_scenes())
        .chain(c17c_scenes())
        .chain(c5_scenes())
        .chain(c17d_scenes())
        .chain(mail_write_scenes())
        .collect()
    }

    /// The floating writing window, empty and as a reply with a file.
    fn mail_write_scenes() -> Vec<Scene> {
        vec![
            Scene {
                name: "window-mail-write-empty",
                size: (1440.0, 900.0),
                build: mail_write_empty,
                hover: None,
            },
            Scene {
                name: "window-mail-write-reply",
                size: (1440.0, 900.0),
                build: mail_write_reply,
                hover: None,
            },
        ]
    }

    fn mail_write_window(draft: MailDraft, window: &mut Window, cx: &mut App) -> AnyView {
        let view = cx.new(|cx| BlankWindow::new(sample_workspace(), sample_today(), window, cx));
        view.update(cx, |view, cx| {
            view.mail_write()
                .update(cx, |write, cx| write.open(draft, cx));
        });
        view.into()
    }

    fn mail_write_empty(window: &mut Window, cx: &mut App) -> AnyView {
        mail_write_window(MailDraft::default(), window, cx)
    }

    fn mail_write_reply(window: &mut Window, cx: &mut App) -> AnyView {
        let message = MailMessage {
            id: 7,
            folder: MailFolder::Inbox,
            from: MailParty {
                name: Some("Sam Carter".to_string()),
                address: "sam@example.com".to_string(),
            },
            to: vec![MailParty {
                name: None,
                address: "alex@example.com".to_string(),
            }],
            cc: Vec::new(),
            bcc: Vec::new(),
            subject: "Roof job".to_string(),
            text: "Can we move it to Friday? The rest looks good.".to_string(),
            time: 1_798_437_840,
            read: true,
            attachments: Vec::new(),
        };
        let mut draft = reply_draft(&message, "alex@example.com");
        draft.text = "Hi Sam,\n\nFriday works. The crew will be there at 8.".to_string();
        draft.files.push(MailAttachment {
            id: 1,
            name: "Crew schedule.pdf".to_string(),
            mime_type: "application/pdf".to_string(),
            size: 24_576,
        });
        mail_write_window(draft, window, cx)
    }

    fn cloud_prices() -> blank::plan::Prices {
        blank::plan::Prices {
            open: true,
            base: 4900,
            seat: 1200,
            included: 1,
        }
    }

    /// A window with settings open, showing the Plan part for the sample prices.
    fn cloud_window_settings(
        standing: &AiStanding,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<BlankWindow> {
        let view = blank_window_standing(standing.clone(), window, cx);
        view.update(cx, |view, cx| view.set_prices(cloud_prices(), cx));
        open_window_settings(&view, standing, cx);
        if let Some(settings) = view.read(cx).settings().cloned() {
            settings.update(cx, |settings, cx| settings.open_on(SettingsPart::Plan, cx));
        }
        view
    }

    /// A window with the upgrade page open on the sample prices.
    fn cloud_upgrade_window(window: &mut Window, cx: &mut App) -> Entity<BlankWindow> {
        let standing = claude_ready();
        let view = cloud_window_settings(&standing, window, cx);
        view.update(cx, |view, cx| view.open_upgrade(cx));
        view
    }

    fn cloud_settings_free(window: &mut Window, cx: &mut App) -> AnyView {
        let standing = claude_ready();
        cloud_window_settings(&standing, window, cx).into()
    }

    fn cloud_settings_without_prices(window: &mut Window, cx: &mut App) -> AnyView {
        let standing = claude_ready();
        let view = blank_window_standing(standing.clone(), window, cx);
        open_window_settings(&view, &standing, cx);
        view.into()
    }

    fn cloud_upgrade_one(window: &mut Window, cx: &mut App) -> AnyView {
        cloud_upgrade_window(window, cx).into()
    }

    fn cloud_upgrade_three(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cloud_upgrade_window(window, cx);
        view.update(cx, |view, cx| view.set_upgrade_seats(3, cx));
        view.into()
    }

    fn cloud_upgrade_waiting(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cloud_upgrade_window(window, cx);
        view.update(cx, |view, cx| {
            view.set_upgrade_seats(3, cx);
            view.show_upgrade_waiting(cx);
        });
        view.into()
    }

    fn cloud_upgrade_problem(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cloud_upgrade_window(window, cx);
        view.update(cx, |view, cx| view.fail_upgrade_payment(cx));
        view.into()
    }

    /// A window with the upgrade page open for 3 seats while Cloud can't be bought yet.
    fn cloud_interest_window(window: &mut Window, cx: &mut App) -> Entity<BlankWindow> {
        let view = cloud_upgrade_window(window, cx);
        view.update(cx, |view, cx| {
            let prices = blank::plan::Prices {
                open: false,
                ..cloud_prices()
            };
            view.set_prices(prices, cx);
            view.set_upgrade_seats(3, cx);
        });
        view
    }

    fn cloud_interest(window: &mut Window, cx: &mut App) -> AnyView {
        cloud_interest_window(window, cx).into()
    }

    fn cloud_interest_registering(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cloud_interest_window(window, cx);
        view.update(cx, |view, cx| view.show_upgrade_registering(cx));
        view.into()
    }

    fn cloud_interest_registered(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cloud_interest_window(window, cx);
        view.update(cx, |view, cx| {
            view.show_upgrade_registering(cx);
            view.finish_upgrade_registering(3, true, cx);
        });
        view.into()
    }

    fn cloud_interest_problem(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cloud_interest_window(window, cx);
        view.update(cx, |view, cx| {
            view.show_upgrade_registering(cx);
            view.finish_upgrade_registering(3, false, cx);
        });
        view.into()
    }

    fn cloud_upgrade_4950_100(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cloud_upgrade_window(window, cx);
        view.update(cx, |view, cx| {
            view.set_prices(
                blank::plan::Prices {
                    open: true,
                    base: 4950,
                    seat: 1200,
                    included: 1,
                },
                cx,
            );
            view.set_upgrade_seats(100, cx);
        });
        view.into()
    }

    fn cloud_moving_window(window: &mut Window, cx: &mut App) -> Entity<BlankWindow> {
        let standing = claude_ready();
        let view = blank_window_standing(standing, window, cx);
        view.update(cx, |view, cx| view.show_moving(cx));
        view
    }

    fn cloud_moving_first(window: &mut Window, cx: &mut App) -> AnyView {
        cloud_moving_window(window, cx).into()
    }

    fn cloud_moving_files(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cloud_moving_window(window, cx);
        view.update(cx, |view, cx| {
            view.set_moving_step(blank::moving::MovingStep::CopyingFiles, cx);
            view.set_moving_files(214, 380, cx);
        });
        view.into()
    }

    fn cloud_moving_last(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cloud_moving_window(window, cx);
        view.update(cx, |view, cx| {
            view.set_moving_step(blank::moving::MovingStep::Opening, cx);
        });
        view.into()
    }

    fn cloud_moving_failed_internet(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cloud_moving_window(window, cx);
        view.update(cx, |view, cx| {
            view.set_moving_step(blank::moving::MovingStep::CopyingFiles, cx);
            view.set_moving_files(214, 380, cx);
            view.fail_moving(blank::moving::MovingFailure::Internet, cx);
        });
        view.into()
    }

    fn cloud_moving_failed_other(window: &mut Window, cx: &mut App) -> AnyView {
        let view = cloud_moving_window(window, cx);
        view.update(cx, |view, cx| {
            view.set_moving_step(blank::moving::MovingStep::StartingServer, cx);
            view.fail_moving(blank::moving::MovingFailure::Other, cx);
        });
        view.into()
    }

    fn cloud_scenes() -> Vec<Scene> {
        vec![
            Scene {
                name: "window-settings-free",
                size: (1440.0, 900.0),
                build: cloud_settings_free,
                hover: None,
            },
            Scene {
                name: "window-settings-without-prices",
                size: (1440.0, 900.0),
                build: cloud_settings_without_prices,
                hover: None,
            },
            Scene {
                name: "window-upgrade-1-seat",
                size: (1440.0, 900.0),
                build: cloud_upgrade_one,
                hover: None,
            },
            Scene {
                name: "window-upgrade-3-seats",
                size: (1440.0, 900.0),
                build: cloud_upgrade_three,
                hover: None,
            },
            Scene {
                name: "window-upgrade-waiting",
                size: (1440.0, 900.0),
                build: cloud_upgrade_waiting,
                hover: None,
            },
            Scene {
                name: "window-upgrade-problem",
                size: (1440.0, 900.0),
                build: cloud_upgrade_problem,
                hover: None,
            },
            Scene {
                name: "window-interest",
                size: (1440.0, 900.0),
                build: cloud_interest,
                hover: None,
            },
            Scene {
                name: "window-interest-registering",
                size: (1440.0, 900.0),
                build: cloud_interest_registering,
                hover: None,
            },
            Scene {
                name: "window-interest-registered",
                size: (1440.0, 900.0),
                build: cloud_interest_registered,
                hover: None,
            },
            Scene {
                name: "window-interest-problem",
                size: (1440.0, 900.0),
                build: cloud_interest_problem,
                hover: None,
            },
            Scene {
                name: "window-upgrade-4950-100",
                size: (1440.0, 900.0),
                build: cloud_upgrade_4950_100,
                hover: None,
            },
            Scene {
                name: "window-upgrade-small",
                size: (640.0, 420.0),
                build: cloud_upgrade_one,
                hover: None,
            },
            Scene {
                name: "window-moving-first",
                size: (1440.0, 900.0),
                build: cloud_moving_first,
                hover: None,
            },
            Scene {
                name: "window-moving-files",
                size: (1440.0, 900.0),
                build: cloud_moving_files,
                hover: None,
            },
            Scene {
                name: "window-moving-last",
                size: (1440.0, 900.0),
                build: cloud_moving_last,
                hover: None,
            },
            Scene {
                name: "window-moving-failed-internet",
                size: (1440.0, 900.0),
                build: cloud_moving_failed_internet,
                hover: None,
            },
            Scene {
                name: "window-moving-failed-other",
                size: (1440.0, 900.0),
                build: cloud_moving_failed_other,
                hover: None,
            },
        ]
    }

    fn c17c_notice(plan: blank::plan::CloudPlan, window: &mut Window, cx: &mut App) -> AnyView {
        let view = blank_window_standing(claude_ready(), window, cx);
        view.update(cx, |view, cx| view.set_cloud_plan(plan, cx));
        view.into()
    }

    fn c17c_not_moved(window: &mut Window, cx: &mut App) -> AnyView {
        c17c_notice(blank::plan::CloudPlan::NotMoved, window, cx)
    }

    fn c17c_moved(window: &mut Window, cx: &mut App) -> AnyView {
        c17c_notice(blank::plan::CloudPlan::Moved, window, cx)
    }

    fn c17c_plan(plan: blank::plan::CloudPlan, window: &mut Window, cx: &mut App) -> AnyView {
        let standing = claude_ready();
        let view = blank_window_standing(standing.clone(), window, cx);
        view.update(cx, |view, cx| view.set_cloud_plan(plan, cx));
        open_window_settings(&view, &standing, cx);
        if let Some(settings) = view.read(cx).settings().cloned() {
            settings.update(cx, |settings, cx| settings.open_on(SettingsPart::Plan, cx));
        }
        view.into()
    }

    fn c17c_plan_not_moved(window: &mut Window, cx: &mut App) -> AnyView {
        c17c_plan(blank::plan::CloudPlan::NotMoved, window, cx)
    }

    fn c17c_plan_moved(window: &mut Window, cx: &mut App) -> AnyView {
        c17c_plan(blank::plan::CloudPlan::Moved, window, cx)
    }

    fn c17c_moving_failure(
        reason: blank::moving::MovingFailure,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        let view = cloud_moving_window(window, cx);
        view.update(cx, |view, cx| {
            view.set_moving_step(blank::moving::MovingStep::Checking, cx);
            view.fail_moving(reason, cx);
        });
        view.into()
    }

    fn c17c_slow(window: &mut Window, cx: &mut App) -> AnyView {
        c17c_moving_failure(blank::moving::MovingFailure::Slow, window, cx)
    }

    fn c17c_full(window: &mut Window, cx: &mut App) -> AnyView {
        c17c_moving_failure(blank::moving::MovingFailure::Full, window, cx)
    }

    fn c17c_scenes() -> Vec<Scene> {
        let full = (1440.0, 900.0);
        let small = (640.0, 420.0);
        vec![
            Scene {
                name: "window-cloud-not-moved",
                size: full,
                build: c17c_not_moved,
                hover: None,
            },
            Scene {
                name: "window-cloud-moved",
                size: full,
                build: c17c_moved,
                hover: None,
            },
            Scene {
                name: "window-settings-paid-not-moved",
                size: full,
                build: c17c_plan_not_moved,
                hover: None,
            },
            Scene {
                name: "window-settings-paid-moved",
                size: full,
                build: c17c_plan_moved,
                hover: None,
            },
            Scene {
                name: "window-moving-failed-slow",
                size: full,
                build: c17c_slow,
                hover: None,
            },
            Scene {
                name: "window-moving-failed-full",
                size: full,
                build: c17c_full,
                hover: None,
            },
            Scene {
                name: "window-cloud-not-moved-small",
                size: small,
                build: c17c_not_moved,
                hover: None,
            },
            Scene {
                name: "window-cloud-moved-small",
                size: small,
                build: c17c_moved,
                hover: None,
            },
            Scene {
                name: "window-settings-paid-not-moved-small",
                size: small,
                build: c17c_plan_not_moved,
                hover: None,
            },
            Scene {
                name: "window-settings-paid-moved-small",
                size: small,
                build: c17c_plan_moved,
                hover: None,
            },
            Scene {
                name: "window-moving-failed-slow-small",
                size: small,
                build: c17c_slow,
                hover: None,
            },
            Scene {
                name: "window-moving-failed-full-small",
                size: small,
                build: c17c_full,
                hover: None,
            },
        ]
    }

    fn c5_cloud_window(window: &mut Window, cx: &mut App) -> Entity<BlankWindow> {
        cx.new(|cx| BlankWindow::new(Workspace::default(), Vec::new(), window, cx))
    }

    fn c5_notice(notice: blank::cloud::CloudNotice, window: &mut Window, cx: &mut App) -> AnyView {
        let view = blank_window_standing(claude_ready(), window, cx);
        view.update(cx, |view, cx| view.set_cloud_notice(notice, cx));
        view.into()
    }

    fn c5_opening(
        opening: blank::cloud::CloudOpening,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        let view = c5_cloud_window(window, cx);
        view.update(cx, |view, cx| view.set_cloud_opening(opening, cx));
        view.into()
    }

    fn c5_ended(
        reason: blank::cloud::EndedReason,
        update: UpdateStatus,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        let view = c5_cloud_window(window, cx);
        view.update(cx, |view, cx| view.set_ended_preview(reason, update, cx));
        view.into()
    }

    fn c5_idle() -> UpdateStatus {
        UpdateStatus {
            phase: UpdatePhase::Idle,
            restarting: false,
        }
    }

    fn c5_reconnecting(window: &mut Window, cx: &mut App) -> AnyView {
        c5_notice(blank::cloud::CloudNotice::Reconnecting, window, cx)
    }

    fn c5_no_connection(window: &mut Window, cx: &mut App) -> AnyView {
        c5_notice(blank::cloud::CloudNotice::NoConnection, window, cx)
    }

    fn c5_unreachable(window: &mut Window, cx: &mut App) -> AnyView {
        c5_opening(blank::cloud::CloudOpening::Unreachable, window, cx)
    }

    fn c5_starting(window: &mut Window, cx: &mut App) -> AnyView {
        c5_opening(blank::cloud::CloudOpening::Starting, window, cx)
    }

    fn c5_no_seat(window: &mut Window, cx: &mut App) -> AnyView {
        c5_ended(blank::cloud::EndedReason::NoSeat, c5_idle(), window, cx)
    }

    fn c5_closed_teammate(window: &mut Window, cx: &mut App) -> AnyView {
        c5_ended(
            blank::cloud::EndedReason::ClosedTeammate,
            c5_idle(),
            window,
            cx,
        )
    }

    fn c5_closed_owner(window: &mut Window, cx: &mut App) -> AnyView {
        c5_ended(
            blank::cloud::EndedReason::ClosedOwner,
            c5_idle(),
            window,
            cx,
        )
    }

    fn c5_other_version(window: &mut Window, cx: &mut App) -> AnyView {
        c5_ended(
            blank::cloud::EndedReason::OtherVersion,
            c5_idle(),
            window,
            cx,
        )
    }

    fn c5_update_loading(window: &mut Window, cx: &mut App) -> AnyView {
        c5_ended(
            blank::cloud::EndedReason::OtherVersion,
            UpdateStatus {
                phase: UpdatePhase::Downloading {
                    version: sample_update_version(),
                },
                restarting: false,
            },
            window,
            cx,
        )
    }

    fn c5_update_ready(window: &mut Window, cx: &mut App) -> AnyView {
        c5_ended(
            blank::cloud::EndedReason::OtherVersion,
            UpdateStatus {
                phase: UpdatePhase::Ready {
                    version: sample_update_version(),
                },
                restarting: false,
            },
            window,
            cx,
        )
    }

    fn c5_scenes() -> Vec<Scene> {
        let full = (1440.0, 900.0);
        vec![
            Scene {
                name: "window-cloud-reconnecting",
                size: full,
                build: c5_reconnecting,
                hover: None,
            },
            Scene {
                name: "window-cloud-no-connection",
                size: full,
                build: c5_no_connection,
                hover: None,
            },
            Scene {
                name: "window-cloud-opening-unreachable",
                size: full,
                build: c5_unreachable,
                hover: None,
            },
            Scene {
                name: "window-cloud-opening-starting",
                size: full,
                build: c5_starting,
                hover: None,
            },
            Scene {
                name: "window-cloud-ended-no-seat",
                size: full,
                build: c5_no_seat,
                hover: None,
            },
            Scene {
                name: "window-cloud-ended-closed-teammate",
                size: full,
                build: c5_closed_teammate,
                hover: None,
            },
            Scene {
                name: "window-cloud-ended-closed-owner",
                size: full,
                build: c5_closed_owner,
                hover: None,
            },
            Scene {
                name: "window-cloud-ended-other-version",
                size: full,
                build: c5_other_version,
                hover: None,
            },
            Scene {
                name: "window-cloud-update-loading",
                size: full,
                build: c5_update_loading,
                hover: None,
            },
            Scene {
                name: "window-cloud-update-ready",
                size: full,
                build: c5_update_ready,
                hover: None,
            },
            Scene {
                name: "window-cloud-ended-no-seat-small",
                size: (640.0, 420.0),
                build: c5_no_seat,
                hover: None,
            },
        ]
    }

    /// The owner's ended page with how fetching or opening a copy stands.
    fn c17d_ended(
        copy: blank::restore::CopyDisplay,
        update: UpdateStatus,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        let view = c5_cloud_window(window, cx);
        view.update(cx, |view, cx| {
            view.set_ended_preview(blank::cloud::EndedReason::ClosedOwner, update, cx);
            view.set_ended_copy_preview(copy, cx);
        });
        view.into()
    }

    fn c17d_ended_idle(window: &mut Window, cx: &mut App) -> AnyView {
        c17d_ended(blank::restore::CopyDisplay::Idle, c5_idle(), window, cx)
    }

    fn c17d_ended_loading(window: &mut Window, cx: &mut App) -> AnyView {
        c17d_ended(
            blank::restore::CopyDisplay::Loading {
                done: 120 * 1024 * 1024,
                total: 340 * 1024 * 1024,
            },
            c5_idle(),
            window,
            cx,
        )
    }

    fn c17d_ended_opening(window: &mut Window, cx: &mut App) -> AnyView {
        c17d_ended(blank::restore::CopyDisplay::Opening, c5_idle(), window, cx)
    }

    fn c17d_ended_saved(window: &mut Window, cx: &mut App) -> AnyView {
        c17d_ended(blank::restore::CopyDisplay::Saved, c5_idle(), window, cx)
    }

    fn c17d_ended_problem(
        problem: blank::restore::CopyProblem,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        c17d_ended(
            blank::restore::CopyDisplay::Problem(problem),
            c5_idle(),
            window,
            cx,
        )
    }

    fn c17d_ended_stopped(window: &mut Window, cx: &mut App) -> AnyView {
        c17d_ended_problem(blank::restore::CopyProblem::DownloadStopped, window, cx)
    }

    fn c17d_ended_no_room(window: &mut Window, cx: &mut App) -> AnyView {
        c17d_ended_problem(blank::restore::CopyProblem::NoRoom, window, cx)
    }

    fn c17d_ended_damaged(window: &mut Window, cx: &mut App) -> AnyView {
        c17d_ended_problem(blank::restore::CopyProblem::Damaged, window, cx)
    }

    fn c17d_ended_newer(window: &mut Window, cx: &mut App) -> AnyView {
        c17d_ended_problem(blank::restore::CopyProblem::Newer, window, cx)
    }

    fn c17d_ended_no_copy(window: &mut Window, cx: &mut App) -> AnyView {
        c17d_ended_problem(blank::restore::CopyProblem::NoCopy, window, cx)
    }

    fn c17d_data(state: blank::restore::DataState, window: &mut Window, cx: &mut App) -> AnyView {
        let standing = claude_ready();
        let view = cloud_window_settings(&standing, window, cx);
        let settings = view.read(cx).settings().cloned();
        if let Some(settings) = settings {
            settings.update(cx, |settings, cx| {
                settings.show_data(Some(state), cx);
                settings.open_on(SettingsPart::Data, cx);
            });
        }
        view.into()
    }

    fn c17d_data_idle(window: &mut Window, cx: &mut App) -> AnyView {
        c17d_data(blank::restore::DataState::Idle, window, cx)
    }

    fn c17d_data_asking(window: &mut Window, cx: &mut App) -> AnyView {
        c17d_data(
            blank::restore::DataState::Asking {
                file: "Blank 2026-12-26.blank".to_string(),
            },
            window,
            cx,
        )
    }

    fn c17d_data_opening(window: &mut Window, cx: &mut App) -> AnyView {
        c17d_data(blank::restore::DataState::Opening, window, cx)
    }

    fn c17d_scenes() -> Vec<Scene> {
        let full = (1440.0, 900.0);
        vec![
            Scene {
                name: "window-cloud-copy-idle",
                size: full,
                build: c17d_ended_idle,
                hover: None,
            },
            Scene {
                name: "window-cloud-copy-loading",
                size: full,
                build: c17d_ended_loading,
                hover: None,
            },
            Scene {
                name: "window-cloud-copy-opening",
                size: full,
                build: c17d_ended_opening,
                hover: None,
            },
            Scene {
                name: "window-cloud-copy-saved",
                size: full,
                build: c17d_ended_saved,
                hover: None,
            },
            Scene {
                name: "window-cloud-copy-small",
                size: (640.0, 420.0),
                build: c17d_ended_idle,
                hover: None,
            },
            Scene {
                name: "window-cloud-copy-stopped",
                size: full,
                build: c17d_ended_stopped,
                hover: None,
            },
            Scene {
                name: "window-cloud-copy-no-room",
                size: full,
                build: c17d_ended_no_room,
                hover: None,
            },
            Scene {
                name: "window-cloud-copy-damaged",
                size: full,
                build: c17d_ended_damaged,
                hover: None,
            },
            Scene {
                name: "window-cloud-copy-newer",
                size: full,
                build: c17d_ended_newer,
                hover: None,
            },
            Scene {
                name: "window-cloud-copy-no-copy",
                size: full,
                build: c17d_ended_no_copy,
                hover: None,
            },
            Scene {
                name: "window-settings-your-data",
                size: full,
                build: c17d_data_idle,
                hover: None,
            },
            Scene {
                name: "window-settings-your-data-question",
                size: full,
                build: c17d_data_asking,
                hover: None,
            },
            Scene {
                name: "window-settings-your-data-opening",
                size: full,
                build: c17d_data_opening,
                hover: None,
            },
            Scene {
                name: "window-settings-your-data-small",
                size: (640.0, 420.0),
                build: c17d_data_idle,
                hover: None,
            },
        ]
    }

    fn key_scenes() -> Vec<KeyScene> {
        vec![
            KeyScene {
                name: "controls-pick-list-open",
                size: (640.0, 420.0),
                build: controls_pick_list_open,
                keys: "down down",
            },
            KeyScene {
                name: "controls-pick-list-long",
                size: (640.0, 420.0),
                build: controls_pick_list_long,
                keys: "end",
            },
            KeyScene {
                name: "window-typed-anywhere",
                size: (1440.0, 900.0),
                build: blank_window_list_keys,
                keys: "n e t space 3 0",
            },
            KeyScene {
                name: "window-list-cursor",
                size: (1440.0, 900.0),
                build: blank_window_list_keys,
                keys: "down down down",
            },
            KeyScene {
                name: "window-today-cursor",
                size: (1440.0, 900.0),
                build: blank_window_keys,
                keys: "down down",
            },
            KeyScene {
                name: "window-today-cursor-open",
                size: (1440.0, 900.0),
                build: blank_window_keys,
                keys: "down enter",
            },
            KeyScene {
                name: "window-list-page-down",
                size: (1440.0, 900.0),
                build: blank_window_list_long_keys,
                keys: "pagedown pagedown",
            },
            KeyScene {
                name: "window-list-page-up",
                size: (1440.0, 900.0),
                build: blank_window_list_long_keys,
                keys: "pagedown pagedown pageup",
            },
            KeyScene {
                name: "window-today-page-small",
                size: (640.0, 420.0),
                build: blank_window_keys,
                keys: "pagedown",
            },
            KeyScene {
                name: "window-list-end",
                size: (1440.0, 900.0),
                build: blank_window_list_long_keys,
                keys: "end",
            },
            KeyScene {
                name: "window-list-home",
                size: (1440.0, 900.0),
                build: blank_window_list_long_keys,
                keys: "end home",
            },
            KeyScene {
                name: "window-list-end-empty-bar",
                size: (1440.0, 900.0),
                build: blank_window_list_long_keys,
                keys: "x backspace end",
            },
            KeyScene {
                name: "window-list-end-typing",
                size: (1440.0, 900.0),
                build: blank_window_list_long_keys,
                keys: "x end",
            },
            KeyScene {
                name: "window-today-end-small",
                size: (640.0, 420.0),
                build: blank_window_keys,
                keys: "end",
            },
            KeyScene {
                name: "window-today-home-small",
                size: (640.0, 420.0),
                build: blank_window_keys,
                keys: "end home",
            },
            KeyScene {
                name: "window-reply-scrolled",
                size: (1440.0, 900.0),
                build: blank_window_reply_long_keys,
                keys: "pagedown",
            },
            KeyScene {
                name: "window-settings",
                size: (1440.0, 900.0),
                build: blank_window_settings_keys,
                keys: "cmd-,",
            },
            KeyScene {
                name: "window-settings-not-signed-in",
                size: (1440.0, 900.0),
                build: blank_window_settings_not_signed_in_keys,
                keys: "cmd-,",
            },
            KeyScene {
                name: "window-settings-not-installed",
                size: (1440.0, 900.0),
                build: blank_window_settings_not_installed_keys,
                keys: "cmd-,",
            },
            KeyScene {
                name: "window-settings-over-sheet",
                size: (1440.0, 900.0),
                build: blank_window_settings_over_sheet_keys,
                keys: "cmd-,",
            },
            KeyScene {
                name: "window-settings-not-connected",
                size: (1440.0, 900.0),
                build: blank_window_settings_not_connected_keys,
                keys: "cmd-,",
            },
            KeyScene {
                name: "window-settings-small",
                size: (640.0, 420.0),
                build: blank_window_settings_not_signed_in_keys,
                keys: "cmd-,",
            },
            KeyScene {
                name: "window-settings-closed",
                size: (1440.0, 900.0),
                build: blank_window_keys,
                keys: "cmd-, escape",
            },
            KeyScene {
                name: "window-settings-set-up",
                size: (1440.0, 900.0),
                build: blank_window_settings_set_up_keys,
                keys: "cmd-,",
            },
            KeyScene {
                name: "window-settings-installing",
                size: (1440.0, 900.0),
                build: blank_window_settings_installing_keys,
                keys: "cmd-,",
            },
            KeyScene {
                name: "window-settings-sign-in",
                size: (1440.0, 900.0),
                build: blank_window_settings_sign_in_keys,
                keys: "cmd-,",
            },
            KeyScene {
                name: "window-settings-signing-in",
                size: (1440.0, 900.0),
                build: blank_window_settings_signing_in_keys,
                keys: "cmd-,",
            },
            KeyScene {
                name: "window-settings-sign-in-failed",
                size: (1440.0, 900.0),
                build: blank_window_settings_sign_in_failed_keys,
                keys: "cmd-,",
            },
            KeyScene {
                name: "window-settings-ai-code",
                size: (1440.0, 900.0),
                build: blank_window_settings_ai_code_keys,
                keys: "cmd-,",
            },
            KeyScene {
                name: "window-settings-ai-code-typed",
                size: (1440.0, 900.0),
                build: blank_window_settings_ai_code_typed_keys,
                keys: "cmd-,",
            },
            KeyScene {
                name: "window-settings-ai-code-blocked",
                size: (1440.0, 900.0),
                build: blank_window_settings_ai_code_blocked_keys,
                keys: "cmd-,",
            },
            KeyScene {
                name: "row-menu-open",
                size: (360.0, 220.0),
                build: row_menu_open_gallery,
                keys: "enter down",
            },
            KeyScene {
                name: "controls-date-open",
                size: (640.0, 420.0),
                build: controls::date_open_scene,
                keys: "enter left",
            },
            KeyScene {
                name: "controls-date-next-month",
                size: (640.0, 420.0),
                build: controls::date_open_scene,
                keys: "enter pagedown",
            },
            KeyScene {
                name: "controls-number-typing",
                size: (640.0, 420.0),
                build: controls::number_typing_scene,
                keys: "1 2 0 0 . 5 0 7 x -",
            },
            KeyScene {
                name: "controls-long-text-typing",
                size: (640.0, 420.0),
                build: controls::long_text_typing_scene,
                keys: "h e l l o enter w o r l d",
            },
            KeyScene {
                name: "board-move-menu",
                size: (1200.0, 560.0),
                build: board_keys_scene,
                keys: "down right right space",
            },
            KeyScene {
                name: "board-keys",
                size: (1200.0, 560.0),
                build: board_keys_scene,
                keys: "down right right",
            },
            KeyScene {
                name: "calendar-add-open",
                size: (1200.0, 900.0),
                build: calendar_add_open,
                keys: "right right right enter",
            },
            KeyScene {
                name: "calendar-day-open",
                size: (1200.0, 900.0),
                build: calendar_day_open,
                keys: "right right right enter",
            },
            KeyScene {
                name: "calendar-day-empty",
                size: (1200.0, 900.0),
                build: calendar_day_empty,
                keys: "right enter",
            },
            KeyScene {
                name: "calendar-next-month",
                size: (1200.0, 760.0),
                build: calendar_next_month,
                keys: "pagedown",
            },
            KeyScene {
                name: "calendar-bars-day-open",
                size: (1200.0, 960.0),
                build: calendar_bars_keys,
                keys: "up right right enter",
            },
            KeyScene {
                name: "page-number-tile-focused",
                size: (1440.0, 900.0),
                build: page_number_tile_keys,
                keys: "tab",
            },
            KeyScene {
                name: "page-number-tile-enter",
                size: (1440.0, 900.0),
                build: page_number_tile_keys,
                keys: "tab enter",
            },
            KeyScene {
                name: "page-action-held",
                size: (1440.0, 900.0),
                build: page_board_keys_scene,
                keys: "tab tab tab",
            },
            KeyScene {
                name: "page-board-keys",
                size: (1440.0, 900.0),
                build: page_board_keys_scene,
                keys: "tab down right",
            },
            KeyScene {
                name: "page-board-menu",
                size: (1440.0, 900.0),
                build: page_board_keys_scene,
                keys: "tab down space",
            },
            KeyScene {
                name: "sheet-edit-tab",
                size: (1440.0, 560.0),
                build: sheet_edit_rest,
                keys: "tab",
            },
            KeyScene {
                name: "window-list-form-tab",
                size: (1440.0, 900.0),
                build: print_orders_form_open,
                keys: "tab",
            },
            KeyScene {
                name: "window-list-form-typing",
                size: (1440.0, 900.0),
                build: print_orders_form_open,
                keys: "h i",
            },
            KeyScene {
                name: "window-list-form-escape",
                size: (1440.0, 900.0),
                build: print_orders_form_open,
                keys: "escape",
            },
            KeyScene {
                name: "list-form-start-needed",
                size: (1440.0, 900.0),
                build: starting_form_needed,
                keys: "enter",
            },
            KeyScene {
                name: "window-settings-over-sheet-escape",
                size: (1440.0, 900.0),
                build: blank_window_settings_over_sheet_keys,
                keys: "cmd-, escape",
            },
        ]
    }

    /// The calendar drag pictures, with the pointer pressed at `from` and dragged to `to`.
    fn drag_scenes() -> Vec<DragScene> {
        vec![
            DragScene {
                name: "calendar-drag-other",
                size: (1200.0, 760.0),
                build: calendar_move,
                from: (70.0, 401.0),
                to: (400.0, 420.0),
            },
            DragScene {
                name: "calendar-drag-own",
                size: (1200.0, 760.0),
                build: calendar_move,
                from: (1050.0, 401.0),
                to: (1050.0, 450.0),
            },
            DragScene {
                name: "calendar-bars-drag",
                size: (1200.0, 960.0),
                build: calendar_bars_move,
                from: (271.0, 475.0),
                to: (765.0, 560.0),
            },
            DragScene {
                name: "timeline-drag-move",
                size: (1440.0, 900.0),
                build: timeline_edit_scene,
                from: (662.4, 258.0),
                to: (722.4, 258.0),
            },
            DragScene {
                name: "window-list-views-timeline-drag-move",
                size: (1440.0, 900.0),
                build: blank_window_list_views_timeline,
                from: (484.0, 185.0),
                to: (520.0, 185.0),
            },
            DragScene {
                name: "timeline-drag-stretch",
                size: (1440.0, 900.0),
                build: timeline_edit_scene,
                from: (624.4, 150.0),
                to: (660.4, 150.0),
            },
            DragScene {
                name: "week-drag-move",
                size: (1440.0, 900.0),
                build: week_move,
                from: (175.0, 196.0),
                to: (743.0, 304.0),
            },
            DragScene {
                name: "week-drag-stretch",
                size: (1440.0, 900.0),
                build: week_stretch,
                from: (175.0, 517.0),
                to: (175.0, 616.0),
            },
            DragScene {
                name: "timeline-link-draw",
                size: (1440.0, 900.0),
                build: timeline_link_scene,
                from: (490.4, 114.0),
                to: (602.4, 186.0),
            },
            DragScene {
                name: "timeline-link-draw-blocked",
                size: (1440.0, 900.0),
                build: timeline_link_scene,
                from: (562.4, 150.0),
                to: (626.4, 222.0),
            },
            DragScene {
                name: "timeline-link-marked",
                size: (1440.0, 900.0),
                build: timeline_link_scene,
                from: (490.4, 128.0),
                to: (490.4, 128.0),
            },
            DragScene {
                name: "list-calendar-week-drag",
                size: (1440.0, 900.0),
                build: blank_window_list_views_calendar_week,
                from: (500.0, 300.0),
                to: (740.0, 350.0),
            },
            DragScene {
                name: "week-drag-all-day",
                size: (1440.0, 900.0),
                build: week_move,
                from: (350.0, 118.0),
                to: (930.0, 118.0),
            },
        ]
    }

    pub fn run(output_dir: PathBuf) -> Result<()> {
        std::fs::create_dir_all(&output_dir)?;

        let picture = blank::picture::draw(blank::picture::PictureRequest {
            workspace: sample_workspace(),
            today: sample_today(),
            screen: blank::picture::Screen::List {
                list: "leads".to_string(),
                page: sample_leads(),
                new_row_form_open: false,
                view: None,
                board: None,
                calendar: None,
                timeline: None,
                month: None,
                week: None,
                day: None,
            },
            size: None,
            mode: ThemeMode::Light,
        })
        .map_err(|reason| anyhow::anyhow!(reason))?;
        let path = output_dir.join("picture-list-light.png");
        std::fs::write(&path, picture)?;
        println!("{}", path.display());

        let mut cx = VisualTestAppContext::new(gpui_platform::current_platform(false));
        cx.update(|cx| {
            // Pictures show every turning ring at its start and let the offscreen window settle.
            cx.set_reduce_motion(true);
            blank_ui::load_fonts(cx)?;
            bind_default_keys(cx);
            blank_ui::bind_text_input_keys(cx);
            bind_row_menu_keys(cx);
            blank_ui::bind_sidebar_keys(cx);
            blank_ui::bind_control_keys(cx);
            blank_ui::bind_field_keys(cx);
            blank::board_view::bind_board_keys(cx);
            blank::calendar_view::bind_calendar_keys(cx);
            blank::mail_thread_text::bind_mail_text_keys(cx);
            Ok::<(), anyhow::Error>(())
        })?;

        let palettes = [("light", ThemeMode::Light), ("dark", ThemeMode::Dark)];

        for (palette_name, mode) in palettes {
            cx.update(|cx| cx.set_global(Theme::for_mode(mode)));

            for scene in scenes() {
                let (width, height) = scene.size;
                let window =
                    cx.open_offscreen_window(size(px(width), px(height)), |window, cx| {
                        let root = (scene.build)(window, cx);
                        cx.new(|_| SceneView(root))
                    })?;
                cx.run_until_parked();

                let image = cx.capture_screenshot(window.into())?;
                let path = output_dir.join(format!("{}-{}.png", scene.name, palette_name));
                image.save(&path)?;
                println!("{} {}x{}", path.display(), image.width(), image.height());

                if let Some((x, y)) = scene.hover {
                    cx.simulate_mouse_move(
                        window.into(),
                        point(px(x), px(y)),
                        None,
                        Modifiers::default(),
                    );
                    cx.run_until_parked();
                    let image = cx.capture_screenshot(window.into())?;
                    let path =
                        output_dir.join(format!("{}-hover-{}.png", scene.name, palette_name));
                    image.save(&path)?;
                    println!("{} {}x{}", path.display(), image.width(), image.height());
                }

                cx.update_window(window.into(), |_, window, _| window.remove_window())?;
            }

            for scene in key_scenes() {
                let (width, height) = scene.size;
                let window =
                    cx.open_offscreen_window(size(px(width), px(height)), |window, cx| {
                        let root = (scene.build)(window, cx);
                        cx.new(|_| SceneView(root))
                    })?;
                cx.run_until_parked();
                cx.simulate_keystrokes(window.into(), scene.keys);
                cx.run_until_parked();

                let image = cx.capture_screenshot(window.into())?;
                let path = output_dir.join(format!("{}-{}.png", scene.name, palette_name));
                image.save(&path)?;
                println!("{} {}x{}", path.display(), image.width(), image.height());

                cx.update_window(window.into(), |_, window, _| window.remove_window())?;
            }

            scrollbar_pictures(&mut cx, &output_dir, palette_name)?;
            for scene in drag_scenes() {
                let (width, height) = scene.size;
                let window =
                    cx.open_offscreen_window(size(px(width), px(height)), |window, cx| {
                        let root = (scene.build)(window, cx);
                        cx.new(|_| SceneView(root))
                    })?;
                cx.run_until_parked();
                cx.simulate_mouse_down(
                    window.into(),
                    point(px(scene.from.0), px(scene.from.1)),
                    MouseButton::Left,
                    Modifiers::default(),
                );
                cx.simulate_mouse_move(
                    window.into(),
                    point(px(scene.from.0 + 4.0), px(scene.from.1)),
                    Some(MouseButton::Left),
                    Modifiers::default(),
                );
                cx.simulate_mouse_move(
                    window.into(),
                    point(px(scene.to.0), px(scene.to.1)),
                    Some(MouseButton::Left),
                    Modifiers::default(),
                );
                cx.run_until_parked();
                let image = cx.capture_screenshot(window.into())?;
                let path = output_dir.join(format!("{}-{}.png", scene.name, palette_name));
                image.save(&path)?;
                println!("{} {}x{}", path.display(), image.width(), image.height());
                cx.simulate_mouse_up(
                    window.into(),
                    point(px(scene.to.0), px(scene.to.1)),
                    MouseButton::Left,
                    Modifiers::default(),
                );
                cx.run_until_parked();
                cx.update_window(window.into(), |_, window, _| window.remove_window())?;
            }
            board_drag_pictures(&mut cx, &output_dir, palette_name)?;
            board_scroll_pictures(&mut cx, &output_dir, palette_name)?;
            list_calendar_pictures(&mut cx, &output_dir, palette_name)?;
        }

        Ok(())
    }

    /// Days from 1 January 1970 to a day written `YYYY-MM-DD`.
    fn calendar_day_number(text: &str) -> Option<i64> {
        let mut parts = text.split('-');
        let year: i64 = parts.next()?.parse().ok()?;
        let month: i64 = parts.next()?.parse().ok()?;
        let day: i64 = parts.next()?.parse().ok()?;
        let year = if month <= 2 { year - 1 } else { year };
        let era = if year >= 0 { year } else { year - 399 } / 400;
        let year_of_era = year - era * 400;
        let month_part = month + if month > 2 { -3 } else { 9 };
        let day_of_year = (153 * month_part + 2) / 5 + day - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        Some(era * 146_097 + day_of_era - 719_468)
    }
    /// A day written `YYYY-MM-DD` from days since 1 January 1970.
    fn day_text_from_number(days: i64) -> String {
        let shifted = days + 719_468;
        let era = if shifted >= 0 {
            shifted
        } else {
            shifted - 146_096
        } / 146_097;
        let day_of_era = shifted - era * 146_097;
        let year_of_era =
            (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let year = year_of_era + era * 400;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let month_part = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * month_part + 2) / 5 + 1;
        let month = month_part + if month_part < 10 { 3 } else { -9 };
        let year = year + i64::from(month <= 2);
        format!("{year:04}-{month:02}-{day:02}")
    }

    /// The day `delta` days after `text`, written `YYYY-MM-DD`.
    fn day_shifted(text: &str, delta: i64) -> Option<String> {
        Some(day_text_from_number(calendar_day_number(text)? + delta))
    }

    /// A day written `YYYY-MM-DD` from the number of days since 1 January 1970.
    fn calendar_day_text(number: i64) -> String {
        let z = number + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = mp + if mp < 10 { 3 } else { -9 };
        let y = y + i64::from(m <= 2);
        format!("{y:04}-{m:02}-{d:02}")
    }

    /// The day `delta` days from `day`, written `YYYY-MM-DD`.
    fn calendar_day_add(day: &str, delta: i64) -> Option<String> {
        Some(calendar_day_text(calendar_day_number(day)? + delta))
    }

    /// The Monday and Sunday of the week that `day` falls in.
    fn calendar_week_of(day: &str) -> Option<(String, String)> {
        let number = calendar_day_number(day)?;
        let monday = number - (number + 3).rem_euclid(7);
        Some((calendar_day_text(monday), calendar_day_text(monday + 6)))
    }

    /// A minute after midnight written as the list writes a time, such as `9:12 am`.
    fn clock_words(minute: u16) -> String {
        let hour = minute / 60;
        let suffix = if hour < 12 { "am" } else { "pm" };
        let shown = match hour % 12 {
            0 => 12,
            other => other,
        };
        format!("{shown}:{:02} {suffix}", minute % 60)
    }

    /// A calendar's rows once each, in the order its days give them.
    fn calendar_rows(page: &CalendarPage) -> Vec<CalendarItemRow> {
        let mut rows: Vec<CalendarItemRow> = Vec::new();
        for day in &page.days {
            for row in &day.items {
                let duplicate = match &row.row_key {
                    Some(key) => rows.iter().any(|held| held.row_key.as_ref() == Some(key)),
                    None => rows.contains(row),
                };
                if !duplicate {
                    rows.push(row.clone());
                }
            }
        }
        rows
    }

    /// One calendar row by its key, among its days' items.
    fn calendar_row(page: &CalendarPage, key: &Json) -> Option<CalendarItemRow> {
        page.days
            .iter()
            .flat_map(|day| day.items.iter())
            .find(|row| row.row_key.as_ref() == Some(key))
            .cloned()
    }

    fn settle(cx: &VisualTestAppContext) {
        for _ in 0..25 {
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(20));
        }
        cx.run_until_parked();
    }

    /// Does what waits for the next frame, which no display asks for here.
    fn next_frame(cx: &mut VisualTestAppContext, window: AnyWindowHandle) -> Result<()> {
        cx.update_window(window, |_, window, cx| {
            window.simulate_next_frame(cx);
        })
    }

    fn wait_until(
        cx: &VisualTestAppContext,
        what: &str,
        ready: impl Fn(&App) -> bool,
    ) -> Result<()> {
        wait_until_within(cx, what, Duration::from_secs(120), ready)
    }

    fn wait_until_within(
        cx: &VisualTestAppContext,
        what: &str,
        limit: Duration,
        ready: impl Fn(&App) -> bool,
    ) -> Result<()> {
        let started = Instant::now();
        loop {
            cx.run_until_parked();
            if cx.read(|cx| ready(cx)) {
                return Ok(());
            }
            if started.elapsed() >= limit {
                anyhow::bail!("{what} took more than {} seconds", limit.as_secs());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Waits up to thirty seconds for one of the bar steps.
    fn wait_for_bar(
        cx: &VisualTestAppContext,
        what: &str,
        ready: impl Fn(&App) -> bool,
    ) -> Result<()> {
        wait_until_within(cx, what, Duration::from_secs(30), ready)
    }

    /// Waits up to thirty seconds for one step of a set-up session.
    fn wait_for_setup(
        cx: &VisualTestAppContext,
        what: &str,
        ready: impl Fn(&App) -> bool,
    ) -> Result<()> {
        wait_until_within(cx, what, Duration::from_secs(30), ready)
    }

    /// Waits for something that needs the window to say, as `wait_until` does with the
    /// window in hand. Up to 120 seconds.
    fn wait_for_window(
        cx: &mut VisualTestAppContext,
        window: AnyWindowHandle,
        what: &str,
        mut ready: impl FnMut(&mut Window, &mut App) -> bool,
    ) -> Result<()> {
        let started = Instant::now();
        loop {
            cx.run_until_parked();
            if cx.update_window(window, |_, window, cx| ready(window, cx))? {
                return Ok(());
            }
            if started.elapsed() >= Duration::from_secs(120) {
                anyhow::bail!("{what} took more than 120 seconds");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Types `text` at the keyboard and presses Enter. With `replace`, selects the bar's
    /// text first so that what is typed replaces it.
    fn type_in_bar(
        cx: &mut VisualTestAppContext,
        window: AnyWindowHandle,
        text: &str,
        replace: bool,
    ) {
        if replace {
            cx.simulate_keystrokes(window, "cmd-a");
        }
        cx.simulate_input(window, text);
        cx.simulate_keystrokes(window, "enter");
    }

    type Saved = Vec<(PathBuf, u32, u32)>;

    /// What the bar steps said.
    struct BarOutcome {
        /// The words the bar showed when the stand-in answered.
        answered: String,
        /// The sentence the bar showed when the turn failed.
        failed: String,
        /// The first list whose first row was marked and told, when there was one.
        told: Option<String>,
    }

    /// What the hand-change and page steps did.
    struct HandOutcome {
        /// Step 1: the value changed by hand and the toast it showed.
        saved: String,
        /// Step 2: taking the value back with Cmd+Z.
        taken_back: String,
        /// Step 3: adding a row through the new-row form.
        added: String,
        /// Step 4: deleting the row from its menu.
        deleted: String,
        /// Step 5: moving a card on the page's board and taking it back.
        moved: String,
        /// Step 6: dragging a card on the page's board and taking it back.
        dragged: String,
        /// Step 7: running the page's action and taking it back.
        action: String,
    }

    /// What the steps on a list with a calendar did.
    #[derive(Default)]
    struct CalendarOutcome {
        /// Clicking Calendar and the items shown.
        opened: Option<String>,
        /// Adding a row from a day's plus and finding it there.
        added: Option<String>,
        /// Deleting the added row from its menu.
        deleted: Option<String>,
        /// Dragging an item to another day and taking it back with Cmd+Z.
        dragged: Option<String>,
        /// Going to the next month and back.
        turned: Option<String>,
        /// Reading a day's true count beside the items it shows.
        counted: Option<String>,
        /// Clicking Week and seeing the week's items.
        week: Option<String>,
        /// Adding a row from a half hour of the week.
        week_added: Option<String>,
        /// Deleting the row added from the week.
        week_deleted: Option<String>,
        /// Dragging a block of the week and taking it back.
        week_moved: Option<String>,
        /// Stretching a block's end in the week and taking it back.
        week_stretched: Option<String>,
        /// Turning to the next week and back.
        week_turned: Option<String>,
        /// Clicking Month and finding the month as it was.
        month_back: Option<String>,
        /// Clicking List and finding the list as it was.
        listed: Option<String>,
    }

    /// What the steps on a list with a timeline did.
    #[derive(Default)]
    struct TimelineOutcome {
        /// Clicking Timeline and the rows shown.
        opened: Option<String>,
        /// Dragging a bar three days later and the notice.
        moved: Option<String>,
        /// Taking the bar's move back with Cmd+Z.
        moved_back: Option<String>,
        /// Stretching a bar's end two days and the notice.
        stretched: Option<String>,
        /// Taking the stretch back with Cmd+Z.
        stretched_back: Option<String>,
        /// Switching the timeline to Months and back to Weeks.
        scaled: Option<String>,
        /// Drawing an arrow from one bar to another and the notice.
        linked: Option<String>,
        /// Taking the drawn arrow back with Cmd+Z.
        linked_back: Option<String>,
        /// Marking an existing arrow, deleting it and the notice.
        unlinked: Option<String>,
        /// Taking the deleted arrow back with Cmd+Z.
        unlinked_back: Option<String>,
        /// Clicking List and finding the list as it was.
        listed: Option<String>,
    }

    /// What the steps on a list with a board did.
    #[derive(Default)]
    struct BoardOutcome {
        /// Clicking Board and the cards shown.
        opened: Option<String>,
        /// A column's true count beside how many of its cards are shown.
        counted: Option<String>,
        /// Moving a card through its menu.
        moved: Option<String>,
        /// Taking the card's move back with Cmd+Z.
        taken_back: Option<String>,
        /// Dragging a card to the other column and taking it back with Cmd+Z.
        dragged: Option<String>,
        /// Clicking List and finding the list as it was.
        listed: Option<String>,
        /// Closing on Board and opening the window again on Board.
        reopened: Option<String>,
    }

    type LiveOutcome = (
        Saved,
        Option<String>,
        Vec<String>,
        Option<String>,
        Option<String>,
        Vec<String>,
        Vec<String>,
        BarOutcome,
        String,
        String,
        String,
        String,
        HandOutcome,
        BoardOutcome,
        CalendarOutcome,
        TimelineOutcome,
        Option<String>,
        Vec<String>,
    );

    fn live_size() -> Size<Pixels> {
        size(px(LIVE_WINDOW.0), px(LIVE_WINDOW.1))
    }

    fn live_session(
        cx: &mut VisualTestAppContext,
        store: &Entity<Store>,
        output_dir: &Path,
    ) -> Result<LiveOutcome> {
        let mut blank_window = None;
        let window = cx.open_offscreen_window(live_size(), |window, cx| {
            let view = cx.new(|cx| BlankWindow::with_store(store.clone(), window, cx));
            blank_window = Some(view.clone());
            view.focus_handle(cx).focus(window, cx);
            cx.new(|_| SceneView(view.into()))
        })?;
        let view: Entity<BlankWindow> = blank_window.expect("the window view is built");

        let mut saved = Vec::new();

        let image = cx.capture_screenshot(window.into())?;
        let path = output_dir.join("live-opening-light.png");
        image.save(&path)?;
        saved.push((path, image.width(), image.height()));

        wait_until(cx, "opening the workspace", |cx| {
            !matches!(store.read(cx).phase(), Phase::Opening)
        })?;
        let phase = cx.read(|cx| store.read(cx).phase().clone());
        if let Phase::Failed(reason) = phase {
            anyhow::bail!("{reason}");
        }

        settle(cx);

        let image = cx.capture_screenshot(window.into())?;
        let path = output_dir.join("live-today-light.png");
        image.save(&path)?;
        saved.push((path, image.width(), image.height()));

        // What each view says beside its title.
        let mut asides = Vec::new();
        if let Some(day) = cx.read(|cx| view.read(cx).aside()) {
            asides.push(format!("Today \"{day}\""));
        }

        let first_with_proof = cx.read(|cx| {
            store
                .read(cx)
                .today()
                .iter()
                .find(|item| item.proof.is_some())
                .map(|item| item.id)
        });
        if let Some(id) = first_with_proof {
            let today = cx.read(|cx| view.read(cx).today().clone());
            cx.update(|cx| {
                today.update(cx, |today, cx| today.toggle(id, cx));
            });
            settle(cx);
            let image = cx.capture_screenshot(window.into())?;
            let path = output_dir.join("live-today-open-light.png");
            image.save(&path)?;
            saved.push((path, image.width(), image.height()));

            cx.update(|cx| {
                today.update(cx, |today, cx| today.toggle(id, cx));
            });
            settle(cx);
        }

        let lists = cx.read(|cx| store.read(cx).lists().to_vec());
        for (index, list) in lists.iter().enumerate() {
            let id = list.id.clone();
            cx.update(|cx| {
                view.update(cx, |view, cx| view.go_to(Place::List(id.clone()), cx));
            });
            wait_until(cx, "reading the list", |cx| {
                !view.read(cx).is_reading_list()
            })?;
            settle(cx);
            if let Some(aside) = cx.read(|cx| view.read(cx).aside()) {
                asides.push(format!("{} \"{aside}\"", list.name));
            }
            let image = cx.capture_screenshot(window.into())?;
            let path = output_dir.join(format!("live-list-{}-light.png", index + 1));
            image.save(&path)?;
            saved.push((path, image.width(), image.height()));
        }
        let mut process = None;
        if let Some(list) = lists.iter().find(|list| list.scopes.len() > 1) {
            let id = list.id.clone();
            let scope = list.scopes[0].clone();
            cx.update(|cx| {
                view.update(cx, |view, cx| view.go_to(Place::List(id.clone()), cx));
            });
            wait_until(cx, "reading the list", |cx| {
                !view.read(cx).is_reading_list()
            })?;
            let name = scope.name.clone();
            cx.update(|cx| {
                view.update(cx, |view, cx| view.choose_scope(Some(name), cx));
            });
            wait_until(cx, "reading the process", |cx| {
                !view.read(cx).is_reading_list()
            })?;
            let shown = cx.read(|cx| view.read(cx).list().read(cx).row_count());
            if shown != usize::try_from(scope.count).ok() {
                anyhow::bail!(
                    "choosing \"{}\" showed {shown:?} rows, not {}",
                    scope.name,
                    scope.count
                );
            }
            settle(cx);
            if let Some(aside) = cx.read(|cx| view.read(cx).aside()) {
                asides.push(format!("{} \"{aside}\"", scope.name));
            }
            let image = cx.capture_screenshot(window.into())?;
            let path = output_dir.join("live-list-scope-light.png");
            image.save(&path)?;
            saved.push((path, image.width(), image.height()));
            cx.update(|cx| {
                view.update(cx, |view, cx| view.choose_scope(None, cx));
            });
            wait_until(cx, "reading the list", |cx| {
                !view.read(cx).is_reading_list()
            })?;
            process = Some(format!("{}, {} rows", scope.name, scope.count));
        }
        // The arrow keys and Enter open a row's sheet, and Esc comes back.
        let mut keys = None;
        if let Some(list) = lists.first() {
            let id = list.id.clone();
            cx.update(|cx| {
                view.update(cx, |view, cx| view.go_to(Place::List(id.clone()), cx));
            });
            wait_until(cx, "reading the list", |cx| {
                !view.read(cx).is_reading_list()
            })?;
            cx.simulate_keystrokes(window.into(), "down down");
            settle(cx);
            let image = cx.capture_screenshot(window.into())?;
            let path = output_dir.join("live-list-cursor-light.png");
            image.save(&path)?;
            saved.push((path, image.width(), image.height()));
            cx.simulate_keystrokes(window.into(), "enter");
            settle(cx);
            if cx.read(|cx| view.read(cx).sheet().is_some()) {
                wait_until(cx, "reading the row's sheet", |cx| {
                    !view.read(cx).is_reading_sheet()
                })?;
                let title = cx.read(|cx| {
                    view.read(cx)
                        .sheet()
                        .and_then(|sheet| sheet.read(cx).shown().map(|sheet| sheet.title.clone()))
                });
                cx.simulate_keystrokes(window.into(), "escape");
                settle(cx);
                if cx.read(|cx| view.read(cx).sheet().is_some()) {
                    anyhow::bail!("Esc did not close the sheet the keys opened");
                }
                keys = Some(format!(
                    "the arrow keys and Enter opened {}",
                    title.unwrap_or_else(|| "a sheet that could not be read".to_string())
                ));
            } else {
                keys = Some("the row under the keyboard opens nothing".to_string());
            }
        }
        cx.update(|cx| {
            view.update(cx, |view, cx| view.go_to(Place::Today, cx));
        });
        settle(cx);

        let mut decided = None;
        let waiting = cx.read(|cx| {
            store
                .read(cx)
                .today()
                .iter()
                .find(|item| item.state == ItemState::Waiting)
                .map(|item| (item.id, item.name.clone()))
        });
        if let Some((id, name)) = waiting {
            let today = cx.read(|cx| view.read(cx).today().clone());
            cx.update(|cx| {
                today.update(cx, |today, cx| today.approve(id, cx));
            });
            wait_until(cx, "approving the row", |cx| !store.read(cx).is_busy())?;
            let approved = cx.read(|cx| {
                store
                    .read(cx)
                    .today()
                    .iter()
                    .find(|item| item.id == id)
                    .is_some_and(|item| item.state == ItemState::Approved)
            });
            if !approved {
                anyhow::bail!("approving \"{name}\" did not go through");
            }
            settle(cx);
            let image = cx.capture_screenshot(window.into())?;
            let path = output_dir.join("live-approved-light.png");
            image.save(&path)?;
            saved.push((path, image.width(), image.height()));

            cx.update(|cx| {
                today.update(cx, |today, cx| today.undo(id, cx));
            });
            wait_until(cx, "undoing the row", |cx| !store.read(cx).is_busy())?;
            let asks = cx.read(|cx| {
                store
                    .read(cx)
                    .today()
                    .iter()
                    .find(|item| item.id == id)
                    .is_some_and(|item| item.asks())
            });
            if !asks {
                anyhow::bail!("undoing \"{name}\" did not go through");
            }
            settle(cx);
            let image = cx.capture_screenshot(window.into())?;
            let path = output_dir.join("live-undone-light.png");
            image.save(&path)?;
            saved.push((path, image.width(), image.height()));
            decided = Some(name);
        }

        let mut sheets = Vec::new();
        let first_about = cx.read(|cx| {
            store
                .read(cx)
                .today()
                .iter()
                .find_map(|item| item.about.as_ref().map(|_| (item.id, item.name.clone())))
        });
        if let Some((id, name)) = first_about {
            let today = cx.read(|cx| view.read(cx).today().clone());
            cx.update(|cx| {
                today.update(cx, |today, cx| today.open_sheet(id, cx));
            });
            wait_until(cx, "reading the sheet", |cx| {
                let window = view.read(cx);
                window.sheet().is_some() && !window.is_reading_sheet()
            })?;
            let shown = cx.read(|cx| {
                view.read(cx)
                    .sheet()
                    .and_then(|sheet| sheet.read(cx).shown().cloned())
            });
            let Some(shown) = shown else {
                anyhow::bail!("the sheet of \"{name}\" could not be shown");
            };
            settle(cx);
            let image = cx.capture_screenshot(window.into())?;
            let path = output_dir.join("live-sheet-light.png");
            image.save(&path)?;
            saved.push((path, image.width(), image.height()));
            sheets.push(shown.title.clone());

            let linked = shown
                .groups
                .iter()
                .flat_map(|group| group.rows.iter())
                .find_map(|row| row.opens.clone().map(|opens| (row.name.clone(), opens)))
                .or_else(|| {
                    shown.fields.iter().find_map(|field| {
                        field
                            .opens
                            .clone()
                            .map(|opens| (field.value.clone(), opens))
                    })
                });
            if let Some((linked_name, at)) = linked {
                cx.update(|cx| {
                    view.update(cx, |view, cx| view.open_sheet(at, cx));
                });
                wait_until(cx, "reading the sheet", |cx| {
                    let window = view.read(cx);
                    window.sheet().is_some() && !window.is_reading_sheet()
                })?;
                let shown = cx.read(|cx| {
                    view.read(cx)
                        .sheet()
                        .and_then(|sheet| sheet.read(cx).shown().cloned())
                });
                let Some(shown) = shown else {
                    anyhow::bail!("the sheet of \"{linked_name}\" could not be shown");
                };
                settle(cx);
                let image = cx.capture_screenshot(window.into())?;
                let path = output_dir.join("live-sheet-linked-light.png");
                image.save(&path)?;
                saved.push((path, image.width(), image.height()));
                sheets.push(shown.title.clone());
                cx.update(|cx| {
                    view.update(cx, |view, cx| view.back(cx));
                });
                settle(cx);
            }
            cx.update(|cx| {
                view.update(cx, |view, cx| view.back(cx));
            });
            settle(cx);
            if cx.read(|cx| view.read(cx).sheet().is_some()) {
                anyhow::bail!("going back did not close the sheet");
            }
        }

        if let Some(list) = lists.first() {
            let id = list.id.clone();
            cx.update(|cx| {
                view.update(cx, |view, cx| view.go_to(Place::List(id.clone()), cx));
            });
            wait_until(cx, "reading the list", |cx| {
                !view.read(cx).is_reading_list()
            })?;
            let list_view = cx.read(|cx| view.read(cx).list().clone());
            cx.update(|cx| {
                list_view.update(cx, |list, cx| list.open_row(0, cx));
            });
            if cx.read(|cx| view.read(cx).sheet().is_some()) {
                wait_until(cx, "reading the sheet", |cx| {
                    let window = view.read(cx);
                    window.sheet().is_some() && !window.is_reading_sheet()
                })?;
                let shown = cx.read(|cx| {
                    view.read(cx)
                        .sheet()
                        .and_then(|sheet| sheet.read(cx).shown().cloned())
                });
                let Some(shown) = shown else {
                    anyhow::bail!("the sheet of the first row could not be shown");
                };
                settle(cx);
                let image = cx.capture_screenshot(window.into())?;
                let path = output_dir.join("live-sheet-list-light.png");
                image.save(&path)?;
                saved.push((path, image.width(), image.height()));
                sheets.push(shown.title.clone());
                cx.update(|cx| {
                    view.update(cx, |view, cx| view.back(cx));
                });
                settle(cx);
            }
        }
        cx.update(|cx| {
            view.update(cx, |view, cx| view.go_to(Place::Today, cx));
        });
        settle(cx);

        // The walk leaves Today open, the bar resting and its field empty.
        // Step 1: a request that waits, stopped with Escape.
        type_in_bar(cx, window.into(), "stand-in: wait", false);
        wait_for_bar(
            cx,
            "step 1 (stop): the turn to be running and the bar to show the work going",
            |cx| {
                let bar = view.read(cx).bar().read(cx);
                // The wait turn sends the activity `think`, whose words are `Thinking`.
                let thinking = store
                    .read(cx)
                    .turns()
                    .last()
                    .is_some_and(|turn| turn.activity.as_deref() == Some("think"));
                bar.is_working() && thinking && bar.working_status() == Some("Thinking")
            },
        )?;
        settle(cx);
        let image = cx.capture_screenshot(window.into())?;
        let path = output_dir.join("live-bar-working-light.png");
        image.save(&path)?;
        saved.push((path, image.width(), image.height()));
        cx.simulate_keystrokes(window.into(), "escape");
        wait_for_bar(cx, "step 1 (stop): the turn to stop with Escape", |cx| {
            let bar = view.read(cx).bar().read(cx);
            !bar.is_working() && !bar.is_done()
        })?;
        settle(cx);
        let image = cx.capture_screenshot(window.into())?;
        let path = output_dir.join("live-bar-stopped-light.png");
        image.save(&path)?;
        saved.push((path, image.width(), image.height()));

        // Step 2: a question the stand-in answers.
        type_in_bar(cx, window.into(), "What is waiting today?", true);
        wait_for_bar(
            cx,
            "step 2 (answer): the turn to complete and the bar to show the stand-in's words",
            |cx| view.read(cx).bar().read(cx).is_done(),
        )?;
        let answered = cx
            .read(|cx| {
                view.read(cx)
                    .bar()
                    .read(cx)
                    .summary()
                    .map(str::to_string)
            })
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "step 2 (answer): expected the bar to show the stand-in's words, but it showed nothing"
                )
            })?;
        if !answered.starts_with(
            "The stand-in heard 22 characters. Things in view: 2. Turn 2 of stand-in-1.",
        ) {
            anyhow::bail!(
                "step 2 (answer): expected the bar to show the stand-in's words, but it showed \"{answered}\""
            );
        }
        settle(cx);
        let image = cx.capture_screenshot(window.into())?;
        let path = output_dir.join("live-bar-done-light.png");
        image.save(&path)?;
        saved.push((path, image.width(), image.height()));
        cx.simulate_keystrokes(window.into(), "escape");
        wait_for_bar(
            cx,
            "step 2 (answer): Escape to put the bar's answer away",
            |cx| !view.read(cx).bar().read(cx).is_done(),
        )?;

        // Step 3: a request the stand-in fails.
        type_in_bar(cx, window.into(), "stand-in: fail", false);
        wait_for_bar(
            cx,
            "step 3 (failure): the turn to fail and the bar to say so",
            |cx| view.read(cx).bar().read(cx).is_done(),
        )?;
        let failed = cx
            .read(|cx| {
                view.read(cx)
                    .bar()
                    .read(cx)
                    .summary()
                    .map(str::to_string)
            })
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "step 3 (failure): expected the bar to say why the work failed, but it showed nothing"
                )
            })?;
        if failed != "The stand-in was told to fail." {
            anyhow::bail!(
                "step 3 (failure): expected the bar to say \"The stand-in was told to fail.\", but it showed \"{failed}\""
            );
        }
        settle(cx);
        let image = cx.capture_screenshot(window.into())?;
        let path = output_dir.join("live-bar-failed-light.png");
        image.save(&path)?;
        saved.push((path, image.width(), image.height()));
        cx.simulate_keystrokes(window.into(), "escape");
        wait_for_bar(
            cx,
            "step 3 (failure): Escape to put the failure away",
            |cx| !view.read(cx).bar().read(cx).is_done(),
        )?;

        // Step 4: the first row of the first list, marked with the keyboard, is told to
        // the stand-in.
        let mut told = None;
        if let Some(list) = lists.first() {
            let id = list.id.clone();
            cx.update(|cx| {
                view.update(cx, |view, cx| view.go_to(Place::List(id.clone()), cx));
            });
            wait_for_bar(cx, "step 4 (marked row): reading the first list", |cx| {
                !view.read(cx).is_reading_list()
            })?;
            let list_view = cx.read(|cx| view.read(cx).list().clone());
            if cx.read(|cx| list_view.read(cx).row_count()).unwrap_or(0) > 0 {
                cx.simulate_keystrokes(window.into(), "down");
                settle(cx);
                type_in_bar(cx, window.into(), "stand-in: told", true);
                wait_for_bar(
                    cx,
                    "step 4 (marked row): the turn to complete and the bar to say what the stand-in was told",
                    |cx| view.read(cx).bar().read(cx).is_done(),
                )?;
                let words = cx
                    .read(|cx| {
                        view.read(cx)
                            .bar()
                            .read(cx)
                            .summary()
                            .map(str::to_string)
                    })
                    .ok_or_else(|| {
                        anyhow::anyhow!(
                            "step 4 (marked row): expected the bar to show what the stand-in was told, but it showed nothing"
                        )
                    })?;
                if !words.contains("They had marked this row of the list") {
                    anyhow::bail!(
                        "step 4 (marked row): expected the turn's last words to contain \"They had marked this row of the list\", but the bar showed \"{words}\""
                    );
                }
                settle(cx);
                let image = cx.capture_screenshot(window.into())?;
                let path = output_dir.join("live-bar-told-light.png");
                image.save(&path)?;
                saved.push((path, image.width(), image.height()));
                cx.simulate_keystrokes(window.into(), "escape");
                wait_for_bar(
                    cx,
                    "step 4 (marked row): Escape to put the answer away",
                    |cx| !view.read(cx).bar().read(cx).is_done(),
                )?;
                told = Some(list.name.clone());
            }
        }
        cx.update(|cx| {
            view.update(cx, |view, cx| view.go_to(Place::Today, cx));
        });
        settle(cx);

        let ai = cx.read(|cx| store.read(cx).ai().cloned()).ok_or_else(|| {
            anyhow::anyhow!(
                "the store holds nothing about how the AI stands after the workspace opened"
            )
        })?;
        let ai = standing_line(&ai);

        cx.update(|cx| {
            store.update(cx, |store, cx| store.look_again(cx));
        });
        if !cx.read(|cx| store.read(cx).is_looking()) {
            anyhow::bail!(
                "the store did not say a look at how the AI stands was under way right after asking"
            );
        }
        wait_until(cx, "the look at how the AI stands", |cx| {
            !store.read(cx).is_looking()
        })?;
        if cx.read(|cx| store.read(cx).is_looking()) {
            anyhow::bail!(
                "the store still said a look at how the AI stands was under way after it ended"
            );
        }
        let looked = cx.read(|cx| store.read(cx).ai().cloned()).ok_or_else(|| {
            anyhow::anyhow!("the store holds nothing about how the AI stands after looking again")
        })?;
        let looked = standing_line(&looked);

        cx.simulate_keystrokes(window.into(), "cmd-,");
        wait_until(cx, "opening Settings with Cmd+comma", |cx| {
            view.read(cx).settings().is_some_and(|settings| {
                let values = settings.read(cx).values();
                values.connected && values.ai.is_some() && !values.checking
            })
        })?;
        settle(cx);
        let image = cx.capture_screenshot(window.into())?;
        let path = output_dir.join("live-settings-light.png");
        image.save(&path)?;
        saved.push((path, image.width(), image.height()));
        let settings_ai = cx
            .read(|cx| {
                view.read(cx)
                    .settings()
                    .and_then(|settings| settings.read(cx).values().ai.clone())
            })
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "Settings did not show how the AI stands after opening with the key"
                )
            })?;
        let settings_line = ai_line(
            &settings_ai.name,
            settings_ai.state,
            settings_ai.version.as_deref(),
        );
        cx.simulate_keystrokes(window.into(), "escape");
        wait_until(cx, "closing Settings with Escape", |cx| {
            view.read(cx).settings().is_none()
        })?;
        settle(cx);
        let settings_closed = "closed with Escape".to_string();

        // Steps 1 to 6: hand changes and a page, with keys and typed input only.
        // Step 1: find the editable list, open the sheet of its first row and change one
        // text value by hand.
        let mut editable = None;
        for list in &lists {
            let id = list.id.clone();
            cx.update(|cx| {
                view.update(cx, |view, cx| view.go_to(Place::List(id.clone()), cx));
            });
            wait_until(cx, "reading a list to find the editable one", |cx| {
                !view.read(cx).is_reading_list()
            })?;
            settle(cx);
            let list_view = cx.read(|cx| view.read(cx).list().clone());
            list_view.update(cx, |list, cx| list.open_row(0, cx));
            settle(cx);
            if cx.read(|cx| view.read(cx).sheet().is_some()) {
                wait_until(cx, "reading a row's sheet for a hand change", |cx| {
                    let window = view.read(cx);
                    window.sheet().is_some() && !window.is_reading_sheet()
                })?;
                let found = cx.read(|cx| {
                    view.read(cx).sheet().and_then(|sheet| {
                        let sheet = sheet.read(cx);
                        let shown = sheet.shown()?;
                        shown.row.as_ref()?;
                        shown.fields.iter().position(|field| {
                            field
                                .edit
                                .as_ref()
                                .is_some_and(|spec| spec.kind == FieldKind::Text)
                        })
                    })
                });
                if let Some(field_index) = found {
                    editable = Some((id.clone(), list.name.clone(), field_index));
                    break;
                }
                cx.update(|cx| {
                    view.update(cx, |view, cx| view.back(cx));
                });
                settle(cx);
            }
        }
        let Some((_list_id, list_name, field_index)) = editable else {
            anyhow::bail!("no list in the sample workspace has a row whose sheet can be edited");
        };
        let shown_fields = cx
            .read(|cx| {
                view.read(cx).sheet().and_then(|sheet| {
                    let sheet = sheet.read(cx);
                    sheet.shown().map(|shown| shown.fields.clone())
                })
            })
            .ok_or_else(|| anyhow::anyhow!("the editable row's sheet was not shown"))?;
        let old_value = shown_fields
            .get(field_index)
            .map(|field| field.value.clone())
            .ok_or_else(|| anyhow::anyhow!("the editable field was not on the sheet"))?;
        let new_value = format!("{old_value} (edited by hand)");
        let sheet = cx
            .read(|cx| view.read(cx).sheet().cloned())
            .ok_or_else(|| anyhow::anyhow!("the editable row's sheet was not shown"))?;
        cx.update_window(window.into(), |_, window, cx| {
            sheet.update(cx, |sheet, cx| {
                sheet.preview_focus_field(field_index, window, cx);
            });
        })?;
        settle(cx);
        cx.simulate_keystrokes(window.into(), "enter");
        wait_for_window(
            cx,
            window.into(),
            "the sheet's text field to take the keyboard",
            |window, cx| {
                view.read(cx)
                    .sheet()
                    .is_some_and(|sheet| sheet.read(cx).has_text_keyboard(window, cx))
            },
        )?;
        cx.simulate_input(window.into(), &new_value);
        cx.simulate_keystrokes(window.into(), "enter");
        wait_until(cx, "the hand change to be saved", |cx| {
            let told = view.read(cx).last_toast().is_some_and(|toast| {
                toast.words == "Saved."
                    && toast.tone == blank_ui::ToastTone::Good
                    && toast.action.as_deref() == Some(blank::attention::UNDO)
                    && toast.undo.is_some()
            });
            let shown = view.read(cx).sheet().and_then(|sheet| {
                let sheet = sheet.read(cx);
                sheet.shown().and_then(|shown| {
                    shown
                        .fields
                        .get(field_index)
                        .map(|field| field.value.clone())
                })
            });
            told && shown.as_deref() == Some(new_value.as_str())
        })?;
        settle(cx);
        save_live_picture(
            cx,
            window.into(),
            output_dir,
            "live-hand-change-saved-light.png",
            &mut saved,
        )?;
        let hand_saved = format!(
            "changed \"{list_name}\" from \"{old_value}\" to \"{new_value}\": \"Saved.\" with Undo"
        );

        // Step 2: take the change back with Cmd+Z, then close the sheet with Escape.
        cx.simulate_keystrokes(window.into(), "cmd-z");
        wait_until(cx, "taking the hand change back with Cmd+Z", |cx| {
            let told = view.read(cx).last_toast().is_some_and(|toast| {
                toast.words == "Taken back."
                    && toast.tone == blank_ui::ToastTone::Good
                    && toast.action.is_none()
            });
            let shown = view.read(cx).sheet().and_then(|sheet| {
                let sheet = sheet.read(cx);
                sheet.shown().and_then(|shown| {
                    shown
                        .fields
                        .get(field_index)
                        .map(|field| field.value.clone())
                })
            });
            told && shown.as_deref() == Some(old_value.as_str())
        })?;
        settle(cx);
        save_live_picture(
            cx,
            window.into(),
            output_dir,
            "live-hand-change-taken-back-light.png",
            &mut saved,
        )?;
        let hand_taken_back =
            format!("took it back with Cmd+Z: \"Taken back.\", \"{old_value}\" is back");
        cx.simulate_keystrokes(window.into(), "escape");
        wait_until(cx, "closing the sheet with Escape", |cx| {
            view.read(cx).sheet().is_none()
        })?;
        settle(cx);

        // Step 3: add a row through the new-row form.
        let list_view = cx.read(|cx| view.read(cx).list().clone());
        let before_rows = cx.read(|cx| list_view.read(cx).row_count()).unwrap_or(0);
        cx.update_window(window.into(), |_, window, cx| {
            list_view.update(cx, |list, cx| list.open_new_row(window, cx));
        })?;
        cx.run_until_parked();
        settle(cx);
        let form = cx
            .read(|cx| list_view.read(cx).form().cloned())
            .ok_or_else(|| anyhow::anyhow!("the new-row form did not open"))?;
        let added_title = "A job added by hand";
        cx.simulate_input(window.into(), added_title);
        cx.simulate_keystrokes(window.into(), "tab");
        settle(cx);
        cx.simulate_keystrokes(window.into(), "enter");
        settle(cx);
        // Type a letter in the link's search line, give the choices a moment to arrive,
        // then pick the first one starting with it.
        cx.simulate_input(window.into(), "a");
        std::thread::sleep(Duration::from_millis(400));
        settle(cx);
        cx.simulate_keystrokes(window.into(), "enter");
        settle(cx);
        cx.update_window(window.into(), |_, window, cx| {
            form.update(cx, |form, cx| form.focus_add_for_scene(window, cx));
        })?;
        settle(cx);
        cx.simulate_keystrokes(window.into(), "enter");
        wait_until(cx, "the new row to be added", |cx| {
            let told = view.read(cx).last_toast().is_some_and(|toast| {
                toast.words == "Added."
                    && toast.tone == blank_ui::ToastTone::Good
                    && toast.action.as_deref() == Some(blank::attention::UNDO)
            });
            let rows = list_view.read(cx).row_count().unwrap_or(0);
            told && rows == before_rows + 1
        })?;
        settle(cx);
        save_live_picture(
            cx,
            window.into(),
            output_dir,
            "live-hand-change-added-light.png",
            &mut saved,
        )?;
        let hand_added = format!(
            "added a row through the new-row form: \"Added.\" with Undo, {} rows",
            before_rows + 1
        );

        // Step 4: delete the added row from its menu.
        let last_row = cx
            .read(|cx| list_view.read(cx).row_count())
            .and_then(|rows| rows.checked_sub(1))
            .ok_or_else(|| anyhow::anyhow!("the list was empty after adding a row"))?;
        cx.update(|cx| {
            list_view.update(cx, |list, cx| list.move_cursor_to_end(true, cx));
        });
        settle(cx);
        cx.update(|cx| {
            list_view.update(cx, |list, cx| list.open_row_menu_for_scene(last_row, cx));
        });
        settle(cx);
        cx.simulate_keystrokes(window.into(), "enter");
        wait_until(cx, "the added row to be deleted from its menu", |cx| {
            let told = view.read(cx).last_toast().is_some_and(|toast| {
                toast.words == "Deleted."
                    && toast.tone == blank_ui::ToastTone::Good
                    && toast.action.as_deref() == Some(blank::attention::UNDO)
            });
            let rows = list_view.read(cx).row_count().unwrap_or(0);
            told && rows == before_rows
        })?;
        settle(cx);
        save_live_picture(
            cx,
            window.into(),
            output_dir,
            "live-hand-change-deleted-light.png",
            &mut saved,
        )?;
        let hand_deleted = format!(
            "deleted the row from its menu: \"Deleted.\" with Undo, {before_rows} rows again"
        );

        // Step 5: open the page, check its blocks, move a card and take it back.
        let page_id = cx
            .read(|cx| {
                store
                    .read(cx)
                    .page_summaries()
                    .first()
                    .map(|page| page.id.clone())
            })
            .ok_or_else(|| anyhow::anyhow!("the sample workspace has no page"))?;
        cx.update(|cx| {
            view.update(cx, |view, cx| view.go_to(Place::Page(page_id.clone()), cx));
        });
        wait_until(cx, "reading the page", |cx| {
            view.read(cx).page().read(cx).shown_page().is_some()
        })?;
        settle(cx);
        let page = cx
            .read(|cx| view.read(cx).page().read(cx).shown_page().cloned())
            .ok_or_else(|| anyhow::anyhow!("the page was not shown"))?;
        let blocks: Vec<&blank_core::Block> = page.rows.iter().flatten().collect();
        let has_number = blocks
            .iter()
            .any(|block| matches!(block, blank_core::Block::Number { .. }));
        let has_chart = blocks
            .iter()
            .any(|block| matches!(block, blank_core::Block::Chart { .. }));
        let has_rows = blocks
            .iter()
            .any(|block| matches!(block, blank_core::Block::Rows { .. }));
        let board = blocks.iter().find_map(|block| match block {
            blank_core::Block::Board {
                columns,
                move_to: Some(move_to),
                ..
            } => Some((columns.clone(), move_to.clone())),
            _ => None,
        });
        let has_calendar = blocks
            .iter()
            .any(|block| matches!(block, blank_core::Block::Calendar { .. }));
        let has_action = blocks
            .iter()
            .any(|block| matches!(block, blank_core::Block::Action { ask, .. } if ask.is_empty()));
        if !(has_number && has_chart && has_rows && board.is_some() && has_calendar && has_action) {
            anyhow::bail!(
                "the sample page does not show a number tile, a chart, a short list, a board with move, a calendar and an action"
            );
        }
        save_live_picture(
            cx,
            window.into(),
            output_dir,
            "live-page-light.png",
            &mut saved,
        )?;
        cx.update_window(window.into(), |_, window, cx| {
            Theme::set_mode(cx, ThemeMode::Dark);
            window.refresh();
        })?;
        settle(cx);
        save_live_picture(
            cx,
            window.into(),
            output_dir,
            "live-page-dark.png",
            &mut saved,
        )?;
        cx.update_window(window.into(), |_, window, cx| {
            Theme::set_mode(cx, ThemeMode::Light);
            window.refresh();
        })?;
        settle(cx);
        let (columns, _move_to) = board.expect("the board block was found");
        let old_column = columns
            .iter()
            .position(|column| !column.cards.is_empty())
            .ok_or_else(|| anyhow::anyhow!("the page board has no card to move"))?;
        let old_name = columns[old_column].name.clone();
        let card = columns[old_column].cards[0].clone();
        let card_row = card
            .row
            .clone()
            .ok_or_else(|| anyhow::anyhow!("the first card on the page board has no row key"))?;
        let (target_column, target_name) = columns
            .iter()
            .enumerate()
            .find_map(|(index, column)| {
                (index != old_column && !column.value.is_empty())
                    .then(|| (index, column.name.clone()))
            })
            .ok_or_else(|| anyhow::anyhow!("the page board has no other column to move to"))?;
        let card_in_column = |cx: &App, column: &str| -> bool {
            let Some(page) = view.read(cx).page().read(cx).shown_page() else {
                return false;
            };
            page.rows.iter().flatten().any(|block| {
                matches!(
                    block,
                    blank_core::Block::Board { columns, .. }
                        if columns.iter().any(|candidate| {
                            candidate.name == column
                                && candidate
                                    .cards
                                    .iter()
                                    .any(|shown| shown.row.as_ref() == Some(&card_row))
                        })
                )
            })
        };
        let board_view = cx
            .read(|cx| view.read(cx).page().read(cx).first_board_for_scene())
            .ok_or_else(|| anyhow::anyhow!("the page has no board to move a card on"))?;
        cx.update_window(window.into(), |_, window, cx| {
            let handle = board_view.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        })?;
        settle(cx);
        cx.simulate_keystrokes(window.into(), "down space");
        settle(cx);
        cx.simulate_keystrokes(window.into(), "enter");
        let moved_words = format!("Moved to {target_name}.");
        wait_until(cx, "the card move to be done", |cx| {
            let told = view.read(cx).last_toast().is_some_and(|toast| {
                toast.words == moved_words
                    && toast.tone == blank_ui::ToastTone::Good
                    && toast.action.as_deref() == Some(blank::attention::UNDO)
            });
            told && card_in_column(cx, &target_name) && !card_in_column(cx, &old_name)
        })?;
        settle(cx);
        save_live_picture(
            cx,
            window.into(),
            output_dir,
            "live-page-moved-light.png",
            &mut saved,
        )?;
        cx.simulate_keystrokes(window.into(), "cmd-z");
        wait_until(cx, "taking the card move back with Cmd+Z", |cx| {
            let told = view.read(cx).last_toast().is_some_and(|toast| {
                toast.words == "Taken back."
                    && toast.tone == blank_ui::ToastTone::Good
                    && toast.action.is_none()
            });
            told && card_in_column(cx, &old_name) && !card_in_column(cx, &target_name)
        })?;
        settle(cx);
        save_live_picture(
            cx,
            window.into(),
            output_dir,
            "live-page-taken-back-light.png",
            &mut saved,
        )?;
        let hand_moved = format!(
            "moved \"{}\" to {target_name} and took it back with Cmd+Z",
            card.name
        );

        // Step 6: drag a card on the page's board and take it back.
        let (press, release) = cx
            .read(|cx| {
                board_view
                    .read(cx)
                    .drag_points_for_scene(old_column, target_column)
            })
            .ok_or_else(|| anyhow::anyhow!("the page board did not place its columns"))?;
        cx.simulate_mouse_down(
            window.into(),
            press,
            MouseButton::Left,
            Modifiers::default(),
        );
        cx.simulate_mouse_move(
            window.into(),
            point(press.x + px(20.0), press.y),
            Some(MouseButton::Left),
            Modifiers::default(),
        );
        cx.simulate_mouse_move(
            window.into(),
            release,
            Some(MouseButton::Left),
            Modifiers::default(),
        );
        cx.simulate_mouse_up(
            window.into(),
            release,
            MouseButton::Left,
            Modifiers::default(),
        );
        let dragged_words = format!("Moved to {target_name}.");
        wait_until(cx, "the dragged card to move", |cx| {
            let told = view.read(cx).last_toast().is_some_and(|toast| {
                toast.words == dragged_words
                    && toast.tone == blank_ui::ToastTone::Good
                    && toast.action.as_deref() == Some(blank::attention::UNDO)
            });
            told && card_in_column(cx, &target_name) && !card_in_column(cx, &old_name)
        })?;
        settle(cx);
        save_live_picture(
            cx,
            window.into(),
            output_dir,
            "live-page-dragged-light.png",
            &mut saved,
        )?;
        cx.simulate_keystrokes(window.into(), "cmd-z");
        wait_until(cx, "taking the dragged card back with Cmd+Z", |cx| {
            let told = view.read(cx).last_toast().is_some_and(|toast| {
                toast.words == "Taken back."
                    && toast.tone == blank_ui::ToastTone::Good
                    && toast.action.is_none()
            });
            told && card_in_column(cx, &old_name) && !card_in_column(cx, &target_name)
        })?;
        settle(cx);
        save_live_picture(
            cx,
            window.into(),
            output_dir,
            "live-page-drag-taken-back-light.png",
            &mut saved,
        )?;
        let hand_dragged = format!(
            "dragged \"{}\" to {target_name} and took it back with Cmd+Z",
            card.name
        );

        // Step 7: run the page's action and take it back.
        let action_index = page
            .rows
            .iter()
            .flatten()
            .position(
                |block| matches!(block, blank_core::Block::Action { ask, .. } if ask.is_empty()),
            )
            .ok_or_else(|| anyhow::anyhow!("the page has no action to run"))?;
        let started = cx.update(|cx| {
            view.update(cx, |view, cx| {
                let page_view = view.page().clone();
                page_view.update(cx, |page, cx| page.run_action_for_scene(action_index, cx))
            })
        });
        if !started {
            anyhow::bail!("the page's action could not be started");
        }
        wait_until(cx, "the page action to be done", |cx| {
            view.read(cx).last_toast().is_some_and(|toast| {
                toast.tone == blank_ui::ToastTone::Good
                    && toast.action.as_deref() == Some(blank::attention::UNDO)
                    && toast.undo.is_some()
                    && !toast.words.trim().is_empty()
                    && toast.words != "Done."
                    && toast.words.ends_with('.')
            })
        })?;
        settle(cx);
        let said = cx
            .read(|cx| view.read(cx).last_toast().map(|toast| toast.words.clone()))
            .ok_or_else(|| anyhow::anyhow!("the page action did not show a toast"))?;
        save_live_picture(
            cx,
            window.into(),
            output_dir,
            "live-page-action-light.png",
            &mut saved,
        )?;
        cx.simulate_keystrokes(window.into(), "cmd-z");
        wait_until(cx, "taking the page action back with Cmd+Z", |cx| {
            let told = view.read(cx).last_toast().is_some_and(|toast| {
                toast.words == "Taken back."
                    && toast.tone == blank_ui::ToastTone::Good
                    && toast.action.is_none()
            });
            let restored = view.read(cx).page().read(cx).shown_page() == Some(&page);
            told && restored
        })?;
        settle(cx);
        save_live_picture(
            cx,
            window.into(),
            output_dir,
            "live-page-action-taken-back-light.png",
            &mut saved,
        )?;
        let hand_action = format!("ran the page action: \"{said}\", took it back with Cmd+Z");

        let mut board = BoardOutcome::default();
        let mut with_board = None;
        for list in &lists {
            let id = list.id.clone();
            cx.update(|cx| {
                view.update(cx, |view, cx| view.go_to(Place::List(id.clone()), cx));
            });
            wait_until(cx, "reading a list to find one with a board", |cx| {
                !view.read(cx).is_reading_list()
            })?;
            settle(cx);
            let list_view = cx.read(|cx| view.read(cx).list().clone());
            if cx.read(|cx| list_view.read(cx).board_page().is_some()) {
                with_board = Some((id, list.name.clone(), list_view));
                break;
            }
        }
        if let Some((id, name, list_view)) = with_board {
            let rows_before = cx.read(|cx| list_view.read(cx).row_count()).unwrap_or(0);
            let timeline_added = cx.read(|cx| list_view.read(cx).has_timeline());
            let board_click = if timeline_added {
                TIMELINE_BOARD_CLICK
            } else {
                BOARD_VIEW_CLICK
            };
            let list_click = if timeline_added {
                TIMELINE_LIST_CLICK
            } else {
                LIST_VIEW_CLICK
            };
            cx.simulate_click(
                window.into(),
                point(px(board_click.0), px(board_click.1)),
                Modifiers::default(),
            );
            wait_until(cx, "the list's board to be chosen", |cx| {
                let list = list_view.read(cx);
                list.shows_board()
                    && list.saved_view() == Some(ListViewKind::Board)
                    && list.board_page().is_some_and(|board| {
                        board.columns.iter().any(|column| !column.cards.is_empty())
                    })
            })?;
            settle(cx);
            let board_before = cx
                .read(|cx| list_view.read(cx).board_page().cloned())
                .ok_or_else(|| anyhow::anyhow!("the list's board rows were not there"))?;
            let cards: usize = board_before
                .columns
                .iter()
                .map(|column| column.cards.len())
                .sum();
            board.opened = Some(format!("clicked Board on \"{name}\", {cards} cards"));
            if let Some(column) = board_before
                .columns
                .iter()
                .find(|column| !column.cards.is_empty())
            {
                let column_name = column.value.as_deref().unwrap_or("Not set");
                board.counted = Some(format!(
                    "{name} board column \"{column_name}\": count {}, {} cards",
                    column.count,
                    column.cards.len()
                ));
            }
            if board_before.move_to.is_some() {
                let has_unset = board_before
                    .columns
                    .iter()
                    .any(|column| column.value.is_none() && !column.cards.is_empty());
                let cursor_card = board_before
                    .columns
                    .iter()
                    .flat_map(|column| column.cards.iter())
                    .find(|card| !has_unset || card.column.is_none());
                if let Some(card) = cursor_card
                    && let Some(moving_key) = card.row_key.clone()
                {
                    let current = card.column.clone();
                    let old_name = current.clone().unwrap_or_else(|| "Not set".to_string());
                    let mut targets: Vec<Option<String>> = Vec::new();
                    if has_unset && current.is_some() {
                        targets.push(None);
                    }
                    for value in board_before
                        .columns
                        .iter()
                        .filter_map(|column| column.value.as_ref())
                    {
                        if !value.is_empty() && current.as_deref() != Some(value.as_str()) {
                            targets.push(Some(value.clone()));
                        }
                    }
                    let target_index = targets
                        .iter()
                        .position(Option::is_some)
                        .or_else(|| (!targets.is_empty()).then_some(0));
                    if let Some(target_index) = target_index {
                        let target = targets[target_index].clone();
                        let target_name = target.clone().unwrap_or_else(|| "Not set".to_string());
                        let moving_name = card.name.clone();
                        let handle = cx
                            .read(|cx| list_view.read(cx).board_focus_handle(cx))
                            .ok_or_else(|| anyhow::anyhow!("the list's board has no focus"))?;
                        cx.update_window(window.into(), |_, window, cx| {
                            window.focus(&handle, cx);
                        })?;
                        settle(cx);
                        cx.simulate_keystrokes(window.into(), "down space");
                        settle(cx);
                        for _ in 0..target_index {
                            cx.simulate_keystrokes(window.into(), "down");
                        }
                        settle(cx);
                        cx.simulate_keystrokes(window.into(), "enter");
                        wait_until(cx, "the card to be moved on the list's board", |cx| {
                            let told = view.read(cx).last_toast().is_some_and(|toast| {
                                toast.words == "Saved."
                                    && toast.tone == blank_ui::ToastTone::Good
                                    && toast.action.as_deref() == Some(blank::attention::UNDO)
                            });
                            let moved = list_view
                                .read(cx)
                                .board_page()
                                .and_then(|board| board_card(board, &moving_key))
                                .is_some_and(|card| card.column == target);
                            told && moved
                        })?;
                        settle(cx);
                        board.moved = Some(format!(
                            "moved \"{moving_name}\" to {target_name}: \"Saved.\" with Undo"
                        ));
                        cx.simulate_keystrokes(window.into(), "cmd-z");
                        wait_until(cx, "taking the card move back with Cmd+Z", |cx| {
                            let told = view.read(cx).last_toast().is_some_and(|toast| {
                                toast.words == "Taken back."
                                    && toast.tone == blank_ui::ToastTone::Good
                                    && toast.action.is_none()
                            });
                            let back = list_view
                                .read(cx)
                                .board_page()
                                .and_then(|board| board_card(board, &moving_key))
                                .is_some_and(|card| card.column == current);
                            told && back
                        })?;
                        settle(cx);
                        board.taken_back = Some(format!(
                            "took it back with Cmd+Z: \"Taken back.\", \"{moving_name}\" is in {old_name} again"
                        ));
                    }
                }
            }
            if board_before.move_to.is_some() {
                let columns: Vec<(Option<String>, String)> = board_before
                    .columns
                    .iter()
                    .map(|column| match &column.value {
                        Some(value) => (Some(value.clone()), value.clone()),
                        None => (None, "Not set".to_string()),
                    })
                    .collect();
                let source = columns.iter().enumerate().find_map(|(index, (value, _))| {
                    board_before
                        .columns
                        .iter()
                        .find(|column| &column.value == value)
                        .and_then(|column| column.cards.first())
                        .map(|card| (index, card.clone()))
                });
                if let Some((from_index, drag_card)) = source
                    && let Some((to_index, (to_value, to_name))) = columns
                        .iter()
                        .enumerate()
                        .find(|(index, (_, value))| *index != from_index && !value.is_empty())
                    && let Some(drag_key) = drag_card.row_key.clone()
                {
                    let points = cx.read(|cx| {
                        list_view
                            .read(cx)
                            .board_drag_points_for_scene(from_index, to_index, cx)
                    });
                    let (press, release) = points.ok_or_else(|| {
                        anyhow::anyhow!("the list's board did not place its columns")
                    })?;
                    cx.simulate_mouse_down(
                        window.into(),
                        press,
                        MouseButton::Left,
                        Modifiers::default(),
                    );
                    cx.simulate_mouse_move(
                        window.into(),
                        point(press.x + px(20.0), press.y),
                        Some(MouseButton::Left),
                        Modifiers::default(),
                    );
                    cx.simulate_mouse_move(
                        window.into(),
                        release,
                        Some(MouseButton::Left),
                        Modifiers::default(),
                    );
                    cx.simulate_mouse_up(
                        window.into(),
                        release,
                        MouseButton::Left,
                        Modifiers::default(),
                    );
                    wait_until(cx, "the dragged card to move on the list's board", |cx| {
                        let told = view.read(cx).last_toast().is_some_and(|toast| {
                            toast.words == "Saved."
                                && toast.tone == blank_ui::ToastTone::Good
                                && toast.action.as_deref() == Some(blank::attention::UNDO)
                        });
                        let moved = list_view
                            .read(cx)
                            .board_page()
                            .and_then(|board| board_card(board, &drag_key))
                            .is_some_and(|card| &card.column == to_value);
                        told && moved
                    })?;
                    settle(cx);
                    cx.simulate_keystrokes(window.into(), "cmd-z");
                    wait_until(
                        cx,
                        "taking the dragged card back on the list's board with Cmd+Z",
                        |cx| {
                            let told = view.read(cx).last_toast().is_some_and(|toast| {
                                toast.words == "Taken back."
                                    && toast.tone == blank_ui::ToastTone::Good
                                    && toast.action.is_none()
                            });
                            let back = list_view
                                .read(cx)
                                .board_page()
                                .and_then(|board| board_card(board, &drag_key))
                                .is_some_and(|card| card.column == drag_card.column);
                            told && back
                        },
                    )?;
                    settle(cx);
                    board.dragged = Some(format!(
                        "dragged \"{}\" to {to_name} and took it back with Cmd+Z",
                        drag_card.name
                    ));
                }
            }
            cx.simulate_click(
                window.into(),
                point(px(list_click.0), px(list_click.1)),
                Modifiers::default(),
            );
            wait_until(cx, "the list to be shown again", |cx| {
                let list = list_view.read(cx);
                !list.shows_board()
                    && list.saved_view() == Some(ListViewKind::List)
                    && list.row_count() == Some(rows_before)
            })?;
            settle(cx);
            board.listed = Some(format!(
                "clicked List on \"{name}\", the list shows its {rows_before} rows again"
            ));
            cx.simulate_click(
                window.into(),
                point(px(board_click.0), px(board_click.1)),
                Modifiers::default(),
            );
            wait_until(cx, "the list's board to be chosen again", |cx| {
                let list = list_view.read(cx);
                list.shows_board() && list.saved_view() == Some(ListViewKind::Board)
            })?;
            settle(cx);
            cx.update_window(window.into(), |_, window, _| window.remove_window())?;
            let (again_window, again_view) = open_live_window(cx, store)?;
            cx.update(|cx| {
                again_view.update(cx, |view, cx| view.go_to(Place::List(id.clone()), cx));
            });
            wait_until(cx, "reading the list again on its saved view", |cx| {
                !again_view.read(cx).is_reading_list()
            })?;
            settle(cx);
            let reopened = cx.read(|cx| {
                let list = again_view.read(cx).list().clone();
                let list = list.read(cx);
                list.shows_board() && list.saved_view() == Some(ListViewKind::Board)
            });
            if !reopened {
                anyhow::bail!(
                    "the list did not open on its board after the window was opened again"
                );
            }
            board.reopened = Some(format!(
                "closed \"{name}\" on Board and opened the window again on Board"
            ));
            cx.simulate_click(
                again_window,
                point(px(list_click.0), px(list_click.1)),
                Modifiers::default(),
            );
            wait_until(cx, "returning the list to its rows", |cx| {
                let list = again_view.read(cx).list().clone();
                let list = list.read(cx);
                !list.shows_board() && list.saved_view() == Some(ListViewKind::List)
            })?;
            settle(cx);
            cx.update_window(again_window, |_, window, _| window.remove_window())?;
        }

        let (calendar_window, calendar_view) = open_live_window(cx, store)?;
        let window = calendar_window;
        let view = calendar_view;
        let mut calendar = CalendarOutcome::default();
        let mut with_calendar = None;
        for list in &lists {
            let id = list.id.clone();
            cx.update(|cx| {
                view.update(cx, |view, cx| view.go_to(Place::List(id.clone()), cx));
            });
            wait_until(cx, "reading a list to find one with a calendar", |cx| {
                !view.read(cx).is_reading_list()
            })?;
            settle(cx);
            let list_view = cx.read(|cx| view.read(cx).list().clone());
            if cx.read(|cx| list_view.read(cx).calendar_page().is_some()) {
                with_calendar = Some((list.name.clone(), list_view));
                break;
            }
        }
        if let Some((name, list_view)) = with_calendar {
            let rows_before = cx.read(|cx| list_view.read(cx).row_count()).unwrap_or(0);
            let timeline_added = cx.read(|cx| list_view.read(cx).has_timeline());
            let calendar_click = if timeline_added {
                TIMELINE_CALENDAR_CLICK
            } else {
                CALENDAR_VIEW_CLICK
            };
            let list_click = if timeline_added {
                TIMELINE_LIST_CLICK
            } else {
                LIST_VIEW_CLICK
            };
            cx.simulate_click(
                window,
                point(px(calendar_click.0), px(calendar_click.1)),
                Modifiers::default(),
            );
            wait_until(cx, "the list's calendar to be chosen", |cx| {
                let list = list_view.read(cx);
                list.shows_calendar()
                    && list.saved_view() == Some(ListViewKind::Calendar)
                    && list.calendar_page().is_some_and(|calendar| {
                        calendar.days.iter().any(|day| !day.items.is_empty())
                    })
            })?;
            settle(cx);
            let items = cx
                .read(|cx| {
                    list_view
                        .read(cx)
                        .calendar_page()
                        .map(|page| calendar_rows(page).len())
                })
                .unwrap_or(0);
            calendar.opened = Some(format!("clicked Calendar on \"{name}\", {items} items"));
            let today = cx
                .read(|cx| store.read(cx).date().map(str::to_string))
                .ok_or_else(|| anyhow::anyhow!("the workspace did not say today"))?;
            let cell = cx
                .read(|cx| {
                    list_view
                        .read(cx)
                        .calendar_month_day_bounds_for_scene(&today, cx)
                })
                .ok_or_else(|| anyhow::anyhow!("the calendar did not place today's cell"))?;
            let plus = point(cell.right() - px(13.0), cell.top() + px(13.0));
            cx.simulate_mouse_move(window, plus, None, Modifiers::default());
            settle(cx);
            cx.simulate_mouse_down(window, plus, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(window, plus, MouseButton::Left, Modifiers::default());
            wait_until(cx, "the new-row form to open from a day's plus", |cx| {
                list_view.read(cx).form().is_some()
            })?;
            settle(cx);
            let form = cx
                .read(|cx| list_view.read(cx).form().cloned())
                .ok_or_else(|| {
                    anyhow::anyhow!("the calendar's day did not open the new-row form")
                })?;
            let added_title = "A job added from the calendar";
            cx.simulate_input(window, added_title);
            settle(cx);
            cx.simulate_keystrokes(window, "tab");
            settle(cx);
            cx.simulate_keystrokes(window, "enter");
            settle(cx);
            cx.simulate_input(window, "a");
            std::thread::sleep(Duration::from_millis(400));
            settle(cx);
            cx.simulate_keystrokes(window, "enter");
            settle(cx);
            cx.update_window(window, |_, window, cx| {
                form.update(cx, |form, cx| form.focus_add_for_scene(window, cx));
            })?;
            settle(cx);
            cx.simulate_keystrokes(window, "enter");
            wait_until(cx, "the new row to appear on the calendar", |cx| {
                let told = view.read(cx).last_toast().is_some_and(|toast| {
                    toast.words == "Added."
                        && toast.tone == blank_ui::ToastTone::Good
                        && toast.action.as_deref() == Some(blank::attention::UNDO)
                });
                let shown = list_view.read(cx).calendar_page().is_some_and(|page| {
                    page.days
                        .iter()
                        .flat_map(|day| day.items.iter())
                        .any(|item| item.name == added_title && item.day == today)
                });
                told && shown
            })?;
            settle(cx);
            calendar.added = Some(format!(
                "added \"{added_title}\" from the plus on {today}, it shows on that day"
            ));
            cx.simulate_click(
                window,
                point(px(list_click.0), px(list_click.1)),
                Modifiers::default(),
            );
            wait_until(
                cx,
                "the list's rows again after adding from the calendar",
                |cx| {
                    let list = list_view.read(cx);
                    !list.shows_calendar()
                        && list.saved_view() == Some(ListViewKind::List)
                        && list.row_count() == Some(rows_before + 1)
                },
            )?;
            settle(cx);
            cx.update_window(window, |_, window, cx| {
                list_view.update(cx, |list, cx| list.focus_search(window, cx));
            })?;
            settle(cx);
            cx.simulate_input(window, added_title);
            cx.advance_clock(Duration::from_millis(300));
            wait_until(cx, "the added row to show under the search", |cx| {
                list_view.read(cx).row_count() == Some(1)
            })?;
            settle(cx);
            cx.update(|cx| {
                list_view.update(cx, |list, cx| list.move_cursor_to_end(true, cx));
            });
            settle(cx);
            cx.update(|cx| {
                list_view.update(cx, |list, cx| list.open_row_menu_for_scene(0, cx));
            });
            settle(cx);
            cx.simulate_keystrokes(window, "enter");
            wait_until(cx, "the added row to be deleted from its menu", |cx| {
                let told = view.read(cx).last_toast().is_some_and(|toast| {
                    toast.words == "Deleted."
                        && toast.tone == blank_ui::ToastTone::Good
                        && toast.action.as_deref() == Some(blank::attention::UNDO)
                });
                told && list_view.read(cx).row_count() == Some(0)
            })?;
            settle(cx);
            cx.update(|cx| {
                list_view.update(cx, |list, cx| list.clear_search_and_filters(cx));
            });
            wait_until(cx, "the list's rows to come back after the delete", |cx| {
                list_view.read(cx).row_count() == Some(rows_before)
            })?;
            settle(cx);
            calendar.deleted = Some(format!(
                "deleted it from its menu: \"Deleted.\" with Undo, {rows_before} rows again"
            ));

            cx.simulate_click(
                window,
                point(px(calendar_click.0), px(calendar_click.1)),
                Modifiers::default(),
            );
            wait_until(cx, "the list's calendar again for dragging", |cx| {
                let list = list_view.read(cx);
                list.shows_calendar()
                    && list.saved_view() == Some(ListViewKind::Calendar)
                    && list.calendar_page().is_some()
            })?;
            settle(cx);
            let page = cx
                .read(|cx| list_view.read(cx).calendar_page().cloned())
                .ok_or_else(|| anyhow::anyhow!("the list's calendar rows were not there"))?;
            let span = cx
                .read(|cx| list_view.read(cx).calendar_span(cx))
                .ok_or_else(|| anyhow::anyhow!("the list's calendar did not say its month"))?;
            let source = calendar_rows(&page)
                .into_iter()
                .find_map(|item| {
                    let row_key = item.row_key.as_ref()?;
                    if !item.day.starts_with(&today[..7]) {
                        return None;
                    }
                    let item = item.clone();
                    let bounds = cx.read(|cx| {
                        list_view
                            .read(cx)
                            .calendar_month_item_bounds_for_scene(row_key, &item.day, cx)
                    })?;
                    Some((item.clone(), row_key.clone(), bounds))
                })
                .ok_or_else(|| anyhow::anyhow!("the calendar has no item to drag"))?;
            let (source, source_key, source_bounds) = source;
            let month_start = format!("{}01", &today[..8]);
            let target_day = if source.day == month_start {
                format!("{}02", &today[..8])
            } else {
                month_start
            };
            let target_bounds = cx
                .read(|cx| {
                    list_view
                        .read(cx)
                        .calendar_month_day_bounds_for_scene(&target_day, cx)
                })
                .ok_or_else(|| anyhow::anyhow!("the target day is not on the calendar's grid"))?;
            let press = point(source_bounds.left() + px(8.0), source_bounds.center().y);
            let drop = target_bounds.center();
            cx.simulate_mouse_down(window, press, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_move(
                window,
                point(press.x + px(20.0), press.y),
                Some(MouseButton::Left),
                Modifiers::default(),
            );
            cx.simulate_mouse_move(window, drop, Some(MouseButton::Left), Modifiers::default());
            cx.simulate_mouse_up(window, drop, MouseButton::Left, Modifiers::default());
            wait_until(cx, "the dragged calendar item to move", |cx| {
                let told = view.read(cx).last_toast().is_some_and(|toast| {
                    toast.words == "Saved."
                        && toast.tone == blank_ui::ToastTone::Good
                        && toast.action.as_deref() == Some(blank::attention::UNDO)
                });
                let moved = list_view.read(cx).calendar_page().is_some_and(|page| {
                    calendar_row(page, &source_key).is_some_and(|item| item.day == target_day)
                });
                told && moved
            })?;
            settle(cx);
            cx.simulate_keystrokes(window, "cmd-z");
            wait_until(
                cx,
                "taking the dragged calendar item back with Cmd+Z",
                |cx| {
                    let told = view.read(cx).last_toast().is_some_and(|toast| {
                        toast.words == "Taken back."
                            && toast.tone == blank_ui::ToastTone::Good
                            && toast.action.is_none()
                    });
                    let back = list_view.read(cx).calendar_page().is_some_and(|page| {
                        calendar_row(page, &source_key).is_some_and(|item| item.day == source.day)
                    });
                    told && back
                },
            )?;
            settle(cx);
            calendar.dragged = Some(format!(
                "dragged \"{}\" to {target_day} and took it back with Cmd+Z",
                source.name
            ));

            let before_turn = cx
                .read(|cx| list_view.read(cx).calendar_page().cloned())
                .ok_or_else(|| anyhow::anyhow!("the list's calendar rows were not there"))?;
            let next = cx
                .read(|cx| list_view.read(cx).calendar_month_next_bounds_for_scene(cx))
                .ok_or_else(|| anyhow::anyhow!("the month did not place its next button"))?;
            cx.simulate_click(window, next.center(), Modifiers::default());
            wait_until(cx, "the calendar to turn to the next month", |cx| {
                list_view
                    .read(cx)
                    .calendar_span(cx)
                    .is_some_and(|shown| shown != span)
            })?;
            wait_until(cx, "reading the next month's items", |cx| {
                list_view
                    .read(cx)
                    .calendar_page()
                    .is_some_and(|page| page != &before_turn)
            })?;
            settle(cx);
            let after_next = cx
                .read(|cx| list_view.read(cx).calendar_page().cloned())
                .ok_or_else(|| anyhow::anyhow!("the next month's calendar rows were not there"))?;
            let previous = cx
                .read(|cx| {
                    list_view
                        .read(cx)
                        .calendar_month_previous_bounds_for_scene(cx)
                })
                .ok_or_else(|| anyhow::anyhow!("the month did not place its previous button"))?;
            cx.simulate_click(window, previous.center(), Modifiers::default());
            wait_until(cx, "the calendar to turn back to the month shown", |cx| {
                list_view
                    .read(cx)
                    .calendar_span(cx)
                    .is_some_and(|shown| shown == span)
            })?;
            wait_until(cx, "reading the month shown before again", |cx| {
                list_view
                    .read(cx)
                    .calendar_page()
                    .is_some_and(|page| page == &before_turn && page != &after_next)
            })?;
            settle(cx);
            calendar.turned = Some("turned to the next month and back".to_string());

            let counted = cx
                .read(|cx| {
                    let page = list_view.read(cx).calendar_page()?;
                    let day = page.days.iter().max_by_key(|day| day.count)?;
                    Some(format!(
                        "day {} holds {} rows, it shows {} items",
                        day.day,
                        day.count,
                        day.items.len()
                    ))
                })
                .ok_or_else(|| anyhow::anyhow!("the calendar holds no day to count"))?;
            calendar.counted = Some(counted);

            let month_page = cx.read(|cx| list_view.read(cx).calendar_page().cloned());
            let week_span = calendar_week_of(&today)
                .ok_or_else(|| anyhow::anyhow!("today is not a real day"))?;
            let week_choice = cx
                .read(|cx| {
                    list_view
                        .read(cx)
                        .calendar_switch_choice_point_for_scene("week", cx)
                })
                .ok_or_else(|| anyhow::anyhow!("the calendar did not place its Week choice"))?;
            cx.simulate_click(window, week_choice, Modifiers::default());
            wait_until(cx, "the list's week to show", |cx| {
                let list = list_view.read(cx);
                list.calendar_span(cx).as_ref() == Some(&week_span)
                    && list.calendar_page() != month_page.as_ref()
            })?;
            settle(cx);
            let week_items = cx.read(|cx| {
                list_view
                    .read(cx)
                    .calendar_page()
                    .map(|page| calendar_rows(page).len())
                    .unwrap_or(0)
            });
            calendar.week = Some(format!(
                "clicked Week on \"{name}\", the week of {} to {} shows {week_items} items",
                week_span.0, week_span.1
            ));

            let target_day = calendar_day_add(&week_span.0, 2)
                .ok_or_else(|| anyhow::anyhow!("the week does not have a third day"))?;
            let add_time = cx
                .read(|cx| {
                    list_view
                        .read(cx)
                        .calendar_page()
                        .and_then(|page| page.add.as_ref())
                        .map(|add| add.time)
                })
                .unwrap_or(false);
            let slot = cx
                .read(|cx| {
                    list_view
                        .read(cx)
                        .calendar_week_time_bounds_for_scene(&target_day, 600, cx)
                })
                .ok_or_else(|| anyhow::anyhow!("the week did not place its half hours"))?;
            let half_hour = slot.center();
            cx.simulate_mouse_move(window, half_hour, None, Modifiers::default());
            settle(cx);
            cx.simulate_mouse_down(window, half_hour, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(window, half_hour, MouseButton::Left, Modifiers::default());
            wait_until(
                cx,
                "the new-row form to open from a half hour of the week",
                |cx| list_view.read(cx).form().is_some(),
            )?;
            settle(cx);
            let week_form = cx
                .read(|cx| list_view.read(cx).form().cloned())
                .ok_or_else(|| anyhow::anyhow!("the week's half hour did not open the form"))?;
            let week_title = "A job added from the week";
            cx.simulate_input(window, week_title);
            settle(cx);
            cx.simulate_keystrokes(window, "tab");
            settle(cx);
            cx.simulate_keystrokes(window, "enter");
            settle(cx);
            cx.simulate_input(window, "a");
            std::thread::sleep(Duration::from_millis(400));
            settle(cx);
            cx.simulate_keystrokes(window, "enter");
            settle(cx);
            cx.update_window(window, |_, window, cx| {
                week_form.update(cx, |form, cx| form.focus_add_for_scene(window, cx));
            })?;
            settle(cx);
            cx.simulate_keystrokes(window, "enter");
            wait_until(cx, "the new row to appear in the week", |cx| {
                let told = view.read(cx).last_toast().is_some_and(|toast| {
                    toast.words == "Added."
                        && toast.tone == blank_ui::ToastTone::Good
                        && toast.action.as_deref() == Some(blank::attention::UNDO)
                });
                let shown = list_view.read(cx).calendar_page().is_some_and(|page| {
                    page.days
                        .iter()
                        .flat_map(|day| day.items.iter())
                        .any(|item| {
                            item.name == week_title
                                && item.day == target_day
                                && item.minute == add_time.then_some(600)
                        })
                });
                told && shown
            })?;
            settle(cx);
            let at_words = if add_time {
                "at 10:00 am"
            } else {
                "in the all-day line"
            };
            calendar.week_added = Some(format!(
                "clicked 10:00 am on {target_day}, the form opened, added \"{week_title}\", it shows {at_words}"
            ));
            cx.simulate_click(
                window,
                point(px(list_click.0), px(list_click.1)),
                Modifiers::default(),
            );
            wait_until(
                cx,
                "the list's rows again after adding from the week",
                |cx| {
                    let list = list_view.read(cx);
                    !list.shows_calendar()
                        && list.saved_view() == Some(ListViewKind::List)
                        && list.row_count() == Some(rows_before + 1)
                },
            )?;
            settle(cx);
            cx.update_window(window, |_, window, cx| {
                list_view.update(cx, |list, cx| list.focus_search(window, cx));
            })?;
            settle(cx);
            cx.simulate_input(window, week_title);
            cx.advance_clock(Duration::from_millis(300));
            wait_until(cx, "the week's added row to show under the search", |cx| {
                list_view.read(cx).row_count() == Some(1)
            })?;
            settle(cx);
            cx.update(|cx| {
                list_view.update(cx, |list, cx| list.move_cursor_to_end(true, cx));
            });
            settle(cx);
            cx.update(|cx| {
                list_view.update(cx, |list, cx| list.open_row_menu_for_scene(0, cx));
            });
            settle(cx);
            cx.simulate_keystrokes(window, "enter");
            wait_until(
                cx,
                "the week's added row to be deleted from its menu",
                |cx| {
                    let told = view.read(cx).last_toast().is_some_and(|toast| {
                        toast.words == "Deleted."
                            && toast.tone == blank_ui::ToastTone::Good
                            && toast.action.as_deref() == Some(blank::attention::UNDO)
                    });
                    told && list_view.read(cx).row_count() == Some(0)
                },
            )?;
            settle(cx);
            cx.update(|cx| {
                list_view.update(cx, |list, cx| list.clear_search_and_filters(cx));
            });
            wait_until(
                cx,
                "the list's rows to come back after the week's delete",
                |cx| list_view.read(cx).row_count() == Some(rows_before),
            )?;
            settle(cx);
            calendar.week_deleted = Some(format!(
                "deleted it from its menu: \"Deleted.\" with Undo, {rows_before} rows again"
            ));
            cx.simulate_click(
                window,
                point(px(calendar_click.0), px(calendar_click.1)),
                Modifiers::default(),
            );
            wait_until(cx, "the list's week again after the delete", |cx| {
                let list = list_view.read(cx);
                list.shows_calendar()
                    && list.saved_view() == Some(ListViewKind::Calendar)
                    && list.calendar_span(cx).as_ref() == Some(&week_span)
                    && list.calendar_page().is_some_and(|page| {
                        !page
                            .days
                            .iter()
                            .flat_map(|day| day.items.iter())
                            .any(|item| item.name == week_title)
                    })
            })?;
            settle(cx);

            let page = cx
                .read(|cx| list_view.read(cx).calendar_page().cloned())
                .ok_or_else(|| anyhow::anyhow!("the list's week rows were not there"))?;
            let first_number = calendar_day_number(&week_span.0)
                .ok_or_else(|| anyhow::anyhow!("the week does not start on a day"))?;
            let mut source = None;
            let rows = calendar_rows(&page);
            for want_timed in [true, false] {
                source = rows.iter().find_map(|item| {
                    let row_key = item.row_key.as_ref()?;
                    if !calendar_day_number(&item.day)
                        .is_some_and(|number| (first_number..first_number + 7).contains(&number))
                    {
                        return None;
                    }
                    let timed = item.minute.is_some()
                        && !item
                            .end_day
                            .as_deref()
                            .is_some_and(|end| end > item.day.as_str());
                    if timed != want_timed {
                        return None;
                    }
                    let bounds = cx.read(|cx| {
                        list_view
                            .read(cx)
                            .calendar_week_item_bounds_for_scene(row_key, cx)
                    })?;
                    Some((item.clone(), row_key.clone(), bounds))
                });
                if source.is_some() {
                    break;
                }
            }
            let (source, source_key, source_bounds) =
                source.ok_or_else(|| anyhow::anyhow!("the week has no block to drag"))?;
            let timed = source.minute.is_some()
                && !source
                    .end_day
                    .as_deref()
                    .is_some_and(|end| end > source.day.as_str());
            let source_index = (calendar_day_number(&source.day).unwrap_or(first_number)
                - first_number)
                .clamp(0, 6) as usize;
            let target_index = if source_index < 6 {
                source_index + 1
            } else {
                source_index - 1
            };
            let target_day = calendar_day_text(first_number + target_index as i64);
            let target_minute = if timed {
                source.minute.map(|minute| {
                    if minute <= 1320 {
                        minute + 60
                    } else {
                        minute - 60
                    }
                })
            } else {
                None
            };
            let (press, drop) = if timed && source.minute.is_some() {
                let minute = target_minute.unwrap_or(source.minute.unwrap_or(0));
                let slot = cx
                    .read(|cx| {
                        list_view.read(cx).calendar_week_time_bounds_for_scene(
                            &target_day,
                            minute,
                            cx,
                        )
                    })
                    .ok_or_else(|| anyhow::anyhow!("the week did not place the target time"))?;
                (
                    point(source_bounds.center().x, source_bounds.top() + px(8.0)),
                    point(slot.center().x, slot.top() + px(8.0)),
                )
            } else {
                let drop = cx
                    .read(|cx| {
                        list_view
                            .read(cx)
                            .calendar_week_all_day_point_for_scene(&target_day, cx)
                    })
                    .ok_or_else(|| anyhow::anyhow!("the week did not place the target day"))?;
                (source_bounds.center(), drop)
            };
            cx.simulate_mouse_down(window, press, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_move(
                window,
                point(press.x + px(4.0), press.y),
                Some(MouseButton::Left),
                Modifiers::default(),
            );
            cx.simulate_mouse_move(window, drop, Some(MouseButton::Left), Modifiers::default());
            cx.simulate_mouse_up(window, drop, MouseButton::Left, Modifiers::default());
            wait_until(cx, "the dragged week block to move", |cx| {
                let told = view.read(cx).last_toast().is_some_and(|toast| {
                    toast.words == "Saved."
                        && toast.tone == blank_ui::ToastTone::Good
                        && toast.action.as_deref() == Some(blank::attention::UNDO)
                });
                let expected_end_day = if timed {
                    None
                } else {
                    source.end_day.as_deref().and_then(|end| {
                        calendar_day_add(end, (target_index as i64) - (source_index as i64))
                    })
                };
                let moved = list_view.read(cx).calendar_page().is_some_and(|page| {
                    calendar_row(page, &source_key).is_some_and(|item| {
                        item.day == target_day
                            && item.minute == if timed { target_minute } else { source.minute }
                            && (timed || item.end_day == expected_end_day)
                    })
                });
                told && moved
            })?;
            settle(cx);
            let moved_start = cx
                .read(|cx| {
                    list_view.read(cx).calendar_page().and_then(|page| {
                        calendar_row(page, &source_key).map(|item| match source.minute {
                            Some(_) => {
                                let time = item
                                    .time
                                    .clone()
                                    .unwrap_or_else(|| clock_words(item.minute.unwrap_or(0)));
                                format!("{} {time}", item.day)
                            }
                            None => item.day.clone(),
                        })
                    })
                })
                .unwrap_or_else(|| match (timed, source.minute) {
                    (true, Some(minute)) => format!("{target_day} {}", clock_words(minute + 60)),
                    (_, Some(minute)) => format!("{target_day} {}", clock_words(minute)),
                    _ => target_day.clone(),
                });
            cx.simulate_keystrokes(window, "cmd-z");
            wait_until(cx, "taking the dragged week block back with Cmd+Z", |cx| {
                let told = view.read(cx).last_toast().is_some_and(|toast| {
                    toast.words == "Taken back."
                        && toast.tone == blank_ui::ToastTone::Good
                        && toast.action.is_none()
                });
                let back = list_view.read(cx).calendar_page().is_some_and(|page| {
                    calendar_row(page, &source_key)
                        .is_some_and(|item| item.day == source.day && item.minute == source.minute)
                });
                told && back
            })?;
            settle(cx);
            calendar.week_moved = Some(format!(
                "dragged \"{}\" to {moved_start}, read its start, \"Saved.\" with Undo; took it back with Cmd+Z",
                source.name
            ));

            let stretch_page = cx.read(|cx| list_view.read(cx).calendar_page().cloned());
            let can_stretch = stretch_page.as_ref().is_some_and(|page| {
                page.move_day
                    .as_ref()
                    .and_then(|move_day| move_day.end.as_ref())
                    .is_some_and(|end| end.time)
            });
            let stretch_source = if can_stretch {
                stretch_page.as_ref().and_then(|page| {
                    let first_number = calendar_day_number(&week_span.0)?;
                    calendar_rows(page).into_iter().find(|item| {
                        item.row_key.is_some()
                            && calendar_day_number(&item.day).is_some_and(|number| {
                                (first_number..first_number + 7).contains(&number)
                            })
                            && item.minute.is_some()
                            && item.end_day == Some(item.day.clone())
                            && item
                                .end_minute
                                .is_some_and(|end| end > item.minute.unwrap_or(0))
                    })
                })
            } else {
                None
            };
            if let Some(source) = stretch_source {
                let source_key = source
                    .row_key
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("the week block to stretch has no row key"))?;
                let start = source.minute.unwrap_or(0);
                let end = source.end_minute.unwrap_or(start + 60);
                let bounds = cx
                    .read(|cx| {
                        list_view
                            .read(cx)
                            .calendar_week_item_bounds_for_scene(&source_key, cx)
                    })
                    .ok_or_else(|| {
                        anyhow::anyhow!("the week did not place the block to stretch")
                    })?;
                let from = point(bounds.center().x, bounds.bottom() - px(3.0));
                let to = point(from.x, from.y + px(24.0));
                cx.simulate_mouse_down(window, from, MouseButton::Left, Modifiers::default());
                cx.simulate_mouse_move(
                    window,
                    point(from.x + px(4.0), from.y),
                    Some(MouseButton::Left),
                    Modifiers::default(),
                );
                cx.simulate_mouse_move(
                    window,
                    point(to.x + px(4.0), to.y),
                    Some(MouseButton::Left),
                    Modifiers::default(),
                );
                cx.simulate_mouse_up(
                    window,
                    point(to.x + px(4.0), to.y),
                    MouseButton::Left,
                    Modifiers::default(),
                );
                let new_end = end + 30;
                wait_until(cx, "the stretched week block end to save", |cx| {
                    let told = view.read(cx).last_toast().is_some_and(|toast| {
                        toast.words == "Saved."
                            && toast.tone == blank_ui::ToastTone::Good
                            && toast.action.as_deref() == Some(blank::attention::UNDO)
                    });
                    let stretched = list_view.read(cx).calendar_page().is_some_and(|page| {
                        calendar_row(page, &source_key)
                            .is_some_and(|item| item.end_minute == Some(new_end))
                    });
                    told && stretched
                })?;
                settle(cx);
                let end_words = cx
                    .read(|cx| {
                        list_view.read(cx).calendar_page().and_then(|page| {
                            calendar_row(page, &source_key).map(|item| {
                                item.end_time
                                    .clone()
                                    .unwrap_or_else(|| clock_words(new_end))
                            })
                        })
                    })
                    .unwrap_or_else(|| clock_words(new_end));
                cx.simulate_keystrokes(window, "cmd-z");
                wait_until(
                    cx,
                    "taking the stretched week block end back with Cmd+Z",
                    |cx| {
                        let told = view.read(cx).last_toast().is_some_and(|toast| {
                            toast.words == "Taken back."
                                && toast.tone == blank_ui::ToastTone::Good
                                && toast.action.is_none()
                        });
                        let back = list_view.read(cx).calendar_page().is_some_and(|page| {
                            calendar_row(page, &source_key)
                                .is_some_and(|item| item.end_minute == Some(end))
                        });
                        told && back
                    },
                )?;
                settle(cx);
                calendar.week_stretched = Some(format!(
                    "stretched \"{}\" to end at {end_words}, \"Saved.\" with Undo; took it back with Cmd+Z",
                    source.name
                ));
            }

            let week_page = cx
                .read(|cx| list_view.read(cx).calendar_page().cloned())
                .ok_or_else(|| anyhow::anyhow!("the list's week rows were not there"))?;
            let next_week = (
                calendar_day_add(&week_span.0, 7)
                    .ok_or_else(|| anyhow::anyhow!("the week does not start on a day"))?,
                calendar_day_add(&week_span.1, 7)
                    .ok_or_else(|| anyhow::anyhow!("the week does not end on a day"))?,
            );
            let next = cx
                .read(|cx| list_view.read(cx).calendar_week_next_bounds_for_scene(cx))
                .ok_or_else(|| anyhow::anyhow!("the week did not place its next button"))?;
            cx.simulate_click(window, next.center(), Modifiers::default());
            wait_until(cx, "the calendar to turn to the next week", |cx| {
                let list = list_view.read(cx);
                list.calendar_span(cx).as_ref() == Some(&next_week)
                    && list.calendar_page() != Some(&week_page)
            })?;
            settle(cx);
            let previous = cx
                .read(|cx| {
                    list_view
                        .read(cx)
                        .calendar_week_previous_bounds_for_scene(cx)
                })
                .ok_or_else(|| anyhow::anyhow!("the week did not place its previous button"))?;
            cx.simulate_click(window, previous.center(), Modifiers::default());
            wait_until(cx, "the calendar to turn back to the week shown", |cx| {
                let list = list_view.read(cx);
                list.calendar_span(cx).as_ref() == Some(&week_span)
                    && list.calendar_page() == Some(&week_page)
            })?;
            settle(cx);
            calendar.week_turned = Some(format!(
                "turned to the week of {} to {} and back",
                next_week.0, next_week.1
            ));

            let month_choice = cx
                .read(|cx| {
                    list_view
                        .read(cx)
                        .calendar_switch_choice_point_for_scene("month", cx)
                })
                .ok_or_else(|| anyhow::anyhow!("the calendar did not place its Month choice"))?;
            cx.simulate_click(window, month_choice, Modifiers::default());
            wait_until(cx, "the calendar to show the month as it was", |cx| {
                let list = list_view.read(cx);
                list.calendar_span(cx).as_ref() == Some(&span)
                    && list.calendar_page() == month_page.as_ref()
            })?;
            settle(cx);
            calendar.month_back = Some("clicked Month, the month is as it was".to_string());

            cx.simulate_click(
                window,
                point(px(list_click.0), px(list_click.1)),
                Modifiers::default(),
            );
            wait_until(cx, "the list to be shown again after its calendar", |cx| {
                let list = list_view.read(cx);
                !list.shows_calendar()
                    && list.saved_view() == Some(ListViewKind::List)
                    && list.row_count() == Some(rows_before)
            })?;
            settle(cx);
            calendar.listed = Some(format!(
                "clicked List on \"{name}\", the list shows its {rows_before} rows again"
            ));
        }
        // Steps on a list with more than one page of rows.
        let mut pages = Vec::new();
        if let Some(list) = lists.iter().find(|list| {
            list.count
                .is_some_and(|count| count > u64::from(blank_core::ListLook::PAGE_ROWS))
        }) {
            let id = list.id.clone();
            let name = list.name.clone();
            cx.update(|cx| {
                view.update(cx, |view, cx| view.go_to(Place::List(id.clone()), cx));
            });
            wait_until(cx, "reading the long list's first page", |cx| {
                !view.read(cx).is_reading_list()
            })?;
            settle(cx);
            let list_view = cx.read(|cx| view.read(cx).list().clone());
            let first_words = cx
                .read(|cx| list_view.read(cx).page_words())
                .ok_or_else(|| anyhow::anyhow!("\"{name}\" did not show its pages"))?;
            let first_rows = cx.read(|cx| list_view.read(cx).row_count()).unwrap_or(0);
            pages.push(format!(
                "opened \"{name}\": {first_words}, {first_rows} rows"
            ));

            cx.update(|cx| {
                list_view.update(cx, |list, cx| list.turn_page(true, cx));
            });
            wait_until(cx, "the next page of the long list", |cx| {
                let list = list_view.read(cx);
                !view.read(cx).is_reading_list() && list.page_number() == Some(2)
            })?;
            settle(cx);
            let second_words = cx
                .read(|cx| list_view.read(cx).page_words())
                .unwrap_or_default();
            let first_name = cx
                .read(|cx| list_view.read(cx).first_row_name())
                .unwrap_or_default();
            pages.push(format!(
                "turned to page 2: {second_words}, first row \"{first_name}\""
            ));

            let last = cx
                .read(|cx| list_view.read(cx).last_page())
                .ok_or_else(|| anyhow::anyhow!("\"{name}\" did not say its last page"))?;
            cx.update(|cx| {
                list_view.update(cx, |list, cx| list.go_to_page(last, cx));
            });
            wait_until(cx, "the last page of the long list", |cx| {
                let list = list_view.read(cx);
                !view.read(cx).is_reading_list() && list.page_number() == Some(last)
            })?;
            settle(cx);
            let last_words = cx
                .read(|cx| list_view.read(cx).page_words())
                .unwrap_or_default();
            pages.push(format!("clicked page {last}: {last_words}"));

            cx.update(|cx| {
                list_view.update(cx, |list, cx| list.choose_page_size(25, cx));
            });
            wait_until(cx, "25 rows a page on the long list", |cx| {
                let list = list_view.read(cx);
                !view.read(cx).is_reading_list() && list.page_size() == Some(25)
            })?;
            settle(cx);
            let small_words = cx
                .read(|cx| list_view.read(cx).page_words())
                .unwrap_or_default();
            pages.push(format!("chose 25 per page: {small_words}"));

            cx.update_window(window, |_, window, _| window.remove_window())?;
            let (again_window, again_view) = open_live_window(cx, store)?;
            cx.update(|cx| {
                again_view.update(cx, |view, cx| view.go_to(Place::List(id.clone()), cx));
            });
            wait_until(cx, "reading the long list again", |cx| {
                !again_view.read(cx).is_reading_list()
            })?;
            settle(cx);
            let again_list = cx.read(|cx| again_view.read(cx).list().clone());
            let again_size = cx.read(|cx| again_list.read(cx).page_size());
            let again_words = cx
                .read(|cx| again_list.read(cx).page_words())
                .unwrap_or_default();
            if again_size != Some(25) {
                anyhow::bail!(
                    "the list opened again with {again_size:?} rows a page, not 25: {again_words}"
                );
            }
            pages.push(format!(
                "opened the list again: {again_words}, 25 per page still chosen"
            ));

            cx.update(|cx| {
                again_list.update(cx, |list, cx| list.choose_page_size(50, cx));
            });
            wait_until(cx, "the long list back at 50 rows a page", |cx| {
                let list = again_list.read(cx);
                !again_view.read(cx).is_reading_list() && list.page_size() == Some(50)
            })?;
            settle(cx);
            let back_words = cx
                .read(|cx| again_list.read(cx).page_words())
                .unwrap_or_default();
            pages.push(format!("chose 50 per page: {back_words}"));
            cx.update_window(again_window, |_, window, _| window.remove_window())?;
        } else {
            cx.update_window(window, |_, window, _| window.remove_window())?;
        }

        let (timeline_window, timeline_view) = open_live_window(cx, store)?;
        let window = timeline_window;
        let view = timeline_view;
        let mut timeline = TimelineOutcome::default();
        let mut with_timeline = None;
        for list in &lists {
            let id = list.id.clone();
            cx.update(|cx| {
                view.update(cx, |view, cx| view.go_to(Place::List(id.clone()), cx));
            });
            wait_until(cx, "reading a list to find one with a timeline", |cx| {
                !view.read(cx).is_reading_list()
            })?;
            settle(cx);
            let list_view = cx.read(|cx| view.read(cx).list().clone());
            if cx.read(|cx| list_view.read(cx).has_timeline()) {
                with_timeline = Some((list.name.clone(), list_view));
                break;
            }
        }
        if let Some((name, list_view)) = with_timeline {
            let rows_before = cx.read(|cx| list_view.read(cx).row_count()).unwrap_or(0);
            cx.simulate_click(
                window,
                point(px(TIMELINE_VIEW_CLICK.0), px(TIMELINE_VIEW_CLICK.1)),
                Modifiers::default(),
            );
            wait_until(cx, "the list's timeline to be chosen", |cx| {
                let list = list_view.read(cx);
                list.shows_timeline()
                    && list.saved_view() == Some(ListViewKind::Timeline)
                    && list
                        .timeline_page()
                        .is_some_and(|page| !page.rows.is_empty())
            })?;
            settle(cx);
            let page = cx
                .read(|cx| list_view.read(cx).timeline_page().cloned())
                .ok_or_else(|| anyhow::anyhow!("the list's timeline rows were not there"))?;
            timeline.opened = Some(format!(
                "clicked Timeline on \"{name}\", {} rows",
                page.rows.len()
            ));
            let span = cx
                .read(|cx| list_view.read(cx).timeline_span(cx))
                .ok_or_else(|| anyhow::anyhow!("the list's timeline did not say its days"))?;
            let source_index = page.rows.iter().position(|row| {
                row.row_key.is_some()
                    && row
                        .start
                        .as_deref()
                        .is_some_and(|start| start >= span.0.as_str())
                    && row.end.as_deref().is_some_and(|end| end <= span.1.as_str())
            });
            let (source_index, source) = source_index
                .map(|index| (index, page.rows[index].clone()))
                .ok_or_else(|| anyhow::anyhow!("the timeline has no bar to drag"))?;
            let source_key = source
                .row_key
                .clone()
                .ok_or_else(|| anyhow::anyhow!("the bar to drag has no row key"))?;
            let old_start = source
                .start
                .clone()
                .ok_or_else(|| anyhow::anyhow!("the bar to drag has no start day"))?;
            let old_end = source
                .end
                .clone()
                .ok_or_else(|| anyhow::anyhow!("the bar to drag has no end day"))?;
            let row_now = |cx: &App| -> Option<(usize, String, String)> {
                let page = list_view.read(cx).timeline_page()?;
                let index = page
                    .rows
                    .iter()
                    .position(|row| row.row_key.as_ref() == Some(&source_key))?;
                let row = &page.rows[index];
                Some((index, row.start.clone()?, row.end.clone()?))
            };

            let moved_start = day_shifted(&old_start, 3)
                .ok_or_else(|| anyhow::anyhow!("the bar's start day could not be shifted"))?;
            let moved_end = day_shifted(&old_end, 3)
                .ok_or_else(|| anyhow::anyhow!("the bar's end day could not be shifted"))?;
            let (press, release) = cx
                .read(|cx| {
                    list_view
                        .read(cx)
                        .timeline_drag_points_for_scene(source_index, 3, false, cx)
                })
                .ok_or_else(|| anyhow::anyhow!("the list's timeline did not place its bars"))?;
            cx.simulate_mouse_down(window, press, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_move(
                window,
                point(press.x + px(20.0), press.y),
                Some(MouseButton::Left),
                Modifiers::default(),
            );
            cx.simulate_mouse_move(
                window,
                release,
                Some(MouseButton::Left),
                Modifiers::default(),
            );
            cx.simulate_mouse_up(window, release, MouseButton::Left, Modifiers::default());
            wait_until(cx, "the dragged timeline bar to move", |cx| {
                let told = view.read(cx).last_toast().is_some_and(|toast| {
                    toast.words == "Saved."
                        && toast.tone == blank_ui::ToastTone::Good
                        && toast.action.as_deref() == Some(blank::attention::UNDO)
                });
                let moved = row_now(cx)
                    .is_some_and(|(_, start, end)| start == moved_start && end == moved_end);
                told && moved
            })?;
            settle(cx);
            timeline.moved = Some(format!(
                "dragged \"{}\" three days later to {moved_start} to {moved_end}: \"Saved.\" with Undo, the row's days read {moved_start} to {moved_end}",
                source.name
            ));
            cx.simulate_keystrokes(window, "cmd-z");
            wait_until(
                cx,
                "taking the dragged timeline bar back with Cmd+Z",
                |cx| {
                    let told = view.read(cx).last_toast().is_some_and(|toast| {
                        toast.words == "Taken back."
                            && toast.tone == blank_ui::ToastTone::Good
                            && toast.action.is_none()
                    });
                    let back = row_now(cx)
                        .is_some_and(|(_, start, end)| start == old_start && end == old_end);
                    told && back
                },
            )?;
            settle(cx);
            timeline.moved_back = Some(format!(
                "took it back with Cmd+Z: \"Taken back.\", the row's days are {old_start} to {old_end}"
            ));
            let stretched_end = day_shifted(&old_end, 2)
                .ok_or_else(|| anyhow::anyhow!("the bar's end day could not be shifted"))?;
            let stretch_index = cx
                .read(|cx| row_now(cx).map(|(index, _, _)| index))
                .ok_or_else(|| anyhow::anyhow!("the stretched bar was not found"))?;
            let (press, release) = cx
                .read(|cx| {
                    list_view
                        .read(cx)
                        .timeline_drag_points_for_scene(stretch_index, 2, true, cx)
                })
                .ok_or_else(|| anyhow::anyhow!("the list's timeline did not place its bars"))?;
            cx.simulate_mouse_down(window, press, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_move(
                window,
                point(press.x + px(20.0), press.y),
                Some(MouseButton::Left),
                Modifiers::default(),
            );
            cx.simulate_mouse_move(
                window,
                release,
                Some(MouseButton::Left),
                Modifiers::default(),
            );
            cx.simulate_mouse_up(window, release, MouseButton::Left, Modifiers::default());
            wait_until(cx, "the stretched timeline end to move", |cx| {
                let told = view.read(cx).last_toast().is_some_and(|toast| {
                    toast.words == "Saved."
                        && toast.tone == blank_ui::ToastTone::Good
                        && toast.action.as_deref() == Some(blank::attention::UNDO)
                });
                let stretched = row_now(cx)
                    .is_some_and(|(_, start, end)| start == old_start && end == stretched_end);
                told && stretched
            })?;
            settle(cx);
            timeline.stretched = Some(format!(
                "stretched \"{}\" end two days to {stretched_end}: \"Saved.\" with Undo",
                source.name
            ));
            cx.simulate_keystrokes(window, "cmd-z");
            wait_until(
                cx,
                "taking the stretched timeline end back with Cmd+Z",
                |cx| {
                    let told = view.read(cx).last_toast().is_some_and(|toast| {
                        toast.words == "Taken back."
                            && toast.tone == blank_ui::ToastTone::Good
                            && toast.action.is_none()
                    });
                    let back = row_now(cx)
                        .is_some_and(|(_, start, end)| start == old_start && end == old_end);
                    told && back
                },
            )?;
            settle(cx);
            timeline.stretched_back = Some(format!(
                "took it back with Cmd+Z: \"Taken back.\", the row's end is {old_end} again"
            ));

            let weeks_span = cx
                .read(|cx| list_view.read(cx).timeline_span(cx))
                .ok_or_else(|| anyhow::anyhow!("the list's timeline did not say its days"))?;
            cx.simulate_click(
                window,
                point(px(TIMELINE_MONTHS_CLICK.0), px(TIMELINE_MONTHS_CLICK.1)),
                Modifiers::default(),
            );
            wait_until(cx, "the timeline to show months", |cx| {
                list_view
                    .read(cx)
                    .timeline_span(cx)
                    .is_some_and(|shown| shown != weeks_span)
            })?;
            settle(cx);
            cx.simulate_click(
                window,
                point(px(TIMELINE_WEEKS_CLICK.0), px(TIMELINE_WEEKS_CLICK.1)),
                Modifiers::default(),
            );
            wait_until(cx, "the timeline to show weeks again", |cx| {
                list_view
                    .read(cx)
                    .timeline_span(cx)
                    .is_some_and(|shown| shown == weeks_span)
            })?;
            settle(cx);
            timeline.scaled = Some("switched to Months and back to Weeks".to_string());

            let link_page = cx.read(|cx| list_view.read(cx).timeline_page().cloned());
            if link_page.as_ref().is_some_and(|page| page.link.is_some())
                && let Some(page) = link_page
                && let Some((from, to, press, release)) = (|| {
                    for from in 0..page.rows.len() {
                        let source = &page.rows[from];
                        if source.row_key.is_none() || source.id.is_none() || source.start.is_none()
                        {
                            continue;
                        }
                        for (to, target) in page.rows.iter().enumerate() {
                            if from == to
                                || target.row_key.is_none()
                                || target.id.is_none()
                                || target.start.is_none()
                                || !target.after.is_empty()
                            {
                                continue;
                            }
                            let can = cx.read(|cx| {
                                list_view.read(cx).timeline_can_link_for_scene(from, to, cx)
                            });
                            if !can {
                                continue;
                            }
                            if let Some((press, release)) = cx.read(|cx| {
                                list_view
                                    .read(cx)
                                    .timeline_link_points_for_scene(from, to, cx)
                            }) {
                                return Some((from, to, press, release));
                            }
                        }
                    }
                    None
                })()
            {
                let source = page.rows[from].clone();
                let target = page.rows[to].clone();
                let source_id = source.id.clone().unwrap_or_default();
                let target_key = target.row_key.clone();
                let target_after = |cx: &App| -> Option<Vec<String>> {
                    let page = list_view.read(cx).timeline_page()?;
                    let row = page
                        .rows
                        .iter()
                        .find(|row| row.row_key.as_ref() == target_key.as_ref())?;
                    Some(row.after.clone())
                };
                cx.simulate_mouse_down(window, press, MouseButton::Left, Modifiers::default());
                cx.simulate_mouse_move(
                    window,
                    point(press.x + px(8.0), press.y),
                    Some(MouseButton::Left),
                    Modifiers::default(),
                );
                cx.simulate_mouse_move(
                    window,
                    release,
                    Some(MouseButton::Left),
                    Modifiers::default(),
                );
                cx.simulate_mouse_up(window, release, MouseButton::Left, Modifiers::default());
                wait_until(cx, "the drawn timeline arrow to be saved", |cx| {
                    let told = view.read(cx).last_toast().is_some_and(|toast| {
                        toast.words == "Saved."
                            && toast.tone == blank_ui::ToastTone::Good
                            && toast.action.as_deref() == Some(blank::attention::UNDO)
                    });
                    let linked =
                        target_after(cx).is_some_and(|after| after == vec![source_id.clone()]);
                    told && linked
                })?;
                settle(cx);
                timeline.linked = Some(format!(
                    "drew an arrow from \"{}\" to \"{}\": \"Saved.\" with Undo, the later row's after holds {source_id}",
                    source.name, target.name
                ));
                cx.simulate_keystrokes(window, "cmd-z");
                wait_until(
                    cx,
                    "taking the drawn timeline arrow back with Cmd+Z",
                    |cx| {
                        let told = view.read(cx).last_toast().is_some_and(|toast| {
                            toast.words == "Taken back."
                                && toast.tone == blank_ui::ToastTone::Good
                                && toast.action.is_none()
                        });
                        let gone = target_after(cx).is_some_and(|after| after.is_empty());
                        told && gone
                    },
                )?;
                settle(cx);
                timeline.linked_back = Some(
                    "took it back with Cmd+Z: \"Taken back.\", the later row's after is empty again"
                        .to_string(),
                );
            }

            let mark_page = cx.read(|cx| list_view.read(cx).timeline_page().cloned());
            if mark_page.as_ref().is_some_and(|page| page.link.is_some())
                && let Some(page) = mark_page
                && let Some((earlier_id, click, later_key, later_name, earlier_name)) = (|| {
                    for (later, row) in page.rows.iter().enumerate() {
                        let Some(later_key) = row.row_key.clone() else {
                            continue;
                        };
                        for earlier_id in &row.after {
                            let Some(earlier) = page
                                .rows
                                .iter()
                                .find(|row| row.id.as_deref() == Some(earlier_id.as_str()))
                            else {
                                continue;
                            };
                            if let Some(click) = cx.read(|cx| {
                                list_view
                                    .read(cx)
                                    .timeline_arrow_click_for_scene(later, earlier_id, cx)
                            }) {
                                return Some((
                                    earlier_id.clone(),
                                    click,
                                    later_key,
                                    row.name.clone(),
                                    earlier.name.clone(),
                                ));
                            }
                        }
                    }
                    None
                })(
                )
            {
                let later_after = |cx: &App| -> Option<Vec<String>> {
                    let page = list_view.read(cx).timeline_page()?;
                    let row = page
                        .rows
                        .iter()
                        .find(|row| row.row_key.as_ref() == Some(&later_key))?;
                    Some(row.after.clone())
                };
                cx.simulate_click(window, click, Modifiers::default());
                settle(cx);
                cx.simulate_keystrokes(window, "delete");
                wait_until(cx, "the deleted timeline arrow to be saved", |cx| {
                    let told = view.read(cx).last_toast().is_some_and(|toast| {
                        toast.words == "Saved."
                            && toast.tone == blank_ui::ToastTone::Good
                            && toast.action.as_deref() == Some(blank::attention::UNDO)
                    });
                    let gone = later_after(cx)
                        .is_some_and(|after| !after.iter().any(|id| id == &earlier_id));
                    told && gone
                })?;
                settle(cx);
                timeline.unlinked = Some(format!(
                    "marked and deleted the arrow from \"{earlier_name}\" to \"{later_name}\": \"Saved.\" with Undo, the later row's after no longer holds {earlier_id}"
                ));
                cx.simulate_keystrokes(window, "cmd-z");
                wait_until(
                    cx,
                    "taking the deleted timeline arrow back with Cmd+Z",
                    |cx| {
                        let told = view.read(cx).last_toast().is_some_and(|toast| {
                            toast.words == "Taken back."
                                && toast.tone == blank_ui::ToastTone::Good
                                && toast.action.is_none()
                        });
                        let back = later_after(cx)
                            .is_some_and(|after| after.iter().any(|id| id == &earlier_id));
                        told && back
                    },
                )?;
                settle(cx);
                timeline.unlinked_back = Some(format!(
                    "took it back with Cmd+Z: \"Taken back.\", the later row's after holds {earlier_id} again"
                ));
            }

            cx.simulate_click(
                window,
                point(px(TIMELINE_LIST_CLICK.0), px(TIMELINE_LIST_CLICK.1)),
                Modifiers::default(),
            );
            wait_until(cx, "the list to be shown again after its timeline", |cx| {
                let list = list_view.read(cx);
                !list.shows_timeline()
                    && list.saved_view() == Some(ListViewKind::List)
                    && list.row_count() == Some(rows_before)
            })?;
            settle(cx);
            timeline.listed = Some(format!(
                "clicked List on \"{name}\", the list shows its {rows_before} rows again"
            ));
        }
        cx.update_window(window, |_, window, _| window.remove_window())?;

        let open_filters = live_open_with_filters(cx, store)?;
        let page_charts = live_page_charts(cx, store)?;

        Ok((
            saved,
            decided,
            sheets,
            process,
            keys,
            pages,
            asides,
            BarOutcome {
                answered,
                failed,
                told,
            },
            ai,
            looked,
            settings_line,
            settings_closed,
            HandOutcome {
                saved: hand_saved,
                taken_back: hand_taken_back,
                added: hand_added,
                deleted: hand_deleted,
                moved: hand_moved,
                dragged: hand_dragged,
                action: hand_action,
            },
            board,
            calendar,
            timeline,
            open_filters,
            page_charts,
        ))
    }

    /// Opens the live window on `store` with the keyboard on it, as `live_session` does.
    fn open_live_window(
        cx: &mut VisualTestAppContext,
        store: &Entity<Store>,
    ) -> Result<(AnyWindowHandle, Entity<BlankWindow>)> {
        let mut blank_window = None;
        let window = cx.open_offscreen_window(live_size(), |window, cx| {
            let view = cx.new(|cx| BlankWindow::with_store(store.clone(), window, cx));
            blank_window = Some(view.clone());
            view.focus_handle(cx).focus(window, cx);
            cx.new(|_| SceneView(view.into()))
        })?;
        let view = blank_window.expect("the window view is built");
        Ok((window.into(), view))
    }

    /// Waits for the workspace to open and the store to say how the AI stands.
    fn wait_for_live_workspace(cx: &VisualTestAppContext, store: &Entity<Store>) -> Result<()> {
        wait_for_setup(cx, "opening the workspace", |cx| {
            !matches!(store.read(cx).phase(), Phase::Opening)
        })?;
        let phase = cx.read(|cx| store.read(cx).phase().clone());
        if let Phase::Failed(reason) = phase {
            anyhow::bail!("{reason}");
        }
        wait_for_setup(cx, "learning how the AI stands", |cx| {
            store.read(cx).ai().is_some()
        })?;
        Ok(())
    }

    /// Checks that the stand-in AI starts as not installed, with Blank able to install it and
    /// start its sign-in, nothing under way and nothing failed.
    fn check_fresh_stand_in(cx: &VisualTestAppContext, store: &Entity<Store>) -> Result<()> {
        let (ai, setup, setting_up, stopping) = cx.read(|cx| {
            let store = store.read(cx);
            (
                store.ai().cloned(),
                store.setup().clone(),
                store.is_setting_up(),
                store.is_stopping_set_up(),
            )
        });
        let ai =
            ai.ok_or_else(|| anyhow::anyhow!("the store says nothing about how the AI stands"))?;
        if ai.state != AiState::NotInstalled {
            anyhow::bail!("the stand-in AI does not start as not installed");
        }
        if !setup.can_install
            || !setup.can_sign_in
            || setup.step.is_some()
            || setup.failed.is_some()
            || setting_up
            || stopping
        {
            anyhow::bail!(
                "the stand-in AI does not start with Blank able to install it and start its sign-in, with nothing under way and nothing failed"
            );
        }
        Ok(())
    }

    /// Opens Settings with Cmd+comma and waits until it is connected, knows how the AI stands
    /// and no look at it is under way.
    fn open_live_settings(
        cx: &mut VisualTestAppContext,
        window: AnyWindowHandle,
        view: &Entity<BlankWindow>,
    ) -> Result<()> {
        cx.simulate_keystrokes(window, "cmd-,");
        wait_for_setup(cx, "opening Settings with Cmd+comma", |cx| {
            view.read(cx).settings().is_some_and(|settings| {
                let values = settings.read(cx).values();
                values.connected && values.ai.is_some() && !values.checking
            })
        })
    }

    /// Saves a picture of the window into `output_dir` under `name` and notes its size.
    fn save_live_picture(
        cx: &mut VisualTestAppContext,
        window: AnyWindowHandle,
        output_dir: &Path,
        name: &str,
        saved: &mut Saved,
    ) -> Result<()> {
        let image = cx.capture_screenshot(window)?;
        let path = output_dir.join(name);
        image.save(&path)?;
        saved.push((path, image.width(), image.height()));
        Ok(())
    }

    /// The open of a block that points to a list with filters, when it has one.
    fn block_filtered_open(block: &blank_core::Block) -> Option<blank_core::Open> {
        let open = match block {
            blank_core::Block::Number {
                opens: Some(open), ..
            }
            | blank_core::Block::Rows {
                opens: Some(open), ..
            } => open,
            _ => return None,
        };
        match open {
            blank_core::Open::List { filters, .. } if !filters.is_empty() => Some(open.clone()),
            _ => None,
        }
    }

    /// What one of a block's filters says on its chip.
    fn open_filter_words(filter: &blank_core::Filter) -> String {
        if !filter.keep.is_empty() {
            let values: Vec<&str> = filter
                .keep
                .iter()
                .map(|value| if value.is_empty() { "Empty" } else { value })
                .collect();
            return format!("{}: {}", filter.column, values.join(", "));
        }
        match (&filter.from, &filter.to) {
            (Some(from), Some(to)) => format!("{}: {from} to {to}", filter.column),
            (Some(from), None) => format!("{}: from {from}", filter.column),
            (None, Some(to)) => format!("{}: to {to}", filter.column),
            (None, None) => filter.column.clone(),
        }
    }

    /// Follows a block that opens a list with filters, prints the rows before and after
    /// and the chips shown, then removes the chips and finds the list whole again. `None`
    /// when the workspace has no such block.
    fn live_open_with_filters(
        cx: &mut VisualTestAppContext,
        store: &Entity<Store>,
    ) -> Result<Option<String>> {
        let (window, view) = open_live_window(cx, store)?;
        let list_ids: Vec<String> = cx.read(|cx| {
            store
                .read(cx)
                .lists()
                .iter()
                .map(|list| list.id.clone())
                .collect()
        });
        let mut found = None;
        for summary in cx.read(|cx| store.read(cx).page_summaries().to_vec()) {
            let place = Place::Page(summary.id);
            cx.update(|cx| view.update(cx, |view, cx| view.go_to(place.clone(), cx)));
            wait_until(cx, "reading a page for an open with filters", |cx| {
                view.read(cx).page().read(cx).shown_page().is_some()
            })?;
            let open = cx.read(|cx| {
                view.read(cx)
                    .page()
                    .read(cx)
                    .shown_page()
                    .and_then(|page| page.rows.iter().flatten().find_map(block_filtered_open))
            });
            if let Some(open) = open
                && let blank_core::Open::List { list, .. } = &open
                && list_ids.contains(list)
            {
                found = Some((place, summary.name, open));
                break;
            }
        }
        let Some((source, source_name, open)) = found else {
            cx.update_window(window, |_, window, _| window.remove_window())?;
            return Ok(None);
        };
        let blank_core::Open::List {
            list: target,
            filters,
            ..
        } = &open
        else {
            cx.update_window(window, |_, window, _| window.remove_window())?;
            return Ok(None);
        };
        let target_name = cx
            .read(|cx| {
                store
                    .read(cx)
                    .lists()
                    .iter()
                    .find(|list| &list.id == target)
                    .map(|list| list.name.clone())
            })
            .unwrap_or_else(|| target.clone());
        cx.update(|cx| view.update(cx, |view, cx| view.go_to(Place::List(target.clone()), cx)));
        wait_until(
            cx,
            "reading the list before following an open with filters",
            |cx| !view.read(cx).is_reading_list(),
        )?;
        settle(cx);
        let list_view = cx.read(|cx| view.read(cx).list().clone());
        let before = cx.read(|cx| list_view.read(cx).row_count()).unwrap_or(0);
        cx.update(|cx| view.update(cx, |view, cx| view.go_to(source.clone(), cx)));
        wait_until(
            cx,
            "reading the page an open with filters stands on",
            |cx| view.read(cx).page().read(cx).shown_page().is_some(),
        )?;
        cx.update(|cx| view.update(cx, |view, cx| view.open_page_target(open.clone(), cx)));
        wait_until(cx, "the list opened with its filters", |cx| {
            !view.read(cx).is_reading_list() && view.read(cx).list().read(cx).row_count().is_some()
        })?;
        settle(cx);
        let shown = cx.read(|cx| view.read(cx).list().clone());
        let after = cx.read(|cx| shown.read(cx).row_count()).unwrap_or(0);
        let chips: Vec<String> = filters.iter().map(open_filter_words).collect();
        cx.update(|cx| shown.update(cx, |list, cx| list.clear_search_and_filters(cx)));
        wait_until(
            cx,
            "the list whole again after removing its filter chips",
            |cx| !view.read(cx).is_reading_list() && shown.read(cx).row_count() == Some(before),
        )?;
        let whole = cx.read(|cx| shown.read(cx).row_count()).unwrap_or(0);
        cx.update_window(window, |_, window, _| window.remove_window())?;
        Ok(Some(format!(
            "followed \"{source_name}\" to \"{target_name}\": {before} rows before, \
             {after} after with {}; removed {}, {whole} rows again",
            chips.join("; "),
            if chips.len() == 1 {
                "the chip"
            } else {
                "the chips"
            }
        )))
    }

    /// Where a block's chart draws on a page in the live window: left and right content
    /// edges, the top of its row and the block's height.
    fn chart_block_place(page: &blank_core::Page, index: usize) -> Option<(f32, f32, f32, f32)> {
        let height_of = |row: usize, col: usize, block: &blank_core::Block| {
            let fallback = match block {
                blank_core::Block::Chart { .. } => 280.0,
                blank_core::Block::Board { .. } => 420.0,
                blank_core::Block::Calendar { .. } => 700.0,
                _ => 0.0,
            };
            page.layout_of(row, col)
                .and_then(|layout| layout.height_px())
                .unwrap_or(fallback)
        };
        let mut top = 54.0;
        let mut at = 0usize;
        for (row_index, row) in page.rows.iter().enumerate() {
            let row_height = row
                .iter()
                .enumerate()
                .map(|(col, block)| 14.0 + height_of(row_index, col, block) + 18.0)
                .fold(0.0, f32::max);
            if index < at + row.len() {
                let col = index - at;
                let width = (LIVE_WINDOW.0 - SIDEBAR_WIDTH) / row.len() as f32;
                let left = SIDEBAR_WIDTH + width * col as f32;
                let height = height_of(row_index, col, &row[col]);
                return Some((left + 26.0, left + width - 26.0, top, height));
            }
            at += row.len();
            top += row_height;
        }
        None
    }

    /// The point in the middle of the ring part for `label`, on a ring chart drawn in
    /// `bounds` (left, top, width, height), with its own title when `title_inside`.
    fn ring_part_point(
        bounds: (f32, f32, f32, f32),
        title_inside: bool,
        labels: &[String],
        series: &[blank_core::ChartSeries],
        label: usize,
    ) -> Option<(f32, f32)> {
        let (left, top, width, height) = bounds;
        let first = series.first()?;
        let values: Vec<(usize, f64)> = labels
            .iter()
            .enumerate()
            .filter_map(|(index, _)| {
                let value = first.values.get(index)?.as_f64()?;
                (value.is_finite() && value > 0.0).then_some((index, value))
            })
            .collect();
        let total: f64 = values.iter().map(|(_, value)| *value).sum();
        let value = values
            .iter()
            .find(|(index, _)| *index == label)
            .map(|(_, value)| *value)?;
        if total <= 0.0 {
            return None;
        }
        let before: f64 = values
            .iter()
            .take_while(|(index, _)| *index != label)
            .map(|(_, value)| *value)
            .sum();
        let title_bottom = top + if title_inside { 18.0 } else { 0.0 };
        let room_height = (top + height - title_bottom).max(0.0);
        let stacked = width < 360.0;
        let key_height = values.len() as f32 * 16.0;
        let diameter = if stacked {
            (room_height - key_height - 12.0)
                .min(200.0)
                .min(width)
                .max(0.0)
        } else {
            room_height.min(200.0).min(width).max(0.0)
        };
        let group_height = if stacked {
            diameter + 12.0 + key_height
        } else {
            diameter.max(key_height)
        };
        let group_top = title_bottom + ((room_height - group_height) * 0.5).max(0.0);
        let ring_top = if stacked {
            group_top
        } else {
            group_top + (group_height - diameter) * 0.5
        };
        let center_x = if stacked {
            left + width * 0.5
        } else {
            left + diameter * 0.5
        };
        let center_y = ring_top + diameter * 0.5;
        let outer = diameter * 0.5;
        let band = (diameter / 6.0).max(14.0).min(outer);
        let radius = (outer - band * 0.5).max(0.0);
        if radius <= 0.0 {
            return None;
        }
        let angle = ((before + value * 0.5) / total) as f32 * std::f32::consts::TAU;
        Some((
            center_x + radius * angle.sin(),
            center_y - radius * angle.cos(),
        ))
    }

    /// The point in the middle of the sideways bar row for `label`, on a sideways bar
    /// chart drawn in `bounds` (left, top, width, height).
    fn sideways_row_point(
        bounds: (f32, f32, f32, f32),
        title_inside: bool,
        series_count: usize,
        labels_count: usize,
        label: usize,
    ) -> Option<(f32, f32)> {
        let (left, top, width, height) = bounds;
        let header = if title_inside {
            18.0
        } else if series_count > 1 {
            16.0
        } else {
            0.0
        };
        let plot_top = top + header + 12.0;
        let plot_bottom = top + height - 22.0;
        if plot_bottom <= plot_top || labels_count == 0 || label >= labels_count {
            return None;
        }
        let row_height = (plot_bottom - plot_top) / labels_count as f32;
        Some((
            left + width * 0.5,
            plot_top + row_height * (label as f32 + 0.5),
        ))
    }

    /// Clicks the second period of a chart and a label that opens a list, on pages that
    /// have them. Empty when the workspace has no such chart.
    fn live_page_charts(
        cx: &mut VisualTestAppContext,
        store: &Entity<Store>,
    ) -> Result<Vec<String>> {
        let (window, view) = open_live_window(cx, store)?;
        let mut lines = Vec::new();
        let lists: Vec<(String, String)> = cx.read(|cx| {
            store
                .read(cx)
                .lists()
                .iter()
                .map(|list| (list.id.clone(), list.name.clone()))
                .collect()
        });
        let summaries = cx.read(|cx| store.read(cx).page_summaries().to_vec());
        for summary in summaries {
            let place = Place::Page(summary.id.clone());
            cx.update(|cx| view.update(cx, |view, cx| view.go_to(place.clone(), cx)));
            wait_until(cx, "reading a page for its charts", |cx| {
                view.read(cx).page().read(cx).shown_page().is_some()
            })?;
            settle(cx);
            let page = cx
                .read(|cx| view.read(cx).page().read(cx).shown_page().cloned())
                .ok_or_else(|| anyhow::anyhow!("the page was not shown"))?;
            let blocks: Vec<&blank_core::Block> = page.rows.iter().flatten().collect();
            let periods_at = blocks.iter().position(|block| {
                matches!(block, blank_core::Block::Chart { periods, .. } if periods.len() >= 2)
            });
            let opens_at = blocks.iter().position(|block| {
                matches!(block, blank_core::Block::Chart { opens_each, .. } if opens_each
                    .iter()
                    .flatten()
                    .any(|open| matches!(open, blank_core::Open::List { list, .. } if lists.iter().any(|(id, _)| id == list))))
            });
            let sideways_at = blocks.iter().position(|block| {
                matches!(
                    block,
                    blank_core::Block::Chart {
                        shape: blank_core::ChartShape::Bar,
                        sideways: true,
                        opens_each,
                        ..
                    } if opens_each.iter().flatten().any(|open| matches!(
                        open,
                        blank_core::Open::List { list, .. }
                            if lists.iter().any(|(id, _)| id == list)
                    ))
                )
            });
            if let Some(index) = periods_at
                && let Some((_, right, top, _)) = chart_block_place(&page, index)
                && let blank_core::Block::Chart { title, periods, .. } = blocks[index]
                && let Some(second) = periods.get(1).map(|period| period.name.clone())
            {
                cx.simulate_click(
                    window,
                    point(px(right - 36.0), px(top + 14.0 + 12.0)),
                    Modifiers::default(),
                );
                wait_until(cx, "the chart's second period to be chosen", |cx| {
                    view.read(cx).page().read(cx).chosen_period_for_scene(index)
                        == Some(second.clone())
                })?;
                settle(cx);
                lines.push(format!("clicked \"{second}\" on \"{title}\""));
            }
            if let Some(index) = sideways_at
                && let Some((left, right, top, height)) = chart_block_place(&page, index)
                && let blank_core::Block::Chart {
                    title,
                    labels,
                    series,
                    opens,
                    opens_each,
                    periods,
                    ..
                } = blocks[index]
            {
                let Some(label) = opens_each.iter().position(|entry| {
                    matches!(entry, Some(blank_core::Open::List { list, .. }) if lists.iter().any(|(id, _)| id == list))
                }) else {
                    continue;
                };
                let Some(blank_core::Open::List { list, .. }) = opens_each[label].as_ref() else {
                    continue;
                };
                let (list_id, list_name) = lists
                    .iter()
                    .find(|(id, _)| id == list)
                    .cloned()
                    .unwrap_or_else(|| (list.clone(), list.clone()));
                let page_title = periods.len() >= 2 || opens.is_some();
                let top = top + 14.0 + if page_title { 24.0 } else { 0.0 };
                let height = height - if page_title { 24.0 } else { 0.0 };
                let title_inside = !page_title;
                let (x, y) = sideways_row_point(
                    (left, top, right - left, height),
                    title_inside,
                    series.len(),
                    labels.len(),
                    label,
                )
                .ok_or_else(|| anyhow::anyhow!("the sideways chart has no row for \"{label}\""))?;
                cx.simulate_click(window, point(px(x), px(y)), Modifiers::default());
                wait_until(cx, "the list a sideways chart row opens", |cx| {
                    let shown = view.read(cx);
                    let list = shown.list().read(cx);
                    shown.page().read(cx).shown_page().is_none()
                        && !shown.is_reading_list()
                        && list.list_id() == Some(list_id.as_str())
                        && list.row_count().is_some()
                })?;
                settle(cx);
                let rows = cx
                    .read(|cx| view.read(cx).list().read(cx).row_count())
                    .unwrap_or(0);
                let label_text = labels.get(label).cloned().unwrap_or_default();
                lines.push(format!(
                    "clicked row \"{label_text}\" on \"{title}\": opened \"{list_name}\", {rows} rows"
                ));
                cx.update(|cx| view.update(cx, |view, cx| view.go_to(place.clone(), cx)));
                wait_until(cx, "the page shown again for its other chart", |cx| {
                    view.read(cx).page().read(cx).shown_page().is_some()
                })?;
                settle(cx);
            }
            if let Some(index) = opens_at
                && let Some((left, right, top, height)) = chart_block_place(&page, index)
                && let blank_core::Block::Chart {
                    title,
                    shape,
                    labels,
                    series,
                    opens,
                    opens_each,
                    periods,
                    ..
                } = blocks[index]
            {
                let entries = if periods_at == Some(index) && periods.len() >= 2 {
                    &periods[1].opens_each
                } else {
                    opens_each
                };
                let Some(label) = entries.iter().position(Option::is_some) else {
                    continue;
                };
                let Some(open) = entries[label].clone() else {
                    continue;
                };
                let (list_id, list_name) = match &open {
                    blank_core::Open::List { list, .. } => lists
                        .iter()
                        .find(|(id, _)| id == list)
                        .cloned()
                        .unwrap_or_else(|| (list.clone(), list.clone())),
                    _ => continue,
                };
                let content_top = 110.0;
                let header = if periods.len() >= 2 { 28.0 } else { 18.0 };
                let plot_top = content_top + header + 12.0;
                let plot_bottom = content_top + 280.0 - 22.0;
                let count = labels.len().max(1) as f32;
                let series_count = series.len().max(1) as f32;
                let axis = 22.0;
                let plot_left = left + axis;
                let plot_width = (right - plot_left).max(1.0);
                let slots = 1.5 * count - 0.5;
                let pair_gap = if series_count > 1.0 { 2.0 } else { 0.0 };
                let fit_bar = (plot_width / slots - pair_gap * (series_count - 1.0)) / series_count;
                let bar_width = if fit_bar >= 1.0 {
                    fit_bar.min(24.0)
                } else {
                    1.0
                };
                let group_width = bar_width * series_count + pair_gap * (series_count - 1.0);
                let step = group_width * 1.5;
                let total = group_width + step * (count - 1.0);
                let x = if matches!(shape, blank_core::ChartShape::Bar) {
                    plot_left + (plot_width - total) / 2.0 + group_width / 2.0 + step * label as f32
                } else {
                    (left + right) / 2.0
                };
                let label_text = labels.get(label).cloned().unwrap_or_default();
                let (mut x, mut y) = (x, (plot_top + plot_bottom) / 2.0);
                if matches!(shape, blank_core::ChartShape::Ring) {
                    let title_inside = periods.len() < 2 && opens.is_none();
                    (x, y) = ring_part_point(
                        (left, top + 14.0, right - left, height),
                        title_inside,
                        labels,
                        series,
                        label,
                    )
                    .ok_or_else(|| anyhow::anyhow!("the ring has no part for \"{label_text}\""))?;
                }
                cx.simulate_click(window, point(px(x), px(y)), Modifiers::default());
                wait_until(cx, "the list a chart label opens", |cx| {
                    let shown = view.read(cx);
                    let list = shown.list().read(cx);
                    shown.page().read(cx).shown_page().is_none()
                        && !shown.is_reading_list()
                        && list.list_id() == Some(list_id.as_str())
                        && list.row_count().is_some()
                })?;
                settle(cx);
                let rows = cx
                    .read(|cx| view.read(cx).list().read(cx).row_count())
                    .unwrap_or(0);
                lines.push(format!(
                    "clicked \"{label_text}\" on \"{title}\": opened \"{list_name}\", {rows} rows"
                ));
            }
        }
        cx.update_window(window, |_, window, _| window.remove_window())?;
        Ok(lines)
    }

    /// What one of the set-up sessions saved and how the AI stood at its end.
    struct SetupOutcome {
        /// The pictures the session saved.
        saved: Saved,
        /// How the AI stood at the end of the session, as `ai_line` says it.
        ai: String,
    }

    /// Sets a fresh stand-in AI up through Settings and follows it until it stands as ready.
    fn live_set_up_through(
        cx: &mut VisualTestAppContext,
        store: &Entity<Store>,
        output_dir: &Path,
    ) -> Result<SetupOutcome> {
        let (window, view) = open_live_window(cx, store)?;
        let mut saved = Vec::new();

        wait_for_live_workspace(cx, store)?;
        check_fresh_stand_in(cx, store)?;

        open_live_settings(cx, window, &view)?;
        settle(cx);
        save_live_picture(cx, window, output_dir, "live-set-up-light.png", &mut saved)?;

        cx.simulate_click(
            window,
            point(px(SET_UP_CLICK.0), px(SET_UP_CLICK.1)),
            Modifiers::default(),
        );
        let started = cx.read(|cx| {
            let store = store.read(cx);
            store.is_setting_up() || store.setup().step.is_some()
        });
        if !started {
            anyhow::bail!("the click on Set up did not start a set-up");
        }
        wait_for_setup(
            cx,
            "the stand-in AI standing as ready with nothing under way",
            |cx| {
                let store = store.read(cx);
                let ready = store.ai().is_some_and(|ai| ai.state == AiState::Ready);
                let setup = store.setup();
                ready
                    && setup.step.is_none()
                    && setup.failed.is_none()
                    && !store.is_setting_up()
                    && !store.is_stopping_set_up()
            },
        )?;
        settle(cx);
        save_live_picture(
            cx,
            window,
            output_dir,
            "live-set-up-ready-light.png",
            &mut saved,
        )?;

        next_frame(cx, window)?;
        cx.simulate_keystrokes(window, "escape");
        wait_for_setup(cx, "closing Settings with Escape", |cx| {
            view.read(cx).settings().is_none()
        })?;
        settle(cx);
        cx.update_window(window, |_, window, _| window.remove_window())?;

        let ai = store_ai_line(cx, store)?;
        Ok(SetupOutcome { saved, ai })
    }

    /// Sets a fresh stand-in AI up through Settings while its sign-in waits, then stops the
    /// set-up with Cancel and checks that it did not fail.
    fn live_set_up_cancel(
        cx: &mut VisualTestAppContext,
        store: &Entity<Store>,
        output_dir: &Path,
    ) -> Result<SetupOutcome> {
        let (window, view) = open_live_window(cx, store)?;
        let mut saved = Vec::new();

        wait_for_live_workspace(cx, store)?;
        check_fresh_stand_in(cx, store)?;

        open_live_settings(cx, window, &view)?;
        settle(cx);

        cx.simulate_click(
            window,
            point(px(SET_UP_CLICK.0), px(SET_UP_CLICK.1)),
            Modifiers::default(),
        );
        let started = cx.read(|cx| {
            let store = store.read(cx);
            store.is_setting_up() || store.setup().step.is_some()
        });
        if !started {
            anyhow::bail!("the click on Set up did not start a set-up");
        }
        wait_for_setup(
            cx,
            "signing in being under way in Settings with no ask to start under way",
            |cx| {
                view.read(cx).settings().is_some_and(|settings| {
                    let values = settings.read(cx).values();
                    values.setup == Some(SetupStep::SigningIn)
                        && !values.starting
                        && !store.read(cx).is_setting_up()
                })
            },
        )?;
        let ai = cx.read(|cx| store.read(cx).ai().cloned()).ok_or_else(|| {
            anyhow::anyhow!("the store says nothing about how the AI stands while signing in")
        })?;
        if ai.state != AiState::NotSignedIn {
            anyhow::bail!(
                "the stand-in AI does not stand as not signed in once its sign-in starts"
            );
        }
        settle(cx);
        save_live_picture(
            cx,
            window,
            output_dir,
            "live-set-up-signing-in-light.png",
            &mut saved,
        )?;

        cx.simulate_click(
            window,
            point(px(CANCEL_CLICK.0), px(CANCEL_CLICK.1)),
            Modifiers::default(),
        );
        let stopping = cx.read(|cx| {
            let store = store.read(cx);
            store.is_stopping_set_up() || store.setup().step.is_none()
        });
        if !stopping {
            anyhow::bail!("the click on Cancel did not ask to stop the set-up");
        }
        wait_for_setup(
            cx,
            "the stopped set-up ending with the stand-in AI not signed in and nothing failed",
            |cx| {
                let store = store.read(cx);
                let not_signed_in = store
                    .ai()
                    .is_some_and(|ai| ai.state == AiState::NotSignedIn);
                let setup = store.setup();
                not_signed_in
                    && setup.step.is_none()
                    && setup.failed.is_none()
                    && !store.is_setting_up()
                    && !store.is_stopping_set_up()
            },
        )?;
        settle(cx);
        save_live_picture(
            cx,
            window,
            output_dir,
            "live-set-up-cancelled-light.png",
            &mut saved,
        )?;

        next_frame(cx, window)?;
        cx.simulate_keystrokes(window, "escape");
        wait_for_setup(cx, "closing Settings with Escape", |cx| {
            view.read(cx).settings().is_none()
        })?;
        settle(cx);
        cx.update_window(window, |_, window, _| window.remove_window())?;

        let ai = store_ai_line(cx, store)?;
        Ok(SetupOutcome { saved, ai })
    }

    /// What the first-run session saved and what it found.
    struct FirstRunOutcome {
        /// The pictures the session saved.
        saved: Saved,
        /// How the connected AI stood, as `ai_line` says it.
        connected: String,
        /// How many prepared rows the ready screen showed.
        prepared: usize,
        /// The names in the top bar after approval, joined by a comma and a space.
        lists: String,
    }

    /// How many rows the first-run ready screen shows for the rows that ask for a decision:
    /// one for each line of a row's proof, or one for the row itself.
    fn prepared_rows_on_ready_screen(store: &Store) -> usize {
        let mut asking: Vec<&TodayItem> = store.today().iter().filter(|item| item.asks()).collect();
        asking.sort_by_key(|item| item.id);
        asking
            .iter()
            .map(
                |item| match item.proof.as_ref().filter(|proof| !proof.lines.is_empty()) {
                    Some(proof) => proof.lines.len(),
                    None => 1,
                },
            )
            .sum()
    }

    /// Goes through the whole first run with a stand-in AI: connects it, describes the
    /// business and approves what the AI built.
    fn live_first_run(
        cx: &mut VisualTestAppContext,
        store: &Entity<Store>,
        output_dir: &Path,
    ) -> Result<FirstRunOutcome> {
        let (window, _view) = open_live_window(cx, store)?;
        let result = (|| -> Result<FirstRunOutcome> {
            let mut saved = Vec::new();

            wait_for_live_workspace(cx, store)?;
            wait_for_setup(
                cx,
                "the first-run screen offering both stand-ins to choose from",
                |cx| {
                    let store = store.read(cx);
                    let ai = store.ai();
                    let setup = store.setup();
                    store.first_run() == Some(FirstRunStep::Connect)
                        && store.chosen_ai() == Some(LIVE_FRESH_AI)
                        && store.ais().len() == 2
                        && store
                            .ais()
                            .iter()
                            .all(|standing| standing.state != AiState::Unknown)
                        && ai.is_some_and(|ai| {
                            ai.name == "Stand-in" && ai.state == AiState::NotInstalled
                        })
                        && setup.can_install
                        && setup.can_sign_in
                        && setup.step.is_none()
                        && setup.failed.is_none()
                        && !store.is_setting_up()
                        && !store.is_stopping_set_up()
                },
            )?;
            check_fresh_stand_in(cx, store)?;
            settle(cx);
            save_live_picture(
                cx,
                window,
                output_dir,
                "live-first-run-connect-light.png",
                &mut saved,
            )?;

            cx.simulate_click(
                window,
                point(
                    px(FIRST_RUN_FIRST_ROW_CLICK.0),
                    px(FIRST_RUN_FIRST_ROW_CLICK.1),
                ),
                Modifiers::default(),
            );
            let chosen_file = output_dir.join(FIRST_RUN_WORKSPACE).join("ai.json");
            wait_for_setup(cx, "picking the stand-in AI that is not installed", |cx| {
                let store = store.read(cx);
                store.chosen_ai() == Some(LIVE_FRESH_AI)
                    && store.first_run() == Some(FirstRunStep::Connect)
                    && !store.is_picking_ai()
                    && chosen_file.exists()
                    && store
                        .ai()
                        .is_some_and(|ai| ai.state == AiState::NotInstalled)
            })?;
            settle(cx);

            cx.simulate_click(
                window,
                point(px(FIRST_RUN_CONNECT_CLICK.0), px(FIRST_RUN_CONNECT_CLICK.1)),
                Modifiers::default(),
            );
            wait_for_setup(
                cx,
                "the click on Connect Stand-in to start a set-up",
                |cx| {
                    let store = store.read(cx);
                    store.is_setting_up() || store.setup().step.is_some()
                },
            )?;
            wait_for_setup(
                cx,
                "the stand-in AI connected and the first run asking for the business",
                |cx| {
                    let store = store.read(cx);
                    let ready = store.ai().is_some_and(|ai| ai.state == AiState::Ready);
                    let setup = store.setup();
                    store.first_run() == Some(FirstRunStep::Describe)
                        && ready
                        && setup.step.is_none()
                        && setup.failed.is_none()
                        && !store.is_setting_up()
                        && !store.is_stopping_set_up()
                },
            )?;
            let connected = store_ai_line(cx, store)?;
            if connected != "Stand-in: ready" {
                anyhow::bail!(
                    "expected the connected AI to be \"Stand-in: ready\", but it was \"{connected}\""
                );
            }
            settle(cx);
            save_live_picture(
                cx,
                window,
                output_dir,
                "live-first-run-describe-light.png",
                &mut saved,
            )?;

            type_in_bar(cx, window, FIRST_RUN_DESCRIBE, false);
            wait_for_setup(
                cx,
                "the first run ready to approve what was prepared",
                |cx| {
                    let store = store.read(cx);
                    store.first_run() == Some(FirstRunStep::Ready) && !store.is_busy()
                },
            )?;
            settle(cx);
            let prepared = cx.read(|cx| prepared_rows_on_ready_screen(store.read(cx)));
            if prepared != 2 {
                anyhow::bail!(
                    "the ready screen showed {prepared} prepared rows, not the card's 2 lines"
                );
            }
            save_live_picture(
                cx,
                window,
                output_dir,
                "live-first-run-ready-light.png",
                &mut saved,
            )?;

            cx.simulate_click(
                window,
                point(px(FIRST_RUN_APPROVE_CLICK.0), px(FIRST_RUN_APPROVE_CLICK.1)),
                Modifiers::default(),
            );
            wait_for_setup(
                cx,
                "approving the first run and the workspace opening on Today",
                |cx| {
                    let store = store.read(cx);
                    let named = store
                        .lists()
                        .iter()
                        .any(|list| list.name == FIRST_RUN_LIST_NAME);
                    store.first_run().is_none() && store.lists().len() == 1 && named
                },
            )?;
            settle(cx);
            save_live_picture(
                cx,
                window,
                output_dir,
                "live-first-run-today-light.png",
                &mut saved,
            )?;
            let lists = cx.read(|cx| {
                store
                    .read(cx)
                    .lists()
                    .iter()
                    .map(|list| list.name.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            });

            Ok(FirstRunOutcome {
                saved,
                connected,
                prepared,
                lists,
            })
        })();
        cx.update_window(window, |_, window, _| window.remove_window())?;
        result
    }

    /// How the AI stands now, as one line says it from `ai_line` and what the store says.
    fn store_ai_line(cx: &VisualTestAppContext, store: &Entity<Store>) -> Result<String> {
        let ai = cx
            .read(|cx| store.read(cx).ai().cloned())
            .ok_or_else(|| anyhow::anyhow!("the store says nothing about how the AI stands"))?;
        Ok(ai_line(&ai.name, ai.state, ai.version.as_deref()))
    }

    /// How the AI stands as one line says it: `Claude Code: ready, version 2.1.348`, or the
    /// state in words, without a version when there is none.
    fn ai_line(name: &str, state: AiState, version: Option<&str>) -> String {
        let state = match state {
            AiState::Ready => "ready",
            AiState::NotSignedIn => "not signed in",
            AiState::NotInstalled => "not installed",
            AiState::Unknown => "unknown",
        };
        match version {
            Some(version) if !version.is_empty() => {
                format!("{name}: {state}, version {version}")
            }
            _ => format!("{name}: {state}"),
        }
    }

    /// How the AI stands as one line says it.
    fn standing_line(ai: &AiStanding) -> String {
        ai_line(&ai.name, ai.state, ai.version.as_deref())
    }

    pub fn run_live(folder: PathBuf, output_dir: PathBuf) -> Result<()> {
        std::fs::create_dir_all(&output_dir)?;

        let mut cx = VisualTestAppContext::new(gpui_platform::current_platform(false));
        // The server's answers arrive from a thread of their own, and the test scheduler
        // would otherwise record each one as an error.
        cx.background_executor.allow_parking();
        cx.update(|cx| {
            // Pictures show every turning ring at its start and let the offscreen window settle.
            cx.set_reduce_motion(true);
            blank_ui::load_fonts(cx)?;
            bind_default_keys(cx);
            blank_ui::bind_text_input_keys(cx);
            blank_ui::bind_row_menu_keys(cx);
            blank_ui::bind_sidebar_keys(cx);
            blank_ui::bind_control_keys(cx);
            blank_ui::bind_field_keys(cx);
            blank::board_view::bind_board_keys(cx);
            blank::calendar_view::bind_calendar_keys(cx);
            blank::mail_thread_text::bind_mail_text_keys(cx);
            Ok::<(), anyhow::Error>(())
        })?;
        cx.update(|cx| cx.set_global(Theme::for_mode(ThemeMode::Light)));

        let store = cx.update(|cx| {
            Store::open_with_agent(Some(folder.clone()), Some(LIVE_AI.to_string()), cx)
        });

        let result = live_session(&mut cx, &store, &output_dir);
        cx.update(|cx| store.update(cx, |store, _| store.close()));
        let (
            saved,
            decided,
            sheets,
            process,
            keys,
            pages,
            asides,
            bar,
            ai,
            looked_again,
            settings,
            settings_closed,
            hand,
            board,
            calendar,
            timeline,
            open_filters,
            page_charts,
        ) = result?;

        let phase = cx.read(|cx| store.read(cx).phase().clone());
        if let Phase::Failed(reason) = phase {
            anyhow::bail!("{reason}");
        }

        let store = cx.update(|cx| {
            Store::open_with_agent(Some(folder.clone()), Some(LIVE_FRESH_AI.to_string()), cx)
        });
        let through = live_set_up_through(&mut cx, &store, &output_dir);
        cx.update(|cx| store.update(cx, |store, _| store.close()));
        let through = through?;
        let SetupOutcome {
            saved: through_saved,
            ai: through_ai,
        } = through;

        let store = cx.update(|cx| {
            Store::open_with_agent(
                Some(folder.clone()),
                Some(LIVE_SIGN_IN_WAITS_AI.to_string()),
                cx,
            )
        });
        let cancel = live_set_up_cancel(&mut cx, &store, &output_dir);
        cx.update(|cx| store.update(cx, |store, _| store.close()));
        let cancel = cancel?;
        let SetupOutcome {
            saved: cancel_saved,
            ai: cancel_ai,
        } = cancel;

        let first_run_workspace = output_dir.join(FIRST_RUN_WORKSPACE);
        if first_run_workspace.exists() {
            std::fs::remove_dir_all(&first_run_workspace)?;
        }
        std::fs::create_dir_all(&first_run_workspace)?;
        let store = cx.update(|cx| {
            Store::open_with_offered(
                Some(first_run_workspace.clone()),
                Some(vec![LIVE_FRESH_AI.to_string(), LIVE_AI.to_string()]),
                cx,
            )
        });
        let first_run = live_first_run(&mut cx, &store, &output_dir);
        cx.update(|cx| store.update(cx, |store, _| store.close()));
        if first_run_workspace.exists() {
            std::fs::remove_dir_all(&first_run_workspace)?;
        }
        let first_run = first_run?;
        let FirstRunOutcome {
            saved: first_run_saved,
            connected,
            prepared,
            lists,
        } = first_run;

        for (path, width, height) in saved {
            println!("{} {}x{}", path.display(), width, height);
        }
        for (path, width, height) in through_saved {
            println!("{} {}x{}", path.display(), width, height);
        }
        for (path, width, height) in cancel_saved {
            println!("{} {}x{}", path.display(), width, height);
        }
        for (path, width, height) in first_run_saved {
            println!("{} {}x{}", path.display(), width, height);
        }
        if let Some(name) = decided {
            println!("approved and undid: {name}");
        }
        println!("sheets opened: {}", sheets.join(", "));
        if let Some(process) = process {
            println!("process chosen: {process}");
        }
        if let Some(keys) = keys {
            println!("keys: {keys}");
        }
        if !asides.is_empty() {
            println!("beside the titles: {}", asides.join(", "));
        }
        println!("bar: stopped with Escape");
        println!("bar: answered: {}", bar.answered);
        println!("bar: failed: {}", bar.failed);
        match bar.told {
            Some(name) => println!("bar: told the AI the marked row of {name}"),
            None => println!("bar: no row to mark"),
        }
        println!("ai: {ai}");
        println!("ai: looked again: {looked_again}");
        println!("settings: {settings}");
        println!("settings: {settings_closed}");
        println!("set-up: went through: {through_ai}");
        println!("set-up: cancelled while waiting for the sign-in: {cancel_ai}");
        println!("first run: connected: {connected}");
        println!("first run: prepared: {prepared}");
        println!("first run: approved: lists: {lists}");
        println!("hand change: {}", hand.saved);
        println!("hand change: {}", hand.taken_back);
        println!("hand change: {}", hand.added);
        println!("hand change: {}", hand.deleted);
        println!("page: {}", hand.moved);
        println!("page: {}", hand.dragged);
        println!("page: {}", hand.action);
        if let Some(line) = board.opened {
            println!("list board: {line}");
        }
        if let Some(line) = board.counted {
            println!("list board: {line}");
        }
        if let Some(line) = board.moved {
            println!("list board: {line}");
        }
        if let Some(line) = board.taken_back {
            println!("list board: {line}");
        }
        if let Some(line) = board.dragged {
            println!("list board: {line}");
        }
        if let Some(line) = board.listed {
            println!("list board: {line}");
        }
        if let Some(line) = board.reopened {
            println!("list board: {line}");
        }
        if let Some(line) = calendar.opened {
            println!("list calendar: {line}");
        }
        if let Some(line) = calendar.added {
            println!("list calendar: {line}");
        }
        if let Some(line) = calendar.deleted {
            println!("list calendar: {line}");
        }
        if let Some(line) = calendar.dragged {
            println!("list calendar: {line}");
        }
        if let Some(line) = calendar.turned {
            println!("list calendar: {line}");
        }
        if let Some(line) = calendar.counted {
            println!("list calendar: {line}");
        }
        if let Some(line) = calendar.week {
            println!("list calendar: {line}");
        }
        if let Some(line) = calendar.week_added {
            println!("list calendar: {line}");
        }
        if let Some(line) = calendar.week_deleted {
            println!("list calendar: {line}");
        }
        if let Some(line) = calendar.week_moved {
            println!("list calendar: {line}");
        }
        if let Some(line) = calendar.week_stretched {
            println!("list calendar: {line}");
        }
        if let Some(line) = calendar.week_turned {
            println!("list calendar: {line}");
        }
        if let Some(line) = calendar.month_back {
            println!("list calendar: {line}");
        }
        if let Some(line) = calendar.listed {
            println!("list calendar: {line}");
        }
        if let Some(line) = timeline.opened {
            println!("list timeline: {line}");
        }
        if let Some(line) = timeline.moved {
            println!("list timeline: {line}");
        }
        if let Some(line) = timeline.moved_back {
            println!("list timeline: {line}");
        }
        if let Some(line) = timeline.stretched {
            println!("list timeline: {line}");
        }
        if let Some(line) = timeline.stretched_back {
            println!("list timeline: {line}");
        }
        if let Some(line) = timeline.scaled {
            println!("list timeline: {line}");
        }
        if let Some(line) = timeline.linked {
            println!("list timeline: {line}");
        }
        if let Some(line) = timeline.linked_back {
            println!("list timeline: {line}");
        }
        if let Some(line) = timeline.unlinked {
            println!("list timeline: {line}");
        }
        if let Some(line) = timeline.unlinked_back {
            println!("list timeline: {line}");
        }
        if let Some(line) = timeline.listed {
            println!("list timeline: {line}");
        }
        if let Some(line) = open_filters {
            println!("open filters: {line}");
        }
        for line in page_charts {
            println!("page chart: {line}");
        }
        for line in pages {
            println!("list pages: {line}");
        }

        Ok(())
    }

    /// The moment the Cloud settings pictures are taken at.
    fn c11_now() -> i64 {
        blank::cloud_time::parse_time("2026-12-26T10:00:00Z").unwrap()
    }

    /// One person with a seat in the Cloud settings pictures.
    fn c11_person(
        id: &str,
        email: &str,
        name: Option<&str>,
        state: blank_client::PersonState,
    ) -> blank_client::Person {
        blank_client::Person {
            id: id.to_string(),
            email: email.to_string(),
            name: name.map(str::to_string),
            state,
        }
    }

    /// The ordinary Cloud business the pictures show: three seats, two used.
    fn c11_snapshot() -> blank::settings_cloud::CloudSettingsView {
        blank::settings_cloud::CloudSettingsView {
            on_cloud: true,
            is_owner: true,
            plan: Some(blank_client::Plan {
                seats: 3,
                next_seats: None,
                used: 2,
                month: 7300,
                currency: "usd".to_string(),
                next_payment: Some("2026-01-26T10:00:00Z".to_string()),
                ends: false,
            }),
            plan_failed: false,
            people: Some(blank_client::People {
                seats: 3,
                people: vec![
                    c11_person(
                        "p_1",
                        "alex@example.com",
                        Some("Alex Morgan"),
                        blank_client::PersonState::Owner,
                    ),
                    c11_person(
                        "p_2",
                        "sam@example.com",
                        Some("Sam Carter"),
                        blank_client::PersonState::Here,
                    ),
                ],
            }),
            prices: Some(blank::plan::Prices {
                open: true,
                base: 4900,
                seat: 1200,
                included: 1,
            }),
            backups: Some(blank_protocol::BackupsState {
                hour: None,
                last: Some("2026-12-26T02:00:00Z".to_string()),
            }),
            time_zone: Some("UTC".to_string()),
            export: blank::settings_cloud::ExportState::Idle,
            outcome: None,
            invite_busy: false,
        }
    }

    /// A window with Settings open on Cloud in `snapshot`, using the stand-in `standing`
    /// and showing `part`.
    fn c11_window_on(
        window: &mut Window,
        cx: &mut App,
        snapshot: blank::settings_cloud::CloudSettingsView,
        standing: AiStanding,
        part: SettingsPart,
    ) -> (Entity<BlankWindow>, Entity<SettingsView>) {
        let view = blank_window_standing(standing.clone(), window, cx);
        open_window_settings(&view, &standing, cx);
        let settings = view.read(cx).settings().cloned().expect("Settings is open");
        let mut values = settings.read(cx).values().clone();
        values.account = Some(AccountDetails {
            email: Some("alex@example.com".to_string()),
            name: Some("Alex Morgan".to_string()),
        });
        let now = c11_now();
        settings.update(cx, |settings, cx| {
            settings.show(values, cx);
            settings.preview_cloud(snapshot, now, cx);
            settings.open_on(part, cx);
        });
        (view, settings)
    }

    /// A window with Settings open on Cloud in `snapshot`, showing the Plan part.
    fn c11_window(
        window: &mut Window,
        cx: &mut App,
        snapshot: blank::settings_cloud::CloudSettingsView,
        standing: AiStanding,
    ) -> (Entity<BlankWindow>, Entity<SettingsView>) {
        c11_window_on(window, cx, snapshot, standing, SettingsPart::Plan)
    }

    fn c11_cloud_settings(window: &mut Window, cx: &mut App) -> AnyView {
        c11_window_on(
            window,
            cx,
            c11_snapshot(),
            claude_ready(),
            SettingsPart::Account,
        )
        .0
        .into()
    }

    fn c11_cloud_email(window: &mut Window, cx: &mut App) -> AnyView {
        let (view, settings) = c11_window_on(
            window,
            cx,
            c11_snapshot(),
            claude_ready(),
            SettingsPart::Email,
        );
        settings.update(cx, |settings, cx| {
            settings.show_mail(Some(sample_mailbox(MailStanding::Connected)), cx);
        });
        view.into()
    }

    fn c11_cloud_look(window: &mut Window, cx: &mut App) -> AnyView {
        c11_window_on(
            window,
            cx,
            c11_snapshot(),
            claude_ready(),
            SettingsPart::Look,
        )
        .0
        .into()
    }

    fn c11_cloud_about(window: &mut Window, cx: &mut App) -> AnyView {
        c11_window_on(
            window,
            cx,
            c11_snapshot(),
            claude_ready(),
            SettingsPart::About,
        )
        .0
        .into()
    }

    fn c11_cloud_backup_auto(window: &mut Window, cx: &mut App) -> AnyView {
        let (view, settings) = c11_window_on(
            window,
            cx,
            c11_snapshot(),
            claude_ready(),
            SettingsPart::Data,
        );
        settings.update(cx, |settings, cx| settings.preview_backup_form(None, cx));
        view.into()
    }

    fn c11_cloud_backup_own(window: &mut Window, cx: &mut App) -> AnyView {
        let (view, settings) = c11_window_on(
            window,
            cx,
            c11_snapshot(),
            claude_ready(),
            SettingsPart::Data,
        );
        settings.update(cx, |settings, cx| {
            settings.preview_backup_form(Some(22), cx);
        });
        view.into()
    }

    fn c11_cloud_invite(window: &mut Window, cx: &mut App) -> AnyView {
        let (view, settings) = c11_window_on(
            window,
            cx,
            c11_snapshot(),
            claude_ready(),
            SettingsPart::People,
        );
        settings.update(cx, |settings, cx| {
            settings.preview_invite_form("jo@example.com", None, window, cx);
        });
        view.into()
    }

    fn c11_cloud_invite_full(window: &mut Window, cx: &mut App) -> AnyView {
        let mut snapshot = c11_snapshot();
        if let Some(plan) = &mut snapshot.plan {
            plan.used = 3;
        }
        if let Some(people) = &mut snapshot.people {
            people.people.push(c11_person(
                "p_3",
                "jo@example.com",
                None,
                blank_client::PersonState::Invited,
            ));
        }
        let (view, settings) =
            c11_window_on(window, cx, snapshot, claude_ready(), SettingsPart::People);
        settings.update(cx, |settings, cx| {
            settings.preview_invite_form("jo@example.com", None, window, cx);
        });
        view.into()
    }

    fn c11_teammate_snapshot() -> blank::settings_cloud::CloudSettingsView {
        let mut snapshot = c11_snapshot();
        snapshot.is_owner = false;
        snapshot.plan = None;
        snapshot.people = None;
        snapshot.backups = None;
        snapshot.prices = None;
        snapshot
    }

    fn c11_cloud_teammate(window: &mut Window, cx: &mut App) -> AnyView {
        c11_window_on(
            window,
            cx,
            c11_teammate_snapshot(),
            claude_ready(),
            SettingsPart::Ai,
        )
        .0
        .into()
    }

    fn c11_cloud_teammate_off(window: &mut Window, cx: &mut App) -> AnyView {
        let standing = standing(
            "Claude Code",
            AiState::NotSignedIn,
            Some("2.1.348"),
            None,
            None,
        );
        c11_window_on(
            window,
            cx,
            c11_teammate_snapshot(),
            standing,
            SettingsPart::Ai,
        )
        .0
        .into()
    }

    fn c11_edit(
        window: &mut Window,
        cx: &mut App,
        part: SettingsPart,
        edit: impl FnOnce(&mut blank::settings_cloud::CloudSettingsView),
    ) -> AnyView {
        let mut snapshot = c11_snapshot();
        edit(&mut snapshot);
        c11_window_on(window, cx, snapshot, claude_ready(), part)
            .0
            .into()
    }

    fn c11_cloud_plan_reduction(window: &mut Window, cx: &mut App) -> AnyView {
        c11_edit(window, cx, SettingsPart::Plan, |snapshot| {
            if let Some(plan) = &mut snapshot.plan {
                plan.next_seats = Some(2);
                plan.month = 6100;
            }
        })
    }

    fn c11_cloud_plan_cancelled(window: &mut Window, cx: &mut App) -> AnyView {
        c11_edit(window, cx, SettingsPart::Plan, |snapshot| {
            if let Some(plan) = &mut snapshot.plan {
                plan.ends = true;
            }
        })
    }

    fn c11_cloud_plan_no_subscription(window: &mut Window, cx: &mut App) -> AnyView {
        c11_edit(window, cx, SettingsPart::Plan, |snapshot| {
            if let Some(plan) = &mut snapshot.plan {
                plan.next_payment = None;
            }
        })
    }

    fn c11_cloud_plan_failed(window: &mut Window, cx: &mut App) -> AnyView {
        c11_edit(window, cx, SettingsPart::Plan, |snapshot| {
            snapshot.plan = None;
            snapshot.plan_failed = true;
        })
    }

    fn c11_cloud_billing_failed(window: &mut Window, cx: &mut App) -> AnyView {
        let (view, settings) = c11_window_on(
            window,
            cx,
            c11_snapshot(),
            claude_ready(),
            SettingsPart::Plan,
        );
        settings.update(cx, |settings, cx| {
            settings.preview_cloud_errors(true, false, cx);
        });
        view.into()
    }

    fn c11_cloud_backup_yesterday(window: &mut Window, cx: &mut App) -> AnyView {
        c11_edit(window, cx, SettingsPart::Data, |snapshot| {
            snapshot.backups = Some(blank_protocol::BackupsState {
                hour: Some(14),
                last: Some("2026-12-25T02:03:00Z".to_string()),
            });
        })
    }

    fn c11_cloud_backup_on_date(window: &mut Window, cx: &mut App) -> AnyView {
        c11_edit(window, cx, SettingsPart::Data, |snapshot| {
            snapshot.backups = Some(blank_protocol::BackupsState {
                hour: None,
                last: Some("2026-12-20T02:00:00Z".to_string()),
            });
        })
    }

    fn c11_cloud_backup_no_last(window: &mut Window, cx: &mut App) -> AnyView {
        c11_edit(window, cx, SettingsPart::Data, |snapshot| {
            snapshot.backups = Some(blank_protocol::BackupsState {
                hour: None,
                last: None,
            });
        })
    }

    fn c11_export(
        window: &mut Window,
        cx: &mut App,
        state: blank::settings_cloud::ExportState,
    ) -> AnyView {
        c11_edit(window, cx, SettingsPart::Data, |snapshot| {
            snapshot.export = state
        })
    }

    fn c11_cloud_export_making(window: &mut Window, cx: &mut App) -> AnyView {
        c11_export(window, cx, blank::settings_cloud::ExportState::Making)
    }

    fn c11_cloud_export_downloading(window: &mut Window, cx: &mut App) -> AnyView {
        c11_export(
            window,
            cx,
            blank::settings_cloud::ExportState::Downloading {
                done: 120 * 1_048_576,
                total: 340 * 1_048_576,
            },
        )
    }

    fn c11_cloud_export_failed_connection(window: &mut Window, cx: &mut App) -> AnyView {
        c11_export(
            window,
            cx,
            blank::settings_cloud::ExportState::Failed(
                blank::settings_cloud::ExportProblem::Connection,
            ),
        )
    }

    fn c11_cloud_export_failed_computer(window: &mut Window, cx: &mut App) -> AnyView {
        c11_export(
            window,
            cx,
            blank::settings_cloud::ExportState::Failed(
                blank::settings_cloud::ExportProblem::ComputerFull,
            ),
        )
    }

    fn c11_cloud_export_failed_server(window: &mut Window, cx: &mut App) -> AnyView {
        c11_export(
            window,
            cx,
            blank::settings_cloud::ExportState::Failed(
                blank::settings_cloud::ExportProblem::ServerFull,
            ),
        )
    }

    fn c11_cloud_ai_not_installed(window: &mut Window, cx: &mut App) -> AnyView {
        c11_window_on(
            window,
            cx,
            c11_snapshot(),
            claude_not_installed(),
            SettingsPart::Ai,
        )
        .0
        .into()
    }

    fn c11_cloud_ai_not_signed_in(window: &mut Window, cx: &mut App) -> AnyView {
        c11_window_on(
            window,
            cx,
            c11_snapshot(),
            claude_not_signed_in(),
            SettingsPart::Ai,
        )
        .0
        .into()
    }

    fn c11_seats(
        window: &mut Window,
        cx: &mut App,
        snapshot: blank::settings_cloud::CloudSettingsView,
        seats: u32,
        problem: Option<&'static str>,
    ) -> AnyView {
        let (view, settings) = c11_window(window, cx, snapshot, claude_ready());
        settings.update(cx, |settings, cx| {
            settings.preview_seats_form(seats, problem, cx);
        });
        view.into()
    }

    fn c11_cloud_seats_more(window: &mut Window, cx: &mut App) -> AnyView {
        c11_seats(window, cx, c11_snapshot(), 4, None)
    }

    fn c11_cloud_seats_more_two(window: &mut Window, cx: &mut App) -> AnyView {
        c11_seats(window, cx, c11_snapshot(), 5, None)
    }

    fn c11_cloud_seats_fewer(window: &mut Window, cx: &mut App) -> AnyView {
        let mut snapshot = c11_snapshot();
        if let Some(plan) = &mut snapshot.plan {
            plan.used = 1;
        }
        c11_seats(window, cx, snapshot, 2, None)
    }

    fn c11_cloud_seats_in_use(window: &mut Window, cx: &mut App) -> AnyView {
        c11_seats(window, cx, c11_snapshot(), 2, None)
    }

    fn c11_cloud_seats_take_back(window: &mut Window, cx: &mut App) -> AnyView {
        let mut snapshot = c11_snapshot();
        if let Some(plan) = &mut snapshot.plan {
            plan.next_seats = Some(2);
            plan.month = 6100;
        }
        c11_seats(window, cx, snapshot, 3, None)
    }

    fn c11_cloud_seats_card(window: &mut Window, cx: &mut App) -> AnyView {
        c11_seats(window, cx, c11_snapshot(), 4, Some("card"))
    }

    fn c11_cloud_seats_in_use_problem(window: &mut Window, cx: &mut App) -> AnyView {
        c11_seats(window, cx, c11_snapshot(), 4, Some("inuse"))
    }

    fn c11_cloud_seats_failed(window: &mut Window, cx: &mut App) -> AnyView {
        c11_seats(window, cx, c11_snapshot(), 4, Some("failed"))
    }

    fn c11_invite_problem(window: &mut Window, cx: &mut App, problem: &'static str) -> AnyView {
        let (view, settings) = c11_window_on(
            window,
            cx,
            c11_snapshot(),
            claude_ready(),
            SettingsPart::People,
        );
        settings.update(cx, |settings, cx| {
            settings.preview_invite_form("jo@example.com", Some(problem), window, cx);
        });
        view.into()
    }

    fn c11_cloud_invite_bad_email(window: &mut Window, cx: &mut App) -> AnyView {
        let (view, settings) = c11_window_on(
            window,
            cx,
            c11_snapshot(),
            claude_ready(),
            SettingsPart::People,
        );
        settings.update(cx, |settings, cx| {
            settings.preview_invite_form("jo example", Some("bad"), window, cx);
        });
        view.into()
    }

    fn c11_cloud_invite_duplicate(window: &mut Window, cx: &mut App) -> AnyView {
        c11_invite_problem(window, cx, "duplicate")
    }

    fn c11_cloud_invite_card(window: &mut Window, cx: &mut App) -> AnyView {
        c11_invite_problem(window, cx, "card")
    }

    fn c11_cloud_invite_failed(window: &mut Window, cx: &mut App) -> AnyView {
        c11_invite_problem(window, cx, "failed")
    }

    fn c11_cloud_invite_full_one(window: &mut Window, cx: &mut App) -> AnyView {
        let mut snapshot = c11_snapshot();
        if let Some(plan) = &mut snapshot.plan {
            plan.seats = 1;
            plan.used = 1;
            plan.month = 4900;
        }
        if let Some(people) = &mut snapshot.people {
            people.seats = 1;
            people.people.truncate(1);
        }
        let (view, settings) =
            c11_window_on(window, cx, snapshot, claude_ready(), SettingsPart::People);
        settings.update(cx, |settings, cx| {
            settings.preview_invite_form("jo@example.com", None, window, cx);
        });
        view.into()
    }

    fn c11_cloud_invite_full_two(window: &mut Window, cx: &mut App) -> AnyView {
        let mut snapshot = c11_snapshot();
        if let Some(plan) = &mut snapshot.plan {
            plan.seats = 2;
            plan.used = 2;
            plan.month = 6100;
        }
        if let Some(people) = &mut snapshot.people {
            people.seats = 2;
        }
        let (view, settings) =
            c11_window_on(window, cx, snapshot, claude_ready(), SettingsPart::People);
        settings.update(cx, |settings, cx| {
            settings.preview_invite_form("jo@example.com", None, window, cx);
        });
        view.into()
    }

    fn c11_cloud_remove_confirm(window: &mut Window, cx: &mut App) -> AnyView {
        let (view, settings) = c11_window_on(
            window,
            cx,
            c11_snapshot(),
            claude_ready(),
            SettingsPart::People,
        );
        settings.update(cx, |settings, cx| {
            settings.preview_remove_person("p_2", false, cx);
        });
        view.into()
    }

    fn c11_cloud_remove_failed(window: &mut Window, cx: &mut App) -> AnyView {
        let (view, settings) = c11_window_on(
            window,
            cx,
            c11_snapshot(),
            claude_ready(),
            SettingsPart::People,
        );
        settings.update(cx, |settings, cx| {
            settings.preview_remove_person("p_2", true, cx);
        });
        view.into()
    }

    fn c11_cloud_people_failed(window: &mut Window, cx: &mut App) -> AnyView {
        let (view, settings) = c11_window_on(
            window,
            cx,
            c11_snapshot(),
            claude_ready(),
            SettingsPart::People,
        );
        settings.update(cx, |settings, cx| {
            settings.preview_cloud_errors(false, true, cx);
        });
        view.into()
    }

    struct MailThreadScene {
        view: Entity<blank::mail_thread::MailThreadView>,
    }

    impl Render for MailThreadScene {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = cx.theme().colors;
            div()
                .size_full()
                .bg(colors.bg)
                .text_color(colors.ink)
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_features(ui_font_features())
                .flex()
                .flex_col()
                .child(self.view.clone())
        }
    }

    fn reading_thread_scene(cx: &mut App) -> AnyView {
        use blank_protocol::{
            MailAttachment, MailFolder, MailKind, MailMessage, MailParty, MailStanding,
            MailThreadFound, Mailbox,
        };
        let view = cx.new(blank::mail_thread::MailThreadView::new);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs() as i64)
            .unwrap_or(0);
        let alex = MailParty {
            name: Some("Alex Morgan".to_string()),
            address: "alex@example.com".to_string(),
        };
        let sam = MailParty {
            name: Some("Sam Carter".to_string()),
            address: "sam@example.com".to_string(),
        };
        let found = MailThreadFound {
            id: 1,
            subject: "Roof job".to_string(),
            people: vec![alex.clone(), sam.clone()],
            messages: vec![
                MailMessage {
                    id: 1,
                    folder: MailFolder::Sent,
                    from: alex.clone(),
                    to: vec![sam.clone()],
                    cc: Vec::new(),
                    bcc: Vec::new(),
                    subject: "Roof job".to_string(),
                    text: "Hi Sam,\n\nWe can start the roof on Thursday, January 7. The quote is attached."
                        .to_string(),
                    time: now - 24 * 60 * 60,
                    read: true,
                    attachments: vec![MailAttachment {
                        id: 1,
                        name: "Roof quote.pdf".to_string(),
                        mime_type: "application/pdf".to_string(),
                        size: 84 * 1024,
                    }],
                },
                MailMessage {
                    id: 2,
                    folder: MailFolder::Inbox,
                    from: sam,
                    to: vec![alex],
                    cc: Vec::new(),
                    bcc: Vec::new(),
                    subject: "Re: Roof job".to_string(),
                    text: "Can we move it to Friday? The rest looks good.\n\nSam\n\nOn Mon, Dec 28, 2026 at 4:20 PM Alex Morgan <alex@example.com> wrote:\n> Hi Sam,\n>\n> We can start the roof on Thursday, January 7. The quote is attached."
                        .to_string(),
                    time: now - 60 * 60,
                    read: true,
                    attachments: Vec::new(),
                },
            ],
        };
        let mailbox = Mailbox::Connected {
            kind: MailKind::Gmail,
            address: "alex@example.com".to_string(),
            unread: 1,
            standing: MailStanding::Connected,
        };
        view.update(cx, |view, cx| view.preview(found, mailbox, cx));
        cx.new(|_| MailThreadScene { view }).into()
    }

    fn reading_scenes() -> Vec<Scene> {
        vec![Scene {
            name: "mail-thread",
            size: (1100.0, 858.0),
            build: |_window, cx| reading_thread_scene(cx),
            hover: None,
        }]
    }

    fn c11_scenes() -> Vec<Scene> {
        vec![
            Scene {
                name: "window-cloud-settings",
                size: (1064.0, 820.0),
                build: c11_cloud_settings,
                hover: None,
            },
            Scene {
                name: "window-cloud-backup-automatic",
                size: (1064.0, 820.0),
                build: c11_cloud_backup_auto,
                hover: None,
            },
            Scene {
                name: "window-cloud-backup-own-time",
                size: (1064.0, 820.0),
                build: c11_cloud_backup_own,
                hover: None,
            },
            Scene {
                name: "window-cloud-invite",
                size: (1064.0, 820.0),
                build: c11_cloud_invite,
                hover: None,
            },
            Scene {
                name: "window-cloud-invite-full",
                size: (1064.0, 820.0),
                build: c11_cloud_invite_full,
                hover: None,
            },
            Scene {
                name: "window-cloud-teammate",
                size: (1064.0, 820.0),
                build: c11_cloud_teammate,
                hover: None,
            },
            Scene {
                name: "window-cloud-teammate-not-connected",
                size: (1064.0, 820.0),
                build: c11_cloud_teammate_off,
                hover: None,
            },
            Scene {
                name: "window-cloud-settings-small",
                size: (640.0, 420.0),
                build: c11_cloud_email,
                hover: None,
            },
            Scene {
                name: "window-cloud-look",
                size: (1064.0, 820.0),
                build: c11_cloud_look,
                hover: None,
            },
            Scene {
                name: "window-cloud-about",
                size: (1064.0, 820.0),
                build: c11_cloud_about,
                hover: None,
            },
            Scene {
                name: "window-cloud-plan-reduction",
                size: (1064.0, 820.0),
                build: c11_cloud_plan_reduction,
                hover: None,
            },
            Scene {
                name: "window-cloud-plan-cancelled",
                size: (1064.0, 820.0),
                build: c11_cloud_plan_cancelled,
                hover: None,
            },
            Scene {
                name: "window-cloud-plan-no-subscription",
                size: (1064.0, 820.0),
                build: c11_cloud_plan_no_subscription,
                hover: None,
            },
            Scene {
                name: "window-cloud-plan-failed",
                size: (1064.0, 820.0),
                build: c11_cloud_plan_failed,
                hover: None,
            },
            Scene {
                name: "window-cloud-billing-failed",
                size: (1064.0, 820.0),
                build: c11_cloud_billing_failed,
                hover: None,
            },
            Scene {
                name: "window-cloud-backup-yesterday",
                size: (1064.0, 820.0),
                build: c11_cloud_backup_yesterday,
                hover: None,
            },
            Scene {
                name: "window-cloud-backup-on-date",
                size: (1064.0, 820.0),
                build: c11_cloud_backup_on_date,
                hover: None,
            },
            Scene {
                name: "window-cloud-backup-no-last",
                size: (1064.0, 820.0),
                build: c11_cloud_backup_no_last,
                hover: None,
            },
            Scene {
                name: "window-cloud-export-making",
                size: (1064.0, 820.0),
                build: c11_cloud_export_making,
                hover: None,
            },
            Scene {
                name: "window-cloud-export-downloading",
                size: (1064.0, 820.0),
                build: c11_cloud_export_downloading,
                hover: None,
            },
            Scene {
                name: "window-cloud-export-failed-connection",
                size: (1064.0, 820.0),
                build: c11_cloud_export_failed_connection,
                hover: None,
            },
            Scene {
                name: "window-cloud-export-failed-computer",
                size: (1064.0, 820.0),
                build: c11_cloud_export_failed_computer,
                hover: None,
            },
            Scene {
                name: "window-cloud-export-failed-server",
                size: (1064.0, 820.0),
                build: c11_cloud_export_failed_server,
                hover: None,
            },
            Scene {
                name: "window-cloud-ai-not-installed",
                size: (1064.0, 820.0),
                build: c11_cloud_ai_not_installed,
                hover: None,
            },
            Scene {
                name: "window-cloud-ai-not-signed-in",
                size: (1064.0, 820.0),
                build: c11_cloud_ai_not_signed_in,
                hover: None,
            },
            Scene {
                name: "window-cloud-seats-more",
                size: (1064.0, 820.0),
                build: c11_cloud_seats_more,
                hover: None,
            },
            Scene {
                name: "window-cloud-seats-more-two",
                size: (1064.0, 820.0),
                build: c11_cloud_seats_more_two,
                hover: None,
            },
            Scene {
                name: "window-cloud-seats-fewer",
                size: (1064.0, 820.0),
                build: c11_cloud_seats_fewer,
                hover: None,
            },
            Scene {
                name: "window-cloud-seats-in-use",
                size: (1064.0, 820.0),
                build: c11_cloud_seats_in_use,
                hover: None,
            },
            Scene {
                name: "window-cloud-seats-take-back",
                size: (1064.0, 820.0),
                build: c11_cloud_seats_take_back,
                hover: None,
            },
            Scene {
                name: "window-cloud-seats-card",
                size: (1064.0, 820.0),
                build: c11_cloud_seats_card,
                hover: None,
            },
            Scene {
                name: "window-cloud-seats-in-use-problem",
                size: (1064.0, 820.0),
                build: c11_cloud_seats_in_use_problem,
                hover: None,
            },
            Scene {
                name: "window-cloud-seats-failed",
                size: (1064.0, 820.0),
                build: c11_cloud_seats_failed,
                hover: None,
            },
            Scene {
                name: "window-cloud-invite-bad-email",
                size: (1064.0, 820.0),
                build: c11_cloud_invite_bad_email,
                hover: None,
            },
            Scene {
                name: "window-cloud-invite-duplicate",
                size: (1064.0, 820.0),
                build: c11_cloud_invite_duplicate,
                hover: None,
            },
            Scene {
                name: "window-cloud-invite-card",
                size: (1064.0, 820.0),
                build: c11_cloud_invite_card,
                hover: None,
            },
            Scene {
                name: "window-cloud-invite-failed",
                size: (1064.0, 820.0),
                build: c11_cloud_invite_failed,
                hover: None,
            },
            Scene {
                name: "window-cloud-invite-full-one",
                size: (1064.0, 820.0),
                build: c11_cloud_invite_full_one,
                hover: None,
            },
            Scene {
                name: "window-cloud-invite-full-two",
                size: (1064.0, 820.0),
                build: c11_cloud_invite_full_two,
                hover: None,
            },
            Scene {
                name: "window-cloud-remove-confirm",
                size: (1064.0, 820.0),
                build: c11_cloud_remove_confirm,
                hover: None,
            },
            Scene {
                name: "window-cloud-remove-failed",
                size: (1064.0, 820.0),
                build: c11_cloud_remove_failed,
                hover: None,
            },
            Scene {
                name: "window-cloud-people-failed",
                size: (1064.0, 820.0),
                build: c11_cloud_people_failed,
                hover: None,
            },
        ]
    }
}

fn main() -> std::process::ExitCode {
    // The live run starts this same program again as the Blank server.
    if let Some(ended) = blank_server::run_if_asked() {
        return ended;
    }
    pictures();
    std::process::ExitCode::SUCCESS
}

/// Saves the pictures, as the arguments say.
fn pictures() {
    #[cfg(target_os = "macos")]
    {
        use std::path::PathBuf;

        let args: Vec<String> = std::env::args().skip(1).collect();
        if args.first().map(String::as_str) == Some("--workspace") {
            let Some(folder) = args.get(1) else {
                eprintln!("usage: blank-shots --workspace <folder> [output folder]");
                std::process::exit(2);
            };
            let output_dir = args
                .get(2)
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("target/shots/live"));
            if let Err(error) = macos::run_live(PathBuf::from(folder), output_dir) {
                eprintln!("blank-shots failed: {error:#}");
                std::process::exit(1);
            }
        } else {
            let output_dir = args
                .first()
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("target/shots"));

            if let Err(error) = macos::run(output_dir) {
                eprintln!("blank-shots failed: {error:#}");
                std::process::exit(1);
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        eprintln!("blank-shots works on macOS only");
        std::process::exit(1);
    }
}
