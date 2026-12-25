//! Collision, drawing and the recovered weapon. Resolve the swept head
//! before testing any victim, including on its way back.
use super::*;
use crate::combat::{LiveBlade, LiveBlades};
use crate::creatures::{
    body::animation::{Animator, HandPos},
    player::LocalPlayer,
};

/// Like a swept strike, a loose or returning flail passes through
/// overhead staging. A board under the wielder can still support it.
pub(super) fn support(sim: &SimWorld, p: Vec2, feet: f32) -> bool {
    sim.world.get(CellPos::from_world(p.x, p.y)).is_some_and(|cell| {
        let mat = sim.world.materials().phys(cell.material);
        matches!(mat.kind, Kind::Static | Kind::Powder)
            && cell.flags & platypus_sim::cell::flags::LOOSE == 0
            && (!mat.platform || p.y < feet)
    })
}

pub(super) fn obstacle(sim: &SimWorld, a: Vec2, b: Vec2) -> Option<Vec2> {
    let steps = a.distance(b).ceil().max(1.) as i32;
    (1..steps)
        .map(|i| a.lerp(b, i as f32 / steps as f32))
        .find(|p| !crate::creatures::moves::unwalled(sim, *p - Vec2::Y, *p + Vec2::Y))
}
pub(super) fn sweep(sim: &SimWorld, from: Vec2, to: Vec2, r: f32) -> (Vec2, bool) {
    let n = from.distance(to).ceil().max(1.) as i32;
    let mut last = from;
    let forward = (to - from).normalize_or(Vec2::X);
    for i in 1..=n {
        let p = from.lerp(to, i as f32 / n as f32);
        for off in [
            forward * r,
            Vec2::ZERO,
            forward * r * 0.72 + forward.perp() * r * 0.68,
            forward * r * 0.72 - forward.perp() * r * 0.68,
        ] {
            let q = p + off;
            if !crate::creatures::moves::unwalled(sim, q - Vec2::Y, q + Vec2::Y) {
                return (last, true);
            }
        }
        last = p;
    }
    (last, false)
}

/// Flanged iron, bands of brass across its meridian and glints on the studs.
pub(super) fn head(px: &mut crate::canvas::Pixels, c: Vec2, r: f32) {
    let n = (r * 1.45).ceil() as i32;
    for y in -n..=n {
        for x in -n..=n {
            let p = Vec2::new(x as f32, y as f32) / r;
            let a = p.y.atan2(p.x) + c.x * 0.027;
            let d = p.length();
            let around = (a * 4.).sin().abs();
            if d > 1. + 0.42 * (1. - around * 2.7).max(0.) {
                continue;
            }
            let z = (1. - d * d).max(0.).sqrt();
            let light = (-p.x * 0.39 + p.y * 0.74 + z * 0.47).clamp(0., 1.);
            let col = if d > 1. {
                if around < 0.19 { [204, 199, 184] } else { [68, 64, 68] }
            } else if d > 0.91 {
                [26, 22, 30]
            } else if (d - 0.61).abs() < 0.085 {
                if light > 0.5 { [209, 161, 100] } else { [109, 72, 44] }
            } else if d < 0.22 || (around < 0.27 && d > 0.69) {
                if light > 0.48 { [231, 221, 201] } else { [85, 84, 96] }
            } else {
                [[36, 32, 40], [61, 57, 64], [95, 94, 104], [147, 147, 155], [192, 195, 200]][(light * 4.5) as usize]
            };
            px.put(c.x.floor() as i32 + x, c.y.floor() as i32 + y, [col[0], col[1], col[2], 255]);
        }
    }
}

