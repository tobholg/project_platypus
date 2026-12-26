//! `hollow_idle`, `hollow_hunt`: The Hollow in the generated caves, a place
//! at a time, measured.
//!
//! `hollow_idle`: left alone (the player held far out of its hearing): how
//! long it's stuck fidgeting (on the go, or changing its grip, and never
//! its own size away), how far it gets about, and what it holds on to.
//!
//! `hollow_hunt`: the player (healed as it goes) runs, one reachable place
//! to the next, from a Hollow close by; for the last third it stands still
//! and quiet: how near it's kept, for how long nobody's after it, what it
//! gets for it, and what it holds on to.
//!
//! `PLATYPUS_RUN_FROM`: the first place; `PLATYPUS_RUN_SECS`: s at each.

use super::*;
use crate::creatures::brain::way::{Way, Ways};
use crate::creatures::custom::hollow::Hollow;
use crate::creatures::{Controls, Creature, Health, WorldGrid};
use platypus_nav::{Profile, find, node_feet, node_of};

const ABOUT: Vec2 = Vec2::new(420.0, 280.0);
/// What it's judged over (s).
const WINDOW: f32 = 2.5;

#[derive(Default, Clone, Copy, PartialEq)]
enum Phase {
    #[default]
    Pick,
    Load,
    Run,
}

#[derive(Default)]
struct Tally {
    secs: f32,
    fidget: f32,
    /// By floor, side, ceiling, back wall with rock in reach, and with
    /// none, air.
    grip: [f32; 6],
    near: f32,
    idle: f32,
    hurt: f32,
    hits: u32,
    blows: u32,
    wandered: f32,
    places: u32,
    /// Changes of grip; what it was at on the back wall with rock near (s).
    flips: u32,
    bare: std::collections::BTreeMap<&'static str, f32>,
    did: std::collections::BTreeMap<&'static str, u32>,
}

