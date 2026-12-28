//! Generate a closed, coloured torus, optionally dense enough to exceed the web atlas.
use glam::Vec3;
use std::{
    f32::consts::TAU,
    fs::File,
    io::{BufWriter, Write},
};
fn main() -> std::io::Result<()> {
    let n = std::env::args()
        .nth(1)
        .unwrap_or("128".to_string())
        .parse::<u32>()
        .unwrap();
    let m = n / 2;
    let mut file = BufWriter::new(File::create(format!("target/torus-{n}.stl"))?);
    file.write_all(&[0; 80])?;
    file.write_all(&(2 * n * m).to_le_bytes())?;
    let vertex = |i: u32, j: u32| {
        let a = TAU * (i % n) as f32 / n as f32;
        let b = TAU * (j % m) as f32 / m as f32;
        let r = 36. + 13. * b.cos();
        Vec3::new(r * a.cos(), r * a.sin(), 13. + 13. * b.sin())
    };
    for i in 0..n {
        for j in 0..m {
            let a = vertex(i, j);
            let b = vertex(i + 1, j);
            let c = vertex(i + 1, j + 1);
            let d = vertex(i, j + 1);
            let colour =
                [0x83ffu16, 0xfc1f, 0xffe0, 0xffff][((4 * i / n + 4 * j / m) % 4) as usize];
            for tri in [[a, b, c], [a, c, d]] {
                file.write_all(&[0; 12])?;
                for p in tri {
                    for v in p.to_array() {
                        file.write_all(&v.to_le_bytes())?
                    }
                }
                file.write_all(&colour.to_le_bytes())?;
            }
        }
    }
    file.flush()
}
