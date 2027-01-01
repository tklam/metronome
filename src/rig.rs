//! The skeleton: rest positions, forward kinematics, and two-bone leg IK that
//! keeps the feet gripping the perch whatever the body does.

use crate::math::*;

pub const WORLD: usize = 0;
pub const PELVIS: usize = 1;
pub const CHEST: usize = 2;
pub const NECK: usize = 3;
pub const HEAD: usize = 4;
pub const JAW: usize = 5;
pub const EYE_L: usize = 6;
pub const EYE_R: usize = 7;
pub const TAIL: usize = 8;
pub const TAIL_FAN: usize = 9; // five of them
pub const LEG_L: usize = 14; // thigh, shin, foot
pub const LEG_R: usize = 17;
pub const WING_L: usize = 20; // shoulder, then FANS feather groups
pub const WING_R: usize = 29;
pub const FANS: usize = 8;
pub const BONES: usize = 38;

pub const SHOULDER: V3 = v(0.300, 0.840, 0.120);
pub const WING_TIP: V3 = v(0.120, 0.150, -0.575);
pub const TAIL_DIR: V3 = v(0.0, -0.900, -0.435);
pub const TAIL_NORMAL: V3 = v(0.0, 0.435, -0.900);

/// Pivot of wing feather group `i`: 0 is next to the spine, FANS-1 the outermost primary.
fn fan_pivot(i: usize) -> V3 {
    let f = i as f32 / (FANS - 1) as f32;
    let a = WING_TIP - SHOULDER;
    SHOULDER + a * 0.16 + v(0.0, -0.05, 0.08) * (f - 0.5)
}

pub struct Rig {
    pub parent: [usize; BONES],
    pub rest: [V3; BONES],
}

/// One frame of motion. Angles in radians, distances in model units (about 7 cm).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub body: V3,
    pub body_pitch: f32,
    pub body_roll: f32,
    pub body_yaw: f32,
    pub chest_pitch: f32,
    pub chest_roll: f32,
    pub neck_pitch: f32,
    pub neck_roll: f32,
    pub neck_up: f32,
    pub head_pitch: f32,
    pub head_roll: f32,
    pub head_yaw: f32,
    pub foot_l: f32,
    pub foot_r: f32,
    pub wing_open: f32,
    pub wing_lift: f32,
    pub tail_pitch: f32,
    pub tail_yaw: f32,
    pub tail_fan: f32,
    pub beak: f32,
    pub blink: f32,
    pub fluff: f32,
    /// Height of the whole bird above the perch.
    pub hop: f32,
}

impl Pose {
    fn zip(self, o: Pose, f: impl Fn(f32, f32) -> f32) -> Pose {
        macro_rules! each { ($($n:ident),*) => { Pose {
            body: v(f(self.body.0, o.body.0), f(self.body.1, o.body.1), f(self.body.2, o.body.2)),
            $($n: f(self.$n, o.$n)),*
        } } }
        each!(
            body_pitch, body_roll, body_yaw, chest_pitch, chest_roll, neck_pitch, neck_roll, neck_up, head_pitch,
            head_roll, head_yaw, foot_l, foot_r, wing_open, wing_lift, tail_pitch, tail_yaw, tail_fan, beak, blink,
            fluff, hop
        )
    }
    pub fn add(self, o: Pose) -> Pose {
        self.zip(o, |a, b| a + b)
    }
    pub fn mix(self, o: Pose, t: f32) -> Pose {
        self.zip(o, |a, b| a + (b - a) * t)
    }
    pub fn scaled(self, k: f32) -> Pose {
        self.zip(self, |a, _| a * k)
    }
    /// Keep a sum of moves within what the anatomy (and the mesh) can do.
    pub fn limited(mut self) -> Pose {
        let c = |x: &mut f32, lo: f32, hi: f32| *x = x.clamp(lo, hi);
        c(&mut self.body.0, -0.16, 0.16);
        c(&mut self.body.1, -0.06, 0.07);
        c(&mut self.body_pitch, -0.35, 0.55);
        c(&mut self.body_roll, -0.35, 0.35);
        c(&mut self.neck_pitch, -0.5, 0.85);
        c(&mut self.neck_roll, -0.55, 0.55);
        c(&mut self.head_pitch, -0.5, 0.7);
        c(&mut self.head_roll, -0.7, 0.7);
        c(&mut self.head_yaw, -1.2, 1.2);
        c(&mut self.foot_l, 0.0, 0.24);
        c(&mut self.foot_r, 0.0, 0.24);
        c(&mut self.wing_open, 0.0, 1.0);
        c(&mut self.beak, 0.0, 1.0);
        c(&mut self.blink, 0.0, 1.0);
        c(&mut self.hop, 0.0, 0.4);
        self
    }
}

