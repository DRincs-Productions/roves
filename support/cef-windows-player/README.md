# Roves CEF player for Windows (CEF accelerated OSR -> wgpu-weld -> wgpu)

The Windows desktop player of Roves. Chromium (through CEF 154, its own V8 running the game)
paints into a GPU texture that welding (merely-made/wgpu-weld) and grafting hand to a
Roves-owned wgpu 29 DX12 device, without a CEF fork, without a CPU copy on the presentation
path and with the Windows sandbox on. SDL3 owns the window, the event pump and input; SDL3
mouse, wheel, keyboard and text events are forwarded through welding. Without an importable
GPU the player falls back to CEF's software paint ("Software paint" below). The macOS and
Linux players (`support/cef-macos-gate`, `support/cef-linux-gate`) reuse its pure modules
through `#[path]`; `release.yml` publishes all three.

History: the prototype also composed the CEF frame with Netrender (Vello) to compare it with
a plain wgpu blit. That comparison ended on 2026-11-26 and the Netrender path, its
shared-device proof and their receipts were removed; the git history keeps them. The
`--roves-sustained` warmup-stall diagnostic it produced remains: when a sustained sample is
rejected, the player prints `stall-trace` lines (the last 128 redraws, `src/stall.rs`) and a
`stall-mailbox` line (one observational poll of welding's mailbox), and forwards welding and
grafting `warn`/`error` log records as `upstream-log` lines.

## Real-game mode (`--roves-game-dir`, opt-in, implemented; CI loading gate only, no real game run yet)

Purpose: play an **unmodified built game** through the same CEF accelerated OSR -> welding ->
wgpu path, and capture presentation with PresentMon next to Chrome. Without
`--roves-game-dir` nothing changes: fixture, checks, timings, sustained mode, defaults and the
CI gates are the same code paths. The only shared-path additions are a `popup refused` log
line (the fixture opens none; game mode logs `external link ...` instead, "External links"
below) and, on a winit event-loop error, running the normal cleanup before exit 1.

What it does (`src/game.rs`, `src/game_rules.rs`, hooks in `src/app.rs`; the SDL3 -> welding input path is `src/input.rs`, shared with the macOS and Linux players through `#[path]`, with the Win32 key codes in `src/keys.rs`; the window-icon decoding is `src/window_icon.rs`, also shared):

- **Loading.** The stage-1 window probe's loopback server
  (`support/cef-windows-player/src/server.rs`, compiled here with `#[path]`:
  axum + tower-http `ServeDir`, bound to `127.0.0.1` only, `..` rejected, MIME and Range from
  the library, plus the conservative cache policy in "Loopback cache policy" below) serves the
  directory, bound before CEF starts. Port 0 (default) gives each run
  its own origin; `--roves-port=<n>` fixes it. The producer opens `http://127.0.0.1:<port>/`
  with an opaque white background (Chrome's default; the fixture stays transparent) and is
  composed by the wgpu blit (this branch has no other composition). The directory must contain
  `index.html`. The server stops after `cef::shutdown`.
- **Profile.** CEF's root cache is `--roves-cache-dir` (default: a fresh directory under
  `%TEMP%` per run, made absolute) and the page gets welding's per-producer on-disk profile at
  `<cache-dir>\game-profile` (welding requires it inside the root cache). Every default run is
  therefore isolated and starts empty; reusing the same `--roves-cache-dir` **and**
  `--roves-port` keeps `localStorage`/IndexedDB saves (storage is keyed by origin). The
  packaged launch does this automatically ("Saves and the player profile" below).
- **Origin and security.** No script is injected, no `execute_script`, no host object or
  message bridge is exposed (welding's renderer handler only answers host-initiated
  evaluation requests, which game mode never sends); there is no Deno in this process. The
  sandbox path is the probe's (bootstrap.exe broker, `CefSandboxMode::Sandboxed`, exit 3
  without it). **Single document**: the producer is created with welding's main-frame
  navigation veto (`CefSurfaceConfig::main_frame_navigation_policy`, CEF `OnBeforeBrowse`;
  vendored welding change 2) and the policy `external_link::main_frame_policy`: main-frame
  navigations on `http://127.0.0.1:<port>` (exact origin match, unit-tested: the game URL,
  same-origin links and same-origin reloads) proceed, `about:blank` proceeds only as the
  page-marker bootstrap before the game started, everything else (another origin, `file:`,
  `data:`, `javascript:`, a server redirect off the origin, `about:blank` later) is cancelled
  **before its request is sent** and the game document stays. A main frame that still commits
  off the origin (a backstop; the veto should make it impossible) is logged as
  `FAIL game main frame left the loopback origin: <url>` and the browser is closed (exit 1).
  History API and fragment routes stay on the origin and are logged as `address <url>`. A
  main-frame `load-end` that is not 2xx/304 or not on the origin is a `FAIL`; the first
  accepted one marks the game loaded.
- **External links** (`src/external_link.rs`, shared with the macOS and Linux players through
  `#[path]`, unit-tested in `support/cef-host-api-tests`). Popups (`window.open`,
  `target=_blank`) stay refused by welding (`NewWindowRequested`) and vetoed off-origin
  navigations arrive as `NavigationBlocked`; for both the player decides: the URL is opened in
  the system browser (`open::that_detached`, the `open` crate: `ShellExecute`-equivalent
  `Start-Process` on Windows, `/usr/bin/open` on macOS, `xdg-open` on Linux) only when it is
  `http`/`https` (with a host) or `mailto`, not on the game origin, the navigation carries
  CEF's user-gesture flag (a real click on a link or a script running inside its user
  activation), and no other external open happened in the last second. Everything else
  (`file:`, `javascript:`, `data:`, custom schemes such as `steam://`, script-initiated opens
  without a gesture, a burst) is refused. Log lines carry the URL reduced to scheme and host,
  never its path or query: `external link opened url=https://example.com via=popup|navigation
  launched=true`, `external link refused url=... via=... reason=scheme|no-user-gesture|
  rate-limited|game-origin|invalid-url`, `external link open failed ... error=...`. Test-only
  environment `ROVES_TEST_EXTERNAL_OPEN_LOG=1` (CI): accepted links are logged with
  `launched=false` and no browser is started.
