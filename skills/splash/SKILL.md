---
name: roves-splash
description: Use when a Roves game should have its own startup / loading screen instead of (or after) the Roves one - writing a splash module with defineSplash from @drincs/roves-api/splash (native mode roves/background/image, holdNative, show(ctx) with the loading state, gameReady, native.release/show/hide, finish), declaring it as roves.splash in package.json (or roves bundle --splash, the roves-action splash input, Packmaster's Loading screen setting), and diagnosing a splash that does not appear or does not end.
---

# Custom startup screen (`@drincs/roves-api/splash`)

The Roves desktop player (v0.10.1+) opens every game on its own startup screen (logo,
wordmark, loading bar) until the game has drawn. A **splash module** replaces or extends it.
Mobile and browsers ignore it.

## Two layers

1. **Native screen** (drawn by the player before Chromium paints the page; HTML cannot be on
   screen yet). `native` in the module:
   - `{ mode: "roves" }` (default) - the usual Roves screen;
   - `{ mode: "background", background: "#rrggbb", bar?: boolean }`;
   - `{ mode: "image", image: "./path.png", background?: "#rrggbb", bar?: boolean }` - PNG
     only, at most 8 MiB, scaled to at most 1024 px on packaging.
2. **Overlay**: `show(ctx)` draws into `ctx.root`, a shadow root of a full-window element
   above the game. The game loads underneath and gets no input until the splash ends.

By default the native screen leaves as soon as the overlay is drawn; `holdNative: true`
keeps it until `ctx.native.release()`.

## Module

```ts
// splash.ts (anywhere in the game project, not necessarily in the game build)
import { defineSplash } from "@drincs/roves-api/splash";
import logo from "./splash/studio.png"; // imported assets are copied into the package

export default defineSplash({
  native: { mode: "roves" },
  holdNative: true,
  async show(ctx) {
    ctx.root.innerHTML = `<style>:host{display:grid;place-items:center;background:#000}</style>
      <img src="${logo}" alt="" style="width:40vmin">`;
    await ctx.gameLoaded;        // Roves screen covers the loading
    await ctx.native.release();  // then the studio logo
    await Promise.all([ctx.gameReady, ctx.wait(1500)]);
    await ctx.finish({ fadeMs: 300 });
  },
});
```

Rules:

- `export default defineSplash({...})`; `show` is required.
- **Top-level code must not touch the DOM or browser APIs**: roves-cli evaluates the module
  in Node (2 s limit) to read `native` and `holdNative`. Put all DOM work inside `show`.
- `native` and `holdNative` must be literal-computable values (no awaiting, no `window`).
- Style the overlay through `:host` in `ctx.root` (it is `position:fixed; inset:0`); game
  CSS does not reach it.
- Requires `@drincs/roves-api` 0.13.0+ installed in the game project (`npm install
  @drincs/roves-api`).

## `ctx`

| Member | Meaning |
| --- | --- |
| `root`, `host` | Overlay shadow root and its element. |
| `state` | `{ phase: "loading"\|"loaded"\|"preparing"\|"ready", readyState, elapsedMs, resources: { loaded, bytes }, native: "shown"\|"released" }` |
| `on("state", fn)` | Subscribe to state changes; returns an unsubscribe function. |
| `gameLoaded` | Page `load`. |
| `gameReady` | Loaded and, when the game uses `prepare()` (`@drincs/roves-api/startup`), prepared. |
| `info` | `{ game: { name, version }, system, nativeMode, locale, inRoves }` |
| `native.release()` / `native.show({ screen: "configured"\|"roves", bar })` / `native.hide()` | Drive the player-drawn screen. Each resolves once the swap frame is drawn (roves-api 0.13.1+), so start the entrance animation after `await ctx.native.release()`. |
| `wait(ms)` | Timer promise. |
| `finish({ fadeMs })` | End the splash with a fade; returning from `show` ends it without one. |
| `signal` | Aborted when the splash ends. |

## Packaging

```bash
roves bundle -c dist
```

- Declare it once in the game's `package.json` (path relative to it):
  `"roves": { "splash": "./splash/splash.ts" }`. `roves bundle` (CLI 0.10.0+), roves-action,
  Packmaster and the VS Code extension (0.3.0+) all read it. A startup screen that shows in
  the CI build but not locally means this field is missing.
- Per-package override: `roves bundle --splash <file>`, roves-action input `splash`,
  Packmaster Configure -> Advanced -> **Loading screen**. `--no-splash` ignores the field.
- The bundle goes to `game/roves-splash/` (`splash.js`, `assets/<name>-<hash>.<ext>`,
  `native.png` for image mode) and `game/roves-game.json` gets a `splash` entry. The game's
  `package.json` must be found (above the content dir or `--project-dir`).

## Errors (roves bundle)

| Message contains | Fix |
| --- | --- |
| `evaluating the module failed (top-level code must not use the DOM...` | Move DOM/browser code into `show`. |
| `install @drincs/roves-api 0.13.0 or later` | Install/upgrade `@drincs/roves-api` in the game project. |
| `the folder name roves-splash is reserved for --splash` | Rename that folder in the build. |
| `--splash needs the player v0.10.1 or later` | Use a newer `--shell-version` (or the default pin). |
| `--splash needs the game's package.json` | Pass `--project-dir`. |
| unknown `mode` / missing `image` / invalid `background` | Use `roves`, `background` or `image`; colour as `#rrggbb`. |

## Smooth animations

- Decode images and draw heavy ones while the native screen covers the loading, before
  `release()`; animate only `transform`/`opacity`.
- A huge SVG (a picture vectorized into tens of thousands of paths) is re-rasterized while it
  scales and blocks the frames for seconds: the native screen then leaves after the
  entrance animation is over ("no animation" reports). Use PNG/WebP, or draw the SVG once
  into a `<canvas>` (`drawImage` at `cssWidth * devicePixelRatio`) and animate the canvas.
- In the player log, `splash native hidden reason=frame generation=<n>` far above the
  generation of `splash native release` means the page was not producing frames.

## Runtime limits

- The overlay ends at the latest 30 s after `gameReady`; a failed import or a throwing
  `show` ends the splash and shows the game.
- If the overlay is not drawn 5 s after load, the native screen is removed anyway; a held
  native screen leaves after 30 s without `release()`.
- Player log lines (`roves.log`, see the `roves-diagnostics` skill): `splash declared ...`,
  `splash attached after_ms=`, `splash native release|show|hidden reason=...`,
  `splash finished reason=<done|cap|error> elapsed_ms=`.
