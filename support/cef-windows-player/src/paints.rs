//! Graphite paint descriptions for the Roves CEF build (README "First-use GPU stalls"):
//! the JSON file `--roves-precompile-paints` reads in the GPU process, which hands every case
//! to Skia's `Precompile` before the game draws. The cases are the game's own CSS effects,
//! which roves-cli writes to `game/roves-effects.json`. std and serde_json only.

use serde_json::{Map, Value, json};

/// `game/roves-effects.json`, written by roves-cli.
pub(crate) const EFFECTS_FILE: &str = "roves-effects.json";
/// Render passes of the effect cases: single-sampled BGRA and RGBA tiles and the MSAA tiles
/// with depth and stencil (the kinds seen in the recorded labels).
const EFFECT_PASSES: [&str; 3] = ["bgra_d", "rgba_d", "bgra_ds_msaa"];

/// CSS `mix-blend-mode` names and Skia's `SkBlendMode_Name` for the same mode.
const BLEND_MODES: [(&str, &str); 15] = [
    ("multiply", "Multiply"),
    ("screen", "Screen"),
    ("overlay", "Overlay"),
    ("darken", "Darken"),
    ("lighten", "Lighten"),
    ("color-dodge", "ColorDodge"),
    ("color-burn", "ColorBurn"),
    ("hard-light", "HardLight"),
    ("soft-light", "SoftLight"),
    ("difference", "Difference"),
    ("exclusion", "Exclusion"),
    ("hue", "Hue"),
    ("saturation", "Saturation"),
    ("color", "Color"),
    ("luminosity", "Luminosity"),
];

fn case(paint: &str, blend: &[&str], draw: &[&str], clip: bool) -> Value {
    json!({ "paint": paint, "blend": blend, "draw": draw, "clip": clip, "pass": EFFECT_PASSES })
}

/// Paint cases for one CSS effect of `roves-effects.json` (property name -> value). Values may
/// still hold `var()` references: a blur is precompiled whatever its radius.
fn effect_cases(effect: &Map<String, Value>) -> Vec<Value> {
    let mut cases = Vec::new();
    for (property, value) in effect {
        let Some(value) = value.as_str() else {
            continue;
        };
        let value = value.to_ascii_lowercase();
        let gradient = value.contains("gradient(");
        match property.as_str() {
            "backdrop-filter" | "-webkit-backdrop-filter" | "filter" => {
                if value.contains("blur(") {
                    let mut blur = case("image", &["Src", "SrcOver"], &["non_aa_fill_rect"], false);
                    blur["image_filter"] = json!("blur");
                    cases.push(blur);
                }
                if value.contains("drop-shadow(") {
                    cases.push(case("solid", &["SrcOver"], &["drop_shadows"], false));
                }
            },
            "box-shadow" | "text-shadow" => {
                cases.push(case("solid", &["SrcOver"], &["drop_shadows"], false));
                let mut blurred = case("solid", &["SrcOver"], &["analytic_rrect"], true);
                blurred["mask_filter"] = json!("blur");
                cases.push(blurred);
            },
            "mask" | "mask-image" | "-webkit-mask" | "-webkit-mask-image" => {
                cases.push(case(
                    "image",
                    &["DstIn"],
                    &["non_aa_fill_rect", "per_edge_aa_quad"],
                    false,
                ));
                if gradient {
                    cases.push(case(
                        "linear_gradient",
                        &["DstIn"],
                        &["non_aa_fill_rect"],
                        false,
                    ));
                }
            },
            "background" | "background-image" if gradient => {
                let paint = if value.contains("radial-gradient(") {
                    "radial_gradient"
                } else {
                    "linear_gradient"
                };
                cases.push(case(
                    paint,
                    &["SrcOver"],
                    &["non_aa_fill_rect", "analytic_rrect"],
                    true,
                ));
            },
            "mix-blend-mode" => {
                if let Some((_, mode)) = BLEND_MODES.iter().find(|(css, _)| value.trim() == *css) {
                    for paint in ["solid", "image"] {
                        cases.push(case(
                            paint,
                            &[mode],
                            &["non_aa_fill_rect", "analytic_rrect"],
                            false,
                        ));
                    }
                }
            },
            "clip-path" => {
                cases.push(case("solid", &["SrcOver"], &["non_simple_shape"], true));
            },
            _ => {},
        }
    }
    cases
}

/// The paints file for a game and its number of cases: one per distinct CSS effect case from
/// `effects` (the text of `roves-effects.json`; none when it is unreadable).
pub(crate) fn paints(effects: &str) -> (String, usize) {
    let file: Value = serde_json::from_str(effects).unwrap_or_default();
    let mut cases: Vec<Value> = Vec::new();
    for case in file["effects"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .flat_map(effect_cases)
    {
        if !cases.contains(&case) {
            cases.push(case);
        }
    }
    let count = cases.len();
    (json!({ "format": 1, "cases": cases }).to_string(), count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(effects: &str) -> Vec<Value> {
        let (text, count) = paints(effects);
        let root: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(root["format"], 1);
        let cases = root["cases"].as_array().unwrap().clone();
        assert_eq!(cases.len(), count);
        cases
    }

    #[test]
    fn no_cases_without_effects() {
        assert!(parsed("not json").is_empty());
        assert!(parsed(r#"{"format":1,"root":{}}"#).is_empty());
        assert!(parsed(r#"{"format":1,"root":{},"effects":[]}"#).is_empty());
    }

    #[test]
    fn effects_become_distinct_cases() {
        let effects = r#"{"format":1,"root":{},"effects":[
            {"backdrop-filter":"blur(var(--tw-backdrop-blur))","border-radius":"12px"},
            {"-webkit-backdrop-filter":"blur(8px)"},
            {"box-shadow":"0 4px 12px #0004"},
            {"background-image":"linear-gradient(red, blue)"},
            {"background":"radial-gradient(circle, red, blue)"},
            {"mix-blend-mode":"multiply"},
            {"mix-blend-mode":"plus-darker"},
            {"filter":"drop-shadow(0 0 4px black)"},
            {"mask-image":"linear-gradient(black, transparent)"},
            {"opacity":"0.5"}
        ]}"#;
        let cases = parsed(effects);
        let has = |key: &str, value: &str| cases.iter().any(|c| c[key] == value);
        assert!(has("image_filter", "blur"));
        assert!(has("mask_filter", "blur"));
        assert!(has("paint", "linear_gradient"));
        assert!(has("paint", "radial_gradient"));
        assert!(
            cases
                .iter()
                .any(|c| c["blend"] == json!(["Multiply"]) && c["paint"] == "solid")
        );
        assert!(cases.iter().any(|c| c["blend"] == json!(["DstIn"])));
        assert!(cases.iter().any(|c| c["draw"] == json!(["drop_shadows"])));
        // The two blurs and the shadows map to the same cases once each.
        let blurs = cases.iter().filter(|c| c["image_filter"] == "blur").count();
        assert_eq!(blurs, 1);
        let shadows = cases
            .iter()
            .filter(|c| c["draw"] == json!(["drop_shadows"]))
            .count();
        assert_eq!(shadows, 1);
    }
}
