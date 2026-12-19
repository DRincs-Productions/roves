// Native Roves screen held until the overlay is ready, then released by the module.
import { defineSplash } from "@drincs/roves-api/splash";
import { draw, finish } from "./shared.js";

export default defineSplash({
	native: { mode: "roves" },
	holdNative: true,
	async show(ctx) {
		await draw(ctx, "held");
		await ctx.gameLoaded;
		await ctx.native.release();
		console.log(`ROVES-CI splash held released native=${ctx.state.native}`);
		await ctx.gameReady;
		await ctx.wait(500);
		await finish(ctx, "held");
	},
});
