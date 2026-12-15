# 🎄 Fractal Christmas Tree

A procedurally generated, decorated Christmas tree written in Rust. It comes in three forms:

- **Desktop app** – [egui](https://github.com/emilk/egui) / eframe, for Windows, Linux and macOS
- **Web app** – the same app compiled to WebAssembly with [Trunk](https://trunkrs.dev)
- **C library / Windows DLL** – renders the scene into an RGB pixel buffer, made to be called from **LabVIEW**

<p align="center">
  <img src="docs/screenshot.png" alt="Fractal Christmas tree" width="480">
</p>

## Web Demo

https://adv-2026.github.io/ADV-2026/christmas-tree/

## Features

- Fractal fir: tiers of branches recursively split into twigs covered with needles, with a pseudo-3D look (back, side and front layers)
- Baubles, drop ornaments, gift boxes, twinkling fairy lights and a glowing star
- Snowy background with misty fir trees and falling snow
- **Grow animation from 0 to 100 %**: trunk → branches (bottom to top) → ornaments → lights → star
- **Regenerate** with a new random seed; the same seed always gives the same tree
- No random-number or image crates in the core: generation is fully deterministic

![Growth at 25, 50, 75 and 100 %](docs/growth.png)

## Quick start

Requirements: [Rust](https://rustup.rs) (edition 2024, Rust 1.85 or newer). On Windows, the
MSVC toolchain also needs the Visual Studio Build Tools ("Desktop development with C++").

```sh
git clone <this repository>
cd Christmas-Tree
cargo run --release
```

### Controls

| Control | Action |
|---------|--------|
| **Regenerate** / `R` | New random tree, growth restarts at 0 % |
| **Play / Pause** / `Space` | Start or stop the grow animation |
| **Replay** | Grow the current tree again from 0 % |
| **Growth** slider | Scrub the animation by hand (0–100 %) |
| **Duration** | Seconds for a full grow (2–30 s) |
| **Seed** | Type or drag a seed to get a specific tree |
| **Snow / Twinkle** | Switch the falling snow and the twinkling lights on or off |

## Web version

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked trunk

trunk serve --release     # open http://127.0.0.1:8080
trunk build --release     # static site in dist/, ready for e.g. GitHub Pages
```

## LabVIEW / C library

> [!IMPORTANT]
> Run **`build.cmd`** once **before opening the LabVIEW project** (`LabVIEW/lv-tree.lvproj`).
> It builds `christmas_tree.dll` and copies it into `LabVIEW/`; without the DLL the
> Call Library Function Node in `main.vi` cannot load, and the VI stays broken.
> Run it again (with LabVIEW closed) whenever the Rust code changes.
> `build.cmd` also builds the desktop app and the web version; the web step needs
> [Trunk](https://trunkrs.dev), but the DLL is built and copied before that step.

`crates/tree-dll` builds `christmas_tree.dll`. It writes one `int32` per pixel as `0x00RRGGBB`,
row-major (row 0 at the top). That is a LabVIEW 2D I32 array of *height × width*, which can be
wired directly into **Draw Unflattened Pixmap.vi** (True-Color) and shown in a Picture control.

Build it and copy the DLL and header into `LabVIEW/`:

```sh
cargo run -p xtask -- labview          # 64-bit LabVIEW
cargo run -p xtask -- labview --x86    # 32-bit LabVIEW
```

The DLL's bitness must match LabVIEW (not Windows).

API (calling convention **C**), see [`christmas_tree.h`](crates/tree-dll/christmas_tree.h):

```c
// Fully grown tree; snow and lights animate with `frame` (30 frames/s)
int32_t ct_render(int32_t width, int32_t height, uint32_t seed, int32_t frame,
                  int32_t *pixels, int32_t len);

// Same, plus growth (0–100 %), frame rate and flags (1 = snow, 2 = twinkle)
int32_t ct_render_ex(int32_t width, int32_t height, uint32_t seed, int32_t frame,
                     double growth_percent, double fps, uint32_t flags,
                     int32_t *pixels, int32_t len);

int32_t ct_version(void);   // 0xMMmmpp
```

Return values: `0` OK, `-1` invalid size (1–8192), `-2` buffer NULL or smaller than
`width * height`, `-3` internal error.

The tree is cached between calls. When only `frame` changes, a call takes a few milliseconds
(about 5 ms at 640×720); a new seed, size or growth value redraws the whole tree (about
0.1–0.2 s). Calls are serialized internally, so the node may run in any thread.

Step-by-step LabVIEW setup: [`crates/tree-dll/LABVIEW.md`](crates/tree-dll/LABVIEW.md).

### LabVIEW example

`ct_render_ex` in a loop: the iteration counter is the frame index, the I32 pixel array goes
through *Draw Unflattened Pixmap* into a 2D Picture, 25 ms per frame until **Stop** is pressed.

![LabVIEW block diagram snippet calling ct_render_ex](docs/snippet.png)

This image is a LabVIEW 2017 VI snippet: download [`docs/snippet.png`](docs/snippet.png)
and drag the file onto a block diagram to get the code. The full example is
`LabVIEW/main.vi` in `LabVIEW/lv-tree.lvproj`.

The result in the LabVIEW 2D Picture:

<p align="center">
  <img src="docs/tree.gif" alt="Animated Christmas tree rendered by the DLL in LabVIEW" width="400">
</p>

## Project layout

```text
.
├── src/                  egui app (desktop + web)
│   ├── main.rs           native and wasm32 entry points
│   ├── app.rs            GUI, controls, animation clock
│   └── egui_canvas.rs    Canvas backend using the egui painter
├── crates/
│   ├── tree-core/        tree generation + drawing via a small `Canvas` trait (no dependencies)
│   ├── tree-dll/         C ABI library (tiny-skia software renderer), header, LabVIEW guide
│   └── xtask/            build helper: `cargo run -p xtask -- labview`
├── LabVIEW/              LabVIEW project (lv-tree.lvproj, main.vi); build.cmd puts the DLL here
├── build.cmd             builds app, DLL (copied to LabVIEW/) and web version
├── index.html, Trunk.toml   web build
└── docs/                 README images, animation and LabVIEW snippet
```

The app and the DLL both draw the same scene from `tree-core`: egui renders it on the GPU,
[tiny-skia](https://github.com/linebender/tiny-skia) renders it in software for the DLL.

## How it works

- **Tree space**: the trunk sits at x = 0, the ground at y = 0, the crown is a cone about
  0.9 wide; everything is scaled into the window or image.
- **Fractal branches**: branches start along the trunk at random angles around it.
  Each one spawns 2–4 side twigs, which spawn their own, 2–3 levels deep, all lined with needles.
- **Animation**: every element has a start time and a duration within the 0–1 growth range,
  so the tree grows bottom-up and twigs sprout after their parent branch.
- **Snow**: each flake's position is a pure function of time, so any frame can be rendered directly.

## Development

```sh
cargo build --workspace
cargo clippy --workspace
cargo test -p tree-dll
```

See [`CLAUDE.md`](CLAUDE.md) for architecture notes and conventions.
