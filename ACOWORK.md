# ACowork hosted adaptation

This repository is the **ACowork fork** of [storytold/gridcraft](https://github.com/storytold/gridcraft).

Goal: ship a supervised hosted app (ADR-116) that Desktop can install via the
[ACoworkAppGallery](https://github.com/acowork/ACoworkAppGallery) entry
`apps/acowork/gridcraft` and open inside an iframe.

## Name and marks

The hosted app **id** stays `gridcraft`. The public name is **GridCraft (ACowork)**
so it is not presented as an ArtCraft product.

- You may say, in plain text, that this work is based on GridCraft by the ArtCraft team.
- Do **not** ship or display the ArtCraft name, wordmark or logos (`docs/brand/` is not open source; see upstream `docs/brand/LICENSE-brand.txt`).
- The GridCraft **app icon** (`assets/app-icon/`) is original GridCraft artwork under MIT OR Apache-2.0. That is what the package and gallery use — not the ArtCraft mark.
- Homepage for this adaptation is this fork. Upstream stays `https://github.com/storytold/gridcraft`.
- Every `.app` tree copies `LICENSE-MIT`, `LICENSE-APACHE`, `packaging/acowork/NOTICE`, and `assets/ICON-LICENSE.txt`.

## Layout

| Path | Role |
|---|---|
| [`apps/gridcraft-acowork`](apps/gridcraft-acowork) | Loopback host binary: `/health`, `/ui/*`, `POST /mcp` |
| [`packaging/acowork`](packaging/acowork) | `app.toml` + stage scripts for an unsigned `.app` tree |
| [`apps/gridcraft-web`](apps/gridcraft-web) | Upstream Trunk/WASM UI (copied into package `ui/` when ready) |

- Visual canvas: workspace `*.xlsx` (and related extensions) + `open_workbook` / `save_workbook`.

## In-iframe bridge (ADR-118 / design doc 35)

ACowork opens this app in a sandboxed iframe (no `allow-same-origin`) and injects a small
script into `/ui/` ([`apps/gridcraft-acowork/src/ui.rs`](apps/gridcraft-acowork/src/ui.rs)). It:

- sets `data-host="page"` on the canvas before the WASM app starts, so the app's own
  `craft-web-host` bridge listens on the canvas — the `?host=parent` transport can never
  connect from the sandboxed (opaque-origin) iframe;
- maps ACowork's theme message to `view.darkMode` `{ on: true | false }`;
- maps ACowork's locale message to `app.language.set` `{ language: "zh-CN" }` — the command takes
  the tag as it arrives, because `Language::parse` keeps the primary subtag;
- delivers the workspace file as the app's `gridcraft:open` event (`{name, bytes}`);
- forwards `gridcraft:save` to the Desktop, which writes the file back through
  `PUT /api/agents/{id}/workspaces/file` (`contentBase64`) and answers `saved`.

## Interface language, and the face that makes Chinese possible

ACowork names its interface language twice: as `?lang=` in the entry URL (read in
`apps/gridcraft-web/src/web.rs` before the first frame is drawn) and as a `locale` message
whenever it changes. A CJK language is applied only when this build carries a face for it —
the web start-up already refuses a CJK *browser* locale for the same reason: tofu is worse
than English, and a language that cannot be drawn must not be selected.

Japanese and Korean come from craft-fonts (`BIZ UDPGothic`, `NanumGothic`) and are already on
the web allowlist. Simplified Chinese is not, and cannot be: the full LXGW WenKai Lite face is
13.3 MB, which is what the allowlist exists to keep out of a wasm bundle. So
[`packaging/acowork/subset-ui-font.py`](packaging/acowork/subset-ui-font.py) cuts that face to
the codepoints `crates/ui-egui/src/i18n/zh.rs` actually renders — 498 of them, 0.2 MB — and
`GRIDCRAFT_UI_HANS` embeds the result as `GridCraft UI Hans` (a derived face carries its own
name, per its OFL licence). `package.ps1` and `package.sh -WithWebUi` do both when a
craft-fonts checkout is reachable; without one the build still succeeds and simply does not
offer Chinese.

Workspace extensions this build claims (`packaging/acowork/app.toml`
`[ui.canvas] extensions`): `xlsx`, `xls`, `xlsm`, `xlsb`, `ods`, `csv`, `tsv`, `scjson`. Installing the app takes those formats over from the
built-in viewers; uninstalling gives them back.

## Build a package tree (Windows)

```powershell
# Placeholder UI (fast) — enough to exercise install + iframe shell
.\packaging\acowork\package.ps1

# Real web UI built from this tree (needs trunk + wasm32 target)
.\packaging\acowork\package.ps1 -WithWebUi
```

Then, from the ACowork monorepo (or a release of `acowork-pack-app`):

```text
acowork-pack-app --app-dir <staged-dir> --output gridcraft-<ver>-windows-x86_64.app
# optional: sign with acowork-sign, publish GitHub Release, set gallery package.url + sha256
```

Until a signed Release exists, Gallery `package` stays `null`. Unsigned installs need
`apps.allow_unsigned = true` or `dev_mode`.
