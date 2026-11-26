#!/usr/bin/env python3
"""Build the Simplified Chinese interface face for a web (wasm) GridCraft build.

Why this exists: craft-fonts ships Simplified Chinese as a 13.3 MB LXGW WenKai Lite face, and
GridCraft's web build filters CJK out on purpose (`craft_fonts_policy::WEB_ALLOWED`) so the wasm
stays within the hosting size budget. That leaves the interface unable to show Chinese at all,
however the language is chosen.

The interface only ever draws the strings in `crates/ui-egui/src/i18n/zh.rs` — a few hundred
distinct hanzi, not a writing system. Subsetting the face to exactly those codepoints turns
13.3 MB into under a tenth of a megabyte, so a hosted build can carry Chinese without breaking
the budget that kept it out.

The result is a derived font, so it is named as one (`GridCraft UI Hans`): Noto's OFL licence
and the upstream family name must not be claimed by a modified face.

    python packaging/acowork/subset-ui-font.py \
        --fonts-dir /path/to/craft-fonts --out dist/fonts/gridcraft-ui-hans.ttf

The build then embeds it with `GRIDCRAFT_UI_HANS=<absolute path>` (see crates/ui-egui/build.rs).
Nothing is downloaded: the input is a local craft-fonts checkout, as with `CRAFT_FONTS_DIR`.
"""

import argparse
import io
import pathlib
import re
import sys

# CJK and full-width forms: what the Latin interface faces deliberately do not carry. Keeping the
# filter to these ranges means a stray Latin letter in a translation cannot pull a whole alphabet
# of Chinese-face Latin glyphs into the subset.
CJK_RANGES = (
    (0x2E80, 0x2EFF),  # CJK radicals supplement
    (0x3000, 0x303F),  # CJK symbols and punctuation (、。「」…)
    (0x3400, 0x4DBF),  # ext A
    (0x4E00, 0x9FFF),  # unified ideographs
    (0xF900, 0xFAFF),  # compatibility ideographs
    (0xFF00, 0xFFEF),  # full-width forms (（）：)
)

# `"English label" => "中文"` — the catalog's right-hand side is what gets drawn.
ARM = re.compile(r'=>\s*"((?:[^"\\]|\\.)*)"')

# LXGW WenKai Lite, not Noto Sans CJK SC: the Noto face is CFF-outline and egui rasterises
# fonts through ab_glyph, which only draws `glyf` (TrueType) outlines. A CFF subset would embed
# cleanly and paint nothing. LXGW is OFL and `glyf`-based, and it is the face GridCraft already
# uses for native Chinese, so the hosted build ships the same letterforms.
SOURCE = "fonts/lxgw-wenkai-lite/LXGWWenKaiLite-Regular.ttf"
FAMILY = "GridCraft UI Hans"


def catalog_codepoints(path: pathlib.Path) -> set:
    """Every CJK codepoint the Simplified Chinese interface catalog actually renders."""
    text = io.open(path, encoding="utf-8").read()
    found = set()
    for arm in ARM.finditer(text):
        literal = arm.group(1).encode("utf-8").decode("unicode_escape").encode("latin-1", "ignore").decode("utf-8", "ignore")
        for ch in literal:
            cp = ord(ch)
            if any(lo <= cp <= hi for lo, hi in CJK_RANGES):
                found.add(cp)
    return found


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--fonts-dir", required=True, help="absolute craft-fonts checkout")
    ap.add_argument("--out", required=True, help="where to write the subset face")
    ap.add_argument("--catalog", default=None, help="override the catalog scanned for codepoints")
    args = ap.parse_args()

    root = pathlib.Path(__file__).resolve().parents[2]
    catalog = pathlib.Path(args.catalog) if args.catalog else root / "crates/ui-egui/src/i18n/zh.rs"
    src = pathlib.Path(args.fonts_dir) / SOURCE
    if not catalog.is_file():
        print(f"missing catalog: {catalog}", file=sys.stderr)
        return 1
    if not src.is_file():
        print(f"missing source face: {src} (craft-fonts checkout too old?)", file=sys.stderr)
        return 1

    cps = catalog_codepoints(catalog)
    if len(cps) < 50:
        # An almost-empty set means the catalog was not parsed, not that the UI is English:
        # shipping that face would look like success and show tofu for every label.
        print(f"suspiciously few codepoints from {catalog}: {len(cps)}", file=sys.stderr)
        return 1

    from fontTools import subset
    from fontTools.ttLib import TTFont

    opts = subset.Options()
    # No layout features and no hinting: interface labels need plain glyphs, and both are dead
    # weight in a face that will never set body text.
    opts.layout_features = []
    opts.hinting = False
    opts.name_IDs = ["*"]
    opts.notdef_outline = True
    opts.drop_tables += ["GSUB", "GPOS"]

    font = subset.load_font(str(src), opts)
    subsetter = subset.Subsetter(opts)
    subsetter.populate(unicodes=sorted(cps))
    subsetter.subset(font)

    # A derived face carries its own name (OFL), and the name is what the build's allowlist matches.
    for record in font["name"].names:
        if record.nameID == 1:
            record.string = FAMILY
        elif record.nameID == 2:
            record.string = "Regular"
        elif record.nameID == 4:
            record.string = f"{FAMILY} Regular"
        elif record.nameID == 6:
            record.string = FAMILY.replace(" ", "") + "-Regular"

    out = pathlib.Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    subset.save_font(font, str(out), opts)
    glyphs = font["maxp"].numGlyphs
    print(f"{out}: {len(cps)} codepoints, {glyphs} glyphs, {out.stat().st_size / 1048576:.2f} MB"
          f" (from {src.stat().st_size / 1048576:.1f} MB)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
