// The game side of the splash fixture: counts the clicks that reach the game.
let clicks = 0;
document.addEventListener("click", () => {
	clicks += 1;
	console.log(`ROVES-CI game click n=${clicks}`);
});
window.addEventListener("load", () => console.log("ROVES-CI game loaded"));
