// The official test DLC (CI): its overrides/index.html adds this module to the game page, and
// it runs every active add-on through roves-api, as a game calling mods.loadAll() would.
import { defineMod, mods } from "@drincs/roves-api/mods";
import { showBadge } from "./badge";

const scope = window as { __rovesCiLoaded?: boolean };
if (!scope.__rovesCiLoaded) {
    scope.__rovesCiLoaded = true;
    void mods.loadAll({ from: "roves-ci" }).then((results) => {
        const summary = results.map((r) => `${r.id}=${r.ok ? "ok" : "failed"}`).join(" ");
        console.log(`ROVES-CI loadAll ${summary}`);
    });
}

export default defineMod({
    activate(api, info) {
        showBadge(`DLC: ${info.name} ${info.version}`, "#0e7490");
        console.log(`ROVES-CI activated ${info.id} kind=${info.kind} api=${JSON.stringify(api)}`);
    },
});
