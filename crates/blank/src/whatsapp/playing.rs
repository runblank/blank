//! Playing voice messages, voicemails and the recordings of calls, one at a time.

use std::time::Duration;

use blank_call::Player;
use blank_whatsapp::FileRef;
use gpui::{
    AppContext, AsyncApp, Context, Entity, EventEmitter, SharedString, Subscription, Task,
    WeakEntity,
};

use super::{call_sound::CallSound, chats::files::read_file};
use crate::store::Store;

/// How often a screen hears how far it is.
const LOOK: Duration = Duration::from_millis(100);

/// What a sound could not be played for.
#[derive(Clone)]
pub enum PlayEvent {
    /// It is another kind of sound than WhatsApp's voices. A program of the computer may play it.
    OtherKind(FileRef),
    Failed,
}

/// Plays the sounds of one screen. Dropping it stops them.
pub struct Playing {
    store: Option<Entity<Store>>,
    now: Option<Now>,
    _call: Option<Subscription>,
}

/// The sound that was pressed last.
struct Now {
    /// What the screen knows it by, such as its message.
    id: SharedString,
    /// Missing until its file is here.
    player: Option<Player>,
    /// Reads the file, and then looks how far it is.
    _task: Task<()>,
}

impl EventEmitter<PlayEvent> for Playing {}

impl Playing {
    pub fn new(store: Option<Entity<Store>>, cx: &mut Context<Self>) -> Self {
        // In a call the other person would hear it too.
        let call = CallSound::shared(cx).map(|call| {
            cx.observe(&call, |this, call, cx| {
                if call.read(cx).stage().is_some() {
                    this.pause(cx);
                }
            })
        });
        Self {
            store,
            now: None,
            _call: call,
        }
    }

    /// The sound that plays now, and the share of it that has been heard.
    pub fn plays(&self) -> Option<(SharedString, f32)> {
        let now = self.now.as_ref()?;
        let player = now.player.as_ref().filter(|player| player.plays())?;
        let length = player.length().as_secs_f32().max(f32::MIN_POSITIVE);
        Some((now.id.clone(), player.at().as_secs_f32() / length))
    }

    /// Plays a sound, or stops it while it plays. The next press goes on from there.
    pub fn press(&mut self, id: SharedString, file: FileRef, cx: &mut Context<Self>) {
        if self.plays().is_some_and(|(plays, _)| plays == id) {
            self.pause(cx);
            return;
        }
        if let Some(now) = self.now.as_mut().filter(|now| now.id == id) {
            // Pressed again while its file is on the way, it is just waited for.
            if let Some(player) = &mut now.player {
                player.play();
                now._task = cx.spawn(async move |this, cx| look(&this, cx).await);
            }
            return;
        }
        let (Some(store), Some(path)) = (&self.store, file.path.clone()) else {
            cx.emit(PlayEvent::Failed);
            return;
        };
        let bytes = read_file(store, path, cx);
        let task = cx.spawn(async move |this, cx| {
            let player = match bytes.await {
                Ok(bytes) => {
                    let opened = cx.background_spawn(async move { Player::of(bytes) });
                    opened.await.ok_or(PlayEvent::OtherKind(file))
                }
                Err(_) => Err(PlayEvent::Failed),
            };
            let began = this.update(cx, |this, cx| this.came(player, cx));
            if began.unwrap_or(false) {
                look(&this, cx).await;
            }
        });
        self.now = Some(Now {
            id,
            player: None,
            _task: task,
        });
        cx.notify();
    }

    /// Plays what was read, and gives whether it does.
    fn came(&mut self, player: Result<Player, PlayEvent>, cx: &mut Context<Self>) -> bool {
        match (player, &mut self.now) {
            (Ok(mut player), Some(now)) => {
                player.play();
                now.player = Some(player);
                cx.notify();
                true
            }
            (Err(event), _) => {
                self.now = None;
                cx.emit(event);
                false
            }
            (Ok(_), None) => false,
        }
    }

    /// Stops what plays and stays where it is.
    pub fn pause(&mut self, cx: &mut Context<Self>) {
        match &mut self.now {
            Some(Now {
                player: Some(player),
                ..
            }) => player.pause(),
            // One that was still on its way doesn't begin any more.
            _ => self.now = None,
        }
        cx.notify();
    }
}

/// Tells the screen how far it is as long as it plays, and begins it anew after its end.
async fn look(this: &WeakEntity<Playing>, cx: &mut AsyncApp) {
    loop {
        cx.background_executor().timer(LOOK).await;
        let goes_on = this.update(cx, |this, cx| {
            cx.notify();
            let over = |now: &Now| now.player.as_ref().is_some_and(Player::is_over);
            if this.now.as_ref().is_some_and(over) {
                this.now = None;
            }
            this.plays().is_some()
        });
        if !goes_on.unwrap_or(false) {
            return;
        }
    }
}
