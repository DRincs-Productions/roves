---
name: roves
description: Use when packaging a built web game (Vite/webpack dist folder) as a native Roves app with the roves CLI or the @drincs/roves-cli Node API - desktop zips for Windows, macOS and Linux (standard, Steam or MCP development player), project icons, Android APKs and iOS builds, downloading and caching the player, pinning the shell version, and diagnosing roves bundle errors.
---

# Roves CLI (`@drincs/roves-cli`)

## What Roves is

Roves turns a web game (HTML/JS/CSS with an `index.html`) into a native app without the
developer compiling anything:

- **Desktop (Windows x64, macOS arm64, Linux x64)**: the Roves **CEF player** (Chromium Embedded
  Framework for the web content, SDL3 for the window and input, wgpu for the startup screen and, where
  Chromium does not present by itself, the game's frames). Each
  engine release publishes a prebuilt player per platform; the CLI downloads it, puts the game in
  its `game/` folder, applies the game's icon and zips the result. Three variants exist per
  platform:
    - **standard**: what you ship to players;
    - **Steam**: the same player plus the Steamworks redistributable (`steam_api64.dll`,
      `libsteam_api.dylib`, `libsteam_api.so`) next to the executable, so the game can reach
      Steam through the Roves host API (Steam missing or not running is never fatal);
    - **MCP** (optional): a local MCP (Model Context Protocol) bridge that lets an AI
      agent or IDE read the running game's state and console, take screenshots and frame
      sequences, read the page and the PixiJS scene, inspect HTML/CSS, run JavaScript in the
      page, click, press keys and type (skills `roves-playtest` and `roves-diagnostics`).
      Recommended for testing, and available for desktop releases that support agent play.
- **Android and iOS (experimental)**: the native WebView tooling of the older Servo-era engine
  (`v0.7.15`, the "mobile pin"), through its `mach bundle --android` / `support/ios/bundle.py` /
  `mach bundle --ios --ios-release`. These need the platform toolchains installed.

The CLI does exactly what the `DRincs-Productions/roves-action` GitHub Action and Roves
Packmaster do, but from any machine and any CI.

Desktop games have no service workers (player `v0.10.10`): `navigator.serviceWorker.register()`
is rejected. Keep a PWA setup for the web build if you want it, but never make the startup wait
for `navigator.serviceWorker.ready`. The Cache API (`caches`) works.

## Install

```bash
npm install -g @drincs/roves-cli   # Node.js >= 20.19
roves --help
roves --version
```

Or without a global install: `npx @drincs/roves-cli bundle ...`.

Building the web game is your own step (e.g. `npm run build`); the CLI packages its output.

## `roves bundle`: desktop packages

```bash
roves bundle --content-dir dist [options]
```

The game folder (`--content-dir`, required) must contain `index.html` at its root. Desktop
packaging is pure JavaScript, so **any host can build any desktop platform** (e.g. a macOS
`.app` and a Linux package from Windows): the player's zip entries are copied as they are, so
Unix modes, the setuid `chrome-sandbox` and macOS framework symlinks survive.

| Option                      | Meaning                                                                                                                                                                                     |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `-c, --content-dir <dir>`   | Built web game, `index.html` at its root. Required. Packed into the player's `game/` folder (see `--content-layout`).                                                                       |
| `--content-layout <layout>` | `archive` (default with player v0.9.1+): `game/` holds `roves-content.json`, `code.pack` (all JS/CSS/HTML/JSON/WASM) and `<folder>[-<subfolder>][-N].pack` (assets by their first two folder levels, e.g. `assets-images.pack`; `root.pack` for root files). `files`: loose copy. With an older `--shell-version` the default falls back to `files` with a warning; an explicit `archive` fails. |
| `--compression-level <0-9>` | Archive compression: `0` (default, stored: fastest in game), `1`-`9` smaller download, slower first access. Media (images, audio, video, fonts) are always stored.                          |
| `--max-archive-size <size>` | Largest asset archive, e.g. `300MB` (default), `1GiB`, `500000000`; bigger folders are split (`assets-images-2.pack`, ...). At least `1MB`.                                                |
| `-p, --platform <platform>` | `windows`, `macos`, `linux`; repeat it or use a comma list (`-p windows,linux`). Default: the host platform.                                                                                |
| `--icon-png <file>`         | Square PNG project icon, 16-2048 px, at most 8 MiB: window icon, macOS app icon, source of `play.exe`'s icon. Default: `<content-dir>/icon.png`.                                            |
| `--icon-ico <file>`         | Project `.ico` for `play.exe` (Windows). Default: generated from the PNG, else `<content-dir>/icon.ico` or `favicon.ico`. On macOS/Linux only used as the window icon when there is no PNG. |
| `--steam`                   | Package the Steam variant (`roves_shell_<platform>_steam.zip`).                                                                                                                             |
| `--steam-app-id <id>`       | Write `steam_appid.txt` with this App ID next to the executable (for local testing outside Steam; Steam itself does not need it). Requires `--steam`.                                       |
| `--no-convert-mp4`          | Leave the MP4 files the player cannot play (H.264, HEVC, AAC) as they are. Default: they are converted to VP9 and Opus in the package, with the same names. See "MP4 files". |
| `--install-ffmpeg`          | When that conversion needs ffmpeg and there is none, download it into the cache without asking. |
| `--no-splash`               | Ignore the startup screen declared in `package.json`. |
| `--splash <file>`           | Default: `roves.splash` in the game's `package.json`. JS/TS module (`defineSplash` from `@drincs/roves-api/splash`) controlling the startup screen; bundled with its images into `game/roves-splash/`. Player v0.10.1+, needs the game's `package.json`. See the `roves-splash` skill. |
| `--precompile-effects`      | Write `game/roves-effects.json`: the Windows player precompiles the game's CSS effects at every launch. Off by default; costs CPU at each launch, only for games with heavy effects that stutter on first draw. |
| `--enable-mcp`              | Package the MCP development player (`roves_shell_<platform>_mcp.zip`). Cannot be combined with `--steam`.                                                                                   |
| `-n, --name <name>`         | Base name of the zip and of the folder inside it. Default: the `name` in the game's `package.json` without its scope, else `roves-game` (before roves-cli 0.11: always `roves-game`).                                                                                                                     |
| `-o, --out-dir <dir>`       | Where outputs are written. Default: current directory.                                                                                                                                      |
| `--no-extract`              | Write only the zip, not the unzipped folder.                                                                                                                                                |
| `--shell-version <tag>`     | Engine release of the player (default: the pinned version, see below).                                                                                                                      |
| `--shell-zip <file>`        | Use a local player zip instead of downloading (exactly one `--platform`); for offline work and CI tests.                                                                                    |
| `--no-cache`                | Download into a temporary directory instead of the cache.                                                                                                                                   |
| `--refresh`                 | Download again even if cached.                                                                                                                                                              |
| `--json`                    | Print the results as JSON on stdout.                                                                                                                                                        |
| `--progress <format>` | `plain` (default) or `json`: one `{"type":"progress","platform","stage","fraction"}` line per event on stderr (stages `converting`, `downloading`, `assembling`, `extracting`, `done`), for tools that show a progress bar. |

### MP4 files

The desktop player cannot decode H.264, HEVC or AAC, the codecs of most MP4 files. Do not use MP4
in a game: convert video to WebM (VP9 or AV1) and audio to Ogg or MP3 when the game is built,
for example with the `ffmpeg` pipe of AssetPack (`@assetpack/core/ffmpeg`, `inputs: [".mp4"]`,
`outputs: [{ formats: [".webm"], recompress: false, options: { videoCodec: "libvpx-vp9",
audioCodec: "libopus", outputOptions: ["-crf 30", "-b:v 0"] } }]`).

As a fallback, `roves bundle` (roves-cli 0.12+) warns and converts those files in the package,
keeping their names, so the game's code does not change. It needs ffmpeg: from the `PATH`, or
downloaded into the cache (asks on a terminal; pass `--install-ffmpeg` in scripts, where without
it the files stay as they are and do not play). `roves check-media -c dist --json` lists them.

### Outputs

For one platform: `<out-dir>/<name>.zip` containing one folder `<name>/` (Windows/Linux) or the
app bundle `<name>.app/` at the zip root (macOS), plus the unzipped `<out-dir>/<name>/` (or
`<name>.app`). For several platforms the zip and folder names get a platform suffix:
`<name>_windows.zip`, `<name>_macos.zip`, `<name>_linux.zip` (the folder inside stays `<name>`).
Existing outputs with the same name are replaced.

| Platform | Package root  | Executable                            | `game/` and window `icon.png` |
| -------- | ------------- | ------------------------------------- | ----------------------------- |
| Windows  | `<name>/`     | `play.exe`                            | next to `play.exe`            |
| macOS    | `<name>.app/` | `Contents/MacOS/<CFBundleExecutable>` | `Contents/Resources/`         |
| Linux    | `<name>/`     | the player executable                 | next to the executable        |

stdout reports, per platform, `archive-path`, `bundle-dir`, `mcp-enabled` and `icon-source`
(`--json` also gives `contentLayout`, `archive` or `files`)
(e.g. `window project (game icon.png 512x512); executable project (ICO generated from game icon.png)`);
progress and warnings go to stderr. Ship the **zip**: the unzipped folder is for a quick look,
and on Windows symlinks of macOS/Linux packages may not be creatable there (a warning says so).

### What happens

1. Downloads `https://github.com/DRincs-Productions/roves/releases/download/<version>/roves_shell_<platform>[_steam|_mcp].zip` (cached).
2. Verifies it: Windows against its own `SHA256SUMS.txt` (nothing missing, changed or
   unlisted); macOS the `Info.plist` executable/icon, the CEF framework; Linux `libcef.so`,
   `chrome-sandbox` with its execute bit, `icudtl.dat`, `resources.pak`. The Steam library
   must be present exactly for `--steam`; `--enable-mcp` needs a complete `mcp/` folder.
3. Adds the game as `game/`: packed into archives once for every platform (default) or as loose
   files. Release assets from v0.9.0 are the player shell only; an older base that still has a
   `game/` (and sample icon/provenance) has them dropped. Every package keeps its `licenses/`
   folder (macOS: `Contents/Resources/licenses/`), which must ship with the game. With the
   game's `package.json` it writes `game/roves-game.json` (identity, mods, shared libraries)
   and sets `"prepare": true` when the build calls `prepare()` from
   `@drincs/roves-api/startup`: at every launch the player then keeps its startup screen up
   while the game does its startup work (downloading assets, loading data), for at most
   10 seconds.
4. Applies the project icon; on Windows patches `play.exe`'s icon resource (pure JS).
5. Drops `mcp/` unless `--enable-mcp`; writes `steam_appid.txt` with `--steam-app-id`.
6. Windows: regenerates `SHA256SUMS.txt` (and, with a player up to v0.9.2, adds a "Game
   replaced" note to its `PROVENANCE.txt`).

### Project icon precedence

- **Window icon**: `--icon-png`, else `<content-dir>/icon.png`, else the largest frame of the
  project ICO (`--icon-ico`, else `<content-dir>/icon.ico` / `favicon.ico`). None: the player
  shows the Roves logo.
- **Windows `play.exe`**: `--icon-ico`, else an ICO generated from the PNG (16-256 px frames),
  else `icon.ico`/`favicon.ico`, else the Roves icon shipped in the player (`roves.ico`).
- **macOS app icon**: an `.icns` generated from the window PNG replaces the Roves one.
- **Linux**: window icon only (no `.desktop` entry).

An explicit `--icon-png`/`--icon-ico` that breaks the rules (square, 16-2048 px, at most 8 MiB,
decodable) fails the run; an invalid file found in the content folder is a warning and the next
source is used.

### Examples

```bash
# Windows package of dist/ on a Windows machine -> ./<package name>.zip and ./<package name>/
roves bundle -c dist

# All three desktop platforms from one machine, named my-game_<platform>.zip, into release/
roves bundle -c dist -p windows,macos,linux -n my-game -o release

# Steam builds with a development App ID (480 = Spacewar test app)
roves bundle -c dist -p windows,linux --steam --steam-app-id 480 -n my-game_steam

# An MCP-enabled build for testing or release
roves bundle -c dist --enable-mcp -n my-game_mcp

# Explicit icons
roves bundle -c dist --icon-png assets/icon.png --icon-ico assets/icon.ico

# Machine-readable output for scripts
roves bundle -c dist -p linux --json
```

To try such a build with the real Steam client: Steam up to date and signed in, and Spacewar on
that account (`steam://install/480`), else Steam stays unavailable in the game. Start the
executable and press Shift+Tab for the overlay. Never ship `steam_appid.txt` to Steam. Steps:
https://github.com/DRincs-Productions/roves-wiki/blob/main/content/docs/integrations/steam.mdx

**Linux sandbox**: unzipping keeps execute bits but not root ownership or the setuid bit of
`chrome-sandbox`. Where unprivileged user namespaces are restricted (Ubuntu 23.10+), players or
the installer must run `sudo chown root:root chrome-sandbox && sudo chmod 4755 chrome-sandbox`,
otherwise Chromium stops with "No usable sandbox!".

**macOS**: the `.app` is not signed or notarized; signing and notarizing is your release step.
**Windows**: `play.exe` is not code-signed.

## Libraries that must run as one instance

Some libraries break when a page loads them twice: they keep global state or registries, own the
one WebGL or audio context, or rely on `instanceof` across modules. Typical ones in games:
`pixi.js` and `@pixi/*`, `@drincs/pixi-vn`, `phaser`, `three`, `@babylonjs/core`, `excalibur`,
`kaplay`/`kaboom`, `matter-js`, `planck`, `tone`, `howler`, `@pixi/sound`, `motion`/
`framer-motion`, `gsap`, and the UI framework (`react`/`react-dom`, `vue`, `solid-js`).

When you set up or change a game's Vite build, give each of these its own **entry chunk named
after the package without its scope** (`@drincs/pixi-vn` -> `pixi-vn`), with the public API kept:

```js
// vite.config.js
export default {
    build: {
        rollupOptions: {
            input: { index: "index.html", "pixi.js": "pixi.js", "pixi-vn": "@drincs/pixi-vn", tone: "tone" },
            preserveEntrySignatures: "strict",
        },
    },
};
```

The game still loads one copy (its code imports from those chunks), and add-ons can use the very
same instance (for a smaller download the entry can be a file re-exporting only part of the
library, e.g. `"pixi.js": "src/shared/pixi.ts"`). Do **not** use `output.manualChunks` for this:
a manual chunk exports only a few
minified internal names, not the library's API. `roves bundle` records the chunks it finds and
warns about single-instance libraries that have none, or that were split with `manualChunks`.

Mods and DLC (making, testing, packing, shipping, and how they use these libraries) are covered by
the **roves-mods** skill; GitHub Actions workflows with roves-action by **roves-github-action**.

## `roves android`: Android APK

```bash
roves android -c dist [options]
```

Checks the prerequisites (see [Mobile prerequisites](#mobile-prerequisites)), clones the
engine at the mobile pin (`v0.7.15`, shallow, cached) unless `--engine-dir` points at an
existing checkout, optionally runs `mach bootstrap`, then `mach bundle --android`. Nothing is compiled. `rustup show` runs first when rustup is
installed (`mach bundle` itself needs no Rust).

| Option                                           | Meaning                                                                                                                                                   |
| ------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `-c, --content-dir <dir>`                        | Built web game. Required.                                                                                                                                 |
| `--icon-png <file>`                              | Launcher icon (square PNG).                                                                                                                               |
| `--app-name <name>`                              | Launcher label. Default: the web manifest's `short_name`/`name`.                                                                                          |
| `--orientation <value>`                          | `any`, `natural`, `landscape`, `landscape-primary`, `landscape-secondary`, `portrait`, `portrait-primary`, `portrait-secondary`. Default: the manifest's. |
| `--theme-color <color>`                          | Status bar color, e.g. `#ffffff`. Default: the manifest's `theme_color`.                                                                                  |
| `--release`                                      | Signed release `.apk` instead of the debug one; needs all four signing values, never falls back to debug signing.                                         |
| `--keystore <file>` / `--keystore-base64 <data>` | Release keystore (file or base64, e.g. a CI secret). Env: `ROVES_ANDROID_KEYSTORE`, `ROVES_ANDROID_KEYSTORE_BASE64`.                                      |
| `--keystore-password <p>`                        | Store password. Env: `ROVES_ANDROID_KEYSTORE_PASSWORD`.                                                                                                   |
| `--key-alias <alias>`                            | Key alias. Env: `ROVES_ANDROID_KEY_ALIAS`.                                                                                                                |
| `--key-password <p>`                             | Key password. Env: `ROVES_ANDROID_KEY_PASSWORD`.                                                                                                          |
| `--no-bootstrap`                                 | Skip `mach bootstrap` (you provisioned its dependencies). On Windows bootstrap runs with `--skip-platform`.                                               |
| `-n, --name`, `-o, --out-dir`                    | Output folder `<out-dir>/<name>/` and `<out-dir>/<name>.zip`.                                                                                             |
| `--engine-dir <dir>`                             | Existing engine checkout at `v0.7.15`.                                                                                                                    |
| `--json`                                         | JSON result.                                                                                                                                              |

Signing passes the four variables the Gradle project reads: `APK_SIGNING_KEY_STORE_PATH`,
`APK_SIGNING_KEY_STORE_PASS`, `APK_SIGNING_KEY_ALIAS`, `APK_SIGNING_KEY_PASS`; a base64 keystore
is decoded to a private temporary file that is deleted afterwards. Prefer the environment
variables for secrets (command-line arguments are visible to other local processes).

```bash
roves android -c dist --app-name "My Game" --orientation landscape
ROVES_ANDROID_KEYSTORE_PASSWORD=... ROVES_ANDROID_KEY_PASSWORD=... \
  roves android -c dist --release --keystore release.jks --key-alias upload -n my-game_android
```

## `roves ios`: iOS (macOS hosts only)

```bash
roves ios -c dist [options]
```

Default: the engine's `support/ios/bundle.py` writes a ready-to-open project, XcodeGen
generates `RovesGame.xcodeproj`, and an **unsigned iOS Simulator** `.app` is built and copied
next to it. With `--release`: `mach bundle --ios --ios-release` archives and exports a signed
`.ipa` (no raw `.xcodeproj`). Requires macOS, Xcode, XcodeGen and Python (default mode) or uv
(`--release`), see [Mobile prerequisites](#mobile-prerequisites). Icons are not supported yet
(add them in Xcode).

| Option                                                                   | Meaning                                                                                                      |
| ------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------ |
| `--app-name <name>`                                                      | Display name (default "Roves Game").                                                                         |
| `--bundle-id <id>`                                                       | Bundle identifier (default `org.roves.game`).                                                                |
| `--release`                                                              | Signed `.ipa`; needs certificate, profile and team ID.                                                       |
| `--certificate-p12 <file>` / `--certificate-p12-base64 <data>`           | Apple Distribution certificate + key. Env: `ROVES_IOS_CERTIFICATE_P12`, `ROVES_IOS_CERTIFICATE_P12_BASE64`.  |
| `--certificate-p12-password <p>`                                         | `.p12` password. Env: `ROVES_IOS_CERTIFICATE_P12_PASSWORD`.                                                  |
| `--provisioning-profile <file>` / `--provisioning-profile-base64 <data>` | Matching `.mobileprovision`. Env: `ROVES_IOS_PROVISIONING_PROFILE`, `ROVES_IOS_PROVISIONING_PROFILE_BASE64`. |
| `--team-id <id>`                                                         | Apple Developer Team ID. Env: `ROVES_IOS_TEAM_ID`.                                                           |
| `-n`, `-o`, `--engine-dir`, `--json`                                     | As for `android`.                                                                                            |

The Apple certificate must come from a real Apple Developer Program account (Apple countersigns
it); unlike an Android keystore it cannot be self-generated.

## Mobile prerequisites

The CLI does not install toolchains. `roves android`/`roves ios` detect them first and stop
with every missing item, why it was rejected and how to install it; the detected `JAVA_HOME` and
`ANDROID_SDK_ROOT`/`ANDROID_HOME` are passed only to the processes `roves` starts (the shell
environment is never changed). In GitHub Actions, the
[roves-action](https://github.com/DRincs-Productions/roves-action) installs all of them on its
runners before it calls the CLI.

| Tool | Detected from | Install hint |
| --- | --- | --- |
| JDK 17+ (Android) | `JAVA_HOME`, else `java` on PATH (its `java.home` becomes `JAVA_HOME` for mach, so an older `JAVA_HOME` is not used) | Temurin 17 from https://adoptium.net, set `JAVA_HOME` |
| Android SDK | `ANDROID_SDK_ROOT`, `ANDROID_HOME`, then Android Studio's default folder; must contain `platform-tools`, `platforms/android-37*`, `build-tools/36.0.0` | command-line tools or Android Studio, then `sdkmanager "platform-tools" "platforms;android-37" "build-tools;36.0.0"` |
| uv (Android, iOS `--release`) | `uv` on PATH | https://docs.astral.sh/uv/ (`pipx install uv`, `brew install uv`, standalone installer) |
| git | `git` on PATH (not needed with `--engine-dir`) | https://git-scm.com/downloads |
| Xcode (iOS) | `xcodebuild -version` | App Store, open once, `sudo xcode-select -s /Applications/Xcode.app` |
| XcodeGen (iOS default) | `xcodegen` on PATH | `brew install xcodegen` |
| Python (iOS default) | `python3`, else uv's managed Python | python.org or uv |

## `roves download`: fetch and cache a player

```bash
roves download [-p windows|macos|linux] [--steam | --enable-mcp] [--shell-version vX.Y.Z] [--output file.zip] [--refresh] [--no-cache] [--json]
```

Prints the path of the cached zip (or of `--output`). `--no-cache` needs `--output`. The cache
lives in the user cache directory (`%LOCALAPPDATA%\roves\Cache`, `~/Library/Caches/roves`,
`~/.cache/roves`), keyed by version and asset; override it with `ROVES_CACHE_DIR` (useful to
cache it in CI). A download is retried on network errors, fails immediately on HTTP 404, and is
cached only after its zip directory reads back.

## Shell version pinning

Each CLI release pins a patch range of engine releases for the desktop player
(`src/shell-version.txt`, e.g. `v0.9.x`, shown in `roves --help`): a run uses the newest
published `v0.9.N`, so player fixes arrive without a new CLI. The range is resolved from the
GitHub release list (`GITHUB_TOKEN`/`GH_TOKEN` used when set, so CI is not rate limited; cached
for an hour; offline, the newest cached player of the range). `--shell-version` takes an exact
tag (`v0.9.2`, reproducible builds) or another range. Android/iOS always use the mobile pin
`v0.7.15`.

## Standalone executable

Each roves-cli GitHub Release attaches `roves-<target-triple>[.exe]` (Windows x64, macOS arm64,
Linux x64): the same CLI with Node.js built in (Node.js Single Executable Application, about
85 MB), for machines without Node.js. Roves Packmaster ships it as its Tauri sidecar. Use it
exactly like `roves`.

## Programmatic API

```ts
import { bundleDesktop, buildAndroid, ensureShellAsset, assetName } from "@drincs/roves-cli";

const results = await bundleDesktop({
    contentDir: "dist",
    platforms: ["windows", "linux"],
    name: "my-game",
    outDir: "release",
    log: console.error,
});
console.log(results.map((r) => r.archivePath));
```

Lower-level pieces are exported too: `PlayerBase` (open and verify a player zip), `assemble`,
`resolveProjectIcon`, `setExeIcon`, `generateIco`, `generateIcns`, `ensureShellAsset`,
`androidBundleArgs`/`machCommand` and friends. All functions throw `RovesError` for expected
failures.

## Common errors

| Message                                                                       | Cause / fix                                                                                            |
| ----------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| `content dir ... has no index.html at its root`                               | Point `-c` at the build output folder, not the project.                                                |
| `cannot download ...: HTTP 404 (is the Roves release vX published with ...?)` | The pinned or requested release has no such asset yet; use another `--shell-version` or `--shell-zip`. |
| `--enable-mcp and --steam can't be combined`                                  | No Steam + MCP player is published.                                                                    |
| `--steam-app-id requires --steam`                                             | Add `--steam`.                                                                                         |
| `--shell-zip needs exactly one --platform`                                    | Run once per platform with its own zip.                                                                |
| `the ... player package lacks X` / `does not match ... SHA256SUMS.txt`        | The zip is not an intact Roves player of that platform/variant (wrong asset, re-zipped, modified).     |
| `the standard ... player package unexpectedly contains libsteam_api...`       | A Steam asset used without `--steam`.                                                                  |
| `chrome-sandbox lost its execute bit` / `Unix modes`                          | The Linux zip was re-created on Windows; use the original release asset.                               |
| `icon-png ...: 300x200 is not square`                                         | Explicit icons must be valid; fix the file or drop the option.                                         |
| `Android prerequisites missing: ...` / `iOS prerequisites missing: ...`       | Install each listed tool with its hint (roves-action does it on its runners).                          |
| `iOS packaging requires macOS`                                                | iOS only runs on macOS.                                                                                |
| `--release requires ...`                                                      | Provide every signing value (there is no debug-signed fallback).                                       |
