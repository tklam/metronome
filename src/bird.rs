//! Builds the parrotlet: a sculpted body held as a distance field, thousands of
//! contour feathers laid over it, flight and tail feathers, beak, eyes, feet and
//! the branch. Every vertex carries four bone weights.

use crate::math::*;
use crate::rig::*;

/// position 3, normal 3, colour 3, uv 2, material 1, length 1, bones 4, weights 4
pub const STRIDE: usize = 21;

pub const FEATHER: f32 = 0.0;
pub const SKIN: f32 = 1.0;
pub const HORN: f32 = 2.0;
pub const EYE: f32 = 3.0;
pub const BARK: f32 = 4.0;
pub const DOWN: f32 = 5.0;

type Weights = [(usize, f32); 4];

#[derive(Default)]
pub struct Mesh {
    pub verts: Vec<f32>,
    pub index: Vec<u32>,
    /// How many indices come before the contour feathers: enough to cast a shadow.
    pub solid: usize,
    /// Full detail, or a lighter build of the same bird for phones.
    fine: bool,
}

struct Rng(u32);
impl Rng {
    fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }
    fn around(&mut self) -> f32 {
        self.f() * 2.0 - 1.0
    }
}

/// sRGB hex to linear light.
fn hex(c: u32) -> V3 {
    let f = |s: u32| (((c >> s) & 255) as f32 / 255.0).powf(2.2);
    v(f(16), f(8), f(0))
}

// ---------------------------------------------------------------- body shape

const HEAD_C: V3 = v(0.0, 1.10, 0.20);

/// Distances to a sculpted body, sampled on a grid. Made by tools/bake_bird.py from a CC0 model.
struct Form {
    size: [usize; 3],
    step: f32,
    lo: V3,
    d: Vec<f32>,
}

thread_local!(static FORM: Form = {
    let b = include_bytes!("body.sdf");
    let int = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as usize;
    let real = |i: usize| f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    Form {
        size: [int(0), int(2), int(4)],
        step: real(6),
        lo: v(real(10), real(14), real(18)),
        d: b[22..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 * 1e-5).collect(),
    }
});

impl Form {
    /// Cubic B-spline interpolation, so that the surface and its normals are smooth at any density.
    fn at(&self, p: V3) -> f32 {
        let q = (v(p.0.abs(), p.1, p.2) - self.lo) * (1.0 / self.step);
        let axis = |x: f32, n: usize| {
            let x = x.clamp(1.0, n as f32 - 2.001);
            let (i, f) = (x as usize, x.fract());
            let g = 1.0 - f;
            (i - 1, [g * g * g / 6.0, (4.0 - 6.0 * f * f + 3.0 * f * f * f) / 6.0, (4.0 - 6.0 * g * g + 3.0 * g * g * g) / 6.0, f * f * f / 6.0])
        };
        let ((i, wx), (j, wy), (k, wz)) = (axis(q.0, self.size[0]), axis(q.1, self.size[1]), axis(q.2, self.size[2]));
        let mut sum = 0.0;
        for (c, wz) in wz.iter().enumerate() {
            for (b, wy) in wy.iter().enumerate() {
                let row = ((k + c) * self.size[1] + j + b) * self.size[0] + i;
                let line: f32 = self.d[row..row + 4].iter().zip(&wx).map(|(d, w)| d * w).sum();
                sum += line * wy * wz;
            }
        }
        // Beyond the grid, add the distance back to it.
        let hi = self.lo + v(self.size[0] as f32, self.size[1] as f32, self.size[2] as f32) * self.step;
        let out = v((p.0.abs() - hi.0).max(0.0), (p.1 - hi.1).max(self.lo.1 - p.1).max(0.0), (p.2 - hi.2).max(self.lo.2 - p.2).max(0.0));
        sum + out.len()
    }
}

/// Distance to the plumage surface. Symmetric in x.
pub fn body(p: V3) -> f32 {
    FORM.with(|f| f.at(p))
}
fn grad(p: V3) -> V3 {
    let e = 0.004;
    v(
        body(p + v(e, 0., 0.)) - body(p - v(e, 0., 0.)),
        body(p + v(0., e, 0.)) - body(p - v(0., e, 0.)),
        body(p + v(0., 0., e)) - body(p - v(0., 0., e)),
    )
    .norm()
}
/// Walk from outside towards `from` until the surface is met.
fn surface(from: V3, dir: V3) -> V3 {
    let mut t = 0.8;
    for _ in 0..60 {
        t -= body(from + dir * t) * 0.9;
    }
    from + dir * t
}
fn eye_surface(s: f32) -> V3 {
    surface(HEAD_C, v(0.81, 0.24, 0.54).norm()).mirror(s)
}
const EYE_R0: f32 = 0.042;
pub fn eye_centre(s: f32) -> V3 {
    let p = eye_surface(s);
    p - grad(p) * 0.026
}
const BEAK: V3 = v(0.0, 1.10, 0.47);

