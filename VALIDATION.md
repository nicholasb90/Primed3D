# Primed3D desktop validation

These results cover the Windows development build and generated fixtures. They do not establish complete feature parity on every model or operating system. Dithered comparisons and benchmarks read `0.9.3.3.html` from Git history at commit `697ee96`. The Solid Colours comparison uses the Solid Colours exporter in `0.9.8.84.50.html`.

## Local results

Windows x86-64, Intel Arc A580, about 32 GiB system RAM. Tested Rust 1.98.1 release builds. The reference harness executes the original geometry and export functions under Node 22.16 using synthetic inputs, without browser rendering, texture uploads or real delays. Measurements include runtime overhead and are specific to these fixtures.

| Measurement | Original JavaScript in Node | Native Rust |
| --- | ---: | ---: |
| Load and build adjacency for 1,081,600 triangles | 7.43 s | 0.43 s |
| Sphere sample, median | 5.61 ms | 0.049 ms |
| WKCMY process time on a 240 mm high tetrahedron | 355 ms | 13.53 ms |
| Peak process working set during that export | 78.59 MiB | 8.36 MiB |

Each value is the median of five runs. For the brush, each run reports the median of 100 samples. The JavaScript brush counts hits without modifying colours. Rust also updates face colours and records the stroke. Both found 78,800 hits per run. Rust import also builds its spatial index. The export comparison excludes the final save dialog and copy. The working set covers the whole test process, so it includes the different runtimes. These figures do not measure end-to-end display latency or compare the full GUI applications.

### Large models

- A synthetic torus with 5,017,600 triangles loaded from binary STL, exported to a 156,792,999 byte Full Spectrum 3MF and reopened with the same face count. The original 3MF importer explicitly stops above five million triangles.
- A native DirectX 12 window rendered that reopened file, accepted a simulated pointer stroke and exercised undo and redo. Vulkan passed the same interaction checks on a 1,081,600-face STL. The benchmark also checks a stroke spanning the GPU section boundary.
- An automated native photo test applied a four-colour image, processed the mesh and saved a 348,632-triangle WKCMY file. PrusaSlicer reported a single manifold part. First-run help and both themes were visually checked.

### Print comparisons

For CMY, WCMY, KCMY, WKCMY and dual filament, compare triangle coordinates within 0.00000001 mm, material indices, slicer paint attributes, palette and archive entry names. The 240 mm fixture matched all 17,998 original triangles per dithered mode. The new six bottom triangles close the six open edges present in the web output. The layer grid above the gap is unchanged. Solid Full Spectrum matched all four original faces.

PrusaSlicer 2.9.0 reported manifold geometry for all six corrected exports. Bambu Studio's command line importer returned success on all six. These checks do not validate every slicer preview, extrusion path or physical print.

Solid Colours now writes the web exporter's paint version and per-triangle filament assignments alongside the standard colour table. A five-colour Solid Colours cube imported into Bambu Studio 2.9.2.65 and retained all five assignments when Bambu Studio re-exported the file. PrusaSlicer reported the cube as one manifold part.

### Mesh detail and colour tools

- Tests exercise all four subdivision levels, empty-selection handling, and shared-edge stitching on a closed mesh. A textured OBJ fixture verifies that selected subdivision resolves more PNG colours in Solid Colours, preserves existing paint, and exports closed meshes in Solid Colours and WKCMY. It also verifies palette reduction and undo and redo.
- The Windows DirectX 12 smoke run selected a textured face with the viewport brush, subdivided it, reduced colours, undid and redid the reduction, and held the imported-colour preview. PrusaSlicer reported the resulting 12 mm WKCMY cube as one manifold part with 3,424 triangles.

### Cached viewport

On Windows with DirectX 12, the 1,081,600-triangle torus produced zero mesh passes for 36 UI-only updates, including changes to brush controls, the grid overlay, and opening and closing Help. Wireframe, camera, paint and colour preview each triggered one mesh pass. The textured OBJ subdivision and preview smoke test also passed on Vulkan. The UI still composites the cached image on repaint. These results count mesh passes and do not measure total GPU utilization.

## Repeat the checks

From the repository root, with Node and Python 3.10 or later available, run the following commands. The fixture generator and export tests write under `target/`.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --release --all-targets -- -D warnings
cargo test --locked --release --workspace
cargo build --locked --release --examples
python tests/compare.py 240
python tests/measure.py
cargo run --release --example fixture -- 1040
cargo run --release --example bench -- target/torus-1040.stl
node tests/bench.cjs target/torus-1040.stl
cargo run --release --example fixture -- 2240
cargo run --release --example process -- target/torus-2240.stl solid target/roundtrip-large.3mf
cargo run --release --example bench -- target/roundtrip-large.3mf
```

The tests cover both STL encodings, compressed 3MF components, default materials and modifiers, invalid inputs, brush behaviour, projection and transparency, gradients, transforms, camera rays, undo depth, rollback, export determinism with different batch and worker counts, forced disk indexing, palette sizes, file save retry and a simulated full disk. The intentional disk-full test can print a ZIP writer diagnostic. Windows peak memory reporting in `tests/measure.py` uses the Windows process API.

To check a GPU locally, run `cargo run --release --features smoke -- target/torus-1040.stl` on a graphical desktop. This build simulates a press, undoes and redoes the stroke, captures its own window in `target/smoke.png` and exits. For the photo path, use a smaller torus made with `fixture -- 128` and set `PRIMED_TEST_PHOTO=1`. The optional `WGPU_BACKEND` setting accepts `vulkan` or `dx12` on a compatible Windows system. Set `PRIMED_TEST_DETAIL=1` and open `target/obj/cube.obj` with the smoke build to repeat the detail workflow. Generate that cube with `python tests/obj.py` after building the examples. To verify the viewport cache, set `PRIMED_TEST_CACHE=1` and run the smoke build with `target/torus-1040.stl`. The test logs mesh passes and closes the window. Build without `smoke` for ordinary editing.

## Remaining release checks

- Run the native packaging workflow on macOS and Linux. On each system verify a fresh install, help and theme persistence, file drop and browse, display scaling, mouse and trackpad navigation, all six camera views and platform shortcuts. Test X11 and Wayland separately. Native Wayland file drops need special attention with the pinned window library.
- Inspect material order and layer previews with real multi-part Bambu Studio, OrcaSlicer and PrusaSlicer projects. Verify photo alignment with real JPG, PNG and WebP images and test printing. No OrcaSlicer installation was available here.
- Exercise actual ZIP64 size boundaries, low RAM, GPU memory exhaustion, full destination volumes and interrupted saves on removable drives. The app checks many large allocations and streams output, but an OS or GPU driver allocation failure can still end a process. No maximum supported model size is claimed.
- Record frame times, input-to-paint latency, peak GPU use and temporary disk usage on the same machines as a full browser run. Benchmark ordinary user models as well as the synthetic cases above.
