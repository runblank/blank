//! Semantic design tokens and Light/Dark theme state for `blank`.

use std::time::{Duration, Instant};
use std::{fs, io, path::Path};

use gpui::{App, Global, Hsla, Rgba, WindowAppearance, rgb, rgba};

/// The name of the file in the workspace's state folder that keeps the look of the window.
pub const LOOK_FILE: &str = "look";

/// Active visual theme mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    Light,
    Dark,
}

impl ThemeMode {
    /// The look as the plain word kept in the look file.
    pub fn word(self) -> &'static str {
        match self {
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
        }
    }

    /// The look a plain word names, when it names one this version knows.
    pub fn from_word(word: &str) -> Option<ThemeMode> {
        match word.trim() {
            "light" => Some(ThemeMode::Light),
            "dark" => Some(ThemeMode::Dark),
            _ => None,
        }
    }

    /// The native window appearance that matches this look.
    fn appearance(self) -> WindowAppearance {
        match self {
            ThemeMode::Light => WindowAppearance::Light,
            ThemeMode::Dark => WindowAppearance::Dark,
        }
    }
}

/// Reads the look kept in `folder`. With no file, an empty file, or a word this version
/// does not know, the look is light.
pub fn read_look(folder: &Path) -> ThemeMode {
    let Ok(text) = fs::read_to_string(folder.join(LOOK_FILE)) else {
        return ThemeMode::Light;
    };
    ThemeMode::from_word(&text).unwrap_or(ThemeMode::Light)
}

/// Keeps `mode` as the look in `folder`. Makes the folder when it is not there yet.
pub fn write_look(folder: &Path, mode: ThemeMode) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    fs::write(folder.join(LOOK_FILE), format!("{}\n", mode.word()))
}

/// Semantic color tokens used across all `blank` UI surfaces and components.
#[derive(Clone, Copy, Debug)]
pub struct ThemeColors {
    /// Main text.
    pub ink: Hsla,
    /// The window.
    pub bg: Hsla,
    /// Things that float: menus, toasts, tooltips.
    pub raise: Hsla,
    /// Inside a text field, a pick list, a tick box.
    pub field: Hsla,
    /// A card on a board.
    pub tile: Hsla,
    /// A plain button at rest.
    pub btn: Hsla,
    /// Plain button under the pointer.
    pub btn_over: Hsla,
    /// Plain button pressed.
    pub btn_down: Hsla,
    /// A row under the pointer.
    pub hover: Hsla,
    /// The new-row form, the bar over ticked rows, the sidebar.
    pub band: Hsla,
    /// A row of the sidebar under the pointer.
    pub band_over: Hsla,
    /// The row of the open place in the sidebar.
    pub band_pick: Hsla,
    /// A closed day in a calendar.
    pub shut: Hsla,
    /// A settled block (a job in a calendar), a quiet button under the pointer.
    pub fill: Hsla,
    /// The grey bars shown while something opens.
    pub bone: Hsla,
    /// Thin lines between rows and areas.
    pub line: Hsla,
    /// The line around buttons, fields, menus; the line under column names.
    pub edge: Hsla,
    /// The line around a tick box, dashed drop area.
    pub mark: Hsla,
    /// A card's line under the pointer.
    pub edge_over: Hsla,
    /// The shadow under floating things.
    pub shade: Hsla,
    /// The dimming over the window while the tour shows.
    pub scrim: Hsla,
    /// What lies over the place of a small window while the sidebar is open there.
    pub veil: Hsla,
    /// What lies over the window while a WhatsApp dialog is open.
    pub dimmed: Hsla,
    /// Quiet text: labels, column names, second lines.
    pub soft: Hsla,
    /// Quiet text on a `fill` block.
    pub soft_on: Hsla,
    /// Placeholder text in a field.
    pub hint: Hsla,
    /// Text on `now` or `ink` blocks.
    pub on: Hsla,
    /// Text of a switched-off control.
    pub off: Hsla,
    /// Line of a switched-off plain button.
    pub off_line: Hsla,
    /// Fill of a switched-off main button.
    pub off_fill: Hsla,
    /// Text of a switched-off main button.
    pub off_ink: Hsla,
    /// The main button, a ticked box, a switch that is on, the chosen day, the send arrow.
    pub main: Hsla,
    /// Text and icons on `main`.
    pub on_main: Hsla,
    /// Main button under the pointer.
    pub over: Hsla,
    /// Main button pressed.
    pub down: Hsla,
    /// The selected row, the chosen segment, a menu row under the pointer.
    pub pick: Hsla,
    /// Line between ticked rows.
    pub pick_line: Hsla,
    /// Line of the field or button that holds the keyboard.
    pub focus: Hsla,
    /// 3 px ring around the field that holds the keyboard.
    pub halo: Hsla,
    /// Text of anything that waits for the owner's yes.
    pub wait: Hsla,
    /// Line around a waiting block, underline of quoted proof.
    pub wait_line: Hsla,
    /// Fill of a waiting block.
    pub wait_fill: Hsla,
    /// A waiting bar or square in a graph or toast.
    pub wait_mark: Hsla,
    /// Problem text, Delete.
    pub bad: Hsla,
    /// Delete under the pointer.
    pub bad_fill: Hsla,
    /// Delete pressed.
    pub bad_down: Hsla,
    /// Line of Delete under the pointer.
    pub bad_line: Hsla,
    /// Fill of a yellow notice: something outside Blank stops or limits what is shown.
    pub note_fill: Hsla,
    /// Line around a yellow notice.
    pub note_line: Hsla,
    /// The icon of a yellow notice, and words that warn without stopping.
    pub note_ink: Hsla,
    /// Status square, neutral.
    pub status_new: Hsla,
    /// Status square, under way.
    pub status_talk: Hsla,
    /// Status square, needs attention.
    pub status_sent: Hsla,
    /// Status square, good.
    pub status_ok: Hsla,
    /// Status square, bad.
    pub status_late: Hsla,
    /// Graph: this period or first series; the today mark.
    pub now: Hsla,
    /// Graph: comparison or second series.
    pub then: Hsla,
    /// Graph: earlier periods.
    pub past: Hsla,
    /// Graph: middle share.
    pub mid: Hsla,
    /// Chart series colours: blue, amber, teal, red, violet, green.
    pub chart: [Hsla; 6],
    /// Text on `mid`.
    pub on_mid: Hsla,
    /// A switch that is off.
    pub slot: Hsla,
    /// The knob of a switch.
    pub knob: Hsla,
    /// A tooltip or key hint block.
    pub tag: Hsla,
    /// The key inside a key hint.
    pub key: Hsla,
    /// The top of the sign-in ground.
    pub sign_in_top: Hsla,
    /// The bottom of the sign-in ground.
    pub sign_in_bottom: Hsla,
    /// The far shadow under the sign-in icon.
    pub sign_in_shade: Hsla,
    /// The near shadow under the sign-in icon.
    pub sign_in_shade_near: Hsla,
}

