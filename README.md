# Roves - Cross-Platform Shell for Web Games

<!-- Add the cover here once it has a public URL. -->

<p align="center">
  <a href="https://github.com/DRincs-Productions/roves/releases/latest"><img src="https://img.shields.io/github/v/release/DRincs-Productions/roves?label=Roves" alt="Latest stable Roves release"></a>
  <a href="https://www.npmjs.com/package/@drincs/roves-cli"><img src="https://img.shields.io/npm/v/@drincs/roves-cli?label=CLI" alt="@drincs/roves-cli version on npm"></a>
  <a href="https://discord.gg/E95FZWakzp" target="_blank" rel="noopener noreferrer nofollow"><img src="https://img.shields.io/discord/1263071210011496501?color=7289da&label=discord" alt="Discord"></a>
</p>

**Roves** is a cross-platform shell for distributing your web game as a native desktop
app for Windows, macOS, and Linux. Built in Rust, it embeds Chromium through CEF and uses
SDL3 for windows and input and wgpu to present frames on the GPU. The desktop shell is
tuned for games and runs your JavaScript in Chromium's V8 with familiar web APIs such as
Canvas, WebGL, and Web Audio.

## Integrations

Package and distribute your game with the Packmaster desktop GUI, the Roves CLI, or
GitHub Actions.

- [**`roves` CLI**](https://github.com/DRincs-Productions/roves-cli): the reference packager (`npm i -g @drincs/roves-cli`).
- [**Roves Packmaster**](https://github.com/DRincs-Productions/roves-packmaster): a desktop GUI over the same packaging options.
- [**GitHub Action**](https://github.com/DRincs-Productions/roves-action): packages the game in CI.
- [**`@drincs/roves-api`**](https://github.com/DRincs-Productions/roves-api) (optional): JavaScript API for the player's native features.

## Links

- **Documentation:** [roves.pixi-vn.com/docs](https://roves.pixi-vn.com/docs)
- **Downloads:** [Releases](https://github.com/DRincs-Productions/roves/releases)
- **Architecture:** [Windows player](support/cef-windows-player/README.md) (shared modules),
  [macOS](support/cef-macos-gate/README.md), [Linux](support/cef-linux-gate/README.md)
- **Development:** [`AGENTS.md`](AGENTS.md), [`TODO.md`](TODO.md) and [agent skills](skills/categories.json).
  Install the skills with `npx skills add DRincs-Productions/roves`.

## License

[Mozilla Public License 2.0](LICENSE). Each package includes the licenses of its
bundled third-party components.
