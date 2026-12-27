//! Windowed view (README "Windowed view"): Chromium presents by itself, so the player sees no
//! frames, but the startup screen must still give way on a frame of the game and not on an
//! empty page. The page's own frames answer that: `requestAnimationFrame` runs once per
//! displayed frame, so a promise that waits for a few of them settles after new content was
//! drawn. It travels on welding's DevTools channel like `page_init.rs`.
//!
//! Platform-neutral (the macOS and Linux players compile it through `#[path]`): no window or GPU
//! API here.

use dpi::PhysicalSize;
use serde_json::{Value, json};
use welding::{CefSurfaceProducer, WeldError};

/// `--roves-view=window` (the Windows player parses its own `--roves-*` list).
#[cfg(not(windows))]
pub(crate) const VIEW_SWITCH: &str = "--roves-view=";

/// Whether the value of `--roves-view` asks for the browser's own window.
pub(crate) fn windowed(value: &str) -> Result<bool, String> {
    match value {
        "window" => Ok(true),
        "offscreen" => Ok(false),
        _ => Err("--roves-view must be window or offscreen".into()),
    }
}

/// The browser's own window. Until it is shown it sits to the right of the player's client
/// area, where the page still runs and paints, and the startup screen stays up.
#[derive(Default)]
pub(crate) struct View {
    pub(crate) shown: bool,
    pub(crate) frames: PageFrames,
}

impl View {
    /// Position at creation, for a client area this large.
    pub(crate) fn parked(size: PhysicalSize<u32>) -> (i32, i32) {
        // An X server reports a window without a visible pixel as fully obscured, and Chromium
        // then stops the page's frames: leave its first column on the client area's last one.
        let visible = i32::from(cfg!(target_os = "linux"));
        (size.width as i32 - visible, 0)
    }

    /// Moves the browser's window over the client area, or next to it.
    pub(crate) fn show<P: CefSurfaceProducer>(
        &mut self,
        producer: &mut P,
        show: bool,
        size: PhysicalSize<u32>,
    ) -> Result<(), WeldError> {
        self.shown = show;
        let (x, y) = if show { (0, 0) } else { Self::parked(size) };
        producer.place_view(x, y)
    }

    /// The client area was resized (and the browser with it): a hidden window moves along.
    pub(crate) fn resized<P: CefSurfaceProducer>(
        &mut self,
        producer: &mut P,
        size: PhysicalSize<u32>,
    ) -> Result<(), WeldError> {
        match self.shown {
            true => Ok(()),
            false => self.show(producer, false, size),
        }
    }
}

/// CDP message ids, apart from the bridge's (`0x5256_0000..`) and `page_init`'s (`0x5256_8000..`).
const CDP_ID_BASE: i64 = 0x5256_C000;
/// The first callback runs before the first frame is drawn and Chromium keeps up to two frames
/// in flight, so the fourth one runs once the first frame reached the screen.
const EXPRESSION: &str = "new Promise(done => { let left = 4; \
     (function frame() { if (left-- > 0) requestAnimationFrame(frame); else done(); })(); })";

#[derive(Default)]
pub(crate) struct PageFrames {
    /// Requests sent so far; the newest one is the only one waited for.
    sent: i64,
    waiting: bool,
    /// Asked for and not sent yet (the browser was not ready), or lost with its document.
    wanted: bool,
    shown: u64,
    fresh: bool,
}

impl PageFrames {
    /// Asks for a frame drawn after this call.
    pub(crate) fn request(&mut self) {
        self.wanted = true;
    }

    /// One loop turn: sends the pending request; the number of the frame that arrived since
    /// the last turn.
    pub(crate) fn step<P: CefSurfaceProducer>(&mut self, producer: &mut P) -> Option<u64> {
        if self.wanted {
            let message = json!({
                "id": CDP_ID_BASE + self.sent + 1,
                "method": "Runtime.evaluate",
                "params": { "expression": EXPRESSION, "awaitPromise": true },
            });
            if producer.send_devtools_message(&message.to_string()).is_ok() {
                self.sent += 1;
                self.waiting = true;
                self.wanted = false;
            }
        }
        std::mem::take(&mut self.fresh).then_some(self.shown)
    }

    /// Consumes `message` when it is the reply to a request.
    pub(crate) fn handle(&mut self, message: &Value) -> bool {
        let Some(id) = message.get("id").and_then(Value::as_i64) else {
            return false;
        };
        if !(CDP_ID_BASE + 1..=CDP_ID_BASE + self.sent).contains(&id) {
            return false;
        }
        if self.waiting && id == CDP_ID_BASE + self.sent {
            self.waiting = false;
            // An error means that the document went away before its frames: ask the next one.
            if message.get("error").is_some() {
                self.wanted = true;
            } else {
                self.shown += 1;
                self.fresh = true;
            }
        }
        true
    }
}