impl Default for Rig {
    fn default() -> Self {
        Self::new()
    }
}

impl Rig {
    pub fn new() -> Rig {
        let mut parent = [WORLD; BONES];
        let mut rest = [v(0.0, 0.0, 0.0); BONES];
        let mut set = |b: usize, p: usize, at: V3| {
            parent[b] = p;
            rest[b] = at;
        };
        set(PELVIS, WORLD, v(0.0, 0.40, -0.14));
        set(CHEST, PELVIS, v(0.0, 0.66, -0.05));
        set(NECK, CHEST, v(0.0, 0.90, 0.03));
        set(HEAD, NECK, v(0.0, 1.04, 0.09));
        set(JAW, HEAD, v(0.0, 0.990, 0.340));
        set(TAIL, PELVIS, v(0.0, 0.25, -0.46));
        for i in 0..5 {
            set(TAIL_FAN + i, TAIL, v((i as f32 - 2.0) * 0.02, 0.22, -0.50));
        }
        for (leg, wing, eye, s) in [(LEG_L, WING_L, EYE_L, 1.0), (LEG_R, WING_R, EYE_R, -1.0)] {
            set(eye, HEAD, crate::bird::eye_centre(s));
            set(leg, PELVIS, v(0.15 * s, 0.34, -0.04));
            set(leg + 1, leg, v(0.15 * s, 0.19, 0.065));
            set(leg + 2, leg + 1, v(0.15 * s, 0.06, -0.01));
            set(wing, CHEST, SHOULDER.mirror(s));
            for i in 0..FANS {
                set(wing + 1 + i, wing, fan_pivot(i).mirror(s));
            }
        }
        Rig { parent, rest }
    }

