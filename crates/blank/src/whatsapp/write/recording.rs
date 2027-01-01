//! A voice message while it is recorded.

use std::{f32::consts::PI, io, path::PathBuf, sync::mpsc, time::Duration};

use blank_mic::{Event, Mic, Problem, RATE};
use blank_theme::ActiveTheme;
use blank_ui::{Button, icons};
use gpui::{
    Animation, AnimationExt, App, ClickEvent, Context, Div, EventEmitter, Task, Window, div,
    prelude::*, px, rgb,
};

use super::upload::keep_to_send;
use crate::whatsapp::parts::when::running;

/// How often the sound that came in is taken over.
const LISTEN: Duration = Duration::from_millis(50);
/// Nobody speaks longer than this into one message.
const LONGEST: u64 = 15 * 60;
/// How high the bars of the wave are. They are the same for every voice message.
const WAVE: [f32; 25] = [
    5.0, 9.0, 14.0, 8.0, 12.0, 17.0, 10.0, 6.0, 13.0, 18.0, 11.0, 7.0, 15.0, 9.0, 12.0, 6.0, 10.0,
    16.0, 8.0, 5.0, 11.0, 14.0, 7.0, 9.0, 4.0,
];

/// The microphone can't be used, and why.
pub struct NoSound(pub Problem);

/// A recording that runs. Dropping it closes the microphone.
pub struct Recording {
    _mic: Mic,
    /// The sound as 16-bit samples, the lower byte first.
    sound: Vec<u8>,
    _listening: Task<()>,
}

impl EventEmitter<NoSound> for Recording {}

impl Recording {
    pub fn start(cx: &mut Context<Self>) -> Self {
        let (tell, told) = mpsc::channel();
        let mic = Mic::start(move |event| {
            tell.send(event).ok();
        });
        let listening = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LISTEN).await;
                let events: Vec<Event> = told.try_iter().collect();
                let heard = this.update(cx, |this, cx| this.hear(events, cx));
                if !heard.unwrap_or(false) {
                    break;
                }
            }
        });
        Self {
            _mic: mic,
            sound: Vec::new(),
            _listening: listening,
        }
    }

    /// Takes the sound that came in. Returns whether to go on listening.
    fn hear(&mut self, events: Vec<Event>, cx: &mut Context<Self>) -> bool {
        let before = self.seconds();
        for event in events {
            match event {
                Event::Sound(sound) => {
                    let samples = sound.samples.iter();
                    let whole = samples.map(|sample| (sample.clamp(-1.0, 1.0) * 32767.0) as i16);
                    self.sound.extend(whole.flat_map(i16::to_le_bytes));
                }
                Event::Problem(problem) => {
                    cx.emit(NoSound(problem));
                    return false;
                }
            }
        }
        if self.seconds() != before {
            cx.notify();
        }
        self.seconds() < LONGEST
    }

    pub fn seconds(&self) -> u64 {
        self.sound.len() as u64 / 2 / u64::from(RATE)
    }

    /// Whether anything was heard yet.
    pub fn is_empty(&self) -> bool {
        self.sound.is_empty()
    }

    /// Writes the recording into a private file, for the workspace to take.
    pub fn save(&self, cx: &App) -> Task<io::Result<PathBuf>> {
        let sound = self.sound.clone();
        cx.background_spawn(async move { keep_to_send("wav", &wav(&sound)) })
    }
}

/// A sound file with one channel of 16-bit samples in it.
fn wav(sound: &[u8]) -> Vec<u8> {
    let length = sound.len() as u32;
    let mut file = Vec::with_capacity(sound.len() + 44);
    file.extend(b"RIFF");
    file.extend((36 + length).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    // Plain samples, one channel.
    file.extend([1_u16, 1].iter().flat_map(|part| part.to_le_bytes()));
    file.extend([RATE, RATE * 2].iter().flat_map(|part| part.to_le_bytes()));
    file.extend([2_u16, 16].iter().flat_map(|part| part.to_le_bytes()));
    file.extend(b"data");
    file.extend(length.to_le_bytes());
    file.extend(sound);
    file
}

/// The row that stands in the box for a voice message. Its dot blinks while it `runs`.
pub fn recording_row(
    seconds: u64,
    runs: bool,
    delete: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let mark = cx.theme().colors.mark;
    let dot = div()
        .flex_none()
        .size(px(9.0))
        .rounded_full()
        .bg(rgb(0xd33b2c));
    let blink = Animation::new(Duration::from_millis(1200)).repeat();
    let bars = WAVE.iter().cycle().take(5 * WAVE.len());
    let bars = bars.map(|height| {
        div()
            .flex_none()
            .w(px(3.0))
            .h(px(*height))
            .rounded(px(2.0))
            .bg(mark)
    });
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .h(px(42.0))
        .pt(px(6.0))
        .pb(px(6.0))
        .pr(px(12.0))
        .pl(px(8.0))
        .child(
            Button::new("delete-recording", "")
                .quiet()
                .soft()
                .icon_only(icons::TRASH_2)
                .on_click(delete),
        )
        .child(match runs {
            true => dot
                .with_animation("recording", blink, |dot, at| {
                    dot.opacity(1.0 - 0.75 * (at * PI).sin())
                })
                .into_any_element(),
            false => dot.into_any_element(),
        })
        .child(div().flex_none().min_w(px(34.0)).child(running(seconds)))
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(3.0))
                .h(px(20.0))
                .overflow_hidden()
                .children(bars),
        )
}
