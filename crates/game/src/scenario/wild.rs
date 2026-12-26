//! PLATYPUS_WORLD=arena PLATYPUS_ARENA=flat PLATYPUS_SCENARIO=wild
//! PLATYPUS_WILD: which wild things (`doe+doe+stag+fawn`), a pack of them, on
//!   rolling ground, the camera on the first.
//! PLATYPUS_OFF: how far off the player is (cells).
//! PLATYPUS_COME: the second the player starts walking at them (0: never;
//!   they're a long way off).
//! PLATYPUS_POOL: water in the hollows, up to so high over the floor.
//! PLATYPUS_KILL: the second they all drop dead.
//! `wild_world`, in a real world by day (`PLATYPUS_LIFE_RATE=30`): what's
//!   turned up, the camera on the nearest of PLATYPUS_WILD (one kind).
//! Says every second what each is at, and how far feet that are down slid.
use super::Scenario;
use crate::creatures::body::alive::Alive;
use crate::creatures::brain::tactics::Pack;
use crate::creatures::{Creature, Kinematics, player::LocalPlayer};
use bevy::prelude::*;
use platypus_sim::{Cell, CellPos};

/// Where it is, across; how far off the player starts.
const FROM: i32 = 1000;
const TO: i32 = 1860;
const MID: f32 = 1420.0;

#[derive(Default)]
pub(super) struct Stage {
    step: u8,
    said: f32,
    /// Each foot last frame: down, and where.
    feet: std::collections::HashMap<(Entity, usize, bool), f32>,
    slid: f32,
    stood: f32,
}

/// The ground's height there, over the arena's floor.
fn hill(x: i32) -> i32 {
    let x = x as f32;
    // (With PLATYPUS_POOL, a deep hollow in the middle, and shores.)
    let dip = if std::env::var("PLATYPUS_POOL").is_ok() { 60.0 - 52.0 * (-((x - MID) / 150.0).powi(4)).exp() - 24.0 } else { 0.0 };
    (dip.max(-4.0) + 9.0 + 7.0 * (x / 47.0).sin() + 5.0 * (x / 19.0 + 1.0).sin() + 1.4 * (x / 5.0).sin()).round() as i32
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn stage(
    s: Res<Scenario>,
    time: Res<Time>,
    mut commands: Commands,
    mut sim: ResMut<crate::world::SimWorld>,
    mut menu: ResMut<crate::devmenu::DevMenu>,
    mut player: Query<(Entity, &mut Kinematics), With<LocalPlayer>>,
    creatures: Query<(Entity, &Creature)>,
    wild: Query<(Entity, &Creature, &Kinematics, &Alive), Without<LocalPlayer>>,
    cams: Query<Entity, With<crate::camera::CameraTarget>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut hits: MessageWriter<crate::combat::Hit>,
    mut state: Local<Stage>,
) {
    let Ok((me, mut pk)) = player.single_mut() else { return };
    let t = s.elapsed;
    let come: f32 = std::env::var("PLATYPUS_COME").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let floor = platypus_worldgen::arena::FLOOR;
    let kinds = std::env::var("PLATYPUS_WILD").unwrap_or("doe+doe+stag+fawn".into());
    if s.name == "wild_world" && state.step == 0 && t > 1.1 {
        menu.open = false;
        if wild.iter().any(|w| kinds.split('+').any(|k| k == w.1.kind)) {
            state.step = 1;
        }
    } else if state.step == 0 && t > 1.1 {
        menu.open = false;
        for (e, c) in &creatures {
            if matches!(c.kind.as_str(), "dummy" | "sandbag") {
                commands.entity(e).despawn();
            }
        }
        let dirt = sim.materials().id("dirt").expect("dirt");
        for x in FROM..TO {
            for y in floor..floor + hill(x) {
                sim.world.set(CellPos::new(x, y), Cell::new(dirt, (x * 7 + y * 13) as u8));
            }
        }
        if let Some(pool) = std::env::var("PLATYPUS_POOL").ok().and_then(|v| v.parse::<i32>().ok()) {
            let water = sim.materials().id("water").expect("water");
            for x in FROM + 100..TO - 100 {
                for y in floor + hill(x)..floor + pool {
                    sim.world.set(CellPos::new(x, y), Cell::new(water, (x * 7 + y * 13) as u8));
                }
            }
        }
        let off = std::env::var("PLATYPUS_OFF").ok().and_then(|v| v.parse().ok()).unwrap_or(if come > 0.0 { 240.0 } else { 390.0 });
        let at = Vec2::new(MID - off, (floor + hill((MID - off) as i32)) as f32 + 20.0);
        (pk.body.pos, pk.body.vel, pk.prev_pos) = (at, Vec2::ZERO, at);
        for (n, kind) in kinds.split('+').enumerate() {
            let x = MID + n as f32 * 34.0;
            crate::creatures::def::spawn_creature(&mut commands, kind, Vec2::new(x, (floor + hill(x as i32)) as f32 + 1.0), move |e| {
                e.insert(Pack { id: 77, rank: n as u32 });
            });
        }
        state.step = 1;
    }
    if state.step == 1
        && let Some((e, ..)) = wild.iter().filter(|w| s.name == "wild" || kinds.split('+').any(|k| k == w.1.kind)).min_by(|a, b| a.2.body.pos.x.total_cmp(&b.2.body.pos.x))
    {
        for c in &cams {
            commands.entity(c).remove::<crate::camera::CameraTarget>();
        }
        commands.entity(e).insert(crate::camera::CameraTarget);
        commands.entity(me).remove::<crate::camera::CameraTarget>();
        state.step = 2;
    }
    if come > 0.0 && t > come && t < come + 2.5 {
        keys.press(KeyCode::KeyD);
    } else if come > 0.0 {
        keys.release(KeyCode::KeyD);
    }
    if state.step == 2 && std::env::var("PLATYPUS_KILL").ok().and_then(|v| v.parse::<f32>().ok()).is_some_and(|at| t > at) {
        state.step = 3;
        for (e, _, k, _) in &wild {
            hits.write(crate::combat::Hit { by: Some(me), target: e, damage: 9999.0, harm: crate::creatures::Harm::Slash, knock: Vec2::ZERO, stun: 0.0, at: k.body.pos, dir: Vec2::X, weight: 1.0, crit: false });
        }
    }
    // Feet that are down, in a gait: where they are, against last time.
    for (e, _, k, a) in &wild {
        let goes = matches!(a.clip(), "walk" | "trot" | "run" | "stalk") && k.loco.grounded();
        for (i, (x, up)) in a.feet().into_iter().enumerate() {
            if !goes || up > 0.05 || (a.wild.winged() && i < 2) {
                state.feet.remove(&(e, i, k.loco.facing > 0.0));
                continue;
            }
            let at = a.x + x * k.loco.facing;
            if let Some(was) = state.feet.insert((e, i, k.loco.facing > 0.0), at).filter(|was| (was - at).abs() < 3.0) {
                state.slid += (at - was).abs();
                state.stood += time.delta_secs();
            }
        }
    }
    if t >= state.said {
        state.said = t.floor() + 1.0;
        let each: Vec<String> = wild.iter().map(|(_, c, k, a)| format!("{} {} at {:.0},{:.0} going {:.0}", c.kind, a.clip(), k.body.pos.x - MID, k.body.pos.y - floor as f32, k.body.vel.x)).collect();
        info!("wild: t {t:.0} {} [{}] feet slid {:.1} cells in {:.1} s down", sim.generator.biome_hint(pk.body.pos.x as i32).unwrap_or("nowhere"), each.join("; "), state.slid, state.stood);
    }
}