    /// Skinning matrices: rest-pose model space to posed model space.
    pub fn solve(&self, p: &Pose) -> [M; BONES] {
        let mut local = [M::ID; BONES];
        local[PELVIS] = M::at(p.body + v(0.0, p.hop, 0.0)) * M::euler(p.body_pitch, p.body_roll, p.body_yaw);
        // A nod runs down the neck into the chest and carries the head forward, clear of the breast.
        let nod = p.neck_pitch.max(0.0);
        let bow = (p.neck_pitch + p.head_pitch).max(0.0);
        local[CHEST] = M::euler(p.chest_pitch + 0.25 * nod, p.chest_roll, 0.0);
        local[NECK] = M::at(v(0.0, p.neck_up + 0.03 * bow, 0.07 * bow)) * M::euler(p.neck_pitch - 0.25 * nod, p.neck_roll, p.head_yaw * 0.4);
        local[HEAD] = M::at(v(0.0, 0.02 * bow, 0.05 * bow)) * M::euler(p.head_pitch, p.head_roll, p.head_yaw * 0.6);
        local[JAW] = M::euler(p.beak * 0.55, 0.0, 0.0);
        for e in [EYE_L, EYE_R] {
            local[e] = M::scale(v(1.0, 1.0 - 0.94 * p.blink, 1.0));
        }
        local[TAIL] = M::euler(p.tail_pitch, 0.0, p.tail_yaw);
        for i in 0..5 {
            local[TAIL_FAN + i] = M::axis(TAIL_NORMAL, -(i as f32 - 2.0) * 0.16 * p.tail_fan);
        }
        let o = p.wing_open;
        for (wing, s) in [(WING_L, 1.0), (WING_R, -1.0)] {
            // Raise sideways, then fan: outer feathers swing outwards, inner ones back.
            local[wing] = M::at(v(0.05 * s * o, 0.0, 0.0))
                * M::axis(v(0.0, 0.0, 1.0), s * (1.45 * o + p.wing_lift))
                * M::axis(v(1.0, 0.0, 0.0), -0.12 * o);
            for i in 0..FANS {
                let f = i as f32 / (FANS - 1) as f32;
                local[wing + 1 + i] =
                    M::at(v(0.0, -0.40 * f * o, 0.10 * o)) * M::axis(v(1.0, 0.0, 0.0), (0.75 - 1.45 * f) * o);
            }
        }

        let mut g = [M::ID; BONES];
        for b in 1..BONES {
            let up = self.parent[b];
            let offset = if up == WORLD { self.rest[b] } else { self.rest[b] - self.rest[up] };
            g[b] = g[up] * M::at(offset) * local[b];
        }
        for (leg, lift) in [(LEG_L, p.foot_l), (LEG_R, p.foot_r)] {
            self.leg_ik(&mut g, leg, lift, p.hop);
        }
        for b in 0..BONES {
            g[b] = g[b] * M::at(-self.rest[b]);
        }
        g
    }

    fn leg_ik(&self, g: &mut [M; BONES], leg: usize, lift: f32, hop: f32) {
        let (h0, k0, a0) = (self.rest[leg], self.rest[leg + 1], self.rest[leg + 2]);
        let (l1, l2) = ((k0 - h0).len(), (a0 - k0).len());
        let hip = g[leg].0[3];
        let mut foot = a0 + v(0.0, lift + hop, lift * 0.55);
        let mut d = foot - hip;
        let reach = d.len().clamp((l1 - l2).abs() + 0.02, l1 + l2 - 0.004);
        d = d.norm();
        foot = hip + d * reach;
        let along = (l1 * l1 - l2 * l2 + reach * reach) / (2.0 * reach);
        let bend = g[PELVIS].dir(v(0.0, 0.0, 1.0)).perp(d);
        let knee = hip + d * along + bend * (l1 * l1 - along * along).max(0.0).sqrt();
        let aim = |from: V3, to: V3, rest: V3| M::at(from) * M::from_to(rest.norm(), (to - from).norm());
        g[leg] = aim(hip, knee, k0 - h0);
        g[leg + 1] = aim(knee, foot, a0 - k0);
        g[leg + 2] = M::at(foot) * M::euler((lift * 3.0).min(0.6), 0.0, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rest_pose_is_identity() {
        let rig = Rig::new();
        for (b, m) in rig.solve(&Pose::default()).iter().enumerate() {
            let p = v(0.3, 0.7, -0.2);
            assert!((m.point(p) - p).len() < 2e-3, "bone {b}");
        }
    }

    #[test]
    fn planted_feet_stay_on_the_perch() {
        let rig = Rig::new();
        for i in 0..200 {
            let t = i as f32 * 0.3;
            let p = Pose {
                body: v(0.12 * t.sin(), -0.10 * t.cos().abs(), 0.0),
                body_roll: 0.2 * t.sin(),
                body_pitch: 0.15 * t.cos(),
                ..Default::default()
            };
            let g = rig.solve(&p);
            for leg in [LEG_L, LEG_R] {
                let a = rig.rest[leg + 2];
                assert!((g[leg + 2].point(a) - a).len() < 0.012, "foot slipped by {}", (g[leg + 2].point(a) - a).len());
                let knee = rig.rest[leg + 1];
                assert!((g[leg].point(knee) - g[leg + 1].point(knee)).len() < 1e-3, "knee stays joined");
            }
        }
    }
}
