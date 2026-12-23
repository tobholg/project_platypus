//! `caverun`: hunters let loose in the generated caves, one route at a time.
//!
//! The player's held still (and healed) at one end of a route the planner
//! finds whole without digging, `PLATYPUS_KIND` (a spider) put down at the
//! other end, already hunting. How long it takes, how long it's stuck
//! (within its own size of where it was for 1.5 s), at what, and how often
//! it leaves the ground: a line each, and the tally at the end. The whole
//! hunter's run here, its darts, pounces and moves with it; the follower
//! alone, far faster, is `cargo test … way_course` (`way_bench.rs`).
//!
//! `PLATYPUS_RUN_FROM`: the first route; `PLATYPUS_RUN_SECS`: s each (15).

use super::*;
use crate::creatures::brain::{hunter::Hunter, senses::Alert, way::{Way, Ways}};
use crate::creatures::{Creature, WorldGrid};
use platypus_nav::{Profile, find, node_feet, node_of};

/// The one running.
#[derive(Component)]
pub(super) struct Runner;

/// How far about the middle of a patch its routes' ends are (cells).
const ABOUT: Vec2 = Vec2::new(380.0, 260.0);

#[derive(Default)]
enum Phase {
    #[default]
    Pick,
    Load,
    Put,
    Run,
}

#[derive(Default)]
pub(super) struct Run {
    phase: Phase,
    route: u64,
    tries: u64,
    since: f32,
    middle: Vec2,
    start: Vec2,
    goal: Vec2,
    planned: f32,
    trail: std::collections::VecDeque<(f32, Vec2)>,
    stuck: f32,
    at: String,
    hops: u32,
    grounded: bool,
    last: f32,
    /// Routes run, got there, s stuck.
    tally: (u32, u32, f32),
}

