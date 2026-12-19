// Shared steps of the two splash modules (README "Custom startup screen", CI gate).
import logo from "./logo.svg";

/** Draws the logo in the overlay and logs what the context reports. */
export async function draw(ctx, label) {
	const image = document.createElement("img");
	image.src = logo;
	image.style.cssText = "position:absolute;left:50%;top:50%;transform:translate(-50%,-50%)";
	ctx.root.append(image);
	await image.decode();
	console.log(
		`ROVES-CI splash ${label} shown shadow=${ctx.root instanceof ShadowRoot} ` +
			`img=${image.naturalWidth}x${image.naturalHeight} mode=${ctx.info.nativeMode} ` +
			`roves=${ctx.info.inRoves} native=${ctx.state.native}`,
	);
}

/** A click on the game while the overlay is up must not reach it; after finish it must. */
export async function finish(ctx, label) {
	// A light page is ready in a few frames: keep the overlay up long enough to be attached
	// (the player hears of it after two animation frames) and seen.
	await ctx.wait(1000);
	document.body.dispatchEvent(new MouseEvent("click", { bubbles: true }));
	console.log(`ROVES-CI splash ${label} clicked-during phase=${ctx.state.phase}`);
	await ctx.finish({ fadeMs: 150 });
	setTimeout(() => {
		const gone = document.querySelector("roves-splash") === null;
		console.log(`ROVES-CI splash ${label} finished overlay-gone=${gone}`);
		document.body.dispatchEvent(new MouseEvent("click", { bubbles: true }));
	}, 300);
}
