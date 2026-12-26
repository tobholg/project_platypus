//! The Hollow walks on four planted grips. Its hands can let go to knock,
//! reach and strike. Draw the bones and their damage capsules together.
use super::{CreatureSprite, Hollow, Layer, LayerSprites, Legs, LimbLayer, scuttle};
use crate::creatures::body::parts::{Part, PartKind, Parts};
use crate::creatures::custom::hollow::Posture;
use bevy::prelude::*;

#[derive(Component, Default)]
pub(super) struct Skin {
    layer: Layer,
    rise: (f32, f32),
    pinna: (f32, f32),
    neck: (f32, f32),
    coil: (f32, f32),
    flight: (f32, f32),
    /// On the wall behind: how far it's turned its back to us (0..1), its
    /// head from its heading (radians).
    flat: (f32, f32),
    look: (f32, f32),
}

fn ease(s: &mut (f32, f32), want: f32, lag: f32, dt: f32) -> f32 {
    s.0 = scuttle::damp(s.0, want, &mut s.1, lag, dt);
    s.0
}

type Ink = [u8; 4];
const RAMP: [Ink; 9] = [
    [28, 21, 32, 255],
    [53, 41, 55, 255],
    [79, 62, 78, 255],
    [110, 90, 103, 255],
    [146, 124, 132, 255],
    [185, 162, 157, 255],
    [211, 193, 179, 255],
    [231, 218, 198, 255],
    [248, 235, 207, 255],
];
const GUM: Ink = [113, 39, 50, 255];

#[derive(Default)]
struct Figure {
    ink: Vec<(IVec2, Ink)>,
    parts: Vec<Part>,
    origin: Vec2,
}

impl Figure {
    fn hit(&mut self, a: Vec2, b: Vec2, r: f32, kind: PartKind, mult: f32) {
        self.parts.push(Part { a: self.origin + a, b: self.origin + b, r, kind, mult, limb: None });
    }

    fn line(&mut self, a: Vec2, b: Vec2, c: Ink) {
        let n = (a - b).abs().max_element().ceil().max(1.0) as usize;
        for i in 0..=n {
            self.ink.push((a.lerp(b, i as f32 / n as f32).floor().as_ivec2(), c));
        }
    }

    // A tapered volume in the same colour ramp as the authored poses.
    // A constant overhead key keeps the underside dark as the body turns.
    fn form(&mut self, a: Vec2, b: Vec2, r: f32, end: f32, tone: usize) {
        self.shape(a, b, r, end, tone, true);
    }

    /// Volumes that are one body: every outline first, then all they hold,
    /// so no rim runs between them.
    fn welded(&mut self, forms: &[(Vec2, Vec2, f32, f32, usize)]) {
        for rim in [true, false] {
            for &(a, b, r, end, tone) in forms {
                self.shape(a, b, r, end, tone, rim);
            }
        }
    }