#[derive(Default)]
pub(super) struct Run {
    phase: Phase,
    place: u64,
    tries: u64,
    since: f32,
    last: f32,
    middle: Vec2,
    spots: Vec<Vec2>,
    goal: usize,
    aimed: f32,
    trail: std::collections::VecDeque<(f32, Vec2, bool)>,
    grip: Option<Vec2>,
    lo: Vec2,
    hi: Vec2,
    was: &'static str,
    stuck_at: Option<(Vec2, &'static str)>,
    here: Tally,
    all: Tally,
    /// Which way the player's to go this tick.
    go: Option<Vec2>,
}

fn unit(a: u64, b: u64) -> f32 {
    (platypus_sim::rng::hash(&[a, b, 0x4011]) % 100_000) as f32 / 100_000.0
}

/// Solid rock within a hand's reach of its box.
fn rock_near(sim: &SimWorld, k: &Kinematics) -> bool {
    let (p, h) = (k.body.pos, k.body.half + 10.0);
    (-3..=3).any(|x| (-3..=3).any(|y| sim.world.is_solid(CellPos::from_world(p.x + h.x * x as f32 / 3.0, p.y + h.y * y as f32 / 3.0))))
}

#[derive(Resource, Default)]
pub(super) struct Course(Run);

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn script(
    mut commands: Commands,
    s: Res<Scenario>,
    sim: Res<SimWorld>,
    mut ways: ResMut<Ways>,
    creatures: Res<crate::creatures::def::Creatures>,
    tempo: Res<crate::tempo::Tempo>,
    mut player: Query<(Entity, &mut Kinematics, &mut Health), With<LocalPlayer>>,
    others: Query<Entity, (With<Creature>, Without<LocalPlayer>, Without<Hollow>)>,
    hollow: Query<(Entity, &Hollow, &Kinematics), Without<LocalPlayer>>,
    mut toggles: ResMut<crate::light::LightToggles>,
    mut c: ResMut<Course>,
) {
    let hunt = s.name == "hollow_hunt";
    if !hunt && s.name != "hollow_idle" {
        return;
    }
    let r = &mut c.0;
    let Ok((me, mut pk, mut health)) = player.single_mut() else { return };
    let lost = health.max - health.hp;
    health.hp = health.max;
    for e in &others {
        commands.entity(e).try_despawn();
    }
    let get = |n: &str, or: f32| std::env::var(n).ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(or);
    let film = std::env::var("PLATYPUS_SHOTS").is_ok();
    let t = s.elapsed;
    if t < 1.0 {
        r.place = get("PLATYPUS_RUN_FROM", 0.0) as u64;
        return;
    }
    toggles.enabled = !film;
    let long = get("PLATYPUS_RUN_SECS", 20.0);
    let salt = r.place * 1000 + r.tries;
    let mut hold = |at: Vec2| (pk.body.pos, pk.prev_pos, pk.body.vel) = (at, at, Vec2::ZERO);
    match r.phase {
        Phase::Pick => {
            for (e, ..) in &hollow {
                commands.entity(e).try_despawn();
            }
            let home = sim.generator.spawn_point();
            r.middle = Vec2::new(home.x as f32 + (unit(salt, 1) - 0.5) * 7000.0, home.y as f32 - 700.0 - unit(salt, 2) * 1300.0);
            (r.since, r.phase, r.go) = (t, Phase::Load, None);
        }
        Phase::Load => {
            hold(r.middle);
            let there = (-4..=4).all(|y| (-4..=4).all(|x| sim.world.get(CellPos::from_world(r.middle.x + ABOUT.x * x as f32 / 4.0, r.middle.y + ABOUT.y * y as f32 / 4.0)).is_some()));
            if !there && t < r.since + 5.0 {
                return;
            }
            // (Where both of them can be, and the player get to from the
            // first.)
            let of = |kind: &str| {
                let def = creatures.get(kind).unwrap();
                Profile::new(def.size, &tempo.apply(&def.movement, false), def.fall_damage.map_or(150.0, |f| f.safe_height)).dreading(def.dread())
            };
            let (man, beast) = (of("player"), of("hollow"));
            let grid = WorldGrid(&sim.world);
            let all: Vec<_> = (0..4000)
                .map(|i| node_of(r.middle + ABOUT * 2.0 * (Vec2::new(unit(salt, 10 + i * 2), unit(salt, 11 + i * 2)) - 0.5)))
                .filter(|n| {
                    let mut v = ways.nav.view(&grid, beast.size);
                    v.stand(*n).is_some() && !v.wet(*n) && !v.wet(*n + IVec2::Y)
                })
                .take(50)
                .collect();
            r.spots.clear();
            if let Some(&first) = all.first() {
                let mut v = ways.nav.view(&grid, man.size);
                let mut at = first;
                r.spots.push(node_feet(at));
                for &n in &all[1..] {
                    if r.spots.len() < 9 && (30.0..160.0).contains(&(n - at).as_vec2().length()) && find(&mut v, &man, at, n, 1, 20_000).whole {
                        at = n;
                        r.spots.push(node_feet(n));
                    }
                }
            }
            if r.spots.len() < if hunt { 5 } else { 1 } {
                r.tries += 1;
                if r.tries > 25 {
                    (r.place, r.tries) = (r.place + 1, 0);
                }
                r.phase = Phase::Pick;
                return;
            }
            // (How much of the player's way it could follow at all, at its
            // size and at others.)
            if hunt && std::env::var("PLATYPUS_RUN_SIZES").is_ok() {
                let def = creatures.get("hollow").unwrap();
                for size in [(25.0, 21.0), (21.0, 21.0), (21.0, 17.0), (17.0, 17.0), (13.0, 17.0)] {
                    let p = Profile::new(size, &tempo.apply(&def.movement, false), 150.0);
                    let mut v = ways.nav.view(&grid, p.size);
                    let legs: Vec<bool> = r.spots.windows(2).map(|w| find(&mut v, &p, node_of(w[0]), node_of(w[1]), 2, 30_000).whole).collect();
                    info!("hollow_run: size {size:?}: {} of {} legs", legs.iter().filter(|l| **l).count(), legs.len());
                }
                (r.place, r.tries, r.phase) = (r.place + 1, 0, Phase::Pick);
                return;
            }
            let start = r.spots[0];
            let from = if hunt { all.iter().map(|n| node_feet(*n)).filter(|p| p.distance(start) > 50.0).min_by(|a, b| a.distance(start).total_cmp(&b.distance(start))).unwrap_or(start) } else { start };
            if film && !hunt {
                commands.entity(me).remove::<crate::camera::CameraTarget>();
            }
            crate::creatures::def::spawn_creature(&mut commands, "hollow", from + Vec2::Y * 2.0, move |e| {
                e.insert(crate::world::ChunkLoader { half_extent: Vec2::new(400.0, 300.0) });
                if film && !hunt {
                    e.insert(crate::camera::CameraTarget);
                }
            });
            if hunt {
                hold(start + Vec2::Y * 16.0);
                commands.entity(me).insert(Way::default());
            }
            *r = Run { phase: Phase::Run, place: r.place, since: t, last: t, aimed: t, goal: 1, middle: r.middle, spots: std::mem::take(&mut r.spots), lo: Vec2::MAX, hi: Vec2::MIN, all: std::mem::take(&mut r.all), ..Run::default() };
        }
        Phase::Run => {
            let on = t - r.since;
            let quiet = on > long * 0.67;
            if hunt {
                let at = pk.body.pos - Vec2::Y * pk.body.half.y;
                if at.distance(r.spots[r.goal]) < 14.0 || t > r.aimed + 9.0 {
                    (r.goal, r.aimed) = ((r.goal + 1) % r.spots.len(), t);
                }
                r.go = (!quiet).then_some(r.spots[r.goal]);
            } else {
                hold(r.middle + Vec2::new(640.0, 0.0));
            }
            let dt = t - r.last;
            r.last = t;
            if let Ok((_, h, k)) = hollow.single() {
                let (clip, pos) = (h.activity().0, k.body.pos);
                let grip = k.loco.clinging();
                let flip = grip != std::mem::replace(&mut r.grip, grip);
                r.trail.push_back((t, pos, flip));
                while r.trail.front().is_some_and(|f| f.0 < t - WINDOW) {
                    r.trail.pop_front();
                }
                let went: f32 = r.trail.iter().zip(r.trail.iter().skip(1)).map(|(a, b)| a.1.distance(b.1)).sum();
                let flips = r.trail.iter().filter(|f| f.2).count();
                let stays = r.trail.iter().all(|f| f.1.distance(pos) < 22.0);
                let near = hunt && pos.distance(pk.body.pos) < 60.0;
                r.here.secs += dt;
                if on > WINDOW && stays && !near && (went > 45.0 || flips > 5) {
                    r.here.fidget += dt;
                    if r.stuck_at.is_none() {
                        r.stuck_at = Some((pos, clip));
                    }
                }
                let i = match grip {
                    None if k.loco.grounded() => 0,
                    None => 5,
                    Some(g) if g.x != 0.0 => 1,
                    Some(g) if g.y > 0.0 => 2,
                    _ if rock_near(&sim, k) => 3,
                    _ => 4,
                };
                r.here.grip[i] += dt;
                r.here.flips += flip as u32;
                if flip {
                    let c = k.loco.contacts;
                    debug!("hollow_run: t {on:.2} {clip} grip {grip:?} at {pos:.1} vel {:.0} ground {} left {} right {} roof {}", k.body.vel, c.ground, c.wall_left, c.wall_right, c.ceiling);
                }
                if i == 3 {
                    *r.here.bare.entry(clip).or_default() += dt;
                }
                if clip != r.was || (on * 2.0) as i32 != ((on - dt) * 2.0) as i32 {
                    let c = k.loco.contacts;
                    debug!("hollow_run: s {on:.2} {clip} at {:.0} vel {:.0} grip {grip:?} g{} l{} r{} c{} wet {:.1}, them {:.0} off ({:.0}), after {:.0}", pos, k.body.vel, c.ground as u8, c.wall_left as u8, c.wall_right as u8, c.ceiling as u8, c.submerged, pk.body.pos - pos, pos.distance(pk.body.pos), h.activity().1 - pos);
                }
                if clip != r.was {
                    *r.here.did.entry(clip).or_default() += 1;
                }
                (r.lo, r.hi) = (r.lo.min(pos), r.hi.max(pos));
                r.here.near += if pos.distance(pk.body.pos) < 130.0 { dt } else { 0.0 };
                r.here.idle += if matches!(clip, "idle" | "roam" | "low" | "listen" | "retreat") { dt } else { 0.0 };
                r.here.blows += (clip != r.was && matches!(clip, "leap" | "rake" | "rend")) as u32;
                r.was = clip;
                r.here.hurt += lost;
                r.here.hits += (lost > 0.5) as u32;
            }
            if on > long {
                r.here.wandered = (r.hi - r.lo).length();
                let gap = hollow.single().map_or(-1.0, |h| h.2.body.pos.distance(pk.body.pos));
                let show = |t: &Tally| {
                    let s = t.secs.max(0.01);
                    let g = t.grip.map(|g| (100.0 * g / s).round() as i32);
                    format!(
                        "fidget {:.1} s, floor {}% side {}% roof {}% back by rock {}% back in the open {}% air {}%, near {:.0}%, passive {:.0}%, {} blows {} hits {:.0} hp, wandered {:.0}, {:.1} grips/s, bare at {:.1?}, did {:?}",
                        t.fidget, g[0], g[1], g[2], g[3], g[4], g[5], 100.0 * t.near / s, 100.0 * t.idle / s, t.blows, t.hits, t.hurt, t.wandered / t.places.max(1) as f32, t.flips as f32 / s, t.bare, t.did
                    )
                };
                info!("hollow_run: place {} at {:.0}: {}, at last {gap:.0} off, stuck {:?}", r.place, r.spots[0], show(&r.here), r.stuck_at);
                let (a, h) = (&mut r.all, &r.here);
                a.secs += h.secs;
                a.fidget += h.fidget;
                (0..6).for_each(|i| a.grip[i] += h.grip[i]);
                a.near += h.near;
                a.idle += h.idle;
                a.hurt += h.hurt;
                a.hits += h.hits;
                a.blows += h.blows;
                a.wandered += h.wandered;
                a.places += 1;
                a.flips += h.flips;
                h.bare.iter().for_each(|(k, v)| *a.bare.entry(k).or_default() += v);
                h.did.iter().for_each(|(k, v)| *a.did.entry(k).or_default() += v);
                info!("hollow_run: ALL {} places: {}", r.all.places, show(&r.all));
                *r = Run { place: r.place + 1, all: std::mem::take(&mut r.all), ..Run::default() };
            }
        }
    }
}

/// The player on its way, as it would run it itself.
pub(super) fn run(sim: Res<SimWorld>, creatures: Res<crate::creatures::def::Creatures>, tempo: Res<crate::tempo::Tempo>, mut ways: ResMut<Ways>, c: Res<Course>, mut player: Query<(&Creature, &Kinematics, &mut Controls, &mut Way), With<LocalPlayer>>, mut jumping: Local<bool>) {
    let (Some(goal), Ok((kind, k, mut c, mut way))) = (c.0.go, player.single_mut()) else { return };
    c.0 = default();
    if let Some(s) = ways.steer(&sim.world, &creatures, &tempo, kind, k, &mut way, goal, false, sim.world.tick()) {
        (c.0.move_x, c.0.move_y, c.0.down) = (s.move_x, s.move_y, s.down);
        c.0.jump = s.jump || *jumping && s.hold;
    }
    *jumping = c.0.jump;
}
