//! Fonts added at run time for the ACowork / wasm host (`font.add`).
//!
//! The packaged web UI cannot scan `C:\\Windows\\Fonts`. The host serves named faces at
//! `/fonts/<family>`; the bridge calls `font.add` with the bytes. This store holds them so
//! `font.list` can answer and the UI can bind them into egui.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Largest font file `font.add` accepts (matches DeckCraft's cap).
pub const MAX_FONT_BYTES: usize = 64 << 20;

/// One face parsed out of an added file.
#[derive(Clone, Debug)]
pub struct AddedFace {
    pub family: String,
    /// Every family name the face carries (`family` first), including localized names.
    pub names: Vec<String>,
    pub index: u32,
    pub weight: f32,
    pub italic: bool,
    /// Shared file bytes (collections share one buffer).
    pub bytes: Arc<[u8]>,
}

struct Store {
    faces: Vec<AddedFace>,
}

static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
static GENERATION: AtomicU64 = AtomicU64::new(0);

fn store() -> &'static Mutex<Store> {
    STORE.get_or_init(|| Mutex::new(Store { faces: Vec::new() }))
}

fn lock() -> std::sync::MutexGuard<'static, Store> {
    store().lock().unwrap_or_else(PoisonError::into_inner)
}

/// Bumped whenever a face is added so the UI can rebind egui fonts.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

/// Every family name the session can draw from added fonts (English + localized).
pub fn all_family_names() -> Vec<String> {
    let s = lock();
    let mut out: Vec<String> = s.faces.iter().flat_map(|f| f.names.iter().cloned()).collect();
    out.sort_by_key(|a| a.to_lowercase());
    out.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    out
}

/// Typographic family names only (what the font menu prefers to show).
pub fn families() -> Vec<String> {
    let s = lock();
    let mut out: Vec<String> = s.faces.iter().map(|f| f.family.clone()).collect();
    out.sort_by_key(|a| a.to_lowercase());
    out.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    out
}

/// Whether any added face answers to `name`.
pub fn has_family(name: &str) -> bool {
    let s = lock();
    s.faces.iter().any(|f| f.names.iter().any(|n| n.eq_ignore_ascii_case(name)))
}

/// Added faces that answer to `wanted`, for binding into egui.
pub fn faces_of(wanted: &str) -> Vec<AddedFace> {
    let s = lock();
    let mut v: Vec<AddedFace> = s.faces.iter().filter(|f| f.names.iter().any(|n| n.eq_ignore_ascii_case(wanted))).cloned().collect();
    if v.is_empty() {
        return v;
    }
    // Prefer the family's own English name when several families claim one alias.
    if let Some(own) = v.iter().find(|f| f.family.eq_ignore_ascii_case(wanted)).map(|f| f.family.clone()) {
        v.retain(|f| f.family.eq_ignore_ascii_case(&own));
    } else {
        let owner = v.iter().map(|f| f.family.clone()).next().unwrap_or_default();
        v.retain(|f| f.family.eq_ignore_ascii_case(&owner));
    }
    v.sort_by(|a, b| a.weight.total_cmp(&b.weight).then(a.italic.cmp(&b.italic)).then(a.index.cmp(&b.index)));
    v
}

/// Parse `bytes` and add every new face. Returns how many faces were added (0 = unreadable or already present).
pub fn add_font(bytes: Vec<u8>) -> usize {
    add_font_as(bytes, &[])
}

