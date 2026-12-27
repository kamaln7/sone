//! The mode on macOS: a status item in the menu bar, and the window hung under it with the app out
//! of the Dock. GPUI has no status item and cannot move or restyle a window, so those parts are
//! `AppKit`.

#![expect(
    unsafe_code,
    reason = "GPUI has no status item, so AppKit is called directly"
)]

use std::cell::Cell;

use block2::RcBlock;
use gpui::{ActivationPolicy, AnyWindowHandle, App, AsyncApp, Window};
use objc2::{
    DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject, Sel},
    sel,
};
use objc2_app_kit::{
    NSAnimatablePropertyContainer as _, NSAnimationContext, NSApplication, NSEventMask,
    NSEventModifierFlags, NSEventType, NSMenu, NSMenuItem, NSNormalWindowLevel, NSStatusBar,
    NSStatusBarButton, NSStatusItem, NSStatusWindowLevel, NSVariableStatusItemLength, NSWindow,
    NSWindowButton, NSWindowCollectionBehavior, NSWorkspace,
};
use objc2_foundation::{NSPoint, NSProcessInfo, NSString, ns_string};

use super::{Event, indicator::Indicator};
use crate::{APP_NAME, mac};

#[path = "dismiss.rs"]
mod dismiss;

pub struct Icon {
    item: Retained<NSStatusItem>,
    indicator: Cell<Indicator>,
    dismissal: Cell<Option<dismiss::Dismissal>>,
    // AppKit only keeps a weak reference to a control's target.
    target: Retained<Target>,
}

impl Icon {
    pub const SUPPORTED: bool = true;

    pub fn attach(window: &Window, cx: &mut App) -> Option<Self> {
        let (Some(mtm), Some(ns)) = (MainThreadMarker::new(), mac::ns_window(window)) else {
            log::warn!("no NSWindow to hang from the menu bar");
            return None;
        };
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let target = Target::new(
            mtm,
            item.clone(),
            ns.clone(),
            cx.to_async(),
            window.window_handle(),
        );
        let Some(button) = item.button(mtm) else {
            log::warn!("the status item has no button");
            NSStatusBar::systemStatusBar().removeStatusItem(&item);
            return None;
        };
        let indicator = Indicator::default();
        indicator.show(&button);
        // SAFETY: `Target` implements `clicked:` and outlives the button, both held by `Icon`.
        unsafe {
            button.setTarget(Some(&target));
            button.setAction(Some(sel!(clicked:)));
        }
        button.sendActionOn(NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown);
        dress(&ns, true);
        cx.set_activation_policy(ActivationPolicy::Accessory);
        Some(Self {
            item,
            target,
            indicator: Cell::new(indicator),
            dismissal: Cell::default(),
        })
    }

    pub(super) fn update(&self, indicator: Indicator) {
        if self.indicator.get() != indicator
            && let Some(button) = self.item.button(self.target.mtm())
        {
            indicator.show(&button);
            self.indicator.set(indicator);
        }
    }

    pub fn detach(&self, window: &Window, cx: &mut App) {
        self.dismissal.take();
        self.restore();
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
        if let Some(ns) = mac::ns_window(window) {
            dress(&ns, false);
            move_window(cx, move || ns.center());
        }
        cx.set_activation_policy(ActivationPolicy::Regular);
    }

    pub fn spot(&self) -> Option<NSPoint> {
        self.anchor().map(|anchor| anchor.frame().origin)
    }

    pub fn show(&self, cx: &mut App) {
        self.restore();
        stay_out_of_the_dock(cx);
        let panel = self.target.ivars().panel.clone();
        let top_left = self.anchor().map(|anchor| under(&anchor, &panel));
        if !panel.isKeyWindow() {
            self.dismissal.take();
            self.dismissal
                .set(Some(dismiss::Dismissal::new(&self.target)));
        }
        move_window(cx, move || {
            if let Some(point) = top_left {
                panel.setFrameTopLeftPoint(point);
            }
            let app = NSApplication::sharedApplication(panel.mtm());
            if app.isHidden() {
                app.unhideWithoutActivation();
            }
            panel.orderFrontRegardless();
        });
    }

