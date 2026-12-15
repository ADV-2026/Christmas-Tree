# CLAUDE.md

Guidance for Claude (and other agents) working in this repository.
Requirements live in `AGENTS.md`; the visual reference is `tree.jpg`.

## Project

**Fractal Christmas Tree** – a Rust + egui app that procedurally generates a
synthetic, decorated Christmas tree (fir with fractal branches, needles,
baubles, gift boxes, fairy lights, a star, snowy background, falling snow),
plus a C ABI library (`christmas_tree.dll`) that renders the same scene into an
RGB pixel buffer for LabVIEW.

Requirements (from `AGENTS.md`):
- Built with **egui / eframe**, compiles to a **desktop app** and to the **web (WASM via Trunk)**.
- **Grow animation** from 0 % to 100 %.
- The user can **regenerate** the tree from the GUI.
- A **Windows DLL** callable from LabVIEW: inputs width, height, seed and frame
  index (snow animates per frame); output an i32 array with `0x00RRGGBB` pixels
  to draw into a LabVIEW Picture.

## Layout

Cargo workspace:

| Path | Purpose |
|------|---------|
| `Cargo.toml` | Root package `r-c-tree` (the egui app) + `[workspace]` |
| `src/main.rs` | Entry points: `run_native` (desktop) and `WebRunner` on canvas `#the_canvas_id` (wasm32) |
| `src/app.rs` | `TreeApp`: GUI state, top control panel, animation clock, keyboard shortcuts |
| `src/egui_canvas.rs` | `tree_core::Canvas` implemented with the egui `Painter` |
| `crates/tree-core/` | No dependencies. `Rng`, tree model, `Tree::generate(seed)`, `Tree::paint*`, stateless `Snow`, the `Canvas` trait, `V2`/`Rgba`/`Area` types |
| `crates/tree-dll/` | `cdylib` named `christmas_tree`: `Canvas` on a tiny-skia `Pixmap`, render cache, exported C API |
| `crates/tree-dll/christmas_tree.h` | C header (also for LabVIEW's *Import Shared Library* wizard) |
| `crates/tree-dll/LABVIEW.md` | How to configure the Call Library Function Node and draw the result |
| `crates/xtask/` | Build helper: `cargo run -p xtask -- labview [--x86]` builds the DLL and copies it + header into `LabVIEW/` |
| `.cargo/config.toml` | Static MSVC CRT on Windows (DLL/EXE need no vcruntime) |
| `index.html`, `Trunk.toml` | Trunk web build (root package only) |

## Build & run

```sh
# Desktop app
cargo run --release

# Web (once: rustup target add wasm32-unknown-unknown && cargo install --locked trunk)
trunk serve --release        # http://127.0.0.1:8080
trunk build --release        # static site in dist/

# LabVIEW DLL – build and copy DLL + header into LabVIEW/ (bitness must match LabVIEW)
cargo run -p xtask -- labview          # 64-bit
cargo run -p xtask -- labview --x86    # 32-bit (i686-pc-windows-msvc)
cargo build --release -p tree-dll      # plain build -> target/release/christmas_tree.dll

# Tests (DLL API: validation, determinism, frame animation)
cargo test -p tree-dll
```

## How it works

- **One scene, two backends**: all geometry and drawing order lives in
  `tree-core` and goes through the `Canvas` trait (line, circle, ellipse,
  convex polygon, rect, vertical gradient). The app draws with egui, the DLL
  with tiny-skia. Change the look in `tree-core` only.
- **Tree space**: x horizontal (trunk at 0, crown ±0.46), y up (0 = ground,
  ~0.95 = top). `Tree::paint` maps it into the canvas rect, so the drawing scales
  with the window.
- **Fractal**: tiers of branches along the trunk, each with an azimuth around
  the trunk (pseudo 3D → projected length, brightness, and draw layer
  back / side / front). `Builder::branch` recurses (depth 2–3) spawning side
  twigs and needles. Short downward "front" twigs hide the trunk inside the
  crown. Cone shape: `cone_half_width(y)`.
- **Growth animation**: every element has `birth` and `dur` in 0..1 global
  progress; drawn amount = `clamp((p - birth) / dur)`. The trunk grows first,
  branches bottom → top (`birth_at_height`), twigs/needles follow their parent,
  then ornaments pop in (overshoot easing), lights appear, and the star lands last
  (from 90 %).
- **Determinism**: all randomness comes from `Rng` (SplitMix64) seeded per tree,
  so a seed always yields the same tree. Seeds are kept below `MAX_SEED`
  (1e9) because egui's `DragValue` works in f64.
- **Regenerate**: button or `R` key picks a new seed and restarts growth from 0 %.
- **Snow** is stateless: flake position is a pure function of time
  (`Snow::paint(canvas, area, time)`). The app advances `snow_time`; the DLL
  uses `time = frame / fps` (default 30 fps), so any frame can be rendered
  directly and identical inputs give identical pixels.
- **Split painting**: `Tree::paint_base` (background, trunk, branches, needles –
  depends only on seed/size/growth) and `Tree::paint_decorations` (lights,
  ornaments, star – time dependent). The DLL caches the base pixmap per
  (seed, width, height, growth) in a global `Mutex`, so animating only the
  frame costs ~5 ms at 640×720; a new seed/size/growth costs ~100–200 ms.

## DLL API (`crates/tree-dll`)

```c
int32_t ct_render   (int32_t w, int32_t h, uint32_t seed, int32_t frame, int32_t *pixels, int32_t len);
int32_t ct_render_ex(int32_t w, int32_t h, uint32_t seed, int32_t frame,
                     double growth_percent, double fps, uint32_t flags, int32_t *pixels, int32_t len);
int32_t ct_version(void);
```

- Pixels: `0x00RRGGBB`, row-major, row 0 = top (= LabVIEW 2D I32 array
  `[height][width]`), caller allocates `width*height` elements.
- Returns `0` OK, `-1` bad size (1..=8192), `-2` NULL/too small buffer,
  `-3` internal error (panics are caught with `catch_unwind` – never let a
  panic cross the FFI boundary).
- Flags: `1` snow, `2` twinkle. Calling convention **C** (cdecl).
- A build.rs cannot post-process the DLL (it runs before the crate is
  compiled) – post-build steps go into `crates/xtask`.
- Keep the exported signatures, `christmas_tree.h` and `LABVIEW.md` in sync.

## GUI controls

Regenerate · Play/Pause (`Space`) · Replay · Growth slider (0–100 %, dragging
pauses) · Duration (2–30 s for a full grow) · Seed field · Snow · Twinkle.

## Conventions & gotchas

- egui 0.38 API: `eframe::App::ui(&mut self, ui, frame)` (not `update`),
  `egui::Panel::top(..).show(ui, ..)`, `CentralPanel::default().show(ui, ..)`.
- Don't round values inside widgets that are also animated (e.g. `fixed_decimals`
  on the growth slider) – egui reports that as a change every frame. Use
  `custom_formatter` for display-only rounding.
- No `rand`/`getrandom`, no `std::time::SystemTime` on wasm32 (it panics);
  the initial web seed comes from `performance.now()` via `web-sys`.
- Keep the app WASM friendly: no threads, no filesystem access.
  `tree-core` must stay dependency-free and backend-agnostic (no egui types).
- The app repaints continuously (snow, twinkle). Keep per-frame work light:
  a tree is ~15–25k line segments; generation happens only on regenerate.
- egui only fills convex polygons, so `Canvas::polygon` must only be given
  convex shapes (the star is a pentagon + 5 triangles).
- Before finishing a change: `cargo build --workspace`, `cargo clippy --workspace`
  and `cargo test -p tree-dll` with no warnings; if possible also `trunk build`.
