#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Noise {
    salt: u32,
}

const DIRS2: [(f32, f32); 8] = [
    (1.0, 0.0),
    (-1.0, 0.0),
    (0.0, 1.0),
    (0.0, -1.0),
    (0.707, 0.707),
    (-0.707, 0.707),
    (0.707, -0.707),
    (-0.707, -0.707),
];

const DIRS3: [(f32, f32, f32); 12] = [
    (1.0, 1.0, 0.0),
    (-1.0, 1.0, 0.0),
    (1.0, -1.0, 0.0),
    (-1.0, -1.0, 0.0),
    (1.0, 0.0, 1.0),
    (-1.0, 0.0, 1.0),
    (1.0, 0.0, -1.0),
    (-1.0, 0.0, -1.0),
    (0.0, 1.0, 1.0),
    (0.0, -1.0, 1.0),
    (0.0, 1.0, -1.0),
    (0.0, -1.0, -1.0),
];

pub fn mix(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^ (h >> 16)
}

fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl Noise {
    pub fn new(salt: u32, layer: u32) -> Self {
        Self {
            salt: mix(salt ^ layer.wrapping_mul(0x9E37_79B1).wrapping_add(0x1234_5678)),
        }
    }

    fn corner(&self, x: i32, y: i32, z: i32) -> u32 {
        mix((x as u32).wrapping_mul(0x8DA6_B343)
            ^ (y as u32).wrapping_mul(0xD816_3841)
            ^ (z as u32).wrapping_mul(0xCB1A_B31F)
            ^ self.salt)
    }

    pub fn d2(&self, x: f32, z: f32) -> f32 {
        let xf = x.floor();
        let zf = z.floor();
        let (xi, zi) = (xf as i32, zf as i32);
        let (fx, fz) = (x - xf, z - zf);
        let dot = |dx: i32, dz: i32| {
            let (gx, gz) = DIRS2[(self.corner(xi + dx, 0, zi + dz) & 7) as usize];
            gx * (fx - dx as f32) + gz * (fz - dz as f32)
        };
        let (u, v) = (fade(fx), fade(fz));
        lerp(
            lerp(dot(0, 0), dot(1, 0), u),
            lerp(dot(0, 1), dot(1, 1), u),
            v,
        ) * 1.4
    }

    pub fn d3(&self, x: f32, y: f32, z: f32) -> f32 {
        let xf = x.floor();
        let yf = y.floor();
        let zf = z.floor();
        let (xi, yi, zi) = (xf as i32, yf as i32, zf as i32);
        let (fx, fy, fz) = (x - xf, y - yf, z - zf);
        let dot = |dx: i32, dy: i32, dz: i32| {
            let (gx, gy, gz) = DIRS3[(self.corner(xi + dx, yi + dy, zi + dz) % 12) as usize];
            gx * (fx - dx as f32) + gy * (fy - dy as f32) + gz * (fz - dz as f32)
        };
        let (u, v, w) = (fade(fx), fade(fy), fade(fz));
        let x00 = lerp(dot(0, 0, 0), dot(1, 0, 0), u);
        let x10 = lerp(dot(0, 1, 0), dot(1, 1, 0), u);
        let x01 = lerp(dot(0, 0, 1), dot(1, 0, 1), u);
        let x11 = lerp(dot(0, 1, 1), dot(1, 1, 1), u);
        lerp(lerp(x00, x10, v), lerp(x01, x11, v), w)
    }

    pub fn fbm2(&self, x: f32, z: f32, octaves: u32) -> f32 {
        let (mut amp, mut freq, mut sum, mut norm) = (1.0, 1.0, 0.0, 0.0);
        for octave in 0..octaves {
            let shift = 17.31 * octave as f32;
            sum += self.d2(x * freq + shift, z * freq - shift) * amp;
            norm += amp;
            amp *= 0.5;
            freq *= 2.0;
        }
        sum / norm
    }

    pub fn fbm3(&self, x: f32, y: f32, z: f32, octaves: u32) -> f32 {
        let (mut amp, mut freq, mut sum, mut norm) = (1.0, 1.0, 0.0, 0.0);
        for octave in 0..octaves {
            let shift = 13.7 * octave as f32;
            sum += self.d3(x * freq + shift, y * freq, z * freq - shift) * amp;
            norm += amp;
            amp *= 0.5;
            freq *= 2.0;
        }
        sum / norm
    }
}

#[derive(Debug, Clone)]
pub struct Rng(u64);

const RNG_STEP: u64 = 0x9E37_79B9_7F4A_7C15;

impl Rng {
    pub fn at(salt: u32, x: i32, z: i32, layer: u32) -> Self {
        let a = u64::from(mix(salt ^ layer.wrapping_mul(0x9E37_79B1)));
        let b = u64::from(mix((x as u32).wrapping_mul(0x85EB_CA77)
            ^ (z as u32).wrapping_mul(0xC2B2_AE3D)
            ^ layer));
        let mut rng = Self((a << 32) | b);
        rng.next_u32();
        rng
    }

    pub fn new(seed: u64) -> Self {
        let mut rng = Self(seed ^ 0x9E37_79B9_7F4A_7C15);
        rng.next_u32();
        rng
    }

    // Leaves the generator where `draws` calls of `next_u32` would.
    pub fn skip(&mut self, draws: u64) {
        self.0 = self.0.wrapping_add(RNG_STEP.wrapping_mul(draws));
    }

    pub fn next_u32(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(RNG_STEP);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) as u32
    }

    pub fn below(&mut self, n: u32) -> u32 {
        if n <= 1 {
            return 0;
        }
        ((u64::from(self.next_u32()) * u64::from(n)) >> 32) as u32
    }

    pub fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + self.below((hi - lo).max(1) as u32) as i32
    }

    pub fn unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / 16_777_216.0
    }

    pub fn one_in(&mut self, n: u32) -> bool {
        self.below(n) == 0
    }
}

#[cfg(test)]
mod tests {
    use super::Rng;

    #[test]
    fn skipping_matches_drawing() {
        let mut drawn = Rng::new(9);
        let mut skipped = drawn.clone();
        for _ in 0..137 {
            drawn.next_u32();
        }
        skipped.skip(137);
        assert_eq!(drawn.next_u32(), skipped.next_u32());
    }
}
