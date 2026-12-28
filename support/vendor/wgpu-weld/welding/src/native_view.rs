// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Windowed browsers (Roves change 8, ROVES_PATCHES.md): Chromium presents into its own child
//! window of the host's window instead of painting off-screen for the host to import.
//!
//! The rest of the producer (navigation veto, dialogs, DevTools, scripts, synthetic input) is
//! the same in both modes. What differs per platform is only here:
//!
//! - `window_info`: the CEF window description of a child window of the host's;
//! - `place`: moves and resizes the browser's window;
//! - `uncap` (Windows): lets the browser's window be larger than the desktop;
//! - `show`: tells the page whether it is on screen (`document.visibilityState`; a hidden page
//!   gets no frames). CEF's `WasHidden` is for off-screen browsers only;
//! - `close` (not on X11, where CEF closes its own window): called from
//!   `CefLifeSpanHandler::DoClose`. CEF only asks the top-level window to close, and a child
//!   window outlives that when the host keeps its own window until the browser is gone.

use cef::ImplBrowserHost;
use dpi::PhysicalSize;
use raw_window_handle::RawWindowHandle;

use crate::error::WeldError;

/// Where the browser's child window sits in its parent, in physical pixels from the parent's
/// top left corner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ViewPlacement {
    pub x: i32,
    pub y: i32,
    pub size: PhysicalSize<u32>,
}

/// CEF's default for a windowed browser is the Chrome style, whose browser is a whole Chrome
/// window with its own shortcuts; an embedded view wants the Alloy one, as off-screen has.
fn child(parent: cef::sys::cef_window_handle_t, bounds: cef::Rect) -> cef::WindowInfo {
    cef::WindowInfo {
        runtime_style: cef::RuntimeStyle::ALLOY,
        ..cef::WindowInfo::default().set_as_child(parent, &bounds)
    }
}

#[cfg(not(target_os = "macos"))]
fn rect(placement: ViewPlacement) -> cef::Rect {
    cef::Rect {
        x: placement.x,
        y: placement.y,
        width: placement.size.width as i32,
        height: placement.size.height as i32,
    }
}

#[cfg(windows)]
pub(crate) use win32::{close, place, show, uncap, window_info};

#[cfg(target_os = "linux")]
pub(crate) use x11::{place, show, window_info};

#[cfg(target_os = "macos")]
pub(crate) use appkit::{close, place, send_key, show, window_info};

/// CEF's UI thread owns the browser's window and is not the host's thread: every call is
/// asynchronous, so the host never waits for a busy browser. A stale handle only makes a call
/// fail.
#[cfg(windows)]
mod win32 {
    use cef::ImplBrowser;
    use windows::Win32::{
        Foundation::{HWND, LPARAM, RECT, WPARAM},
        UI::WindowsAndMessaging::{
            GW_CHILD, GWL_STYLE, GetClientRect, GetWindow, GetWindowLongPtrW, PostMessageW,
            SW_HIDE, SW_SHOWNA, SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
            SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, ShowWindowAsync, WM_CLOSE,
            WS_THICKFRAME,
        },
    };

    use super::*;

    fn window(host: &cef::BrowserHost) -> HWND {
        HWND(host.window_handle().0.cast())
    }

    pub(crate) fn window_info(
        parent: RawWindowHandle,
        placement: ViewPlacement,
    ) -> Result<cef::WindowInfo, WeldError> {
        let RawWindowHandle::Win32(parent) = parent else {
            return Err(WeldError::PlatformUnsupported(
                "the parent is not a Win32 window",
            ));
        };
        let parent = cef::sys::HWND(parent.hwnd.get() as *mut _);
        Ok(child(parent, rect(placement)))
    }

    pub(crate) fn place(
        host: &cef::BrowserHost,
        placement: ViewPlacement,
    ) -> Result<(), WeldError> {
        let bounds = rect(placement);
        // SAFETY: plain window call, see the module comment.
        unsafe {
            SetWindowPos(
                window(host),
                None,
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
                SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE | SWP_NOZORDER,
            )
        }
        .map_err(|error| WeldError::BrowserOp(format!("place the browser window: {error}")))
    }

