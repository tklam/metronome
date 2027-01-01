//! The little linear algebra the bird needs. Column vectors, right-handed, y up.

use std::ops::{Add, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct V3(pub f32, pub f32, pub f32);

pub const fn v(x: f32, y: f32, z: f32) -> V3 {
    V3(x, y, z)
}
impl Add for V3 {
    type Output = V3;
    fn add(self, o: V3) -> V3 {
        v(self.0 + o.0, self.1 + o.1, self.2 + o.2)
    }
}
impl Sub for V3 {
    type Output = V3;
    fn sub(self, o: V3) -> V3 {
        v(self.0 - o.0, self.1 - o.1, self.2 - o.2)
    }
}
impl Mul<f32> for V3 {
    type Output = V3;
    fn mul(self, k: f32) -> V3 {
        v(self.0 * k, self.1 * k, self.2 * k)
    }
}
impl Neg for V3 {
    type Output = V3;
    fn neg(self) -> V3 {
        self * -1.0
    }
}
impl V3 {
    pub fn dot(self, o: V3) -> f32 {
        self.0 * o.0 + self.1 * o.1 + self.2 * o.2
    }
    pub fn cross(self, o: V3) -> V3 {
        v(self.1 * o.2 - self.2 * o.1, self.2 * o.0 - self.0 * o.2, self.0 * o.1 - self.1 * o.0)
    }
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn norm(self) -> V3 {
        self * (1.0 / self.len().max(1e-9))
    }
    /// The part of `self` perpendicular to unit vector `n`, normalised.
    pub fn perp(self, n: V3) -> V3 {
        (self - n * self.dot(n)).norm()
    }
    pub fn mirror(self, side: f32) -> V3 {
        v(self.0 * side, self.1, self.2)
    }
    pub fn mix(self, o: V3, t: f32) -> V3 {
        self + (o - self) * t
    }
}

pub fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Affine transform: three basis columns and a translation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct M(pub [V3; 4]);

impl M {
    pub const ID: M = M([v(1.0, 0.0, 0.0), v(0.0, 1.0, 0.0), v(0.0, 0.0, 1.0), v(0.0, 0.0, 0.0)]);

    pub fn at(t: V3) -> M {
        let mut m = M::ID;
        m.0[3] = t;
        m
    }
    pub fn axis(a: V3, ang: f32) -> M {
        let (s, c) = ang.sin_cos();
        let r = |p: V3| p * c + a.cross(p) * s + a * (a.dot(p) * (1.0 - c));
        M([r(v(1.0, 0.0, 0.0)), r(v(0.0, 1.0, 0.0)), r(v(0.0, 0.0, 1.0)), v(0.0, 0.0, 0.0)])
    }
    /// Lean forward (x), lean towards +x (z), turn towards +x (y).
    pub fn euler(pitch: f32, roll: f32, yaw: f32) -> M {
        M::axis(v(0.0, 1.0, 0.0), yaw) * M::axis(v(0.0, 0.0, 1.0), -roll) * M::axis(v(1.0, 0.0, 0.0), pitch)
    }
    /// The shortest rotation taking unit vector `a` to unit vector `b`.
    pub fn from_to(a: V3, b: V3) -> M {
        let c = a.cross(b);
        let s = c.len();
        if s < 1e-6 {
            return M::ID;
        }
        M::axis(c * (1.0 / s), s.atan2(a.dot(b)))
    }
    pub fn scale(s: V3) -> M {
        M([v(s.0, 0.0, 0.0), v(0.0, s.1, 0.0), v(0.0, 0.0, s.2), v(0.0, 0.0, 0.0)])
    }
    pub fn dir(&self, p: V3) -> V3 {
        self.0[0] * p.0 + self.0[1] * p.1 + self.0[2] * p.2
    }
    pub fn point(&self, p: V3) -> V3 {
        self.dir(p) + self.0[3]
    }
}
impl Mul for M {
    type Output = M;
    fn mul(self, o: M) -> M {
        M([self.dir(o.0[0]), self.dir(o.0[1]), self.dir(o.0[2]), self.point(o.0[3])])
    }
}

/// Column-major 4x4, only for projection.
pub type M4 = [f32; 16];

pub fn mul4(a: &M4, b: &M4) -> M4 {
    let mut r = [0.0; 16];
    for c in 0..4 {
        for i in 0..4 {
            r[c * 4 + i] = (0..4).map(|k| a[k * 4 + i] * b[c * 4 + k]).sum();
        }
    }
    r
}
pub fn perspective(fov: f32, aspect: f32, n: f32, f: f32) -> M4 {
    let t = 1.0 / (fov / 2.0).tan();
    [t / aspect, 0., 0., 0., 0., t, 0., 0., 0., 0., (f + n) / (n - f), -1., 0., 0., 2. * f * n / (n - f), 0.]
}
pub fn ortho(r: f32, n: f32, f: f32) -> M4 {
    [1. / r, 0., 0., 0., 0., 1. / r, 0., 0., 0., 0., 2. / (n - f), 0., 0., 0., (f + n) / (n - f), 1.]
}
pub fn look_at(eye: V3, to: V3) -> M4 {
    let z = (eye - to).norm();
    let x = v(0.0, 1.0, 0.0).cross(z).norm();
    let y = z.cross(x);
    [x.0, y.0, z.0, 0., x.1, y.1, z.1, 0., x.2, y.2, z.2, 0., -x.dot(eye), -y.dot(eye), -z.dot(eye), 1.]
}
