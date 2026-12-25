//! The prisoners below the ice. The irons use the chain wraith solver,
//! but the body can cross water and the breath has a physical origin.
use super::*;
use crate::{
    cloth::{ClothDef, Drapes},
    combat::{Felt, Hit, Invulnerable, LiveBlades, Stamina},
    creatures::{
        Disguised,
        body::elements::{Chilled, chill},
    },
    fx::Flare,
    gear::shield::{Guard, RIPOSTE_WINDOW},
    magic::{CastRequest, Spellbook, runes::Emitter},
    sound::PlaySound,
    vfx::Sparks,
};
use std::sync::{Arc, LazyLock};

pub(super) fn build(app: &mut App) {
    app.add_systems(FixedUpdate, tick.in_set(CustomSet::Think))
        .add_systems(FixedUpdate, shatter.in_set(crate::world::TickSet::Bodies));
}

pub(super) fn rags(seed: u64) -> Drapes {
    let mut d = Drapes::default();
    for (i, (x, rows, color, lining, behind)) in [
        (-7., 15, (154, 167, 177), (76, 93, 110), 112.),
        (-4., 16, (108, 129, 152), (47, 73, 94), 47.),
        (0., 13, (195, 194, 179), (100, 112, 121), 8.),
    ]
    .into_iter()
    .enumerate()
    {
        d.own(
            Arc::new(ClothDef {
                color,
                lining,
                cols: 3,
                rows,
                gap: 2.15,
                pin: (x, x + 4., 0.),
                torn: 0.31,
                weight: 0.48,
                behind,
                ..default()
            }),
            seed.wrapping_add(i as u64),
        );
        let strip = d.0.last_mut().unwrap();
        strip.anchor = Some("mantle");
        strip.lift = 0.42;
        strip.alpha = 0.;
    }
    d
}

const WIND: f32 = 0.72;
const INHALE: f32 = 0.84;

#[derive(Default, Debug, Clone, Copy, PartialEq)]
enum Act {
    #[default]
    Sleep,
    Rise(f32),
    Wake,
    Hunt,
    Wind,
    Lash,
    Pull,
    Reach,
    Hold,
    Rake,
    Inhale,
    Breathe,
    Rest,
    Recoil,
    Fade,
}

#[derive(Component, Default)]
pub(super) struct Frost {
    act: Act,
    time: f32,
    clock: f32,
    aura: f32,
    melt: f32,
    victim: Option<Entity>,
    aim: Vec2,
    next_breath: bool,
    shots: u8,
    shelf: Option<f32>,
}

impl Frost {
    fn enter(&mut self, act: Act) {
        self.act = act;
        self.time = 0.;
    }
    pub(super) fn frozen(&self, link: usize) -> bool {
        match self.act {
            Act::Wind => self.time / WIND >= (link + 1) as f32 / (LINKS - 1) as f32,
            Act::Lash | Act::Pull => true,
            _ => false,
        }
    }
    fn clip(&self) -> &'static str {
        match self.act {
            Act::Sleep => "idle",
            Act::Rise(_) if self.time < 0.77 => "idle",
            Act::Rise(_) | Act::Wake => "wake",
            Act::Wind => "wind",
            Act::Lash | Act::Pull => "lash",
            Act::Reach => "reach",
            Act::Hold => "hold",
            Act::Rake => "rake",
            Act::Inhale => "inhale",
            Act::Breathe => "breathe",
            Act::Recoil => "hurt",
            _ => "watch",
        }
    }
}

fn clear(sim: &SimWorld, a: Vec2, b: Vec2) -> bool {
    let n = a.distance(b).ceil() as usize;
    (1..n).all(|i| !solid_at(sim, a.lerp(b, i as f32 / n as f32)))
}

// Use the first actual ice surface, never a room coordinate. A floor
// between the spawn and an underground lake rules out an emergence.
fn shelf(sim: &SimWorld, p: Vec2) -> Option<f32> {
    let ice = sim.world.materials().id("ice")?;
    let water = sim.world.materials().id("water")?;
    let mut top = None;
    for i in 0..84 {
        let y = p.y.floor() - i as f32;
        let cell = sim.world.get(CellPos::from_world(p.x, y))?;
        if cell.material == ice {
            top.get_or_insert(y + 1.);
        } else if cell.material == water {
            return top;
        } else if solid_at(sim, Vec2::new(p.x, y)) {
            return None;
        }
    }
    None
}