    /// Chromium's widget window has a sizing border style that is never drawn in a child, and
    /// Windows limits such a window to the size of the desktop: a larger host window would show
    /// a strip without the page. Drops the style and gives the widget its parent's size again.
    /// On CEF's UI thread, which owns both windows, once the browser exists.
    pub(crate) fn uncap(host: &cef::BrowserHost) -> Result<(), WeldError> {
        let parent = window(host);
        let mut area = RECT::default();
        // SAFETY: plain window calls on the thread of these windows.
        unsafe {
            GetWindow(parent, GW_CHILD).and_then(|widget| {
                let style = GetWindowLongPtrW(widget, GWL_STYLE);
                SetWindowLongPtrW(widget, GWL_STYLE, style & !(WS_THICKFRAME.0 as isize));
                GetClientRect(parent, &mut area)?;
                SetWindowPos(
                    widget,
                    None,
                    0,
                    0,
                    area.right,
                    area.bottom,
                    SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED,
                )
            })
        }
        .map_err(|error| WeldError::BrowserOp(format!("uncap the browser window: {error}")))
    }

    /// Chromium does not follow the minimized state of a foreign parent window, so its own
    /// widget window, the only child of CEF's, is hidden instead: unlike a zero size the page
    /// sees no resize.
    pub(crate) fn show(host: &cef::BrowserHost, visible: bool) -> Result<(), WeldError> {
        // SAFETY: plain window calls, see the module comment.
        unsafe {
            let widget = GetWindow(window(host), GW_CHILD).map_err(|error| {
                WeldError::BrowserOp(format!("find Chromium's window: {error}"))
            })?;
            let _ = ShowWindowAsync(widget, if visible { SW_SHOWNA } else { SW_HIDE });
        }
        Ok(())
    }

    pub(crate) fn close(browser: &cef::Browser) {
        let Some(host) = browser.host() else { return };
        // SAFETY: posted, so it runs after DoClose returned and CEF accepted the close; CEF's
        // window procedure then destroys the window on its own thread.
        if let Err(error) =
            unsafe { PostMessageW(Some(window(&host)), WM_CLOSE, WPARAM(0), LPARAM(0)) }
        {
            log::error!("weld: close the browser window: {error}");
        }
    }
}

/// CEF gives the browser its own X11 window (`CefWindowX11`) and passes on to Chromium's what
/// happens to that one, as cefclient's `browser_window_std_gtk.cc` relies on: a new size, and
/// `_NET_WM_STATE_HIDDEN` for the visibility. Any X11 connection may ask for both.
#[cfg(target_os = "linux")]
mod x11 {
    use std::sync::LazyLock;

    use x11rb::{
        connection::Connection as _,
        errors::ReplyError,
        protocol::xproto::{AtomEnum, ConfigureWindowAux, ConnectionExt as _, PropMode},
        rust_connection::RustConnection,
        wrapper::ConnectionExt as _,
    };

    use super::*;

    x11rb::atom_manager! {
        Atoms: AtomsCookie {
            _NET_WM_STATE,
            _NET_WM_STATE_HIDDEN,
        }
    }

    type Shared = (RustConnection, Atoms);

    static X11: LazyLock<Result<Shared, String>> = LazyLock::new(|| {
        let (connection, _) = x11rb::connect(None).map_err(|error| error.to_string())?;
        let atoms = Atoms::new(&connection)
            .map_err(|error| error.to_string())?
            .reply()
            .map_err(|error| error.to_string())?;
        Ok((connection, atoms))
    });

    /// The request is checked: its error belongs to this call, and nothing piles up on a
    /// connection whose events nobody reads.
    fn request(
        what: &str,
        send: impl FnOnce(&Shared) -> Result<(), ReplyError>,
    ) -> Result<(), WeldError> {
        X11.as_ref()
            .map_err(Clone::clone)
            .and_then(|shared| send(shared).map_err(|error| error.to_string()))
            .map_err(|error| WeldError::BrowserOp(format!("{what} the browser window: {error}")))
    }

    pub(crate) fn window_info(
        parent: RawWindowHandle,
        placement: ViewPlacement,
    ) -> Result<cef::WindowInfo, WeldError> {
        let parent = match parent {
            RawWindowHandle::Xlib(parent) => parent.window,
            RawWindowHandle::Xcb(parent) => parent.window.get().into(),
            _ => {
                return Err(WeldError::PlatformUnsupported(
                    "the parent is not an X11 window",
                ));
            },
        };
        Ok(child(parent, rect(placement)))
    }