    fn shape(&mut self, a: Vec2, b: Vec2, r: f32, end: f32, tone: usize, rim: bool) {
        let pad = Vec2::splat(r.max(end) + 1.0);
        let lo = (a.min(b) - pad).floor().as_ivec2();
        let hi = (a.max(b) + pad).ceil().as_ivec2();
        let axis = b - a;
        let inv = 1.0 / axis.length_squared().max(0.01);
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let at = IVec2::new(x, y);
                let p = at.as_vec2() + 0.5;
                let t = ((p - a).dot(axis) * inv).clamp(0.0, 1.0);
                let d = p - a - axis * t;
                let radius = r + (end - r) * t;
                if d.length_squared() > (radius + if rim { 0.67 } else { 0.0 }).powi(2) {
                    continue;
                }
                let light = (d.y - 0.4 * d.x) / radius;
                let i = if d.length_squared() > radius * radius {
                    0
                } else if light > 0.55 {
                    tone + 1
                } else if light > 0.05 {
                    tone
                } else if light > -0.56 {
                    tone - 1
                } else {
                    tone - 2
                };
                self.ink.push((at, RAMP[i]));
            }
        }
    }

    fn head(&mut self, skull: Vec2, x: Vec2, y: Vec2, fan: f32, gape: f32) {
        let pt = |a: f32, b: f32| skull + x * a + y * b;
        if fan > 0.035 {
            for (dx, dy) in [(-11., 2.), (-12., 7.), (-9., 12.), (-5., 15.)] {
                let tip = pt(-3. + (dx + 3.) * fan, 1. + dy * fan);
                self.form(pt(-3., 1.), tip, 2.2, 1.05, 3);
                self.line(pt(-3., 1.), tip, RAMP[6]);
            }
        }
        self.form(pt(0., 1.), pt(5., 1.), 5.7, 4.3, 5);
        self.form(pt(0., 2.), pt(8., 0.), 4.6, 2.7, 6);
        self.form(pt(6., 1.), pt(10., -1.), 3.3, 1.4, 6);
        self.line(pt(-3., 1.), pt(-2., -2.), RAMP[2]);
        self.line(pt(1., 4.7), pt(5., 3.6), RAMP[7]);
        for i in 1..=10 {
            let t = i as f32;
            let high = if i < 4 { -1. } else { -2. };
            let low = high - 1. - gape * t * 0.1;
            self.line(pt(t, high), pt(t, low), if i < 5 { RAMP[0] } else { GUM });
            if i > 4 && i % 2 == 0 && gape > 1.0 {
                self.line(pt(t, high), pt(t, high - 1.), RAMP[8]);
            }
            if i < 10 {
                self.line(pt(t, low - 1.), pt(t, low - 2.), RAMP[4]);
                self.line(pt(t, low - 1.), pt(t, low - 1.), RAMP[6]);
            }
        }
        self.hit(skull, pt(7., 0.), 5.8, PartKind::Weak, 1.22);
    }

    fn body(&mut self, legs: &Legs, s: &mut Skin, p: Posture, dt: f32, now: f32) {
        let rise = ease(&mut s.rise, p.rise, 0.19, dt);
        let ears = ease(&mut s.pinna, p.ears, 0.12, dt);
        let neck = ease(&mut s.neck, p.reach, 0.15, dt);
        let coil = ease(&mut s.coil, p.coil, 0.095, dt);
        let flight = ease(&mut s.flight, p.leap, 0.053, dt);
        let up = legs.turn(Vec2::Y);
        let yaw = legs.gait.yaw;
        let front = -up.perp() * yaw;
        let (grip, ..) = legs.body_drawn();
        let c = grip - self.origin;
        let breath = (now * 3.15).sin() * 0.45;
        let hips = c - front * (10. - 3. * rise) + up * (rise * 5. - 0.6 + flight * 2.);
        let shoulder = c + front * (3. - 4. * rise - coil * 3.) + up * (5. + 19. * rise - 3. * coil + breath);
        let skull = shoulder + front * (9. - 3. * rise + neck * 3.) + up * (-5. + 14. * rise + neck * 2.5 + p.sniff * 3.5 + ears * 2. + flight * 4.);
        let turn = -0.16 + rise * 0.83 + ears * 0.16 * (now * 6.2).sin() + p.sniff * 0.38 + flight * 0.32 + coil * 0.24;
        let knot = shoulder - front * 3.;
        let spine = (shoulder - hips).normalize_or(up);
        let back = spine.perp() * yaw;
        for far in [true, false] {
            let j = usize::from(far);
            let tone = if far { 3 } else { 5 };
            if !far {
                self.form(hips, knot, 3.9, 6.8, 4);
                self.form(knot, shoulder, 6.7, 5.8, 5);
                self.form(shoulder, skull, 4.2, 3.5, 4);
                self.hit(hips, shoulder, 6., PartKind::Segment, 1.);
                self.hit(shoulder, skull, 4., PartKind::Segment, 1.);
                for i in 0..3 {
                    let at = knot - spine * (i as f32 * 2.8);
                    self.line(at + back * 3., at - back * 2. - spine, RAMP[3]);
                    self.line(at - back * 2. - spine, at - back * 4.2 + spine, RAMP[2]);
                    self.line(at + back * 2. + spine, at - back + spine, RAMP[5]);
                }
                for i in 0..5 {
                    let t = i as f32 / 4.;
                    let at = hips.lerp(knot, t) + back * (3.2 + (t * 2.28).sin() * 4.5);
                    self.form(at - back * 2., at, 1.85, 1.55, 4);
                    self.line(at, at + back, RAMP[7]);
                }
            }
            // Knees fold forward. Hands and feet keep distinct bend axes
            // through a turn, even when the foot is directly under the hip.
            let foot = (legs.feet[2 + j].shown - self.origin).lerp(hips - front * (20. - j as f32 * 6.) - up * 6., flight);
            let ankle = foot - front * 3.1 + up * 3.;
            let (knee, heel) = scuttle::bones(hips, ankle, front.normalize_or(Vec2::X), 6., 0.55, 11., 12.);
            self.form(knee, heel, 2.05, 1.4, tone - 1);
            self.form(heel, foot, 1.5, 1., tone);
            self.form(hips, knee, 3.6, 2.1, tone);
            self.line(foot, foot + front * 4., RAMP[tone]);
            self.hit(hips, knee, 3., PartKind::Leg, 0.75);
            self.hit(knee, foot, 2., PartKind::Leg, 0.75);
            let shoulder = shoulder + up * if far { -1.0 } else { 0.7 };
            let planted = legs.feet[j].shown - self.origin + up * 2.2;
            let hang = shoulder - up * (26. - j as f32 * 2.) + front * (6. + j as f32 * 6.);
            let mut wrist = planted.lerp(hang, rise);
            if !far {
                wrist += up * p.knock * 8.;
            }
            let strike = if p.far == far { p.sweep } else { 0.0 };
            let extension = flight.max(strike);
            let paw = c + p.direction * (27. - j as f32 * 3.) + up * (if far { 2. } else { -2. });
            wrist = wrist.lerp(paw, extension);
            let (elbow, end) = scuttle::bones(shoulder, wrist, -front.normalize_or(Vec2::X), 8., 0.83, 13., 15.);
            self.form(elbow, end, 2., 1.35, tone - 1);
            self.form(shoulder, elbow, 2.95, 1.8, tone);
            self.form(end - front, end + front, 1.45, 1.1, tone);
            for i in 0..3 {
                let knuckle = end + front * (2. + 1.9 * i as f32) + up * (i as f32 - 1.);
                let tip = knuckle + front - up * (1.4 + i as f32 + extension * 2.);
                self.line(end, knuckle, RAMP[tone]);
                self.line(knuckle, tip, RAMP[tone - 1]);
                self.line(tip, tip + front, RAMP[tone + 1]);
            }
            self.hit(shoulder, elbow, 2.7, PartKind::Arm, 0.8);
            self.hit(elbow, end, 2.1, PartKind::Arm, 0.8);
        }
        self.head(
            skull,
            front * turn.cos() + up * turn.sin(),
            up * turn.cos() - front * turn.sin(),
            ears,
            0.5 + coil * 5. + flight * 8. + p.sweep * 3.,
        );
    }
}