#[derive(Resource, Default)]
pub(crate) struct Spool {
    pub show: bool,
    hand: Vec2,
    point: Vec2,
    velocity: Vec2,
    flight: f32,
    back: bool,
    delay: f32,
    hit: Vec<Entity>,
    contact: Option<(Vec2, Vec2)>,
    owner: Option<Entity>,
}
pub(super) fn install(app: &mut App) {
    app.init_resource::<Spool>().add_systems(FixedUpdate, wield.in_set(CustomSet::Think));
}
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn wield(
    mut s: ResMut<Spool>,
    sim: Res<SimWorld>,
    items: Option<Res<crate::hands::items::Items>>,
    mouse: Res<ButtonInput<MouseButton>>,
    cursor: Res<crate::camera::CursorWorld>,
    ui: Res<crate::dev::PointerOverUi>,
    open: Res<crate::hands::ui::InventoryOpen>,
    player: Query<(Entity, &Kinematics, &HandPos, &Animator, &crate::gear::Equipment, &crate::gear::Stats), With<LocalPlayer>>,
    foes: Query<(Entity, &Kinematics, &Team), Without<LocalPlayer>>,
    mut hits: MessageWriter<crate::combat::Hit>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    dying: Res<crate::death::Dying>,
    talk: Res<crate::converse::Converse>,
) {
    s.contact = None;
    s.delay = (s.delay - DT).max(0.);
    let Ok((e, k, hand, anim, gear, stats)) = player.single() else {
        s.show = false;
        return;
    };
    let equipped = gear
        .held
        .as_ref()
        .zip(items.as_deref())
        .is_some_and(|(st, i)| i.def(st.item).id == "strake_flail");
    if !equipped || anim.by_fire.is_some() || dying.0.is_some() || talk.talking() {
        s.show = false;
        return;
    }
    s.hand = hand.at.unwrap_or(k.body.pos);
    if !s.show || s.owner != Some(e) || s.point.distance(s.hand) > 155. {
        s.show = true;
        s.owner = Some(e);
        s.flight = 0.;
        s.back = false;
        s.point = s.hand;
    }
    let start = s.hand;
    if s.flight <= 0. {
        s.point = start + Vec2::new(k.loco.facing * 7., -6.);
        if !mouse.pressed(MouseButton::Left) || open.0 || ui.0 || s.delay > 0. {
            return;
        }
        let Some(at) = cursor.0 else {
            return;
        };
        s.velocity = (at - start).normalize_or(Vec2::X * k.loco.facing) * 475. + Vec2::Y * 67.;
        s.flight = DT;
        s.hit.clear();
        s.back = false;
        s.delay = 0.75;
        sounds.write(crate::sound::PlaySound::at("swing_heavy", start).pitch(0.82));
    }
    let old = s.point;
    s.flight += DT;
    if !s.back && (s.flight > 0.27 || start.distance(old) > 101.) {
        s.back = true;
        s.hit.clear();
    }
    if s.back {
        if old.distance(start) < 10. {
            s.flight = 0.;
            return;
        }
        s.velocity = (start - old).normalize_or_zero() * 475.;
    } else {
        s.velocity.y -= 505. * DT;
    }
    let (end, blocked) = sweep(&sim, old, old + s.velocity * DT, 5.);
    s.point = end;
    s.contact = Some((old, end));
    for (foe, body, team) in &foes {
        if *team != Team::Enemy
            || s.hit.contains(&foe)
            || !captain::sweep_hits(old, end, body, 5.)
            || !crate::creatures::moves::unwalled(&sim, end, body.body.pos)
        {
            continue;
        }
        s.hit.push(foe);
        let (damage, _, _) = stats.strike(if s.back { 17. } else { 36. }, 315., 0.5, 0.);
        captain::strike(&mut hits, e, foe, end, body.body.pos, damage);
    }
    if blocked {
        sounds.write(crate::sound::PlaySound::at("clang", end).pitch(0.78));
        if s.back {
            s.flight = 0.;
        } else {
            s.back = true;
            s.hit.clear();
        }
    }
}
impl Spool {
    pub(super) fn draw(&self, px: &mut crate::canvas::Pixels) {
        if !self.show {
            return;
        }
        let n = (self.point.distance(self.hand) / 4.).ceil().max(1.) as usize;
        let pts: Vec<_> = (0..=n).map(|i| self.hand.lerp(self.point, i as f32 / n as f32)).collect();
        draw_links(px, &pts, [191, 166, 133, 255], [89, 75, 70, 255]);
        head(px, self.point, 5.);
    }
}
// Put the swept iron in the existing cut/smash pass after melee clears
// last tick's blades. Body damage is resolved only by the wielder above.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn contacts(
    s: Res<Spool>,
    mut q: Query<(Entity, &mut Dread, &Kinematics, Option<&mut captain::Captain>)>,
    player: Query<(Entity, &Kinematics), With<LocalPlayer>>,
    mut blades: ResMut<LiveBlades>,
    mut blasts: MessageReader<crate::fx::Explosion>,
    mut hits: MessageWriter<crate::combat::Hit>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut trauma: ResMut<crate::fx::Trauma>,
    mut flares: MessageWriter<crate::fx::Flare>,
    sim: Res<SimWorld>,
) {
    let bursts: Vec<_> = blasts.read().copied().collect();
    let Ok((me, pk)) = player.single() else { return };
    let spool_blade = blades.0.len();
    if let Some((a, b)) = s.contact {
        blades.0.push(LiveBlade {
            who: me,
            cells: vec![a, b],
            damage: 36.,
            knock: 315.,
            dir: (b - a).normalize_or(Vec2::Y),
        });
    }
    for (e, mut d, k, mut a) in &mut q {
        if !d.started || a.as_ref().is_some_and(|a| a.finished()) {
            continue;
        }
        d.batted = (d.batted - DT).max(0.);
        if let Some((owner, left)) = d.returned {
            d.returned = (left > DT).then_some((owner, left - DT));
            // A genuine return needs speed, a clear path and a head-on collision.
            if d.ball.distance(d.ball_prev) > DT * 180.
                && captain::sweep_hits(d.ball_prev, d.ball, k, BALL)
                && crate::creatures::moves::unwalled(&sim, d.ball, k.body.pos)
            {
                captain::strike(&mut hits, owner, e, d.ball, k.body.pos, 58.);
                d.returned = None;
                d.ball_prev = d.ball;
                stagger(&mut d, a.as_deref_mut());
                sounds.write(crate::sound::PlaySound::at("armor_smash", d.ball));
                sparks.emit(&clang(), 52, d.ball, Vec2::Y, Vec2::splat(3.));
                trauma.0 = (trauma.0 + 0.47).min(1.);
            }
        }
        let (start, end) = d.contact.unwrap_or((d.ball_prev, d.ball));
        let incoming = d.contact.is_some();
        if d.batted > 0. && !incoming {
            continue;
        }
        let blade = blades.0.iter().filter(|b| b.who == me).find(|b| {
            b.cells.iter().any(|&p| {
                let ab = end - start;
                let t = ((p - start).dot(ab) / ab.length_squared().max(0.001)).clamp(0., 1.);
                p.distance(start + ab * t) <= BALL + 2. && crate::creatures::moves::unwalled(&sim, p, end)
            })
        });
        let blast = bursts.iter().find(|b| b.power > 10. && b.at.distance(end) < b.radius + BALL);
        if blade.is_none() && blast.is_none() {
            continue;
        }
        let winding = a.as_ref().map_or(matches!(d.doing, Doing::Draw(..) | Doing::Whirl(_)), |a| a.winding());
        let knock = blade.map_or(360., |b| b.knock);
        let hard = incoming || blast.is_some() || (winding && knock >= 255.);
        let dir = (end - blast.map_or(pk.body.pos, |b| b.at)).normalize_or(Vec2::Y);
        if hard {
            stagger(&mut d, a.as_deref_mut());
            d.repelled = incoming;
            d.contact = None;
            flares.write(crate::fx::Flare {
                at: end,
                color: [1.6, 1.5, 1.2],
                life: 0.2,
            });
            trauma.0 = (trauma.0 + 0.27).min(1.);
        } else if winding {
            // A light weapon glances off a committed windup.
            d.batted = BAT.1;
            sounds.write(crate::sound::PlaySound::at("clink", end));
            sparks.emit(&clang(), 9, end, dir, Vec2::ZERO);
            continue;
        }
        if let Some(a) = a.as_deref_mut() {
            a.provoke();
        }
        if incoming && blade.is_some() {
            reflect(&mut d, me, k.body.pos);
        } else {
            let speed = (knock * BAT.0).clamp(85., 490.);
            let v = Vec2::new(dir.x, dir.y.max(0.47)).normalize() * speed;
            impulse(&mut d, v);
            if blade.is_some() && speed > 235. && d.returned.is_none() && !captain::sweep_hits(end, end, k, BALL) {
                d.returned = Some((me, 0.48));
            }
        }
        d.batted = BAT.1;
        sounds.write(crate::sound::PlaySound::at(if hard { "parry" } else { "clink" }, end).pitch(if hard { 0.77 } else { 1. }));
        sparks.emit(&clang(), if hard { 38 } else { 12 }, end, dir, Vec2::ZERO);
    }
    blades.0.truncate(spool_blade);
    for (who, d, ..) in q.iter() {
        if let Some(p) = d.shoulder {
            blades.0.push(LiveBlade {
                who,
                cells: (-2..=2).map(|i| p + Vec2::Y * i as f32 * 6.).collect(),
                damage: 36.,
                knock: 380.,
                dir: (p - d.hand).normalize_or(Vec2::X),
            });
        }
    }
    // Add the full footprint for props only after checking for a counter.
    for (who, (a, b)) in q.iter().filter_map(|(e, d, ..)| Some((e, d.contact?))).chain(s.owner.zip(s.contact)) {
        let mut cells = vec![a, b];
        for off in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y] {
            cells.push(b + off * 5.);
        }
        blades.0.push(LiveBlade {
            who,
            cells,
            damage: 23.,
            knock: 260.,
            dir: (b - a).normalize_or(Vec2::Y),
        });
    }
}