impl ThemeColors {
    /// Dark theme semantic palette.
    pub fn dark() -> Self {
        Self {
            ink: rgb(0xe6e8eb).into(),
            bg: rgb(0x19212b).into(),
            raise: rgb(0x272e38).into(),
            field: rgb(0x202831).into(),
            tile: rgb(0x222a33).into(),
            btn: rgb(0x29313a).into(),
            btn_over: rgb(0x353c44).into(),
            btn_down: rgb(0x202831).into(),
            hover: rgb(0x222a33).into(),
            band: rgb(0x242c36).into(),
            band_over: rgb(0x2d3641).into(),
            band_pick: rgb(0x31445b).into(),
            shut: rgb(0x141a22).into(),
            fill: rgb(0x2e353e).into(),
            bone: rgb(0x2e353e).into(),
            line: rgb(0x303740).into(),
            edge: rgb(0x474d55).into(),
            mark: rgb(0x70757c).into(),
            edge_over: rgb(0x70757c).into(),
            shade: rgba(0x0000006b).into(),
            scrim: rgba(0x00000073).into(),
            veil: rgba(0x00000059).into(),
            dimmed: rgba(0x060a0e8c).into(),
            soft: rgb(0xa0a6ae).into(),
            soft_on: rgb(0xaab0b8).into(),
            hint: rgb(0x949aa3).into(),
            on: rgb(0x1b1d20).into(),
            off: rgb(0x676c73).into(),
            off_line: rgb(0x323942).into(),
            off_fill: rgb(0x2b333c).into(),
            off_ink: rgb(0x757a80).into(),
            main: rgb(0x4371a6).into(),
            on_main: rgb(0xffffff).into(),
            over: rgb(0x4978ae).into(),
            down: rgb(0x38618f).into(),
            pick: rgb(0x29394d).into(),
            pick_line: rgb(0x334a65).into(),
            focus: rgb(0x7ba3d3).into(),
            halo: rgba(0x6ba1e03d).into(),
            wait: rgb(0x8fb9e8).into(),
            wait_line: rgb(0x3a5473).into(),
            wait_fill: rgb(0x222f3f).into(),
            wait_mark: rgb(0x6c9acd).into(),
            bad: rgb(0xf2938a).into(),
            bad_fill: rgb(0x312e35).into(),
            bad_down: rgb(0x44383e).into(),
            bad_line: rgb(0x704f51).into(),
            note_fill: rgb(0x3b3421).into(),
            note_line: rgb(0x665630).into(),
            note_ink: rgb(0xe3b04a).into(),
            status_new: rgb(0x7f868f).into(),
            status_talk: rgb(0xccd1d7).into(),
            status_sent: rgb(0xe3a233).into(),
            status_ok: rgb(0x3fb374).into(),
            status_late: rgb(0xe8685c).into(),
            now: rgb(0xb9bfc7).into(),
            then: rgb(0x666d76).into(),
            past: rgb(0x495058).into(),
            mid: rgb(0x858c95).into(),
            chart: [
                rgb(0x6295d4).into(),
                rgb(0xb7983c).into(),
                rgb(0x32ada7).into(),
                rgb(0xd67064).into(),
                rgb(0x9882d4).into(),
                rgb(0x62a565).into(),
            ],
            on_mid: rgb(0x16181b).into(),
            slot: rgb(0x575d64).into(),
            knob: rgb(0xeceef0).into(),
            tag: rgb(0x474d55).into(),
            key: rgb(0x676c73).into(),
            sign_in_top: rgb(0x1d2733).into(),
            sign_in_bottom: rgb(0x161d26).into(),
            sign_in_shade: rgba(0x0000008c).into(),
            sign_in_shade_near: rgba(0x00000000).into(),
        }
    }

