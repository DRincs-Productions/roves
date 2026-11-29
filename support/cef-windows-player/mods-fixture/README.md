# Mods and DLC test add-ons

Sources for the add-ons the Windows workflow (`cef-windows-player.yml`, step "mods and DLC")
builds around visual-novel-template. `roves mod create` generates each project; the workflow
replaces its `src/` with these files:

- `dlc.ts`: the official test DLC. The workflow adds `overrides/index.html` (the game's own
  page plus a module script for the DLC), so the DLC runs on the game page and calls
  `mods.loadAll()`, as a game would. Shows a badge and logs `ROVES-CI activated ...`.
- `mod.ts`: the third-party test mod, run by the DLC's `loadAll()`. Shows a second badge and,
  once the game has created its canvas, draws a spinning star in its own canvas layer with the
  game's shared `pixi.js` and `@drincs/pixi-vn` (created with `--shared pixi.js,@drincs/pixi-vn`,
  imported from `/__mods/_shared/`, never bundled). It logs `same-pixi=true` when its `Container`
  is the game's own class, which only holds with a single pixi.js instance.
- `badge.ts`: the visible badges (top-left corner).

The player writes the page console to its log, which the workflow checks. The package with
both add-ons is uploaded as an artifact, to see the badges and the template's DLC & Mods page.
