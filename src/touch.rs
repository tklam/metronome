//! How the parrotlet answers to being touched.

use crate::math::*;
use crate::rig::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Head,
    Beak,
    Belly,
    Wing(f32),
    Tail,
    Foot(f32),
}

/// The part under a ray, nearest first, in the bird's current pose. Also where it was hit.
pub fn hit(rig: &Rig, pose: &Pose, eye: V3, dir: V3) -> Option<(Part, V3)> {
    let g = rig.solve(pose);
    let mut spots = vec![
        (Part::Head, HEAD, v(0.0, 1.11, 0.17), 0.275),
        (Part::Beak, HEAD, v(0.0, 1.05, 0.43), 0.115),
        (Part::Belly, CHEST, v(0.0, 0.66, 0.02), 0.36),
        (Part::Belly, PELVIS, v(0.0, 0.36, -0.08), 0.33),
        (Part::Tail, TAIL, v(0.0, 0.00, -0.62), 0.12),
        (Part::Tail, TAIL, v(0.0, -0.20, -0.71), 0.12),
    ];
    for (s, wing, leg) in [(1.0, WING_L, LEG_L), (-1.0, WING_R, LEG_R)] {
        spots.push((Part::Wing(s), wing, v(0.33 * s, 0.62, -0.10), 0.17));
        spots.push((Part::Wing(s), wing, v(0.24 * s, 0.36, -0.36), 0.16));
        spots.push((Part::Foot(s), leg + 2, v(0.15 * s, 0.0, 0.05), 0.11));
    }
    spots
        .iter()
        .filter_map(|&(part, bone, at, r)| {
            let to = g[bone].point(at) - eye;
            let along = to.dot(dir);
            let miss2 = to.dot(to) - along * along;
            // The beak stands out from the head's round zone only a little, so let it win when close.
            let edge = if part == Part::Beak { 0.16 } else { 0.0 };
            (along > 0.0 && miss2 < r * r).then(|| (along - (r * r - miss2).sqrt(), edge, part))
        })
        .min_by(|a, b| (a.0 - a.1).total_cmp(&(b.0 - b.1)))
        .map(|(t, _, part)| (part, eye + dir * t))
}

/// Mood that outlasts the touch itself: everything eases in and out.
#[derive(Default)]
pub struct Touch {
    /// Set while a finger is on the head: where it is, relative to the head.
    finger: Option<V3>,
    at: V3,
    /// 0 to 1: how far into the scratch it has relaxed.
    bliss: f32,
    enjoyed: f32,
    stroke: V3,
    /// A brief reaction, and how long ago it began.
    poke: Option<(Part, f32)>,
    /// Time since it began shaking its feathers back into place.
    rouse: Option<f32>,
    /// Where the pointer is, for curiosity: (yaw, pitch) and how interested it is.
    gaze: (f32, f32),
    look: (f32, f32),
    interest: f32,
}

const HEAD_AT: V3 = v(0.0, 1.11, 0.17);

impl Touch {
    pub fn scratching(&self) -> bool {
        self.finger.is_some()
    }
    /// How much the bird's attention is taken from dancing.
    pub fn bliss(&self) -> f32 {
        smooth(0.0, 1.0, self.bliss)
    }
    /// A finger on the head, at a point in space.
    pub fn scratch(&mut self, p: V3) {
        let p = p - HEAD_AT;
        if let Some(old) = self.finger {
            self.stroke = self.stroke + (p - old);
        } else {
            self.at = p;
        }
        self.finger = Some(p);
        self.rouse = None;
    }
    pub fn release(&mut self) {
        self.finger = None;
    }
    pub fn poke(&mut self, part: Part) {
        self.poke = Some((part, 0.0));
    }
    /// Someone is near: look at them.
    pub fn notice(&mut self, yaw: f32, pitch: f32) {
        self.gaze = (yaw.clamp(-1.0, 1.0), pitch.clamp(-0.45, 0.45));
        self.interest = 1.0;
    }

    pub fn step(&mut self, dt: f32) {
        let ease = |rate: f32| 1.0 - (-dt * rate).exp();
        if let Some(f) = self.finger {
            self.bliss += (1.0 - self.bliss) * ease(3.2);
            self.at = self.at.mix(f, ease(6.0));
            self.enjoyed += dt;
        } else {
            self.bliss += (0.0 - self.bliss) * ease(1.9); // savours it a moment longer
            if self.enjoyed > 1.2 && self.bliss < 0.35 {
                self.rouse = Some(0.0);
            }
            if self.bliss < 0.35 {
                self.enjoyed = 0.0;
            }
        }
        self.stroke = self.stroke * (1.0 - ease(7.0));
        self.look.0 += (self.gaze.0 - self.look.0) * ease(11.0);
        self.look.1 += (self.gaze.1 - self.look.1) * ease(11.0);
        self.interest = (self.interest - dt / 3.5).max(0.0);
        let age = |t: f32, end: f32| (t + dt < end).then_some(t + dt);
        self.rouse = self.rouse.and_then(|t| age(t, 1.0));
        self.poke = self.poke.and_then(|(p, t)| age(t, 0.9).map(|t| (p, t)));
    }

    /// Glance at the pointer. `calm` is how free the bird is (0 while dancing hard).
    pub fn watch(&self, mut pose: Pose, calm: f32) -> Pose {
        let k = smooth(0.0, 0.3, self.interest) * calm;
        pose.head_yaw += (self.look.0 - pose.head_yaw) * k;
        pose.head_pitch += (self.look.1 - pose.head_pitch) * k;
        pose
    }

