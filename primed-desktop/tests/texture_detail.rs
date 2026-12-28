use glam::Vec3;
use primed_core::{Face, History, Mesh, normal};
use primed_export::{Mode, Settings, process};
use std::collections::{HashMap, HashSet};
use std::fs;

const SELECTED: u8 = 4;

fn edge_counts(mesh: &Mesh) -> HashMap<([u32; 3], [u32; 3]), usize> {
    let key = |p: Vec3| p.to_array().map(|v| if v == 0. { 0 } else { v.to_bits() });
    let mut counts = HashMap::new();
    for &tri in &mesh.tris {
        assert_ne!(normal(tri), Vec3::ZERO);
        for edge in 0..3 {
            let a = key(tri[edge]);
            let b = key(tri[(edge + 1) % 3]);
            *counts.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    }
    counts
}

#[test]
fn whole_mesh_and_selected_detail_keep_edges_closed() -> anyhow::Result<()> {
    let mut m = Mesh::new(
        vec![
            [Vec3::ZERO, Vec3::Y, Vec3::X],
            [Vec3::ZERO, Vec3::X, Vec3::Z],
            [Vec3::ZERO, Vec3::Z, Vec3::Y],
            [Vec3::X, Vec3::Y, Vec3::Z],
        ],
        vec![Face::new(Some([255, 0, 0])); 4],
    )?;
    assert!(m.plan_subdivision(1, Some(SELECTED)).is_err());
    for depth in 1..=4 {
        let expected = 4 * (1usize << (2 * depth));
        let plan = m.plan_subdivision(depth, None)?;
        assert_eq!(plan.triangles, expected);
        let refined = m.subdivide(plan, |_| {})?;
        assert_eq!(refined.tris.len(), expected);
        assert_eq!(refined.bounds(), m.bounds());
        assert!(edge_counts(&refined).values().all(|&n| n == 2));
        assert!(refined.faces.iter().all(|f| f.rgb == [255, 0, 0]));
    }
    m.faces[0].selected = SELECTED;
    let plan = m.plan_subdivision(3, Some(SELECTED))?;
    assert_eq!(plan.triangles, 64 + 3 * (3 + 7));
    let refined = m.subdivide(plan, |_| {})?;
    assert_eq!(refined.bounds(), m.bounds());
    assert!(edge_counts(&refined).values().all(|&n| n == 2));
    assert!(refined.faces.iter().all(|f| f.selected == 0));
    assert_eq!(m.tris.len(), 4);
    Ok(())
}

#[test]
fn textured_obj_refinement_survives_export_and_palette_undo() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let obj = dir.path().join("patch.obj");
    fs::write(
        &obj,
        "\
mtllib patch.mtl
v 0 0 0
v 0.24 0 0
v 0.24 0.24 0
v 0 0.24 0
v 0 0 0.24
v 0.24 0 0.24
v 0.24 0.24 0.24
v 0 0.24 0.24
vt 0 0
vt 1 0
vt 1 1
vt 0 1
usemtl flat
f 4 3 2 1
f 2 3 7 6
f 3 4 8 7
f 4 1 5 8
usemtl stripes
f 5/1 6/2 7/3 8/4
f 1/2 2/1 6/4 5/3
",
    )?;
    fs::write(
        dir.path().join("patch.mtl"),
        "newmtl flat\nKd 0.5 0.5 0.5\nnewmtl stripes\nmap_Kd -clamp on patch.png\n",
    )?;
    let colours = [
        [0, 0, 0],
        [0, 0, 255],
        [0, 255, 0],
        [0, 255, 255],
        [255, 0, 0],
        [255, 0, 255],
        [255, 255, 0],
        [255, 255, 255],
    ];
    image::save_buffer(
        dir.path().join("patch.png"),
        colours.as_flattened(),
        8,
        1,
        image::ColorType::Rgb8,
    )?;
    let mut base = primed_io::load(&obj)?;
    let idx = base
        .tris
        .iter()
        .position(|t| t.iter().all(|v| v.z == 0.24))
        .unwrap();
    base.faces[idx].selected = SELECTED;
    // Keep an already painted face on the adjacent UV island intact.
    let painted_idx = base
        .tris
        .iter()
        .position(|t| t.iter().all(|v| v.y == 0.))
        .unwrap();
    base.faces[painted_idx] = base.faces[painted_idx].paint([144, 72, 24]);
    let solid = Settings {
        mode: Mode::Solid,
        ..Default::default()
    };
    let before = process(&base, "patch", &solid, |_| {})?;
    let options = base.plan_subdivision(3, Some(SELECTED))?;
    let mut refined = base.subdivide(options, |_| {})?;
    assert_eq!(refined.bounds(), base.bounds());
    assert!(edge_counts(&refined).values().all(|&n| n == 2));
    let live = refined.textures.as_ref().unwrap();
    assert!(std::sync::Arc::ptr_eq(
        &live.maps,
        &base.textures.as_ref().unwrap().maps
    ));
    assert!(
        refined
            .faces
            .iter()
            .any(|f| !f.textured && f.rgb == [144, 72, 24])
    );

    let after = process(&refined, "patch", &solid, |_| {})?;
    assert!(
        after.counts.len() > before.counts.len(),
        "refined faces should resolve more PNG stripes"
    );
    let exported = dir.path().join("refined.3mf");
    after.save(&exported)?;
    let reopened = primed_io::load(&exported)?;
    assert!(edge_counts(&reopened).values().all(|&n| n == 2));

    let dithered = process(
        &refined,
        "patch",
        &Settings {
            mode: Mode::Wkcmy,
            ..Default::default()
        },
        |_| {},
    )?;
    let dithered_path = dir.path().join("refined-dithered.3mf");
    dithered.save(&dithered_path)?;
    assert!(
        edge_counts(&primed_io::load(&dithered_path)?)
            .values()
            .all(|&n| n == 2)
    );

    let original_faces = refined.faces.clone();
    let map_before = refined.textures.clone().unwrap();
    let five_colour_export = Settings {
        palette: 5,
        ..solid.clone()
    };
    let exported = process(&refined, "patch", &five_colour_export, |_| {})?;
    assert_eq!(exported.counts.iter().filter(|&&n| n > 0).count(), 5);
    assert_eq!(refined.faces, original_faces);

    let edit = refined.reduce_colours(5, |_| {})?;
    let mut history = History::default();
    assert!(history.apply_reduction(&mut refined, edit)?);
    let applied: HashSet<_> = refined.faces.iter().map(|f| f.print).collect();
    assert_eq!(applied.len(), 5);
    assert!(refined.faces.iter().all(|f| !f.textured));
    assert!(std::sync::Arc::ptr_eq(
        &map_before,
        refined.textures.as_ref().unwrap()
    ));
    let reduced = process(&refined, "patch", &solid, |_| {})?;
    assert_eq!(reduced.counts.len(), 5);
    history.step(&mut refined, false)?;
    assert_eq!(refined.faces, original_faces);
    history.step(&mut refined, true)?;
    assert_eq!(
        refined
            .faces
            .iter()
            .map(|f| f.print)
            .collect::<HashSet<_>>(),
        applied
    );
    Ok(())
}
