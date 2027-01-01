# Vendored wgpu-weld (`welding`): Roves changes

Temporary fork under the AGENTS.md exception "fix di librerie che bloccano i giochi": edited
in place, no generated patch files. Exact diffs come from comparing this tree with upstream at
the revision below (or from git history).

## Provenance

- Upstream: <https://github.com/merely-made/wgpu-weld>, commit
  `e991684bab23d0eaea42d418e216317173ace2a9` (main, 2026-11-20), crate `welding` 0.15.0 — the
  exact revision the three CEF players pinned as a git dependency before this fork.
- Copied from that checkout: `welding/` (`Cargo.toml`, `build.rs`, `README.md`, `src/`), the
  repository `LICENSE` (MPL-2.0), `LICENSES.md`, `NOTICE` and `rustfmt.toml`, unchanged. The
  `demo-weld-*` members, design docs, scripts and CI are not vendored.
- `Cargo.toml` here is upstream's workspace root reduced to `members = ["welding"]`; the
  `[workspace.package]`, `[workspace.dependencies]` and `[workspace.lints]` values are verbatim,
  so `welding/Cargo.toml` keeps its `workspace = true` inheritance unchanged.
- Consumers: `support/cef-windows-player` (Windows), `support/cef-macos-gate`,
  `support/cef-linux-gate`, each with
  `welding = { path = "../vendor/wgpu-weld/welding", default-features = false, features =
  ["wgpu-29", "cef-runtime", "cpu-paint-fallback"] }`. Their `Cargo.lock` files changed only
  by dropping welding's `source = "git+…"` line; every dependency, including `grafting` (git,
  locked at `d903cfa`), resolves exactly as before. This directory has no lockfile of its own.
- License: MPL-2.0 (file-level copyleft). Modified upstream files keep their headers; the new
  files `welding/src/cpu_paint.rs` and `welding/src/navigation.rs` carry the MPL-2.0 notice,
  so the changes are available under the same license.

## Changes

### 1. CPU paint fallback through CEF's software OSR path (release blocker)

Problem: welding only implements `OnAcceleratedPaint`. Upstream already declares the
`cpu-paint-fallback` feature, `NativeFrame::CpuBitmap`, `CefSurfaceMode::CpuPaint`,
`CefSurfaceConfig::prefer_accelerated` and an importer arm that uploads a `CpuBitmap`, but no
producer creates a software browser or implements `OnPaint`, and `prefer_accelerated` is
ignored. On a Windows WARP adapter (CI, and machines without a GPU) and on Linux without a
DMA-BUF import device (lavapipe, NVIDIA proprietary, VMs) accelerated OSR yields no
importable frame, so a game window stays black and the Roves startup screen never releases.

