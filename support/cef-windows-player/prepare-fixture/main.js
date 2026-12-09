// CI fixture of the first-launch preparation (README "First-use GPU stalls and first-launch
// preparation"), packaged as the game of a throw-away package with `"prepare": true` in its
// roves-game.json and launched twice with the same cache directory:
//   1. cold GPU cache -> core/prepare_needed is true: draw a heavy screen for a few frames
//      under the startup screen, then core/prepared;
//   2. warm cache     -> core/prepare_needed is false: nothing to do.
// Every step is one console line `roves-prepare ...` that the workflow checks in the log.
const host = window.__ROVES__;
const log = (line) => {
  console.log(`roves-prepare ${line}`);
  document.getElementById("status").textContent = line;
};
const call = async (cmd) => {
  const response = await fetch(`${host.api}core/${cmd}`, {
    method: "POST",
    headers: { "X-Roves-Api": "1" },
  });
  if (!response.ok) throw new Error(`core/${cmd}: HTTP ${response.status}`);
  return response.json();
};
const frame = () => new Promise((resolve) => requestAnimationFrame(resolve));

(async () => {
  try {
    const needed = await call("prepare_needed");
    log(`needed=${needed}`);
    if (!needed) return;
    const screen = document.createElement("div");
    screen.className = "heavy";
    document.body.append(screen);
    for (let i = 0; i < 6; i++) await frame();
    screen.remove();
    log(`prepared=${await call("prepared")} needed-after=${await call("prepare_needed")}`);
  } catch (error) {
    log(`error ${error}`);
  }
})();
