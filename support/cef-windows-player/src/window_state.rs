//! The window as the player left it: size, position, maximized and full screen, kept in the
//! persistent profile (`window.json`) and used when the next launch creates the window, so the
//! startup screen already has them (README "Window size and full screen").
//!
//! SDL3 offers the calls but no storage, and the maintained window-state crates belong to other
//! window libraries (Tauri, winit). The limits follow Chrome's
//! `WindowSizer::AdjustBoundsToBeVisibleOnDisplay`; unlike Chrome, full screen is restored too.
//!
//! Platform-neutral: the macOS and Linux players compile this file unchanged through `#[path]`.

use std::path::{Path, PathBuf};

use sdl3::VideoSubsystem;
use sdl3::video::{Window, WindowBuilder, WindowFlags};
use serde_json::{Value, json};
use welding::CefSurfaceProducer;

const FILE: &str = "window.json";
/// Smallest size restored: a smaller window would hardly be found again.
const MIN_SIZE: (u32, u32) = (320, 240);
/// Part of the window that must be on a display for its position to be used.
const MIN_VISIBLE: i32 = 100;
/// Room for the title bar: SDL positions are those of the content below it.
const TITLE_BAR: i32 = 32;
/// CDP message id of the full-screen request, apart from `page_init.rs` and `mcp.rs`.
const CDP_ID: i64 = 0x5256_c000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Area {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

impl Area {
    fn right(self) -> i32 {
        self.x.saturating_add_unsigned(self.width)
    }

    fn bottom(self) -> i32 {
        self.y.saturating_add_unsigned(self.height)
    }

    /// Width and height shared with `other`.
    fn overlap(self, other: Area) -> (i32, i32) {
        (
            (self.right().min(other.right()) - self.x.max(other.x)).max(0),
            (self.bottom().min(other.bottom()) - self.y.max(other.y)).max(0),
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Placement {
    /// The window while neither maximized nor in full screen; `None` until it was seen so.
    normal: Option<Area>,
    maximized: bool,
    fullscreen: bool,
}

impl Placement {
    fn parse(text: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(text).ok()?;
        let flag = |name: &str| value.get(name)?.as_bool();
        let normal = match value.get("normal")? {
            Value::Null => None,
            area => {
                let number = |name: &str| area.get(name)?.as_i64();
                Some(Area {
                    x: number("x")?.try_into().ok()?,
                    y: number("y")?.try_into().ok()?,
                    width: number("width")?.try_into().ok()?,
                    height: number("height")?.try_into().ok()?,
                })
            },
        };
        Some(Self {
            normal,
            maximized: flag("maximized")?,
            fullscreen: flag("fullscreen")?,
        })
    }

    fn text(self) -> String {
        let normal = self.normal.map(
            |Area {
                 x,
                 y,
                 width,
                 height,
             }| json!({ "x": x, "y": y, "width": width, "height": height }),
        );
        json!({ "normal": normal, "maximized": self.maximized, "fullscreen": self.fullscreen })
            .to_string()
    }
}

/// The size and position to use for a stored window with the displays of today (their areas
/// without task bars, the primary one first). No position: the system chooses.
fn fit(stored: Area, displays: &[Area]) -> ((u32, u32), Option<(i32, i32)>) {
    let on = displays
        .iter()
        .copied()
        .map(|display| (display, stored.overlap(display)))
        .filter(|(_, (width, height))| *width >= MIN_VISIBLE && *height >= MIN_VISIBLE)
        .max_by_key(|(_, (width, height))| i64::from(*width) * i64::from(*height))
        .map(|(display, _)| display);
    let mut size = (stored.width.max(MIN_SIZE.0), stored.height.max(MIN_SIZE.1));
    if let Some(display) = on.or(displays.first().copied()) {
        size = (size.0.min(display.width), size.1.min(display.height));
    }
    // A title bar above the display could not be dragged back.
    let position = on.map(|display| (stored.x, stored.y.max(display.y + TITLE_BAR)));
    (size, position)
}

/// The window's placement during a run, stored when it closes.
#[derive(Default)]
pub(crate) struct WindowState {
    /// `None` (isolated profile, fixtures): nothing is read or written.
    file: Option<PathBuf>,
    now: Placement,
    /// Whole displays, to tell a full-screen size from a chosen one.
    displays: Vec<Area>,
}

impl WindowState {
    /// The builder of the window, with the stored placement when there is one and `size`
    /// otherwise. The last value is a log line.
    pub(crate) fn restore(
        profile_root: Option<&Path>,
        video: &VideoSubsystem,
        title: &str,
        size: (u32, u32),
    ) -> (Self, WindowBuilder, String) {
        let default = |state, note: &str| {
            let line = format!("window state source=default{note}");
            (state, video.window(title, size.0, size.1), line)
        };
        let Some(file) = profile_root.map(|root| root.join(FILE)) else {
            return default(Self::default(), "");
        };
        let area = |rect: sdl3::rect::Rect| Area {
            x: rect.x(),
            y: rect.y(),
            width: rect.width(),
            height: rect.height(),
        };
        let displays = video.displays().unwrap_or_default();
        let mut state = Self {
            file: Some(file.clone()),
            now: Placement::default(),
            displays: displays
                .iter()
                .filter_map(|display| display.get_bounds().ok().map(area))
                .collect(),
        };
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return default(state, "");
            },
            Err(error) => return default(state, &format!(" error={error}")),
        };
        let Some(stored) = Placement::parse(&text) else {
            return default(state, " error=damaged file");
        };
        let usable: Vec<Area> = displays
            .iter()
            .filter_map(|display| display.get_usable_bounds().ok().map(area))
            .collect();
        let ((width, height), position) = stored
            .normal
            .map_or((size, None), |normal| fit(normal, &usable));
        let mut builder = video.window(title, width, height);
        let mut line = format!("window state source=stored size={width}x{height}");
        if let Some((x, y)) = position {
            builder.position(x, y);
            line += &format!(" position={x},{y}");
        }
        if stored.maximized {
            builder.maximized();
        }
        if stored.fullscreen {
            builder.fullscreen();
        }
        line += &format!(
            " maximized={} fullscreen={}",
            stored.maximized, stored.fullscreen
        );
        state.now = stored;
        (state, builder, line)
    }

    /// Follows the window; call it after every window event. A minimized or hidden window
    /// keeps what it was before.
    pub(crate) fn update(&mut self, window: &Window) {
        let flags = WindowFlags::from(window.window_flags());
        if self.file.is_none() || flags.intersects(WindowFlags::MINIMIZED | WindowFlags::HIDDEN) {
            return;
        }
        self.now.fullscreen = flags.contains(WindowFlags::FULLSCREEN);
        if self.now.fullscreen {
            return;
        }
        self.now.maximized = flags.contains(WindowFlags::MAXIMIZED);
        if self.now.maximized {
            return;
        }
        let ((x, y), (width, height)) = (window.position(), window.size());
        // Where the window manager reports the size before the state.
        let covers = |display: &Area| width >= display.width && height >= display.height;
        if !self.displays.iter().any(covers) {
            self.now.normal = Some(Area {
                x,
                y,
                width,
                height,
            });
        }
    }

    /// Whether the window was restored, or put since, in full screen.
    pub(crate) fn fullscreen(&self) -> bool {
        self.now.fullscreen
    }

    /// Writes the placement; the returned line goes to the log.
    pub(crate) fn save(&self) -> Option<String> {
        let file = self.file.as_ref()?;
        let text = self.now.text();
        Some(match std::fs::write(file, &text) {
            Ok(()) => format!("window state stored {text}"),
            Err(error) => format!("window state not stored error={error}"),
        })
    }
}

/// Puts the window in or out of full screen, as the page asked through the Fullscreen API.
pub(crate) fn page_fullscreen(window: &mut Window, fullscreen: bool) -> String {
    match window.set_fullscreen(fullscreen) {
        Ok(()) => format!("page fullscreen={fullscreen}"),
        Err(error) => format!("page fullscreen={fullscreen} error={error}"),
    }
}

/// A window restored in full screen: the page enters it too, so `document.fullscreenElement`
/// and the game's own button agree with what is on screen. Without a click the Fullscreen API
/// refuses, hence DevTools' `userGesture`. The reply is not needed.
pub(crate) fn enter_page_fullscreen<P: CefSurfaceProducer>(producer: &mut P) -> String {
    let message = json!({
        "id": CDP_ID,
        "method": "Runtime.evaluate",
        "params": {
            "expression":
                "void (document.fullscreenElement || document.documentElement.requestFullscreen().catch(() => {}))",
            "userGesture": true,
        },
    });
    let sent = producer.send_devtools_message(&message.to_string());
    format!("page fullscreen restored ok={}", sent.is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn area(x: i32, y: i32, width: u32, height: u32) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    const MAIN: Area = area(0, 0, 1920, 1040);
    const LEFT: Area = area(-2560, 0, 2560, 1400);

    #[test]
    fn placement_round_trip() {
        for placement in [
            Placement::default(),
            Placement {
                normal: Some(area(-1200, 40, 1000, 700)),
                maximized: true,
                fullscreen: true,
            },
        ] {
            assert_eq!(Placement::parse(&placement.text()), Some(placement));
        }
        for damaged in [
            "",
            "{}",
            r#"{"normal":{"x":1},"maximized":false,"fullscreen":false}"#,
            r#"{"normal":{"x":1,"y":1,"width":-5,"height":9},"maximized":false,"fullscreen":false}"#,
        ] {
            assert_eq!(Placement::parse(damaged), None, "{damaged}");
        }
    }

    #[test]
    fn a_window_still_on_a_display_keeps_its_place() {
        let stored = area(-1200, 40, 1000, 700);
        assert_eq!(fit(stored, &[MAIN, LEFT]), ((1000, 700), Some((-1200, 40))));
    }

    #[test]
    fn a_window_on_a_missing_display_goes_back_to_the_first() {
        assert_eq!(
            fit(area(-1200, 40, 1000, 700), &[MAIN]),
            ((1000, 700), None)
        );
        // Only a corner is left on the display.
        assert_eq!(fit(area(1900, 1000, 800, 600), &[MAIN]), ((800, 600), None));
    }

    #[test]
    fn size_and_title_bar_stay_within_reach() {
        assert_eq!(
            fit(area(0, -50, 4000, 3000), &[MAIN]),
            ((1920, 1040), Some((0, 32)))
        );
        assert_eq!(fit(area(10, 50, 1, 1), &[MAIN]), ((320, 240), None));
        assert_eq!(fit(area(10, 50, 900, 600), &[]), ((900, 600), None));
    }
}
