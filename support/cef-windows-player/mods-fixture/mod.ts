// The third-party test mod (CI): loaded by the test DLC through mods.loadAll().
import { defineMod } from "@drincs/roves-api/mods";
import { showBadge } from "./badge";

export default defineMod({
    activate(api, info) {
        showBadge(`Mod: ${info.name} ${info.version}`, "#a21caf");
        console.log(`ROVES-CI activated ${info.id} kind=${info.kind} api=${JSON.stringify(api)}`);
    },
});
