//! `doors` (`PLATYPUS_WORLD=arena PLATYPUS_ARENA=flat`): does what's after you
//! follow you through a door? A closed passage, a shut door across it at
//! 1000 (it opens for the player and shuts behind them), and a
//! `PLATYPUS_KIND` (the skeleton) hunting them. Once it's so near, the player
//! runs through and on, and stops. Over and over: how near it was, how far
//! on they stop, on the level or up a stair behind the door. For each, when
//! the door shut on it, when it had it open, when it was at the player; and
//! how many of them got there. (`PLATYPUS_DOORS=n`: only the nth.)
//! What should stay shut: `PLATYPUS_BUILT=1`, the door's one a player built;
//! `PLATYPUS_UNSEEN=1`, the player's past it from the start, running by a
//! room whose own has never seen them.

use super::*;
use crate::creatures::Health;
use crate::creatures::brain::senses::Alert;

/// How near it is when they run, how far past the door they stop (cells),
/// and whether that's up the stair.
const TRIALS: [(f32, f32, bool); 9] = [(50.0, 60.0, false), (50.0, 140.0, false), (90.0, 60.0, false), (90.0, 140.0, false), (140.0, 60.0, false), (140.0, 200.0, false), (50.0, 110.0, true), (90.0, 110.0, true), (140.0, 110.0, true)];
const DOOR: i32 = 1000;
/// It has this long to get to them (s).
const LONG: f32 = 14.0;

#[derive(Default)]
pub(super) struct Run {
    built: bool,
    nth: usize,
    began: f32,
    /// Since: they ran; the door shut behind them; it's open again; it's at
    /// them.
    ran: Option<f32>,
    shut: Option<f32>,
    open: Option<f32>,
    there: Option<f32>,
    passed: u32,
    tried: u32,
    said: f32,
}

