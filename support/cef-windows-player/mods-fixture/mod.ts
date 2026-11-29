// The third-party test mod (CI): loaded by the test DLC through mods.loadAll(). It draws on the
// game's own PixiJS canvas with the game's shared pixi.js and @drincs/pixi-vn (never bundled):
// a spinning star in its own layer, above the game's.
import { canvas } from "@drincs/pixi-vn";
import { defineMod } from "@drincs/roves-api/mods";
import { Container, Graphics, Text } from "pixi.js";
import { showBadge } from "./badge";

function drawStar(): void {
    const layer = new Container();
    layer.zIndex = 1_000;
    const star = new Graphics()
        .star(0, 0, 5, 70, 30)
        .fill({ color: 0xfacc15 })
        .stroke({ color: 0xa21caf, width: 6 });
    star.position.set(canvas.width - 120, 120);
    const label = new Text({
        text: "Roves CI mod",
        style: {
            fill: 0xffffff,
            fontSize: 22,
            fontWeight: "700",
            stroke: { color: 0x000000, width: 4 },
        },
    });
    label.anchor.set(0.5, 0);
    label.position.set(star.x, star.y + 80);
    layer.addChild(star, label);
    canvas.addLayer("roves-ci-mod", layer);
    canvas.app.ticker.add((ticker) => {
        star.rotation += 0.02 * ticker.deltaTime;
    });
    // `instanceof` holds only when the mod and the game use the very same pixi.js module.
    const samePixi = canvas.app.stage instanceof Container;
    console.log(
        `ROVES-CI pixi drew star same-pixi=${samePixi} renderer=${canvas.app.renderer.name}`,
    );
}

export default defineMod({
    activate(api, info) {
        showBadge(`Mod: ${info.name} ${info.version}`, "#a21caf");
        console.log(`ROVES-CI activated ${info.id} kind=${info.kind} api=${JSON.stringify(api)}`);
        // Add-ons can start before the game has created its canvas.
        const timer = setInterval(() => {
            if (!canvas.isInitialized) return;
            clearInterval(timer);
            drawStar();
        }, 100);
    },
});
