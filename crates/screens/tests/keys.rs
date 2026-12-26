use std::{cell::RefCell, rc::Rc};

use gpui::{
    Context, Decorations, Entity, FocusHandle, IntoElement, KeyUpEvent, Keystroke, Modifiers,
    Render, TestAppContext, Tiling, VisualContext as _, VisualTestContext, Window, point, px,
};
use sone_kit::{
    fixtures::Fixture,
    layout::drawn_buttons,
    shell::MIN_SIZE,
    theme::Theme,
    vm::{Channel, Digit, Direction, Intent, Page, Vm},
};
use sone_screens::{Quit, Screen, bind_keys};
use sone_units::{Level, VolumeStep};

#[derive(Clone, Default)]
struct Log(Rc<RefCell<Vec<Intent>>>);

impl Log {
    fn take(&self) -> Vec<Intent> {
        std::mem::take(&mut self.0.borrow_mut())
    }
}

struct Harness {
    vm: Vm,
    focus: FocusHandle,
    log: Log,
}

impl Harness {
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only these intents change the page"
    )]
    fn follow(&mut self, intent: &Intent) {
        match intent {
            Intent::TogglePage(page) if self.vm.page == *page => self.vm.page = Page::Keypad,
            Intent::TogglePage(page) => self.vm.page = *page,
            Intent::Back => self.vm.page = Page::Keypad,
            _ => {}
        }
    }
}

impl Render for Harness {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let log = self.log.clone();
        let this = cx.entity();
        Screen::new(self.vm.clone(), self.focus.clone(), move |intent, _, cx| {
            this.update(cx, |harness, cx| {
                harness.follow(&intent);
                cx.notify();
            });
            log.0.borrow_mut().push(intent);
        })
    }
}

fn open(cx: &mut TestAppContext, fixture: Fixture) -> (Log, &mut VisualTestContext) {
    let (log, _, window) = open_vm(cx, fixture.vm());
    (log, window)
}

fn open_vm(cx: &mut TestAppContext, vm: Vm) -> (Log, Entity<Harness>, &mut VisualTestContext) {
    cx.update(|cx| {
        cx.set_global(Theme::dark());
        bind_keys(cx);
    });
    let log = Log::default();
    let harness_log = log.clone();
    let (view, window) = cx.add_window_view(move |window, cx| {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Harness {
            vm,
            focus,
            log: harness_log,
        }
    });
    window.run_until_parked();
    (log, view, window)
}

#[expect(
    clippy::expect_used,
    reason = "the lint only excuses test functions, not their helpers"
)]
fn tap(cx: &mut VisualTestContext, key: &'static str) {
    cx.simulate_keystrokes(key);
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse(key).expect("a keystroke"),
    });
    cx.run_until_parked();
}

#[gpui::test]
fn volume_transport_and_mute_keys(cx: &mut TestAppContext) {
    let (log, cx) = open(cx, Fixture::Main);
    cx.simulate_keystrokes(
        "up shift-up down shift-down space alt-space m , . secondary-left secondary-right",
    );
    assert_eq!(
        log.take(),
        [
            Intent::VolumeStep(VolumeStep(1)),
            Intent::VolumeStep(VolumeStep(5)),
            Intent::VolumeStep(VolumeStep(-1)),
            Intent::VolumeStep(VolumeStep(-5)),
            Intent::PlayPause,
            Intent::PauseAll,
            Intent::ToggleMute,
            Intent::Previous,
            Intent::Next,
            Intent::Previous,
            Intent::Next,
        ]
    );
}

