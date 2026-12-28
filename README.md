# Primed3D
A local web-tool for painting 3D models for 3D printing in CMY

Primed3D is a locally processed web-tool that allows you to import STL or pre-painted 3MF files, and paint them in any colour you like, or apply photos or graphics to them, then convert it into dithered colour lines for 3D printing in CMYKW filaments.

## Native desktop edition

The Rust workspace builds a local Primed3D editor alongside the original web version. See [Desktop guide](DESKTOP.md) for controls and printing, and [Validation](VALIDATION.md) for measured results, reference comparisons and checks that still need a native machine.

With rustup and a native C/C++ toolchain installed, run `cargo run --locked --release -p primed-desktop`. The repository pins the Rust toolchain. On Windows use the MSVC toolchain with Visual Studio C++ Build Tools. On macOS install the Xcode command line tools. The [desktop workflow](.github/workflows/desktop.yml) lists Linux build dependencies.

| Crate | Responsibility |
| --- | --- |
| `primed-core` | RAM resident triangles, face colours, spatial searches, editing, projection and undo |
| `primed-io` | STL, OBJ and 3MF readers, OBJ diffuse textures, component transforms and painted materials |
| `primed-export` | Palettes, layer clipping, colour sequences, vertex welding and streamed 3MF output |
| `primed-desktop` | egui and eframe, wgpu rendering, dialogs and background work |

Run `python packaging/package.py` to create a native build under `dist/` for the current platform. The CI workflow builds development archives independently on Windows, macOS and Linux. Packages are not signed for public distribution.

The dithered exporter preserves the original web version’s band positions and fills the gap below the first band on sloping faces. Its regression tests use the original HTML from Git history.

## Hosted web snapshot

[Primed3D v0.9.8.84.50](0.9.8.84.50.html) is an unmodified snapshot from [primed3d.com](https://primed3d.com/). It uses the hosted Three.js library and web assets, so open it with an internet connection.
