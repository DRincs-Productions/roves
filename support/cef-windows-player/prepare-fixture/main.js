// CI fixture of the startup preparation (README "Startup preparation"), packaged as the game
// of a throw-away package with `"prepare": true` in its roves-game.json and launched twice
// with the same cache directory. At every launch core/prepare_needed is true: the fixture
// loads its data (data.json) under the startup screen, then calls
// core/prepared. Every step is one console line `roves-prepare ...` that the workflow checks
// in the log.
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

(async () => {
  try {
    const needed = await call("prepare_needed");
    log(`needed=${needed}`);
    if (!needed) return;
    const data = await (await fetch("data.json")).json();
    log(`loaded=${data.name}`);
    log(`prepared=${await call("prepared")} needed-after=${await call("prepare_needed")}`);
  } catch (error) {
    log(`error ${error}`);
  }
})();