    /// Light theme semantic palette.
    pub fn light() -> Self {
        Self {
            ink: rgb(0x222a34).into(),
            bg: rgb(0xfafbfc).into(),
            raise: rgb(0xfefeff).into(),
            field: rgb(0xfefeff).into(),
            tile: rgb(0xfefeff).into(),
            btn: rgb(0xfefeff).into(),
            btn_over: rgb(0xf1f4f7).into(),
            btn_down: rgb(0xe1e6ec).into(),
            hover: rgb(0xf3f5f8).into(),
            band: rgb(0xf2f5f8).into(),
            band_over: rgb(0xe8ecf1).into(),
            band_pick: rgb(0xdae4f0).into(),
            shut: rgb(0xf3f5f8).into(),
            fill: rgb(0xebeff3).into(),
            bone: rgb(0xe9edf1).into(),
            line: rgb(0xe1e5ea).into(),
            edge: rgb(0xcad0d8).into(),
            mark: rgb(0xacb4be).into(),
            edge_over: rgb(0x929ba6).into(),
            shade: rgba(0x1e2a3a1f).into(),
            scrim: rgba(0x1e2a3a4d).into(),
            veil: rgba(0x141c2629).into(),
            dimmed: rgba(0x121a2447).into(),
            soft: rgb(0x5c6674).into(),
            soft_on: rgb(0x55606d).into(),
            hint: rgb(0x646e7b).into(),
            on: rgb(0xf8fafb).into(),
            off: rgb(0xa2aab4).into(),
            off_line: rgb(0xe5e9ee).into(),
            off_fill: rgb(0xebeff3).into(),
            off_ink: rgb(0x8e97a2).into(),
            main: rgb(0x4674a9).into(),
            on_main: rgb(0xffffff).into(),
            over: rgb(0x3b6595).into(),
            down: rgb(0x30557f).into(),
            pick: rgb(0xe3ebf5).into(),
            pick_line: rgb(0xcfdbea).into(),
            focus: rgb(0x6590c2).into(),
            halo: rgba(0x4674a92e).into(),
            wait: rgb(0x2e6199).into(),
            wait_line: rgb(0xb7cbe2).into(),
            wait_fill: rgb(0xeef4fa).into(),
            wait_mark: rgb(0x83a9d4).into(),
            bad: rgb(0xb5291d).into(),
            bad_fill: rgb(0xfbefee).into(),
            bad_down: rgb(0xf6dcda).into(),
            bad_line: rgb(0xe2b0ab).into(),
            note_fill: rgb(0xfdf2cf).into(),
            note_line: rgb(0xecd08a).into(),
            note_ink: rgb(0x8a5a00).into(),
            status_new: rgb(0x9aa2ac).into(),
            status_talk: rgb(0x4b5461).into(),
            status_sent: rgb(0xdc8e00).into(),
            status_ok: rgb(0x1d9753).into(),
            status_late: rgb(0xcf3428).into(),
            now: rgb(0x2c3541).into(),
            then: rgb(0xa0a8b2).into(),
            past: rgb(0xcdd3da).into(),
            mid: rgb(0x677181).into(),
            chart: [
                rgb(0x4073b3).into(),
                rgb(0xb08e21).into(),
                rgb(0x14938d).into(),
                rgb(0xbb584d).into(),
                rgb(0x7a64b3).into(),
                rgb(0x509253).into(),
            ],
            on_mid: rgb(0xffffff).into(),
            slot: rgb(0xbac1ca).into(),
            knob: rgb(0xffffff).into(),
            tag: rgb(0x2b3440).into(),
            key: rgb(0x4f5967).into(),
            sign_in_top: rgb(0xfcfdfe).into(),
            sign_in_bottom: rgb(0xedf1f5).into(),
            sign_in_shade: rgba(0x121c284d).into(),
            sign_in_shade_near: rgba(0x121c2833).into(),
        }
    }