fn impulse(d: &mut Dread, v: Vec2) {
    d.sleeping = false;
    d.snag = None;
    d.ball_prev = d.ball - v * DT;
}

/// Verlet with support contact. Resolve each axis independently so the
/// head can roll on the floor. Sleeping still checks support and tension.
pub(super) fn integrate(d: &mut Dread, solid: impl Fn(Vec2) -> bool) {
    let down = Vec2::Y * BALL;
    let old = d.ball;
    let supported = solid(old - down - Vec2::Y * 0.04);
    if d.sleeping && supported && d.hand.distance(old) <= CHAIN && !solid(old - down) {
        return;
    }
    d.sleeping = false;
    let mut v = (old - d.ball_prev) * 0.985;
    if supported {
        v.x *= GRIP;
    }
    v.y -= BALL_FALL * DT * DT;
    let mut to = old + v;
    let off = to - d.hand;
    if off.length() > CHAIN {
        to = d.hand + off.normalize() * (off.length() - REEL * DT).max(CHAIN);
        if off.length() > CHAIN + REEL * DT {
            v = Vec2::ZERO;
        } else {
            v = to - old;
        }
    }
    let delta = to - old;
    let n = delta.length().ceil().clamp(1., 36.) as usize;
    let step = delta / n as f32;
    let mut p = old;
    let mut floor = false;
    for _ in 0..n {
        if step.x != 0. && solid(p + Vec2::X * (step.x + step.x.signum() * BALL)) {
            v.x = 0.;
        } else {
            p.x += step.x;
        }
        let test = p + Vec2::Y * (step.y + if step.y > 0. { BALL } else { -BALL });
        if solid(test) {
            floor = step.y <= 0.;
            p.y = if floor {
                test.y.floor() + 1. + BALL
            } else {
                test.y.floor() - BALL - 0.001
            };
            v.y = 0.;
        } else {
            p.y += step.y;
        }
    }
    if floor && v.x.abs() < 0.04 {
        v = Vec2::ZERO;
        d.sleeping = true;
    }
    d.ball = p;
    d.ball_prev = p - v;
}