static MIST: LazyLock<Emitter> = LazyLock::new(|| Emitter {
    count: 1.,
    life: (0.24, 0.52),
    colors: vec![(132, 173, 189), (67, 97, 117), (35, 56, 78)],
    speed: 16.,
    spread: 0.7,
    gravity: -11.,
    drag: 1.,
    size: 1.5,
    jitter: 3.,
    glow: false,
});

static SHARDS: LazyLock<Emitter> = LazyLock::new(|| Emitter {
    count: 20.,
    life: (0.38, 0.85),
    colors: vec![(228, 249, 255), (117, 194, 222), (55, 93, 139)],
    speed: 98.,
    spread: 1.95,
    gravity: 300.,
    drag: 0.7,
    size: 2.,
    jitter: 0.,
    glow: true,
});

#[derive(Component)]
struct Frozen(Vec2, f32);

fn shatter(
    mut commands: Commands,
    mut died: MessageReader<Died>,
    mut frozen: Query<(Entity, &mut Frozen)>,
    mut sparks: ResMut<Sparks>,
    mut sounds: MessageWriter<PlaySound>,
) {
    for d in died.read().filter(|d| d.kind == "frost_wraith") {
        let p = d.body.pos;
        sounds.write(PlaySound::at("frost_set", p).pitch(0.67));
        let mut body = commands.spawn(Frozen(p, 0.16));
        if let Some((sprite, offset)) = &d.sprite {
            let mut s = sprite.clone();
            s.color = Color::srgb(0.7, 1.3, 1.8);
            body.insert((s, Transform::from_translation(p.extend(d.def.z) + offset.with_z(0.))));
        }
    }
    for (e, mut f) in &mut frozen {
        f.1 -= DT;
        if f.1 <= 0. {
            for y in [-9., 3., 16.] {
                sparks.emit(&SHARDS, 11, f.0 + Vec2::Y * y, Vec2::Y, Vec2::ZERO);
            }
            sparks.emit(&RIME, 22, f.0, Vec2::Y, Vec2::ZERO);
            sounds.write(PlaySound::at("wound_crack", f.0).pitch(1.3));
            commands.entity(e).despawn();
        }
    }
}

// Bunch loose links on the ice. Phasing through a wall must still be
// possible, so the contact only constrains links below an exposed wrist.
fn dangle(c: &mut Chain, hand: Vec2, sim: &SimWorld, face: f32) {
    swing(c, hand);
    if solid_at(sim, hand) {
        return;
    }
    for i in 1..LINKS {
        let a = c.pts[i - 1];
        let b = c.pts[i];
        if b.y < a.y && solid_at(sim, b) && !solid_at(sim, a) {
            let mut y = a.y;
            while y > b.y && !solid_at(sim, Vec2::new(b.x, y - 1.)) {
                y -= 1.;
            }
            let at = Vec2::new(a.x - face * 2., y.max(b.y));
            c.pts[i] = at;
            c.prev[i] = at;
        }
    }
}

