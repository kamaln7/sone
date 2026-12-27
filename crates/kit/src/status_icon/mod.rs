//! The mode where the app is an icon in the menu bar or notification area rather than in the Dock
//! or taskbar, and its one window comes and goes beside that icon.
//!
//! This module holds what every system does alike. What differs is one `platform` file per system,
//! whose `Icon` type offers:
//!
//! - `SUPPORTED`: whether the system supports the mode.
//! - `attach(window, cx)`: puts up the icon and its menu, takes the app off the Dock or taskbar and
//!   restyles the window, without showing it. `None` when the system refuses.
//! - `detach(window, cx)`: removes the icon and gives the window and the app back.
//! - `spot()`: where the system has put the icon, `None` until it has a place.
//! - `show(cx)`: shows the window beside the icon without taking focus.
//! - `hide(window, cx)`: takes the window off screen.
//! - `focused(cx)`: the window got the keyboard, perhaps because the app was opened again.
//!
//! The icon and its menu report what the user did by calling `handle` with an [`Event`], outside
//! any GPUI update.

use std::{rc::Rc, time::Duration};

use gpui::{App, Global, Window};

use crate::persist;

#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(not(target_os = "macos"), path = "unsupported.rs")]
mod platform;

#[cfg(target_os = "macos")]
mod indicator;

use platform::Icon;

pub const SUPPORTED: bool = Icon::SUPPORTED;

const PLACING_TRIES: u32 = 100;
const PLACING_WAIT: Duration = Duration::from_millis(10);
/// How many looks a new icon has to stay put to count as placed.
const STEADY: u32 = 5;

/// The icon, for as long as the mode is on.
struct Active(Rc<Icon>);

impl Global for Active {}

/// What the user did to the icon or in its menu.
#[cfg_attr(
    not(target_os = "macos"),
    expect(dead_code, reason = "no system here reports events yet")
)]
#[derive(Clone, Copy, Debug)]
enum Event {
    Show,
    Hide,
    Leave,
    Quit,
}

#[must_use]
pub fn is_on(cx: &App) -> bool {
    cx.has_global::<Active>()
}

fn icon(cx: &App) -> Option<Rc<Icon>> {
    cx.try_global::<Active>().map(|active| active.0.clone())
}

/// The same room or group, mute and volume as the remote, even when the panel is hidden.
#[cfg(target_os = "macos")]
pub fn update(cx: &App, current: Option<&crate::vm::Current>) {
    if let Some(active) = cx.try_global::<Active>() {
        active.0.update(indicator::Indicator::from(current));
    }
}

/// Turns the mode on, leaving the window as it is, shown or not.
pub fn enter(window: &mut Window, cx: &mut App) {
    if is_on(cx) {
        return;
    }
    if let Some(icon) = Icon::attach(window, cx) {
        cx.set_global(Active(Rc::new(icon)));
    }
}

/// The user asking for the mode: remembered, and the window comes up by the icon.
pub fn turn_on(window: &mut Window, cx: &mut App) {
    enter(window, cx);
    let Some(icon) = icon(cx) else {
        return;
    };
    persist::update(|saved| saved.status_icon = true);
    let window = window.window_handle();
    cx.spawn(async move |cx| {
        // macOS shows a new item at the edge of the screen before moving it to its slot.
        let mut last = None;
        let mut steady = 0;
        for _ in 0..PLACING_TRIES {
            let spot = icon.spot();
            steady = if spot.is_some() && spot == last {
                steady + 1
            } else {
                0
            };
            if steady == STEADY {
                break;
            }
            last = spot;
            cx.background_executor().timer(PLACING_WAIT).await;
        }
        if let Err(err) = window.update(cx, |_, window, cx| show(window, cx)) {
            log::warn!("could not show the window: {err}");
        }
    })
    .detach();
}

/// The user asking for the Dock or taskbar back.
pub fn turn_off(window: &mut Window, cx: &mut App) {
    if !is_on(cx) {
        return;
    }
    let active = cx.remove_global::<Active>();
    persist::update(|saved| saved.status_icon = false);
    active.0.detach(window, cx);
    cx.activate(true);
    window.activate_window();
}

/// Showing the remote leaves the front app and its keyboard focus alone.
pub fn show(_window: &mut Window, cx: &mut App) {
    if let Some(icon) = icon(cx) {
        icon.show(cx);
    }
}

/// Closing hides the window in this mode, and ends it, and so the app, otherwise.
pub fn close(window: &mut Window, cx: &mut App) {
    match icon(cx) {
        Some(icon) => icon.hide(window, cx),
        None => window.remove_window(),
    }
}

/// A window by the icon goes away as soon as anything else takes the keyboard.
pub fn activation_changed(window: &mut Window, cx: &mut App) {
    let Some(icon) = icon(cx) else {
        return;
    };
    if window.is_window_active() {
        icon.focused(cx);
    } else {
        icon.hide(window, cx);
    }
}

/// The app was opened again while the system saw no window of it on screen.
pub fn reopen(cx: &mut App) {
    if is_on(cx)
        && let Some(window) = cx.windows().into_iter().next()
        && let Err(err) = window.update(cx, |_, window, cx| show(window, cx))
    {
        log::warn!("could not show the window: {err}");
    }
}

#[cfg_attr(
    not(target_os = "macos"),
    expect(dead_code, reason = "no system here reports events yet")
)]
fn handle(event: Event, window: &mut Window, cx: &mut App) {
    match event {
        Event::Show => show(window, cx),
        Event::Hide => {
            if let Some(icon) = icon(cx) {
                icon.hide(window, cx);
            }
        }
        Event::Leave => turn_off(window, cx),
        Event::Quit => cx.quit(),
    }
}