/// Two bones from `a` to `b` on the wall, bent toward `out`: the joint, and
/// where they end. (The joint stands off the wall toward us: it's seen a
/// little nearer the line than it is.)
fn splay(a: Vec2, b: Vec2, out: Vec2, upper: f32, lower: f32) -> (Vec2, Vec2) {
    let d = b - a;
    let len = d.length().clamp((upper - lower).abs() + 0.01, upper + lower - 0.01);
    let dir = d.normalize_or(out);
    let x = (upper * upper - lower * lower + len * len) / (2.0 * len);
    let bow = (upper * upper - x * x).max(0.0).sqrt() * 0.82;
    let side = if dir.perp().dot(out) < 0.0 { -dir.perp() } else { dir.perp() };
    (a + dir * x + side * bow, a + dir * len)
}

impl Figure {
    /// A hand or a foot spread on the rock: long digits, a claw on each.
    fn digits(&mut self, at: Vec2, way: Vec2, n: usize, long: f32, tone: usize) {
        self.form(at - way * 0.8, at + way * 0.8, 1.7, 1.4, tone);
        for i in 0..n {
            let u = i as f32 / (n - 1) as f32 * 2.0 - 1.0;
            let dir = Vec2::from_angle(u * 0.72).rotate(way);
            let tip = at + dir * long * (1.0 - 0.18 * u * u);
            self.line(at + dir, tip, RAMP[tone]);
            self.line(tip, tip + dir, RAMP[tone + 2]);
        }
    }

