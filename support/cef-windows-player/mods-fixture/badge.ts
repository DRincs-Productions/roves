/** A visible badge in the top-left corner, stacked under the ones already shown. */
export function showBadge(text: string, color: string): void {
    const stack =
        document.getElementById("roves-ci-badges") ??
        document.body.appendChild(
            Object.assign(document.createElement("div"), {
                id: "roves-ci-badges",
                style: "position:fixed;top:8px;left:8px;z-index:2147483647;display:flex;flex-direction:column;gap:6px;pointer-events:none;font:600 14px system-ui,sans-serif",
            }),
        );
    const badge = document.createElement("div");
    badge.textContent = text;
    badge.style.cssText = `background:${color};color:#fff;padding:6px 12px;border-radius:6px;box-shadow:0 2px 8px #0008`;
    stack.appendChild(badge);
}