- **Input** (welding's maintained `CefSurfaceProducer` API; physical pixels, welding converts
  to DIP): cursor moves, left/middle/right buttons with held-button modifiers, wheel
  (`LineDelta` x 120 = `WHEEL_DELTA` per notch, `PixelDelta` as is), Shift/Ctrl/Alt/Meta.
  Keyboard: `RawKeyDown`, one `Char` per typed BMP character (`wParam` = the character), and
  `KeyUp`; `windows_key_code` is the virtual key of the SDL keycode (`VkKeyScanW` for
  characters; for keycodes without a character, `SDLK_SCANCODE_MASK | scancode`, a fixed
  table unit-tested in `src/game_rules.rs`) with left/right modifiers folded to
  VK_SHIFT/VK_CONTROL/VK_MENU (what a real `WM_KEYDOWN` carries). CEF 154 derives the DOM
  `key` only from this value (`PlatformKeyMap::DomKeyFromKeyboardCode`), so a key missing
  from the table reaches the page as `key="Unidentified"`, `keyCode` 0; the table covers the
  keys SDL 3.4.16's Windows scan-code table produces that have a fixed Win32 virtual key
  (navigation, arrows, keypad, F1-F24, CapsLock, ScrollLock, Pause, PrintScreen,
  ContextMenu, modifiers, volume/media/browser keys, the Japanese Convert/NonConvert keys:
  scan `0079`/`007B`, VK_CONVERT/VK_NONCONVERT, `key` `Convert`/`NonConvert` on every
  layout in Chromium's `platform_key_map_win.cc`). Left unmapped because Chromium's `key`
  for them is layout-dependent or printable: KanaMode, Lang1/Lang2, IntlRo, IntlYen,
  NumpadComma, NumpadEqual; Help stays unmapped too. Not reproduced (unverified on hardware):
  the keypad's NumLock-off virtual keys (SDL reports `SDLK_KP_*` either way, so Numpad6 stays
  VK_NUMPAD6), Ctrl+Pause as anything but Pause (SDL's table maps both scan codes `E046` to
  `SDL_SCANCODE_PAUSE`), and AltGr as `AltGraph` (welding's `EventModifiers` has no CEF
  extended-key flag).
  `native_key_code`
  is a **Windows scan code**, not an `lParam`: CEF 154
  (`CefBrowserPlatformDelegateNativeWin::TranslateUiKeyEvent`, CEF commit 14c5a089e845,
  `libcef/browser/native/browser_platform_delegate_native_win.cc`) passes it unchanged to
  `ui::KeycodeConverter::NativeKeycodeToDomCode`, an exact lookup in the Windows column of
  Chromium's `dom_code_data.inc`: make code with `0xE0` in the high byte for extended keys
  (ArrowRight `E04D`, Numpad6 `004D`, PrintScreen `E037`, Help `E03B`, Pause `0045`). A value
  matching no entry leaves `KeyboardEvent.code` empty (CI run 45075636992 on `34cb3726e95`:
  the former `lParam` value gave `key=ArrowRight keyCode=39 code=""`). Sources, in order:
  Pause is always `0045` (SDL 3.4.16's Windows backend rewrites it to `E046`/`E145`);
  otherwise SDL's `SDL_KeyboardEvent.raw`, which that backend fills with exactly this form, is
  used unchanged (welding forwards it to CEF unchanged too). Only when `raw` is 0 (no scan
  code, e.g. an event pushed into the queue) the code falls back to
  `MapVirtualKeyW(vk, MAPVK_VK_TO_VSC_EX)` and, if Windows returned no prefix, adds `0xE0`
  for a fixed list of SDL scancodes validated against Chromium's table (Insert..ArrowUp,
  NumLock, NumpadDivide, NumpadEnter, ContextMenu, MetaLeft/Right, ControlRight, AltRight).
  The fallback is limited: Windows maps VK_RIGHT to the keypad's `4D`, so the prefix comes
  from the SDL scancode; keys whose virtual key maps to a different low byte cannot be
  rebuilt (VK_HELP gives `0063`, not `E03B`; PrintScreen likewise) and keep whatever Windows
  returns, 0 = `code` empty. `Char` events carry `native_key_code` 0 (SDL text has no scan
  code; the former 1 was Escape's). Focus is given to the browser after the first imported
  frame and on every `Focused(true)`; `Occluded` maps to `set_visible`; `ScaleFactorChanged` to
  `set_scale_factor`; the page's cursor shape is applied to the window (hidden for `none`).
  Resize is the probe's existing path (surface reconfigure + `producer.resize`). User input
  (mouse motion, buttons, wheel, key down/up, text input) is **discarded until the accepted
  game load-end has been handled**: before CEF's `on_after_created` welding has no browser
  host and refuses page input, and there is no page to receive it. Evidence: CI run
  45073519738 logged `input rejected` for a welding mouse-input operation before
  `load-start`; that log does not say which SDL mouse event produced it. The exact event is
  unknown — most likely the initial cursor motion SDL queues for the window under the cursor —
  and the new `event=<kind>` log below will confirm it on the next rerun. Window lifecycle, visibility, focus, scale, resize
  and close events are always handled (welding stores visibility/scale for the browser it is
  creating); the test hooks push their events only after load-end. The rule is unit-tested in
  `src/game_rules.rs` (`forward_input`). The first discarded event is logged as `input
  discarded before the game load-end ... event=<kind>`; after load-end nothing is discarded
  and any welding refusal is logged once as `input rejected` (a CI failure). Both are counted
  at close: `game input forwarded=<n> rejected=<n> discarded_before_load_end=<n>
  console_messages=<n>`.
- **Minimized/hidden window (every mode).** While SDL reports the window minimized or
  hidden the host does no wgpu frame work (no import, compose, acquire or present); the loop
  waits on SDL events for at most 16 ms per turn and still handles CEF events, the load
  timeout, auto-close and OS close. In game mode `Minimized`/`Hidden`/`Occluded` also call
  `set_visible(false)` (CEF `WasHidden`), and `Restored`/`Maximized`/`Shown`/`Exposed`
  `set_visible(true)`. Resume is decided from the window flags, re-reads the pixel size
  (changes while suspended are deferred) and re-presents the last imported frame at once;
  welding's latest-frame slot then delivers the newest paint. Log lines:
  `frame work suspended reason=... phase=... imported=<n> presented=<n>`,
  `frame work resumed reason=... suspended_ms=<n> idle_ticks=<n> ...`,
  `resume first-present after_ms=<n> fresh_import=<bool> generation=...` and
  `resume first-import after_ms=<n> generation=<n>`. Occlusion alone keeps presenting.
  A suspension during the `--roves-sustained` warmup/sample rejects it (as a resize does).
  Chromium f2700724 reference: `ui/compositor/compositor.cc` `Compositor::SetVisible` and
  `components/viz/service/display/display_scheduler.cc` `SetVisible`/`ShouldDraw` stop
  drawing while the display is invisible but keep the message loop running;
  `ui/views/win/hwnd_message_handler.cc` `OnSize(SIZE_MINIMIZED)` drives it on Windows;
  native occlusion throttling (`ui/aura/window_tree_host.cc`) is a separate, feature-gated
  path not reproduced here.
- **Scripted minimize/restore (`--roves-test-minimize-ms=<ms>`, tests only).** Game mode
  only. `<ms>` after the accepted load-end the probe calls `SDL_MinimizeWindow`, waits until
  frame work is suspended, holds it suspended for 1500 ms, then calls `SDL_RestoreWindow`
  and waits for the resume; the window manager reports both transitions through ordinary
  SDL window events, so suspension and resume go through the same path as a user's
  minimize. The cycle is advanced from the loop's deadline handling, which also runs on
  suspended turns: the restore request is itself evidence that deadlines are serviced while
  suspended. It fails (`FAIL test minimize ...`, then close) if frame work is suspended
  before the scripted minimize, is not suspended within 10 s of the request, resumes during
  the hold, is not resumed within 10 s of the restore request, or if either SDL call fails;
  an unfinished cycle at exit is also a `FAIL`. `--roves-auto-close-ms` waits for the cycle
  to finish. Log lines: `test minimize requested ok=<bool> hold_ms=1500`,
  `test restore requested ok=<bool> idle_ticks=<n>`, `test minimize cycle complete`. Not
  meant for players; the flag only exists to make the suspension path testable in CI.
- **Synthetic click (`--roves-test-click-ms=<ms>`, tests only).** Game mode only, and not
  together with `--roves-test-minimize-ms` or `--roves-test-key-ms` (one test hook per run).
  `<ms>` after the accepted
  load-end the probe pushes one left `MouseButtonDown` + `MouseButtonUp` at SDL window point
  (100, 60) (logical coordinates) into the SDL event queue with `SDL_PushEvent` (sdl3 0.20
  `EventSubsystem::push_event`), stamped with a sentinel mouse id (`0x524F5645`). They come
  back through the loop's ordinary `poll_iter` -> `window_event` -> `Input` -> welding
  `send_mouse_input` path (CEF `SendMouseClickEvent`, click count 1); only events carrying
  the sentinel id count for the test. The page must log `roves-test-click-received` (alone or
  followed by a space) from a click handler on the loopback origin. Required, in order:
  request pushed, button down forwarded, button up forwarded (welding accepted each call),
  then the marker; anything else fails (`FAIL test click ...`, then close): a push error, a
  welding refusal, up before down, extra synthetic events, the marker before the click was
  forwarded or more than once, or any step not done within 10 s of the request; an
  unfinished sequence at exit is also a `FAIL`. `--roves-auto-close-ms` waits for it. Log
  lines: `test click requested x=100 y=60 window_id=<n> pushed=<bool>`,
  `test click forwarded event=down|up ok=<bool>`, `test click marker received`,
  `test click complete`. **Coverage and limits:** this exercises the SDL queue, the probe's
  SDL -> welding mouse translation and CEF/Blink delivery of a trusted DOM `click` to the
  element under the point. It is a synthetic SDL event, not a physical mouse or the Win32
  message path SDL builds events from; it proves no gameplay, no visual result and no
  presented frame. The point maps to CSS pixels only through the window/display scale (the
  CI fixture's 200x120 px target tolerates scales up to about 1.6). Mouse motion, the other
  buttons, keyboard, text input, wheel and browser focus are **not** covered by this hook.
- **Synthetic key (`--roves-test-key-ms=<ms>`, tests only).** Game mode only, and not
  together with `--roves-test-minimize-ms` or `--roves-test-click-ms` (one test hook per run,
  so a result is attributable to one hook). `<ms>` must be a whole number from 0 to 600000
  (anything else is a usage error). `<ms>` after the accepted load-end the probe pushes one
  `KeyDown` + `KeyUp` with SDL keycode and scancode `Right` (ArrowRight: layout-independent,
  no character), no modifiers, `repeat=false` and a sentinel keyboard id (`0x524F5645`) into
  the SDL event queue with `SDL_PushEvent` (sdl3 0.20 `EventSubsystem::push_event`, whose
  `to_ll`/`from_ll` round-trip key events). They come back through the loop's ordinary
  `poll_iter` -> `window_event` -> `Input` -> welding `send_keyboard_input` path, the same
  translation as a real key (`RawKeyDown`/`KeyUp`, VK_RIGHT). The pushed events have `raw` 0,
  so `native_key_code` takes the fallback: `MapVirtualKeyW` gives `4D` (Numpad6) and the SDL
  scancode `Right` restores `E04D`; physical keys use SDL's `raw` instead. Only events
  carrying the sentinel id count
  for the test. The page must log `roves-test-key-received type=keydown ...` and then
  `roves-test-key-received type=keyup ...` from the loopback origin. Required, in order:
  request pushed, key down forwarded, key up forwarded (welding accepted each call), the
  keydown marker, the keyup marker; anything else fails (`FAIL test key ...`, then close): a
  push error, a welding refusal, up before down, extra synthetic events, a marker before the
  key was forwarded, keyup before keydown, a repeated marker, a marker with any other `type=`
  (for example `keypress`), or any step not done within 10 s of the request; an unfinished
  sequence at exit is also a `FAIL`. `--roves-auto-close-ms` waits for it.
  `--roves-test-key=ArrowRight|CapsLock` (exact case, only together with
  `--roves-test-key-ms`, otherwise a usage error; default `ArrowRight`) selects the key: two
  fixed regression keys, not a general key-injection API. `CapsLock` pushes SDL keycode and
  scancode `CapsLock` with `raw` 0, the same way: `non_character_virtual_key` gives
  VK_CAPITAL (`0x14`) and `MapVirtualKeyW` gives scan code `3A` with no `0xE0` prefix, which
  Chromium f2700724 maps to DOM `code` `CapsLock` (`ui/events/keycodes/dom/dom_code_data.inc`
  Windows column `0x003a`) and `key` `CapsLock` (`ui/events/keycodes/platform_key_map_win.cc`
  `{VKEY_CAPITAL, DomKey::CAPS_LOCK}`), `keyCode` 20. Log lines:
  `test key requested key=Right|CapsLock window_id=<n> pushed=<bool>` (the SDL key name),
  `test key codes event=down|up raw=<hex> usage=<hex> windows_key_code=<hex>
  native_key_code=<hex>` (diagnostic, not gated), `test key forwarded event=down|up ok=<bool>`,
  `test key marker received kind=Down|Up`,
  `test key complete`. The DOM fields (`key`, `code`, `keyCode`, `repeat`, `isTrusted`) are
  asserted by the CI fixture, not by the probe. **Coverage and limits:** this exercises the
  SDL queue, the probe's SDL -> welding key translation and CEF/Blink delivery of one trusted
  `keydown`/`keyup` pair. It is a synthetic SDL event, not a physical keyboard or the Win32
  message path SDL builds key events from. It proves no text input, `Char`/`keypress`, IME,
  modifier, lock-state toggle (the CapsLock press sends no modifier flags and the probe
  tracks no lock state), auto-repeat or other-layout behaviour. Nor does it prove browser focus: Chromium
  f2700724 forwards key events without a focus check
  (`RenderWidgetHostImpl::ForwardKeyboardEventWithCommands`) and Blink falls back to the main
  frame when no frame is focused (`WebFrameWidgetImpl::HandleKeyEvent` ->
  `FocusController::FocusedOrMainFrame`), and on WARP the probe never gives focus (no
  imported frame). No gameplay, visual result or presented frame is proved.
- **Synthetic wheel (`--roves-test-wheel-ms=<ms>`, tests only).** Game mode only, and not
  together with `--roves-test-minimize-ms`, `--roves-test-click-ms` or `--roves-test-key-ms`
  (one test hook per run). `<ms>` must be a whole number from 0 to 600000 (anything else is
  a usage error). `<ms>` after the accepted load-end the probe pushes one `MouseWheel` with
  `x=0 y=1` lines (one notch away from the user, i.e. up), `direction=Normal` and a sentinel
  mouse id (`0x524F5645`) into the SDL event queue with `SDL_PushEvent` (sdl3 0.20
  `EventSubsystem::push_event`). It comes back through the loop's ordinary `poll_iter` ->
  `window_event` -> `Input` -> welding `send_mouse_input` (`MouseAction::WheelScrolled`)
  path, the same conversion as a real wheel (`wheel_cef_delta`: lines x
  `WHEEL_DELTA_PER_LINE` = 120, flipped direction negated), which welding hands unchanged to
  CEF `SendMouseWheelEvent`. `Input` places the wheel at its tracked cursor (the last
  forwarded motion, initially 0,0), not at the event's `mouse_x`/`mouse_y`. Only an event
  carrying the sentinel id counts for the test. The page must log
  `roves-test-wheel-received` followed by space-separated `name=value` fields from the
  loopback origin. Required, in order: request pushed; the event forwarded with welding
  accepting the call and exactly `delta_x=0 delta_y=120`; then one marker with `type=wheel`,
  `trusted=true`, `deltaX=0`, a negative `deltaY` (Blink negates the CEF delta, so DOM
  "up" is negative) and a `deltaMode` of 0, 1 or 2. Anything else fails (`FAIL test wheel
  ...`, then close): a push error, a welding refusal, another delta or no wheel call, a second
  synthetic wheel event, a marker before forwarding, a second marker, a marker with another
  type, untrusted, a horizontal delta, the wrong direction or a missing/invalid
  `deltaY`/`deltaMode`, or any step not done within 10 s of the request; an unfinished
  sequence at exit is also a `FAIL`. `--roves-auto-close-ms` waits for it. Log lines:
  `test wheel requested x=0 y=1 direction=normal window_id=<n> pushed=<bool>`,
  `test wheel forwarded delta_x=<n> delta_y=<n> ok=<bool>` (`none` instead of the deltas when
  no wheel call was made), `test wheel marker received delta_y=<v> delta_mode=<n>` (or
  `unexpected="<reason>"`), `test wheel complete`. The DOM `deltaY` magnitude and
  `deltaMode` are **reported, not checked**. **Coverage and limits:** this exercises the
  SDL queue, the probe's SDL -> welding wheel conversion and CEF/Blink delivery of one trusted
  DOM `wheel` event with the expected direction. It is a synthetic SDL event, not a physical
  wheel or the Win32 `WM_MOUSEWHEEL` path SDL builds wheel events from; it proves no input
  latency, scrolling, visible rendering or presented frame, no horizontal wheel, no
  high-resolution/precision touchpad deltas and no parity of the delta magnitude with Chrome
  (see the Chromium reference below: a native Chrome notch is about 100 CSS px, while this
  test only checks the CEF API's delivered event and direction).
- **Lifecycle.** `--roves-timeout-ms` (default 120000) bounds only the load (exit 2 if no
  accepted load-end). Afterwards the run lasts until the OS closes the window, or
  `--roves-auto-close-ms=<ms>` after the load-end (for repeatable captures). Exit 0 = loaded,
  no `FAIL`; 1 = a `FAIL` (load error, renderer terminated, off-origin navigation, close
  failure); 2 = never loaded / close timeout. Console messages are logged as
  `console level=... source=...:line message=...` (first 500, 512 characters each).
  `--roves-sustained` and `--roves-keep-open` are refused with `--roves-game-dir` (no fixture
  checks); `--roves-port`, `--roves-auto-close-ms`, `--roves-test-minimize-ms`,
  `--roves-test-click-ms`, `--roves-test-key-ms` and `--roves-test-wheel-ms` are refused
  without it (usage error, exit 1, before the log opens).
- **Timings.** With `--roves-timings`, every redraw after the accepted load-end is recorded
  and a `timings phase=game ...` summary (same stages and format as above) is emitted when the
  window starts closing, before the close sequence. Resizes break the intervals but are not
  excluded (their frames are in the sample). Each stage keeps 65536 samples (about 18 min at
  60 presents/s); more are counted in `dropped_samples`.

Chromium reference consulted (pinned `f2700724f59f`, sparse dirs `ui/events/blink` and
`ui/events/win` added to the main checkout for this): `ui/events/win/events_win_utils.cc`
`GetScanCodeFromLParam`/`GetLParamFromScanCode` (~486-504: scan code in `lParam` bits 16-23,
extended flag bit 24 <-> `0xE0xx`): the scan-code form of the Windows column in
`ui/events/keycodes/dom/dom_code_data.inc`, which CEF 154 looks `native_key_code` up in
directly (no `lParam` decoding; see Input above). `ui/events/blink/web_input_event_builders_win.cc`
(~297-345): native Chrome scrolls `WHEEL_DELTA` notches x lines-per-notch (default 3) x
`kScrollbarPixelsPerLine = 100/3` px, i.e. 100 px per notch; `ui/events/blink/web_input_event.cc`
(~122) derives `wheel_ticks = offset / kWheelDelta` from a `ui::MouseWheelEvent` offset. CEF's
own OSR glue that turns `SendMouseWheelEvent` deltas into that offset is not in the checkout,
so how far one notch scrolls under CEF versus Chrome is **not verified**: the tick count and
direction are expected to match, DOM `deltaY` magnitudes may not. The synthetic wheel gate
(`--roves-test-wheel-ms`) used no further Chromium source (the support/chromium-reference
checkout was not fetched for it): it checks the delta the probe hands to CEF
(`delta_y=120`) and the direction of the delivered DOM event, and only reports the DOM
`deltaY` magnitude and `deltaMode`, so it is no evidence of parity with Chrome's ~100 px
native notch. For the synthetic click
gate no new Chromium source was checked out (the same pinned `f2700724` sparse dirs only):
`ui/events/blink`/`ui/events/win` build `WebMouseEvent`s from native Win32 messages in
Chrome, a path the probe never takes, because CEF's `SendMouseClickEvent` constructs the
Blink event itself; the gate therefore says nothing about parity with Chrome's native mouse
construction.

### Running a real game

```pwsh
# 1. Build the game once, unmodified (example: a Vite template; any directory with index.html).
cd D:\games\pixi-vn-react-template; npm ci; npm run build   # -> dist\index.html

# 2. Run it from the probe bundle (artifact cef-windows-player-windows-x64 of a CI run of
#    this branch). Accelerated frames need a real GPU (WARP uses software paint).
$dir = 'D:\roves-ci\<run id>-cef-sdl3'
$exe = "$dir\bundle\roves_cef_windows_player.exe"
& $exe --roves-game-dir=D:\games\pixi-vn-react-template\dist `
  "--roves-log=$dir\game.log" --roves-timings
# Play normally (click, type, scroll, resize), close the window.
# Keep saves across runs: add "--roves-cache-dir=$dir\game-cache" --roves-port=47810.
```

Read the log for `game loopback origin=... browser_pid=<pid>`, `load-end ... ok=true`,
`console ...`, `popup refused ...`, `FAIL ...` and, with `--roves-timings`, `timings
phase=game`. A manual test is valid only on the real window (screenshot it): a clean log does
not prove the page rendered or reacted.

### PresentMon comparison with Chrome

Same machine, monitor, refresh rate (record it), window size (1280x720 client area at
scale 1, or record what was used), game build, scene and input script; plugged in, nothing
else running, window visible and unobstructed; alternate the targets (probe, Chrome, then
reverse) at least twice. Use one PresentMon release for
everything and confirm its flags with `PresentMon.exe --help` (the names below are those of
the PresentMon 2.x console tool):

```pwsh
$pm = 'C:\tools\PresentMon.exe'   # PresentMon 2.x console build; record its version
$game = 'D:\games\pixi-vn-react-template\dist'
$out = 'D:\roves-ci\presentmon'

# Probe: fixed port so the scene URL is identical; close 70 s after load-end.
Start-Process $exe -ArgumentList "--roves-game-dir=$game","--roves-port=47810",
  "--roves-auto-close-ms=70000","--roves-log=$out\probe-nr.log"
& $pm --process_name roves_cef_windows_player.exe --delay 10 --timed 60 `
  --terminate_after_timed --output_file "$out\probe-nr.csv"

# Chrome on the same build and the same kind of loopback origin, fresh profile, app window.
# (Any 127.0.0.1-only static server works, e.g. Python's: python -m http.server 47811
#  --bind 127.0.0.1 --directory $game.)
Start-Process chrome.exe -ArgumentList "--user-data-dir=$out\chrome-profile-1",
  "--app=http://127.0.0.1:47811/","--window-size=1280,720"
& $pm --process_name chrome.exe --delay 10 --timed 60 --terminate_after_timed `
  --output_file "$out\chrome.csv"
```

Reading the CSVs: the probe's own swap chain lives in the **browser process** (filter rows
to the `browser_pid` from the log; CEF subprocesses share the executable name). Chrome
presents from its GPU process (DirectComposition): keep the rows of the process whose
`PresentMode`/swap chain belongs to the game window and note it. Compare the distribution of
the displayed-frame interval (`MsBetweenDisplayChange`, or the equivalent column of the
installed version) P50/P95/P99/max and dropped/not-displayed frames, plus `MsBetweenPresents`
and `PresentMode`; record per-process CPU and GPU (Task Manager or PresentMon's GPU/CPU
telemetry if the version provides it). The probe's `timings phase=game` adds host-thread
stages for the probe only; Chrome has no equivalent here. Not covered by this procedure:
input-to-photon latency (no instrumented input here), and the probe always pays the capture
copy, welding's copy and one CPU wait per frame that Chrome does not (see "Differences from
Chromium's own model"). Same-target spread across trials must be smaller than the gap before
calling a difference real; no result is claimed until such runs exist.

## Loopback cache policy and static compatibility fixture (2026-11-24)

**Problem fixed.** `ServeDir` sent `Last-Modified` and an ETag but no `Cache-Control`. For such
a 200/206 Chromium computes a heuristic freshness of `(Date - Last-Modified) / 10` and reuses
the stored copy *without contacting the server* while it is fresh. With the packaged player's
persistent profile and fixed origin, a file built 30 days before a launch stayed fresh for
3 days, so a package updated in that window could run old scripts against new ones. Second
gap: `ServeDir` ignores `If-Range`, which Chromium's partial (media) cache sends to fetch a
missing range of an entry it already holds; a stale validator still got a `206`, letting the
cache stitch old and new bytes. Negative repro on the previous server (same fixture, raw
HTTP): no `cache-control`, `last-modified` present, `Range` + foreign `If-Range` -> `206`.

**Policy** (`src/server.rs`, shared with the macOS and Linux players; still a thin
wrapper that calls `ServeDir` through `tower::ServiceExt::oneshot`):

- Every response (also 304/404/206) has `Cache-Control: no-cache`: Chromium stores it but
  always revalidates first (`HasCacheRestriction` -> zero freshness).
- `Last-Modified` is removed and `If-Modified-Since`/`If-Unmodified-Since` are ignored. The
  only validator of a **loose** file is `ServeDir`'s strong ETag (size + nanosecond mtime) prefixed with a token
  unique to the server instance (`"r<nanos>-<pid>:<servedir tag>"`). Inside one launch a
  revalidation yields `304`; a tag from another launch never matches (`If-None-Match` -> full
  `200`, `If-Match` -> `412`), so a package replaced between launches is never confirmed, even
  when a changed file kept its size and mtime (normalised archive timestamps). Within one
  launch the residual case is a file rewritten in place with identical size and nanosecond
  mtime.
- **Packed** files (the default package) have a tag made from their content (CRC-32 and size,
  `"rcrc:..."`), the same in every launch: an unchanged file is confirmed with a `304`, which
  lets Chromium reuse the JavaScript it compiled in an earlier launch, and a changed one never
  matches (since 2027-01-02).
- `If-Range`: a strong tag of this instance is checked by `ServeDir` as `If-Match`; a match
  keeps the `206`, a `412` (or a date, weak or foreign validator) is answered with the full
  `200`.
- **No path is fresh or `immutable`; there is no opt-in.** Evaluated and not enabled: a
  freshness lifetime can only be safe across package updates if the URL itself is bound to
  the bytes, because a fresh entry is never re-asked. Lists in a build manifest (for example
  Vite's `.vite/manifest.json`) do not prove that: file names are configurable and Rollup's
  `[hash]` is not a digest of the final bytes, so the server cannot verify it; a pattern such
  as `-[hash].js` is a heuristic. The only verifiable rule found (the file name embeds the
  file's full SHA-256, checked by the server before granting `immutable`) needs a hashing
  dependency and matches no mainstream bundler's output, and there is no measurement showing
  that loopback `304`s cost anything. Revisit only with such a measurement.
- Cost, loose files only: a new launch re-reads each requested file once into the HTTP cache
  (`200` instead of `304`), and V8 drops the code cache tied to the earlier response.

**Service workers** (since 2027-01-02). The server answers `404` to the request of a worker's
script (`Service-Worker: script`, a header only the browser can send), so `register()` is
rejected, and `forget_service_workers` removes the registrations of earlier launches from the
profile before CEF starts. Reproduced before the change with a packaged game and a Vite PWA
worker: the first launch after an update still ran the previous version, served by the worker
from its own copy; the new one ran from the second launch. The worker also kept a second copy
of the game in the profile (9 MB for the sample) and can answer for paths that mods override.
Cache Storage (`caches`) is the page's own data and is kept and usable.

**Chromium reference** (pinned `f2700724f59fb554eb19a4f827b1d256e2a13286`; the submodule was
empty, so files were read through GitHub raw): `net/http/http_response_headers.cc`
(`GetFreshnessLifetimes` heuristic `/ 10`, `HasCacheRestriction`, `immutable` only parsed to
override `Pragma`; crbug 41253661: it does not override `LOAD_VALIDATE_CACHE`),
`net/http/http_cache_transaction.cc` (`ConditionalizeRequest`: ETag preferred, `If-Range` for
uncached ranges of a partial entry, a `206` to `If-Range` treated as "another range" of the same
object). `v8_code_cache.cc` and `preload_helper.cc` could not be fetched (HTTP 429) and were
not consulted.

**Fixture** `support/cef-windows-player/fixtures/static-compat` (no framework, no build step):
`index.html` with `<link rel=modulepreload>`, `rel=preload as=style`, `rel=preload as=fetch
crossorigin` for a 39-byte `tiny.wasm`, a module `main.js` and `range.txt`. It logs one
`roves-static-fixture check=<name> ok=<bool>` line per check (modulepreload load + import,
style preload + applied, wasm preload + `instantiateStreaming`, cache headers, each preload
fetched once by Resource Timing, `content-type` of JS/CSS/WASM, `Range: bytes=4-9` -> `206`)
and `roves-static-fixture done ok=<bool> checks=9`.

- Rust tests in `server.rs` (`#[cfg(test)]`, raw HTTP/1.1 over loopback against the fixture):
  MIME types, headers, 304 only for the same instance, Range/`If-Range`, foreign `If-Match`.
  Run locally (4/4 passed) through a throw-away crate that includes `server.rs` with `#[path]`
  and the same pins, so CEF is not built; `ROVES_STATIC_FIXTURE` overrides the fixture path.
- Chrome 157 headless (CLI, not Chrome DevTools MCP, whose use was not permitted here) on the
  new server: 9/9 checks, title `roves static fixture ok`. On the previous server the same page
  reports `check=cache-headers ok=false cache-control=null ... last-modified=true`.
- CI: `cef-windows-player.yml` step "run the probe on the static compatibility fixture
  (WARP)" runs the bundled probe with `--roves-game-dir` on the fixture and requires the
  `done ok=true` console line before auto-close, no `ok=false`, exit 0. Passed on
  `22f0c5a6914` together with the stage-1 probe's server tests: runs `45455778222` (this
  workflow) and `45455777871` (`cef-window-probe.yml`), both green on WARP; no real-GPU or
  real-game cache claim.

## Packed game content (`roves-content.json`, implemented 2026-11-27)

The game folder (`game\` next to `play.exe`, `Contents/Resources/game` on macOS, `game/` on
Linux, or `--roves-game-dir`) is either the loose build (`index.html` at its root) or packed
content written by roves-cli (`roves bundle`, default from player v0.9.1). The three players
share the reader, `src/content.rs`, mounted by `server.rs`.

**Layout (format 1).** `roves-content.json` (`{"format": 1, "code": "code.pack", "assets":
[...]}`; roves-cli also records `compressionLevel` and `maxArchiveSize`, ignored here) next to
ZIP archives: `code.pack` with `index.html` and every code file (`.html .htm .js .mjs .cjs .css
.json .webmanifest .map .wasm`), and `<folder>[-<subfolder>][-N].pack` with everything else,
grouped by the first two folder levels (`assets/images/bg/a.png` in `assets-images.pack`,
`root.pack` for root files; a folder that takes a used name, such as `root` or `code`, gets a
`~2` suffix) in path order and split at the packer's size limit (default 300 MB). The player only
follows the manifest, so the names are roves-cli's choice. Entries are stored (default) or raw deflate (levels 1-9); images, audio,
video, fonts and archives are always stored. Another format, a missing archive, a duplicate
entry, an entry outside its archive, a compression other than stored/deflate or `index.html`
outside `code.pack` stops the launch with an error naming the file; there is no fallback to
loose files.

**Reading, compared with Chromium** (`f2700724f59f`, `ui/base/resource/data_pack.cc` and
`resource_bundle.cc`). Chromium's resource packs are memory-mapped once
(`DataPack::LoadFromPathInternal`, `base::MemoryMappedFile`), resources are returned as views
into the mapping (`GetStringView`, binary search on an id table) and compressed ones are
inflated on request (`DecompressIfNeeded`). The players do the same with a path index built
from the ZIP central directories (`zip` crate, nothing inflated by it): a stored entry is a
zero-copy `Bytes` view of the mapping handed to the HTTP response, so the OS page cache is the
only cache and can reclaim it. Differences, for a game rather than browser UI resources:
compressed code is inflated once at boot (behind the startup screen; the page needs all of it)
and kept in RAM; compressed assets are inflated on first request into a bounded RAM cache
(`quick_cache`, 256 MiB, 4 shards so assets up to 64 MiB fit; concurrent requests for one
entry inflate it once), never written back to disk; CRC-32 is checked on every inflation.

**Prediction.** A request queues the next entries of its archive (64 entries or 32 MiB; the
same folder's next files, by the packer's path order) on a background thread, which pages them
in (stored) or inflates them into the cache (compressed). After boot the same thread pages in
the asset archives sequentially, 4 MiB at a time, up to 1 GiB, always serving queued
predictions first. Stored code is paged in at boot.

**HTTP.** The loopback cache policy above is unchanged; the server builds the responses itself
with ServeDir's rules (MIME from the path with the same `mime_guess` table, one-range `206`,
`416` for multiple or invalid ranges, `307` from `dir` to `dir/`, `index.html` for `/` and
`dir/`, `404` for `..`, `.`, empty segments, backslashes and bad escapes). The strong ETag is
the entry's CRC-32 and size behind a fixed token ("Loopback cache policy" above). The server tests run on the
static-compatibility fixture loose, packed stored and packed at level 6.

**Log.** `game content archives=<n> entries=<n> code_files=<n> code_bytes=<n>
archive_bytes=<n> compressed=<bool> open_ms=<n>` after the loopback origin, and `game content
requests=<n> misses=<n> inflated=<n> inflated_bytes=<n> predicted_bytes=<n> warmed_bytes=<n>`
before `game loopback stopped` (macOS/Linux: `gate: game ...`).

**Access speed.** `cargo test --release archive_access_speed -- --ignored --nocapture` in
`support/cef-host-api-tests` (CI step "packed content access speed"): 726 synthetic assets,
121 MB. On the development PC (Windows 11, NVMe, 2026-11-27): loose `fs::read` 994-1457 MB/s,
p50 65-90 us; stored archive cold 3431-3637 MB/s, p50 5 us, p99 ~210 us; stored warm p50
0.5 us; level 1/6 cold 300/450 MB/s, p50 59 us; compressed warm (cache) p50 0.5 us. The
sample game (`visual-novel-template`, 31 files, 17.2 MB) packs to 3 archives; at level 6 it is
3.9 MB and opens in 40 ms (code inflation).

**CI.** "packed game content": roves-cli (submodule) packs the template's `dist/` stored and at
level 6, `reads_roves_cli_archives` compares every file with `dist/`, and the plain package with
the packed `game\` must log both `game content` lines, load with status 200, release the
startup screen and exit 0 (WARP).

## Packaged player (directly playable Windows folder; implemented 2026-11-23, not yet run in CI)

`cef-windows-player.yml` also produces the artifact
`visual-novel-template-roves-cef-windows-x64`: the same Release bundle with the unmodified
production web build of
[DRincs-Productions/visual-novel-template](https://github.com/DRincs-Productions/visual-novel-template)
at commit `92e5115ac52de37202b2ebd657053da8322450e3`, laid out to be started with a double
click. It is a workflow artifact only, never attached to a GitHub Release.

```text
visual-novel-template-roves-cef\
  play.exe            CEF 154 bootstrap.exe (renamed with play.dll and play.exe.manifest),
                      Windows icon = the game's icon, else the Roves icon ("Project icon")
  play.dll            this probe (Release)
  icon.png            the game's window icon, only when the game has one ("Project icon")
  roves.ico           the official Roves icon, the fallback for tools that replace game\
  libcef.dll, *.pak, locales\, ...   CEF runtime, as bundled by cef-rs (the bundle binary
                      removes the build-only CMakeLists.txt, archive.json and libcef.lib)
  vcruntime140*.dll   only if a module imports the MSVC runtime (app-local copy)
  game\               the template's dist\, byte for byte
  licenses\           Roves-LICENSE.txt, MetalMania-OFL.txt, CEF-LICENSE.txt, CEF-CREDITS.html
                      (moved from the bundle), rust-dependencies.txt (crate + license) and
                      README.txt naming each file and the engine version (.github/release/
                      write_licenses.py); they must ship with the game
  SHA256SUMS.txt
```

The DLL import report (every import of every top-level module and where it resolves) is CI
evidence (`cef-win-imports.txt`), not part of the package. Up to v0.9.2 the package also had
`PROVENANCE.txt` and `provenance\` (lockfiles, import report, licenses); they were build
records nobody downstream needed, so the licenses moved to `licenses\` (the Linux layout) and
the rest left the package.

**Packaged launch.** Without `--roves-game-dir`, if `<directory of play.exe>\game\index.html`
exists (and neither `--roves-sustained` nor `--roves-keep-open` is given), the probe runs that
game in game mode. The directory comes from `std::env::current_exe`, never from the working
directory, so a shortcut or another current directory open the same game. An ordinary launch
uses the **persistent player profile** (next section), so saves survive between launches;
`--roves-isolated-profile` is the explicit CI/test mode with a throw-away cache. The test hooks
(`--roves-test-*-ms`) are refused in the packaged launch (usage error, exit 1): they need an
explicit `--roves-game-dir`. `--roves-no-error-dialog` (packaged launch only, refused
otherwise) turns the failure dialogs off for unattended runs. Log line: `player launch
game-dir=<dir> profile=<persistent|isolated> cache=<dir> clean-cache=<bool>
error-dialog=<bool>`.

### Project icon (implemented 2026-11-25, not yet run in CI)

The game's own icon comes first in both places Windows shows one; the official Roves icon is
the fallback. The startup and failure screens always show the Roves logo and wordmark.

- **Window (title bar, taskbar while running).** At startup in game mode the probe looks for
  `icon.png` next to `play.exe` (`std::env::current_exe`). A valid one (at most 8 MiB, PNG
  signature with `IHDR` first, square, 16..=2048 px, decoded by SDL3 with the header's size)
  is downscaled by halvings to at most 256 px and set with `SDL_SetWindowIcon`; otherwise the
  embedded Roves logo is set as before. Pure rules in `src/icon_rules.rs` (unit-tested
  stand-alone in CI). Log: `window icon source=project size=<n>x<n> set=<bool>` or `window
  icon source=roves reason=<absent|invalid> [error=...]`, then the unchanged `branding decoded
  ... window-icon=<bool>`.
- **`play.exe` (Explorer, shortcuts, taskbar pin).** Its icon resource is patched after link
  time with electron/rcedit, as before, with the ICO chosen by
  `packaging/project_icon.py` (Pillow 11.3.0 pinned, contract tests in
  `packaging/test_project_icon.py`, run in CI before packaging).

Source order (first valid wins; PNG and ICO resolved independently): window PNG =
`--icon-png`, then `<game>/icon.png`, then the largest frame of the project ICO;
`play.exe` = `--icon-ico`, then an ICO generated from the resolved PNG (16..256 px frames),
then `<game>/icon.ico`, `<game>/favicon.ico`, then the Roves `roves.ico`. An explicit file
that breaks the rules fails the packaging; a file found in the game folder that breaks them is
a warning and the next source is tried. The package ships `roves.ico` so consumers that
replace `game\` (roves-action `cef-windows`, Roves Packmaster) re-run the same contract from
the base instead of inheriting the sample game's icon. Those consumers carry an identical copy
of the script (roves-action) or the same rules in Rust (Packmaster); keep the three in step.

Libraries: SDL3 (already linked) decodes and scales the PNG at runtime, as for the logo;
Pillow and rcedit were already pinned in the workflow. Not added: the `image` or `ico` crates
in the player (SDL3 covers the runtime PNG path; the ICO only exists at packaging time).
Real-hardware check pending: title bar/taskbar/Explorer icon of a packaged game with and
without its own icon, also at 150 %.

### Saves and the player profile (fixed 2026-11-23)

Regression fixed: the first packaged launch used a fresh per-run CEF cache under `%TEMP%`,
deleted on exit, and a free loopback port per run. Page storage (`localStorage`, IndexedDB,
Cache Storage) is keyed by origin *and* lives in the profile, so every launch started with an
empty game: saves were lost twice over.

- **Ordinary launch (default).** Profile root
  `%LOCALAPPDATA%\Roves\Player\<exe stem>-<16 hex>`, where the hex is the 64-bit FNV-1a of the
  lower-cased canonical install directory (`player_profile_name` in `src/game_rules.rs`,
  unit-tested): every launch of one install finds the same profile, and two packages that both
  ship `play.exe` never share storage. `--roves-cache-dir=<dir>` replaces the root. Contents:
  `player.lock` (held for the whole browser-process run), `origin-port` and `cef\` (CEF's root
  cache, with welding's per-producer `game-profile` inside), `window.json` ("Window size and full
  screen" below). The first launch binds a free port
  and stores it (`origin-port.tmp` then rename; `player origin-port stored port=<n>`); every
  later launch binds the stored port, so the origin `http://127.0.0.1:<port>` and the saves stay
  identical. Nothing is deleted on exit. Log line: `player profile root=<dir> lock=acquired
  origin-port=<n|new>`. `--roves-port` is refused here (the profile owns the port).
- **Contention fails cleanly (exit 6), before the loopback server and CEF start.** A second
  copy of the same install finds the lock held (`File::try_lock`, i.e. `LockFileEx`; released
  by the OS when the process ends, even on a crash, so no stale lock): `FAIL player profile
  busy root=<dir> ...` and the dialog "The game is already running ...". If another program
  holds the stored port (bind `AddrInUse`/`PermissionDenied`): `FAIL game loopback port busy
  port=<n> ...` and a dialog asking to close that program; the probe never falls back to another
  port, which would silently show an empty game. A damaged `origin-port` file or an unwritable
  profile fails with exit 1 and a dialog naming the folder (`FAIL player profile root=...`).
  With `--roves-no-error-dialog` the dialogs are replaced by `player error dialog skipped
  (--roves-no-error-dialog)`. Windows lets a listener rebind a port at once even with
  connections in `TIME_WAIT` (checked locally), so a quick restart is not contention.
- **Isolated mode (`--roves-isolated-profile`, packaged launch only).** The previous behaviour,
  now opt-in for CI and tests: CEF's root cache is a fresh `%TEMP%\roves-cef-player\run-<ms>-<pid>`
  with a free port per run, removed after CEF shut down and the loopback server stopped, on every
  exit path after it is created (`player cache removed dir=... attempts=<n>`; retried for 2 s
  while child processes exit; `player cache not removed ...` otherwise). Refused with
  `--roves-cache-dir` or outside the packaged launch (usage error, exit 1).
- **Temporary probe mode unchanged.** `--roves-game-dir` keeps a per-run
  `%TEMP%\roves-cef-windows-player\run-...` cache and a free port unless `--roves-cache-dir`
  and `--roves-port` are given (see "Real-game mode").

Limits: moving or renaming the install directory starts a new, empty profile (the old one
stays under `%LOCALAPPDATA%`); no uninstaller removes profiles; a different program
permanently holding the stored port makes the game refuse to start until it is closed.
Saves surviving a real game's relaunch on real hardware are a manual check (below).
Libraries: no new dependency. Known-folder lookup uses `%LOCALAPPDATA%` directly (a crate such
as `directories`/`dirs` would add a dependency for one Windows-only path); locking uses the
standard library's `File::try_lock` (stable since Rust 1.89); the 64-bit FNV-1a is a few lines
because `std`'s `DefaultHasher` is not guaranteed stable across Rust releases.

**Startup screen (every game mode, packaged or `--roves-game-dir`).** The window is created
hidden; the official logo (root `icon.png`, embedded with `include_bytes!`) is decoded and
halved twice to 256 px by SDL3 itself (`SDL_LoadPNG_IO`, SDL 3.4's bundled stb_image, and
`SDL_ScaleSurface` linear; `SDL_PremultiplySurfaceAlpha`), set as the window icon
(`SDL_SetWindowIcon`, unless the game ships its own icon, "Project icon") and uploaded once as a premultiplied `Rgba8Unorm` texture. The
"Roves" wordmark uses the official font Metal Mania (`resources/fonts/MetalMania-Regular.ttf`,
SIL OFL 1.1, license copied to `licenses\`): `build.rs` rasterizes it at 112 px
with ab_glyph (a build-dependency only) into an 8-bit coverage bitmap (196x79 px, tight
bounds, kerning applied) embedded in `play.dll`; at runtime it is tinted `#F2F2F5`,
premultiplied and uploaded the same way. No font file and no rasterizer ship in the player.
A sparse checkout must include `resources/fonts` or the build stops with a clear error. Before
the CEF browser is created, the window is shown with a first frame: the dark background
`#141418` with a centred column of the logo, the wordmark (both 1:1) and an indeterminate
loading bar (196x6 px track, as wide as the wordmark, `#34343C` with a `#F2F2F5` segment a third as wide that sweeps
left to right, eased, every 1.4 s, clipped to the track), composed by the existing
premultiplied wgpu blit (now several draws per pass, each with a destination offset; the bar
is two 1x1 textures stretched to rectangles) and presented by the existing present path. The
bar animates from the screen's first frame because the loop already recomposes and presents
the startup screen every turn (vsync-paced); it shows activity only and claims no progress
fraction. Layout and animation are pure functions (`splash_layout`, `splash_indicator` in
`src/game_rules.rs`, unit-tested): sizes are physical pixels, the column is re-centred on
every frame (so resizes and DPI changes follow the surface size), and while it does not fit
the logo is dropped first, then the wordmark, so nothing is drawn outside the target. That
screen stays until
**both** the accepted main-frame load-end has been handled **and** a CEF frame painted after
it has been imported: the gate (`StartupGate` in `src/game_rules.rs`, unit-tested) records the
newest welding paint generation at the end of the loop turn that handled load-end and
releases on a strictly newer one, because a frame imported in that same turn may predate the
load. At load-end the probe calls welding's `resize` with the current size, which re-sends
`was_resized` and `Invalidate(PET_VIEW)`, so a page that is already static still paints
once. Only then is the composed CEF frame shown. The clear colour around the game frame (for
example right after a resize) is the same dark colour in game mode; the fixture keeps its red
background and visible window, unchanged. In the packaged launch, page input is forwarded only
after the release (explicit `--roves-game-dir` keeps forwarding from load-end, as its test
hooks expect), and `--roves-auto-close-ms` counts from the release instead of load-end. Log
lines: `branding decoded logo=256x256 window-icon=<bool> elapsed_ms=<n>` (or
`branding unavailable error=...`, then the screens omit the logo), `wordmark rendered
size=196x79 font=MetalMania` (or `wordmark unavailable error=...`, also when the embedded
bitmap has no opaque pixel; then
the screens omit the wordmark; the bar needs no decoding and is always drawn),
`startup screen shown size=<w>x<h> window-shown=<bool> presented=<bool>`, `startup
fresh-frame requested ok=<bool>`, `startup released generation=<n> imported=<n>
after_load_end_ms=<n>` and the `startup milestone=startup-released` timeline entry. Note that
`first-present` now marks the first redraw of the startup screen in game mode, not the first
CEF frame.

**Readable failure.** A main-frame load error, a rejected load-end (status or origin), a
renderer termination (also after the release) or, in the packaged launch, no release within
`--roves-timeout-ms` (`load-timeout` if no accepted load-end, `no-fresh-frame` if loaded but no
newer frame, e.g. accelerated off-screen rendering unavailable) turns the screen into the
failure screen: the same dark background with the logo and wordmark at about 30 % opacity,
no loading bar (nothing is loading any more), and the window
title `Roves - the game could not start` (`startup failed reason=<token>`, then `startup
failure screen presented reason=<token>`). The packaged launch then shows a native SDL message
box over the window (`SDL_ShowSimpleMessageBox`, error icon) with a sentence for the player,
the reason token and the log path, and closes with exit code 2 after it is dismissed (`startup
failure dialog closed ok=<bool>`, or `startup failure dialog skipped
(--roves-no-error-dialog)`). If the window itself cannot be created (for example no DX12
adapter) the packaged launch shows the same kind of dialog without a parent window (exit 5).
No red or black placeholder is shown on any of these paths. Beyond the pre-rasterized wordmark,
no text is drawn on the wgpu screen: sentences would need a real font rasterizer and text
layout (for example glyphon, whose releases track wgpu versions independently of the wgpu 29
pin here, or SDL3_ttf plus a bundled font); the native dialog gives readable,
localisable-by-OS text with code already in the graph. The wordmark is fixed at build
time, so it needs neither of those.

**Chromium reference.** The `support/chromium-reference` submodule was empty in this
checkout, so the pinned revision `f2700724f59fb554eb19a4f827b1d256e2a13286` was read through
GitHub raw: `content/browser/renderer_host/render_widget_host_impl.cc` and `.h`
(`new_content_rendering_timeout_`, `ClearDisplayedGraphics`,
`ForceFirstFrameAfterNavigationTimeout`, `OnRenderFrameMetadataChangedAfterActivation`),
`third_party/blink/common/widget/constants.cc` (`kNewContentRenderingDelay` = 4 s),
`content/public/browser/web_contents_observer.h` (`DocumentOnLoadCompletedInPrimaryMainFrame`,
`DidFinishLoad`) and `chrome/app/chrome_exe.rc` (`IDR_MAINFRAME` first icon resource).
Chromium keeps showing the previous surface and keeps input inactive after a cross-document
navigation until the renderer's first frame metadata for the new content arrives
(`first_content_metadata_received_`, then `input_router()->MakeActive()`), and after 4 s
clears to the background and releases input anyway. Roves maps the "previous surface" to its
startup screen and holds input the same way in the packaged launch; it requires load-end in
addition (a game's first paint is often an empty shell before its scripts finish), and it
does not reveal an empty page after a timeout: it shows the failure screen instead, because a
blank white or black window is exactly what the screen replaces. The Windows icon follows
Chrome's model of an icon resource in the executable (`IDR_MAINFRAME` first), applied after
link time because the executable is CEF's prebuilt bootstrap.exe.

**Libraries evaluated.** Reused: SDL3 3.4 (already linked) for PNG decode, downscale,
premultiply, window icon and the message box; ab_glyph 0.2.32 (Apache-2.0, pure Rust,
build-dependency only) to rasterize the Metal Mania wordmark at build time; the probe's wgpu blit for composition, the wordmark and the loading bar
(no new pipeline or shader); not added for the wordmark: SDL3_ttf (a second native library
and a font file to ship), glyphon (above) and a runtime rasterizer (the text never changes);
welding's `resize` for the fresh paint (it exposes no `invalidate`); for the executable icon,
the tool `mach bundle --icon-ico` already uses (electron/rcedit v2.0.0, MIT, SHA-256 pinned
in the workflow) and Pillow 11.3.0 (pinned) to turn `icon.png` into a multi-size `.ico`. Not
added: the `image` crate (decode/resize would duplicate SDL 3.4), `winresource`/`embed-resource`
(they embed resources at link time of a Rust binary; `play.exe` is CEF's prebuilt
bootstrap.exe), a text renderer (above). No new runtime Rust dependency; CEF is not forked.

**CI gate for the package (WARP).** After the probe steps, the workflow checks out the
template at the pinned commit (`persist-credentials: false`), verifies `HEAD`, builds it with
Node 22 `npm ci` + `npm run build` (the template's own `prebuild` PWA icon step runs as
part of it; the resulting checkout changes are only recorded), converts the icon, verifies
rcedit's SHA-256 and assembles the folder above. Gated there: the three renamed files exist and
no `roves_cef_windows_player*`/`.pdb` file remains, the icon extracted from `play.exe`
changed after rcedit, `game\` has exactly the same files and SHA-256 as `dist\`, every DLL
imported by a top-level `.exe`/`.dll` is in the package, a Windows API set or in System32,
except the MSVC runtime, which is copied app-local from the runner's Visual Studio
redistributable directory when imported (delay-loaded imports are reported only), and
`cargo tree` succeeds. A missing CEF `LICENSE.txt` is a warning. Then `play.exe` is started
**directly**: no `--roves-game-dir`/`--roves-cache-dir`, from an unrelated working directory,
with `--roves-isolated-profile --roves-no-error-dialog --roves-auto-close-ms=5000
--roves-timeout-ms=60000`. Required in order: sandbox info, `player launch` with
`<package>\game`, `profile=isolated` and `clean-cache=true`, the
loopback origin, `window icon source=project size=<n>x<n>
set=true` when the packaging resolved a project window icon (otherwise `window icon
source=roves reason=absent`; logged before the branding is decoded),
`branding decoded logo=256x256 window-icon=true`, `wordmark rendered size=196x79 font=MetalMania`, `startup screen shown ...
window-shown=true presented=true`, the producer, `load-end status=200 url=<origin>/ ok=true`,
`startup fresh-frame requested ok=true`; then, since WARP delivers no accelerated frame, the
failure path (`FAIL startup not released within 60000 ms (no-fresh-frame)`, `startup failed
reason=no-fresh-frame`, `startup failure screen presented`, `startup failure dialog skipped`,
the clean close/shutdown lines, `player cache removed`, `exit code=2`); if frames do arrive,
the release path is required instead (`startup released`, `auto-close scheduled delay_ms=5000
from=startup-release`, `auto-close window`, clean shutdown, `exit code=0`). Also gated: the
expected exit code, no other `FAIL` line, no `player cache not removed`/`branding
unavailable`/`wordmark unavailable`/test-hook line, the cache directory gone afterwards, a `--type=renderer` child,
no child with `--no-sandbox`, no `play.exe` left, and five refused launches (exit 1, no log):
`--roves-no-error-dialog` and `--roves-isolated-profile` on the plain bundle, a test hook,
`--roves-isolated-profile` with `--roves-cache-dir`, and `--roves-port` in the persistent
packaged launch. A
desktop capture 3 s after the main load (`startup-screen.png` in the evidence) must contain at
least 200000 pixels of the background colour (±3), at most 20000 saturated red pixels (the
logo has a red ring; the old red clear colour would fill the window), at least 1000
near-white logo/wordmark pixels and at least 500 loading-bar track pixels (`#34343C` ±3; the
track is 1440 px, of which the segment covers at most 480); an all-black capture (no visible
desktop) only warns. **Not proved by CI:** the bar's motion (one capture), the release onto a
real game frame, gameplay, input, the failure dialog itself and the
visual failure screen (both need a real or interactive desktop), audio, and anything on a
real GPU.

**CI gate for the persistent profile (WARP).** A second step launches the package twice with
no profile switch (default root under the runner's `%LOCALAPPDATA%`, `--roves-timeout-ms=15000`,
exit 2 on WARP or 0 if released). Required: `profile=persistent ... clean-cache=false`, a root
named `play-<16 hex>` under `%LOCALAPPDATA%\Roves\Player`, `origin-port=new` and `player
origin-port stored port=<n>` on the first launch, `origin-port=<n>` and no new store on the
second, the **same loopback origin** in both, `origin-port` holding `<n>` and `cef\` plus
`cef\game-profile` present after exit, no `player cache removed`. Then three refusals that must
end before `cef initialized`: the profile lock held by the step (`FileStream.Lock`) gives exit 6
and `FAIL player profile busy`; the stored port held by a `TcpListener` gives exit 6 and `FAIL
game loopback port busy port=<n>`; a damaged `origin-port` gives exit 1. This proves the profile
and origin are stable, not that a game's own save survives (that needs a frame and input).

Manual check: run `play.exe` from the artifact on the GTX 1050 and confirm the startup screen
(logo, readable wordmark, a smoothly moving bar, also after a resize and on a 150 % display),
the release onto the template's menu, input, closing, the icon in Explorer and the taskbar;
save in the template, close, start again and load the save; start a second copy while the first
runs (dialog "already running", exit 6, first copy unaffected).

### Window size and full screen

A packaged game opens as the player left it: size, position, maximized and full screen
(`src/window_state.rs`, shared by the three players). They are in `window.json` in the profile
root, written when the game closes; an isolated launch neither reads nor writes it.

- The window is created with the stored state, so the startup screen already has it.
- A stored position is used only while at least 100x100 pixels of the window are on a display;
  otherwise the system places it. The size is limited to that display, and a damaged file means
  the 1280x720 default.
- `Element.requestFullscreen()` and `document.exitFullscreen()` move the window in and out of
  full screen (`NavigationEvent::FullscreenChanged`, welding change 9). Before, the page only
  filled the window it had. The player has no key of its own for it.
- After a launch in full screen the page is put in full screen too (DevTools `Runtime.evaluate`
  with `userGesture`), so `document.fullscreenElement` and the game's button are right. An
  element of its own that the game had in full screen is not remembered: it is the whole page.

Log: `window state source=default|stored ...`, `page fullscreen=<bool>`, `window state stored ...`.

Libraries: SDL3 has the window calls but no storage; the maintained window-state crates are for
Tauri and winit. Chromium 154.0.8037.98: Chrome keeps bounds and the maximized state and fits them
with `WindowSizer::AdjustBoundsToBeVisibleOnDisplay` (`chrome/browser/ui/window_sizer/`), which
the limits above follow; it does not restore full screen, a game does.

### Language of the game

The page gets the languages of the operating system (`src/language.rs`, shared by the three
players): `navigator.language(s)`, `Intl`, the `Accept-Language` header and the texts of page
controls. A game with i18next's language detector therefore starts in the player's language. CEF
alone always says `en-US`. `SDL_PREFERRED_LOCALES=ja_JP` in the environment replaces the system's
languages, to try a translation. Log: `languages system=it-IT,en-US`.

Libraries: SDL3's `SDL_GetPreferredLocales`, already linked; CEF's `accept_language_list` through
welding change 10 and Chromium's `--lang`. Chromium 154.0.8037.98: Chrome takes its UI language from
the system and its page languages from that translation's `IDS_ACCEPT_LANGUAGES`, which end in
`en-US,en`; here the whole system list is used, with English last when it is missing.

## Page dialogs (implemented 2026-12-02, not yet run in CI)

`page_dialogs.rs`, shared by the three players. Game mode sets welding's `handle_dialogs`
(`ROVES_PATCHES.md` change 4), so the game's JavaScript dialogs and file choosers reach the
player instead of CEF's defaults. Before this, the windowless browser had no parent window and
CEF cancelled every JavaScript dialog ("Default dialog implementation requires a parent window
handle; canceling the JS dialog"): `alert` returned at once, `confirm` was false and `prompt`
null.

- `alert`, `confirm`, `prompt`, `beforeunload`: an SDL3 message box modal to the game window
  (`SDL_ShowMessageBox`). The page's JavaScript is blocked until the answer, as in Chrome, so
  the blocking box costs no game frame. `alert` has OK; `confirm` and `prompt` OK/Cancel;
  `beforeunload` "Leave the game?" Leave/Stay. **Gap:** SDL's box has no text field, so an
  accepted `prompt` returns its default text; a player-drawn box with a text field is the
  follow-up.
- `<input type=file>`, `showOpenFilePicker`, `showSaveFilePicker`, `showDirectoryPicker`:
  SDL3's asynchronous file dialogs, answered on a later loop turn. **Gap:** no type filters and
  no start folder yet: sdl3-rs 0.20 frees both before SDL reads them (fixed upstream by
  vhspace/sdl3-rs#488, released in 0.22; TODO).

Log lines: `page dialog shown kind=<kind>`, `page dialog closed kind=<kind> accepted=<bool>
answered=<bool>`, `page file dialog shown mode=<mode>`, `page file dialog closed files=<n>
answered=<bool>` (the macOS and Linux players print the same with a `gate:` prefix). The
message text and the chosen paths are not logged.

Chromium comparison (f2700724f59f): Chrome draws these dialogs in its browser window
(`components/javascript_dialogs/`, `ui/shell_dialogs/`); Roves has no browser UI, so it uses
the platform's own boxes through SDL3, which also gives future console ports one place for
their own UI. Library evaluation: SDL3 (already the player's window and input library) covers
both; no new dependency.

### Single game document: Chromium switches

Game mode adds `game_rules::single_document_switches()` to CEF's command line (all players):
`--disable-features=SpareRendererForSitePerProcess` (a renderer process kept warm for a
cross-site navigation that never comes) and `--disable-back-forward-cache` (keeps the previous
document after a full navigation, which the player blocks). The game's routes (History API,
`#` fragments) are same-document navigations and use neither. Prerender needs no switch: CEF
reports it unsupported. **To measure:** process count and RAM of a running game before and
after (expected: one renderer process fewer), and startup time (the startup timeline).

### Which GPU draws the game

Any GPU Chromium supports will do, integrated ones included. On a computer with several, the
player asks for the fastest: its own wgpu adapter is `HighPerformance`, and since 2026-12-29 game
mode passes Chromium's workaround switch `force_high_performance_gpu` (`FASTEST_GPU` in
`app.rs`), which matters in the windowed view, where Chromium draws. Chromium (CEF 154)
otherwise stays on the adapter Windows lists first, on laptops often the integrated one, and on
Windows a page cannot ask for the other (`kEGLDualGPURendering` is off, so WebGL's
`powerPreference` changes nothing). With one GPU the switch does nothing (GTX 1050: same start,
page and exit in two alternated pairs of runs). `--force_low_power_gpu` on the player's
command line wins over it. With Steam (`--in-process-gpu`) it needs the Roves CEF from Chromium
tag roves.18 (`ROVES_CHANGES.md`, change 19), which the pinned
`roves-package-content-pgo-lto-windows-75` has (Chromium roves.21; a CEF without `//chrome/browser`,
built with Chrome's PGO profiles and ThinLTO). macOS arm64 has one GPU; Linux is unchanged.
**Not tested:** a computer with two GPUs.

### Shader and JavaScript caches on disk

A CEF without `//chrome/browser` had no directories for Chromium's shader caches and no V8 code
cache, so both were rebuilt at every launch. Since `roves-package-content-pgo-lto-windows-75`
(Linux `-76`, macOS `-77`) they are under CEF's root cache (`ShaderCache`, `GPUPersistentCache`)
and in the game profile (`Code Cache`). The code cache needs a fixed origin and packed content
("Loopback cache policy"). Measures: `docs/ROVES_PERFORMANCE.md`, "Durante la storia".

### Video formats

`<video>`, `<audio>` and video textures play what the CEF build decodes: VP8, VP9 and AV1 with
Opus, Vorbis, FLAC, MP3 or PCM, in WebM or MP4. **H.264, HEVC and AAC do not play** (media error 4):
`proprietary_codecs` is off, as in the official CEF downloads. Checked 2026-12-29 with 2-second
clips on a GTX 1050: H.264+AAC MP4 fails, VP9+Opus WebM and AV1+Opus MP4 play.

## Host API (`/__roves/`, implemented 2026-11-25, not yet run in CI)

Games call the player through `@drincs/roves-api` (`core`, `saves`, `steam`). The Servo shell served
those calls on the custom schemes `roves:` and `saves:`; welding owns `CefApp` and the
render-process handler, so registering schemes would need a welding fork (rejected). The
player instead serves same-origin routes on the game's loopback server:
`http://127.0.0.1:<port>/__roves/<module>/<cmd>` (`support/cef-windows-player/src/host_api.rs`,
shared through `#[path]` with the macOS and Linux gates; modules are a name -> handler map:
`core`, `saves`, `steam`, section "Steam", `mods`, section "Mods and DLC"). A game directory must not
contain a `__roves` or `__mods` folder: those prefixes are never served from the game files.

- **Discovery:** every game-mode launch defines `window.__ROVES__ = Object.freeze({ transport:
  "http", api: "/__roves/" })` (read-only, top-level game document only, before any page
  script) through the same CDP document-start registration as the MCP marker (section "Local
  MCP bridge", `page_init.rs`). roves-api's `isAvailable()` accepts it, and `core`/`saves`
  then call the routes; older shells keep `__ROVES__ === true` and the schemes.
- **Request guard** (after Chromium's DevTools HTTP handler,
  `content/browser/devtools/devtools_http_handler.cc` at `f2700724f59f`:
  `RequestIsSafeToServe` ~134-142 refuses a `Host` that is not an IP or localhost, the
  DNS-rebinding defence; `OnWebSocketRequest` ~866-890 refuses a foreign `Origin`). Stricter
  because only the game document may call: `Host` exactly `127.0.0.1:<port>`; header
  `X-Roves-Api: 1` required (a cross-origin page needs a CORS preflight for it); `OPTIONS` is
  always refused and no response carries a CORS header; an `Origin`, when sent, must be the
  server origin; `Sec-Fetch-Site`, when sent, must be `same-origin`. Refusals are `403`.
  Every reply is `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`.
- **core:** `system_info` (the Servo shape: `os_type` `windows`/`macos`/Linux `ID`,
  `os_version` (`null` on Windows: no OS-version crate in the graph; Linux `VERSION_ID`,
  macOS `ProductVersion`), `bitness`, `architecture`, `engine_version` =
  `roves-cef-player cef-<CEF version>`); `exit` (`POST`) closes through the same path as an
  OS close request (log `close requested by the game command=exit`); `clear_content_cache`
  (`POST`) has no extraction cache to clear (the game is served from the package and every
  response is revalidated, section "Loopback cache policy") and keeps its documented
  contract: the game closes. `relaunch` (`POST`) closes the same way and, once the run
  returned and the profile lock is released, the entry point starts the same executable with
  the same arguments (`host_api::relaunch_if_requested`). `is_available` answers `true`.
  `prepare_needed` and `prepared` (`POST`) drive the startup preparation (section
  "Startup preparation"). `splash_state` (GET) and `splash_attached`, `splash_native`,
  `splash_finished` (`POST`) drive a custom startup screen (section "Custom startup
  screen"); without a declared splash `splash_state` answers `null` and the others `404`.
  Servo's `save_file` is not ported.
- **saves:** files `<profile root>\saves\<key>.save` of the persistent player profile;
  without one (`--roves-game-dir`, `--roves-isolated-profile`) every command answers the
  Servo "unavailable" values (`is_available` false). Commands and JSON replies are the
  Servo ones (`read` returns base64 or `null`, `most_recent` `{key, modifiedMs}`); `write`,
  `delete`, `clear` need `POST`, `write` takes the raw body (at most 32 MiB). Keys keep the
  Servo rules (non-empty, at most 200 bytes, not `.`/`..`, no `/ \ :` or NUL) plus portable
  file names (no other control character, none of `< > " | ? *`, no trailing dot or space, no
  Windows device name such as `CON` or `COM1`); invalid keys answer `400`. Writes go through
  `tempfile`'s `NamedTempFile` in the same directory, `sync_all`, then `persist` (rename over
  the target, tried again up to 5 times 100 ms apart on Windows, where an antivirus may hold
  the file, as Chromium's `ImportantFileWriter` does); leftover temporary files are removed
  when the server starts. Every save also has a copy in `<profile root>\saves-backup` (CRC-32,
  the save's modification time, its bytes). `read` uses it, and repairs the file, when the save
  is unreadable or differs from the copy with an unchanged modification time, or is empty or all
  zeros. A file with another time was replaced by somebody and wins; a missing file is a deleted
  save. The copy is outside `saves\` so a folder sync does not carry it to another computer.
  Chromium has no copy for its own files (`JsonPrefStore` sets a damaged one aside as `.bad` and
  starts empty); libraries: `tempfile` and `crc32fast`, already in the players. File I/O runs on
  tokio's blocking pool, so game files keep being served.
- **Tests:** `support/cef-host-api-tests` runs `server.rs` and `host_api.rs` under plain
  `cargo test` (guard, keys, saves round trip, routes, a save surviving a server restart);
  it is a separate CEF-free crate because the players' test binaries must link CEF, which
  their `dox` type-check feature does not provide. CI also runs the packaged player on
  `host-api-fixture/` three times with one persistent profile (write + `exit`, read back after
  a restart + `exit`, then `curl` refusals for a foreign Host, a missing header, a foreign
  Origin and a preflight). The fixture is a static page (style in `style.css`, as its CSP
  `default-src 'self'` refuses inline styles; a CSP violation fails the step). On WARP no
  accelerated frame arrives at all, so launch 3, which stays open past `--roves-timeout-ms`,
  ends on the `no-fresh-frame` path (exit 2); the step accepts that only with the WARP
  adapter and `closing imported=0`, and fails a launch that imported frames without
  releasing the startup screen. A static first screen does not need an animation to release
  it: on load-end the player calls welding's `resize` at the same size, whose
  `Invalidate(PET_VIEW)` makes CEF request a refresh frame from Chromium's frame-sink video
  capturer (`FrameSinkVideoCapturerImpl::RequestRefreshFrame` -> `kRefreshDemand`, which
  captures the current surface without new damage). Release of a static page on a real GPU
  is a manual check (CI has no GPU).

## Mods and DLC (`mods.rs`, implemented 2026-11-27, tested in the Windows workflow)

`support/cef-windows-player/src/mods.rs`, mounted by `server.rs` next to `content.rs`, so the
three players and `support/cef-host-api-tests` share it. User documentation: the wiki page
"Mods and DLC".

- **Game identity:** `game/roves-game.json` (written by roves-cli next to the build or the
  content archives, never inside them): `{"format": 1, "name", "version", "mods": bool,
  "dlc": {id: {version: sha256}}, "shared": {lib: {version, file, default}}}` (the older
  `{lib: version}` form is still read), `name`/`version` from the
  game's `package.json`. Without the file the game has no mod support (older packages): the
  `mods` module answers `is_supported` false and an empty list.
- **Discovery** (once, before the server starts; one `mods ...` log line): every
  `--roves-dev-mod=<folder>` (`roves mod dev`), then `dlc/` and `mods/` next to `game/` and
  `<profile root>/mods`. An add-on is a folder with `package.json` or a `.rovesmod` file (a ZIP
  of that folder, memory-mapped through `content::Content::open_archive`, entries stored or
  deflated). With `"mods": false`, `mods/` folders are not scanned and dev mods are refused;
  DLC still load. A broken `package.json` is skipped and logged; with the same id more than
  once the highest semver version wins (ties: the first place found), the others are logged.
- **package.json:** `name` (id, npm rules), `displayName`, `description`, `author`,
  `version` (semver), `main` (ES module, optional), `peerDependencies` (libraries reused from
  the game: each must be in `shared` with a version in range), `dependencies` (bundled,
  reported only), and `roves`: `kind` (`mod`/`dlc`), `game: {name, version range}`, `mods`
  (required add-ons with ranges), `steamAppId` (DLC). Ranges follow npm through
  `nodejs-semver` (the `semver` crate's Cargo rules differ: bare versions, `||`, hyphen
  ranges). The cover is `cover.png`/`cover.jpg`/`cover.webp` at the root.
- **Official DLC only:** outside `--roves-dev-mod`, a DLC must be a `.rovesmod` file whose
  SHA-256 (`sha2`, read in 1 MiB blocks) is `dlc[id][version]` in `roves-game.json`. roves-cli
  records it in the game project's `roves-dlc.json` when it packs the DLC and copies the list
  into the package. Any other DLC (unregistered id or version, a different build, a folder) is
  left out of the list with a log note, so an unmodified game never starts an unofficial DLC;
  someone who edits the installed game can change the list, which is accepted (user decision
  2026-11-28: no signature or key). Recognized DLC are enabled by default. The whole file is
  hashed at launch; a `steamAppId` also needs Steam's `is_dlc_installed`. A `kind: "mod"` in
  `dlc/` is refused.
- **Shared libraries:** the game's developer builds each library to share as its own entry
  chunk named after the package (`preserveEntrySignatures: "strict"`); roves-cli records its
  `file`. `/__mods/_shared/<lib>.js` answers a generated module `export * from "/<file>"` (plus
  `export { default }` when the chunk has one), so an add-on built with the library `external`
  and `output.paths` to that URL shares the game's module instance. A redirect would not: the
  module map is keyed by the requested URL. No import map, inline script or change to the game's
  `index.html`. `_shared` cannot collide with an add-on id (npm names cannot start with `_`).
  Verified with Vite 8 and pixi.js 8.19 in Chrome: the mod's `Sprite` is the game's class.
- **Compatibility:** game name and version range, shared libraries, then required add-ons
  (present, enabled, compatible, in range), repeated until stable. Every reason is reported in
  `problems`; an add-on with problems never loads.
- **Load order and state:** the saved order (`<profile root>/mods.json`: `disabled` ids and
  `order`, written atomically; in memory without a persistent profile), then dev add-ons, DLC,
  mods, each by id. New add-ons are enabled. The active set is fixed at launch (one document
  per window, reloads blocked); Chromium applies its per-extension prefs live
  (`extensions/browser/extension_prefs.cc` at `f2700724f59f`, `disable_reasons`), the player
  applies a change at the next launch (`core/relaunch`).
- **Serving** (`server.rs`, same cache policy as the game): for a game path, the last active
  add-on in load order with `overrides/<path>` wins, otherwise the game; `/__mods/<id>/<path>`
  serves an active add-on's own files (folders through ServeDir, archives from the mapping),
  and only the cover of an inactive one, as Chromium serves only enabled extensions' resources
  except their icons (`extension_protocols.cc`, `GetDirectoryForExtensionURL`). Everything
  else under `/__mods/` is `404`. Without add-ons the game is served as before.
- **Host API `mods`:** `is_supported`, `list` (id, kind, name, description, author, version,
  `cover_url`, `main_url`, location, `enabled`, `active`, `compatible`, `problems`, game,
  requires, libraries, `steam_app_id`), `restart_required`; `POST` `set_enabled?id=&enabled=`,
  `set_order` (JSON array body). roves-api `mods.loadAll(api)` imports each active `main_url`
  and calls its `activate(api, info)`.
- **Tests:** `support/cef-host-api-tests` (`server::mods::tests`): game file and ids,
  compatibility rules, official, changed, unregistered and folder DLC, Steam DLC without Steam, mods
  turned off, the highest version winning, state and load order across two launches, a
  `.rovesmod` archive, and the
  routes over real HTTP (override, encoded path, own files, inactive cover, `..`, unknown id).
- **Packaged test (Windows workflow, job `mods`, from the playable package of job `windows`):** `mods-fixture/test-mods.ps1`
  makes an official test DLC and a test mod around visual-novel-template with `roves mod
  create`, packs and checks them, packages the game with `roves bundle --shell-zip` (this
  player, shell-only) `--dlc` and `--no-mods`, and checks the player log: both add-ons loaded
  and run (the DLC's `overrides/index.html` adds its module, which calls `mods.loadAll()`; each
  shows a badge and logs a `ROVES-CI` line; the mod also draws a spinning star on the game
  canvas with the game's own pixi.js and @drincs/pixi-vn, recorded in `game/roves-game.json`
  `shared`, and logs `same-pixi=true`), a repacked copy of the DLC left out, only the DLC
  with `--no-mods`. The package with both add-ons is the `...-mods-windows-x64` artifact. The
  script also runs locally (Windows PowerShell 5.1 or 7) with a released player zip.

## Steam (`steam` feature, off by default; implemented 2026-11-25, not yet run in CI)

`cargo run --bin bundle -- <dir> --release --features steam` builds the player with
`steamworks` =0.13.1 (steamworks-sys 0.13.0, the crates of the legacy Servo `steam` feature;
MIT/Apache-2.0, Steamworks SDK redistributables under
Valve's terms). Without `--features`, the bundle binary keeps cef-rs' `build_bundle`; with
it, it builds the cdylib with those features itself (cef-rs builds it without features),
lays it out with cef-rs' `bundle` and copies steamworks-sys's `steam_api64.dll` (found
through cargo's `build-script-executed` message) next to the executable. A Steam package
ships that DLL next to `play.exe`.

- **One client** (`src/steam.rs`): game mode only, before CEF and the wgpu device exist (the
  Steam overlay hooks the renderer's device). App ID as Steam itself resolves it: the Steam
  launch environment (`SteamAppId`), else a development `steam_appid.txt` next to the
  executable (`Client::init_app`), else whatever `SteamAPI_Init` finds. Failure is never fatal:
  one log line `steam unavailable reason=<kind> <detail>` (or `steam initialized
  app_id=<id>`); no persona name or Steam ID is ever logged. `SteamAPI_RunCallbacks` runs
  once per SDL main-loop turn; the client is dropped (`SteamAPI_Shutdown`, log `steam
  shutdown complete`) before CEF shuts down, on every path where CEF was initialized.
- **Delay-loaded DLL:** build.rs links `steam_api64.dll` with `/DELAYLOAD` (plus
  `delayimp.lib`), so CEF's sandboxed child processes, which run the same `play.dll`, never
  load it, and the player checks the file exists before the first Steamworks call.
- **Host API `steam` module** (`host_api.rs`, platform-neutral: the Steamworks calls sit
  behind its `SteamApi` trait, so the macOS/Linux gates build it without steamworks and answer
  "unavailable"): the legacy `steam:` protocol's commands, query names and JSON
  (`ports/servoshell/desktop/protocols/steam.rs` at git `27ca0811d6d`): `is_available`,
  `get_player_name`, `get_app_id`, `is_achievement_unlocked{achievement_id}`,
  `get_stat_int{name}`, `get_stat_float{name}`, `is_dlc_installed{app_id}` (`GET`), and
  `unlock_achievement`/`clear_achievement` (each followed by `StoreStats`), `set_stat_int`,
  `set_stat_float{name,value}`, `store_stats`, `open_overlay{dialog}`, `open_store{app_id?}`
  (`POST`). Without the feature, without Steam or after shutdown every command answers the
  legacy "unavailable" value (`false`, `0`, `0.0` or `null`); a missing or malformed argument
  answers `400` (the legacy protocol failed the fetch). Steamworks calls run on the server's
  blocking threads (`Client` is `Send + Sync`), serialized with the callback pump by one
  mutex. roves-api `steam.ts` uses these routes when `__ROVES__` is the HTTP marker.
- **CI evidence (emulation only):** the workflow builds the Steam variant and runs it with the
  pinned, SHA-256-checked Goldberg/GSE Windows release (`emu-win-release-vs22.7z`,
  `release-2026_09_27`, LGPL-3.0) in place of `steam_api64.dll`, offline, App ID 480, with
  `ACH_WIN_ONE_GAME` and the int stat `NumGames` declared in its `steam_settings`: the fixture
  must see `is_available` true, `get_app_id` 480, unlock/unlocked/set/stat/store true/3. It
  also checks the delay-load import and the shutdown order. The plain package must answer
  `steam available=false`. None of this is evidence about the real Steam client, the overlay,
  ownership or Steam Cloud: the real-Steam smoke stays manual (next item).
- **Steam overlay with the real client** (by hand, Windows; first done on 2026-12-28):
  1. Steam up to date, running and signed in, its overlay on. An old client fails with
     `steam unavailable reason=FailedGeneric` (`No SteamClient023`: the client lacks the interface
     of the SDK we ship); exit Steam fully and start it again so that it updates.
  2. The account needs Spacewar (App ID 480): Win+R, `steam://install/480`, then it is in the
     Library; it need not be started. Without it the client answers `ConnectToGlobalUser failed`,
     the same `FailedGeneric` in our log. A client locked by its family PIN (Family View) answers
     the same for every app, although it looks signed in: unlock it first.
  3. Extract `roves_shell_windows_steam.zip`, copy `steam-overlay-fixture/game` into it as `game`
     and write `480` in a `steam_appid.txt` next to `play.exe`.
  4. `pip install pillow psutil`, then, once per view and without touching mouse and keyboard:
     `python steam-overlay-fixture/real_client.py <package> <out> offscreen` (and `window`). It
     opens and closes the overlay with Shift+Tab, requires the page to be covered and then back,
     and exit code 0. It stops if another window covers the game. The captures in `<out>` show the
     account's name and friends: do not publish them.
  5. For frame regularity wait about 20 s after launch: Defender scans the new package meanwhile.
- **Steam playable package:** `packaging/steam_package.ps1` derives it from the plain package
  (same `play.exe`, CEF runtime, `game\`, icons) with the Steam `play.dll` and the
  redistributable `steam_api64.dll`, after checking that every other file of the Steam bundle
  is byte-identical in the plain bundle; `licenses\rust-dependencies.txt` and
  `licenses\README.txt` describe the Steam build (with the Steamworks redistributable note)
  and `SHA256SUMS.txt` is rebuilt. CI launches it directly with no Steam client
  (`steam unavailable`, software frame on WARP, startup released, exit 0) and uploads it as
  `visual-novel-template-roves-cef-steam-windows-x64`.

## Local MCP bridge (optional, off by default; implemented 2026-11-24, fixture gate passed in CI)

Lets an MCP client (an AI agent, an IDE) read the state of a running game and interact with
it, for development and playtests only. Game mode only (packaged launch or
`--roves-game-dir`). **Off unless** the launch has `--roves-mcp`, or the executable's folder
contains the marker file `mcp\enabled` (written only into the MCP-enabled development
package, below). Off means: no pipe, no session record, welding's DevTools channel not
subscribed, and no `mcp` log line (gated in CI on the plain package). The same `play.dll`
serves both packages; `--roves-mcp` without a game is a usage error.

The macOS and Linux players (`support/cef-macos-gate`, `support/cef-linux-gate`, section
"Local MCP bridge" of their READMEs) compile the same `src/mcp.rs` and `src/mcp_rules.rs`
through `#[path]` since 2026-11-26: same switch, same package marker (macOS
`Contents/Resources/mcp/enabled`, Linux `mcp/enabled` next to the executable), same record
format, requests and page marker, with a unix-domain socket instead of the named pipe (below).
The SDL event builders and the `Input` hand-off of `click`/`press_key`/`type_text`
(`mcp::click_events`, `key_events`, `text_event`, `forward`) are shared by the three players.

Pieces (`src/mcp.rs`, pure rules in `src/mcp_rules.rs`, stdio server in `mcp/`):

- **Transport and discovery.** At launch, before the window and the browser exist, the probe
  opens the Windows named pipe `\\.\pipe\roves-mcp-<pid>-<128-bit random hex>` with tokio's
  `named_pipe::ServerOptions` (`first_pipe_instance`, so an existing pipe of that name cannot
  be squatted; `reject_remote_clients`) on its own thread, then writes the session record
  `%LOCALAPPDATA%\Roves\mcp\<pid>.json` (`version`, `pid`, `pipe`, 256-bit `token` from
  the OS RNG through `getrandom`, game `origin`) through a temporary file and a rename. The
  record is removed when the run starts closing (and at the end of every exit path). Log
  lines: `mcp enabled source=Switch|Package pipe=<name> record=<path>` (the token is never
  logged), `mcp call method=<m> ok=<bool>` (or `queued=true` for `evaluate`), `mcp session
  removed calls=<n>`, or `mcp unavailable source=... error=...` (the game still runs).
- **macOS and Linux transport.** The session directory is `~/Library/Application
  Support/Roves/mcp` (macOS) or `$XDG_RUNTIME_DIR/roves/mcp`, else
  `~/.local/state/roves/mcp` (Linux; a relative value counts as unset, as in the XDG Base
  Directory specification): `mcp_rules::record_dir`, also implemented by `server.mjs`. It is
  created with every missing part 0700, or, when it exists, must be a real directory (not a
  symlink) owned by the effective uid and is tightened to 0700 (`mcp_rules::private_dir`).
  The endpoint is the socket `<dir>/<pid>.sock` (tokio `UnixListener`, a stale socket of the
  same PID replaced, chmod 0600 after bind); the record field `pipe` holds its path. Every
  accepted connection's peer credentials (`UnixStream::peer_cred`: `SO_PEERCRED` on Linux,
  `getpeereid` on macOS) must name the player's effective uid, otherwise it is closed unread.
  The record is written 0600 (`mcp_rules::write_private`, fresh temporary file + rename, as
  on Windows). Socket and record are removed when the run starts closing. The gates log the
  same lines with the `gate: ` prefix.
- **Authentication.** The first line of every connection must equal the token (compared
  without an early exit) within 5 s; otherwise the pipe closes without answering anything.
  Then one JSON request per line (at most 20 KiB), one JSON reply per line (`{"value": ...}`
  or `{"error": "..."}`); 8 queued requests at most, 10 s per answer, idle connections closed
  after 120 s.
- **Requests**, handled on the main loop (at most 4 per turn):
  `state` (host-side: origin, last on-origin URL, title, `loaded`, `startup`
  `none|loading|released|failed`, `input_ready`, window size in points and pixels, scale,
  suspension, imported/presented frames, input counters, console count and last 50 lines; no
  page script); `evaluate` (`{"expression"}` up to 16 KiB; CDP `Runtime.evaluate` by
  reference in a per-call `objectGroup`, `awaitPromise: false`, `userGesture: false`, a
  1000 ms script `timeout` and `allowUnsafeEvalBlockedByCSP: false`, sent through welding's
  in-process `send_devtools_message` = `CefBrowserHost::SendDevToolsMessage`; the reply is
  matched by id in welding's bounded DevTools queue, drained every loop turn while the bridge
  is on; a result with `subtype: "promise"` is refused, any other object or function is then
  fetched by value with `Runtime.callFunctionOn` (`function () { return this; }`,
  `returnByValue`) on the same reference, and the group is released with
  `Runtime.releaseObjectGroup` when the call ends; exceptions, non-JSON values and results
  over 64 KiB are errors; 5 s without a reply for the whole call is an error; only a
  top-level Promise is detected, one nested in a returned object is serialized as `{}`);
  `click` (`{"x","y"}` window points = SDL logical coordinates, CSS pixels at page zoom 1;
  left down + up), `press_key` (`{"key"}`, a fixed list: ArrowLeft/Right/Up/Down,
  Enter, Escape, Space, Tab, Backspace, Delete, Home, End, PageUp, PageDown; down + up, no
  `Char`) and `type_text` (`{"text"}`, 1..256 printable characters, one `Char` each). The
  three input requests build ordinary SDL events (device id `0x524F4D43`, never pushed into
  the SDL queue) and hand them to the game's `Input`, the same translation and welding calls
  as real input, counted in `game input forwarded=...`; they are refused with "input is not
  ready" exactly when real input would be discarded (before the accepted load-end; in the
  packaged launch, before the startup screen is released).
- **Why `evaluate` is by reference.** A single `returnByValue` evaluation cannot refuse a
  Promise: V8's inspector serializes a by-value object as plain JSON without its `subtype`
  (`ObjectMirror::buildRemoteObject`, `WrapMode::kJson`, `src/inspector/value-mirror.cc`), so
  `Promise.resolve(42)` arrived as `{"type":"object","value":{}}` and passed as `{}` (local
  GTX 1050 fixture smoke of `9d691517300`, `smoke.mjs` Promise assertion). A thrown value is
  wrapped by reference in either mode (`InjectedScript::wrapEvaluateResult`) and is reported
  from `exceptionDetails.exception.description`, so exceptions were never affected.
- **Server** (`mcp/server.mjs`, Node.js 20+, the official MCP TypeScript SDK
  `@modelcontextprotocol/server` 2.4.0 and zod 4.4.3, the same pins and lockfile the retired
  Blitz dev-mcp used, commit `d587feb97f6`). Stdio MCP tools `get_state`, `evaluate_script`,
  `click`, `press_key`, `type_text`. On start it reports the running sessions on stderr; every
  tool call rereads the records (valid shape, PID alive), so the game may start later; with
  several games it asks for `--pid <PID>`. Consumer instructions: `mcp/README.md`.
- **Page capability `isMcpEnabled()`** (2026-11-25, implemented, not yet built or run in
  CI). `@drincs/roves-api/core`'s `isMcpEnabled()` reads `window.__ROVES_MCP__ === true`
  synchronously; `isAvailable()` reads the host marker `__ROVES__` (section "Host API").
  Delivery (since 2026-11-25 in `page_init.rs`, shared with `__ROVES__`, so every game-mode
  launch has it; the bridge only adds `__ROVES_MCP__` to the script when `mcp::start`
  succeeded): the producer is created on `about:blank` instead of the game URL. Every loop
  turn the host tries CDP
  `Page.enable` through the same in-process DevTools channel until the browser exists; after
  its successful reply it sends `Page.addScriptToEvaluateOnNewDocument` (`source` only, main
  world, `runImmediately: false`); when that reply carries an `identifier` (log `page markers
  registered identifier=<id> mcp=<bool>`) the
  host calls welding's `navigate_to_url(<origin>/)` (log `game navigation url=...`). The
  script (`mcp_rules::page_marker_script`, unit-tested) returns early unless `window.top
  === window` and `location.origin` equals the game's `http://127.0.0.1:<port>` literal, then
  defines `__ROVES__` (frozen host marker) and, with the bridge, `__ROVES_MCP__` as `{ value:
  true, writable: false, enumerable: false, configurable: false }`. It contains nothing else:
  no pipe, no token, no record path. A CDP error, or no reply within 60 s, logs `page
  markers unavailable mcp=<bool> error=...` and loads the game anyway without the markers
  (fail-closed; `state.page_capability`
  `pending|registered|unavailable`). `evaluate` is refused until the registration settled, so
  it never runs in the bootstrap document. Navigation events of `about:blank` are skipped
  (log `page bootstrap event skipped ...`) only until the game commits on its origin
  (load-end: until the accepted game load-end); afterwards `about:blank` is an off-origin
  navigation as before. Bridge off or unavailable: the same bootstrap, without the MCP marker.
  **Why this guarantees the entry script:** Chromium stores the script in the DevTools
  session's browser-originating state before answering
  (`content/browser/devtools/protocol/page_handler.cc`
  `AddScriptToEvaluateOnNewDocumentInternal`, ~793-821, `browser_originating_session_state()
  ->scripts_to_evaluate_on_new_document`), which is re-sent to every renderer the session
  attaches to, so it survives the cross-site `about:blank` -> loopback renderer swap. In the
  renderer, `InspectorPageAgent::DidCreateMainWorldContext`
  (`third_party/blink/renderer/core/inspector/inspector_page_agent.cc` ~1076-1101) injects
  the stored scripts when each frame's main-world context is created, before the parser runs
  any page script. That probe reaches the page agent only after `Page.enable`
  (`InspectorPageAgent::enable` ~557-564 calls `instrumenting_agents_->
  AddInspectorPageAgent(this)`; `Restore` ~526-529 re-enables it in each new renderer), and
  `InspectorInjectedScriptManager::InjectScripts`
  (`inspector_injected_script_manager.cc` ~61-73) has no other caller: without `Page.enable`
  the registration is answered with an identifier but never runs (CI run 45575923510: the
  entry script saw no `__ROVES_MCP__` descriptor). The Page domain therefore stays enabled
  for the MCP session; its events are drained and dropped, and since CEF installs its own
  JavaScript dialog manager, dialogs are only reported to the session, not delegated to it
  (`page_handler.cc` `DidRunJavaScriptDialog` ~647-671, `Enable` ~703-731). Same-origin child
  frames get the script too and return at the `window.top` check; cross-site frames are
  separate targets (no auto-attach) and never get it. Revision `f2700724f59f`, sparse
  checkout of those files and `content/browser/devtools/protocol/`.
  **Missing welding API (no upstream request opened):** welding e991684 owns the
  `CefApp`/`CefRenderProcessHandler` (`WeldApp::build` and `WeldRenderProcessHandler` in
  `welding/src/app.rs` are `pub(crate)`; the handler implements only
  `on_process_message_received` for `weld.eval`) and ignores `extra_info` at browser
  creation, so a host cannot add CEF's own document-start hook `OnContextCreated` (or pass
  per-browser data to the renderer) without forking welding. The minimal upstream path would
  be a `CefSurfaceConfig` field for document-start main-world scripts, applied by welding's
  render-process handler in `OnContextCreated` (with the frame's top-level/origin known
  there) and delivered through `extra_info`. The CDP route above needs no fork and uses
  only welding's public DevTools channel, so it was chosen; it costs two CDP round trips and
  an `about:blank` commit before the game URL (every game-mode launch since the host API
  marker; the cost is visible in the startup timeline, not measured separately yet). Rejected:
  `execute_script`/`request_script_result` after load-start (races the page's own scripts),
  a `<script>` rewritten into the served HTML (changes the game's bytes and CSP), a URL
  parameter or cookie (page-controlled, not top-level-only).

**Security model.** Same user only. Windows: the record lives in the user's profile (default
ACL: the user, SYSTEM, Administrators), the pipe accepts no remote client, and nothing works
without the token. macOS/Linux: the socket and the record live in a 0700 directory owned by
the user (0600 each), connections from another uid are closed by the peer-credential check,
and nothing works without the token. Any process of the same user can read the record and
drive the game; such a process could already open or debug the game process itself, so this
adds no privilege.
No TCP listener and no `--remote-debugging-port`/`--remote-debugging-pipe` switch is used; the
loopback HTTP server is unchanged. The page receives only the read-only boolean
`__ROVES_MCP__` (top-level document on the game origin, bridge running; see above): no
binding, no message router, no other script, the CDP session is browser-side only, and only
the Page domain is enabled (MCP-enabled launches only, for the document-start marker; its
events are dropped). The sandbox (bootstrap broker, sandboxed renderers) and the origin policy
(off-origin commit = FAIL and close; popups refused) are unchanged: an expression that
navigates away still trips the origin check. `evaluate_script` can change game state: it is
a command for trusted local clients. MCP is recommended for testing and can also be enabled
in desktop game releases.

**Chromium reference** (`support/chromium-reference` at `f2700724f59f`, sparse checkout of
the three files below for this change). `content/browser/devtools/devtools_pipe_handler.cc`
(`DevToolsPipeHandler` constructor, ~396-412): `--remote-debugging-pipe` attaches a client to
`DevToolsAgentHost::CreateForBrowser` over two inherited file descriptors (on Windows
`_get_osfhandle`, ~144/228) with NUL-delimited JSON or CBOR framing and no authentication: a
port-less transport whose access control is "only the parent process holds the handles".
`chrome/browser/devtools/remote_debugging_server.cc` (~90/133: bound to `127.0.0.1`;
`IsRemoteDebuggingAllowed` ~162-182: policy pref and, in Chrome branding, refusal with the
default user-data dir): `--remote-debugging-port` has no authentication either, only the
loopback bind. Roves needs a client that is **not** its parent (the MCP client starts after
the game), so it keeps Chromium's port-less idea (no socket) but replaces "inherited handles"
with a per-session token over a local named pipe, and it uses CEF's in-process
`SendDevToolsMessage` (the `AttachClient` path of `content/public/browser/devtools_agent_host.h`
~120/172) instead of either switch, so CEF never exposes the whole browser target. The
`Runtime.evaluate` options are CDP's documented parameters. The result shape was then checked
in V8's inspector sources as vendored by the `v8` crate 152.2.0 (`src/inspector/value-mirror.cc`
`toProtocolValue`/`ObjectMirror`/`SymbolMirror`, `injected-script.cc` `wrapEvaluateResult`,
`v8-runtime-agent-impl.cc` wrap modes), not CEF 154's own V8 build.

**Libraries evaluated.** Reused: welding's DevTools channel (`devtools_protocol`,
`send_devtools_message`, `poll_devtools_message`) instead of an own observer; the probe's
`Input` for interaction; tokio (`named_pipe` on Windows, `UnixListener` + `peer_cred` on
macOS/Linux, `io-util`, `time`, `sync`, all already compiled in the graph) for the
transport; serde_json (already in the graph through cef and welding) for JSON; `getrandom`
0.2.17 (already in the three lockfiles; since 2026-11-26 a direct dependency of the three
players, replacing the Windows-only `BCryptGenRandom` call and its windows-sys feature) for
the token and the pipe nonce; `libc` 0.2.191 (already locked) for `geteuid` in the macOS/Linux
peer and directory-owner checks; the official MCP TypeScript SDK for the protocol. Not used: `rmcp` (Rust MCP SDK; a self-contained `.exe` would avoid Node, but it
adds a crate graph to review and a second binary, while the TypeScript server already ran in
this repository), CEF's `--remote-debugging-port` (unauthenticated TCP),
`--remote-debugging-pipe` (needs the client as parent process), welding's
`request_script_result` (renderer-side evaluation, no CSP option, no time limit), CDP
`Input.dispatch*` (would bypass the probe's input translation that the real game uses). No
CEF fork, no new Cargo crate (one lock line: `serde_json` as a direct dependency).

**Verification of the macOS/Linux bridge (2026-11-26).** Local only: `mcp_rules` stand-alone
tests (10 on Windows; the unix directory/permission test compiles only on unix and runs in
the gate workflows' assembly steps), `cef-host-api-tests` (now including `mcp_rules`, 71
tests) and its `cargo check --tests --target x86_64-unknown-linux-gnu`, clippy `-D warnings`
`dox`/`dox,steam` for this player and cross for both gates, `cargo fmt --check`, `node
--check` and `smoke.mjs list-only` on Windows, YAML and `bash -n` of the workflows. CI gates
added, **not run yet**: on macOS and Linux an MCP-enabled package (artifacts
`cef-macos-gate-arm64-mcp`, `cef-linux-gate-x64-mcp`), the fixture smoke on it with the MCP
fixture as the packaged game (directory 0700, socket and record 0600, interaction), the
disabled smoke on the standard package (bridge off; bridge unavailable: Linux
`XDG_RUNTIME_DIR` points at a file, macOS a file at the session directory's path) and the
packaged launch smoke; release assets `roves_shell_{macos,linux}_mcp.zip`.

**Verification of `isMcpEnabled()` (2026-11-25).** Local only: `mcp_rules` tests (8,
including the page script bounds), `cargo check`/`clippy -D warnings --features dox
--all-targets` and `cargo fmt --check` on Rust 1.99.1, `node --check mcp/smoke.mjs`,
roves-api `npm test` (5 cases, no window/regular browser/bridge/no bridge/non-boolean). CI
gates added, **not run yet**: the fixture smoke now also requires the marker as
`{ value: true, writable: false, enumerable: false, configurable: false }` in the entry
script `mcp/fixture/entry.js` (classic, parser-blocking, first page code), unchanged after
assignment and `delete`, absent in the same-origin child frame `frame.html`, the only
bridge-named global, and the `registered`/`game navigation` log lines; the new step "MCP
disabled smoke on the fixture (WARP)" (`smoke.mjs disabled`) runs the plain package's
`play.exe` on the same fixture without `--roves-mcp` and with `--roves-mcp` while
`LOCALAPPDATA` points at a file (bridge cannot start): direct load, marker absent in entry
script and child frame, no record, no bootstrap line, exit 0. Regular browser: the same
`roves-api` unit tests only; the Chrome DevTools (MCP) check of the fixture served over HTTP was not run (tool permission not granted in this session).

**Verification.** Local: `rustc --edition 2024 --test src/mcp_rules.rs` (7 tests), `cargo
check/clippy --features dox --all-targets`, `node mcp/smoke.mjs list-only mcp/server.mjs`, and
the server against a scripted fake pipe (discovery, token, errors). CI (fixture gate on every
run; packaged smoke and MCP package upload only with the MCP candidate opt-in,
`enable-mcp=true` or the `[cef-mcp-candidate]` commit marker): see "CI
(`cef-windows-player.yml`...)", MCP steps. On `9d9f43f5d97` the fixture smoke passed in CI
(run `45468335122`, WARP) and in one local run on a GTX 1050: evaluation (values, exception,
Promise refusal), trusted click, ArrowRight key, typed text, exit 0. (An earlier local run of
`9d691517300` failed the Promise refusal, fixed in `9d9f43f5d97`.) **Not verified yet:** the
packaged-launch MCP smoke and the MCP-enabled artifact (no candidate run yet), any session on
a real game.

**Limitations.** Windows only; Node.js 20+ needed by the server; one request in flight per
connection; `evaluate` is synchronous only and reads the main frame's main world; `click` is
left button only, no hover/drag/wheel; `press_key` has no modifiers and no character (use
`type_text`); text without browser focus (WARP) may not reach an `<input>` (the CI fixture
records `keypress`); no screenshot tool (welding's `request_snapshot_png` exists, not wired);
records of a crashed game stay until the PID is reused or the file is removed (the server
ignores dead PIDs).

**Integration contract for `roves-action` and Packmaster (not implemented there; see
`TODO.md`).** Input `enable-mcp` (Action) / "Enable MCP for AI assistants" (Packmaster),
default **false**. False: the package is produced exactly as today (no `mcp\` folder). True:
copy `support/cef-windows-player/mcp/{server.mjs,package.json,package-lock.json,README.md}`
into `<package>\mcp\`, run `npm ci --omit=dev --ignore-scripts` there (Node 20+), create the
empty file `<package>\mcp\enabled`, and document the client entry `node <package>\mcp\server.mjs`. No different
engine binary is required. A target without this support (any non-Windows target, or a shell
release older than the one that ships the bridge) must fail with a clear error instead of
silently producing a package without MCP.

## Windowed view (`--roves-view`; implemented 2026-12-27, Windows default since 2026-12-28)

The player has two ways to show the page, chosen with `--roves-view=window|offscreen`:

| | `window` | `offscreen` |
|---|---|---|
| Default for | Windows packages | macOS, Linux, the fixture |

Off-screen, Chromium captures each frame, welding copies it and wgpu draws and presents it. In the
windowed view (game mode only) Chromium presents by itself into a child window that covers the player's client area, as in any
Chrome window. The page then has about Chrome's input latency and the player's process does
almost nothing per frame (numbers: `docs/ROVES_PERFORMANCE.md`, "Finestra diretta").

- welding creates the browser with `CefSurfaceConfig::parent_window` (`ROVES_PATCHES.md`,
  change 8). Host API, navigation policy, dialogs, DevTools channel, MCP and synthetic input are
  the same code as off-screen. Mouse, keyboard, IME, cursor and `<select>` lists are Chromium's
  own.
- Startup screen: the child window starts next to the client area, outside the visible part,
  where the page still runs and paints, and wgpu draws the startup screen as before. `page_frame.rs`
  learns that the page has drawn from its own `requestAnimationFrame` (one `Runtime.evaluate` on the
  DevTools channel); then the window moves over the client area. A custom startup screen that
  comes back moves it out again.
- Closing: the player presents one black frame before CEF removes the child window, which would
  otherwise uncover the startup screen's last frame (`State::present_black`).
- Minimized: Chromium's window is hidden, so the page gets `visibilitychange` and no frames.
- Log: `page frame clock=chromium`, `page frame shown count=N path=window`,
  `browser window shown=true`. There is no frame to read back, so the frame statistics and
  `--roves-timings` say nothing about the page's frames: measure from the screen.

- Steam overlay: it draws in the swap chains of the game's process, and here the page's one is
  Chromium's. With Steam running the player therefore adds `--in-process-gpu` (`gpu
  in-process=true reason=steam-overlay priority-raised=true`), which moves Chromium's GPU code out
  of its sandboxed process. The player then takes the priority class Chromium gives that process
  (`ABOVE_NORMAL_PRIORITY_CLASS`, `content/gpu/gpu_main.cc`, skipped in process); without Steam
  nothing changes. CI opens an overlay with Shift+Tab over both views
  (`steam-overlay-fixture/smoke.py`, GSE emulator): it covers the page, and without the switch it
  does not. Valve's own overlay module, loaded in CI without an account, runs with the player
  without crashes. The real client's overlay (2026-12-28, v0.10.3, GTX 1050) opens and closes in
  both views; keys and clicks on it do not reach the page, later ones do, and the player exits
  with 0 each time (the crash below is the emulator's only).
  The emulator's overlay often crashes the process at exit once it was opened (`0xC0000005`,
  seen off-screen on WARP). Repeated CI runs with Steam shut down before the player's device (the
  player's order), after it and never crashed 2 of 4, 4 of 4 and 2 of 2 times, the last two always
  at the same address inside the emulator's `steam_api64.dll`. The smoke therefore accepts that
  exit code after `steam shutdown complete`, and still reports where it happened. In the windowed
  view the same overlay can also stop the exit on a message box of its own: 6 of 80 exits with the
  overlay opened (4 of 40 with v0.10.9, 2 of 40 with v0.10.10) and 0 of 80 without it, always with
  `steam_api64.dll` calling `MessageBoxW` from the GPU thread. The smoke accepts that box only once
  the player is closing.

The player always refuses Windows' throttling of its process, in every package and view
(`SetProcessInformation`, `ProcessPowerThrottling`: execution speed and timer resolution; log
`windows throttling-off=true`, false before Windows 11). The Steam build uses the windowed view
too (since 2026-12-28), and there it matters: without it, with `--in-process-gpu`, a game started right after another one was closed often got page frame intervals of P50 15.6 / P95
31 ms, the step of Windows' coarse timer: 5 of 6 such runs in the last series on the GTX 1050,
against 0 of 11 with it (P95 17.7-18.1 ms) and 0 of 3 with the GPU in its own process (17.1 ms).
`timeBeginPeriod(1)` alone does not help. Chromium has the same call in `base/win/win_util.cc`
(`SetProcessTimerThrottleState`). The price of `--in-process-gpu`: a crash in the GPU code ends the
game instead of restarting Chromium's GPU process.
A standard package that a player adds to Steam as a "non-Steam game" has no Steam support of its
own: start it with `--roves-view=offscreen` if the overlay does not appear.

Not tested: several monitors with different scale or refresh rate, because the hidden window may
count as being on the neighbouring one until it is shown. CI: the packages run
windowed in every step (the MCP smoke also requires a page as large as the window, which is
larger than the runner's desktop); the off-screen MCP and overlay smokes and the fixture cover
the other path.

## Software paint (WARP and PCs without a GPU; implemented 2026-11-25, not yet run in CI)

Accelerated OSR delivers no importable frame on WARP (`Microsoft Basic Render Driver`,
`DeviceType::Cpu`: the CI runner, and what Windows uses on a PC without a GPU or driver), so
the window stayed black and the packaged game never left its startup screen. The player now
chooses the paint path once, before the browser exists (`game_rules::paint_path`, shared with
the Linux gate): on a CPU adapter, or with `ROVES_FORCE_CPU_PAINT=1` (tests), it creates the
browser with `prefer_accelerated = false`. The vendored welding (`support/vendor/wgpu-weld`,
changes and upstream texts in its `ROVES_PATCHES.md`) then uses CEF's standard software OSR
path: `CefWindowInfo::shared_texture_enabled = 0`, `CefRenderHandler::OnPaint` with a
`width*height*4` BGRA buffer and pixel dirty rects, at the same `windowless_frame_rate` (60).
Only the dirty rows are copied inside the callback; the union of the dirty rectangles is
uploaded with `Queue::write_texture` into one persistent `Bgra8Unorm` texture (recreated on
resize) that `acquire_frame` returns like an imported frame, so composition, the startup
gate, checks and readback are unchanged. Chromium's own software compositor works the same
way (`components/viz/service/display_embedder/software_output_device_win.cc`, damage rect
per frame, reference `f2700724f59f`).

Log lines: `paint path=Software("cpu-adapter") evidence=software`, `producer created
accelerated=false background=<white|transparent> evidence=software`, `import frame=1 ...
path=cpu-paint-upload evidence=software` (accelerated: `paint path=Accelerated
evidence=accelerated`, `path=dx12-shared-handle`). A software frame shows the game; it is no
evidence about the DX12 shared-handle import, which remains a real-GPU check. CI (WARP) now
requires the software path: 16 `PASS pixel` lines in the fixture run, the template package
released from its startup screen with a software frame (exit 0), the persistent-profile and
host API launches exit 0. Cost: one CPU copy of the dirty rows plus one texture upload per
painted frame (not measured; performance flow). In `--roves-sustained` the stall mailbox
re-poll is observational and sees no DX12 frame in software mode.

## First-use GPU stalls (2026-12-01, updated 2026-12-10)

The first time a game draws a new combination of effects (blur, shadows, rounded clips,
gradients, an opacity and scale animation) Skia Graphite compiles the D3D pipelines it needs
and the GPU process stalls. Measured on the visual-novel-template settings dialog, cold profile,
NVIDIA: its 100 ms opening animation is not seen at the first open; Chromium keeps the
pipelines in the profile (`GPUPersistentCache`, `GrShaderCache`, `ShaderCache` under the CEF
cache directory), and deleting only those directories brings the stall back.

**Why the opening animation is lost (Chromium trace, 2026-12-10, Roves CEF package
`roves-package-chrome-windows-24`).** Two causes add up:

1. The dialog's `enter` keyframes (tw-animate-css, used by shadcn) contain
   `filter: blur(var(--tw-enter-blur,0))`. Blink refuses to run a filter animation on the
   compositor when an operation "moves pixels", and `BlurFilterOperation::MovesPixels()` is
   true even for `blur(0)` (`compositeFailed` 4096, `kFilterRelatedPropertyMayMovePixels` in
   `third_party/blink/renderer/core/animation/compositor_animations.cc`). On the main thread
   the animation starts at the frame time just after the click, while the first open keeps
   the main thread busy for 200-300 ms (about 145 ms of script, the game's React render, and
   134 ms of forced style and layout): the animation has ended before the first frame with the
   dialog. The Roves CEF build fixes this (fork `ROVES_CHANGES.md`, zero blur and zero drop
   shadow do not move pixels); with the same keyframes without `filter` the animation ran on
   the compositor through the main-thread work. Verified with `roves-package-chrome-windows-30`
   (the CI's pin): the original keyframes animate on the compositor, 7-8 frames in 100 ms.
2. On the compositor the GPU process still waits 25-45 ms in `CommandBuffer::addRenderPass`
   for pipelines compiled on first use: 4-6 frames drawn during the 100 ms animation, one gap
   of 43-76 ms. With the pipeline keys recorded on this flow and precompiled (33 of 35), 6-7
   frames and a largest gap of 22-30 ms: the animation is smooth.

Chromium (`f2700724f59f`) offers no way for an embedder to compile arbitrary pipelines ahead of
use: the cache keys include adapter, driver, Chromium, Skia and Dawn versions (a cache built on
another machine is useless), and `kSkiaGraphitePrecompilation`
(`gpu/command_buffer/service/graphite_precompile.cc`, off by default) only covers a fixed list
without blur. Measured with `--enable-skia-graphite-precompilation`: 167-217 ms, no gain.
The player uses faster compiles:

- **Faster compiles** (`GRAPHITE_FAST_SHADERS` in `app.rs`): the switch
  `--enable-features=SkiaGraphite:dawn_disable_d3d_shader_optimizations/true`, read in
  `gpu/config/gpu_finch_features.cc` and turned into the Dawn toggle
  `d3d_skip_shader_optimizations` by `gpu/command_buffer/service/dawn_context_provider.cc`.
  Naming the feature does not move Graphite: `gpu/config/gpu_util.cc` checks the GPU blocklist
  first and decides Intel GPUs through `kSkiaGraphiteWinIntel` (which ignores the param).
  Cold first open 83-150 ms; a warm blur-heavy scene keeps p50/p95/p99 at 16.7/16.7/16.8 ms
  with the same 3D load (Performance counter `GPU Engine 3D`), so unoptimised shaders cost
  nothing measurable there. Not measured on Intel or AMD.

**Why the player cannot warm the shaders from the game's CSS (measured 2026-12-01/02, same
NVIDIA machine, cold profile, 3 launches each).** A second windowless browser, created before
the game's and drawing the 20 effects roves-cli extracted from the template's stylesheets
(backdrop and filter blurs, shadows, blend modes, each plain, half transparent and as an
animated composited layer, at the window's size and scale), ran in 0.7-1.8 s and left the
first open at 83-133 ms (without it 100-133 ms). Bisecting the real dialog under the startup
screen: only its blurred overlay 100-150 ms, only its content 33 ms. A Chromium trace
(`--trace-startup` with `--trace-startup-format=json`, categories `gpu,skia,skia.gpu,
disabled-by-default-skia.gpu,gpu.dawn`) shows the stall is a raster task waiting for Graphite
pipelines compiled on first use: `TessellateStrokesRenderStep ... AnalyticClip` (stroked SVG
icons inside a rounded `overflow` clip, in a 4x MSAA tile, 45-73 ms) and `BitmapTextRenderStep
... AnalyticClip` (text in the same clip, 19-41 ms). A page of generic primitives (text,
stroked and filled SVG, rounded rects, gradients, images) inside rounded clips covered most of
them but not reliably (67-200 ms): a pipeline key holds more than its label (tiling, draw order,
clip kind), so a page drawn from outside the game can only guess. The hidden browser was
removed; the exact solution needs Skia's serialized pipeline keys
(`ContextOptions::fPipelineCachingCallback`, `PrecompileContext::precompile`), which Chromium
does not expose to embedders (see the custom CEF plan in `TODO.md`). 

### Graphite pipeline keys (Roves CEF build)

The Roves CEF build (fork `gpu/command_buffer/service/roves_pipeline_keys.{h,cc}`) exposes
Skia's serialized pipeline keys through two Chromium switches, which the player lets through
to CEF unchanged (`app.rs`, they are not player options):

- `--roves-record-pipeline-keys=<file>`: the GPU process appends the key of every Graphite
  pipeline it creates to `<file>` (format `RVPK` v1). On Windows the GPU process cannot write
  files from its sandbox, so recording also needs `--disable-gpu-sandbox` (development only).
- `--roves-precompile-pipeline-keys=<file>`: at GPU process start the keys are compiled before
  the first frame needs them; the log gets `Roves: precompiled <n> of <total> Graphite
  pipelines in <ms> ms`. Keys from another Chromium/Skia version are skipped.

Not used by the packaged player: keys recorded on the real flow remove the GPU stall of cause
2 above, but need a recording on the same kind of machine. The player uses paint
descriptions instead:

- `--roves-precompile-paints=<file>` (Roves CEF build, fork change 16): a JSON list of paint
  cases (paint, Skia blend modes, draw types, analytic clip, render passes) that the GPU process
  hands to Skia's `Precompile` before the game draws, as Chromium's `graphite_precompile.cc`
  does for its own list. The log gets `Roves: precompiled <n> of <total> paint cases in <ms>
  ms`; an official CEF build ignores the switch.
- In game mode, only when the package has `game/roves-effects.json` (roves-cli
  `--precompile-effects`, roves-action `precompile-effects`, Packmaster's "Precompiled
  effects" switch, all off by default; user decision 2026-12-10, after the measurements
  below), the player writes `roves-paints.json` to the CEF cache directory at every launch
  and passes it (`precompile_paints` in `app.rs`, cases in `paints.rs`): one case per distinct
  CSS effect of `game/roves-effects.json` (blurs, shadows, gradients, masks, blend modes, clip
  paths). Log line: `precompile paints effects-file=true effect-cases=<n> written=<bool>`
  (without `written` when the file has no such effect: nothing is passed), or `precompile paints
  effects-file=false` when the game has no such file. Until 2026-12-29 four base cases for
  generic UI primitives were added to the game's; removed because of the measurement below.
- `--roves-precompile-paints=<file>` given on the player's command line replaces that file,
  to tune the cases without rebuilding the player.

Measured 2026-12-10 (`roves-package-chrome-windows-30`, this player at `ace51f3b4f1`,
visual-novel-template without `roves-effects.json`, so the 4 base cases only, fresh cache per
run, same NVIDIA PC): with the cause 1 fix the original `enter` animation runs on the compositor
at the first open, 7-8 frames in its 100 ms, largest gap 24-33 ms, **with or without** the
paint cases. The base set takes 2.4 s cold (0.6 s with a warm cache) on GPU-process background
tasks, about 5 s of CPU time and 2-11 MB of GPU-process memory; on this screen it gave no
measurable gain, so the player no longer adds it. The GPU driver's own shader cache was warm in these runs.

## Custom startup screen (`--splash`, implemented 2026-12-18)

A game packaged with roves-cli `--splash <module>` carries `game/roves-splash/` (the module
bundled by esbuild with its assets) and a `splash` entry in `game/roves-game.json`:
`{module, mode: roves|background|image, background: "#rrggbb", image, bar, hold}`
(`mods.rs` `GameSplash`; parsed leniently: an unknown mode, or `image` without an image, falls
back to `roves`; an invalid module path drops the splash). The developer contract and context
are in `@drincs/roves-api/splash` and the wiki page "splash".

- **Native layer** (`app.rs` `splash_commands`, `Screen`): before the page paints, the
  player draws `roves` (today's screen), `background` (the colour, optional bar) or `image`
  (`splash.rs` `native_image`: SDL `Surface::load_png_io`, at most 8 MiB, scaled to at most
  2048 px, premultiplied; logs `splash native image size=` or `... unavailable error=`, which
  falls back to the background). The failure screen is unchanged.
- **Page side**: the document-start script (`mcp_rules::page_marker_script`, `splash_script`)
  installs capture-phase guards that drop keyboard, pointer, wheel and touch events whose
  `composedPath()` does not contain the overlay host, defines the frozen, non-writable
  `window.__ROVES_SPLASH__ = {attach, end}` and `import()`s the module; a failed import ends
  the guard and posts `splash_finished?reason=error`. roves-api's `runSplash` creates the
  `<roves-splash>` host (shadow root, `position:fixed; inset:0`, top z-index), sets
  `document.body.inert`, posts `splash_attached` after two animation frames, and
  `splash_finished?reason=done|cap|error&elapsed_ms=` when it ends.
- **State machine** (`game_rules::SplashNative`, unit-tested): `Shown` -> `Releasing` (on
  `splash_attached` unless `hold`, or on `splash_native?action=release`) -> `Hidden` on the
  first fresh game frame imported after the release (welding `resize` at the same size
  forces one), or `SPLASH_RELEASE_SETTLE` (1 s) for static pages. Caps: no `splash_attached`
  within `SPLASH_ATTACH_CAP` (5 s) after load-end releases (`not-attached`); a `hold` screen
  without `release` within `SPLASH_HOLD_CAP` (30 s) releases (`hold-cap`). `action=show`
  brings back the configured or the Roves screen (optional bar). The page's overlay owns
  `prepare()` (`gameReady` waits for `roves:prepared`), so the native screen is not held by
  the preparation; input goes to the page once the native layer is hidden (the overlay guards
  the game).
- **Log lines**: `splash declared mode=<m> hold=<bool> bar=<bool> module=<path>`, `splash
  attached after_ms=<n>`, `splash native release`, `splash native show screen=<s> bar=<b>`,
  `splash native hidden reason=<frame|settled|not-attached|hold-cap>`, `splash finished
  reason=<r> elapsed_ms=<n>`, `splash fresh-frame requested ok=<bool>`.
- **macOS/Linux**: the same contract through the shared host API and
  `cef-macos-gate/src/startup_screen.rs` (`Look::Custom`, `CustomSplash`), with
  `prepare_needed` still `false` there.

Verified 2026-12-19 on Windows with the visual-novel-template packaged by the local CLI
(`--splash`, `native: roves`, `holdNative: true`, an icon and a logo animated in with the Web
Animations API and out before `finish`) on the CI player of `4a3dfc95867`: log order `splash
declared` -> `splash attached after_ms=718` -> `load-end` -> `splash native release` -> `splash
native hidden reason=frame` -> `startup released` -> `splash finished reason=done
elapsed_ms=5875`, with window captures of the three phases (Roves screen, custom overlay, game).

CI gate (mods job of `cef-windows-player.yml`, `splash-fixture/test-splash.ps1`): roves-cli at
the submodule pointer bundles the fixture's two modules with `--splash` against the shell-only
zip of the tested package, roves-api at its pointer as the runtime. `splash-held.js` (native
`roves`, `holdNative`, released by the module) and `splash-background.js` (native colour with
the bar) each run once: the log must show the declared mode, `splash attached`, `splash native
hidden`, the module's overlay (shadow root, imported SVG decoded at 240x120), a click
dispatched during the overlay not reaching the game and one after `finish` reaching it, and
`splash finished reason=done`, in contract order.

Seen 2026-12-19: a splash icon vectorized into ~150,000 SVG paths kept the page busy
rasterizing, so the native screen left 3 s after `release` (`hidden ... generation=95`), when
the entrance animation was already over. roves-api 0.13.1 makes `release()` resolve after the
swap frame; the wiki and the `roves-splash` skill tell developers to pre-draw heavy images.

Libraries (evaluated 2026-12-18): **esbuild** adopted in roves-cli (MIT, maintained; bundles
TS and imports, copies assets with hashed names, no code of ours for "images in the
package"); SDL3's PNG loader reused for the native image (already used for the window icon,
no new crate); Chromium's `inert` and the capture phase for input, `PerformanceObserver`
(`resource` entries) for progress: platform APIs, nothing hand-written. A Rust splash file
was rejected: it would mean rebuilding the player per game.

Chromium reference (`f2700724f59f`): the Android web-app splash,
`chrome/android/java/src/org/chromium/chrome/browser/browserservices/ui/splashscreen/SplashController.java`
and `.../splashscreen/webapps/WebappSplashController.java`. It draws the manifest
`background_color` (made opaque) with the splash icon and name, hides on
`didFirstVisuallyNonEmptyPaint` or `onPageLoadFinished` (also on load failure or crash), waits
for the compositor's next frame before hiding (no white flash) and fades out in 300 ms
(`HIDE_ANIMATION_DURATION_MS`). Roves maps the colour/icon model onto the `background` and
`image` modes and keeps the "hide on a fresh composited frame" rule (`Releasing` -> `Hidden`
on an imported frame). Differences: the hand-off goes to an HTML overlay the developer owns
rather than straight to the page, so the release is driven by `splash_attached`, and the fade
belongs to the overlay (`finish({fadeMs})`), not the native layer.

## Startup preparation (`prepare()`, changed 2026-12-10)

`host_api::Prepare`: a game that calls `prepare()` from `@drincs/roves-api/startup` gets
`"prepare": true` in `game/roves-game.json` (roves-cli finds the call in the build). At every
launch `core/prepare_needed` answers `true` for such a game; the startup screen then stays
over the released game, and input waits, until the page calls `core/prepared` or
`PREPARE_HOLD_CAP` (10 s) passed since the release. The game uses it for its own startup work
(downloading assets, loading data). Until 2026-12-10 it ran only on a cold GPU cache, with a
`roves-prepared` marker in the cache directory; both were removed. The macOS and Linux players
answer `false` for now.

Log lines: `startup prepare declared=<bool>` and, after a preparation,
`startup prepare ended reason=<done|timeout> held_ms=<n>`.

## Pipeline

1. CEF's `bootstrap.exe` (shipped as `roves_cef_windows_player.exe`) initializes the
   Windows sandbox broker and calls `RunWinMain` in `roves_cef_windows_player.dll`.
   welding's `CefWindowsSandboxContext::from_raw` borrows the instance and sandbox info,
   `execute_process` returns for subprocesses and `initialize` starts CEF with
   `CefSandboxMode::Sandboxed`. Without sandbox information the browser process exits 3;
   there is no unsandboxed path.
2. An SDL3 window and a wgpu 29 DX12 instance/surface with a single adapter/device/queue.
   The same `wgpu::Device` and `Queue` go to welding's `HostWgpuContext` (backend must be
   `Dx12`). One device: no second device, no wgpu-core id adoption, no wgpu patch.
3. `WindowsCefProducer` (welding) creates a windowless browser with
   `shared_texture_enabled` (accelerated OSR), external begin frames, transparent
   background, on the fixture `src/fixture.html` loaded as a `data:` URL (no server).
4. Per paint, CEF calls `OnAcceleratedPaint` with a callback-scoped D3D11 shared NT handle.
   welding duplicates it, takes the keyed mutex and `CopyResource`s it on the GPU into a
   welding-owned shared texture, waits for that copy on a D3D11 fence event, creates an
   NT handle, and grafting (`import_dx12_shared_texture`, d903cfa) opens it on the host's
   D3D12 device and wraps it as a `wgpu::Texture` (`TEXTURE_BINDING | COPY_SRC`). welding
   then submits a 1-texel copy into an unmapped buffer (its documented cache-visibility
   step for the D3D11 -> D3D12 handoff); the later blit runs after it on the same queue, so
   the CPU does not wait. The player waits for the swap chain first and imports afterwards,
   so it shows the newest page frame.
5. Game mode without a startup screen: one premultiplied-alpha blit draws the imported
   texture straight onto the surface. Otherwise one premultiplied-alpha blit composes the imported texture over a cleared background
   (red in the fixture checks) into an `Rgba8Unorm` target of the surface size.
6. In that second case a nearest-sampling blit draws the composed texture onto a non-sRGB surface
   (`Bgra8Unorm`/`Rgba8Unorm`, `Opaque`), viewport = source size. Present.

No step maps a buffer or copies pixels to the CPU to present. The only CPU readbacks are
the verification samples of the two checks below, issued after the frame was presented and
logged as `verification-readback ... (not on the presentation path)`.

## Checks (automatic mode)

After `load-end` and 20 imported frames whose size equals the surface:

| Point (fraction of the viewport) | Page content | Composed RGBA | CEF texel, premultiplied RGBA |
| --- | --- | --- | --- |
| (0.25, 0.25) | opaque `rgb(0,255,0)` | `[0,255,0,255]` | `[0,255,0,255]` |
| (0.75, 0.25) | `rgba(0,0,255,0.5)` | `[128,0,128,255]` (50% blue over red) | `[0,0,128,128]` |
| (0.25, 0.75) | nothing (transparent) | `[255,0,0,255]` (background) | `[0,0,0,0]` |
| (0.75, 0.75) | nothing (transparent) | `[255,0,0,255]` (background) | `[0,0,0,0]` |

Tolerance 3/255 per channel. The CEF texel row proves premultiplied alpha and real
transparency in the imported texture itself; the composed row proves the blend over the
background. Then the window is resized from 1280x720 to 960x540 (surface reconfigured, `producer.resize`), the probe waits for 20
frames at the new size (the imported frame must match the surface; it is never stretched)
and repeats the 4x2 samples. Then `producer.close()`, wait for CEF's close, drain the
queue, drop producer and renderer, then `CefRuntime` (`cef::shutdown`).

Exit codes: 0 both checks passed; 1 a pixel/resize/close failure or usage error; 2 timeout
(no load, no frames at the expected size, or close not completed) or fewer checks than
expected; 3 no sandbox; 4 `cef initialize` failed; 5 window/wgpu/producer startup
failed. `FAIL ...` lines name each failure.

Options: `--roves-log=<file>`, `--roves-cache-dir=<dir>` (default a per-run directory under `%TEMP%`),
`--roves-timeout-ms=<ms>` (default 120000), `--roves-keep-open` (one check, then the
window stays until the OS closes it), `--roves-timings` (below; off by default, CI does not
pass it), `--roves-sustained` with `--roves-warmup-ms=<ms>` (default 10000) and
`--roves-sample-ms=<ms>` (default 30000) (below; off by default, CI does not pass it,
exclusive with `--roves-keep-open`), `--roves-game-dir=<dir>` with `--roves-port=<n>` and
`--roves-auto-close-ms=<ms>` and one of the test-only `--roves-test-minimize-ms=<ms>`,
`--roves-test-click-ms=<ms>`, `--roves-test-key-ms=<ms>` (optionally with
`--roves-test-key=ArrowRight|CapsLock`) or `--roves-test-wheel-ms=<ms>` (opt-in
real-game mode, above; no fixture checks), and `--roves-no-error-dialog` and
`--roves-isolated-profile` (packaged launch only, "Packaged player" above). Without
`--roves-game-dir`, a `game\index.html` next to the executable selects the packaged launch
instead of the fixture; there `--roves-cache-dir` names the persistent profile root, not
CEF's root cache. Exit codes: 0 pass, 1 usage/setup error or failed check, 2 timeout,
incomplete run or failed startup, 3 sandbox, 4 CEF initialisation, 5 window/surface startup, 6 packaged-launch
contention (profile in use or stored origin port taken). CEF switches such as
`--log-file` pass through.

## Optional timings (`--roves-timings`)

**Smoke only.** Each smoke phase ends after about 20 imported frames at its size (well under
a second on a real GPU), so these summaries hold a few dozen samples that include the
first frames after load or resize. They show where the time goes, not steady-state pacing:
use `--roves-sustained` (next section) for that. With the option, each phase (`initial`, `resized`; `*-timeout` if it timed out) ends with a
header line and one line per stage, emitted **before** that phase's verification readback:

```text
roves-cef-win timings phase=initial clock=wall-monotonic unit=us window_ms=... presented=... imported=... superseded_producer_frames=... empty_acquire_polls=... dropped_samples=... excluded=loading,verification-readback,closing percentile=nearest-rank
roves-cef-win timings phase=initial stage=import count=... min=... p50=... p95=... p99=... max=... mean=...
```

Clock and meaning: every sample is **wall-clock time on the SDL3 thread** around one host
call, read with `std::time::Instant` (monotonic), in microseconds. It includes blocking
waits inside the call; it is not process CPU time and not GPU execution time (no GPU
timestamp queries).

| Stage | Covers |
| --- | --- |
| `events` | draining CEF navigation/title events (`poll_web_event` until empty) |
| `import` | `acquire_frame` calls that returned a frame: mailbox take, grafting's D3D12 open/wrap, welding's 1-texel copy. Calls that found nothing are only counted (`empty_acquire_polls`) |
| `compose` | encoding the composition blit (startup screen and fixture only; a running game has none) |
| `compose-submit` | `queue.submit` of the composition blit |
| `acquire` | `surface.get_current_texture` (blocks on the frame-latency limit, 2 or `--roves-frame-latency=<1..3>`, / vsync with `AutoVsync`; first step after the events); failed acquisitions are sampled too |
| `present-encode` | encoding the blit onto the surface |
| `submit` | `queue.submit` of the surface blit |
| `present` | `pre_present_notify` + `present` |
| `frame` | whole redraw from its start to just after `present` |
| `present-interval` | between consecutive successful presents |
| `import-interval` | between consecutive imported producer frames |

`superseded_producer_frames` sums the gaps in welding's paint generation counter between
imports: paints replaced in its single-slot mailbox before the host took them (a failed
welding copy also leaves a gap, and welding logs it).

Exclusions: no sample before `load-end` (the frame that receives it included), after the
check of the last phase, or while closing. The summary is emitted and cleared before the
verification readback, and the next interval starts fresh, so readback time never enters a
sample. Surface reconfiguration (`Resized`) also breaks the intervals. The `resized` phase
deliberately includes frames that arrive at the old size until CEF catches up, since that is
what a resize costs. Samples are kept exactly, up to 65536 per stage and phase (more are
counted in `dropped_samples`), and summarised with nearest-rank percentiles; std only, no
new dependency. The aggregation is unit-tested stand-alone:
`rustc --edition 2024 --test src/timings.rs` (and the stall ring of the sustained mode:
`rustc --edition 2024 --test src/stall.rs`).

Not covered: welding's D3D11 copy and event-query wait run inside CEF's `OnAcceleratedPaint`
on CEF's UI thread (welding sets `multi_threaded_message_loop` on Windows), not on the SDL3
thread, so they are not in `import`; Chromium's own raster/capture cost is not visible.
Numbers are to be recorded only from real runs; none are claimed here.

## Startup timeline (always on)

Every run (fixture and game mode) logs one line per startup milestone, each at most once:

```text
roves-cef-win startup milestone=<name> elapsed_ms=<n>
```

`elapsed_ms` is wall-clock time (`std::time::Instant`, monotonic, whole milliseconds) since
**entry to the main probe run**: the instant in `app::run` right after CEF's subprocess
dispatch (`execute_process`) returned to the browser process. It therefore **excludes** OS
process creation, bootstrap.exe/DLL loading and the startup of CEF's child processes before
that point (child processes return earlier and never log milestones). It is **not**
`Probe.started`: that older instant is set later, after CEF and SDL initialization and just
before window/surface/producer creation, and remains the origin of `--roves-timeout-ms` (fixture
phases and game load) and of the `closing ... elapsed_ms=` value. Neither origin nor any
timeout changed.

| Milestone | Reached when |
| --- | --- |
| `options-log-ready` | options parsed, evidence log open, version lines written |
| `loopback-ready` | game mode only: loopback server bound and serving |
| `cef-initialized` | `CefRuntime` initialized (`cef initialized` line) |
| `sdl-ready` | SDL3 video subsystem and event pump created |
| `window-surface-producer-ready` | SDL window, DX12 adapter/device, surface and `WindowsCefProducer` (initial navigation requested) created |
| `load-start` | first `NavigationEvent::LoadStart` drained by the host loop |
| `load-end` | first **accepted** load-end (game: status OK on the loopback origin; fixture: any load-end) as processed by the host loop |
| `first-import` | first accelerated producer frame imported by `acquire_frame` |
| `first-present` | first surface presentation by the host, of any frame: it may be the host's background/blank frame and does **not** prove that a CEF frame or game content was imported or visually rendered |

Navigation milestones are stamped when the host loop drains the event, so they can trail
CEF's own callback by up to one loop turn. On WARP (CI) no accelerated frame arrives:
`first-import` is absent, but `first-present` is still logged, because the host presents its
background/blank frame without any import. Evidence: run 45073519738 (commit `ed4f4c374fc`)
logs `startup milestone=first-present` at roughly 299–475 ms on WARP, never logs
`first-import`, and its closing lines report `imported=0` (for example after 362, 366 and
5742 presents). Only `first-import` marks the first CEF frame reaching the host; neither
milestone proves visual correctness. A failure before a milestone (for example window or
producer creation) leaves it and every later one absent.

First recorded timeline, same run 45073519738 (commit `ed4f4c374fc`). That run has three
WARP game-mode runs; two are summarized here: the ordinary loading fixture and the
minimized-window fixture. The click-gate run is excluded (it was failing on the unrelated
pre-load input rejection described above), as is the blank initial fixture. Common to both:
`loopback-ready` 1 ms, `cef-initialized` 113–120 ms, `sdl-ready` 147–176 ms,
`first-present` 299–360 ms, `imported=0`. Per-run navigation pairs:

- ordinary loading fixture: `window-surface-producer-ready` 355 ms, `load-start` 1073 ms,
  `load-end` 1130 ms (producer-ready to `load-start` 718 ms; `load-start` to `load-end` 57 ms);
- minimized-window fixture: `window-surface-producer-ready` 295 ms, `load-start` 990 ms,
  `load-end` 1060 ms (producer-ready to `load-start` 695 ms; `load-start` to `load-end` 70 ms).

The largest observed gap is producer-ready (initial navigation requested) to `load-start`,
695–718 ms; `load-start` to `load-end` took 57–70 ms. These are two single CI fixtures on
WARP, not averages, not a game startup benchmark and not a user-hardware result.
The trace locates that delay; it does not identify its cause.

The timeline only locates **where** startup wall-clock time goes. It is not CPU time, not GPU
time, not a launch-click-to-ready figure and not an optimization result; one run proves
nothing about averages. The once-only rule is unit-tested in `src/game_rules.rs`
(`rustc --edition 2024 --test src/game_rules.rs`).

## Optional sustained sample (`--roves-sustained`)

Same stages, clock and summary format as above, over a steady-state window instead of the
smoke phases. The correctness smoke and its defaults are unchanged without the option.

1. The `initial` phase runs as usual (load, 20 imported frames at 1280x720, pixel check;
   timed only if `--roves-timings` is also given). The sustained part starts **only if that
   check passed** and the surface is exactly 1280x720; otherwise `FAIL sustained not
   started: ...`.
2. Warmup (`--roves-warmup-ms`, default 10 s): frames are presented but not recorded. The
   window is created non-resizable and there is no resize phase.
3. Sample (`--roves-sample-ms`, default 30 s): every redraw is recorded; no readback runs.
   At the end the log has `timings phase=sustained ...` (header with `window_ms`, presented,
   imported, superseded and dropped counts, then one line per stage with its `count`) and
   `sustained result=healthy phase=Sampling span_ms=<actual sample span> target_sample_ms=...
   warmup_ms=... presented=... imported=... superseded_producer_frames=... dropped_samples=...`.
4. The probe then closes the browser and shuts CEF down as in the smoke run; exit 0 only
   with one passed check and a healthy sample.

A sample is **rejected** (`sustained result=unhealthy`, `FAIL sustained sample rejected:
<reason>`, summary labelled `phase=sustained-unhealthy` when sampling had started, exit 2) if, during warmup or sample, no producer frame is imported for more than 500 ms (the
fixture repaints every 16 ms; checked after every redraw), the window size changes (the
resize is not sampled: recording stops before it is reported), the sample has no imported
or presented frame, any stage overflowed the 65536-sample cap, or the OS closes the window
first (`FAIL no healthy sustained sample completed`). `--roves-timeout-ms` bounds only the
load and initial phase; warmup and sample are bounded by their own durations and the stall
check. A rejection after warmup started also prints the `stall-trace` lines (and, for a
stall, one `stall-mailbox` line) described in "Attributing the warmup stalls"; a healthy
sample prints neither. The summary header still lists `excluded=loading,verification-readback,closing`;
in sustained mode warmup and resize are excluded too, as described here.

## Build and run

Heavy builds run in CI (`.github/workflows/cef-windows-player.yml`). Locally only:

```pwsh
cd support/cef-windows-player
cargo +1.99.1 check --locked --features dox --all-targets   # no CEF download
```

A real GPU run uses the `cef-windows-player-windows-x64` artifact of this branch:
`roves_cef_windows_player.exe --roves-log=probe.log` (SDL3 window, wgpu composition);
`--roves-timings` adds smoke-phase stage summaries and `--roves-sustained` a steady-state
sample. Building it
locally needs MSVC, CMake and
`cargo run --locked --release --bin bundle -- <dir> --release` (downloads CEF 154).

## Releases (`release.yml`, tags `v*.*.*`)

Pushing a tag `v*.*.*` runs this workflow, `cef-macos-gate.yml` and `cef-linux-gate.yml` as
reusable workflows on the tag, with all their checks (their push triggers are limited to
branches, so the tag does not run them a second time); this one gets `release: true`, which
always produces and smokes the MCP-enabled package; `licenses/README.txt` names the release tag.
A publish job (only when all three succeed) turns their artifacts into the release assets
`roves_shell_windows.zip`, `roves_shell_windows_steam.zip`, `roves_shell_windows_mcp.zip`
(package contents at the zip root), `roves_shell_macos.zip`, `roves_shell_macos_steam.zip`,
`roves_shell_macos_mcp.zip` (the gate's `ditto` zip of the `.app`), `roves_shell_linux.zip`,
`roves_shell_linux_steam.zip`, `roves_shell_linux_mcp.zip` (Info-ZIP with unix modes and
symlinks; `chrome-sandbox` ships 0755, see the Linux gate README "Running elsewhere") and
`SHA256SUMS.txt`. The three `_mcp` packages are the MCP-enabled packages
("Local MCP bridge"): `mcp/enabled`, `mcp/server.mjs` and its installed SDK must be present
in them (macOS: under `Contents/Resources`) and `mcp` absent from every other zip. Before
publishing it checks each zip's layout and the Windows packages against their own
`SHA256SUMS.txt`; afterwards it requires all ten assets on the release. Each zip carries the visual-novel-template sample game and is the base
Roves Packmaster and roves-action repack with a developer's game. Re-cut a failed release by
deleting and pushing the tag again (the job replaces a release of the same name).

## CI (`cef-windows-player.yml`, push on this directory or manual)

Rust 1.99.1, separate cache key and `CEF_PATH` (CEF 154 never mixes with the stage-1 CEF
156 download). Steps: dependency-graph gate (`cargo tree`: welding, grafting and the
probe on wgpu 29.0.4; wgpu 30.0.2 only under `cef`), release bundle, run on WARP. Gated: sandbox information, DX12 adapter, surface and
producer lines, close/shutdown/exit lines, at least one `--type=renderer` child, no child
command line with `--no-sandbox` (sampled with `Win32_Process` while running), no process
left. If frames were imported, exit 0 and 16 `PASS pixel` lines are required; if WARP
delivers no accelerated frame, a notice says so and exit 2 is required (the GPU path is
then verified only on real hardware). The
workflow also triggers on the repository root `icon.png` (embedded by the startup screen),
and its last steps build, check, run and upload the directly playable package ("Packaged
player" above). On this branch only, the Servo + V8 Debug CI entrypoints were removed
(2026-11-23): `test.yml` no longer has `ensure-test-release`, `build-and-publish` and
`steam-emulator-smoke-test` (it keeps the two SDL3 checks), and `v8.yml` (roves-js/roves-v8
runtime tests and the Debug `servoshell-v8` build) is deleted, so a push here neither
rebuilds Servo nor overwrites the rolling `test` release. Other branches keep both files.

A second step reuses the same bundle (no second build) for an opt-in `--roves-game-dir`
**loading gate**: the step writes a two-file fixture (`index.html` loading the ES module
`game.js`, which logs `roves-ci-game-fixture module-ok same-origin=true`) and runs
`--roves-auto-close-ms=5000` on WARP. Gated, in log order: sandbox
information, DX12 adapter, `producer created ... background=white`, `load-end status=200` on
the logged loopback root with `ok=true`, the console marker with source `<origin>/game.js`,
`auto-close window`, close, `browser closed`, `cef shutdown complete`, `game loopback
stopped`, `exit code=0`; plus process exit 0, no `FAIL`/`close requested by the OS`/`popup
refused` line, a sandboxed renderer child and no leftover process. Imported frames are only
reported (WARP delivers none), so this step proves serving, navigation, script execution
and lifecycle, **not** accelerated frames, presentation, input or gameplay; there is no
window automation in CI. This step also fails on any `test minimize`, `test click` or
`test key` line:
without their flags the test hooks must stay off.

A third step reuses the same bundle for the **minimized-window suspension gate**: a fixture
whose `game.js` logs `roves-ci-lifecycle-fixture visibility=<state>` at start and on every
`visibilitychange`, run with `--roves-test-minimize-ms=1000
--roves-auto-close-ms=8000` on WARP. Gated, each line after the previous one: `producer
created accelerated=true background=white`, `load-end status=200` on the loopback root,
`auto-close scheduled delay_ms=8000`, `test minimize requested ok=true hold_ms=1500`,
`frame work suspended reason=minimized phase=Game`, the fixture's `visibility=hidden`
console marker (CEF events still drained while suspended), `test restore requested ok=true`,
`frame work resumed` with `suspended_ms >= 1500` and `idle_ticks >= 20`, `test minimize
cycle complete`, the `visibility=visible` marker, `auto-close window`, close, `browser
closed`, `producer and renderer dropped`, `cef shutdown complete`, `game loopback stopped`,
`exit code=0`; plus exactly one `frame work suspended` line, process exit 0, no
`FAIL`/`close requested by the OS`/`popup refused` line and no leftover process. The
`resume first-present`/`first-import` lines are only reported. This proves, on the runner's
window manager, that an SDL minimize suspends frame work while the loop keeps servicing
CEF events and deadlines, that CEF/the page see the window hidden and visible again, that
restore resumes from the window flags after the hold, and that close and shutdown stay
clean afterwards. It does **not** prove accelerated frames, GPU presentation or the
re-present on resume (WARP delivers no accelerated frame), input, visual correctness,
user-driven minimize/hide from the taskbar or other window managers, or the absence of GPU
work on real hardware while suspended.

A fourth step reuses the same bundle for the **synthetic click gate**. It first checks that
`--roves-test-click-ms` is refused without `--roves-game-dir` and together with
`--roves-test-minimize-ms` (exit 1, no evidence log written, a `usage error` on stderr if
any was captured). Then a fresh-cache run on a fixture with a fixed 200x120 px button at the
top-left, whose click handler logs `roves-test-click-received target=<id> trusted=<bool>
button=<n> detail=<n> x=<n> y=<n>`, with `--roves-test-click-ms=1000
--roves-auto-close-ms=5000` on WARP. Gated, each line after the previous one: `producer
created accelerated=true background=white`, the fixture's `module-ok` marker (listener
installed), `test click requested x=100 y=60 ... pushed=true`, `test click forwarded
event=down ok=true`, `test click forwarded event=up ok=true`, the click marker from
`<origin>/game.js` with `target=click-target trusted=true button=0 detail=1`, `test click
marker received`, `test click complete`, `auto-close window`, close, `game input
forwarded=`, `browser closed`, `producer and renderer dropped`, `cef shutdown complete`,
`game loopback stopped`, `exit code=0`; plus the accepted `load-end` before the request,
exactly one request, one forwarded down, one forwarded up and one click marker, process exit
0, no `FAIL`/`input rejected`/`close requested by the OS`/`popup refused`/`test minimize`/
`test key` line and no leftover process. Imported frames and presents are only reported. This proves
that an SDL-queued left click reaches welding and arrives in the page as one trusted DOM
click on the expected element; it does **not** prove physical mouse input, the Win32 ->
SDL translation, hover/motion, keyboard, wheel or focus delivery, gameplay, accelerated
frames or any visual result. If Blink were to drop input before a first paint on WARP, this
gate would fail at the marker rather than pass falsely.

A fifth step reuses the same bundle for the **synthetic key gate**. It first checks that
`--roves-test-key-ms` is refused without `--roves-game-dir`, together with
`--roves-test-click-ms`, together with `--roves-test-minimize-ms`, above 600000 ms and when
not a whole number (`1s`) (exit 1, no evidence log written, a `usage error` on stderr if any
was captured). Then a fresh-cache run on a fixture whose capture listeners on `window` log
`roves-test-key-received type=<type> key=<key> code=<code> keyCode=<n> repeat=<bool>
trusted=<bool> target=<node>` for `keydown`, `keypress` and `keyup`, with
`--roves-test-key-ms=1000 --roves-auto-close-ms=5000` on WARP. Gated,
each line after the previous one: `producer created accelerated=true background=white`, the
fixture's `module-ok` marker (listeners installed), `test key requested key=Right ...
pushed=true`, `test key forwarded event=down ok=true`, `test key forwarded event=up ok=true`,
the `type=keydown` marker from `<origin>/game.js` with `key=ArrowRight code=ArrowRight
keyCode=39 repeat=false trusted=true`, `test key marker received kind=Down`, the `type=keyup`
marker with the same fields, `test key marker received kind=Up`, `test key complete`,
`auto-close window`, close, `game input forwarded=`, `browser closed`, `producer and renderer
dropped`, `cef shutdown complete`, `game loopback stopped`, `exit code=0`; plus the accepted
`load-end` before the request, exactly one request, one forwarded down, one forwarded up, one
keydown and one keyup marker (two markers in total, so no `keypress`), process exit 0, no
`FAIL`/`input rejected`/`close requested by the OS`/`popup refused`/`test minimize`/
`test click` line and no leftover process. The click step likewise fails on any `test key`
line. Imported frames and presents are only reported; the `target` is logged, not gated.
This proves that one SDL-queued ArrowRight press reaches welding and arrives in the page as
one trusted `keydown` followed by one trusted `keyup` with the expected `key`, `code` and
`keyCode`. It does **not** prove a physical keyboard, the Win32 -> SDL translation, text
input/`Char` events, IME, modifiers, auto-repeat, other keyboard layouts, browser focus (the
probe never sets it on WARP; see the flag's limits above), gameplay, accelerated frames or any
visual result.

A sixth step, separate so the ArrowRight step stays as it is, repeats the key gate for the **synthetic CapsLock
regression** (the non-character VK_CAPITAL mapping). It first checks that `--roves-test-key`
is refused without `--roves-test-key-ms`, with `KeyA` and with `capslock` (exit 1, no
evidence log, `usage error` on stderr if captured). Then a fresh-cache run on the same
fixture with `--roves-test-key-ms=1000 --roves-test-key=CapsLock` gates, in order and with
the same counts, exit code and forbidden lines as the ArrowRight step: `test key requested
key=CapsLock ... pushed=true`, both `forwarded ... ok=true` lines, the `type=keydown` and
`type=keyup` markers with `key=CapsLock code=CapsLock keyCode=20 repeat=false trusted=true`,
their receipts, `test key complete` and the clean close/shutdown lines; additionally no
`key=Right`/`key=ArrowRight` line. Same limits as the ArrowRight gate; it also proves no
CapsLock lock-state toggle or `getModifierState('CapsLock')` result.

A seventh step reuses the same bundle for the **synthetic wheel gate** (not yet run in CI at
the time of writing). It first checks that `--roves-test-wheel-ms` is refused without
`--roves-game-dir`, together with the click, key or minimize hook, above 600000 ms and when
not a whole number (`1s`) (exit 1, no evidence log, `usage error` on stderr if captured).
Then a fresh-cache run on a fixture whose non-passive capture `wheel` listener on `window`
calls `preventDefault()` (so no scrolling perturbs the fixture) and logs
`roves-test-wheel-received type=<type> deltaX=<n> deltaY=<n> deltaZ=<n> deltaMode=<n>
wheelDeltaY=<n> trusted=<bool> cancelable=<bool> defaultPrevented=<bool> scrollY=<n>
target=<node>`, with `--roves-test-wheel-ms=1000
--roves-auto-close-ms=5000` on WARP. Gated, each line after the previous one: `producer
created accelerated=true background=white`, the fixture's `module-ok` marker, `test wheel
requested x=0 y=1 direction=normal ... pushed=true`, `test wheel forwarded delta_x=0
delta_y=120 ok=true`, the marker from `<origin>/game.js` with `type=wheel deltaX=0`, a
negative `deltaY`, `deltaZ=0`, `deltaMode` 0-2 and `trusted=true`, `test wheel marker
received delta_y=<negative> delta_mode=<0-2>`, `test wheel complete`, `auto-close window`,
close, `game input forwarded=`, `browser closed`, `producer and renderer dropped`, `cef
shutdown complete`, `game loopback stopped`, `exit code=0`; plus the accepted `load-end`
before the request, exactly one request, one forwarded line, one DOM wheel marker and one
receipt, process exit 0, no `FAIL`/`input rejected`/`close requested by the OS`/`popup
refused`/`test minimize`/`test click`/`test key` line and no leftover process. The other
synthetic steps now also fail on any `test wheel` line. The `deltaY` magnitude, `deltaMode`,
`wheelDeltaY`, `cancelable`, `defaultPrevented`, `scrollY` and `target` are logged as
notices, not gated. This proves that one SDL-queued wheel notch reaches welding with the
current conversion's CEF delta and arrives in the page as exactly one trusted DOM `wheel`
event scrolling up. It does **not** prove a physical wheel, the Win32 -> SDL translation,
input latency, actual scrolling, visible rendering, accelerated frames, the horizontal axis,
precision/touchpad deltas or parity of the delta magnitude with Chrome.

**Local real-GPU correctness checks (2026-11-23), separate from the CI/WARP gates above.**
The `cef-windows-player-windows-x64` artifact (ID 14852559736) of
[run 45245179096](https://github.com/DRincs-Productions/roves/actions/runs/45245179096), built
from commit `d9443fc5e0a5828cb6d1f341061412f740f77f4b`, was downloaded and run locally twice
on Windows with an NVIDIA GeForce GTX 1050 (DX12, driver 32.0.15.8163), CEF 154.0.34, wgpu
29.0.4, 1280x720: once per keyboard regression key, with the same artifact and fixture.

*Configured preference vs delivered frames (applies to both runs).* The local logs and the
WARP log of the same CI run all contain `producer created accelerated=true`, but that line is
printed after building `WindowsCefConfig` with `prefer_accelerated: true`: it reports the
requested preference, and `prefer_accelerated` itself is not evidence that CEF delivered an
accelerated frame. The local evidence of an actual accelerated import, in each run, is the
adapter line `type=DiscreteGpu` for the GTX 1050 together with
`import frame=1 ... path=dx12-shared-handle`, i.e. a shared-handle frame imported on the
discrete adapter. The CI WARP run used adapter `Microsoft Basic Render Driver` with
`type=Cpu` and has no `import frame=` lines, so it delivered no imported accelerated frame;
the CI gates are WARP evidence only, and the accelerated-import evidence below is local only.

- **CapsLock** (`--roves-test-key-ms=1000 --roves-test-key=CapsLock`): adapter GTX 1050
  `type=DiscreteGpu`, `import frame=1 ... path=dx12-shared-handle`; the forwarded key down/up
  had raw=0, usage=0x39, windows_key_code=0x14, native_key_code=0x003A. Both trusted DOM
  markers (`keydown` and `keyup`) had
  `key=CapsLock code=CapsLock keyCode=20 repeat=false trusted=true`. Exit code 0, clean
  browser/renderer/CEF shutdown, no leftover probe process; 742 frames were presented in
  14364 ms, a count that includes startup and teardown.
- **ArrowRight** (`--roves-test-key-ms=1000`, default key selector): adapter GTX 1050
  `type=DiscreteGpu`, `import frame=1 ... path=dx12-shared-handle`; the forwarded key down/up
  had raw=0, usage=0x4F, windows_key_code=0x27, native_key_code=0xE04D. Both trusted DOM
  markers (`keydown` and `keyup`) had
  `key=ArrowRight code=ArrowRight keyCode=39 repeat=false trusted=true`. Exit code 0, clean
  browser/renderer/CEF shutdown, no leftover probe process.

These are functional smoke tests on one machine, **not a performance result** (no
frame-interval, latency or CPU/GPU measurement, no Chrome comparison; the CapsLock frame count
is not a frame-pacing figure), and **not proof** of physical keyboard input, the Win32 -> SDL
translation, or CapsLock modifier/lock-state behavior; the limits of the gates above still
apply.

### MCP steps (fixture gate on every run; MCP candidate opt-in, default off)

Always (every run, pushes included): the plain package's direct launch must log no `mcp`
line and the package must have no `mcp\` folder (bridge off by default); steps (1) and (2)
below run in their own temporary folder and never change the uploaded plain package. Only
with the MCP candidate opt-in: step (3) and the upload of the MCP-enabled package.

**MCP candidate opt-in.** One job-level value, `ROVES_CEF_MCP_CANDIDATE`, gates both step (3)
and the upload; the assembly step logs a notice saying whether it is active. It is `true`
when either:

- the workflow is dispatched manually with `enable-mcp=true` (Actions -> "CEF -> wgpu-weld ->
  wgpu + SDL3 probe" -> Run workflow on `codex/cef-sdl3-wgpu-probe`; the input defaults to
  false), or
- a push to `codex/cef-sdl3-wgpu-probe` has `[cef-mcp-candidate]` in the message of its
  **head** commit (only the last commit of the push is read). The push must touch one of the
  workflow's `paths`, otherwise the workflow does not run; with no code change, an empty
  commit does not trigger it, so touch the workflow or the probe deliberately or use the
  manual input. The marker is ignored on every other branch, on tags and on manual runs.

Without either, no MCP-enabled artifact is produced and the plain package remains the only
playable upload. The plain package never changes with the opt-in. (1) `rustc
--test src/mcp_rules.rs`; the MCP-enabled package = the plain package (same `play.dll`) plus
`mcp\` (server, `npm ci --omit=dev` dependencies, README, marker `enabled`) and
`SHA256SUMS.txt` regenerated; `smoke.mjs list-only` on the packaged server. (2) Fixture smoke
(`mcp/fixture`, CSP `script-src 'self'`, launched from the MCP package with
`--roves-game-dir --roves-mcp`, WARP): session record published at launch with the expected
shape, two unauthenticated connections answered with nothing, discovery by PID, state,
`40 + 2` = 42, `undefined` = null, an exception refused, `Promise.resolve(42)` and an async
call refused as Promises while `({})` = `{}` and a nested object come back by value, a
`Symbol` refused as not JSON-serializable, `eval` inside an
evaluation still an `EvalError` (page CSP kept), no bridge global in the page, a trusted DOM
click at (100, 60), ArrowRight keydown/keyup (`key`/`code` ArrowRight, trusted), typed text
`roves` seen by a `keypress` listener, out-of-window click, unlisted key and control
characters refused, exit 0 after auto-close, record removed, token absent from the log, no
`FAIL`, a later call reporting the game not running. (3) Packaged smoke: `play.exe` started
directly (marker on, `--roves-isolated-profile --roves-no-error-dialog`), discovered
without a PID; state and evaluation on the package origin; `click` forwarded if the startup
screen was released, otherwise refused as not ready (WARP, exit 2); record removed. Artifacts:
`cef-windows-player-mcp-evidence` (every run) and, with the MCP candidate opt-in only,
`visual-novel-template-roves-cef-mcp-windows-x64`. Steps (1) and (2) passed on `9d9f43f5d97`
(run `45468335122`); step (3) and the MCP-enabled upload have not run yet.

## Versions evaluated (2026-11-22)

| Component | Pin | Notes |
| --- | --- | --- |
| wgpu-weld / `welding` | `e991684` (main, 2026-11-20, crate 0.15.0), vendored since 2026-11-25 in `support/vendor/wgpu-weld` as a path dependency with the Roves CPU-paint fallback ("Software paint", `ROVES_PATCHES.md`) | `default-features = false`, `wgpu-29` + `cef-runtime` + `cpu-paint-fallback`. `welding/src` is unchanged since the 0.15.0 release-notes commit `5e7ce9f`; later commits change only the manifest (grafting from git main, wgpu 30.0.2) and repository tooling. Not compared byte-for-byte with the crates.io 0.15.0 package. MSRV 1.97.1; its CI toolchain 1.99.1. MPL-2.0 |
| `grafting` / `grafting-frame` | git d903cfa (0.6.1 / 0.1.1) | Pinned with `cargo update --precise` to the revision wgpu-weld's own `Cargo.lock` reviewed at e991684 (grafting main is at df803e0, 0.6.3). MPL-2.0 |
| `cef` / `cef-dll-sys` | `=154.5.0+154.0.34` (Chromium 154.0.8037.98) | sha256 `495579dc...930b` / `a52b7101...5f69`, equal to wgpu-weld's lock |
| `wgpu` | `=29.0.4` (wgpu-core/hal/types 29.0.4, naga 29.0.4) | welding's `wgpu-29` row |
| `sdl3` | `0.20` (SDL3 built from source, static) | window, events, input |

Compatibility findings:

- **CEF 154 vs the baseline's CEF 156: not unifiable today.** welding e991684 requires
  `cef ^154.5.0`, and every `cef-dll-sys` declares `links = "cef_dll_wrapper"`, so 154 and
  156 cannot coexist in one Cargo graph; moving welding to 156 would need welding's CEF
  handler code updated (its 151 -> 154 migration recorded a handler-signature diff). Hence
  a separate workspace, a separate CEF download and the baseline untouched. Unification
  trigger: a welding release on the CEF the baseline uses (or the baseline moving to
  welding's).
- **wgpu-29 row: one wgpu 29.0.4.** welding/grafting declare `wgpu ^29.0.1`; one wgpu
  29.0.4 serves them (`cargo tree -d`). The `wgpu-29` row has DX12 and Metal receipts from earlier releases; wgpu-weld's CEF 154
  Windows qualification (`docs/receipts/cef154_windows_20261007`, 4096 pixel samples,
  sandboxed DX12) was taken on the `wgpu-30` row, so the 29 row on CEF 154 is unverified
  until this probe runs.
- **Graph cost, not a soundness issue:** welding enables `cef`'s `accelerated_osr`
  feature, which pulls wgpu 30.0.2 (+ core/hal/naga 30) for `cef::osr_texture_import`;
  welding does not call that module (it only needs `AcceleratedPaintInfo`, which is not
  feature-gated). The wgpu 30 copy is compiled, never instantiated. Downstream cannot turn
  off a dependency's feature; the fix is upstream in welding (drop `accelerated_osr` or
  gate it per row). Not filed yet.

## Chromium reference (pinned `f2700724f59f`, Chromium 160.0.8162.0)

Consulted before writing code (main checkout's sparse `support/chromium-reference`,
`components/viz` and `cc`):

- `components/viz/service/frame_sinks/video_capture/frame_sink_video_capturer_impl.cc`
  (pixel-format note at line ~86, `GetVideoFramePoolForFormat`): with
  `kPreferSharedImageWithNativeHandle` + ARGB the capturer requests **BGRA** shared images;
  `kFramePoolCapacity = kDesignLimitMaxFrames + 1 = 11` frames in flight
  (`frame_sink_video_capturer_impl.h:185`), and the minimum capture period is clamped to
  `media::limits::kMaxFramesPerSecond`. Hence: expect `Bgra8Unorm`, and copy/release each
  CEF frame promptly (welding copies inside the callback) so the producer's pool is never
  starved.
- `components/viz/common/frame_sinks/copy_output_result.h:39`: Viz copy results are
  "N32Premul" (premultiplied); RGBA texture results are `kRGBA_8888` shared images.
  Hence `SourceAlpha::Premultiplied` and the premultiplied CEF texel expectations.
- `components/viz/service/display/direct_renderer.cc:250-270`: transparency of the root
  render pass is an explicit, costlier mode (`has_transparent_background`); a transparent
  page background is a deliberate request (CEF `background_color = 0`), not the default.

Scheduling and timing reference, consulted for `--roves-timings` (same revision):

- `components/viz/service/display/display_scheduler.cc` (`DisplayScheduler::DrawAndSwap`
  ~322, `AttemptDrawAndSwap` ~801, "Swap throttled" instant ~717): Viz draws on a
  BeginFrame deadline and throttles on pending swaps. The probe is the page's BeginFrame source: it
  redraws continuously (`ControlFlow::Poll`) and is throttled only by the swap chain
  (`desired_maximum_frame_latency = 2`, `AutoVsync`), which surfaces as time in `acquire`.
  That is why `acquire` is its own stage and `frame` is reported next to `present-interval`.
- `components/viz/service/display/display.cc` (`Display::DrawAndSwap` ~751,
  `base::ElapsedTimer aggregate_timer` ~829, `draw_timer` ~935, `DidReceiveSwapBuffersAck`
  ~1162 with `Swap`/`WaitForPresentation` instants from `gfx::SwapTimings`): Chromium times
  the CPU-side stages (aggregate, draw) with monotonic `base::TimeTicks` in microseconds and
  takes swap start/end from the GPU side separately. The probe mirrors the CPU-side split
  (`import` ~ surface aggregation of the producer frame, `compose` ~ draw, `submit` +
  `present` ~ swap issue) with `std::time::Instant` in microseconds, and does not claim the
  GPU side: there is no equivalent of `SwapTimings` or presentation feedback here.
- `cc/metrics/compositor_frame_reporter.h:127` (`VizBreakdown`: submit-to-receive,
  received-to-start-draw, start-draw-to-swap-start, swap-start-to-swap-end,
  swap-end-to-presentation): stage names follow that order. Chromium aggregates in bucketed
  UMA histograms (e.g. `Compositing.SurfaceAggregator.AggregateUs`) and per-frame Perfetto
  trace events; the probe keeps exact bounded samples and prints percentiles in its log
  instead (no trace or histogram dependency for a one-shot comparison).

Not verified here: CEF's own OSR glue (`CefVideoConsumerOSR`, which drives Viz's
`FrameSinkVideoCapturer` for `OnAcceleratedPaint`) is not in the Chromium checkout; the
claim that OSR frames come from that capturer is CEF's documented design, not something
this probe read. CEF 154 embeds Chromium 154.0.8037.98, older than the reference; the
behaviours above are long-standing.

Differences from Chromium's own model: Chromium presents through its own compositor and
DirectComposition; here the frame leaves Chromium as a captured texture and is composed by
an external renderer, so every frame pays the capture copy inside Chromium, welding's GPU
copy and one CPU wait (below). That is the cost of keeping Chromium unmodified.

## Limitations and open questions

- Verified on one real GPU (GTX 1050) only; WARP delivers no accelerated OSR frame
  (renderers get `--disable-gpu-compositing`), so CI cannot exercise the import path.
- Per frame welding creates a D3D11 texture and an NT handle, the host opens it on D3D12,
  and CEF's UI thread waits for the D3D11 copy in the paint callback (fence event).
  `--roves-timings` measures the host-thread part.
- One clock (`--roves-frame-clock=display`, default): every time the swap chain is ready the
  player asks CEF for the next page frame (`SendExternalBeginFrame`) and shows the newest one it
  has. While the page is animating it first waits up to half a refresh for the frame it asked
  for, so one that lands just late is shown now rather than dropped. Software paint always uses
  CEF's timer (log line `page frame clock=`). `--roves-frame-clock=timer` restores CEF's own
  timer at the display's refresh rate, which drifts against vsync: page frames are replaced
  before they are shown (`superseded_producer_frames`) while older ones are shown twice
  (`empty_acquire_polls`). Needs the Roves CEF from `roves-package-chrome-windows-45`: it gives
  the page an even timestamp at the display's real interval (`windowless_frame_rate`). The
  official CEF 154 stamps each external frame with its arrival time and always reports 60 Hz.
- The fixture smoke exercises no input. Real-game mode forwards mouse, wheel, keyboard,
  focus, visibility, scale factor and cursor shape. The ordinary CI game smoke covers only
  loading and lifecycle on WARP. The synthetic CI input gates passed on Windows/WARP in
  [run 45245179096](https://github.com/DRincs-Productions/roves/actions/runs/45245179096)
  (commit `d9443fc5e0a5828cb6d1f341061412f740f77f4b`): the SDL click gate (SDL event queue
  -> welding -> CEF/Blink DOM click path), the ArrowRight key gate (SDL keydown/up -> welding
  -> CEF, trusted DOM `key=ArrowRight code=ArrowRight keyCode=39`) and the CapsLock key gate
  (same path, trusted DOM `key=CapsLock code=CapsLock keyCode=20`). These are WARP tests
  only: they exercise no accelerated OSR import, no physical input, and no text, wheel,
  focus, gameplay or visual behavior. The local real-GPU key checks are a separate record
  ("Local real-GPU correctness checks" in the CI section above). A synthetic wheel gate
  (SDL wheel queue -> welding -> CEF/Blink DOM `wheel`, direction only) has been added to
  the workflow but has no CI result yet. Physical mouse input,
  physical keyboard, text input, wheel, focus, gameplay and visuals remain
  **unverified**, and input has
  these known gaps (welding e991684 API or scope): no IME (composition events, CJK input),
  no `mouseleave` (welding always sends `mouse_leave = 0`, hover can stick when the cursor
  leaves the window), no blur (welding's Windows focus call is `SetFocus(true)` only), no
  `is_system_key` for Alt combinations, Back/Forward mouse buttons dropped, non-BMP
  characters (emoji) dropped, numpad keys with NumLock off may map to their NumLock-on VK,
  horizontal wheel sign not verified, no touch/pen/drag-and-drop, `<select>` popups not
  drawn (welding's `acquire_popup` is not composed), no gamepad, no audio verification, no
  DevTools window (the optional local MCP bridge uses CDP in-process only, "Local MCP
  bridge"). Off-origin main-frame navigations are vetoed before they start and external
  links open in the system browser after a user gesture ("External links"); verified by the
  macOS/Linux player-fixture CI steps in log-only mode, not yet on Windows CI and not with a
  real system browser.
- Local real-game smoke (CI artifact of commit `1565935d74a`, run 45066625026; template SHA
  `e88e9ac29e7`; Windows, GTX 1050 / DX12, 1280x720): main route
  returned 200, CEF imported frame 1, clean exit (code 0) after 581 imports and 2452
  presents. Console: two PixiJS Assets "don't know how to parse it" warnings for the remote
  `sfx_whoosh.wav` and `bgm_cheerful.wav`, and Tone.js WebAudio autoplay blocked before a user
  gesture. Startup observation (derived from the log, not measured directly): the log
  records `auto-close scheduled delay_ms=15000` at the accepted main-frame load-end and
  later `closing ... elapsed_ms=48987`; the close was caused by auto-close, so the host
  processed load-end about 33,987 ms after `Probe.started` (48,987 - 15,000; the real
  value can be lower by at most one event-loop turn of auto-close overshoot). This is a
  probe-relative interval, **not** launch-click-to-ready: `Probe.started` is set after the
  CEF runtime and SDL are initialized and before `probe.start()` creates the window,
  surface and CEF producer, so the interval includes window/surface creation and CEF
  navigation startup, and excludes process launch and CEF/SDL initialization. It is a
  single local Windows GTX 1050 run, not an average or a benchmark, with no Chrome
  comparator, and it does not identify which stage takes the time. The derived ~33.987 s
  is only probe-relative (from `Probe.started`); that run predates the startup timeline
  ("Startup timeline" above), which future runs log with its own origin (main probe run
  entry) to break the interval down by phase (runtime/SDL init, window/surface/producer,
  load-start, load-end, first import/present). Not done: Chrome comparison, audible-output
  check, gameplay verification. Follow-up: compare the same warnings in Chrome and check
  audio after a real gesture; record the startup timeline on a real-GPU run and compare
  load time of the same template SHA in Chrome on the same machine.
- A `GPUDevice`/context loss inside CEF, or `device.destroy()` on the host, is not handled
  beyond logging uncaptured wgpu errors as `FAIL`.
- Windows x64 only; no code signing; the bundle DLL and bootstrap.exe must stay unsigned
  or be signed together (CEF bootstrap rule).
