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
                if d.length_squared() > (radius + 0.67).powi(2) {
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
        fig.body(legs, &mut skin, h.posture(), time.delta_secs().min(0.05), time.elapsed_secs());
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
