//! Shader warmup (README "First-use GPU stalls and first-launch preparation"): on a launch
//! with a cold GPU cache, a second windowless browser draws the game's CSS effects
//! (`game/roves-effects.json`, written by `roves bundle`) while the game loads under the
//! startup screen. All browsers of the run share Chromium's one GPU process and its pipeline
//! caches, so the game's first use of the same effects finds their shaders compiled.
//!
//! The page (`game_rules::warmup_page`) is a `data:` URL in welding's isolated in-memory
//! profile: no network, no game origin, no host API. The browser is closed as soon as the
//! page reports done, after `PREPARE_HOLD_CAP` at the latest.

use std::time::{Duration, Instant};

use base64::Engine as _;
use dpi::PhysicalSize;
use welding::{
    CefRuntime, CefSurfaceConfig, CefSurfaceEvent, CefSurfaceProducer, HostWgpuContext,
    NavigationEvent,
    windows_cef::{WindowsCefConfig, WindowsCefProducer},
};

use crate::game_rules::{PREPARE_HOLD_CAP, WARMUP_DONE_TITLE};

/// How a warmup ended, for the startup log.
pub(crate) struct Ended {
    pub(crate) reason: &'static str,
    pub(crate) elapsed: Duration,
    pub(crate) frames: u32,
}

pub(crate) struct Warmup {
    producer: WindowsCefProducer,
    started: Instant,
    frames: u32,
    ended: bool,
    close_sent: bool,
}

impl Warmup {
    /// Starts the warmup browser at the game window's size and scale factor (blur radii and
    /// shadows are drawn in device pixels), on the game's paint path.
    pub(crate) fn start(
        runtime: &CefRuntime,
        host: &HostWgpuContext,
        page: &str,
        size: PhysicalSize<u32>,
        scale_factor: f32,
        accelerated: bool,
    ) -> Result<Self, String> {
        let url = format!(
            "data:text/html;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(page)
        );
        let producer = WindowsCefProducer::new(
            runtime,
            WindowsCefConfig {
                surface: CefSurfaceConfig {
                    initial_url: url,
                    initial_size: size,
                    scale_factor,
                    prefer_accelerated: accelerated,
                    ..Default::default()
                },
            },
            host,
        )
        .map_err(|e| e.to_string())?;
        Ok(Self {
            producer,
            started: Instant::now(),
            frames: 0,
            ended: false,
            close_sent: false,
        })
    }

    /// The startup screen waits while this is true.
    pub(crate) fn running(&self) -> bool {
        !self.ended
    }

    /// Once per loop turn: drops the warmup frames, watches for the done title, and ends
    /// (closing the browser) on done, a load error or the cap. `Some` the turn it ends.
    pub(crate) fn step(&mut self) -> Option<Ended> {
        while CefSurfaceProducer::acquire_native_frame(&mut self.producer).is_some() {
            self.frames += 1;
        }
        let mut reason = None;
        while let Some(event) = self.producer.poll_web_event() {
            match event {
                CefSurfaceEvent::Navigation(NavigationEvent::TitleChanged { title })
                    if title == WARMUP_DONE_TITLE =>
                {
                    reason = Some("done");
                },
                CefSurfaceEvent::Navigation(NavigationEvent::LoadError { .. }) => {
                    reason = reason.or(Some("load-error"));
                },
                _ => {},
            }
        }
        if self.ended {
            return None;
        }
        let reason = reason
            .or_else(|| (self.started.elapsed() >= PREPARE_HOLD_CAP).then_some("timeout"))?;
        self.close();
        Some(Ended {
            reason,
            elapsed: self.started.elapsed(),
            frames: self.frames,
        })
    }

    /// Ends the warmup and asks CEF to close its browser (once).
    pub(crate) fn close(&mut self) {
        self.ended = true;
        if !self.close_sent {
            self.close_sent = true;
            let _ = self.producer.close();
        }
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.producer.is_closed()
    }
}
