//! Runtime fonts for the ACowork host: `font.add`, `font.list`, `font.missing`.
//!
//! Mirrors DeckCraft's bridge contract so the shared hosted-bridge can preload 宋体 / 微软雅黑.

use serde_json::{Value as Json, json};

use super::{CommandSpec, Result, Session, always, bad, bool_param, cmd, str_param};
use crate::runtime_fonts;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            noundo "font.add",
            "Add Font",
            [],
            None,
            "{data: base64 TTF/OTF/TTC} → {faces} added for this session",
            always,
            font_add
        ),
        cmd!(
            noundo "font.list",
            "List Fonts",
            [],
            None,
            "{all?: bool} → {families} (every family the app can draw from added fonts)",
            always,
            font_list
        ),
        cmd!(
            noundo "font.missing",
            "Missing Fonts",
            [],
            None,
            "{} → {missing, ready} — workbook typefaces the session cannot draw yet",
            always,
            font_missing
        ),
    ]
}

fn font_add(_s: &mut Session, p: &Json) -> Result<Json> {
    let data = str_param(p, "data").and_then(crate::io::base64_decode).ok_or_else(|| bad("font.add", "missing or invalid base64 `data`"))?;
    if data.len() > runtime_fonts::MAX_FONT_BYTES {
        return Err(bad("font.add", "font file larger than 64 MB"));
    }
    // Host `/fonts/<family>` may return a stand-in file; register the requested name as an alias.
    let requested = str_param(p, "family").or_else(|| str_param(p, "name")).unwrap_or("");
    let stem = {
        let requested = requested.trim();
        match requested.rsplit_once('.') {
            Some((h, ext)) if matches!(ext.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc" | "otc" | "woff" | "woff2") => h,
            _ => requested,
        }
    };
    let aliases: Vec<&str> = if stem.is_empty() { Vec::new() } else { vec![stem] };
    let before = runtime_fonts::all_family_names();
    let faces = runtime_fonts::add_font_as(data, &aliases);
    let after = runtime_fonts::all_family_names();
    let aliased = !stem.is_empty() && after.iter().any(|n| n.eq_ignore_ascii_case(stem));
    if faces == 0 && !aliased {
        // Already-present stand-in with no new alias still counts as success when the family was
        // already drawable under the requested name.
        if before.iter().any(|n| n.eq_ignore_ascii_case(stem)) {
            return Ok(json!({ "faces": 0, "aliased": true }));
        }
        return Err(bad("font.add", "not a font GridCraft can read (or already added)"));
    }
    Ok(json!({ "faces": faces, "aliased": aliased }))
}

fn font_list(_s: &mut Session, p: &Json) -> Result<Json> {
    let families = if bool_param(p, "all").unwrap_or(false) {
        runtime_fonts::all_family_names()
    } else {
        runtime_fonts::families()
    };
    Ok(json!({ "families": families }))
}

fn font_missing(s: &mut Session, _p: &Json) -> Result<Json> {
    let Some(doc) = s.active() else {
        return Ok(json!({ "missing": [], "ready": false }));
    };
    // Native desktop binds system fonts in the UI; only the wasm / ACowork host needs the
    // bridge to fetch faces via `/fonts/<family>`.
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = doc;
        return Ok(json!({ "missing": [], "ready": true }));
    }
    #[cfg(target_arch = "wasm32")]
    {
        let mut wanted: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
        let mut want = |name: &str| {
            let name = name.trim();
            if name.is_empty() || runtime_fonts::has_family(name) {
                return;
            }
            wanted.entry(name.to_lowercase()).or_insert_with(|| name.to_string());
        };
        for (_, st) in doc.wb.styles.iter() {
            want(&st.font.name);
        }
        want(&doc.wb.theme.major_font);
        want(&doc.wb.theme.minor_font);
        for sh in &doc.wb.sheets {
            for shape in &sh.shapes {
                if let Some(font) = &shape.format.font {
                    want(font);
                }
            }
        }
        let missing: Vec<String> = wanted.into_values().collect();
        Ok(json!({ "missing": missing, "ready": true }))
    }
}
