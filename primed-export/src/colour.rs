use super::*;
pub use primed_core::cluster_colours as solid;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Cmy,
    Wcmy,
    Kcmy,
    Wkcmy,
    Dual,
    Solid,
}
impl Mode {
    pub const ALL: [Self; 6] = [
        Self::Cmy,
        Self::Wcmy,
        Self::Kcmy,
        Self::Wkcmy,
        Self::Dual,
        Self::Solid,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Cmy => "CMY",
            Self::Wcmy => "WCMY",
            Self::Kcmy => "KCMY",
            Self::Wkcmy => "WKCMY",
            Self::Dual => "2C",
            Self::Solid => "SOLID",
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
pub struct Settings {
    pub mode: Mode,
    pub colours: [Rgb; 5],
    pub dual: [Rgb; 2],
    pub palette: usize,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Cmy,
            colours: [
                [255; 3],
                [0; 3],
                [0, 255, 255],
                [255, 0, 255],
                [255, 255, 0],
            ],
            dual: [[255; 3], [0; 3]],
            palette: 0,
        }
    }
}
impl Settings {
    pub fn channels(&self) -> Vec<Rgb> {
        let [w, k, c, m, y] = self.colours;
        match self.mode {
            Mode::Cmy => vec![c, m, y],
            Mode::Wcmy => vec![w, c, m, y],
            Mode::Kcmy => vec![k, c, m, y],
            Mode::Wkcmy => self.colours.to_vec(),
            Mode::Dual => self.dual.to_vec(),
            Mode::Solid => vec![],
        }
    }
    fn ratios(&self, col: Rgb) -> [f64; 5] {
        let [c, m, y] = col.map(|v| 1. - v as f64 / 255.);
        let min = c.min(m).min(y);
        let max = c.max(m).max(y);
        let w = 1. - max;
        let scale = 1. - (max - min) * 0.7;
        match self.mode {
            Mode::Cmy => [c, m, y, 0., 0.],
            Mode::Wcmy => [
                w,
                c - min + min / 3.,
                m - min + min / 3.,
                y - min + min / 3.,
                0.,
            ],
            Mode::Kcmy => {
                let k = min * (scale * ((min - 0.35) / 0.65).max(0.));
                [k, c - k, m - k, y - k, 0.]
            }
            Mode::Wkcmy => {
                let k = min * scale;
                [w, k, c - k, m - k, y - k]
            }
            Mode::Dual => {
                let [a, b] = self.dual.map(|c| DVec3::from_array(c.map(f64::from)));
                let p = DVec3::from_array(col.map(f64::from));
                let d = b - a;
                let t = if d.length_squared() < 1. {
                    0.5
                } else {
                    ((p - a).dot(d) / d.length_squared()).clamp(0., 1.)
                };
                [1. - t, t, 0., 0., 0.]
            }
            Mode::Solid => unreachable!(),
        }
    }
}
struct Sequence {
    frac: [f64; 5],
    placed: [u64; 5],
    next: usize,
    samples: Vec<u8>,
    last: u8,
}
pub struct Dither<'a> {
    opt: &'a Settings,
    n: usize,
    cache: HashMap<Rgb, Sequence>,
    bytes: usize,
}
impl<'a> Dither<'a> {
    pub fn new(opt: &'a Settings) -> Self {
        Self {
            opt,
            n: opt.channels().len(),
            cache: HashMap::new(),
            bytes: 0,
        }
    }
    pub fn material(&mut self, c: Rgb, layer: usize) -> u32 {
        // Cap sequence storage independently of the height and colour count.
        if self.bytes > 32 * 1024 * 1024 {
            self.cache.clear();
            self.bytes = 0
        }
        let seq = self.cache.entry(c).or_insert_with(|| {
            let f = self.opt.ratios(c);
            let sum = f.iter().sum::<f64>();
            Sequence {
                frac: f.map(|v| if sum < 0.001 { 0. } else { v.max(0.) / sum }),
                placed: [0; 5],
                samples: vec![],
                next: 0,
                last: 0,
            }
        });
        if let Some(&v) = seq.samples.get(layer) {
            return v as u32;
        }
        if layer + 1 < seq.next {
            seq.next = 0;
            seq.placed = [0; 5];
        }
        while seq.next <= layer {
            let li = seq.next;
            let mut best = f64::NEG_INFINITY;
            let mut ch = self.n.saturating_sub(3) + li % 3;
            for i in 0..self.n {
                if seq.frac[i] < 0.001 {
                    continue;
                }
                let d = seq.frac[i] * (li + 1) as f64 - seq.placed[i] as f64
                    + i as f64 * 1e-6
                    + if li % self.n == i { 1e-7 } else { 0. };
                if d > best {
                    ch = i;
                    best = d
                }
            }
            seq.placed[ch] += 1;
            seq.last = ch as u8;
            seq.next += 1;
            if li == seq.samples.len() && li < 65536 {
                seq.samples.push(seq.last);
                self.bytes += 1;
            }
        }
        seq.last as u32
    }
}
