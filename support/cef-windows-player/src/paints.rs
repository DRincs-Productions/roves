//! Graphite paint descriptions for the Roves CEF build (README "First-use GPU stalls"):
//! the JSON file `--roves-precompile-paints` reads in the GPU process, which hands every case
//! to Skia's `Precompile` before the game draws. The file is a base set of the UI primitives
//! Chromium draws for any page (`paints-base.json`, from the labels of the pipelines recorded
//! on a first open of the visual-novel-template settings dialog) plus cases for the game's own
//! CSS effects, which roves-cli writes to `game/roves-effects.json`. std and serde_json only.

use serde_json::{Map, Value, json};

/// The base cases, every launch.
const BASE: &str = include_str!("paints-base.json");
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

/// The paints file for a game: the base cases, then one case per distinct CSS effect case
/// from `effects` (the text of `roves-effects.json`; unreadable or absent: base only).
pub(crate) fn paints(effects: Option<&str>) -> (String, usize) {
    let mut root: Value = serde_json::from_str(BASE).expect("paints-base.json is valid JSON");
    let base = root["cases"].as_array().map_or(0, Vec::len);
    let game: Vec<Value> = effects
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|file| file.get("effects").and_then(Value::as_array).cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(Value::as_object)
        .flat_map(effect_cases)
        .collect();
    let cases = root["cases"]
        .as_array_mut()
        .expect("paints-base.json has cases");
    let mut added = 0;
    for candidate in game {
        if !cases.contains(&candidate) {
            cases.push(candidate);
            added += 1;
        }
    }
    (root.to_string(), added)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(effects: Option<&str>) -> (Vec<Value>, usize) {
        let (text, added) = paints(effects);
        let root: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(root["format"], 1);
        (root["cases"].as_array().unwrap().clone(), added)
    }

    #[test]
    fn base_only_without_effects() {
        let (base, added) = parsed(None);
        assert_eq!(added, 0);
        assert!(!base.is_empty());
        assert_eq!(parsed(Some("not json")).0, base);
        assert_eq!(
            parsed(Some(r#"{"format":1,"root":{},"effects":[]}"#)).0,
            base
        );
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
        let (cases, added) = parsed(Some(effects));
        let base = parsed(None).0.len();
        assert_eq!(cases.len(), base + added);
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