    /// Dismiss the panel, returning focus only if Sone took it.
    pub fn hide(&self, _window: &Window, cx: &App) {
        self.dismissal.take();
        let ivars = self.target.ivars();
        if ivars.hidden_at.get().is_some() || !ivars.panel.isVisible() {
            return;
        }
        let started = NSProcessInfo::processInfo().systemUptime();
        ivars.hidden_at.set(Some(started));
        if cx.reduce_motion()
            || NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
        {
            self.target.order_out();
            return;
        }
        // Ignore clicks on the disappearing panel. A new click on the status
        // item may cancel this dismissal before AppKit calls the completion.
        ivars.panel.setIgnoresMouseEvents(true);
        let target = self.target.clone();
        let done = RcBlock::new(move || {
            let ivars = target.ivars();
            if ivars.hidden_at.get() == Some(started) {
                target.order_out();
            }
        });
        NSAnimationContext::beginGrouping();
        let animation = NSAnimationContext::currentContext();
        animation.setDuration(0.14);
        animation.setCompletionHandler(Some(&done));
        ivars.panel.animator().setAlphaValue(0.);
        NSAnimationContext::endGrouping();
    }

    fn restore(&self) {
        let ivars = self.target.ivars();
        if ivars.hidden_at.take().is_some() {
            ivars.panel.setAlphaValue(1.);
            ivars.panel.setIgnoresMouseEvents(false);
        }
    }

    pub fn focused(&self, cx: &mut App) {
        self.dismissal.take();
        self.restore();
        stay_out_of_the_dock(cx);
    }

    /// The status item's own window, once `AppKit` has put it in a menu bar at the top of a screen.
    fn anchor(&self) -> Option<Retained<NSWindow>> {
        let window = self.item.button(MainThreadMarker::new()?)?.window()?;
        let screen = window.screen()?.frame();
        (window.frame().origin.y > screen.origin.y + screen.size.height / 2.).then_some(window)
    }
}

/// Opening a running app again, from Finder say, makes macOS put it back in the Dock.
fn stay_out_of_the_dock(cx: &mut App) {
    cx.set_activation_policy(ActivationPolicy::Accessory);
}

/// `AppKit` reports a move to GPUI from inside the call, so it has to wait until the app is free.
fn move_window(cx: &App, act: impl FnOnce() + 'static) {
    cx.foreground_executor()
        .spawn(async move { act() })
        .detach();
}

/// Where the window's top left corner goes to hang centred under the status item.
fn under(anchor: &NSWindow, ns: &NSWindow) -> NSPoint {
    let icon = anchor.frame();
    let width = ns.frame().size.width;
    let mut x = icon.origin.x + (icon.size.width - width) / 2.;
    if let Some(screen) = anchor.screen() {
        let visible = screen.visibleFrame();
        x = x
            .min(visible.origin.x + visible.size.width - width)
            .max(visible.origin.x);
    }
    NSPoint::new(x, icon.origin.y)
}

/// What tells a window hung from the menu bar apart from one on the desktop.
fn dress(ns: &NSWindow, hanging: bool) {
    for kind in [
        NSWindowButton::CloseButton,
        NSWindowButton::MiniaturizeButton,
        NSWindowButton::ZoomButton,
    ] {
        if let Some(button) = ns.standardWindowButton(kind) {
            button.setHidden(hanging);
        }
    }
    ns.setMovable(!hanging);
    ns.setLevel(if hanging {
        NSStatusWindowLevel
    } else {
        NSNormalWindowLevel
    });
    // Over a full screen app and on whichever Space is in front, rather than switching to ours.
    let over_spaces = NSWindowCollectionBehavior::FullScreenAuxiliary
        | NSWindowCollectionBehavior::MoveToActiveSpace;
    let mut behavior = ns.collectionBehavior();
    behavior.set(over_spaces, hanging);
    behavior.set(NSWindowCollectionBehavior::FullScreenNone, !hanging);
    ns.setCollectionBehavior(behavior);
}

// A press on the status item can take focus from the panel before AppKit
// delivers the click. Both timestamps use seconds since boot. A subsequent
// press may open the panel immediately, even during a fast double click.
fn should_open(visible: bool, pressed_at: Option<f64>, hidden_at: Option<f64>) -> bool {
    match (pressed_at, hidden_at) {
        (Some(press), Some(hide)) => press > hide,
        _ => !visible,
    }
}

