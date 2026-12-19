// Solid native colour, replaced by the overlay at its first frame (no hold).
import { defineSplash } from "@drincs/roves-api/splash";
import { draw, finish } from "./shared.js";

export default defineSplash({
	native: { mode: "background", background: "#203040", bar: true },
	async show(ctx) {
		await draw(ctx, "background");
		await ctx.gameReady;
		await finish(ctx, "background");
	},
});