fn unit(a: u64, b: u64) -> f32 {
    (platypus_sim::rng::hash(&[a, b, 0xCA7E]) % 100_000) as f32 / 100_000.0
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn caverun_script(
    mut commands: Commands,
    s: Res<Scenario>,
    sim: Res<SimWorld>,
    mut ways: ResMut<Ways>,
    creatures: Res<crate::creatures::def::Creatures>,
    tempo: Res<crate::tempo::Tempo>,
    mut player: Query<(&mut Kinematics, &mut crate::creatures::Health), With<LocalPlayer>>,
    others: Query<Entity, (With<Creature>, Without<LocalPlayer>, Without<Runner>)>,
    runner: Query<(Entity, &Kinematics, &Way), (With<Runner>, Without<LocalPlayer>)>,
    me: Query<Entity, (With<LocalPlayer>, With<crate::camera::CameraTarget>)>,
    mut r: Local<Run>,
) {
    if s.name != "caverun" {
        return;
    }
    let Ok((mut pk, mut health)) = player.single_mut() else { return };
    health.hp = health.max;
    for e in &others {
        commands.entity(e).try_despawn();
    }
    let kind = std::env::var("PLATYPUS_KIND").unwrap_or_else(|_| "spider".into());
    let get = |n: &str| std::env::var(n).ok().and_then(|v| v.parse::<f32>().ok());
    let Some(def) = creatures.get(&kind) else { return };
    let t = s.elapsed;
    if t < 1.0 {
        r.route = get("PLATYPUS_RUN_FROM").unwrap_or(0.0) as u64;
        return;
    }
    let mut hold = |at: Vec2| {
        pk.body.pos = at;
        pk.prev_pos = at;
        pk.body.vel = Vec2::ZERO;
    };
    let up = Vec2::Y * 14.5;
    let salt = r.route * 1000 + r.tries;
    match r.phase {
        Phase::Pick => {
            let home = sim.generator.spawn_point();
            r.middle = Vec2::new(home.x as f32 + (unit(salt, 1) - 0.5) * 6000.0, home.y as f32 - 250.0 - unit(salt, 2) * 1300.0);
            r.since = t;
            r.phase = Phase::Load;
        }
        // (All of the patch there first: the same routes every run.)
        Phase::Load => {
            hold(r.middle);
            let there = (-4..=4).all(|y| (-4..=4).all(|x| sim.world.get(CellPos::from_world(r.middle.x + ABOUT.x * x as f32 / 4.0, r.middle.y + ABOUT.y * y as f32 / 4.0)).is_some()));
            if !there && t < r.since + 5.0 {
                return;
            }
            let p = Profile::new(def.size, &tempo.apply(&def.movement, false), def.fall_damage.map_or(150.0, |f| f.safe_height)).dreading(def.dread());
            let grid = WorldGrid(&sim.world);
            let mut v = ways.nav.view(&grid, p.size);
            let spots: Vec<_> = (0..4000)
                .map(|i| node_of(r.middle + ABOUT * 2.0 * (Vec2::new(unit(salt, 10 + i * 2), unit(salt, 11 + i * 2)) - 0.5)))
                .filter(|n| v.stand(*n).is_some() && !v.wet(*n) && !v.wet(*n + IVec2::Y))
                .take(40)
                .collect();
            let found = (0..60).filter(|_| spots.len() > 1).find_map(|i| {
                let pick = |k: u64| spots[(unit(salt, 9000 + i * 2 + k) * spots.len() as f32) as usize % spots.len()];
                let (a, b) = (pick(0), pick(1));
                if !(35.0..105.0).contains(&(a - b).as_vec2().length()) {
                    return None;
                }
                let path = find(&mut v, &p, a, b, 1, 20_000);
                path.whole.then(|| (a, b, path.steps.iter().map(|s| s.1.secs).sum::<f32>()))
            });
            match found {
                Some((a, b, planned)) => {
                    (r.start, r.goal, r.planned) = (node_feet(a) + Vec2::Y * 3.0, node_feet(b) + Vec2::Y * 3.0 + up, planned);
                    r.since = t;
                    r.phase = Phase::Put;
                }
                None => {
                    r.tries += 1;
                    if r.tries > 25 {
                        (r.route, r.tries) = (r.route + 1, 0);
                    }
                    r.phase = Phase::Pick;
                }
            }
        }
        Phase::Put => {
            hold(r.goal);
            if t < r.since + 0.4 {
                return;
            }
            let (start, goal) = (r.start, r.goal);
            let film = std::env::var("PLATYPUS_SHOTS").is_ok();
            if let Some(me) = me.iter().next().filter(|_| film) {
                commands.entity(me).remove::<crate::camera::CameraTarget>();
            }
            crate::creatures::def::spawn_creature(&mut commands, &kind, start, move |e| {
                e.insert((Runner, crate::world::ChunkLoader { half_extent: Vec2::new(400.0, 300.0) }, Alert::hunting(goal)));
                if let Some(mut h) = e.get_mut::<Hunter>() {
                    (h.aggro, h.leash) = (4000.0, 0.0);
                }
                // (Pictures are of it.)
                if film {
                    e.insert(crate::camera::CameraTarget);
                }
            });
            *r = Run { phase: Phase::Run, route: r.route, since: t, last: t, start, goal, planned: r.planned, tally: r.tally, ..Run::default() };
        }
        Phase::Run => {
            hold(r.goal);
            let next = |r: &mut Run| *r = Run { route: r.route + 1, tally: r.tally, ..Run::default() };
            let Ok((e, k, way)) = runner.single() else {
                if t > r.since + 1.5 {
                    next(&mut r);
                }
                return;
            };
            let (pos, dt) = (k.body.pos, t - r.last);
            r.last = t;
            let ground = k.loco.grounded();
            r.hops += (r.grounded && !ground && k.body.vel.y > 40.0 && k.loco.clinging().is_none()) as u32;
            r.grounded = ground;
            r.trail.push_back((t, pos));
            while r.trail.front().is_some_and(|(at, _)| *at < t - 1.5) {
                r.trail.pop_front();
            }
            let near = def.size.0.max(12.0);
            if t > r.since + 1.6 && r.trail.iter().all(|(_, p)| p.distance(pos) < near) {
                r.stuck += dt;
                if r.at.is_empty() {
                    let holds = k.loco.clinging().map_or(if ground { "ground" } else { "air" }, |c| if c.y > 0.0 { "ceiling" } else if c.x != 0.0 { "wall" } else { "back wall" });
                    r.at = format!("{:?} on {holds} at {:.0} (dig {}, whole {})", way.step(), pos, way.dig.is_some(), way.whole);
                }
            }
            let there = pos.distance(r.goal) < 45.0 || pos.distance(r.goal) < 95.0 && crate::creatures::moves::clear(&sim, pos, r.goal);
            if there || t - r.since > get("PLATYPUS_RUN_SECS").unwrap_or(15.0) {
                r.tally = (r.tally.0 + 1, r.tally.1 + there as u32, r.tally.2 + r.stuck);
                info!(
                    "caverun: {kind} route {} {} in {:.1} s (planned {:.1}), stuck {:.1} s {}, {} hops; so far {} of {} there, stuck {:.0} s",
                    r.route, if there { "there" } else { "NOT THERE" }, t - r.since, r.planned, r.stuck, r.at, r.hops, r.tally.1, r.tally.0, r.tally.2
                );
                commands.entity(e).try_despawn();
                next(&mut r);
            }
        }
    }
}
