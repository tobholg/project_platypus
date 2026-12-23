//! `scuttle`: how a spider goes (a `LegsDef` with it), instead of the gait
//! groups `walk` steps other legs in.
//!
//! - **Steps.** Each leg has its own turn in the cycle (`LegDef::turn`): a
//!   ripple from the back forward, the near side half a cycle on from the
//!   far. A foot that's down stays where it is till it's lifted. Lifted, it
//!   picks one spot to come down on, where its hip will be by then and half
//!   a stride on, over what's between, and keeps to it unless the body goes
//!   another way or the spot's gone. Standing, only a foot left out of place
//!   steps, one or two at a time; now and then one shifts for no reason.
//! - **Turning round.** Its feet stay where they are: the hind ones are its
//!   front ones now. The body narrows through the turn and out again.
//! - **Weight.** The body hangs on springs from its feet: it dips when it
//!   lands, sits back as it sets off, breathes standing still. The feet it's
//!   carried on are read as they move, so a step doesn't jolt it.
//! - **Knees.** A leg stands out from the body toward you or away
//!   (`LegDef::out`): its bones are solved with that depth and drawn from
//!   the side, so its knee goes over smoothly as the foot passes under the
//!   hip. With rock over it a knee folds down sideways.

use super::*;

/// The share of the cycle a leg's down, slow and at a run (150 cells/s).
const DUTY: (f32, f32) = (0.72, 0.56);
/// Under this (cells/s) it's standing: no cycle, only what needs to step.
const STILL: f32 = 10.0;
/// Cycles a second at most: faster, its legs stretch.
const FASTEST: f32 = 3.4;
/// How far a standing foot may be from where it rests (cells).
const SLACK: f32 = 11.0;
/// How long (s) its body takes to follow its feet: up and down, tilting,
/// and setting off or stopping.
const RIDE: f32 = 0.1;
const TILT: f32 = 0.15;
const SURGE: f32 = 0.16;
/// Seconds to turn round, and to be sure of a new surface.
const TURN: f32 = 0.16;
const SURE: f32 = 0.08;
/// Behind where the steps put them, its drawn feet (s).
const LAG: f32 = 0.025;
/// Behind a move's pose, its body (s): a leap throws it forward, it isn't
/// there at once.
const POSE: f32 = 0.055;

/// A leg as it's going now.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Limb {
    /// It's stepped this turn.
    swung: bool,
    /// How long its step takes (s), and how high it goes (cells).
    time: f32,
    arc: f32,
    /// How far its knee's folded down sideways, out of the rock (radians).
    tuck: f32,
    /// Its knee and foot as drawn (the world).
    pub knee: Vec2,
    pub end: Vec2,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Gait {
    pub limbs: Vec<Limb>,
    /// Seconds since it was made (or turned over from its other view).
    pub age: f32,
    /// Which way it faces, going through nought as it turns (-1..1).
    pub yaw: f32,
    /// Its springs' speeds, and how fast it's felt to be going.
    ride: f32,
    tilt: f32,
    felt: (f32, f32),
    surge: (f32, f32),
    /// A move's pose as it's followed (lifted, drawn back, tipped, its front
    /// legs raised), each with its speed.
    posed: [(f32, f32); 4],
    /// The surface it's going onto, and for how long.
    onto: f32,
    sure: f32,
    /// Till it shifts a foot (s), and how many steps it's taken.
    shift: f32,
    count: u32,
    /// The turned frame its body shows.
    frame: Option<f32>,
    /// From above: the way it's been going of late, and how fast it's
    /// turning to it.
    course: Vec2,
    turning: f32,
}

/// What its other view left, for this one to go on from.
#[derive(Component)]
pub(super) struct Carried {
    feet: Vec<Vec2>,
    heading: f32,
}

/// `x` toward `to` on a critically damped spring, about `lag` s behind; it
/// keeps its speed, so a blow or a landing carries it past.
pub(super) fn damp(x: f32, to: f32, speed: &mut f32, lag: f32, dt: f32) -> f32 {
    let omega = 2.0 / lag;
    let decay = (-omega * dt).exp();
    let (d, k) = (x - to, (*speed + omega * (x - to)) * dt);
    *speed = (*speed - omega * k) * decay;
    to + (d + k) * decay
}

fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn wrapped(a: f32) -> f32 {
    (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

/// 0..1, the same for the same `a` and `b`.
fn chance(a: u32, b: u32) -> f32 {
    (platypus_sim::rng::hash(&[a as u64, b as u64, 0x5C07]) % 10_000) as f32 / 10_000.0
}

impl Foot {
    /// Where its weight is: moving across from one foothold to the next.
    fn bears(&self) -> Vec2 {
        if self.t < 1.0 { self.from.lerp(self.to, ease(self.t)) } else { self.to }
    }
}

/// Two bones (`a`, `b`) from `hip` to `foot`, the foot `out` cells nearer
/// you than the hip, the knee up (`up`), folded `tuck` radians down to the
/// side. Its knee and foot as they're seen.
pub(super) fn bones(hip: Vec2, foot: Vec2, up: Vec2, out: f32, tuck: f32, a: f32, b: f32) -> (Vec2, Vec2) {
    let along = Vec2::new(up.y, -up.x);
    let flat = foot - hip;
    let most = a + b - 0.01;
    // (Stretched, it stands out less.)
    let out = out.min((most * most - flat.length_squared()).max(0.0).sqrt());
    let d = Vec3::new(flat.dot(along), flat.dot(up), out);
    let len = d.length().clamp((a - b).abs() + 0.01, most);
    let dir = d.normalize_or(Vec3::NEG_Y);
    let x = (a * a - b * b + len * len) / (2.0 * len);
    let h = (a * a - x * x).max(0.0).sqrt();
    let rise = (Vec3::Y - dir * dir.y).normalize_or(Vec3::X);
    // (Whichever way it folds, the same all the way round: no jump.)
    let across = dir.cross(rise);
    let seen = |p: Vec3| hip + along * p.x + up * p.y;
    (seen(dir * x + (rise * tuck.cos() + across * tuck.sin()) * h), seen(dir * len))
}

impl Legs {
    fn out(&self, i: usize) -> f32 {
        self.def.each.get(i).map_or(0.0, |l| l.out)
    }

    /// How far leg `i`'s stretched: 1, all the way (its depth counted).
    fn stretch(&self, i: usize, c: Vec2, foot: Vec2) -> f32 {
        let out = self.out(i) * 0.5;
        ((foot - self.hip(i, c)).length_squared() + out * out).sqrt() / self.def.full_reach()
    }

    /// Turned round: the feet stay, each now the leg's that rests nearest
    /// it.
    pub(super) fn swap_feet(&mut self) {
        for far in [false, true] {
            let mut legs: Vec<usize> = (0..self.feet.len()).filter(|&i| self.def.each[i].far == far && self.feet[i].retry < f32::MAX).collect();
            let along = self.along() * self.facing;
            let mut feet: Vec<(Foot, Limb)> = legs.iter().map(|&i| (self.feet[i], self.gait.limbs[i])).collect();
            feet.sort_by(|a, b| b.0.at.dot(along).total_cmp(&a.0.at.dot(along)));
            legs.sort_by(|&a, &b| self.def.each[b].lean.total_cmp(&self.def.each[a].lean));
            for (i, (foot, limb)) in legs.into_iter().zip(feet) {
                self.feet[i] = foot;
                self.gait.limbs[i] = limb;
            }
        }
    }

    /// The surface it's on turned to the one it holds, once it's held it a
    /// moment: at a corner it takes the floor and the wall in turn.
    pub(super) fn onto(&mut self, want: f32, put: bool, dt: f32) {
        if put {
            (self.surface, self.gait.onto, self.gait.sure) = (want, want, 0.0);
            return;
        }
        if wrapped(want - self.gait.onto).abs() < 0.05 {
            self.gait.sure = 0.0;
        } else {
            self.gait.sure += dt;
            if self.gait.sure > SURE {
                (self.gait.onto, self.gait.sure) = (want, 0.0);
            }
        }
        let d = wrapped(self.gait.onto - self.surface);
        self.surface = wrapped(self.surface + (d * (1.0 - (-14.0 * dt).exp())).clamp(-10.0 * dt, 10.0 * dt));
    }

    /// Where its body's carried: on springs from its feet. (Its grip, before
    /// a move's pose.)
    pub(super) fn carry(&mut self, middle: Vec2, half: Vec2, v: Vec2, pitch: f32, now: f32, dt: f32) -> Vec2 {
        let (along, off, f) = (self.along(), self.off(), self.facing);
        let base = -(off.x.abs() * half.x + off.y.abs() * half.y);
        let held: Vec<Vec2> = self.feet.iter().filter(|foot| foot.grips).map(|foot| foot.bears() - middle).map(|d| Vec2::new(d.dot(along) * f, d.dot(off))).collect();
        let n = held.len() as f32;
        let mean = if held.is_empty() { Vec2::new(0.0, base) } else { held.iter().sum::<Vec2>() / n };
        let speed = v.dot(along);
        let brisk = (self.gait.felt.0.abs() / 60.0).min(1.0);
        // (Up and down with its steps; standing, its breath.)
        let bob = (self.phase * 2.0 * std::f32::consts::TAU).sin() * 0.7 * brisk + (now * 2.3).sin() * 0.45 * (1.0 - brisk);
        let ride = self.def.ride;
        let floor = middle.dot(off) + base;
        let want = floor + (mean.y - base).clamp(-ride * 0.4, ride) + ride + bob;
        // (A step down off a cell's edge isn't a fall.)
        let aloft = self.air > 0.06;
        let mut y = self.ride.map_or(want, |r| r.dot(off));
        if self.ride.is_none() {
            self.gait.ride = 0.0;
        }
        if aloft {
            // (Falling, its body's its box; the spring takes up the speed,
            // so it dips as it lands.)
            y += (v.dot(off) - self.gait.ride) * dt;
            self.gait.ride += (v.dot(off) - self.gait.ride) * (dt * 20.0).min(1.0);
            y += (want - y) * (dt * 10.0).min(1.0);
        } else {
            y = damp(y, want, &mut self.gait.ride, RIDE, dt);
        }
        // (Never down in the floor, nor left behind.)
        let held_y = y.clamp((want - 9.0).max(floor + ride * 0.62), want + 9.0);
        if held_y != y {
            y = held_y;
            self.gait.ride = self.gait.ride.clamp(-60.0, 60.0);
        }
        // Setting off it sits back; stopping, it runs on a little.
        let felt = &mut self.gait.felt;
        felt.0 = damp(felt.0, speed, &mut felt.1, SURGE, dt);
        let back = ((felt.0 - speed) * 0.035).clamp(-4.0, 4.0);
        let sat = &mut self.gait.surge;
        sat.0 = damp(sat.0, back, &mut sat.1, SURGE * 0.6, dt);
        let surge = sat.0;
        let at = middle + off * (y - middle.dot(off)) + along * surge;
        self.ride = Some(at);
        // Its tilt: the line through its feet, nose down going fast.
        let (sxy, sxx) = held.iter().fold((0.0, 0.0), |(sxy, sxx), p| (sxy + (p.x - mean.x) * (p.y - mean.y), sxx + (p.x - mean.x).powi(2)));
        if held.len() >= 3 && sxx / n > 60.0 {
            self.slope = (sxy / sxx).atan();
        } else {
            self.slope *= 1.0 - (dt * 2.0).min(1.0);
        }
        let most = self.def.tilt.to_radians();
        let lean = (self.def.pitch * (speed * f / 100.0).clamp(-0.5, 2.0)).to_radians() + (surge * f * 1.2).to_radians();
        let want = (self.slope - lean).clamp(-most, most) - pitch.to_radians();
        // (A move's pose is quicker than the ground.)
        let lag = if pitch.abs() > 1.0 { TILT * 0.6 } else { TILT };
        self.tilt = damp(self.tilt, want, &mut self.gait.tilt, lag, dt);
        at
    }

    /// The turned frame for `angle` (degrees): the one it shows, till it's
    /// well into the next (no flicker between two).
    pub(super) fn frame_for(&mut self, angle: f32) -> usize {
        let step = 360.0 / crate::combat::TURNS as f32;
        let a = angle.to_radians();
        let shown = match self.gait.frame {
            Some(shown) if wrapped(a - shown.to_radians()).to_degrees().abs() < step * 0.7 => shown,
            _ => angle,
        };
        let index = crate::combat::Turned::index(shown);
        self.gait.frame = Some(crate::combat::Turned::angle_of(index));
        index
    }

    /// Where leg `i`'s foot would come down, `ahead` along the surface from
    /// its hip at `hip`: of the spots about there, the most level with the
    /// rest of its feet (over a crack, not in it).
    fn spot(&self, sim: &SimWorld, i: usize, hip: Vec2, ahead: f32) -> Option<Vec2> {
        let (along, off) = (self.along(), self.off());
        let out = self.out(i) * 0.5;
        let reach = (self.def.full_reach().powi(2) - out * out).sqrt() * 0.97;
        let mut best: Option<(f32, Vec2)> = None;
        for d in [0.0f32, 4.0, -4.0, 8.0, -8.0] {
            if let Some(p) = ground_at(sim, along, hip, ahead + d, reach) {
                let low = ((p - hip).dot(off) + self.def.ride).abs();
                let score = d.abs() * 0.5 + low * 0.35;
                if best.is_none_or(|(b, _)| score < b) {
                    best = Some((score, p));
                }
            }
        }
        best.map(|(_, p)| p).or_else(|| ground_under(sim, along, hip, ahead, reach))
    }

    /// How high a foot goes from `a` to `b`: over what's between.
    fn arc(&self, sim: &SimWorld, a: Vec2, b: Vec2, lift: f32) -> f32 {
        let off = self.off();
        (1..4).map(|k| {
            let p = a.lerp(b, k as f32 / 4.0);
            (0..5).map(|h| h as f32 * 4.0).find(|h| !solid(sim, p + off * (h + 1.0))).unwrap_or(16.0)
        })
        .fold(0.0, f32::max)
            + lift
    }

    /// Which side leg `i`'s on (from the side, near or far), and its turn in
    /// the cycle.
    fn place(&self, i: usize) -> (bool, f32) {
        match self.def.each.get(i) {
            Some(l) => (l.far, l.turn),
            // (From above, in pairs from the front: the same ripple.)
            None => (i % 2 == 1, ((self.def.count / 2).saturating_sub(1 + i / 2) as f32 * 0.56 + (i % 2) as f32 * 0.5).fract()),
        }
    }

    /// Where leg `i`'s foot rests from its hip, `lean` times as far out.
    fn rest(&self, i: usize, lean: f32) -> Vec2 {
        match self.def.each.get(i) {
            Some(l) => self.along() * l.lean * lean * self.facing,
            None => Vec2::from_angle(self.way(i)) * self.def.reach * 0.6,
        }
    }

    /// How far a foot at `at` is from resting `to` from its hip (from the
    /// side, along the surface).
    fn astray(&self, i: usize, c: Vec2, at: Vec2, to: Vec2) -> f32 {
        let d = at - self.hip(i, c) - to;
        if self.def.view == View::Side { d.dot(self.along()).abs() } else { d.length() }
    }

    /// Where leg `i`'s foot comes down, wanting to be `to` from its hip at
    /// `hip`.
    fn hold_at(&self, sim: &SimWorld, i: usize, hip: Vec2, to: Vec2, back: bool) -> Option<Vec2> {
        if self.def.view == View::Side {
            return self.spot(sim, i, hip, to.dot(self.along()));
        }
        let at = hip + to.clamp_length_max(self.def.reach * 0.93);
        if back
            && !solid(sim, at)
            && let Some(hold) = crate::creatures::gripped(&sim.world, at)
        {
            return Some(hold);
        }
        foothold(sim, hip, to.y.atan2(to.x), self.def.reach, back)
    }

    /// Lifts leg `i`'s foot, to come down in `time` s about `to` from where
    /// its hip will be.
    #[allow(clippy::too_many_arguments)]
    fn lift(&mut self, sim: &SimWorld, i: usize, c: Vec2, to: Vec2, go: Vec2, time: f32, lift: f32, back: bool) {
        let side = self.def.view == View::Side;
        let hip = self.hip(i, c) + self.goes(go, time);
        let at = self.hold_at(sim, i, hip, to, back);
        let from = self.feet[i].at;
        let arc = match at {
            Some(at) if side => self.arc(sim, from, at, lift),
            _ => lift,
        };
        let hang = if side { hip - self.off() * self.def.reach * 0.55 + to * 0.6 } else { hip + to };
        let foot = &mut self.feet[i];
        foot.from = from;
        foot.grips = at.is_some();
        foot.to = at.unwrap_or_else(|| open_toward(sim, hip, hang));
        foot.t = 0.0;
        foot.retry = 0.12;
        let limb = &mut self.gait.limbs[i];
        (limb.time, limb.arc, limb.swung) = (time.max(0.03), arc, true);
        self.gait.count = self.gait.count.wrapping_add(1);
    }

    /// How far the body goes in `time` s at `go` (from the side, up the
    /// slope it's on).
    fn goes(&self, go: Vec2, time: f32) -> Vec2 {
        let d = go * time;
        if self.def.view == View::Above {
            return d;
        }
        d + self.off() * d.dot(self.along()) * self.facing * self.slope.tan().clamp(-1.2, 1.2)
    }

    /// Is there anything under leg `i`'s foot?
    fn stands(&self, sim: &SimWorld, at: Vec2, back: bool) -> bool {
        if self.def.view == View::Side {
            return supported(sim, at, self.off());
        }
        back && crate::creatures::gripped(&sim.world, at).is_some() || [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y].iter().any(|d| solid(sim, at + *d * 1.5))
    }

    /// Its steps, holding a surface, or (`back`) the wall behind.
    pub(super) fn scuttle(&mut self, sim: &SimWorld, c: Vec2, v: Vec2, back: bool, now: f32, dt: f32) {
        let n = self.feet.len();
        let side = self.def.view == View::Side;
        let (along, off) = (self.along(), self.off());
        let go = if side { along * v.dot(along) } else { v };
        let speed = go.length();
        let (stride, lift, lean) = self.def.gait(speed);
        let duty = DUTY.0 + (DUTY.1 - DUTY.0) * (speed / 150.0).min(1.0);
        let moving = speed > STILL;
        let rate = (speed * duty / stride.max(1.0)).min(FASTEST);
        if moving {
            self.phase = (self.phase + rate * dt).fract();
        }
        let ahead = if moving { go / speed * stride * 0.5 } else { Vec2::ZERO };
        let way = go.normalize_or(along);
        let time = if moving { ((1.0 - duty) / rate.max(0.01)).clamp(self.def.step * 0.75, self.def.step * 2.0) } else { self.def.step * 1.6 };
        // (Each step a little off the last: no two alike.)
        let next = |legs: &Legs, i: usize| legs.rest(i, lean) + ahead + way * (chance(i as u32, legs.gait.count) - 0.5) * 6.0;
        // Those in the air, on their way.
        for i in 0..n {
            if self.feet[i].t >= 1.0 {
                continue;
            }
            let left = (1.0 - self.feet[i].t) * self.gait.limbs[i].time;
            let e = ease(self.feet[i].t);
            // (The body's gone another way than it was going, or the spot's
            // gone: another, from where the foot is now.)
            if self.feet[i].grips && e < 0.75 {
                let went = self.goes(go, left);
                let (hip, want, to) = (self.hip(i, c) + went, self.rest(i, lean) + ahead, self.feet[i].to);
                if (self.astray(i, c + went, to, want) > 16.0 + stride * 0.3 || !self.stands(sim, to, back))
                    && let Some(new) = self.hold_at(sim, i, hip, want, back)
                {
                    let base = self.feet[i].from.lerp(to, e);
                    self.feet[i].from = (base - new * e) / (1.0 - e);
                    self.feet[i].to = new;
                }
            }
            let limb = self.gait.limbs[i];
            let foot = &mut self.feet[i];
            foot.t = (foot.t + dt / limb.time).min(1.0);
            // (Up quickly, forward, and set down; from above, lifted toward
            // you, it's drawn in a little.)
            let base = foot.from.lerp(foot.to, ease(foot.t));
            let up = if side { off * limb.arc } else { (c - base) * 0.12 };
            foot.at = base + up * (std::f32::consts::PI * foot.t.powf(0.8)).sin();
            if foot.t >= 1.0 {
                foot.at = foot.to;
            }
        }
        let aloft = |legs: &Legs| legs.feet.iter().filter(|f| f.t < 1.0).count();
        for i in 0..n {
            let p = (self.phase + self.place(i).1).fract();
            if p < duty {
                self.gait.limbs[i].swung = false;
            }
            let foot = self.feet[i];
            if foot.t < 1.0 || foot.retry == f32::MAX {
                continue;
            }
            self.feet[i].retry = (foot.retry - dt).max(0.0);
            if !foot.grips {
                // (Holding nothing: it feels about for something.)
                if foot.retry <= 0.0 {
                    let to = next(self, i);
                    self.lift(sim, i, c, to, go, 0.09, lift * 0.4, back);
                }
                continue;
            }
            let stretch = self.stretch(i, c, foot.at);
            let turn = moving && p >= duty && !self.gait.limbs[i].swung;
            let torn = stretch > 1.0 || stretch > 0.94 && aloft(self) < n / 2;
            if turn || torn || !self.stands(sim, foot.at, back) {
                let to = next(self, i);
                self.lift(sim, i, c, to, go, if torn && !turn { time * 0.8 } else { time }, lift, back);
            }
        }
        if moving {
            self.gait.shift = 1.0;
            return;
        }
        // Standing: the foot furthest out of place, two at once at most and
        // never two of a side.
        let free = |legs: &Legs, i: usize| (0..n).all(|j| legs.feet[j].t >= 1.0 || legs.place(j).0 != legs.place(i).0 && aloft(legs) < 2);
        let astray = |legs: &Legs, i: usize| legs.astray(i, c, legs.feet[i].at, legs.rest(i, 1.0));
        let worst = (0..n).filter(|&i| self.feet[i].grips && self.feet[i].t >= 1.0).max_by(|&a, &b| astray(self, a).total_cmp(&astray(self, b)));
        if let Some(i) = worst
            && astray(self, i) > if side { SLACK } else { SLACK * 2.0 }
            && self.feet[i].retry <= 0.0
            && free(self, i)
        {
            let to = self.rest(i, 1.0);
            self.lift(sim, i, c, to, Vec2::ZERO, time, lift * 0.7, back);
            // (Where it can't rest nearer, it's left a while.)
            self.feet[i].retry = time + 0.6;
        }
        // Now and then one shifts.
        self.gait.shift -= dt;
        if self.gait.shift <= 0.0 && aloft(self) == 0 && n > 0 {
            let roll = chance(self.gait.count, now.to_bits());
            self.gait.shift = 0.7 + 2.6 * roll;
            let i = (roll * 997.0) as usize % n;
            if self.feet[i].grips {
                let to = self.rest(i, 1.0) + along * (roll - 0.5) * 14.0;
                self.lift(sim, i, c, to, Vec2::ZERO, time * 1.2, lift * 0.8, back);
            }
        }
    }

    /// Every leg's knee and foot as drawn.
    pub(super) fn limbs_now(&mut self, sim: &SimWorld, c: Vec2, dt: f32) {
        let (a, b) = (self.def.reach * self.def.upper, self.def.reach * (1.0 - self.def.upper));
        let side = self.def.view == View::Side;
        let up = self.off();
        for i in 0..self.feet.len() {
            let (hip, foot) = (self.hip(i, c), self.feet[i].shown);
            let (knee, end) = if side {
                let out = self.out(i);
                let tuck = self.gait.limbs[i].tuck;
                let folds = [0.0f32, 0.4, 0.8, 1.2, 1.5];
                let want = folds.into_iter().find(|t| !solid(sim, bones(hip, foot, up, out, *t, a, b).0)).unwrap_or(1.5);
                let tuck = tuck + (want - tuck) * (dt * 14.0).min(1.0);
                self.gait.limbs[i].tuck = tuck;
                bones(hip, foot, up, out, tuck, a, b)
            } else {
                // From above: bowed out from the body, forward for the front
                // two pairs, back for the hind two.
                let d = foot - hip;
                let len = d.length().clamp((a - b).abs() + 0.01, a + b - 0.01);
                let dir = d.normalize_or(Vec2::from_angle(self.way(i)));
                let x = (a * a - b * b + len * len) / (2.0 * len);
                // (Near its hip the foot's under the body: the knee's up at
                // you, not out to a side.)
                let x = x.clamp(-len, len);
                let h = (a * a - x * x).max(0.0).sqrt() * 0.6 * ease((d.length() / (self.def.reach * 0.55)).min(1.0));
                let bow = if i.is_multiple_of(2) { 1.0 } else { -1.0 } * if i / 2 * 2 < self.def.count / 2 { 1.0 } else { -1.0 };
                (hip + dir * x + dir.perp() * h * bow, hip + dir * len)
            };
            (self.gait.limbs[i].knee, self.gait.limbs[i].end) = (knee, end);
        }
    }

    /// From above: turned to the way it's been going of late, with some
    /// weight (its way zigzags a cell or two at a time: it doesn't).
    /// A move at something (`at`, from its middle) turns it to that.
    pub(super) fn head(&mut self, v: Vec2, at: Option<Vec2>, dt: f32) {
        self.gait.course += (v - self.gait.course) * (1.0 - (-dt / 0.15).exp());
        let course = at.map_or(self.gait.course, |at| at.normalize_or_zero() * 100.0);
        if course.length() > 15.0 {
            let d = wrapped(course.y.atan2(course.x) - self.heading);
            self.heading = wrapped(damp(self.heading, self.heading + d, &mut self.gait.turning, 0.16, dt));
        } else {
            self.gait.turning *= (-dt * 8.0).exp();
        }
    }

    /// Its yaw eased round to the way it faces.
    pub(super) fn turn_round(&mut self, dt: f32) {
        self.gait.age += dt;
        let d = self.facing - self.gait.yaw;
        self.gait.yaw += d.clamp(-2.0 / TURN * dt, 2.0 / TURN * dt);
    }

    /// How far its drawn feet are behind where the steps put them (s).
    pub(super) fn foot_lag(&self) -> f32 {
        if self.def.scuttle { LAG } else { foot_lag() }
    }

    /// What its other view goes on from.
    pub(super) fn carried(&self) -> Carried {
        let heading = if self.def.view == View::Above {
            self.heading
        } else if self.facing < 0.0 {
            self.surface + std::f32::consts::PI - self.tilt
        } else {
            self.surface + self.tilt
        };
        Carried { feet: self.feet.iter().map(|f| f.shown).collect(), heading }
    }

    /// Goes on from its other view: its body the way it was, each foot from
    /// the nearest of the old ones.
    pub(super) fn go_on(&mut self, from: Option<&Carried>, v: Vec2) {
        let n = self.feet.len();
        self.gait.limbs = vec![Limb { time: 0.1, ..default() }; n];
        self.gait.yaw = self.facing;
        self.gait.shift = 1.0;
        let Some(from) = from else {
            self.gait.age = 1.0;
            if v.length() > 9.0 {
                self.heading = v.y.atan2(v.x);
            }
            return;
        };
        self.heading = from.heading;
        self.gait.course = v;
        let mut old = from.feet.clone();
        // (A step each to where it goes now, one after another.)
        for (i, f) in self.feet.iter_mut().enumerate() {
            let nearest = (0..old.len()).min_by(|&a, &b| old[a].distance(f.at).total_cmp(&old[b].distance(f.at)));
            if let Some(j) = nearest {
                let was = old.swap_remove(j);
                (f.from, f.at, f.shown, f.t) = (was, was, was, 0.0);
                let limb = &mut self.gait.limbs[i];
                (limb.time, limb.arc) = (0.1 + 0.08 * chance(i as u32, was.x.to_bits()), 4.0);
            }
        }
    }
}

/// A spider's leg, hip to knee to foot: a stout thigh, a thinner shin bent a
/// little out, a fine foot; its joints banded, lit along the top, outlined
/// (a far one: flat, in the dark).
pub(super) fn limb([hip, knee, foot]: [Vec2; 3], up: Vec2, thick: f32, [leg, joint, line]: [[u8; 4]; 3], far: bool, out: &mut Vec<(IVec2, [u8; 4])>) {
    let shin = foot - knee;
    let across = shin.perp().normalize_or_zero();
    // (Bent away from the body.)
    let away = if across.dot(knee - hip) < 0.0 { -across } else { across };
    let ankle = knee + shin * 0.6 + away * shin.length() * 0.07;
    let r = thick * 0.5;
    let bones = [(hip, knee, r * 0.82, r * 0.62), (knee, ankle, r * 0.62, r * 0.4), (ankle, foot, r * 0.36, 0.4)];
    if !far {
        for (a, b, ra, rb) in bones {
            stroke(a, b, ra + 0.75, rb + 0.75, line, out);
        }
    }
    for (a, b, ra, rb) in bones {
        stroke(a, b, ra, rb, leg, out);
    }
    if !far {
        let lit = leg.map(|c| (c as f32 * 1.45).min(255.0) as u8);
        for (a, b, ra, _) in &bones[..2] {
            let n = (b - a).perp().normalize_or_zero();
            let n = if n.dot(up) < 0.0 { -n } else { n };
            stroke(a.lerp(*b, 0.1) + n * ra * 0.5, a.lerp(*b, 0.8) + n * ra * 0.35, 0.45, 0.4, lit, out);
        }
    }
    stroke(knee, knee.lerp(ankle, 0.12), r * 0.6, r * 0.55, joint, out);
    stroke(ankle, ankle, r * 0.4, r * 0.4, joint, out);
}

impl Gait {
    /// A move's pose, followed with some weight.
    pub fn pose(&mut self, rear: &mut Rear, dt: f32) {
        for (it, (at, speed)) in [&mut rear.lift, &mut rear.back, &mut rear.pitch, &mut rear.paw].into_iter().zip(&mut self.posed) {
            *at = damp(*at, *it, speed, POSE, dt);
            *it = *at;
        }
    }
}

/// Is there anything under a foot at `p`?
fn supported(sim: &SimWorld, p: Vec2, off: Vec2) -> bool {
    [0.5, 1.5, 2.5].iter().any(|d| solid(sim, p - off * *d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_knee_goes_over_smoothly_as_the_foot_passes_under_the_hip() {
        // The foot 13 under the hip, from 40 behind it to 40 ahead, a cell
        // at a time: no knee jumps, and it's always up over the line.
        let hip = Vec2::ZERO;
        for (out, most) in [(12.0, 5.0), (26.0, 2.5)] {
            let mut last: Option<Vec2> = None;
            for x in -40..=40 {
                let foot = Vec2::new(x as f32, -13.0);
                let (knee, end) = bones(hip, foot, Vec2::Y, out, 0.0, 31.0, 31.0);
                assert!(end.distance(foot) < 0.05, "{end} for {foot}");
                assert!(knee.y > 0.0, "a knee under the hip: {knee}");
                if let Some(l) = last {
                    assert!(knee.distance(l) < most, "{} cells in one, out {out}, at {x}", knee.distance(l));
                }
                last = Some(knee);
            }
        }
        // (Folded down under a low roof, the same.)
        for out in [12.0, 26.0] {
            let knees: Vec<Vec2> = (-40..=40).map(|x| bones(hip, Vec2::new(x as f32, 6.0), Vec2::Y, out, 0.8, 31.0, 31.0).0).collect();
            assert!(knees.windows(2).all(|w| w[0].distance(w[1]) < 6.0), "{knees:?}");
        }
        // Past its reach, the leg's straight and the foot comes with it.
        let (_, end) = bones(hip, Vec2::new(90.0, 0.0), Vec2::Y, 20.0, 0.0, 31.0, 31.0);
        assert!((end.length() - 62.0).abs() < 0.1, "{end}");
    }

    #[test]
    fn a_spring_gets_there_and_a_blow_carries_it_past() {
        let (mut x, mut v) = (0.0, 0.0);
        for _ in 0..60 {
            x = damp(x, 10.0, &mut v, RIDE, 1.0 / 60.0);
            assert!(x <= 10.0 + 1e-3);
        }
        assert!((x - 10.0).abs() < 0.05, "{x}");
        v = -300.0;
        let low = (0..60).map(|_| { x = damp(x, 10.0, &mut v, RIDE, 1.0 / 60.0); x }).fold(f32::MAX, f32::min);
        assert!((-5.0..7.0).contains(&low), "{low}");
        assert!((x - 10.0).abs() < 0.05, "{x}");
        // (The same however the time's cut up.)
        let (mut one, mut many, mut a, mut b) = (0.0, 0.0, 0.0, 0.0);
        one = damp(one, 10.0, &mut a, RIDE, 0.05);
        for _ in 0..10 {
            many = damp(many, 10.0, &mut b, RIDE, 0.005);
        }
        assert!((one - many).abs() < 0.01, "{one} {many}");
    }
}
