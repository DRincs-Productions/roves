# Roves - Cross-Platform Shell for Web Games

![roves-cover](https://github.com/user-attachments/assets/916dde8c-2e8f-40ac-89d2-bb955d4d5a49)

<p align="center">
  <a href="https://github.com/DRincs-Productions/roves/releases/latest"><img src="https://img.shields.io/github/v/release/DRincs-Productions/roves?label=Roves" alt="Latest stable Roves release"></a>
  <a href="https://github.com/DRincs-Productions/roves-packmaster/releases/latest"><img src="https://img.shields.io/github/v/release/DRincs-Productions/roves-packmaster?label=Packmaster" alt="Latest stable Roves Packmaster release"></a>
  <a href="https://github.com/DRincs-Productions/roves-action/releases/latest"><img src="https://img.shields.io/github/v/release/DRincs-Productions/roves-action?label=Action" alt="Latest stable Roves Action release"></a>
  <a href="https://www.npmjs.com/package/@drincs/roves-cli"><img src="https://img.shields.io/npm/v/@drincs/roves-cli?label=CLI" alt="@drincs/roves-cli version on npm"></a>
  <a href="https://discord.gg/E95FZWakzp" target="_blank" rel="noopener noreferrer nofollow"><img src="https://img.shields.io/discord/1263071210011496501?color=7289da&label=discord" alt="Discord"></a>
</p>

**Roves** is a cross-platform shell for distributing your web game as a native desktop
app for Windows, macOS, and Linux. Built in Rust, it embeds Chromium through CEF and uses
SDL3 for windows and input and wgpu to present frames on the GPU. The desktop shell is
tuned for games and runs your JavaScript in Chromium's V8 with familiar web APIs such as
Canvas, WebGL, and Web Audio.

Use your preferred web game engine or rendering library, such as PixiJS or Three.js.
You can also use a framework like React for menus, overlays, or the rest of the interface.

Roves provides prebuilt desktop shells, so you can package your game without installing a
Rust or C toolchain. Your game can access native Roves features from JavaScript or TypeScript
through [`@drincs/roves-api`](https://github.com/DRincs-Productions/roves-api).

## Integrations

Package and distribute your game with the Packmaster desktop GUI, the Roves CLI, or
GitHub Actions.

- [**`roves` CLI**](https://github.com/DRincs-Productions/roves-cli): the reference packager (`npm i -g @drincs/roves-cli`).
- [**Roves Packmaster**](https://github.com/DRincs-Productions/roves-packmaster): a desktop GUI over the same packaging options.
- [**GitHub Action**](https://github.com/DRincs-Productions/roves-action): packages the game in CI.

## Desktop

The same web build runs in the same Chromium engine on Windows, macOS, and Linux.
Each platform has its own native launcher and uses wgpu to present frames through
its graphics backend.

| Platform | What to launch | Graphics backend |
| --- | --- | --- |
| Windows (x64) | `play.exe` in the extracted game folder | Direct3D 12 |
| macOS (arm64) | `<Game>.app` in Finder. Its executable is in `Contents/MacOS/` | Metal |
| Linux (x64) | The game executable in the extracted game folder | Vulkan |

## Mobile (experimental)

On mobile, Roves uses the system WebView instead of bundling CEF. This keeps the app
package smaller and lets the device handle graphics acceleration through its native
rendering stack.

| Platform | System WebView | Graphics stack |
| --- | --- | --- |
| Android | Android WebView (Chromium) | Android HWUI, with the GPU backend managed by the system |
| iOS | WKWebView (WebKit) | WebKit rendering and compositing, with the GPU backend managed by iOS |

## Console (in development)

Console support is in the feasibility stage. The goal is to reuse the web game build
with a console-compatible runtime. Each target needs its own SDK integration, support
for the game's web APIs, and validation of graphics, input, and performance on real
hardware. Console builds are not available yet.

## Game Stores

Use [`@drincs/roves-api`](https://github.com/DRincs-Productions/roves-api) from JavaScript or
TypeScript to access game services. Its shared achievements API lets your game check
availability, unlock achievements, and read their status through the same interface.
Steam is the current backend. The Steam integration also exposes platform-specific features
such as stats and the overlay.

| Store | Integration status | Native library or SDK |
| --- | --- | --- |
| Steam | Supported in Steam-enabled desktop builds | Steamworks SDK via the Rust crate `steamworks` (steamworks-rs) |
| Google Play | Play Games Services planned | Official Android SDK in Kotlin planned |
| App Store | Game Center planned | Apple GameKit in Swift planned |
| Epic Games Store | Epic Online Services integration planned | Official EOS SDK under evaluation for Rust FFI. No wrapper selected. |

## MCP

Enable the optional MCP bridge to let an AI agent playtest your Roves game locally.
Like a browser automation tool, it can see the game through screenshots, inspect its
interface, and interact directly by clicking, pressing keys, and typing. MCP is for
development builds. See the [AI playtesting guide](https://roves.pixi-vn.com/docs/mcp-diagnostics).

## DLC & Mods

Roves lets you create community mods and official DLC for your game. Use the Roves CLI
or Packmaster to scaffold, test, and package add-ons. Mods can add or override game content,
and you can bundle official DLC with your game. See the [DLC and mods guide](https://roves.pixi-vn.com/docs/integrations/mods-dlc).

## Agent Skills

Roves provides [Agent Skills](skills/categories.json) that teach AI coding assistants
how to package, extend, and playtest a Roves game.

**Codex**

```sh
npx skills@latest add DRincs-Productions/roves --skill '*' --agent codex -g -y
```

**Claude Code**

```sh
npx skills@latest add DRincs-Productions/roves --skill '*' --agent claude-code -g -y
```

**Other agents (Universal)**

```sh
npx skills@latest add DRincs-Productions/roves --skill '*' --agent universal -g -y
```

| Skill | What it covers |
| --- | --- |
| [`roves`](skills/core/SKILL.md) | Package a web game with the Roves CLI. |
| [`roves-mods`](skills/mods/SKILL.md) | Create, test, and ship mods and DLC. |
| [`roves-github-action`](skills/github-action/SKILL.md) | Build and publish game packages with GitHub Actions. |
| [`roves-playtest`](skills/playtest/SKILL.md) | Play and inspect a running game through MCP. |
| [`roves-diagnostics`](skills/diagnostics/SKILL.md) | Diagnose startup, input, and performance issues. |
