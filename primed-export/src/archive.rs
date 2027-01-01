use super::*;
use zip::{ZipWriter, write::SimpleFileOptions};

pub struct Records {
    pub verts: BufReader<File>,
    pub tris: BufReader<File>,
    pub nv: u32,
    pub nt: u32,
}

fn hex([r, g, b]: Rgb) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}
fn paint(i: u32) -> String {
    let value = 4 * if i <= 2 { i + 1 } else { 7 + (i - 3) * 4 };
    if value == 12 {
        "0C".to_owned()
    } else {
        format!("{value:X}")
    }
}
pub fn write(
    file: &mut (impl Write + Seek),
    mut data: Records,
    name: &str,
    colours: &[Rgb],
    slots: &[u32],
    solid: bool,
    progress: &impl Fn(f32),
) -> Result<()> {
    let mut zip = ZipWriter::new(BufWriter::new(file));
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(1));
    let safe = name
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    zip.start_file("[Content_Types].xml", options)?;
    write!(
        zip,
        r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>"#
    )?;
    zip.start_file("_rels/.rels", options)?;
    write!(
        zip,
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#
    )?;
    // Stay with classic ZIP for ordinary jobs. Reserve ZIP64 header space before a large model.
    let big = data.nv as u64 * 150 + data.nt as u64 * 150 + colours.len() as u64 * 40 + 65536
        >= u32::MAX as u64;
    zip.start_file("3D/3dmodel.model", options.large_file(big))?;
    {
        let mut w = BufWriter::with_capacity(128 * 1024, &mut zip);
        writeln!(
            w,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" xmlns:m="http://schemas.microsoft.com/3dmanufacturing/material/2015/02" xmlns:slic3rpe="http://schemas.slic3r.org/3mf/2017/06">"#
        )?;
        writeln!(
            w,
            r#"<metadata name="slic3rpe:MmPaintingVersion">1</metadata>"#
        )?;
        writeln!(w, r#"<resources><m:colorgroup id="1">"#)?;
        for &c in colours {
            writeln!(w, r#"<m:color color="{}FF"/>"#, hex(c))?;
        }
        writeln!(
            w,
            r#"</m:colorgroup><object id="2" name="{safe}" type="model"><mesh><vertices>"#
        )?;
        for i in 0..data.nv {
            let mut p = [0.; 3];
            for v in &mut p {
                let mut buf = [0; 8];
                data.verts.read_exact(&mut buf)?;
                *v = f64::from_le_bytes(buf);
            }
            let [x, y, z] = p;
            writeln!(w, r#"<vertex x="{x}" y="{y}" z="{z}"/>"#)?;
            if i % 65536 == 0 {
                progress(0.4 * i as f32 / data.nv as f32)
            }
        }
        writeln!(w, "</vertices><triangles>")?;
        let mut attrs = vec![String::new(); colours.len()];
        // The web exporter writes these assignments in Solid Colours too.
        // Slot zero is implicit. Other slots are already mapped to filaments.
        for (i, attr) in attrs.iter_mut().enumerate().skip(1) {
            let c = paint(i as u32);
            *attr = format!(r#" paint_color="{c}" slic3rpe:mmu_segmentation="{c}""#);
        }
        for i in 0..data.nt {
            let mut tri = [0; 4];
            for v in &mut tri {
                let mut buf = [0; 4];
                data.tris.read_exact(&mut buf)?;
                *v = u32::from_le_bytes(buf);
            }
            let [a, b, c, original] = tri;
            let k = slots[original as usize];
            writeln!(
                w,
                r#"<triangle v1="{a}" v2="{b}" v3="{c}" pid="1" p1="{k}"{}/>"#,
                attrs[k as usize]
            )?;
            if i % 65536 == 0 {
                progress(0.4 + 0.59 * i as f32 / data.nt as f32)
            }
        }
        writeln!(
            w,
            r#"</triangles></mesh></object></resources><build><item objectid="2"/></build></model>"#
        )?;
        w.flush()?;
    }
    if !solid {
        let names = colours.iter().copied().map(hex).collect::<Vec<_>>();
        let joined = names.join(";");
        let nozzles = vec!["0.4"; names.len()].join(";");
        zip.start_file("Metadata/Slic3r_PE.config", options)?;
        writeln!(
            zip,
            "; extruder_colour = {joined}\n; filament_colour = {joined}\n; nozzle_diameter = {nozzles}"
        )?;
        zip.start_file("Metadata/Slic3r_PE_model.config", options)?;
        writeln!(
            zip,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<config><object id="2" instances_count="1"><metadata type="object" key="name" value="{safe}"/>
<volume firstid="0" lastid="{}"><metadata type="volume" key="name" value="{safe}"/>
<metadata type="volume" key="volume_type" value="ModelPart"/>
<metadata type="volume" key="matrix" value="1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1"/>
<metadata type="volume" key="extruder" value="0"/></volume></object></config>"#,
            data.nt - 1
        )?;
        zip.start_file("Metadata/project_settings.config", options)?;
        serde_json::to_writer(&mut zip, &serde_json::json!({"filament_colour":names}))?;
    }
    zip.finish()?.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Error, ErrorKind, SeekFrom};
    struct Limited(Cursor<Vec<u8>>);
    impl Seek for Limited {
        fn seek(&mut self, s: SeekFrom) -> std::io::Result<u64> {
            self.0.seek(s)
        }
    }
    impl Write for Limited {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if self.0.position() + buf.len() as u64 > 64 {
                return Err(Error::new(ErrorKind::StorageFull, "simulated full disk"));
            }
            self.0.write(buf)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    #[test]
    fn full_disk_is_reported() {
        let mut sink = Limited(Cursor::new(vec![]));
        let data = Records {
            verts: BufReader::new(tempfile::tempfile().unwrap()),
            tris: BufReader::new(tempfile::tempfile().unwrap()),
            nv: 0,
            nt: 0,
        };
        let err = write(&mut sink, data, "test", &[], &[], true, &|_| {}).unwrap_err();
        assert!(format!("{err:#}").contains("simulated full disk"));
    }
}