#[gpui::test]
fn page_key_and_escape(cx: &mut TestAppContext) {
    let (log, cx) = open(cx, Fixture::Main);
    cx.simulate_keystrokes("s escape");
    assert_eq!(log.take(), [Intent::TogglePage(Page::Sound), Intent::Back]);
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn settings_suspends_remote_keys_and_returns_to_the_sound_page(cx: &mut TestAppContext) {
    let (log, view, cx) = open_vm(cx, Fixture::Sound.vm());
    tap(cx, "cmd-,");
    cx.simulate_keystrokes("m up s");
    tap(cx, "escape");
    assert_eq!(log.take(), []);
    assert_eq!(
        view.read_with(cx, |harness, _| harness.vm.page),
        Page::Sound
    );
    tap(cx, "m");
    assert_eq!(log.take(), [Intent::ToggleMute]);
    tap(cx, "cmd-,");
    tap(cx, "cmd-r");
    tap(cx, "m");
    assert_eq!(log.take(), [Intent::SearchAgain, Intent::ToggleMute]);
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn the_far_side_of_the_rescan_row_still_works(cx: &mut TestAppContext) {
    let (log, cx) = open(cx, Fixture::Main);
    cx.simulate_resize(MIN_SIZE);
    tap(cx, "cmd-,");
    let actions = cx.debug_bounds("settings-actions").unwrap();
    let far_side = point(actions.right() - px(20.), actions.top() + px(23.));
    cx.simulate_click(far_side, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(log.take(), [Intent::SearchAgain]);
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn settings_github_icon_opens_the_sone_repository(cx: &mut TestAppContext) {
    let (log, cx) = open(cx, Fixture::Main);
    cx.simulate_resize(MIN_SIZE);
    tap(cx, "cmd-,");
    let version = cx.debug_bounds("settings-version").unwrap();
    let link = cx.debug_bounds("settings-github").unwrap();
    let actions = cx.debug_bounds("settings-actions").unwrap();
    assert_eq!(version.center().y, link.center().y);
    assert!(version.right() < link.left());
    assert!(link.bottom() < actions.top());
    assert_eq!(actions.bottom(), MIN_SIZE.height - sone_kit::layout::MARGIN);
    cx.simulate_click(link.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://github.com/markovejnovic/sone")
    );
    assert_eq!(log.take(), []);
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn the_menu_bar_switch_stays_aligned_in_a_single_row(cx: &mut TestAppContext) {
    use gpui::{px, size};
    let (_, cx) = open(cx, Fixture::Main);
    tap(cx, "cmd-,");
    for width in 300_u16..=380 {
        let width = px(f32::from(width));
        cx.simulate_resize(size(width, MIN_SIZE.height));
        cx.run_until_parked();
        let menu = cx.debug_bounds("menu-bar-switch").unwrap();
        let group = cx.debug_bounds("settings-preferences").unwrap();
        assert_eq!(menu.center().y, group.center().y);
        assert_eq!(menu.right(), width - px(24.));
        assert_eq!(menu.size, size(px(40.), px(22.)));
    }
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn near_misses_beside_the_mac_volume_slider_do_nothing(cx: &mut TestAppContext) {
    use sone_kit::{layout::tile_extra, shell::DEFAULT_SIZE, vm::Gesture};
    use sone_units::Volume;

    // Match the extra height the app gives the room tiles, keeping the controls in place.
    let vm = Fixture::Main.vm();
    let mut size = DEFAULT_SIZE;
    size.height += tile_extra(size.width, vm.tray.len());
    let (log, _, cx) = open_vm(cx, vm);
    cx.simulate_resize(size);
    cx.run_until_parked();
    let mut click = |x, y| {
        cx.simulate_click(point(px(x), px(y)), Modifiers::none());
        cx.run_until_parked();
    };
    click(61., 259.);
    click(259., 259.);
    assert_eq!(log.take(), []);
    click(285., 259.);
    click(35., 259.);
    assert_eq!(
        log.take(),
        [Intent::ToggleMute, Intent::TogglePage(Page::Sound)]
    );
    click(98., 19.);
    assert_eq!(log.take(), [Intent::Back]);
    click(298., 19.);
    click(160., 259.);
    click(298., 19.);
    assert_eq!(log.take(), []);
    click(160., 259.);
    assert_eq!(
        log.take(),
        [
            Intent::Volume(Gesture::Begin),
            Intent::Volume(Gesture::Set(Volume::clamped(50))),
            Intent::Volume(Gesture::End),
        ]
    );
}

#[gpui::test]
fn room_keys_step_and_jump(cx: &mut TestAppContext) {
    let (log, cx) = open(cx, Fixture::Main);
    cx.simulate_keystrokes("left right secondary-2");
    assert_eq!(
        log.take(),
        [
            Intent::StepRoom(Direction::Previous),
            Intent::StepRoom(Direction::Next),
            Intent::RoomAt(1),
        ]
    );
}

#[gpui::test]
fn digits_then_return_set_the_volume(cx: &mut TestAppContext) {
    let (log, cx) = open(cx, Fixture::Entry);
    cx.simulate_keystrokes("4 backspace 1 enter");
    assert_eq!(
        log.take(),
        [
            Intent::Digit(Digit::try_new(4).unwrap()),
            Intent::DeleteDigit,
            Intent::Digit(Digit::try_new(1).unwrap()),
            Intent::CommitEntry
        ]
    );
}

#[gpui::test]
fn return_without_typing_sends_nothing(cx: &mut TestAppContext) {
    let (log, cx) = open(cx, Fixture::Main);
    cx.simulate_keystrokes("enter");
    assert_eq!(log.take(), []);
}

fn keys_work_after_focus_leaves_with(cx: &mut TestAppContext, tabs: usize, close: &str) {
    let (log, cx) = open(cx, Fixture::Main);
    cx.simulate_keystrokes("s");
    for _ in 0..tabs {
        cx.simulate_keystrokes("tab");
    }
    cx.simulate_keystrokes(close);
    cx.run_until_parked();
    log.take();
    cx.simulate_keystrokes("space up m");
    assert_eq!(
        log.take(),
        [
            Intent::PlayPause,
            Intent::VolumeStep(VolumeStep(1)),
            Intent::ToggleMute
        ]
    );
}

#[gpui::test]
fn keys_work_after_esc_closes_the_page_a_focused_key_was_on(cx: &mut TestAppContext) {
    keys_work_after_focus_leaves_with(cx, 9, "escape");
}

#[gpui::test]
fn keys_work_after_s_closes_the_page_a_focused_fader_was_on(cx: &mut TestAppContext) {
    keys_work_after_focus_leaves_with(cx, 7, "s");
}

#[gpui::test]
fn keys_work_after_the_focused_key_is_disabled(cx: &mut TestAppContext) {
    const TO_NEXT: usize = 10;
    let (log, view, cx) = open_vm(cx, Fixture::Main.vm());
    for _ in 0..TO_NEXT {
        cx.simulate_keystrokes("tab");
    }
    tap(cx, "enter");
    assert_eq!(log.take(), [Intent::Next]);
    view.update(cx, |harness, cx| {
        if let Some(room) = harness.vm.current.as_mut() {
            room.transport.next = false;
        }
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("space up");
    assert_eq!(
        log.take(),
        [Intent::PlayPause, Intent::VolumeStep(VolumeStep(1))]
    );
}

#[gpui::test]
fn sub_switch_is_on_a_home_theatre_sound_page(cx: &mut TestAppContext) {
    const STOPS: usize = 24;
    let mut vm = Fixture::Sound.vm();
    if let Some(room) = vm.current.as_mut() {
        room.sound.sub = Some(Channel {
            on: true,
            level: Level::clamped(-3),
        });
    }
    let switches_sub = |stops| {
        let (log, _, window) = open_vm(cx, vm.clone());
        for _ in 0..stops {
            window.simulate_keystrokes("tab");
        }
        tap(window, "enter");
        log.take().contains(&Intent::Sub(false))
    };
    assert!(
        (1..=STOPS).any(switches_sub),
        "no Tab stop on the Sound page switches the sub"
    );
}

#[gpui::test]
fn screen_leaves_quit_to_the_app(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, Fixture::Main);
    let bound = cx.update(|window, _| window.bindings_for_action(&Quit).len());
    assert_eq!(bound, 0);
}

#[gpui::test]
fn close_button_closes_a_window_the_system_gives_none(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, Fixture::Main);
    cx.simulate_resize(MIN_SIZE);
    cx.run_until_parked();
    let close = drawn_buttons().close.center();
    cx.simulate_click(close, Modifiers::none());
    assert_eq!(cx.windows().len(), 1, "the system draws the buttons");
    let window = cx.window_handle();
    cx.simulate_window_decorations_change(
        window,
        Decorations::Client {
            tiling: Tiling::default(),
        },
    );
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.simulate_click(close, Modifiers::none());
    assert_eq!(cx.windows().len(), 0);
}

#[gpui::test]
fn one_click_on_a_chain_toggles_once(cx: &mut TestAppContext) {
    for fixture in [Fixture::Main, Fixture::Grouped] {
        let (log, cx) = open(cx, fixture);
        let target = cx.debug_bounds("link-Kitchen").expect("a chain");
        // The mark in the middle, then the larger target around it.
        for at in [
            target.center(),
            target.bottom_left() + point(px(1.), px(-1.)),
        ] {
            cx.simulate_click(at, Modifiers::none());
            let sent = log.take();
            assert!(
                matches!(sent.as_slice(), [Intent::ToggleMember(_)]),
                "{fixture:?} at {at:?}: {sent:?}"
            );
        }
    }
}
