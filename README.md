# Primed3D Desktop

An AI-assisted Rust rewrite of [Primed3D](https://github.com/3DRev/Primed3D), the JavaScript web app created by [Josh at 3D Revolution](https://3drevolution.net/primed3d.html). The original project established the painting workflow and the use of CMYKW filament dithering for full-colour 3D printing.

This fork moves the editor to a native desktop app for Windows, macOS and Linux. The rewrite addresses browser memory constraints and performance bottlenecks on large meshes. It keeps the editable model in system RAM, uses the GPU for the viewport, and streams 3MF export data to temporary files.

## Native desktop edition

Import an STL, OBJ or painted 3MF, paint the model or project a photo onto it, and export a solid-colour or dithered 3MF. See the [desktop guide](DESKTOP.md) for controls and printing, and [validation](VALIDATION.md) for measured results, reference comparisons and platform checks.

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

## Credits and licence

Original Primed3D, its branding, and its web implementation are by Josh at 3D Revolution. See the [original project](https://github.com/3DRev/Primed3D), the [live web app](https://primed3d.com/), and the [project notice](NOTICE). This fork retains the [Apache 2.0 licence](LICENSE).