/// Smooth skin weights for anything lying on the body.
fn body_weights(p: V3) -> Weights {
    let s = p.1 + 0.18 * (p.2 - 0.1);
    if s > 0.66 {
        // The neck bends over its whole length, so that throat and nape never crease.
        let (neck, head) = (smooth(0.66, 0.96, s), smooth(0.82, 1.05, s));
        return [(CHEST, 1.0 - neck), (NECK, neck * (1.0 - head)), (HEAD, neck * head), (WORLD, 0.0)];
    }
    let (a, b, t) = (PELVIS, CHEST, smooth(0.32, 0.66, s));
    let tail = smooth(-0.34, -0.50, p.2) * smooth(0.34, 0.06, p.1);
    let leg = if p.0 > 0.0 { LEG_L } else { LEG_R };
    let thigh = 0.5 * smooth(0.13, 0.03, (p - v(0.15 * p.0.signum(), 0.13, 0.03)).len());
    let rest = 1.0 - tail - thigh * (1.0 - tail);
    [(a, (1.0 - t) * rest), (b, t * rest), (TAIL, tail), (leg, thigh * (1.0 - tail))]
}

// ---------------------------------------------------------------- plumage colour
// A male "turquoise" Pacific parrotlet: blue-green throughout, brighter on the face,
// paler below, greyer on the back, with cobalt behind the eye, on rump and wing.

fn plumage(p: V3) -> V3 {
    let (face, crown, belly) = (hex(0x429caf), hex(0x378696), hex(0x8dc6cb));
    let (breast, back, cobalt) = (hex(0x64b1bb), hex(0x497e89), hex(0x2a44b0));
    let front = smooth(-0.17, 0.13, p.2 - 0.32 * (p.1 - 0.7));
    let low = belly.mix(breast, smooth(0.20, 0.75, p.1));
    let trunk = back.mix(low, front);
    let head = crown.mix(face, smooth(0.12, 0.36, p.2));
    let mut c = trunk.mix(head, smooth(0.80, 1.00, p.1 + 0.25 * (p.2 - 0.1)));
    let rump = smooth(-0.34, -0.44, p.2) * smooth(0.50, 0.38, p.1) * smooth(0.02, 0.14, p.1 - 0.9 * (p.2 + 0.52));
    c = c.mix(cobalt, rump * 0.9);
    // The streak runs back from the eye and down a little.
    let e = eye_surface(1.0);
    let back = e.2 - p.2;
    let down = p.1 - e.1 + back * 0.22;
    let streak = smooth(0.0, 0.05, back) * smooth(0.22, 0.12, back) * smooth(0.042, 0.018, down.abs());
    if p.0.abs() > 0.1 {
        c = c.mix(cobalt, streak * 0.9);
    }
    c
}

/// Which way feathers lie: back from the beak on the head, then down and back.
fn lie(p: V3, n: V3) -> V3 {
    let from_beak = (p - BEAK).norm();
    let down = v(p.0 * 0.15, -0.82, -0.55);
    from_beak.mix(down, smooth(1.04, 0.82, p.1)).perp(n)
}

// ---------------------------------------------------------------- builder

struct Strip<'a> {
    /// Centre line, root to tip: position, surface normal, half width.
    rows: &'a [(V3, V3, f32)],
    cols: usize,
    /// How far the vane's edges curl away from its normal.
    curl: f32,
    len: f32,
}

impl Mesh {
    fn count(&self) -> u32 {
        (self.verts.len() / STRIDE) as u32
    }
    #[allow(clippy::too_many_arguments)]
    fn vert(&mut self, p: V3, n: V3, c: V3, uv: (f32, f32), mat: f32, len: f32, w: &Weights) {
        self.verts.extend([p.0, p.1, p.2, n.0, n.1, n.2, c.0, c.1, c.2, uv.0, uv.1, mat, len]);
        let sum: f32 = w.iter().map(|x| x.1).sum();
        self.verts.extend(w.iter().map(|x| x.0 as f32));
        self.verts.extend(w.iter().map(|x| x.1 / sum));
    }
    fn grid(&mut self, base: u32, rows: u32, cols: u32) {
        for r in 0..rows - 1 {
            for c in 0..cols - 1 {
                let a = base + r * cols + c;
                self.index.extend([a, a + 1, a + cols, a + 1, a + cols + 1, a + cols]);
            }
        }
    }

    fn feather(&mut self, s: Strip, colour: impl Fn(f32, f32) -> V3, weights: impl Fn(V3) -> Weights) {
        let base = self.count();
        let n_rows = s.rows.len();
        for (i, &(p, n, half)) in s.rows.iter().enumerate() {
            let next = s.rows[(i + 1).min(n_rows - 1)].0;
            let prev = s.rows[i.saturating_sub(1)].0;
            let side = (next - prev).cross(n).norm();
            let t = i as f32 / (n_rows - 1) as f32;
            for c in 0..s.cols {
                let u = c as f32 / (s.cols - 1) as f32 * 2.0 - 1.0;
                let q = p + side * (u * half) - n * (u * u * half * s.curl);
                self.vert(q, (n + side * (u * s.curl * 1.6)).norm(), colour(u, t), (u, t), FEATHER, s.len, &weights(q));
            }
        }
        self.grid(base, n_rows as u32, s.cols as u32);
    }