fn across(blades: &LiveBlades, chain: &Chain, e: Entity) -> Option<Vec2> {
    chain.pts.windows(2).find_map(|p| blades.across(p[0], p[1], e))
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn tick(
    mut commands: Commands,
    mut sim: ResMut<SimWorld>,
    day: Res<crate::light::Daylight>,
    mut ghosts: Query<(
        Entity,
        &mut Wraith,
        &mut Frost,
        &mut Animator,
        &mut Kinematics,
        &Health,
        &mut Drapes,
        &mut crate::creatures::haunt::Haunting,
        Has<Disguised>,
    )>,
    mut prey: Query<
        (
            Entity,
            &mut Kinematics,
            &Team,
            &Health,
            Option<&Controls>,
            Option<&Chilled>,
            Option<&Invulnerable>,
            Option<&mut Guard>,
            Option<&mut Stamina>,
        ),
        Without<Wraith>,
    >,
    blades: Res<LiveBlades>,
    spells: Res<Spellbook>,
    mut casts: MessageWriter<CastRequest>,
    mut hits: MessageWriter<Hit>,
    mut felt: MessageReader<Felt>,
    mut sounds: MessageWriter<PlaySound>,
    mut sparks: ResMut<Sparks>,
    mut flares: MessageWriter<Flare>,
) {
    for hit in felt.read().filter(|hit| hit.harm == Harm::Fire && hit.dealt > 0.) {
        if let Ok((_, _, mut f, _, mut k, ..)) = ghosts.get_mut(hit.target) {
            if f.melt <= 0. && !matches!(f.act, Act::Sleep | Act::Rise(_) | Act::Fade) {
                f.enter(Act::Recoil);
                k.body.vel = hit.dir * 88.;
                sounds.write(PlaySound::at("frost_set", hit.at).pitch(1.45));
            }
            f.melt = 1.25;
            sparks.emit(&MIST, 8, hit.at, Vec2::Y, Vec2::Y * 18.);
        }
    }
    for (e, mut w, mut f, mut anim, mut k, h, mut cloth, mut haunt, waiting) in &mut ghosts {
        if h.hp <= 0. {
            continue;
        }
        let p = k.body.pos;
        let first = w.deep.is_none();
        let deep = *w
            .deep
            .get_or_insert_with(|| sim.generator.surface_hint(p.x as i32).is_some_and(|s| s - p.y as i32 > DEEP));
        if first || (waiting && f.shelf.is_none() && f.aura <= 0.) {
            f.aura = AURA_EVERY;
            f.shelf = shelf(&sim, p);
        }
        f.time += DT;
        f.clock += DT;
        f.melt -= DT;
        f.aura -= DT;
        let t = f.time;
        let rock = solid_at(&sim, p);
        let mut vel = Vec2::ZERO;
        let mut follow = 8.;
        let face = if k.loco.facing < 0. { -1. } else { 1. };
        let [hand, back] = hands_at(&anim, &k, Doing::Drift);
        let mouth = frame_anchor(&anim, &k, "mouth", "").unwrap_or(p + Vec2::Y * 12.);
        let mut stretched = false;
        if !deep && !waiting && (0.22..0.8).contains(&day.time) && f.act != Act::Fade {
            f.enter(Act::Fade);
        }
        if matches!(f.act, Act::Sleep | Act::Hunt | Act::Rest | Act::Wake) {
            f.victim = prey
                .iter()
                .filter(|(_, k, team, h, ..)| team.hunted() && h.hp > 0. && p.distance(k.body.pos) < AGGRO)
                .min_by(|a, b| p.distance_squared(a.1.body.pos).total_cmp(&p.distance_squared(b.1.body.pos)))
                .map(|q| q.0);
        }
        let target = f
            .victim
            .and_then(|who| prey.get(who).ok())
            .filter(|(_, tk, _, th, ..)| th.hp > 0. && p.distance(tk.body.pos) < AGGRO)
            .map(|(who, tk, ..)| (who, tk.body.pos, tk.body.half));
        if waiting || first {
            f.enter(Act::Sleep);
            k.body.vel = Vec2::ZERO;
        } else if f.act == Act::Fade {
            if t >= FADE {
                commands.entity(e).despawn();
                continue;
            }
            vel = Vec2::Y * 12.;
        } else if let Act::Rise(y) = f.act {
            if t <= DT || (t >= 0.42 && t - DT < 0.42) {
                sounds.write(PlaySound::at("hollow_knock", p).pitch(if t < 0.3 { 0.54 } else { 0.72 }));
                sparks.emit(&RIME, 6, Vec2::new(p.x, y), Vec2::Y, Vec2::ZERO);
            }
            let u = ((t - 0.55) / 1.3).clamp(0., 1.);
            let dest = y - 27. + 58. * u * u * (3. - 2. * u);
            vel.y = (dest - p.y) / DT;
            follow = 1. / DT;
            if t >= 1.85 {
                f.enter(Act::Hunt);
            }
        } else if f.act == Act::Recoil {
            follow = 4.;
            if t >= 0.72 {
                f.enter(Act::Rest);
            }
        } else if let Some((who, tp, half)) = target {
            let delta = tp - p;
            let range = delta.length();
            let dir = delta.normalize_or(Vec2::X * face);
            if matches!(f.act, Act::Sleep | Act::Wake | Act::Hunt | Act::Rest) && delta.x.abs() > 5. {
                k.loco.facing = delta.x.signum();
            }
            if rock && f.act != Act::Sleep {
                f.enter(Act::Hunt);
            }
            match f.act {
                Act::Sleep => {
                    if f.shelf.take().is_some()
                        && let Some(y) = shelf(&sim, p)
                    {
                        let dp = Vec2::Y * (y - 27. - p.y);
                        k.body.pos += dp;
                        k.prev_pos += dp;
                        cloth.shift(dp);
                        w.chains = default();
                        f.enter(Act::Rise(y));
                    } else {
                        f.enter(Act::Wake);
                    }
                }
                Act::Wake => {
                    if t >= 1. {
                        f.enter(Act::Hunt);
                    }
                }
                Act::Hunt => {
                    let dest = tp + Vec2::new(-delta.x.signum() * w.keep, 12. + (f.clock * 2.4).sin() * 5.);
                    let off = if rock || solid_at(&sim, dest) || !clear(&sim, p, tp) {
                        delta
                    } else {
                        dest - p
                    };
                    let burst = if (f.clock * 0.53).fract() < 0.2 && !rock { 0.08 } else { 1. };
                    vel = (off * 3.2).clamp_length_max(if rock { 72. } else { 136. }) * burst;
                    if !rock && t > 0.32 && range <= w.reach && clear(&sim, p, tp) {
                        f.aim = tp;
                        if range < 40. {
                            sounds.write(PlaySound::at("clank", p).pitch(0.55));
                            f.enter(Act::Reach);
                        } else if f.next_breath && clear(&sim, mouth, tp) {
                            sounds.write(PlaySound::at("cast_frost", mouth).pitch(0.57));
                            f.next_breath = false;
                            f.enter(Act::Inhale);
                        } else {
                            sounds.write(PlaySound::at("clank", p).pitch(0.7));
                            f.next_breath = true;
                            f.enter(Act::Wind);
                        }
                    }
                }
                Act::Wind => {
                    if t < WIND - 0.18 {
                        f.aim = tp;
                    }
                    if t >= WIND {
                        f.enter(Act::Lash);
                        sounds.write(PlaySound::at("swing_heavy", hand).pitch(1.25));
                    }
                }
                Act::Inhale => {
                    if t < INHALE - 0.24 {
                        f.aim = tp;
                    }
                    let v = Vec2::from_angle(f.clock * 23.);
                    sparks.emit(&MIST, 1, mouth + v * 16., -v, -v * 33.);
                    flares.write(Flare {
                        at: p + Vec2::Y * 6.,
                        color: [0.2 * t, 0.6 * t, 1.1 * t],
                        life: 0.055,
                    });
                    if t >= INHALE {
                        f.shots = 0;
                        f.enter(Act::Breathe);
                    }
                }
                Act::Breathe => {
                    if t >= 0.67 {
                        f.enter(Act::Rest);
                    } else if f.shots < 6 && t >= (1. + 7. * f.shots as f32) * DT - 0.0001 {
                        if !solid_at(&sim, mouth)
                            && clear(&sim, p, mouth)
                            && let Some(spell) = spells.spells.iter().position(|s| s.id == "frost_breath")
                        {
                            casts.write(CastRequest {
                                caster: e,
                                spell,
                                from: mouth,
                                toward: f.aim,
                                alt: false,
                            });
                            flares.write(Flare {
                                at: mouth,
                                color: [0.41, 0.84, 1.2],
                                life: 0.11,
                            });
                        }
                        f.shots += 1;
                    }
                }
                Act::Lash | Act::Pull | Act::Reach | Act::Hold | Act::Rake => {
                    let chain = matches!(f.act, Act::Lash | Act::Pull);
                    let held = matches!(f.act, Act::Pull | Act::Hold);
                    if chain {
                        let end = if held {
                            tp
                        } else {
                            let u = (t / LASH).min(1.);
                            hand + (f.aim - hand).normalize_or(dir) * w.reach * u * (2. - u)
                        };
                        lay(&mut w.chains[0], |i| hand.lerp(end, i as f32 / (LINKS - 1) as f32));
                        stretched = true;
                    }
                    let Ok((_, mut tk, _, th, controls, cold, inv, guard, stam)) = prey.get_mut(who) else {
                        continue;
                    };
                    let dodge = tk.loco.is_dashing() || controls.is_some_and(|c| c.0.dash) || inv.is_some_and(|i| i.dodge && i.left > 0.);
                    let contact = match f.act {
                        Act::Lash => touches(&w.chains[0].pts, tp, half),
                        Act::Reach => t >= 0.44 && range < 38. && delta.x * face >= -3.,
                        _ => held,
                    };
                    let cut = if chain {
                        across(&blades, &w.chains[0], e)
                    } else if held {
                        blades.across(hand, tp, e)
                    } else {
                        None
                    };
                    let blocked = contact
                        && guard
                            .as_ref()
                            .is_some_and(|g| g.raised && g.broken <= 0. && tk.loco.facing * delta.x <= 0.);
                    let parry = blocked && guard.as_ref().is_some_and(|g| g.parry > 0.);
                    if !clear(&sim, p, tp) || (chain && !clear(&sim, hand, tp)) || (dodge && contact) {
                        f.enter(Act::Rest);
                    } else if cut.is_some() || parry {
                        let at = cut.unwrap_or(tp);
                        if parry {
                            if let Some(mut g) = guard {
                                g.riposte = RIPOSTE_WINDOW;
                                g.parry = 0.;
                            }
                            if let Some(mut s) = stam {
                                s.cur = (s.cur + 12.).min(s.max);
                            }
                        }
                        sounds.write(PlaySound::at(if parry { "parry" } else { "clang" }, at));
                        sparks.emit(&SHARDS, 9, at, Vec2::Y, Vec2::ZERO);
                        k.body.vel = -dir * 115.;
                        f.enter(Act::Recoil);
                    } else if blocked {
                        hits.write(Hit {
                            by: Some(e),
                            target: who,
                            damage: 12.,
                            harm: Harm::Blunt,
                            knock: dir * 100.,
                            stun: 0.1,
                            at: tp,
                            dir,
                            weight: 1.,
                            crit: false,
                        });
                        f.enter(Act::Rest);
                    } else {
                        match f.act {
                            Act::Lash | Act::Reach if contact => {
                                sounds.write(PlaySound::at("clank", tp).pitch(0.54));
                                f.enter(if chain { Act::Pull } else { Act::Hold });
                            }
                            Act::Lash if t >= LASH => f.enter(Act::Rest),
                            Act::Reach if t >= 0.55 => f.enter(Act::Rest),
                            Act::Pull if range < 32. => {
                                // Take the tension off both ends. Ice otherwise
                                // carries the victim straight through the grip.
                                let incoming = tk.body.vel.dot(dir).min(0.);
                                tk.body.vel -= dir * incoming;
                                k.body.vel = Vec2::ZERO;
                                f.enter(Act::Hold);
                            }
                            Act::Pull if t > 0.78 || range > w.reach + 26. => f.enter(Act::Rest),
                            Act::Pull => {
                                // A pull is not a stun. The victim can still
                                // begin a sword swing or a dash every tick.
                                tk.body.vel = -dir * ((range - 22.) * 6.).clamp(70., 196.);
                                vel = dir * 92.;
                            }
                            Act::Hold if range > 43. => f.enter(Act::Rest),
                            Act::Hold => {
                                chill(&mut commands, who, &th.nature, cold, 0.38 + t * 0.65, 0.4);
                                vel = (delta - Vec2::X * face * 21.) * 4.;
                                if t >= 0.53 {
                                    f.enter(Act::Rake);
                                }
                            }
                            Act::Rake => {
                                if t >= 0.13 && t - DT < 0.13 && !dodge && range < 42. {
                                    hits.write(Hit {
                                        by: Some(e),
                                        target: who,
                                        damage: w.rake,
                                        harm: Harm::Frost,
                                        knock: dir * 235. + Vec2::Y * 88.,
                                        stun: 0.16,
                                        at: tp,
                                        dir,
                                        weight: 1.25,
                                        crit: false,
                                    });
                                    chill(&mut commands, who, &th.nature, cold, w.cold, w.cold_secs);
                                    sparks.emit(&RIME, 12, tp, dir, dir * 42.);
                                }
                                if t >= RAKE {
                                    f.enter(Act::Rest);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                Act::Rest => {
                    vel = -dir * 48. + Vec2::Y * 12.;
                    if t >= 0.76 {
                        f.enter(Act::Hunt);
                    }
                }
                _ => {}
            }
        } else {
            if f.act != Act::Sleep {
                f.enter(Act::Sleep);
            }
        }
        haunt.still = f.melt > 0. || f.act == Act::Fade;
        let hidden = f.act == Act::Sleep && f.shelf.is_some();
        if rock || hidden || matches!(f.act,Act::Rise(_) if f.time<0.95) {
            commands.entity(e).insert(Invulnerable {
                left: 0.1,
                hp: h.hp,
                dodge: false,
            });
        }
        k.body.vel = k.body.vel.lerp(vel, (follow * DT).min(1.));
        let clip = f.clip();
        if anim.force.as_deref() != Some(clip) {
            anim.play(clip);
        }
        if matches!(f.act, Act::Rise(_)) && f.time == 0. {
            // Rebuild the irons at the submerged pose on the following tick.
            w.alpha = 0.;
            continue;
        }
        if !stretched {
            dangle(&mut w.chains[0], hand, &sim, face);
        }
        dangle(&mut w.chains[1], back, &sim, face);
        w.alpha = match f.act {
            Act::Fade => 0.88 * (1. - f.time / FADE).max(0.),
            Act::Rise(_) => ((f.time - 0.42) * 0.94).clamp(0., 0.9),
            _ if hidden => 0.,
            _ => {
                w.alpha
                    + ((if rock {
                        0.27
                    } else if f.act == Act::Sleep {
                        0.62
                    } else {
                        0.94
                    }) - w.alpha)
                        * DT
                        * 7.
            }
        };
        for (i, d) in cloth.0.iter_mut().enumerate() {
            d.alpha = w.alpha * 0.91;
            d.lift = 0.42 + (f.clock * 2.4 + i as f32).sin() * 0.18;
        }
        if f.aura <= 0. && !rock && f.melt <= 0. && !matches!(f.act, Act::Sleep | Act::Rise(_) | Act::Fade) {
            f.aura = AURA_EVERY;
            crate::creatures::haunt::creep_surface_frost(
                &mut sim,
                &mut sparks,
                &mut sounds,
                p,
                k.body.vel,
                w.aura * 1.6,
                AURA_COLD,
                e.to_bits(),
                (f.clock / DT) as u64,
            );
            for (who, tk, team, th, _, cold, ..) in &prey {
                if team.hunted() && th.hp > 0. && p.distance(tk.body.pos) < w.aura && clear(&sim, p, tk.body.pos) {
                    chill(&mut commands, who, &th.nature, cold, AURA_CHILL.0, AURA_CHILL.1);
                }
            }
            sparks.emit_behind(&MIST, 3, p - Vec2::Y * 13., Vec2::NEG_Y, Vec2::ZERO);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rime_runs_from_cuff_to_hook_and_thaws_on_break() {
        let mut f = Frost::default();
        f.enter(Act::Wind);
        assert!(!f.frozen(0));
        f.time = WIND * 0.5;
        assert!(f.frozen(0) && !f.frozen(LINKS - 2));
        f.time = WIND;
        assert!(f.frozen(LINKS - 2));
        f.enter(Act::Pull);
        assert!(f.frozen(LINKS - 2));
        f.enter(Act::Recoil);
        assert!(!f.frozen(0));
    }
    #[test]
    fn a_cut_must_intersect_an_actual_link() {
        let mut world = World::new();
        let ghost = world.spawn_empty().id();
        let mut chain = Chain::default();
        lay(&mut chain, |i| Vec2::new(i as f32 * 6., (i as f32 * 0.23).sin() * 16.));
        let mut blades = LiveBlades(vec![crate::combat::LiveBlade {
            who: world.spawn_empty().id(),
            cells: vec![Vec2::new(39., 0.)],
            damage: 10.,
            knock: 0.,
            dir: Vec2::X,
        }]);
        assert_eq!(across(&blades, &chain, ghost), None);
        blades.0[0].cells[0] = chain.pts[6].midpoint(chain.pts[7]);
        assert!(across(&blades, &chain, ghost).is_some());
        assert!(across(&blades, &chain, blades.0[0].who).is_none());
    }
}