    /// Returns the palette matching `mode`.
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::light(),
            ThemeMode::Dark => Self::dark(),
        }
    }

    /// The colours between two palettes, at `share` from `from` to `to`.
    pub fn mix(from: &Self, to: &Self, share: f32) -> Self {
        macro_rules! mixed {
            ($($field:ident),* $(,)?) => {
                ThemeColors {
                    $($field: mix_color(from.$field, to.$field, share),)*
                    chart: std::array::from_fn(|index| {
                        mix_color(from.chart[index], to.chart[index], share)
                    }),
                }
            };
        }
        mixed!(
            ink,
            bg,
            raise,
            field,
            tile,
            btn,
            btn_over,
            btn_down,
            hover,
            band,
            band_over,
            band_pick,
            shut,
            fill,
            bone,
            line,
            edge,
            mark,
            edge_over,
            shade,
            scrim,
            veil,
            dimmed,
            soft,
            soft_on,
            hint,
            on,
            off,
            off_line,
            off_fill,
            off_ink,
            main,
            on_main,
            over,
            down,
            pick,
            pick_line,
            focus,
            halo,
            wait,
            wait_line,
            wait_fill,
            wait_mark,
            bad,
            bad_fill,
            bad_down,
            bad_line,
            note_fill,
            note_line,
            note_ink,
            status_new,
            status_talk,
            status_sent,
            status_ok,
            status_late,
            now,
            then,
            past,
            mid,
            on_mid,
            slot,
            knob,
            tag,
            key,
            sign_in_top,
            sign_in_bottom,
            sign_in_shade,
            sign_in_shade_near,
        )
    }
}

/// Mixes two colours in straight RGB over `share` from `from` to `to`.
fn mix_color(from: Hsla, to: Hsla, share: f32) -> Hsla {
    if share <= 0.0 {
        return from;
    }
    if share >= 1.0 {
        return to;
    }
    let a = Rgba::from(from);
    let b = Rgba::from(to);
    Hsla::from(Rgba {
        r: a.r + (b.r - a.r) * share,
        g: a.g + (b.g - a.g) * share,
        b: a.b + (b.b - a.b) * share,
        a: a.a + (b.a - a.a) * share,
    })
}

/// How long the colours take to mix from one look to the other.
const LOOK_MIX: Duration = Duration::from_millis(120);

/// A change of look in progress, so a new choice takes over from where the
/// colours are shown and an older one stops.
#[derive(Clone, Copy)]
struct LookMix {
    generation: u64,
    from: ThemeColors,
    to: ThemeColors,
    target: ThemeMode,
    start: Instant,
}

impl Global for LookMix {}

/// The curve the look change follows: quick at the start, soft at the end.
fn ease_look(progress: f32) -> f32 {
    let target = progress.clamp(0.0, 1.0);
    if target <= 0.0 {
        return 0.0;
    }
    if target >= 1.0 {
        return 1.0;
    }
    let cubic = |t: f32, first: f32, second: f32| {
        let from_end = 1.0 - t;
        3.0 * from_end * from_end * t * first + 3.0 * from_end * t * t * second + t * t * t
    };
    let mut low = 0.0_f32;
    let mut high = 1.0_f32;
    let mut t = target;
    for _ in 0..20 {
        t = (low + high) * 0.5;
        if cubic(t, 0.23, 0.32) < target {
            low = t;
        } else {
            high = t;
        }
    }
    cubic(t, 1.0, 1.0)
}