struct Ivars {
    panel: Retained<NSWindow>,
    hidden_at: Cell<Option<f64>>,
    item: Retained<NSStatusItem>,
    cx: AsyncApp,
    window: AnyWindowHandle,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Target` does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SoneStatusTarget"]
    #[ivars = Ivars]
    struct Target;

    impl Target {
        #[unsafe(method(clicked:))]
        fn clicked(&self, button: &NSStatusBarButton) {
            let mtm = self.mtm();
            let event = NSApplication::sharedApplication(mtm).currentEvent();
            let secondary = event.as_ref().is_some_and(|event| {
                event.r#type() == NSEventType::RightMouseDown
                    || event.modifierFlags().contains(NSEventModifierFlags::Control)
            });
            if secondary {
                self.menu(mtm, button);
            } else {
                let ivars = self.ivars();
                let pressed_at = event
                    .filter(|event| event.r#type() == NSEventType::LeftMouseDown)
                    .map(|event| event.timestamp());
                // Resolve the click now, before handing off to GPUI.
                let open = should_open(ivars.panel.isVisible(), pressed_at, ivars.hidden_at.get());
                self.report(if open { Event::Show } else { Event::Hide });
            }
        }

        #[unsafe(method(showInDock:))]
        fn show_in_dock(&self, _sender: Option<&AnyObject>) {
            self.report(Event::Leave);
        }

        #[unsafe(method(quit:))]
        fn quit(&self, _sender: Option<&AnyObject>) {
            self.report(Event::Quit);
        }
    }
);

impl Target {
    fn order_out(&self) {
        let app = NSApplication::sharedApplication(self.mtm());
        if app.isActive() {
            app.hide(None);
        } else {
            self.ivars().panel.orderOut(None);
        }
    }

    fn new(
        mtm: MainThreadMarker,
        item: Retained<NSStatusItem>,
        panel: Retained<NSWindow>,
        cx: AsyncApp,
        window: AnyWindowHandle,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            item,
            panel,
            hidden_at: Cell::new(None),
            cx,
            window,
        });
        // SAFETY: NSObject's `init` has this signature.
        unsafe { msg_send![super(this), init] }
    }

    /// Passes `event` on outside the `AppKit` callback, where GPUI is free to be borrowed.
    fn report(&self, event: Event) {
        let Ivars { cx, window, .. } = self.ivars();
        let window = *window;
        cx.spawn(async move |cx| {
            if let Err(err) = window.update(cx, |_, window, cx| super::handle(event, window, cx)) {
                log::warn!("the status item found no window: {err}");
            }
        })
        .detach();
    }

    fn menu(&self, mtm: MainThreadMarker, button: &NSStatusBarButton) {
        let menu = NSMenu::new(mtm);
        menu.addItem(&self.menu_item(mtm, "Show in Dock", sel!(showInDock:)));
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&self.menu_item(mtm, &format!("Quit {APP_NAME}"), sel!(quit:)));
        // Popped up by hand from a mouse down, a menu leaves the button lit after it closes. Lent
        // to the status item for one click, it opens and lights the icon as AppKit's own do.
        let item = &self.ivars().item;
        item.setMenu(Some(&menu));
        // SAFETY: `performClick:` takes any sender, and none is given.
        unsafe { button.performClick(None) };
        item.setMenu(None);
    }

    fn menu_item(&self, mtm: MainThreadMarker, title: &str, action: Sel) -> Retained<NSMenuItem> {
        // SAFETY: every action passed here is a method of `Target` taking the sender, and
        // `Icon` keeps the target alive while its menu is open.
        unsafe {
            let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                Some(action),
                ns_string!(""),
            );
            item.setTarget(Some(self));
            item
        }
    }
}

#[cfg(test)]
mod tests {
    use super::should_open;

    #[test]
    fn a_click_that_already_dismissed_the_panel_does_not_reopen_it() {
        assert!(!should_open(true, Some(10.), None));
        assert!(!should_open(false, Some(10.), Some(10.01)));
        assert!(should_open(false, Some(10.02), Some(10.01)));
        assert!(should_open(false, Some(10.), None));
        assert!(should_open(false, None, Some(10.)));
    }

    #[test]
    fn a_new_click_can_reopen_a_still_visible_fading_panel() {
        assert!(!should_open(true, Some(10.), Some(10.01)));
        assert!(should_open(true, Some(10.02), Some(10.01)));
    }
}
