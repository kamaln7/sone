//! While another app has the keyboard, Sone gets neither a focus-loss
//! notification nor an Escape key event. Listen only until the panel closes
//! or takes focus. Register Escape itself, without observing anyone's typing.

use std::{ffi::c_void, ptr};

use block2::RcBlock;
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_app_kit::{NSEvent, NSEventMask};

use super::{Event, Target};

pub(super) struct Dismissal {
    mouse: Option<Retained<AnyObject>>,
    _escape: Option<Escape>,
}

impl Dismissal {
    pub(super) fn new(target: &Retained<Target>) -> Self {
        let escape = Escape::register(target);
        let target = target.clone();
        let click = RcBlock::new(move |_| target.report(Event::Hide));
        let mouse = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
            NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown | NSEventMask::OtherMouseDown,
            &click,
        );
        Self {
            mouse,
            _escape: escape,
        }
    }
}

impl Drop for Dismissal {
    fn drop(&mut self) {
        if let Some(mouse) = self.mouse.take() {
            // SAFETY: this token came from NSEvent and is removed exactly once.
            unsafe { NSEvent::removeMonitor(&mouse) };
        }
    }
}

// HIToolbox's hot key API is not exposed by AppKit.
type Handle = *mut c_void;

#[repr(C)]
struct EventType {
    class: u32,
    kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct HotKeyId {
    signature: u32,
    id: u32,
}

const ESCAPE: HotKeyId = HotKeyId {
    signature: u32::from_be_bytes(*b"sone"),
    id: 1,
};
static PRESSED: EventType = EventType {
    class: u32::from_be_bytes(*b"keyb"),
    kind: 5,
};

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> Handle;
    fn InstallEventHandler(
        target: Handle,
        callback: extern "C" fn(Handle, Handle, *const c_void) -> i32,
        count: usize,
        events: *const EventType,
        data: *const c_void,
        handler: *mut Handle,
    ) -> i32;
    fn RemoveEventHandler(handler: Handle) -> i32;
    fn RegisterEventHotKey(
        key: u32,
        modifiers: u32,
        id: HotKeyId,
        target: Handle,
        options: u32,
        out: *mut Handle,
    ) -> i32;
    fn UnregisterEventHotKey(key: Handle) -> i32;
    fn GetEventParameter(
        event: Handle,
        name: u32,
        kind: u32,
        actual: *mut u32,
        size: usize,
        written: *mut usize,
        out: *mut HotKeyId,
    ) -> i32;
}

struct Escape {
    key: Handle,
    handler: Handle,
    _target: Retained<Target>,
}

impl Escape {
    fn register(target: &Retained<Target>) -> Option<Self> {
        let mut handler = ptr::null_mut();
        let mut key = ptr::null_mut();
        // SAFETY: registration and callbacks run on the main event loop. The
        // retained Target outlives the handler, including on registration failure.
        unsafe {
            let app = GetApplicationEventTarget();
            if InstallEventHandler(
                app,
                pressed,
                1,
                &raw const PRESSED,
                Retained::as_ptr(target).cast(),
                &raw mut handler,
            ) != 0
            {
                return None;
            }
            let status = RegisterEventHotKey(0x35, 0, ESCAPE, app, 0, &raw mut key);
            if status != 0 {
                RemoveEventHandler(handler);
                log::warn!("could not register Escape for the menu bar panel ({status})");
                return None;
            }
        }
        Some(Self {
            key,
            handler,
            _target: target.clone(),
        })
    }
}

impl Drop for Escape {
    fn drop(&mut self) {
        // SAFETY: both handles are live, owned by this registration and removed once.
        unsafe {
            UnregisterEventHotKey(self.key);
            RemoveEventHandler(self.handler);
        }
    }
}

extern "C" fn pressed(_: Handle, event: Handle, target: *const c_void) -> i32 {
    let mut id = HotKeyId {
        signature: 0,
        id: 0,
    };
    // SAFETY: Carbon supplies a live event and the callback data retained by
    // Escape. The direct object for a hot key press has the EventHotKeyID layout.
    unsafe {
        let status = GetEventParameter(
            event,
            u32::from_be_bytes(*b"----"),
            u32::from_be_bytes(*b"hkid"),
            ptr::null_mut(),
            size_of::<HotKeyId>(),
            ptr::null_mut(),
            &raw mut id,
        );
        if status != 0 || id != ESCAPE {
            return -9874; // eventNotHandledErr
        }
        (*target.cast::<Target>()).report(Event::Hide);
    }
    0
}