#[allow(clippy::type_complexity)]
pub(super) fn doors_script(
    mut commands: Commands,
    s: Res<Scenario>,
    mut sim: ResMut<SimWorld>,
    mut player: Query<(&mut Kinematics, &mut Health), With<LocalPlayer>>,
    them: Query<(Entity, &crate::creatures::Creature, &Kinematics, Option<&Alert>), Without<LocalPlayer>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut run: Local<Run>,
) {
    if s.name != "doors" {
        return;
    }
    let (t, fl) = (s.elapsed, platypus_worldgen::arena::FLOOR);
    let Ok((mut k, mut h)) = player.single_mut() else { return };
    h.hp = h.max;
    keys.release(KeyCode::KeyD);
    if t < 0.6 {
        return;
    }
    let kind = std::env::var("PLATYPUS_KIND").unwrap_or_else(|_| "skeleton".into());
    let only = std::env::var("PLATYPUS_DOORS").ok().and_then(|v| v.parse::<usize>().ok());
    if run.nth == 0 && !run.built {
        run.nth = only.unwrap_or(0);
    }
    let door = CellPos::new(DOOR + 4, fl + 20);
    let Some(&(near, on, stair)) = TRIALS.get(run.nth).filter(|_| only.is_none_or(|n| n == run.nth)) else {
        if run.tried > 0 {
            info!("doors: {kind}: {} of {} got to the player", run.passed, run.tried);
            run.tried = 0;
        }
        return;
    };
    if run.began == 0.0 {
        // The passage, its door shut, and the stair behind it or not.
        let mats = sim.materials().clone();
        let (stone, wood) = (mats.expect_id("stone"), mats.expect_id("door"));
        for x in 640..1300 {
            for y in 0..190 {
                let wall = x < 660 || x >= 1280 || y >= 170 || x < DOOR + 8 && y >= 48 && (x >= DOOR || y >= 64);
                let step = stair && x >= DOOR + 40 && y < (((x - DOOR - 40) / 6 + 1) * 4).min(64);
                let cell = if wall || step { platypus_sim::Cell::new(stone, (x * y % 200) as u8) } else { platypus_sim::Cell::AIR };
                sim.world.set(CellPos::new(x, fl + y), cell);
            }
        }
        sim.world.apply_edit(&platypus_sim::WorldEdit::Stamp { corner: CellPos::new(DOOR, fl), w: 8, h: 48, material: wood });
        if std::env::var("PLATYPUS_BUILT").is_ok() {
            for (x, y) in (0..8).flat_map(|x| (0..48).map(move |y| (x, y))) {
                let p = CellPos::new(DOOR + x, fl + y);
                if let Some(mut c) = sim.world.get(p) {
                    c.marks |= platypus_sim::cell::marks::PLAYER_BUILT;
                    sim.world.set(p, c);
                }
            }
        }
        for (e, ..) in &them {
            commands.entity(e).despawn();
        }
        let from = if std::env::var("PLATYPUS_UNSEEN").is_ok() { 40.0 } else { -60.0 };
        k.body.pos = Vec2::new(DOOR as f32 + from, fl as f32 + k.body.half.y);
        (k.prev_pos, k.body.vel) = (k.body.pos, Vec2::ZERO);
        crate::creatures::def::spawn_creature(&mut commands, &kind, Vec2::new(DOOR as f32 - 60.0 - near - 60.0, fl as f32), |_| {});
        *run = Run { built: true, nth: run.nth, began: t, passed: run.passed, tried: run.tried, ..default() };
        return;
    }
    let x = k.body.pos.x;
    let Some((_, _, wk, alert)) = them.iter().find(|x| x.1.kind == kind) else { return };
    let off = wk.body.pos.distance(k.body.pos);
    if run.ran.is_none() && (off < near || t - run.began > 5.0) {
        run.ran = Some(t);
    }
    let end = (DOOR + 8) as f32 + on;
    if run.ran.is_some() && x < end {
        keys.press(KeyCode::KeyD);
    }
    let shut = sim.world.door_at(door).is_some_and(|d| d.1);
    let past = x > (DOOR + 20) as f32;
    if past && shut && run.shut.is_none() && wk.body.pos.x < DOOR as f32 {
        run.shut = Some(t);
    }
    if run.shut.is_some() && !shut && run.open.is_none() {
        run.open = Some(t);
    }
    if past && off < 46.0 && wk.body.pos.x > DOOR as f32 {
        run.there = run.there.or(Some(t));
    }
    let wary = alert.map(|a| a.wary);
    if std::env::var("PLATYPUS_DOORLOG").is_ok() && t > run.said {
        run.said = t + 0.25;
        info!("doors: {} t {:.2} it's at {:.0}, {:.0} up, {wary:?}, last knew them at {:?}; the player at {x:.0}; the door {}", run.nth, t - run.began, wk.body.pos.x - DOOR as f32, wk.body.pos.y - wk.body.half.y - fl as f32, alert.map(|a| a.last.round() - Vec2::new(DOOR as f32, fl as f32)), if shut { "shut" } else { "open" });
    }
    let since = run.ran.map_or(0.0, |r| t - r);
    // (It's there, or it's given up.)
    let done = since > 3.0 && wary == Some(crate::creatures::brain::senses::Wary::Idle);
    if run.there.is_some() || done || since > LONG {
        let after = |w: Option<f32>| w.zip(run.ran).map_or("never".to_string(), |(w, r)| format!("{:.1} s", w - r));
        info!("doors: {kind} {near:.0} behind, stopped {on:.0} on{}: shut on it {}, open again {}, at the player {} (it's {:.0} from the door, {wary:?})", if stair { " up a stair" } else { "" }, after(run.shut), after(run.open), after(run.there), wk.body.pos.x - DOOR as f32);
        run.tried += 1;
        run.passed += run.there.is_some() as u32;
        run.nth += 1;
        run.began = 0.0;
    }
}
