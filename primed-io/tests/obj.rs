use glam::DVec3;
use primed_core::History;
use primed_io::{load, load_with_assets};
use std::fs;
use tempfile::tempdir;

const TRIANGLE: &str = "\
mtllib time of day.mtl
v 0 0 0
v 1 0 0
v 0 1 0
vt 0 0
vt 1 0
vt 0 1
usemtl drawing
f 1/1 2/2 3/3
";

#[test]
fn dropped_assets_restore_their_uvs_after_paint_undo_and_orientation() -> anyhow::Result<()> {
    let model_dir = tempdir()?;
    let asset_dir = tempdir()?;
    let obj = model_dir.path().join("drawing.obj");
    let mtl = asset_dir.path().join("time of day.mtl");
    let png = asset_dir.path().join("two colours.png");
    fs::write(&obj, TRIANGLE)?;
    fs::write(&mtl, "newmtl drawing\nmap_Kd two colours.png\n")?;
    image::save_buffer(
        &png,
        &[0, 255, 255, 255, 255, 0],
        1,
        2,
        image::ColorType::Rgb8,
    )?;

    let err = load(&obj)
        .err()
        .expect("missing material should be reported");
    assert!(format!("{err:#}").contains("Missing time of day.mtl"));
    let err = load_with_assets(&obj, std::slice::from_ref(&mtl))
        .err()
        .expect("missing texture should be reported");
    assert!(format!("{err:#}").contains("Missing two colours.png"));

    let mut mesh = load_with_assets(&obj, &[png, mtl])?;
    let cyan = [0, 255, 255];
    assert_eq!(
        mesh.texture_sample(0, DVec3::new(0.1, 0.75, 0.)),
        Some(cyan)
    );
    assert_eq!(
        mesh.texture_sample(0, DVec3::new(0.1, 0.1, 0.)),
        Some([255, 255, 0])
    );

    mesh.transform(10., Some(0))?;
    let [a, b, c] = mesh.tris[0].map(|p| p.as_dvec3());
    let p = a * 0.15 + b * 0.1 + c * 0.75;
    assert_eq!(mesh.texture_sample(0, p), Some(cyan));

    let mut history = History::default();
    let painted = mesh.faces[0].paint([255, 0, 0]);
    history.edit(&mut mesh, 0, painted)?;
    assert!(history.commit());
    assert_eq!(mesh.texture_sample(0, p), None);
    history.step(&mut mesh, false)?;
    assert_eq!(mesh.texture_sample(0, p), Some(cyan));
    Ok(())
}

#[test]
fn plain_obj_preserves_a_concave_outline_with_negative_indices() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let obj = dir.path().join("outline.obj");
    fs::write(
        &obj,
        "v 0 0 0\nv 2 0 0\nv 2 2 0\nv 1 1 0\nv 0 2 0\nf -5 -4 -3 -2 -1\n",
    )?;
    let mesh = load(&obj)?;
    assert!(mesh.textures.is_none());
    assert_eq!(mesh.tris.len(), 3);
    let area: f32 = mesh
        .tris
        .iter()
        .map(|&[a, b, c]| (b - a).cross(c - a).z * 0.5)
        .sum();
    assert_eq!(area, 3.);
    Ok(())
}

#[test]
fn repeated_corners_preserve_the_outline_and_texture() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let obj = dir.path().join("outline.obj");
    fs::write(
        dir.path().join("outline.mtl"),
        "newmtl ink\nmap_Kd ink.png\n",
    )?;
    image::save_buffer(
        dir.path().join("ink.png"),
        &[12, 34, 56],
        1,
        1,
        image::ColorType::Rgb8,
    )?;
    // Distinct OBJ vertex IDs share a position and UV at the concave corner.
    fs::write(
        &obj,
        "mtllib outline.mtl\nusemtl ink\n\
         v 0 0 0\nv 2 0 0\nv 2 2 0\nv 1 0.5 0\nv 1 0.5 0\nv 0 2 0\n\
         vt 0 0\nvt 1 0\nvt 1 1\nvt 0.5 0.25\nvt 0 1\n\
         f 1/1 2/2 3/3 4/4 5/4 6/5 1/1\n",
    )?;
    let mesh = load(&obj)?;
    let mappings = &mesh.textures.as_ref().unwrap().faces;
    assert_eq!(mesh.tris.len(), 3);
    assert_eq!(mappings.len(), 3);
    for (i, &[a, b, c]) in mesh.tris.iter().enumerate() {
        assert!((b - a).cross(c - a).z > 0.);
        assert_eq!(mesh.faces[i].rgb, [12, 34, 56]);
        assert_eq!(
            mappings[i].uv,
            [a, b, c].map(|p| glam::Vec2::new(p.x / 2., 1. - p.y / 2.))
        );
    }
    Ok(())
}

#[test]
fn stalled_ear_clipping_replaces_partial_output_with_one_fan() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let obj = dir.path().join("crossed.obj");
    // Two ears can be clipped before the remaining ring stalls.
    fs::write(
        &obj,
        "v 0 0 0\nv 2 0 0\nv 1 -1 0\nv 3 2 0\nv -1 1 0\nv 1 3 0\nf 1 2 3 4 5 6\n",
    )?;
    let mesh = load(&obj)?;
    assert_eq!(mesh.tris.len(), 4);
    assert!(mesh.tris.iter().all(|t| t[0] == glam::Vec3::ZERO));
    assert!(mesh.tris.windows(2).all(|pair| pair[0][2] == pair[1][1]));
    Ok(())
}

#[test]
fn collapsed_faces_are_skipped_but_tiny_triangles_survive() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let obj = dir.path().join("tiny.obj");
    let collapsed = "v 0 0 0\nv 1 0 0\nv 2 0 0\nf 1 1 2\nf 1 2 3\n";
    fs::write(&obj, collapsed)?;
    let error = load(&obj).err().expect("empty mesh must fail");
    assert!(error.to_string().contains("no usable triangles"));
    fs::write(&obj, format!("{collapsed}v 0 0.00000001 0\nf 1 2 4\n"))?;
    let mesh = load(&obj)?;
    assert_eq!(mesh.tris.len(), 1);
    assert_eq!(mesh.tris[0][2].y, 1e-8);
    Ok(())
}