    /// Sweep an ellipse along a path.
    #[allow(clippy::too_many_arguments)]
    fn tube(
        &mut self,
        path: &[V3],
        radius: impl Fn(f32, f32) -> (f32, f32),
        side: V3,
        cols: usize,
        mat: f32,
        colour: impl Fn(f32, V3) -> V3,
        w: Weights,
    ) {
        let base = self.count();
        let m = path.len();
        for i in 0..m {
            let dir = (path[(i + 1).min(m - 1)] - path[i.saturating_sub(1)]).norm();
            let x = side.perp(dir);
            let y = dir.cross(x);
            let t = i as f32 / (m - 1) as f32;
            for c in 0..=cols {
                let a = c as f32 / cols as f32 * std::f32::consts::TAU;
                let (rx, ry) = radius(t, a);
                let n = (x * (a.cos() / rx.max(1e-4)) + y * (a.sin() / ry.max(1e-4))).norm();
                let p = path[i] + x * (a.cos() * rx) + y * (a.sin() * ry);
                self.vert(p, n, colour(t, p), (a, t), mat, 1.0, &w);
            }
        }
        self.grid(base, m as u32, cols as u32 + 1);
    }

    /// A surface given by a function of t (0 to 1) and a (-1 to 1). `out` says which side is the outside.
    #[allow(clippy::too_many_arguments)]
    fn sheet(
        &mut self,
        rows: usize,
        cols: usize,
        at: impl Fn(f32, f32) -> V3,
        out: impl Fn(f32, V3) -> V3,
        mat: f32,
        colour: impl Fn(f32, f32) -> V3,
        w: Weights,
    ) {
        let base = self.count();
        for i in 0..rows {
            let t = i as f32 / (rows - 1) as f32;
            for j in 0..cols {
                let a = j as f32 / (cols - 1) as f32 * 2.0 - 1.0;
                // Stay off the very ends, where the surface pinches to a point.
                let (tn, an) = (t.clamp(0.01, 0.985), a.clamp(-0.985, 0.985));
                let e = 0.012;
                let n = (at(tn + e, an) - at(tn - e, an)).cross(at(tn, an + e) - at(tn, an - e)).norm();
                let p = at(t, a);
                let n = if n.dot(out(t, p)) < 0.0 { -n } else { n };
                self.vert(p, n, colour(t, a), (a, t), mat, 1.0, &w);
            }
        }
        self.grid(base, rows as u32, cols as u32);
    }

    fn ball(&mut self, c: V3, r: V3, mat: f32, colour: impl Fn(V3) -> V3, w: Weights) {
        let base = self.count();
        let (rows, cols) = if self.fine { (36u32, 52u32) } else { (16, 24) };
        for i in 0..rows {
            let a = i as f32 / (rows - 1) as f32 * std::f32::consts::PI;
            for j in 0..cols {
                let b = j as f32 / (cols - 1) as f32 * std::f32::consts::TAU;
                let d = v(a.sin() * b.cos(), a.cos(), a.sin() * b.sin());
                let n = v(d.0 / r.0, d.1 / r.1, d.2 / r.2).norm();
                self.vert(c + v(d.0 * r.0, d.1 * r.1, d.2 * r.2), n, colour(d), (0.0, 0.0), mat, 1.0, &w);
            }
        }
        self.grid(base, rows, cols);
    }

