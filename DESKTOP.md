# Primed3D desktop

Open the executable from the extracted package. A graphics driver with Vulkan, DirectX 12 on Windows or Metal on macOS is required. Linux file dialogs use the desktop portal. The desktop app processes your files locally. External help and community links open in a browser.

## Paint a model

1. Drop a binary or ASCII STL, an OBJ or a painted 3MF into the window. You can also click the model area to browse.
2. Use Orient to place a face on the build plate. Scale by percentage or change any dimension in millimetres. Finish these changes before applying photos to preserve their fine detail.
3. In the default **Blender** profile, middle drag orbits, Shift + middle drag pans and Ctrl + middle drag zooms. Choose **Navigation → Primed3D** to restore middle drag for panning. Both profiles support right drag or Alt + drag to orbit, Shift + drag to pan and scrolling to zoom. Ctrl on Windows and Linux or Command on macOS with 1–6 selects front, back, left, right, top or bottom.
4. Pick a base colour for unpainted faces. Brush follows the surface and Sphere reaches through nearby surfaces. Fill matches connected colours or follows a normal angle limit. Picker samples a face. Use Ctrl or Command with Z and Y to undo and redo up to 40 actions.
5. For a gradient, set both colours, the number of steps and the centre. Use rotation and pitch for the whole model. For a selection, select faces and use Points to place the start and end.
6. For a photo, load a JPG, PNG or WebP, then position, resize and rotate the overlay. Opacity helps with placement. In selection mode, hold Ctrl or Command while dragging the image. Apply projects onto front-facing faces by default. Turn on **X-ray projection** to project through the model onto hidden and back-facing surfaces within the image. The selected faces and transparent pixels are respected in both modes. A later scale or orientation change retains average face colours.

## Navigate with a SpaceMouse on Windows

Connect your 3Dconnexion SpaceMouse and open a model. With Primed3D focused, move the cap sideways or up and down to pan, pull toward you to zoom in, push away to zoom out and tilt or twist to orbit.

**Navigation → Blender** uses Object mode with a locked horizon. A small ring shows the orbit centre. Each gesture uses the model centre when the model fits in view, or a nearby surface around the middle of the viewport when working close up. Release the cap to choose a new centre on the next movement. **Pan / zoom** and **Rotation** start at 4.0 and can be adjusted separately.

Choose **Navigation → Primed3D** for the original speed control and optional horizon lock. Both profiles let you switch the zoom axis or invert zoom. Navigation settings are saved between sessions. **Reset** fits and levels the view.

## Open a textured OBJ

Keep the MTL and PNG with the OBJ, preserving any relative folders referred to by `mtllib` and `map_Kd`. Open the OBJ, or drag the OBJ, MTL and texture files into the window together in any order. Primed3D reads diffuse colours and diffuse textures in PNG, JPG or WebP. Textured faces need UV coordinates. OBJ has no units, so Primed3D interprets its coordinates as millimetres.

Primed3D ignores repeated adjacent corners with identical positions and UVs, and skips triangles with zero area. If a polygon still fails to triangulate, Primed3D connects its first corner to each successive pair of corners, as the web app does. This can produce overlaps on self-intersecting faces. Check the affected area in your slicer before printing. The source OBJ stays unchanged.

Paint or project a photo over faces to replace their imported colours. Undo restores the texture on those faces. When preparing 3MF for a slicer, Primed3D subdivides the mesh to sample the image at roughly 0.4 mm. This bakes the image into print colours and can increase the number of triangles.

## Refine the model and simplify colours

Open **Increase Resolution** and choose **Whole model** or **Selection**. For a selection, click **Select faces** and use Brush or Fill on the model. Choose Light, Medium, Aggressive or Extreme, then click **Apply subdivision** to review the estimated number of faces and extra RAM. Selected faces split into 4, 16, 64 or 256 children. Neighboring faces are stitched where they meet a refined edge. Applying the split clears the previous undo and redo history, so save any work you need to revisit before applying.

Open **Simplify Colours** to reduce the editable face colours to 4, 5, 8, 16, 32, 64 or 128 colours. It applies to the whole model and is one undoable action. Subdivide coarse or textured areas first if they need more detail. Simplifying replaces the active texture or photo samples with the reduced face colours for export.

Toggle **Pre-process colours** above the viewport to check the print colour of each face before choosing an export palette. Textures and projected photos that are still active can be sampled more finely during export. On coloured imports, press and hold **Hold for imported colours** to compare your work with the original texture or face colours.

## Prepare a print

Select a mode and click **Process**. Once the palette is ready, open **Filament slots** next to **Save .3mf**. Choose the slot number beside a colour or use **Up** and **Down**. Choosing an occupied slot swaps the two colours. You can also leave gaps. For example, moving the second of three colours to slot 5 leaves slots 2 and 4 unused. These slots have grey placeholders in the 3MF colour list, with no triangles assigned to them.

Click **Apply slots**, then **Save .3mf**. You can change the order and save again without processing the model again. **Reset order** restores the default order shown below. **Cancel** discards pending slot changes. Check the numbers in the slicer and match the physical spools there.

Processing pauses edits and stores temporary geometry on disk. Saving packages it with your chosen slot assignments. Cancelling the save dialog keeps the prepared geometry. Process again after editing the model. A new model or a different export mode or palette resets the order.

| Mode | Default slicer slot order |
| --- | --- |
| CMY | Cyan, magenta, yellow |
| WCMY | White, cyan, magenta, yellow |
| KCMY | Black, cyan, magenta, yellow |
| WKCMY | White, black, cyan, magenta, yellow |
| 2C | Filament A, filament B |
| Solid Colours | Full Spectrum or a reduced palette of 4, 5, 8, 12, 16, 20 or 24 colours |

Use 0.08 mm layers for dithered output. The original help suggests a 0.20 mm initial layer or 0.16 mm if needed. Check slot order, layer preview and dimensions in your slicer. Custom CMY, white and black hex values affect preview colours. Dual mode uses your two colours in the mixing calculation.

**To continue painting later**, use Solid Colours with Full Spectrum. Reopening the file restores editable face colours rounded to the reference palette precision. This format does not preserve undo history, selections or the source photo projection.

## Capacity and limitations

The model, history, spatial index and image pixels stay in RAM. GPU memory stores the viewport data. Capacity depends on both. The desktop app has no fixed face cap. Large operations may need extra working memory. Save a Full Spectrum copy before a particularly large edit.

Processing can use substantially more temporary disk space than the final compressed file. Extremely large files can exceed the 3MF per-mesh limits or a slicer’s own capacity. Complex slicer paint subdivisions are approximated per face as in the web app. Verify output before printing. Desktop packages are development builds.