    pub(crate) fn place(
        host: &cef::BrowserHost,
        placement: ViewPlacement,
    ) -> Result<(), WeldError> {
        let bounds = ConfigureWindowAux::new()
            .x(placement.x)
            .y(placement.y)
            .width(placement.size.width.max(1))
            .height(placement.size.height.max(1));
        let window = host.window_handle() as u32;
        request("place", |(x11, _)| {
            x11.configure_window(window, &bounds)?.check()
        })
    }

    pub(crate) fn show(host: &cef::BrowserHost, visible: bool) -> Result<(), WeldError> {
        let window = host.window_handle() as u32;
        request("show", |(x11, atoms)| {
            let hidden = [atoms._NET_WM_STATE_HIDDEN];
            let state: &[u32] = if visible { &[] } else { &hidden };
            x11.change_property32(
                PropMode::REPLACE,
                window,
                atoms._NET_WM_STATE,
                AtomEnum::ATOM,
                state,
            )?
            .check()?;
            Ok(x11.flush()?)
        })
    }
}

/// The host's thread is the main thread here (CEF requires it), so the view is used directly.
#[cfg(target_os = "macos")]
mod appkit {
    use cef::ImplBrowser;
    use objc2::{
        ffi::class_addMethod,
        msg_send,
        runtime::{AnyClass, AnyObject, Bool, Imp, Sel},
        sel,
    };
    use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSView};
    use objc2_foundation::{NSPoint, NSProcessInfo, NSRect, NSSize, NSString};

    use super::*;
    use crate::surface::{KeyEvent, KeyEventKind};

    fn view(host: &cef::BrowserHost) -> Result<&NSView, WeldError> {
        // SAFETY: CEF's `CefBrowserHostView`, which lives as long as the browser window; the
        // reference does not outlive the call it is used in.
        unsafe { host.window_handle().cast::<NSView>().as_ref() }
            .ok_or_else(|| WeldError::BrowserOp("the browser has no view".into()))
    }

    /// AppKit measures in points from the bottom left corner unless the parent is flipped.
    fn frame(parent: &NSView, placement: ViewPlacement) -> NSRect {
        let points =
            |width: f64, height: f64| parent.convertSizeFromBacking(NSSize::new(width, height));
        let size = points(placement.size.width.into(), placement.size.height.into());
        let offset = points(placement.x.into(), placement.y.into());
        let y = if parent.isFlipped() {
            offset.height
        } else {
            parent.bounds().size.height - offset.height - size.height
        };
        NSRect::new(NSPoint::new(offset.width, y), size)
    }

    pub(crate) fn window_info(
        parent: RawWindowHandle,
        placement: ViewPlacement,
    ) -> Result<cef::WindowInfo, WeldError> {
        let RawWindowHandle::AppKit(parent) = parent else {
            return Err(WeldError::PlatformUnsupported(
                "the parent is not an AppKit view",
            ));
        };
        // SAFETY: `CefSurfaceConfig::parent_window` is a live view of the host.
        let frame = frame(
            unsafe { parent.ns_view.cast::<NSView>().as_ref() },
            placement,
        );
        answer_sending_event();
        Ok(child(
            parent.ns_view.as_ptr().cast(),
            cef::Rect {
                x: frame.origin.x.round() as i32,
                y: frame.origin.y.round() as i32,
                width: frame.size.width.round() as i32,
                height: frame.size.height.round() as i32,
            },
        ))
    }

    /// Around its nested event loops (`<select>` menus, drags) Chromium's
    /// `ScopedSendingEvent` calls two methods that CEF asks of the application class
    /// (`CefAppProtocol`). The class belongs to the host's window library (SDL3 here), so the
    /// two are added to it; with an application that has them this changes nothing.
    fn answer_sending_event() {
        use std::sync::atomic::{AtomicBool, Ordering};
        static HANDLING: AtomicBool = AtomicBool::new(false);
        extern "C-unwind" fn is_handling(_: &AnyObject, _: Sel) -> Bool {
            HANDLING.load(Ordering::Relaxed).into()
        }
        extern "C-unwind" fn set_handling(_: &AnyObject, _: Sel, handling: Bool) {
            HANDLING.store(handling.as_bool(), Ordering::Relaxed);
        }
        let get: extern "C-unwind" fn(&AnyObject, Sel) -> Bool = is_handling;
        let set: extern "C-unwind" fn(&AnyObject, Sel, Bool) = set_handling;
        let Some(application) = AnyClass::get(c"NSApplication") else {
            return;
        };
        // SAFETY: the implementations have the signatures of the type strings ("B" is the
        // BOOL of arm64); `class_addMethod` leaves an existing method alone.
        unsafe {
            let application: *mut AnyClass = std::ptr::from_ref(application).cast_mut();
            class_addMethod(
                application,
                sel!(isHandlingSendEvent),
                std::mem::transmute::<_, Imp>(get),
                c"B@:".as_ptr(),
            );
            class_addMethod(
                application,
                sel!(setHandlingSendEvent:),
                std::mem::transmute::<_, Imp>(set),
                c"v@:B".as_ptr(),
            );
        }
    }

    pub(crate) fn place(
        host: &cef::BrowserHost,
        placement: ViewPlacement,
    ) -> Result<(), WeldError> {
        let view = view(host)?;
        // SAFETY: the superview is alive while the view is in it.
        if let Some(parent) = unsafe { view.superview() } {
            view.setFrame(frame(&parent, placement));
        }
        Ok(())
    }

    /// Chromium follows the hidden state of its views, and by itself the minimized or covered
    /// state of the window.
    pub(crate) fn show(host: &cef::BrowserHost, visible: bool) -> Result<(), WeldError> {
        view(host)?.setHidden(!visible);
        Ok(())
    }

    /// A key down or up of the host's. Chromium's own view only takes keys inside an AppKit key
    /// event (`RenderWidgetHostViewMac::GetWidgetForKeyboardEvent`), so CEF's `SendKeyEvent` is
    /// dropped here: the view gets the `NSEvent` CEF would have made of it.
    pub(crate) fn send_key(host: &cef::BrowserHost, key: &KeyEvent) -> Result<(), WeldError> {
        let browser = view(host)?;
        let page = || {
            let responder = browser.window()?.firstResponder()?;
            let page = responder.downcast::<NSView>().ok()?;
            page.isDescendantOf(browser).then_some(page)
        };
        let page = page()
            .or_else(|| {
                host.set_focus(1);
                page()
            })
            .ok_or_else(|| WeldError::BrowserOp("the page has no keyboard focus".into()))?;
        // No character: a modifier key.
        let kind = match (key.character, key.kind) {
            (None, _) => NSEventType::FlagsChanged,
            (_, KeyEventKind::KeyUp) => NSEventType::KeyUp,
            _ => NSEventType::KeyDown,
        };
        let mut flags = NSEventModifierFlags::empty();
        flags.set(NSEventModifierFlags::Shift, key.modifiers.shift);
        flags.set(NSEventModifierFlags::Control, key.modifiers.ctrl);
        flags.set(NSEventModifierFlags::Option, key.modifiers.alt);
        flags.set(NSEventModifierFlags::Command, key.modifiers.meta);
        let characters = NSString::from_str(&key.character.map(String::from).unwrap_or_default());
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            kind,
            NSPoint::ZERO,
            flags,
            NSProcessInfo::processInfo().systemUptime(),
            0,
            None,
            &characters,
            &characters,
            false,
            key.native_key_code as u16,
        )
        .ok_or_else(|| WeldError::BrowserOp("AppKit refused the key event".into()))?;
        match kind {
            NSEventType::KeyDown => page.keyDown(&event),
            NSEventType::KeyUp => page.keyUp(&event),
            _ => page.flagsChanged(&event),
        }
        Ok(())
    }

    pub(crate) fn close(browser: &cef::Browser) {
        let Some(host) = browser.host() else { return };
        let Ok(view) = view(&host) else { return };
        // SAFETY: a standard NSObject method. Queued, so the view (whose deallocation tells
        // CEF that the window is gone) goes after DoClose returned and CEF accepted the close.
        unsafe {
            let _: () = msg_send![
                view,
                performSelectorOnMainThread: sel!(removeFromSuperview),
                withObject: None::<&AnyObject>,
                waitUntilDone: false,
            ];
        }
    }
}
