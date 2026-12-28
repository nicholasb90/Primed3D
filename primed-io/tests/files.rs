use primed_io::{read_3mf, read_stl};
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};
#[test]
fn ascii_binary_and_invalid_stl() {
    let text=b"solid cube\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid";
    let m = read_stl(Cursor::new(text)).unwrap();
    assert_eq!(m.tris.len(), 1);
    assert!(read_stl(Cursor::new(b"solid\nvertex 1 0 0")).is_err());
    let mut binary = vec![0; 134];
    binary[80] = 1;
    binary[132..].copy_from_slice(&0xfc00u16.to_le_bytes());
    let m = read_stl(Cursor::new(&binary)).unwrap();
    assert_eq!(m.faces[0].rgb, [255, 0, 0]);
    binary.truncate(123);
    assert!(read_stl(Cursor::new(binary)).is_err());
}
fn archive(entries: &[(&str, &str)]) -> Cursor<Vec<u8>> {
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    for &(name, body) in entries {
        w.start_file(name, SimpleFileOptions::default()).unwrap();
        w.write_all(body.as_bytes()).unwrap();
    }
    w.finish().unwrap()
}
#[test]
fn components_colours_and_modifiers() {
    let root = r#"<model><resources><object id="1"><components>
      <component p:path="/3D/Objects/p.model" objectid="4" transform="1 0 0 0 1 0 0 0 1 2 3 4"/>
      <component p:path="/3D/Objects/p.model" objectid="5"/></components></object></resources>
      <build><item objectid="1" transform="1 0 0 0 1 0 0 0 1 1 1 1"/></build></model>"#;
    let part = r#"<model><object id="4"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices><triangles><triangle v1="0" v2="1" v3="2" paint_color="8"/><triangle v1="2" v2="1" v3="0"/></triangles></mesh></object><object id="5"><triangle v1="0" v2="1" v3="2"/></object></model>"#;
    let config = r#"<config><object id="1"><part id="4" subtype="normal_part"><metadata key="extruder" value="3"/></part><part id="5" subtype="modifier"/></object></config>"#;
    let project = r##"{"filament_colour":["#00FF00","#FF0000","#0000FF"]}"##;
    let m = read_3mf(archive(&[
        ("3D/3dmodel.model", root),
        ("3D/Objects/p.model", part),
        ("Metadata/model_settings.config", config),
        ("Metadata/project_settings.config", project),
    ]))
    .unwrap();
    assert_eq!(m.tris.len(), 2);
    assert_eq!(m.tris[0][0].to_array(), [3., 4., 5.]);
    assert_eq!(m.faces[0].rgb, [255, 0, 0]);
    assert_eq!(m.faces[1].rgb, [0, 0, 255]);
}
#[test]
fn missing_or_cyclic_components_fail() {
    for id in [1, 2] {
        let body = format!(
            r#"<model><object id="1"><component objectid="{id}"/></object><build><item objectid="1"/></build></model>"#
        );
        assert!(read_3mf(archive(&[("3D/3dmodel.model", &body)])).is_err());
    }
}