    /// On the wall behind, seen from over its back: spread on it, elbows
    /// and knees out. Its shoulders swing after the hand that's ahead, its
    /// hips after the foot, the spine bending between.
    fn wall(&mut self, legs: &Legs, s: &mut Skin, p: Posture, dt: f32, now: f32) {
        let ears = ease(&mut s.pinna, p.ears, 0.12, dt);
        let neck = ease(&mut s.neck, p.reach, 0.15, dt);
        let coil = ease(&mut s.coil, p.coil, 0.095, dt);
        // (Narrow as it turns over from its side.)
        let wide = 0.45 + 0.55 * ease(&mut s.flat, 1.0, 0.12, dt);
        let h = Vec2::from_angle(legs.heading);
        let l = h.perp();
        let c = legs.body_drawn().0 - self.origin;
        let feet: [Vec2; 4] = std::array::from_fn(|i| legs.feet[i].shown - self.origin);
        let breath = (now * 3.15).sin() * 0.3;
        let swing = |a: Vec2, b: Vec2| ((a - b).dot(h) * 0.021).clamp(-0.46, 0.46);
        let drift = |a: Vec2, b: Vec2| (((a + b) * 0.5 - c).dot(l) * 0.28).clamp(-3.0, 3.0);
        let (arms, hips) = (swing(feet[0], feet[1]), swing(feet[2], feet[3]));
        let chest = c + h * (6.0 - coil * 2.0) + l * drift(feet[0], feet[1]);
        let pelvis = c - h * (11.5 - coil * 3.5) + l * drift(feet[2], feet[3]);
        // (Its shoulders' and hips' left.)
        let (across, below) = (Vec2::from_angle(-arms).rotate(l), Vec2::from_angle(-hips).rotate(l));
        let (upper, lower) = (-across.perp(), -below.perp());
        let waist = (chest - upper * 7.5 + pelvis + lower * 4.0) * 0.5;
        // Its legs, frog-wise, under the body; then the body over them.
        for (i, side) in [(2, 1.0), (3, -1.0)] {
            let hip = pelvis + below * side * 3.4 * wide;
            let foot = feet[i];
            let (knee, end) = splay(hip, foot, l * side + h * 0.55, 13.0, 15.0);
            let way = ((end - knee).normalize_or(-h) * 0.5 + l * side * 0.8).normalize_or(l);
            self.digits(end, way, 3, if legs.feet[i].t < 1.0 { 3.2 } else { 5.2 }, 3);
            self.form(knee, end, 2.0, 1.3, 3);
            self.form(hip, knee, 3.5, 2.1, 4);
            self.hit(hip, knee, 3., PartKind::Leg, 0.75);
            self.hit(knee, end, 2., PartKind::Leg, 0.75);
        }
        self.welded(&[
            (pelvis + below * 2.6 * wide, pelvis - below * 2.6 * wide, 3.3, 3.3, 4),
            (pelvis, waist, 3.6 * wide + 0.6, 3.3, 4),
            (waist, chest - upper * 2.5, 3.5, (7.0 + breath) * wide, 4),
            (chest - upper * 2.5, chest + upper * 1.5, (7.0 + breath) * wide, 5.8 * wide, 4),
        ]);
        self.hit(pelvis, waist, 4.6, PartKind::Segment, 1.);
        self.hit(waist, chest, 6., PartKind::Segment, 1.);
        // Ribs, out from the spine and back.
        for i in 0..3 {
            let t = i as f32;
            let at = chest - upper * (2.4 + t * 2.9);
            for side in [1.0, -1.0] {
                let out = (6.2 - t * 1.1) * wide;
                self.line(at + across * side * 2.0, at + across * side * out - upper * 1.4, RAMP[2]);
            }
        }
        // Its arms, over the body: hung from the shoulder blades.
        for (i, side) in [(0, 1.0), (1, -1.0)] {
            let shoulder = chest + across * side * 5.8 * wide + upper * 1.8;
            let mut hand = feet[i];
            // (Lifted off the rock to rap on it.)
            if side < 0.0 {
                hand += (shoulder - hand) * 0.34 * p.knock;
            }
            let (elbow, end) = splay(shoulder, hand, l * side - h * 0.35, 14.0, 16.0);
            let way = ((end - elbow).normalize_or(h) * 0.6 + h * 0.7).normalize_or(h);
            self.digits(end, way, 4, if legs.feet[i].t < 1.0 { 4.0 } else { 6.4 }, 4);
            self.form(elbow, end, 1.95, 1.3, 4);
            self.form(shoulder, elbow, 2.9, 1.8, 5);
            self.form(chest + across * side * 3.0 * wide - upper * 0.8, shoulder, 1.7, 2.6, 5);
            self.hit(shoulder, elbow, 2.7, PartKind::Arm, 0.8);
            self.hit(elbow, end, 2.1, PartKind::Arm, 0.8);
        }
        // Its head: to what it heeds, or feeling slowly from side to side.
        let nape = chest + upper * 5.0;
        let want = match p.heeds {
            Some(at) => {
                let to = at - self.origin - nape;
                h.angle_to(to.normalize_or(h)).clamp(-1.25, 1.25)
            }
            None => (now * 0.83).sin() * 0.42,
        } + p.sniff * (now * 13.0).sin() * 0.22;
        let look = ease(&mut s.look, want, 0.16, dt);
        let x = Vec2::from_angle(look).rotate(h);
        let y = x.perp();
        let skull = nape + (h + x).normalize_or(h) * (5.4 + neck * 2.6 + p.sniff * 1.8 - coil * 2.0);
        self.form(chest + upper * 3.0, skull, 3.3, 2.9, 4);
        // Its backbone, over all of it, from the tail to the skull.
        let knobs = 9;
        for i in 0..knobs {
            let t = i as f32 / (knobs - 1) as f32;
            let (a, b, d) = (pelvis - lower * 2.5, waist, nape + (skull - nape) * 0.4);
            // (Through the waist: a bend, not a corner.)
            let mid = b * 2.0 - (a + d) * 0.5;
            let at = a.lerp(mid, t).lerp(mid.lerp(d, t), t);
            self.line(at - Vec2::Y, at - Vec2::Y, RAMP[2]);
            self.line(at, at, RAMP[7]);
            self.line(at + Vec2::X, at + Vec2::X, RAMP[6]);
        }
        let pt = |a: f32, b: f32| skull + x * a + y * b;
        // (Its ears' fans, one each side, opened to listen.)
        for side in [1.0, -1.0] {
            let open = 0.22 + 0.78 * ears;
            let flutter = ears * (now * 6.2 + side).sin() * 0.6;
            for (dx, dy) in [(-7.5, 5.5), (-5.0, 10.0), (-1.0, 12.5)] {
                let tip = pt(-1.5 + dx * (0.6 + 0.4 * open), (2.5 + dy * open + flutter) * side);
                self.form(pt(-1.0, 2.0 * side), tip, 1.7, 0.8, 3);
                self.line(pt(-1.0, 2.5 * side), tip, RAMP[5]);
            }
        }
        self.welded(&[(pt(-0.5, 0.), pt(2.0, 0.), 5.1, 4.7, 6), (pt(2.0, 0.), pt(8.5, 0.), 4.0, 2.1, 6)]);
        // (The seam over its crown, and where eyes would be: skin.)
        self.line(pt(-3., 0.), pt(3., 0.), RAMP[5]);
        for side in [1.0, -1.0] {
            self.line(pt(3.6, 2.1 * side), pt(5.2, 1.8 * side), RAMP[3]);
        }
        self.hit(skull, pt(7., 0.), 5.4, PartKind::Weak, 1.22);
        self.shadow();
    }