    /// Surface nets over the distance field: one smooth, evenly spaced skin.
    fn skin(&mut self) -> Vec<[V3; 3]> {
        let h = if self.fine { 0.013 } else { 0.022 };
        let lo = v(-0.50, -0.42, -0.90);
        let cells = |size: f32| (size / h).ceil() as usize;
        let (nx, ny, nz) = (cells(1.014), cells(1.807), cells(1.469));
        let at = |i: usize, j: usize, k: usize| lo + v(i as f32, j as f32, k as f32) * h;
        let id = |i: usize, j: usize, k: usize| (k * ny + j) * nx + i;
        let mut field = vec![0.0; nx * ny * nz];
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    // Sunk a little, so that feathers cover it.
                    field[id(i, j, k)] = body(at(i, j, k)) + 0.006;
                }
            }
        }
        let base = self.count();
        let mut cell = vec![u32::MAX; field.len()];
        let mut points = vec![];
        for k in 0..nz - 1 {
            for j in 0..ny - 1 {
                for i in 0..nx - 1 {
                    let corner = |c: usize| (i + (c & 1), j + (c >> 1 & 1), k + (c >> 2));
                    let (mut sum, mut n) = (v(0., 0., 0.), 0.0);
                    for a in 0..8usize {
                        for bit in [1, 2, 4] {
                            let b = a | bit;
                            if b == a {
                                continue;
                            }
                            let (pa, pb) = (corner(a), corner(b));
                            let (fa, fb) = (field[id(pa.0, pa.1, pa.2)], field[id(pb.0, pb.1, pb.2)]);
                            if (fa < 0.0) != (fb < 0.0) {
                                sum = sum + at(pa.0, pa.1, pa.2).mix(at(pb.0, pb.1, pb.2), fa / (fa - fb));
                                n += 1.0;
                            }
                        }
                    }
                    if n > 0.0 {
                        let p = sum * (1.0 / n);
                        cell[id(i, j, k)] = points.len() as u32;
                        points.push(p);
                        self.vert(p, grad(p), plumage(p) * 0.7, (0.0, 0.0), DOWN, 1.0, &body_weights(p));
                    }
                }
            }
        }
        let mut tris = vec![];
        for k in 1..nz - 1 {
            for j in 1..ny - 1 {
                for i in 1..nx - 1 {
                    let here = field[id(i, j, k)] < 0.0;
                    let quads = [
                        (field[id(i + 1, j, k)], [(0, 0, 0), (0, 1, 0), (0, 1, 1), (0, 0, 1)]),
                        (field[id(i, j + 1, k)], [(0, 0, 0), (0, 0, 1), (1, 0, 1), (1, 0, 0)]),
                        (field[id(i, j, k + 1)], [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)]),
                    ];
                    for (f, q) in quads {
                        if here == (f < 0.0) {
                            continue;
                        }
                        let c = q.map(|(a, b, c)| cell[id(i - a, j - b, k - c)]);
                        for t in [[c[0], c[1], c[2]], [c[0], c[2], c[3]]] {
                            self.index.extend(t.map(|x| base + x));
                            tris.push(t.map(|x| points[x as usize]));
                        }
                    }
                }
            }
        }
        tris
    }

    /// Scatter contour feathers evenly (dart throwing) and lay each along the surface.
    fn contour_feathers(&mut self, tris: &[[V3; 3]], rng: &mut Rng) {
        let mut cumulative = Vec::with_capacity(tris.len());
        let mut area = 0.0;
        for t in tris {
            area += (t[1] - t[0]).cross(t[2] - t[0]).len();
            cumulative.push(area);
        }
        let length = |p: V3| {
            let head = smooth(0.80, 1.00, p.1 + 0.25 * (p.2 - 0.1));
            let body = 0.088 + 0.030 * smooth(0.05, -0.2, p.2);
            let face = 0.030 + 0.030 * smooth(0.06, 0.34, (p - BEAK).len());
            body + (face - body) * head
        };
        let mut hash: std::collections::HashMap<(i32, i32, i32), Vec<V3>> = Default::default();
        const CELL: f32 = 0.05;
        let eyes = [eye_surface(1.0), eye_surface(-1.0)];
        for _ in 0..240_000 {
            let r = rng.f() * area;
            let t = tris[cumulative.partition_point(|&c| c < r).min(tris.len() - 1)];
            let (mut a, mut b) = (rng.f(), rng.f());
            if a + b > 1.0 {
                (a, b) = (1.0 - a, 1.0 - b);
            }
            let p = t[0] + (t[1] - t[0]) * a + (t[2] - t[0]) * b;
            let len = length(p);
            let gap = len * if self.fine { 0.225 } else { 0.245 };
            if eyes.iter().any(|e| (p - *e).len() < 0.047) || (p.2 > 0.33 && (p.0 / (0.056 + 0.014 * smooth(1.08, 1.13, p.1))).hypot((p.1 - 1.068) / 0.108) < 1.0) {
                continue;
            }
            let key = ((p.0 / CELL).floor() as i32, (p.1 / CELL).floor() as i32, (p.2 / CELL).floor() as i32);
            let near = (0..27).any(|i| {
                let k = (key.0 + i % 3 - 1, key.1 + i / 3 % 3 - 1, key.2 + i / 9 - 1);
                hash.get(&k).is_some_and(|c| c.iter().any(|q| (*q - p).len() < gap))
            });
            if near {
                continue;
            }
            hash.entry(key).or_default().push(p);

            let len = len * (0.9 + 0.25 * rng.f());
            let (lift, skew) = (0.7 + 0.6 * rng.f(), rng.around() * 0.16);
            let shade = 1.0 + 0.045 * rng.around();
            let n = grad(p);
            let dir = lie(p, n);
            let dir = (dir + n.cross(dir) * skew).norm();
            let count = if self.fine { 5 } else { 3 };
            let mut rows = [(p, n, 0.0); 5];
            let rows = &mut rows[..count];
            let mut q = p;
            let mut step = dir;
            for (i, row) in rows.iter_mut().enumerate() {
                let s = i as f32 / (count - 1) as f32;
                if i > 0 {
                    q = q + step * (len / (count - 1) as f32);
                }
                let m = grad(q);
                q = q - m * (body(q) - (0.001 + len * 0.06 * s * lift));
                step = step.perp(m);
                // The tip stands a touch proud, which is what makes plumage read as layers.
                *row = (q, (m + step * (0.10 * s)).norm(), len * 0.36 * (0.55 + 0.45 * (s * 2.2).min(1.0)));
            }
            let c = plumage(p) * shade;
            self.feather(
                Strip { rows, cols: count, curl: 0.22, len },
                |_, t| c * (0.86 + 0.15 * t),
                body_weights,
            );
        }
    }

    fn wing(&mut self, side: f32, bone: usize, rng: &mut Rng) {
        let span = WING_TIP - SHOULDER;
        let length = span.len();
        let a = span.norm();
        let out = v(1.0, 0.10, -0.25).perp(a);
        let b = out.cross(a); // towards the belly
        let b = if b.2 < 0.0 { -b } else { b };
        const W: f32 = 0.205;

        // Height of the folded wing over its own plane, so it hugs the flank.
        const NS: usize = 24;
        const NT: usize = 11;
        let mut h = [[-0.02f32; NT]; NS];
        for (i, row) in h.iter_mut().enumerate() {
            for (j, x) in row.iter_mut().enumerate() {
                let (s, t) = (i as f32 / (NS - 1) as f32 * 1.1, j as f32 / (NT - 1) as f32 * 2.0 - 1.0);
                let p = SHOULDER + a * (s * length) + b * (t * W);
                let mut d = 0.5;
                while d > -0.03 && body(p + out * d) > 0.004 {
                    d -= 0.004;
                }
                *x = d;
            }
        }
        for _ in 0..5 {
            let old = h;
            for i in 0..NS {
                for j in 0..NT {
                    let g = |di: i32, dj: i32| {
                        old[(i as i32 + di).clamp(0, NS as i32 - 1) as usize][(j as i32 + dj).clamp(0, NT as i32 - 1) as usize]
                    };
                    let mean = (g(0, 0) * 2.0 + g(1, 0) + g(-1, 0) + g(0, 1) + g(0, -1)) / 6.0;
                    h[i][j] = mean.max(g(0, 0) - 0.004);
                }
            }
        }
        let place = |s: f32, t: f32, above: f32| {
            let (x, y) = ((s / 1.1).clamp(0.0, 0.999) * (NS - 1) as f32, (t.clamp(-1.0, 0.999) + 1.0) / 2.0 * (NT - 1) as f32);
            let (i, j) = ((x as usize).min(NS - 2), (y as usize).min(NT - 2));
            let (fx, fy) = (x - i as f32, y - j as f32);
            let d = (h[i][j] * (1. - fx) + h[i + 1][j] * fx) * (1. - fy) + (h[i][j + 1] * (1. - fx) + h[i + 1][j + 1] * fx) * fy;
            SHOULDER + a * (s * length) + b * (t * W) + out * (d + above)
        };
        let normal = |s: f32, t: f32| {
            let e = 0.06;
            let (x, y) = (place(s + e, t, 0.0) - place(s - e, t, 0.0), place(s, t + e, 0.0) - place(s, t - e, 0.0));
            let n = x.cross(y).norm();
            if n.dot(out) < 0.0 { -n } else { n }
        };
        let fan = |f: f32, hold: f32| -> Weights {
            let x = f.clamp(0.0, 1.0) * (FANS - 1) as f32;
            let i = (x as usize).min(FANS - 2);
            let k = x - i as f32;
            [(bone + 1 + i, (1.0 - k) * (1.0 - hold)), (bone + 2 + i, k * (1.0 - hold)), (bone, hold), (CHEST, 0.0)]
        };
        let (teal, edge, cobalt, slate) = (hex(0x397885), hex(0x76b5ba), hex(0x2947b4), hex(0x2f4c58));

        // Flight feathers: f = 0 is the innermost secondary, 1 the outermost primary.
        const FLIGHT: usize = 16;
        for i in (0..FLIGHT).rev() {
            let f = i as f32 / (FLIGHT - 1) as f32;
            let primary = smooth(0.40, 0.60, f);
            let (t0, t1) = (-0.72 + 1.42 * f, -0.42 + 0.62 * f);
            let end = 0.66 + 0.40 * smooth(0.25, 0.78, f) - 0.07 * smooth(0.85, 1.0, f);
            let start = 0.20;
            let rows: Vec<_> = (0..12)
                .map(|r| {
                    let x = r as f32 / 11.0;
                    let (s, t) = (start + (end - start) * x, t0 + (t1 - t0) * x * x);
                    let half = 0.052 * (1.0 - 0.22 * primary) * (0.2 + 0.8 * (x * 4.0).min(1.0)) * (1.0 - 0.28 * x * x);
                    (place(s, t, 0.036 - 0.012 * f).mirror(side), normal(s, t).mirror(side), half)
                })
                .collect();
            let blue = smooth(0.15, 0.3, f) * smooth(0.95, 0.6, f);
            self.feather(
                Strip { rows: &rows, cols: 5, curl: 0.10, len: (end - start) * length },
                |u, x| {
                    let vane = teal.mix(slate, primary * 0.75).mix(cobalt, blue * smooth(0.85, 0.35, x));
                    // The outer web is fringed paler, as on the real bird.
                    vane.mix(edge, 0.55 * smooth(0.55, 1.0, u.abs())) * (1.0 - 0.25 * smooth(0.8, 1.0, x))
                },
                |_| fan(f, 0.0),
            );
        }
        // Coverts, from the longest (over the flight feather bases) up to the shoulder.
        for row in 0..8 {
            let r = row as f32 / 7.0;
            let s0 = 0.30 - 0.33 * r;
            let len = 0.25 - 0.13 * r;
            let n = 9 + row;
            let reach = 0.88 * (1.0 - 0.80 * r * r).sqrt();
            for i in 0..n {
                let g = (i as f32 + 0.5 * (row % 2) as f32) / (n as f32 - 0.5);
                let t0 = (g * 2.0 - 1.0) * reach + 0.05 * rng.around();
                let len = len * (0.92 + 0.16 * rng.f());
                let rows: Vec<_> = (0..6)
                    .map(|k| {
                        let x = k as f32 / 5.0;
                        let (s, t) = (s0 + 0.24 * r * t0 * t0 + len * x / length, t0 * (1.0 - 0.10 * x));
                        let p = place(s, t, 0.042 - 0.038 * r * r + (0.004 + 0.010 * r * r) * x - 0.016 * (t0 * t0) * (1.0 - x));
                        (p.mirror(side), (normal(s, t) + a * (0.2 * x)).norm().mirror(side), 0.040 * (1.15 - 0.4 * r) * (0.25 + 0.75 * (x * 2.5).min(1.0)))
                    })
                    .collect();
                let blue = smooth(0.60, 0.30, r) * smooth(0.45, 0.8, g);
                let c = teal.mix(hex(0x428794), r).mix(plumage(rows[3].0), 0.75 * r * r).mix(cobalt, blue) * (1.0 + 0.12 * rng.around());
                let hold = smooth(0.15, 0.9, r);
                self.feather(
                    Strip { rows: &rows, cols: 5, curl: 0.2, len },
                    |u, x| c.mix(edge, 0.25 * u.abs() * (1.0 - blue)) * (0.78 + 0.12 * r + (0.26 - 0.12 * r) * x),
                    |_| fan(g, hold),
                );
            }
        }
    }

    fn tail(&mut self) {
        let n = TAIL_NORMAL;
        let (green, blue) = (hex(0x327f8d), hex(0x2f628c));
        for i in 0..12 {
            // Outermost first, so the long central pair lies on top.
            let rank = 1.0 - (i / 2) as f32 / 5.0;
            let side = if i % 2 == 0 { 1.0 } else { -1.0 };
            let j = side * (rank * 0.92 + 0.08);
            let len = 0.60 - 0.18 * rank;
            let dir = (TAIL_DIR + v(j * 0.13, 0.0, 0.0)).norm();
            let base = v(j * 0.060, 0.110, -0.565) + n * (-0.030 - 0.016 * rank);
            let rows: Vec<_> = (0..10)
                .map(|r| {
                    let x = r as f32 / 9.0;
                    let half = 0.048 * (0.7 + 0.3 * (x * 3.0).min(1.0)) * (1.0 - 0.5 * x * x);
                    let mut p = base + dir * (len * x) + n * (0.02 * x * x - 0.05 * rank * x);
                    // Lie on the root of the tail rather than in it.
                    p = p + n * (0.010 + 0.014 * (1.0 - rank) - body(p)).max(0.0);
                    (p, (n + v(j * 0.3, 0.0, 0.0)).norm(), half)
                })
                .collect();
            let x = (j + 1.0) / 2.0 * 4.0;
            let k = (x as usize).min(3);
            let w = [(TAIL_FAN + k, 1.0 - (x - k as f32)), (TAIL_FAN + k + 1, x - k as f32), (TAIL, 0.0), (TAIL, 0.0)];
            self.feather(
                Strip { rows: &rows, cols: 5, curl: 0.15, len },
                |u, x| green.mix(blue, 0.5 * x).mix(hex(0x71c6cc), 0.35 * smooth(0.6, 1.0, u.abs())),
                |_| w,
            );
        }
    }

    fn face(&mut self) {
        let one = |b: usize| [(b, 1.0), (b, 0.0), (b, 0.0), (b, 0.0)];
        let x = v(1.0, 0.0, 0.0);
        // The beak, from profiles measured on photographs, each point as (height, depth).
        let along = |keys: &[(f32, f32, f32)], t: f32| {
            let k = keys.iter().rposition(|k| k.0 <= t).unwrap_or(0).min(keys.len() - 2);
            let at = |i: i32| keys[(k as i32 + i).clamp(0, keys.len() as i32 - 1) as usize];
            let (a, b, c, d) = (at(-1), at(0), at(1), at(2));
            let u = (t - b.0) / (c.0 - b.0);
            // Cubic Hermite through the keys.
            let curve = |p: fn((f32, f32, f32)) -> f32| {
                let (m0, m1) = ((p(c) - p(a)) / (c.0 - a.0) * (c.0 - b.0), (p(d) - p(b)) / (d.0 - b.0) * (c.0 - b.0));
                let (u2, u3) = (u * u, u * u * u);
                p(b) * (2.0 * u3 - 3.0 * u2 + 1.0) + m0 * (u3 - 2.0 * u2 + u) + p(c) * (3.0 * u2 - 2.0 * u3) + m1 * (u3 - u2)
            };
            v(0.0, curve(|k| k.1), curve(|k| k.2))
        };
        // Ridge of the upper beak, and its cutting edge with the notch before the hook.
        let ridge = [(0.0, 1.190, 0.368), (0.18, 1.168, 0.424), (0.38, 1.120, 0.463), (0.58, 1.064, 0.480), (0.78, 1.002, 0.474), (0.92, 0.956, 0.455), (1.0, 0.932, 0.440)];
        let edge = [(0.0, 1.050, 0.318), (0.30, 1.033, 0.358), (0.54, 1.010, 0.392), (0.67, 0.990, 0.411), (0.76, 0.994, 0.425), (0.88, 0.964, 0.434), (1.0, 0.931, 0.438)];
        let upper_width = |t: f32| 0.001 + 0.074 * (1.0 - t.powf(2.1)).max(0.0).powf(0.80);
        let (rose, ivory, skin) = (hex(0xd58f84), hex(0xe9cbb9), hex(0xd79f97));
        // a runs from one cutting edge (-1) over the ridge (0) to the other (1).
        let upper = |t: f32, a: f32| {
            let (top, low) = (along(&ridge, t), along(&edge, t));
            let q = a.abs() * std::f32::consts::FRAC_PI_2;
            // Broad and flat across the root, narrowing to a ridge towards the tip.
            let broad = 0.66 + 0.24 * smooth(0.10, 0.65, t);
            top.mix(low, 1.0 - q.cos().max(0.0).powf(0.86)) + x * (a.signum() * upper_width(t) * q.sin().powf(broad))
        };
        let palate = |t: f32, a: f32| {
            let (top, low) = (along(&ridge, t), along(&edge, t));
            low.mix(top, 0.42 * (1.0 - a * a)) + x * (a * upper_width(t) * 0.985)
        };
        let inside = |t: f32| along(&ridge, t).mix(along(&edge, t), 0.6);
        let (rows, cols) = if self.fine { (64, 48) } else { (30, 22) };
        self.sheet(rows, cols, upper, |t, p| p - inside(t), HORN, |t, a| {
            let worn = smooth(0.35, 1.0, t).max(0.8 * smooth(0.80, 1.0, a.abs()) * smooth(0.1, 0.5, t));
            rose.mix(ivory, 0.12 + 0.88 * worn)
        }, one(HEAD));
        self.sheet(rows, cols / 2, palate, |t, p| inside(t) - p - v(0.0, 0.2, 0.0), SKIN, |t, a| hex(0x6e3f3c).mix(rose, smooth(0.75, 1.0, a.abs()).max(smooth(0.7, 0.9, t))), one(HEAD));

        // The lower beak is a cup. Its rim runs just inside the cutting edge, so the mouth shuts to a seam.
        let rim = [(0.0, 1.048, 0.318), (0.45, 1.030, 0.358), (0.80, 1.012, 0.394), (1.0, 1.001, 0.422)];
        let keel = [(0.0, 0.968, 0.318), (0.40, 0.949, 0.368), (0.75, 0.950, 0.404), (1.0, 0.984, 0.425)];
        let lower_width = |t: f32| 0.002 + 0.064 * (1.0 - t.powf(2.8)).max(0.0).sqrt();
        let lower = |t: f32, a: f32| {
            let q = a.abs() * std::f32::consts::FRAC_PI_2;
            along(&keel, t).mix(along(&rim, t), 1.0 - q.cos().max(0.0).powf(0.9)) + x * (a.signum() * lower_width(t) * q.sin().powf(0.85))
        };
        let floor = |t: f32, a: f32| along(&rim, t).mix(along(&keel, t), 0.45 * (1.0 - a * a)) + x * (a * lower_width(t) * 0.97);
        let middle = |t: f32| along(&rim, t).mix(along(&keel, t), 0.4);
        self.sheet(rows / 2, cols, lower, |t, p| p - middle(t), HORN, |t, a| rose.mix(ivory, 0.15 + 0.6 * smooth(0.5, 1.0, t).max(smooth(0.7, 1.0, a.abs()))), one(JAW));
        self.sheet(rows / 2, cols / 2, floor, |_, _| v(0.0, 1.0, 0.0), SKIN, |_, a| hex(0x6e3f3c).mix(rose, smooth(0.75, 1.0, a.abs())), one(JAW));
        self.ball(v(0.0, 1.010, 0.362), v(0.026, 0.011, 0.036), SKIN, |_| hex(0x8a5c58), one(JAW)); // tongue

        // Cere: a low, soft band over the root of the beak, swollen around two nostril pits.
        const BAND: f32 = 0.27;
        let nostril = |u: f32, a: f32| ((a.abs() - 0.29) / 0.085).hypot((u - 0.60) / 0.17);
        let cere = |u: f32, a: f32| {
            let p = upper(BAND * u, a * 0.90);
            let d = nostril(u, a);
            let band = 0.0070 * (1.0 - (2.0 * u - 1.0).powi(4)).max(0.0) * (1.0 - a.powi(6)) - 0.0015;
            let lift = band + 0.0040 * (-d * d * 0.22).exp() - 0.0070 * smooth(1.15, 0.35, d);
            p + (p - inside(BAND * u)).norm() * lift
        };
        let (r, c) = if self.fine { (44, 110) } else { (26, 64) };
        self.sheet(r, c, cere, |t, p| p - inside(BAND * t), HORN, |t, a| {
            skin.mix(rose, 0.6 * t).mix(hex(0x3d1f1c), smooth(1.12, 0.70, nostril(t, a)))
        }, one(HEAD));
        for (s, bone) in [(1.0, EYE_L), (-1.0, EYE_R)] {
            let c = eye_centre(s);
            let n = grad(c.mix(eye_surface(s), 1.0));
            let r = EYE_R0;
            self.ball(
                c,
                v(r, r, r),
                EYE,
                |d| {
                    let a = d.dot(n).clamp(-1.0, 1.0).acos();
                    hex(0x050505).mix(hex(0x24150d), smooth(0.50, 0.60, a) * smooth(1.05, 0.75, a))
                },
                one(bone),
            );
            // Closed eyelid: uncovered when the eye bone flattens.
            self.ball(c - n * 0.004, v(r, r, r) * 0.97, SKIN, |_| hex(0x8fa8a2), one(HEAD));
            // Bare ring around the eye, finely beaded.
            let u = v(0.0, 1.0, 0.0).perp(n);
            let w = n.cross(u);
            let ring: Vec<V3> = (0..=48)
                .map(|i| {
                    let (k, z) = (i as f32 / 48.0 * std::f32::consts::TAU).sin_cos();
                    eye_surface(s) + (u * k + w * z) * (r * 0.90) - n * 0.002
                })
                .collect();
            let bead = |t: f32, _: f32| {
                let q = 0.0055 + 0.0007 * (t * std::f32::consts::TAU * 24.0).cos();
                (q, q)
            };
            self.tube(&ring, bead, n, 10, SKIN, |_, _| hex(0x6f8783), one(HEAD));
        }
    }

    fn legs(&mut self, rig: &Rig) {
        let (skin, claw) = (hex(0xc99c8f), hex(0x6b5750));
        for (leg, s) in [(LEG_L, 1.0), (LEG_R, -1.0)] {
            let one = |b: usize| [(b, 1.0), (b, 0.0), (b, 0.0), (b, 0.0)];
            let (knee, ankle) = (rig.rest[leg + 1], rig.rest[leg + 2]);
            let path: Vec<V3> = (0..10).map(|i| knee.mix(ankle, i as f32 / 9.0)).collect();
            self.tube(&path, |t, _| (0.029 - 0.003 * t, 0.029 - 0.003 * t), v(1., 0., 0.), 14, SKIN, |_, _| skin, one(leg + 1));
            self.ball(ankle, v(0.031, 0.028, 0.031), SKIN, |_| skin, one(leg + 2));
            // Zygodactyl: two toes forward, two back, wrapped round the branch.
            for (front, dx, len) in [(1.0, -0.030, 1.25), (1.0, 0.034, 1.6), (-1.0, -0.030, 1.05), (-1.0, 0.034, 1.4)] {
                let centre = v(ankle.0, -PERCH_R, 0.0);
                let arc = |r: f32, ang: f32, x: f32| centre + v(x * s, r * ang.cos(), front * r * ang.sin());
                let n = 20;
                let toe: Vec<V3> = (0..n)
                    .map(|i| {
                        let t = i as f32 / (n - 1) as f32;
                        arc(PERCH_R + 0.030 - 0.008 * t, 0.10 + len * t, dx * (0.35 + t * 1.25))
                    })
                    .collect();
                self.tube(
                    &toe,
                    |t, _| {
                        // Pads between the joints.
                        let r = 0.021 - 0.005 * t + 0.0025 * (t * std::f32::consts::TAU * 3.0).cos();
                        (r, r)
                    },
                    v(1., 0., 0.),
                    12,
                    SKIN,
                    |_, _| skin,
                    one(leg + 2),
                );
                let nail: Vec<V3> = (0..8)
                    .map(|i| {
                        let t = i as f32 / 7.0;
                        arc(PERCH_R + 0.026 + 0.012 * (t * 3.14).sin() - 0.008 * t, 0.06 + len + 0.38 * t, dx * 1.6)
                    })
                    .collect();
                self.tube(&nail, |t, _| (0.012 * (1.0 - t) + 0.001, 0.014 * (1.0 - t) + 0.001), v(1., 0., 0.), 8, HORN, |_, _| claw, one(leg + 2));
            }
        }
    }

    fn branch(&mut self) {
        let path: Vec<V3> = (0..161)
            .map(|i| {
                let x = (i as f32 / 160.0 * 2.0 - 1.0) * 5.0;
                // Straight where the feet grip, wandering further out.
                let far = smooth(0.4, 2.0, x.abs());
                v(x, -PERCH_R + far * (0.10 * (x * 0.9).sin() - 0.03 * x), far * 0.12 * (x * 1.3).cos())
            })
            .collect();
        let w = [(WORLD, 1.0), (WORLD, 0.0), (WORLD, 0.0), (WORLD, 0.0)];
        self.tube(
            &path,
            |t, a| {
                let x = t * 40.0;
                let r = PERCH_R * (0.97 + 0.025 * (a * 5.0 + x * 0.7).sin() + 0.02 * (a * 11.0 - x * 1.9).sin() * (x * 0.6).cos());
                (r, r)
            },
            v(0., 1., 0.),
            40,
            BARK,
            |_, _| hex(0x5e4a3c),
            w,
        );
    }
}