Change (CEF's own mechanism, no rendering code of ours):

- `welding/src/cpu_paint.rs` (new): `SoftwarePaint` (view + popup) and `CpuPaintSurface`.
  `OnPaint(type, dirtyRects, buffer, width, height)` copies only the dirty rows of CEF's
  callback-scoped BGRA buffer into a shadow buffer (whole buffer on the first paint or a size
  change) and accumulates the union of the dirty rectangles. `acquire` uploads that union with
  `Queue::write_texture` into one persistent texture (recreated only on resize; usage
  `TEXTURE_BINDING | COPY_DST | COPY_SRC`) and returns it as an ordinary `ImportedTexture`, so
  hosts present it exactly like an imported frame. Texture format: the one the platform's
  accelerated frames use for the same bytes (`Bgra8Unorm` on Windows/macOS,
  `Bgra8UnormSrgb` on Linux).
- `windows_cef`, `linux_cef`, `macos_cef` (`mod.rs` + `cef_backed.rs`): when
  `prefer_accelerated == false` and the feature is on, the browser is created with
  `shared_texture_enabled = 0` (windowless software output); `on_paint` routes to
  `SoftwarePaint`; `surface_mode` reports `CpuPaint`; `acquire_frame` / `acquire_popup` /
  `acquire_native_frame` (a `CpuBitmap` copy) serve the software state; a hidden popup clears
  it. `windowless_frame_rate` (60) and `external_begin_frame_enabled = 0` are unchanged, so
  CEF paints at the same rate in both modes. Without the feature, or with
  `prefer_accelerated == true` (default), behaviour is byte-for-byte upstream's.
- `surface.rs`: `prefer_accelerated` documentation describes the real behaviour (the host
  decides; CEF cannot report up front whether accelerated frames will arrive).
- `native_frame/mod.rs`: the existing `upload_cpu` importer adds `COPY_SRC`, like the
  imported paths, so hosts can read frames back.
- `lib.rs`: declares the module.

Selection policy lives in the hosts (shared `game_rules::paint_path`): software when the
adapter is `DeviceType::Cpu` (WARP, lavapipe/llvmpipe), when Linux
`build_dmabuf_capable_device` fails, or when `ROVES_FORCE_CPU_PAINT=1`.

References: CEF 154 `cef_render_handler_t::on_paint` ("|buffer| will be |width|*|height|*4
bytes in size and represents a BGRA image with an upper-left origin. This function is only
called when cef_window_tInfo::shared_texture_enabled is set to false"; dirty rects in pixel
coordinates), `cef_browser_settings_t::windowless_frame_rate` (maximum `OnPaint` rate), as
generated in `cef-dll-sys` 154.5.0. Chromium (`support/chromium-reference`, `f2700724f59f`):
`components/viz/service/display_embedder/software_output_device_win.cc`
(`SoftwareOutputDeviceWinProxy`: the software compositor draws into a viewport-sized shared
bitmap and hands each frame's damage rect to the browser through
`components/viz/host/layered_window_updater_impl.cc`), the model CEF's OSR software output
follows; uploading only the damaged region mirrors that.

Regression tests: `welding/src/cpu_paint.rs` unit tests (dirty-rect clamping, row-only copies,
accumulation until taken, resize resets, null buffer ignored), run with
`cargo test --no-default-features --features wgpu-29,cpu-paint-fallback --lib` (60 pass) and
without the feature (59 pass). End to end: `cef-windows-player.yml` (WARP fixture with 16
pixel checks, template package startup release, host API launches) and `cef-linux-gate.yml`
(lavapipe fixture colour readback and packaged game, `evidence=software`).

### 2. Main-frame navigation veto (`OnBeforeBrowse`)

Problem: welding implements no `CefRequestHandler::OnBeforeBrowse`, so a host cannot stop a
page from navigating its main frame away. Roves runs one game document on its loopback origin;
a plain `<a href="https://...">` click or a `location.href` assignment committed off the
origin, the player could only notice it afterwards (`AddressChanged`) and close the game, and
the off-origin request had already been sent. External links therefore could not be handed to
the system browser either.

Change:

- `welding/src/navigation.rs` (new, MPL-2.0 notice): `MainFrameNavigationPolicy`
  (`Arc<dyn Fn(&str) -> bool + Send + Sync>`, re-exported from `lib.rs`) and
  `NavigationGuard`. `before_browse` is the shared body of the three backends'
  `on_before_browse`: with a policy, a main-frame navigation whose URL the policy refuses is
  cancelled (return 1) and reported; sub-frame navigations and hosts without a policy are
  untouched. The guard remembers the last vetoed URL so the load handler drops the
  `ERR_ABORTED` (-3) `OnLoadError` that Chromium may raise for the cancelled navigation (only
  that code and URL, once); any other load error is still reported.
- `surface.rs`: `CefSurfaceConfig::main_frame_navigation_policy` (default `None`, i.e.
  upstream behaviour) and `NavigationEvent::NavigationBlocked { url, user_gesture,
  is_redirect }` (CEF's flags), pushed through the same event queue as `NewWindowRequested`.
- `{windows,macos,linux}_cef/{mod.rs,cef_backed.rs}`: the guard is built from the config,
  shared by the request handler (`on_before_browse`) and the load handler (`on_load_error`).

The policy runs synchronously on CEF's UI thread inside the callback (documented: cheap,
non-blocking, no calls back into the producer). It is asked for every main-frame navigation
CEF reports to `OnBeforeBrowse`, including the initial URL, host `navigate_to_url` calls,
reloads and server redirects, so a host policy must allow its own bootstrap and start URLs.
Roves' policy and what it does with the events live in the players
(`support/cef-windows-player/src/external_link.rs`).

References: CEF 154 `cef_request_handler_t::on_before_browse` ("Called on the UI thread
before browser navigation. Return true (1) to cancel the navigation or false (0) to allow the
navigation to proceed"; `user_gesture`, `is_redirect`), as generated in `cef` 154.5.0
(`ImplRequestHandler::on_before_browse`).

Regression tests: `welding/src/navigation.rs` unit tests (no policy never vetoes; the policy
decides; the abort echo is consumed once and only for `ERR_ABORTED` on the vetoed URL), run
with `cargo test --no-default-features --features wgpu-29,cpu-paint-fallback --lib` (62
pass). End to end: the macOS and Linux player-fixture CI steps (a click-initiated off-origin
`location.href` must be vetoed and reported, the document must stay, a single load-end).

### 3. Linux: wait for the request context before creating the browser

`welding/src/profile.rs` (`create_initialized`, `ContextReadyHandler`) and
`welding/src/linux_cef/mod.rs`. The Linux producer created its per-producer request context
and called `browser_host_create_browser_sync` after a single `do_message_loop_work`. A
disk-backed child context initializes asynchronously, so creation intermittently returned
None (seen in the Roves Linux CI, about half of the MCP fixture launches, with no CEF log
line). The context is now created with a `RequestContextHandler` and CEF is pumped until
`on_request_context_initialized` fires (10 s limit, then a `SurfaceCreation` error), the
same readiness rule the macOS backend already applies through `prepare_profile`.
Tests: the Roves Linux gate CI (every packaged launch creates its browser this way).
Upstream: belongs with the issue for the Linux backend; removal once upstream waits for
initialization.

### 4. JavaScript dialogs and file choosers answered by the host

Problem: welding sets no `CefJSDialogHandler` or `CefDialogHandler`. A windowless browser has
no parent window, so CEF's default JavaScript dialogs cannot run:
`CefJavaScriptDialogManager::CanUseChromeDialogs` (CEF 154,
`libcef/browser/javascript_dialog_manager.cc`) logs "Default dialog implementation requires a
parent window handle; canceling the JS dialog", and the page sees `alert` return at once,
`confirm` false and `prompt` null. File choosers have no owner window either.

Change:

- `welding/src/dialogs.rs` (new): `DialogId`, `JsDialogKind`, `FileDialogMode` (re-exported
  from `lib.rs`), the pending-callback store, and the two CEF handlers shared by the three
  backends (`handlers::WeldJsDialogHandler`: `on_jsdialog`, `on_before_unload_dialog`,
  `on_reset_dialog_state`; `handlers::WeldDialogHandler`: `on_file_dialog`) with the answer
  helpers.
- `surface.rs`: `CefSurfaceConfig::handle_dialogs` (default `false`: CEF's default handling,
  i.e. upstream behaviour), `NavigationEvent::JsDialogRequested { id, kind, origin, message,
  default_prompt }` and `FileDialogRequested { id, mode, title, default_path, accept_filters
  }`, and `CefSurfaceProducer::answer_js_dialog(id, accepted, user_input)` /
  `answer_file_dialog(id, paths)` (default: unsupported).
- `{windows,macos,linux}_cef/{mod.rs,cef_backed.rs}`: the client returns both handlers; the
  producer owns the store and implements the two answer methods.

With `handle_dialogs` on, each dialog is reported and its callback held (CEF documents both
callbacks as answerable later) until the host answers; an unanswered JavaScript dialog keeps
the page's JavaScript blocked, which is why the flag is opt-in, like permissions and auth.
Roves shows them with SDL3 (`support/cef-windows-player/src/page_dialogs.rs`).

References: CEF 154 `cef_jsdialog_handler_t`, `cef_dialog_handler_t`, as generated in `cef`
154.5.0 (`ImplJsdialogHandler`, `ImplDialogHandler`, `JsdialogCallback::cont`,
`FileDialogCallback::cont`/`cancel`).

Regression tests: `welding/src/dialogs.rs` unit tests (ids, opt-in); end to end the Roves
player CI (not yet automated: a dialog needs a click on an SDL message box).

### 5. Windows frame hand-off: a wait that waits, and no wait on the host thread

Problem: `D3d11CallbackFrameCopier::flush_and_wait_for_gpu` polled a D3D11 event query and
stopped at `GetData(..).is_ok()`. A pending query answers `S_FALSE`, a success HRESULT that
windows-rs maps to `Ok(())`, so the function returned at once and CEF could recycle its pooled
texture while the copy was still queued. On the host side `import_owned_dx12_callback_frame`
blocked the window thread on every frame until its 1-texel cache-visibility copy had run.

Change (`native_frame/dx12.rs`): the copier signals an `ID3D11Fence` after the copy and waits
for its event (`SetEventOnCompletion`, 2 s limit; needs D3D11.4, Windows 10 1703). The import
submits the 1-texel copy without waiting: the host samples the texture in a later submission
of the same queue.

Upstream state: 0.15.1 fixes the query check (`data != 0`, with 1 ms sleeps between polls) and
drops the host wait only in its new reusable-texture path. Removal: when the player moves to
that release and its pool measures at least as well.

### 6. Configurable frame rate

Problem: all three producers hard-code `windowless_frame_rate: 60`, so games stay at 60 fps on
faster displays.

Change: `CefSurfaceConfig::frame_rate` (default 60, upstream behaviour) and
`CefSurfaceProducer::set_frame_rate` (`CefBrowserHost::SetWindowlessFrameRate`) in the three
backends. Only the Windows player sets them so far. Upstream main still hard-codes 60.
Removal: when upstream exposes the rate.

### 7. Host-driven page frames (Windows)

Problem: every producer sets `external_begin_frame_enabled: 0`. Windowless Chromium then paints
on a timer (`DelayBasedBeginFrameSource`), unsynchronised with the host's vsync, so hosts drop
some page frames and repeat others.

Change: `CefSurfaceConfig::external_begin_frame` (default `false`, upstream behaviour) and
`CefSurfaceProducer::send_begin_frame` (`CefBrowserHost::SendExternalBeginFrame`) in the Windows
backend. `CefSurfaceProducer::wait_frame` waits briefly for the frame that was asked for: a frame
that lands just after the host's poll otherwise shows the previous one again, and is itself
replaced by the next. Removal: when upstream exposes external begin frames.

### 8. Windowed browsers

Problem: every producer is off-screen, so each page frame is captured, copied and presented again
by the host. For a host whose window shows only the page that costs about 40 ms of input latency
and most of the presentation CPU (`docs/ROVES_PERFORMANCE.md`, windowed prototype).

Change: `CefSurfaceConfig::parent_window` creates the browser as a child window of the host's
(`WindowInfo::set_as_child`, Alloy style) and Chromium presents by itself. Navigation veto,
dialogs, DevTools, scripts and synthetic input are the same code in both modes;
`surface_mode()` reports `Windowed` and no frame is ever acquired. The cursor handler leaves the
pointer to Chromium. `resize` and `place_view` move the child window, `set_visible` tells the page
whether it is on screen and `host_window_moved` is `NotifyMoveOrResizeStarted`. Off by default
(`None`, upstream behaviour). `src/native_view.rs` holds what differs per platform:

- Windows (`windows`): `SetWindowPos` on CEF's window; visibility hides Chromium's widget window
  inside it, so the page gets `visibilitychange` and no resize (`WasHidden` only works off-screen,
  and a zero size reached the page as a 14x14 resize while its frames went on). Chromium's widget
  has `WS_THICKFRAME`, and Windows caps such a window at the size of the desktop
  (`SM_CXMAXTRACK`): the style is dropped once the browser exists, or a larger host window shows
  a strip without the page. `DoClose` posts
  `WM_CLOSE` to the child: CEF only closes the top-level window, which this kind of host keeps
  until the browser is gone.
- Linux/X11 (`x11rb`): `ConfigureWindow` and `_NET_WM_STATE_HIDDEN` on CEF's window, which passes
  both on to Chromium's, as cefclient does; CEF closes its own window. `ime_commit_text` becomes
  DevTools `Input.insertText`, because CEF's IME calls are off-screen only. CEF creates its window
  with the default visual and the parent's colormap: a parent of another visual makes the X server
  refuse it (`BadMatch`) and the browser never gets a window, so the host's window must use the
  default visual (with SDL3: `SDL_VIDEO_X11_NODIRECTCOLOR=1`).
- macOS (`objc2-app-kit`): the frame and hidden state of CEF's `NSView`; `DoClose` queues
  `removeFromSuperview`. CEF asks the application class for `isHandlingSendEvent` and
  `setHandlingSendEvent:` (`CefAppProtocol`), which Chromium calls around `<select>` menus and
  drags: they are added to `NSApplication`, since the class in use is the window library's.
  Host keys
  go to Chromium's view as the `NSEvent` CEF would have built, and host text as DevTools
  `Input.dispatchKeyEvent`: Chromium's own view drops CEF's `SendKeyEvent`
  (`RenderWidgetHostViewMac::GetWidgetForKeyboardEvent` needs an AppKit key event in progress).

Libraries: `x11rb` 0.14 (MIT/Apache-2.0) and `objc2-app-kit` 0.3 (Zlib/Apache-2.0/MIT, the family
already used here) instead of hand-written bindings; SDL3 has no call for a foreign child window.
Removal: when upstream offers windowed browsers; otherwise propose it there.

### 9. Full screen of the page

Problem: `requestFullscreen()` succeeds, the page fills its view, and the host never learns that its
window should change too.

Change: `NavigationEvent::FullscreenChanged { fullscreen }` from CEF's `OnFullscreenModeChange`, in
the display handler of the three producers. Checked by the players' runs (`page fullscreen=...`).
Removal: when upstream reports it; it can be proposed there as it is.

### 10. Languages of the page

Problem: CEF takes the languages of the page only from `CefSettings`, and `CefRuntimeConfig` does
not expose them, so `navigator.language` is `en-US` on every computer.

Change: `CefRuntimeConfig::accept_language_list: Option<String>`, passed to
`CefSettings::accept_language_list` (default `None`, no behaviour change). Checked by the players'
MCP fixture smoke (`SDL_PREFERRED_LOCALES=it_IT`).
Removal: when upstream exposes it; it can be proposed there as it is.

## Upstream

Not opened yet (no credentials in this session); see `TODO.md`. Prepared texts:

**Issue — "CPU paint fallback is declared but no producer implements OnPaint"**

> `welding` 0.15.0 (e991684) declares `cpu-paint-fallback`, `NativeFrame::CpuBitmap`,
> `CefSurfaceMode::CpuPaint` and `CefSurfaceConfig::prefer_accelerated`, but every producer
> hard-codes `shared_texture_enabled: 1`, no render handler implements `on_paint`, and
> `prefer_accelerated` is never read. Where accelerated OSR delivers nothing importable —
> Windows WARP (`Microsoft Basic Render Driver`, also used on machines without a GPU),
> Linux without a DMA-BUF import device (lavapipe, NVIDIA proprietary, many VMs) — the host
> gets no frame at all and the surface stays black. Expected: with the feature enabled and
> `prefer_accelerated = false`, the producer creates the browser with
> `shared_texture_enabled = 0` and serves `OnPaint` BGRA frames through `acquire_frame`.
> Reproduction: run any demo on a WARP adapter (`DeviceType::Cpu`) or on lavapipe; no
> `OnAcceleratedPaint` arrives.

**Pull request — "Implement the OnPaint CPU fallback in all producers"**

> Implements the declared `cpu-paint-fallback` path. `prefer_accelerated = false` (with the
> feature) creates the browser with `shared_texture_enabled = 0`; `OnPaint` copies only the
> dirty rows of CEF's BGRA buffer into a shadow buffer, and `acquire_frame` uploads the union
> of the dirty rectangles with `Queue::write_texture` into one persistent texture (recreated
> on resize) returned as a normal `ImportedTexture`, so hosts need no new code path. Popups
> use a second surface; `surface_mode()` reports `CpuPaint`; `acquire_native_frame()` returns
> a `CpuBitmap`. The texture format matches each platform's accelerated frames. The default
> (`prefer_accelerated = true`) is unchanged. The host chooses the mode (CEF cannot report in
> advance whether accelerated frames will arrive), e.g. on `DeviceType::Cpu` or when
> `build_dmabuf_capable_device` fails. Unit tests cover dirty-rect clamping and accumulation;
> verified downstream on WARP and lavapipe CI. Fixes #<issue>.

**Issue — "No way to veto main-frame navigations (OnBeforeBrowse)"**

> `welding` implements no `CefRequestHandler::OnBeforeBrowse`. A host that must keep its
> surface on one origin (an embedded app or game) can only observe an off-origin commit
> after the fact (`AddressChanged`), when the request has already been sent and the document
> replaced, and cannot route the link to the system browser instead. Expected: an optional
> host policy consulted for main-frame navigations, with refused ones cancelled and
> reported like `NewWindowRequested`.

**Pull request — "Optional main-frame navigation policy via OnBeforeBrowse"**

> Adds `CefSurfaceConfig::main_frame_navigation_policy: Option<Arc<dyn Fn(&str) -> bool +
> Send + Sync>>` (default `None`, no behaviour change) and
> `NavigationEvent::NavigationBlocked { url, user_gesture, is_redirect }`. All three
> backends implement `on_before_browse`: for a main-frame navigation the policy refuses, the
> navigation is cancelled and the event pushed. The `ERR_ABORTED` load error CEF may report
> for the cancelled navigation is dropped (only for the vetoed URL, once). Unit tests cover
> the guard; verified downstream on macOS and Linux CI. Fixes #<issue>.

## Removal criteria

Drop this directory and return the three players to a git/crates.io `welding` dependency
when an upstream release implements both the `OnPaint` fallback (equivalent behaviour:
`prefer_accelerated = false` gives software frames through `acquire_frame`), with the WARP and
lavapipe CI gates passing against it, and a main-frame navigation veto equivalent to change 2
(the players' `main_frame_policy` adapted to its API), with the macOS/Linux player-fixture
external-link checks passing, and host-answered JavaScript and file dialogs equivalent to
change 4. Until then re-check upstream at each welding bump; any
other welding update must be merged into this copy by hand and recorded here.