/// Like [`add_font`], and register `aliases` on every matching face (new or already present).
///
/// ACowork `/fonts/<alias>` may return another family's file (宋体 → Songti SC, Aptos → Calibri).
/// The requested name must still answer lookups and appear in [`all_family_names`].
pub fn add_font_as(bytes: Vec<u8>, aliases: &[&str]) -> usize {
    if bytes.is_empty() || bytes.len() > MAX_FONT_BYTES {
        return 0;
    }
    let parsed = parse_faces(&bytes);
    if parsed.is_empty() {
        return 0;
    }
    let aliases: Vec<String> = aliases
        .iter()
        .map(|a| a.trim())
        .filter(|a| !a.is_empty())
        .map(str::to_string)
        .collect();
    let data: Arc<[u8]> = bytes.into();
    let mut s = lock();
    let present = |faces: &[AddedFace], family: &str, italic: bool, weight: f32| {
        faces.iter().any(|f| f.family.eq_ignore_ascii_case(family) && f.italic == italic && (f.weight - weight).abs() < 1.0)
    };
    let mut added = 0;
    let mut aliased = false;
    for (index, family, mut names, weight, italic) in parsed {
        for alias in &aliases {
            if !names.iter().any(|n| n.eq_ignore_ascii_case(alias)) {
                names.push(alias.clone());
            }
        }
        if let Some(existing) = s
            .faces
            .iter_mut()
            .find(|f| f.family.eq_ignore_ascii_case(&family) && f.italic == italic && (f.weight - weight).abs() < 1.0)
        {
            for alias in &aliases {
                if !existing.names.iter().any(|n| n.eq_ignore_ascii_case(alias)) {
                    existing.names.push(alias.clone());
                    aliased = true;
                }
            }
            continue;
        }
        if present(&s.faces, &family, italic, weight) {
            continue;
        }
        s.faces.push(AddedFace { family, names, index, weight, italic, bytes: Arc::clone(&data) });
        added += 1;
    }
    if added > 0 || aliased {
        GENERATION.fetch_add(1, Ordering::AcqRel);
    }
    added
}

fn style_weight(style: &str) -> f32 {
    let s: String = style.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    const TABLE: &[(&str, f32)] = &[
        ("hairline", 100.0),
        ("thin", 100.0),
        ("extralight", 200.0),
        ("ultralight", 200.0),
        ("light", 300.0),
        ("medium", 500.0),
        ("demibold", 600.0),
        ("semibold", 600.0),
        ("extrabold", 800.0),
        ("ultrabold", 800.0),
        ("bold", 700.0),
        ("black", 900.0),
        ("heavy", 900.0),
    ];
    TABLE.iter().find(|(k, _)| s.contains(k)).map(|(_, w)| *w).unwrap_or(400.0)
}

fn style_italic(style: &str) -> bool {
    let s: String = style.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    s.contains("italic") || s.contains("oblique")
}

fn parse_faces(data: &[u8]) -> Vec<(u32, String, Vec<String>, f32, bool)> {
    use skrifa::raw::FileRef;
    use skrifa::{MetadataProvider, string::StringId};
    let count = match FileRef::new(data) {
        Ok(FileRef::Font(_)) => 1,
        Ok(FileRef::Collection(c)) => c.len(),
        Err(_) => return Vec::new(),
    };
    let name = |f: &skrifa::FontRef<'_>, ids: &[StringId]| -> Option<String> {
        ids.iter().find_map(|id| f.localized_strings(*id).english_or_first().map(|s| s.to_string()).filter(|s| !s.is_empty()))
    };
    let family_ids = [StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME];
    const MAX_NAMES: usize = 16;
    (0..count)
        .filter_map(|i| {
            let f = skrifa::FontRef::from_index(data, i).ok()?;
            let family = name(&f, &family_ids)?;
            let mut names = vec![family.clone()];
            let mut seen: HashSet<String> = HashSet::from([family.to_lowercase()]);
            for s in family_ids.iter().flat_map(|id| f.localized_strings(*id)) {
                if names.len() >= MAX_NAMES {
                    break;
                }
                let s = s.to_string();
                if !s.is_empty() && seen.insert(s.to_lowercase()) {
                    names.push(s);
                }
            }
            let style = name(&f, &[StringId::TYPOGRAPHIC_SUBFAMILY_NAME, StringId::SUBFAMILY_NAME]).unwrap_or_else(|| "Regular".into());
            Some((i, family, names, style_weight(&style), style_italic(&style)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_and_garbage() {
        assert_eq!(add_font(Vec::new()), 0);
        assert_eq!(add_font(vec![0, 1, 2, 3]), 0);
    }
}