pub const PERCH_R: f32 = 0.088;

pub fn build(rig: &Rig, fine: bool) -> Mesh {
    let mut m = Mesh { fine, ..Mesh::default() };
    let mut rng = Rng(0x9e3779b9);
    let tris = m.skin();
    let mut plumes = Mesh { fine, ..Mesh::default() };
    plumes.contour_feathers(&tris, &mut rng);
    m.wing(1.0, WING_L, &mut rng);
    m.wing(-1.0, WING_R, &mut rng);
    m.tail();
    m.face();
    m.legs(rig);
    m.branch();
    m.solid = m.index.len();
    let base = m.count();
    m.verts.append(&mut plumes.verts);
    m.index.extend(plumes.index.iter().map(|i| i + base));
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mesh_is_well_formed() {
        for fine in [true, false] {
            let m = build(&Rig::new(), fine);
            let n = m.verts.len() / STRIDE;
            println!("{n} vertices, {} triangles", m.index.len() / 3);
            assert!(m.index.iter().all(|&i| (i as usize) < n));
            assert!(m.verts.iter().all(|x| x.is_finite()));
            for vert in m.verts.chunks(STRIDE) {
                assert!((vert[17..21].iter().sum::<f32>() - 1.0).abs() < 1e-3);
                assert!(vert[17..21].iter().all(|w| *w >= -1e-4));
                assert!(vert[13..17].iter().all(|b| (*b as usize) < BONES));
            }
            assert!(fine || m.index.len() / 3 < 130_000, "light enough for a phone");
        }
    }
}