    /// Lay the response over whatever else the bird was doing.
    pub fn apply(&self, pose: Pose) -> Pose {
        let mut p = pose;
        let b = self.bliss();
        if b > 0.0 {
            // Which side the finger is on, and whether it is at the nape or the forehead.
            let side = (self.at.0 / 0.22).clamp(-1.0, 1.0);
            let back = (-self.at.2 / 0.25).clamp(-1.0, 1.0);
            let push = |x: f32| (x * 1.6).clamp(-0.22, 0.22);
            let melt = Pose {
                // Head down and nape offered, leaning into the finger.
                body: v(0.055 * side, -0.035, 0.0),
                body_roll: 0.10 * side,
                body_pitch: 0.06,
                neck_pitch: 0.50 + 0.14 * back,
                neck_roll: 0.30 * side + push(self.stroke.0),
                head_pitch: 0.36 + 0.10 * back - push(self.stroke.1),
                head_roll: 0.30 * side + push(self.stroke.0) * 0.6,
                head_yaw: -0.22 * side,
                wing_lift: 0.05,
                fluff: 1.3,
                ..Pose::default()
            };
            p = p.mix(melt, b);
            p.blink = p.blink.max(smooth(0.35, 0.8, self.bliss));
        }
        if let Some(t) = self.rouse {
            // Shaking the feathers back into place.
            let k = smooth(0.0, 0.12, t) * smooth(1.0, 0.6, t);
            let w = (t * 52.0).sin() * k;
            p = p.add(Pose {
                fluff: 1.6 * k,
                head_roll: 0.24 * w,
                neck_roll: 0.14 * w,
                body_roll: 0.05 * w,
                wing_lift: 0.10 * k + 0.05 * w,
                tail_yaw: -0.16 * w,
                blink: 0.9 * k,
                ..Pose::default()
            });
        }
        if let Some((part, t)) = self.poke {
            let k = smooth(0.0, 0.10, t) * smooth(0.9, 0.45, t);
            p = p.add(
                match part {
                    // A soft nibble.
                    Part::Beak => Pose { beak: (t * 13.0).sin().abs(), neck_pitch: 0.16, head_pitch: -0.10, body: v(0.0, 0.0, 0.02), ..Pose::default() },
                    // Peers down at the spot.
                    Part::Belly => Pose { neck_pitch: 0.42, head_pitch: 0.45, body: v(0.0, 0.015, -0.02), fluff: 0.9, ..Pose::default() },
                    Part::Wing(s) => Pose { wing_open: 0.30 * (0.6 + 0.4 * (t * 26.0).cos()), body: v(-0.05 * s, 0.0, 0.0), head_yaw: 0.8 * s, ..Pose::default() },
                    Part::Tail => Pose { tail_yaw: 0.35 * (t * 28.0).sin(), tail_fan: 1.2, tail_pitch: -0.15, head_yaw: 0.7, ..Pose::default() },
                    Part::Foot(s) => Pose {
                        foot_l: if s > 0.0 { 0.15 } else { 0.0 },
                        foot_r: if s < 0.0 { 0.15 } else { 0.0 },
                        body: v(-0.05 * s, 0.0, 0.0),
                        neck_pitch: 0.30,
                        head_pitch: 0.25,
                        head_yaw: 0.25 * s,
                        ..Pose::default()
                    },
                    Part::Head => Pose::default(),
                }
                .scaled(k),
            );
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(t: &mut Touch, secs: f32) {
        for _ in 0..(secs * 60.0) as i32 {
            t.step(1.0 / 60.0);
        }
    }

    #[test]
    fn a_ray_from_the_front_finds_the_right_part() {
        let rig = Rig::new();
        let at = |x: f32, y: f32| hit(&rig, &Pose::default(), v(x, y, 5.0), v(0.0, 0.0, -1.0)).map(|h| h.0);
        assert_eq!(at(0.0, 1.30), Some(Part::Head));
        assert_eq!(at(0.0, 1.00), Some(Part::Beak));
        assert_eq!(at(0.0, 0.5), Some(Part::Belly));
        assert_eq!(at(0.15, 0.0), Some(Part::Foot(1.0)));
        assert_eq!(at(1.5, 1.0), None);
    }

    #[test]
    fn scratching_lowers_the_head_towards_the_finger_and_shuts_the_eyes() {
        for side in [1.0, -1.0] {
            let mut t = Touch::default();
            t.scratch(HEAD_AT + v(0.2 * side, 0.1, 0.0));
            run(&mut t, 1.5);
            let p = t.apply(Pose::default());
            assert!(p.blink > 0.95 && p.neck_pitch > 0.4 && p.head_pitch > 0.3);
            assert!(p.neck_roll * side > 0.2 && p.body.0 * side > 0.03);
            let rig = Rig::new();
            let head = |p: &Pose| rig.solve(p)[HEAD].point(HEAD_AT);
            let (now, rest) = (head(&p), head(&Pose::default()));
            assert!(now.1 < rest.1 - 0.05 && (now.0 - rest.0) * side > 0.05, "{now:?}");
            t.release();
            run(&mut t, 4.0);
            assert!(t.apply(Pose::default()).blink < 0.02, "wakes up again");
        }
    }
}
