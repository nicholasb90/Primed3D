use glam::{Mat4, Vec3, Vec4};
use primed_core::*;
use std::sync::Arc;
fn corner() -> Mesh {
    Mesh::new(
        vec![
            [Vec3::ZERO, Vec3::X, Vec3::Y],
            [Vec3::X, Vec3::ONE - Vec3::Z, Vec3::Y],
            [Vec3::ZERO, Vec3::Z, Vec3::X],
            [Vec3::Z, Vec3::Z + Vec3::X, Vec3::Z + Vec3::Y],
        ],
        vec![Face::new(None); 4],
    )
    .unwrap()
}
#[test]
fn brush_and_fill_distinguish_topology() {
    let mut m = corner();
    let p = center(m.tris[0]);
    assert_eq!(m.query(0, Brush::Connected).len(), 3);
    assert_eq!(m.query(0, Brush::Angle(45.)).len(), 2);
    assert_eq!(m.query(0, Brush::Surface(p, 2.)).len(), 3);
    assert_eq!(m.query(0, Brush::Sphere(p, 2.)).len(), 4);
    m.faces[1] = Face::new(Some([0; 3]));
    assert_eq!(m.query(0, Brush::Connected).len(), 2);
    assert_eq!(m.pick(p + Vec3::Z * 2., -Vec3::Z).unwrap().0, 3);
}
#[test]
fn history_boundaries_and_rollback() {
    let mut m = corner();
    let mut h = History::default();
    for i in 0..41u8 {
        let col = Face::new(Some([i; 3]));
        h.edit(&mut m, 0, col).unwrap();
        h.edit(&mut m, 1, col).unwrap();
        h.commit();
    }
    for _ in 0..40 {
        h.step(&mut m, false).unwrap()
    }
    assert_eq!(m.faces[0].rgb, [0; 3]);
    assert!(!h.can_undo());
    h.step(&mut m, true).unwrap();
    assert_eq!(m.faces[1].rgb, [1; 3]);
    h.edit(&mut m, 1, Face::new(None)).unwrap();
    h.cancel(&mut m);
    assert_eq!(m.faces[1].rgb, [1; 3]);
    assert!(h.can_redo());
}
#[test]
fn selected_gradient_and_transform() {
    let mut m = corner();
    let mut h = History::default();
    m.faces[0].selected = 1;
    m.faces[1].selected = 1;
    h.gradient(&mut m, Vec3::X, [[0; 3], [255; 3]], 64, 0.5, 1)
        .unwrap();
    assert_eq!(m.faces[0].rgb, [0; 3]);
    assert_eq!(m.faces[1].rgb, [255; 3]);
    assert!(!m.faces[2].painted);
    h.step(&mut m, false).unwrap();
    assert_eq!(m.faces[1].selected, 1);
    m.transform(2., Some(2)).unwrap();
    assert!(normal(m.tris[2]).dot(-Vec3::Z) > 0.999);
    assert!((m.size().max_element() - 2.).abs() < 0.0001);
    assert_eq!(m.bounds().0.z, 0.);
}
#[test]
fn projected_alpha_history_and_scaling() {
    let mut m = corner();
    let mut h = History::default();
    let p = Arc::new(Projection {
        width: 2,
        height: 1,
        image: Arc::from([255, 0, 0, 255, 0, 255, 0, 0]),
        matrix: Mat4::IDENTITY,
    });
    assert_eq!(p.sample(Vec3::ZERO), Some([255, 0, 0]));
    assert_eq!(p.sample(Vec3::X * 0.7), None);
    h.project(&mut m, p, Vec3::Z * 2., 0).unwrap();
    assert!(m.faces[0].photo);
    h.step(&mut m, false).unwrap();
    assert!(m.photo.is_none());
    h.step(&mut m, true).unwrap();
    assert!(m.photo.is_some());
    m.transform(2., None).unwrap();
    h.invalidate_projection();
    assert!(m.photo.is_none());
    assert_eq!(m.faces[0].rgb, [255, 0, 0]);
}