    /// What it's on is close behind: its shadow on it, down from the light.
    fn shadow(&mut self) {
        let mut cast: Vec<IVec2> = self.ink.iter().map(|(at, _)| *at + IVec2::new(1, -3)).collect();
        cast.sort_unstable_by_key(|p| (p.y, p.x));
        cast.dedup();
        let body = std::mem::take(&mut self.ink);
        self.ink = cast.into_iter().map(|at| (at, [8, 6, 12, 96])).collect();
        self.ink.extend(body);
    }
}

type Walker<'a> = (Entity, &'a Hollow, &'a Legs, &'a GlobalTransform, &'a Children, Option<&'a mut Skin>, Option<&'a mut Parts>);

#[allow(clippy::type_complexity)]
pub(super) fn draw(
    mut commands: Commands,
    time: Res<Time>,
    mut images: ResMut<Assets<Image>>,
    mut q: Query<Walker, Without<crate::creatures::Dormant>>,
    mut sprites: Query<(&Sprite, &mut Visibility), (With<CreatureSprite>, Without<LimbLayer>)>,
    mut layers: LayerSprites,
) {
    let mut fig = Figure::default();
    for (entity, h, legs, tf, children, skin, parts) in &mut q {
        let Some(mut skin) = skin else {
            commands.entity(entity).insert(Skin::default());
            continue;
        };
        if legs.feet.len() != 4 {
            continue;
        }
        let mut tint = Color::WHITE;
        for child in children.iter() {
            if let Ok((sprite, mut vis)) = sprites.get_mut(child) {
                tint = sprite.color;
                *vis = Visibility::Hidden;
            }
        }
        fig.origin = tf.translation().truncate();
        fig.ink.clear();
        let (dt, now) = (time.delta_secs().min(0.05), time.elapsed_secs());
        if legs.on_back {
            fig.wall(legs, &mut skin, h.posture(), dt, now);
        } else {
            skin.flat = default();
            fig.body(legs, &mut skin, h.posture(), dt, now);
        }
        let capsules = std::mem::take(&mut fig.parts);
        if let Some(mut parts) = parts {
            parts.set(capsules);
        } else {
            let mut body = Parts::default();
            body.set(capsules);
            commands.entity(entity).insert(body);
        }
        skin.layer.paint(&mut commands, &mut images, &mut layers, entity, &fig.ink, 0.02);
        if let Some(Ok((mut sprite, _))) = skin.layer.sprite.map(|e| layers.get_mut(e)) {
            sprite.color = tint;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_the_wall_its_joints_bend_out_and_its_hands_stay_put() {
        for way in [0.0f32, 0.7, 1.6, 2.9, -2.2] {
            let h = Vec2::from_angle(way);
            for side in [1.0, -1.0] {
                let out = h.perp() * side;
                for hand in [h * 16.0 + out * 7.0, h * 24.0 + out * 4.0, out * 14.0 - h * 4.0] {
                    let (joint, end) = splay(Vec2::ZERO, hand, out - h * 0.35, 14.0, 16.0);
                    assert!(end.distance(hand) < 0.01, "{hand}: {end}");
                    let line = hand.normalize();
                    assert!((joint - line * joint.dot(line)).dot(out - h * 0.35) > 0.0, "{hand}: {joint}");
                }
            }
        }
        // (Too far: at full stretch, never longer.)
        let (_, end) = splay(Vec2::ZERO, Vec2::X * 60.0, Vec2::Y, 14.0, 16.0);
        assert!(end.length() < 30.01);
    }
}