fn stagger(d: &mut Dread, captain: Option<&mut captain::Captain>) {
    d.snag = None;
    if let Some(a) = captain {
        a.stagger();
    } else {
        d.doing = Doing::Stagger(0.);
        d.ready[SLAM_I] = SLAM_EVERY;
        d.ready[SWEEP_I] = SWEEP_EVERY;
    }
}

fn reflect(d: &mut Dread, me: Entity, pos: Vec2) {
    let target = pos + Vec2::Y * 15.;
    let time = (d.ball.distance(target) / 490.).clamp(0.09, 0.48);
    impulse(d, (target - d.ball) / time + Vec2::Y * (BALL_FALL * time * 0.56));
    d.returned = Some((me, time + 0.17));
    d.batted = BAT.1;
}

/// The shield has already awarded its riposte. Interrupt the attack itself.
pub(crate) fn guard(d: &mut Dread, captain: Option<&mut captain::Captain>, me: Entity, pos: Vec2) {
    if d.contact.is_some() || d.shoulder.is_some() {
        stagger(d, captain);
        if d.contact.take().is_some() {
            reflect(d, me, pos);
        }
        d.shoulder = None;
        d.repelled = true;
    }
}

pub(crate) fn arrow(d: &mut Dread, tip: Vec2, dir: Vec2) -> bool {
    if !d.started || tip.distance_squared(d.ball) > BALL * BALL {
        return false;
    }
    if d.contact.is_none() {
        let speed = (d.ball - d.ball_prev) / DT;
        impulse(d, speed + dir * 74. + Vec2::Y * 42.);
    } else {
        let shift = dir * 1.4;
        d.ball += shift;
        d.ball_prev += shift;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn perfect_guard_sends_a_sweep_back_to_the_helm() {
        let mut d = Dread {
            started: true,
            ball: Vec2::new(84., 11.),
            contact: Some((Vec2::new(79., 11.), Vec2::new(84., 11.))),
            ..default()
        };
        let owner = Vec2::new(0., 31.);
        d.hand = Vec2::new(12., 25.);
        guard(&mut d, None, Entity::PLACEHOLDER, owner);
        assert!(matches!(d.doing, Doing::Stagger(_)));
        assert!(d.contact.is_none() && d.repelled);
        assert!(d.returned.is_some());
        let mut nearest = f32::MAX;
        for _ in 0..20 {
            integrate(&mut d, |p| p.y < 0.);
            nearest = nearest.min(d.ball.distance(owner + Vec2::Y * 15.));
        }
        assert!(nearest < 15., "missed by {nearest}");
    }
    #[test]
    fn arrow_wakes_a_sleeping_head_but_misses_are_ignored() {
        let mut d = Dread {
            started: true,
            sleeping: true,
            ball: Vec2::Y * BALL,
            ball_prev: Vec2::Y * BALL,
            ..default()
        };
        assert!(!arrow(&mut d, Vec2::new(16., BALL), Vec2::X));
        assert!(d.sleeping);
        assert!(arrow(&mut d, Vec2::new(-7., BALL), Vec2::X));
        integrate(&mut d, |p| p.y < 0.);
        assert!(d.ball.x > 0. && !d.sleeping);
    }
    #[test]
    fn rests_exactly_until_support_or_tension_changes() {
        let mut d = Dread::default();
        d.ball = Vec2::new(20., 10.);
        d.ball_prev = d.ball;
        for _ in 0..30 {
            integrate(&mut d, |p| p.y < 0.);
        }
        assert!(d.sleeping);
        for i in 0..240 {
            d.hand = Vec2::new(0., 24. + (i as f32 * 0.15).sin());
            integrate(&mut d, |p| p.y < 0.);
            assert_eq!(d.ball, Vec2::new(20., BALL));
            assert_eq!(d.ball, d.ball_prev);
        }
        let mut dug = d.clone();
        integrate(&mut dug, |_| false);
        assert!(dug.ball.y < BALL);
        d.hand.x = 110.;
        integrate(&mut d, |p| p.y < 0.);
        assert!(d.ball.x > 20.);
    }
}