#[test]
fn xray_projection_reaches_back_faces_and_respects_the_image_and_selection() -> anyhow::Result<()> {
    let triangle = |x, z| {
        let a = Vec3::new(x, 0.15, z);
        [a, a + Vec3::X * 0.12, a + Vec3::Y * 0.12]
    };
    let [a, b, c] = triangle(0.15, 0.);
    let mut mesh = Mesh::new(
        vec![
            triangle(0.15, 1.), // Front surface.
            [a, c, b],          // Opposite-facing surface behind it.
            triangle(1.6, 0.),  // Transparent half of the photo.
            triangle(3.5, 0.),  // Outside the image.
            triangle(0.15, 4.), // Behind the camera.
        ],
        vec![Face::new(None); 5],
    )?;
    let photo = Arc::new(Projection {
        width: 2,
        height: 1,
        image: Arc::from([255, 0, 0, 255, 0, 255, 0, 0]),
        matrix: Mat4::from_cols(
            Vec4::X,
            Vec4::Y,
            Vec4::new(0., 0., 1., -1.),
            Vec4::new(0., 0., 0., 3.),
        ),
    });
    let eye = Vec3::Z * 3.;
    let painted = |m: &Mesh| m.faces.iter().map(|f| f.photo).collect::<Vec<_>>();
    let mut history = History::default();
    history.project(&mut mesh, photo.clone(), eye, 0)?;
    assert_eq!(painted(&mesh), [true, false, false, false, false]);
    history.step(&mut mesh, false)?;

    history.project_with_mode(&mut mesh, photo.clone(), eye, 0, ProjectionMode::XRay)?;
    assert_eq!(painted(&mesh), [true, true, false, false, false]);
    assert_eq!(mesh.faces[1].print, [255, 0, 0]);
    history.step(&mut mesh, false)?;
    assert_eq!(painted(&mesh), [false; 5]);
    history.step(&mut mesh, true)?;
    assert_eq!(painted(&mesh), [true, true, false, false, false]);
    history.step(&mut mesh, false)?;

    mesh.faces[1].selected = 2;
    history.project_with_mode(&mut mesh, photo, eye, 2, ProjectionMode::XRay)?;
    assert_eq!(painted(&mesh), [false, true, false, false, false]);
    assert_eq!(mesh.faces[1].selected, 0);
    history.step(&mut mesh, false)?;
    assert_eq!(mesh.faces[1].selected, 2);
    Ok(())
}

#[test]
fn failed_projection_and_invalid_scale_preserve_state() {
    let mut mesh = corner();
    let mut history = History::default();
    let f = mesh.faces[1].paint([51, 100, 249]);
    history.edit(&mut mesh, 1, f).unwrap();
    history.commit();
    let snapshot = mesh.faces.clone();
    let p = Projection {
        image: Arc::from([0u8; 4]),
        width: 1,
        height: 1,
        matrix: Mat4::IDENTITY,
    };
    assert!(
        history
            .project(&mut mesh, Arc::new(p), Vec3::Z * 3., 0)
            .is_err()
    );
    assert_eq!(snapshot, mesh.faces);
    assert!(mesh.transform(f32::INFINITY, None).is_err());
    assert_eq!(mesh.size(), Vec3::ONE);
    assert!(history.can_undo());
}
#[test]
fn scaled_bounds_and_spatial_index_agree() {
    let mut m = corner();
    m.transform(3., None).unwrap();
    assert_eq!(m.size(), Vec3::splat(3.));
    let c = center(m.tris[3]);
    assert_eq!(m.pick(c + Vec3::Z * 8., -Vec3::Z).unwrap().0, 3);
    assert_eq!(m.query(3, Brush::Sphere(c, 0.01)), vec![3]);
}