/// Global GPUI theme state.
#[derive(Clone, Debug)]
pub struct Theme {
    pub mode: ThemeMode,
    pub colors: ThemeColors,
}

impl Global for Theme {}

impl Theme {
    /// Creates a theme for the given mode.
    pub fn for_mode(mode: ThemeMode) -> Self {
        Self {
            mode,
            colors: ThemeColors::for_mode(mode),
        }
    }

    /// Creates a dark theme.
    pub fn dark() -> Self {
        Self::for_mode(ThemeMode::Dark)
    }

    /// Creates a light theme.
    pub fn light() -> Self {
        Self::for_mode(ThemeMode::Light)
    }

    /// Initializes the global theme for `mode` and the native window chrome that matches it.
    pub fn init(cx: &mut App, mode: ThemeMode) {
        Self::set_mode(cx, mode);
    }

    /// Switches every window between light and dark, with the native window chrome and title
    /// bar that match, and redraws them all.
    pub fn set_mode(cx: &mut App, mode: ThemeMode) {
        let colors = Self::for_mode(mode).colors;
        let generation = cx
            .try_global::<LookMix>()
            .map(|mix| mix.generation.wrapping_add(1))
            .unwrap_or(1);
        cx.set_global(LookMix {
            generation,
            from: colors,
            to: colors,
            target: mode,
            start: Instant::now(),
        });
        cx.set_global(Self::for_mode(mode));
        cx.set_window_appearance(Some(mode.appearance()));
        cx.refresh_windows();
    }

    /// Switches every window from one look to the other, mixing the two palettes
    /// over a short moment so the whole window changes together.
    pub fn blend_to(cx: &mut App, mode: ThemeMode) {
        if cx.theme().mode == mode {
            return;
        }
        let from = cx.theme().colors;
        let to = Self::for_mode(mode).colors;
        cx.set_window_appearance(Some(mode.appearance()));
        if cx.reduce_motion() || LOOK_MIX.is_zero() {
            Self::set_mode(cx, mode);
            return;
        }
        let generation = cx
            .try_global::<LookMix>()
            .map(|mix| mix.generation.wrapping_add(1))
            .unwrap_or(1);
        cx.set_global(LookMix {
            generation,
            from,
            to,
            target: mode,
            start: cx.background_executor().now(),
        });
        cx.set_global(Self { mode, colors: from });
        cx.refresh_windows();
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let keep_going = cx.update(|cx| {
                    let Some(mix) = cx.try_global::<LookMix>().copied() else {
                        return false;
                    };
                    if mix.generation != generation {
                        return false;
                    }
                    let now = cx.background_executor().now();
                    let elapsed = now.saturating_duration_since(mix.start);
                    let share = if elapsed >= LOOK_MIX {
                        1.0
                    } else {
                        ease_look(elapsed.as_secs_f32() / LOOK_MIX.as_secs_f32())
                    };
                    let colors = if share >= 1.0 {
                        mix.to
                    } else {
                        ThemeColors::mix(&mix.from, &mix.to, share)
                    };
                    cx.set_global(Self {
                        mode: mix.target,
                        colors,
                    });
                    cx.refresh_windows();
                    share < 1.0
                });
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }
}

/// Extension trait for reading the active [`Theme`] from GPUI's [`App`].
pub trait ActiveTheme {
    fn theme(&self) -> &Theme;
}

impl ActiveTheme for App {
    fn theme(&self) -> &Theme {
        self.global::<Theme>()
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    #[test]
    fn the_look_file_is_read_leniently() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let root =
            std::env::temp_dir().join(format!("blank_theme_look_{}_{nanos}", std::process::id()));
        let no_file = root.join("no-file");
        assert_eq!(read_look(&no_file), ThemeMode::Light);

        let empty = root.join("empty");
        fs::create_dir_all(&empty).unwrap();
        fs::write(empty.join(LOOK_FILE), "").unwrap();
        assert_eq!(read_look(&empty), ThemeMode::Light);

        let wrong = root.join("wrong");
        fs::create_dir_all(&wrong).unwrap();
        fs::write(wrong.join(LOOK_FILE), "purple\n").unwrap();
        assert_eq!(read_look(&wrong), ThemeMode::Light);

        let dark = root.join("dark");
        write_look(&dark, ThemeMode::Dark).unwrap();
        assert_eq!(read_look(&dark), ThemeMode::Dark);

        let light = root.join("light");
        write_look(&light, ThemeMode::Light).unwrap();
        assert_eq!(read_look(&light), ThemeMode::Light);

        let _ = fs::remove_dir_all(&root);
    }
}
