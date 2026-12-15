# Using christmas_tree.dll from LabVIEW

## Build the DLL

Easiest – build and copy `christmas_tree.dll` + `christmas_tree.h` into the
project's `LabVIEW\` folder in one step:

```sh
cargo run -p xtask -- labview          # 64-bit LabVIEW
cargo run -p xtask -- labview --x86    # 32-bit LabVIEW
```

(With the `labview` alias in `.cargo/config.toml` this is just `cargo labview`.)
If the copy fails with "access denied / in use", LabVIEW still has the DLL
loaded: close the VIs that call it and run again.

Plain cargo (the DLL stays in `target\`):

```sh
# 64-bit LabVIEW (default on 64-bit Windows with the MSVC toolchain)
cargo build --release -p tree-dll
#   -> target\release\christmas_tree.dll

# 32-bit LabVIEW: the DLL bitness must match LabVIEW, not Windows
rustup target add i686-pc-windows-msvc
cargo build --release -p tree-dll --target i686-pc-windows-msvc
#   -> target\i686-pc-windows-msvc\release\christmas_tree.dll
```

`.cargo/config.toml` links the C runtime statically, so the DLL only depends
on standard Windows system DLLs – just copy it next to your VI (or into a
folder on the search path).

## Call Library Function Node: `ct_render`

| Setting | Value |
|---------|-------|
| Library name or path | `christmas_tree.dll` |
| Function name | `ct_render` |
| Calling convention | **C** |
| Thread | Run in any thread (calls are serialized inside the DLL) |

Parameters (in this order):

| # | Name | Type | Pass |
|---|------|------|------|
| return | return type | Numeric, Signed 32-bit Integer | – |
| 1 | width | Numeric, Signed 32-bit Integer | Value |
| 2 | height | Numeric, Signed 32-bit Integer | Value |
| 3 | seed | Numeric, Unsigned 32-bit Integer | Value |
| 4 | frame | Numeric, Signed 32-bit Integer | Value |
| 5 | pixels | Array, Signed 32-bit Integer, **2 dimensions**, Array Data Pointer | – |
| 6 | len | Numeric, Signed 32-bit Integer | Value |

Return value: `0` = OK, `-1` bad size, `-2` buffer too small / NULL, `-3` internal error.

`ct_render_ex` adds, after `frame`: `growth_percent` (8-byte Double, 0–100),
`fps` (8-byte Double, ≤ 0 means 30) and `flags` (U32: 1 = snow, 2 = twinkle, 3 = both).

Instead of filling the dialog by hand you can use **Tools ▸ Import ▸ Shared
Library (.dll)…** with `christmas_tree.h`.

## Block diagram

1. **Initialize Array** (I32, two dimension sizes: `height`, `width`) → wire it
   to the `pixels` input. LabVIEW allocates the buffer; the DLL fills it.
   Set `len` = `width * height`.
2. Call the node in a loop with an incrementing `frame` (e.g. the loop
   iteration `i`), with a **Wait (ms)** of ~33 ms for 30 fps.
3. Take the `pixels` output of the node (the right side) and wire it to
   **Draw Unflattened Pixmap.vi** (Programming ▸ Graphics & Sound ▸ Picture
   Functions), instance **Draw True-Color Pixmap**:
   - *data*: the 2D array (`0x00RRGGBB` per pixel). The VI expects U32; the
     I32 array is coerced automatically (or use *To Unsigned Long Integer*).
   - *picture*: leave unwired (empty picture) to draw a fresh image each frame.
   Wire *new picture* to a **2D Picture** indicator
   (at least `width × height` pixels; turn off its scrollbars).

Tip: keep `seed` and the size constant while animating – the tree is cached
and each frame then takes only a few milliseconds. Changing the seed (e.g. a
"Regenerate" button that writes a random U32) builds a new tree (~0.1–0.3 s at
800×900). For the grow animation use `ct_render_ex` and ramp `growth_percent`
from 0 to 100 (each growth value redraws the whole tree).
