//! `ropefall` (`PLATYPUS_WORLD=arena PLATYPUS_ARENA=flat`): hurt while
//! hanging. A stone beam 150 up, with a climbing chain beside it. The player
//! hooks the beam and climbs (`PLATYPUS_HOOK`: which hook), hanging still:
//! - `blow`: struck (a heart): off the rope;
//! - `grace`: hooked on again at once and struck in the grace after a hit
//!   (nothing lost): stays on;
//! - `burn`: burning, a heart cracking: on till it goes, then off;
//! - `chain`: up the chain (W held throughout) and struck: off it, and a
//!   fall before W takes hold again.
//!
//! Logs each: PASS or FAIL.

use bevy::prelude::*;
use platypus_sim::{CellPos, WorldEdit};

use super::Scenario;
use crate::camera::CursorOverride;
use crate::combat::Hit;
use crate::creatures::player::LocalPlayer;
use crate::creatures::{Harm, Health, Kinematics};
use crate::gear::hook::Rope;
use crate::hanging::ClimbingChain;
use crate::world::SimWorld;

const BEAM: f32 = 150.0;
const AT: f32 = 800.0;
const CHAIN: f32 = 1000.0;

#[derive(Default)]
pub(super) struct Run {
    step: u8,
    since: f32,
    /// Its height when it was struck; the lowest after; when it was off;
    /// whether it was seen on after that.
    struck: f32,
    low: f32,
    off: Option<f32>,
    seen: bool,
    fails: u32,
}

type Me<'a> = (Entity, &'a mut Kinematics, &'a mut crate::gear::Equipment, Option<&'a Rope>, &'a mut Health, Has<ClimbingChain>);

#[allow(clippy::too_many_arguments)]
pub(super) fn script(
    mut commands: Commands,
    s: Res<Scenario>,
    mut sim: ResMut<SimWorld>,
    items: Option<Res<crate::hands::items::Items>>,
    mut cursor: ResMut<CursorOverride>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut hits: MessageWriter<Hit>,
    mut player: Query<Me, With<LocalPlayer>>,
    mut r: Local<Run>,
) {
    if s.name != "ropefall" {
        return;
    }
    let (Ok((e, mut k, mut eq, rope, mut h, chained)), Some(items)) = (player.single_mut(), items) else { return };
    let r = &mut *r;
    let fl = platypus_worldgen::arena::FLOOR as f32;
    let up = k.body.pos.y - k.body.half.y - fl;
    let dt = s.elapsed - r.since;
    let roped = rope.is_some_and(|r| r.roped());
    let mut held: Vec<KeyCode> = Vec::new();
    let next = |r: &mut Run, step: u8| *r = Run { step, since: s.elapsed, fails: r.fails, ..default() };
    let put = |k: &mut Kinematics, x: f32| {
        k.body.pos = Vec2::new(x, fl + 1.0 + k.body.half.y);
        k.body.vel = Vec2::ZERO;
        k.prev_pos = k.body.pos;
    };
    let mut strike = || {
        hits.write(Hit { by: None, target: e, damage: 20.0, harm: Harm::Pierce, knock: Vec2::new(120.0, 40.0), stun: 0.2, at: k.body.pos, dir: Vec2::X, weight: 1.0, crit: false });
    };
    let say = |r: &mut Run, what: &str, ok: bool, more: String| {
        r.fails += !ok as u32;
        info!("ropefall: {} {what}: {more}", if ok { "PASS" } else { "FAIL" });
    };
    // Off, from when it was struck: when, and how low it got.
    let falling = |r: &mut Run, on: bool| {
        r.low = if r.low == 0.0 { up } else { r.low.min(up) };
        if !on && r.off.is_none() {
            r.off = Some(dt);
        }
        r.seen |= on && r.off.is_some();
    };
    cursor.0 = Some(Vec2::new(AT, fl + BEAM));
    // Up onto the rope: thrown at the beam, then climbed a while.
    let climb = |held: &mut Vec<KeyCode>| {
        if (0.4..0.9).contains(&dt) {
            held.push(KeyCode::KeyE);
        }
        if (1.4..1.75).contains(&dt) {
            held.push(KeyCode::KeyW);
        }
    };
    match r.step {
        0 if s.elapsed > 0.5 => {
            let Some(stone) = sim.materials().id("stone") else { return };
            for x in (740..=1040).step_by(4) {
                sim.queue(WorldEdit::Paint { center: CellPos::new(x, (fl + BEAM) as i32 + 4), radius: 4, material: stone, overwrite: true });
            }
            crate::hanging::spawn_hanging(&mut commands, platypus_worldgen::HangingKind::ClimbChain, Vec2::new(CHAIN, fl + BEAM), BEAM - 20.0);
            if let (Some(slot), Some(id)) = (crate::gear::WORN.iter().position(|w| *w == crate::gear::Slot::Hook), items.id(&std::env::var("PLATYPUS_HOOK").unwrap_or_else(|_| "rope_hook".into()))) {
                eq.worn[slot] = Some(crate::hands::items::Stack::new(id, 1));
            }
            put(&mut k, AT);
            next(r, 1);
        }
        // blow, then grace straight after.
        1 => {
            climb(&mut held);
            if dt >= 2.4 {
                info!("ropefall: hanging {up:.0} up: {}", if roped { "on the rope" } else { "NOT on the rope" });
                r.fails += !roped as u32;
                strike();
                next(r, 2);
                r.struck = up;
            }
        }
        2 => {
            falling(r, roped);
            // (On again while it falls.)
            if (0.2..0.25).contains(&dt) {
                let ok = r.off.is_some_and(|t| t < 0.12) && r.low < r.struck;
                let (off, low, was) = (r.off, r.low, r.struck);
                if !r.seen {
                    say(r, "blow", ok, format!("struck {was:.0} up, off the rope after {off:.2?} s, {low:.0} up at 0.2 s"));
                }
                r.seen = true;
            }
            if (0.25..0.33).contains(&dt) {
                held.push(KeyCode::KeyE);
            }
            if dt >= 0.4 && roped || dt >= 0.85 {
                let on = roped;
                strike();
                next(r, 3);
                r.seen = on;
            }
        }
        3 if dt >= 0.2 => {
            let on = r.seen;
            say(r, "grace", on && roped, format!("hooked on again as it fell: {on}; struck in the grace, still on: {roped}"));
            put(&mut k, AT);
            h.hp = h.max;
            next(r, 4);
            r.low = -1.0;
        }
        // Down first (jump lets go), then up again: burn.
        4 => {
            if dt < 0.05 {
                held.push(KeyCode::Space);
            }
            if dt > 0.8 {
                put(&mut k, AT);
                next(r, 5);
            }
        }
        5 => {
            climb(&mut held);
            if dt >= 2.2 {
                if r.struck == 0.0 {
                    info!("ropefall: burning, {up:.0} up: {}, {:?}", if roped { "on the rope" } else { "NOT on the rope" }, rope.map(|r| r.state().0));
                    r.struck = h.left();
                    r.seen = roped;
                }
                let was = h.left();
                if was >= r.struck {
                    h.linger(1.0, Harm::Fire, || crate::death::Cause::of(Harm::Fire));
                }
                if h.left() < was {
                    // (On until now.)
                    r.seen &= roped;
                    r.low = dt;
                }
                if r.low > 0.0 && dt > r.low + 0.12 {
                    let (on, t) = (r.seen, r.low - 2.2);
                    say(r, "burn", on && !roped, format!("on for {t:.2} s of burning: {on}; the heart gone, off: {}", !roped));
                    put(&mut k, CHAIN);
                    h.hp = h.max;
                    next(r, 6);
                }
            }
            if dt > 12.0 {
                say(r, "burn", false, "no heart went".into());
                put(&mut k, CHAIN);
                next(r, 6);
            }
        }
        // chain: W held all along.
        6 => {
            // (Once the grace after the burn's over.)
            if dt > 1.2 {
                held.push(KeyCode::KeyW);
            }
            if chained && up > 70.0 || dt > 4.0 {
                info!("ropefall: {up:.0} up: {}", if chained { "on the chain" } else { "NOT on the chain" });
                r.fails += !chained as u32;
                strike();
                next(r, 7);
                r.struck = up;
            }
        }
        7 => {
            held.push(KeyCode::KeyW);
            falling(r, chained);
            if dt >= 0.5 {
                let (off, low, was) = (r.off, r.low, r.struck);
                let ok = off.is_some_and(|t| t < 0.12) && !r.seen && low < was - 15.0;
                say(r, "chain", ok, format!("struck {was:.0} up, off after {off:.2?} s, fell to {low:.0} with W held"));
                info!("ropefall: done, {} failed", r.fails);
                next(r, 8);
            }
        }
        _ => {}
    }
    for key in [KeyCode::KeyE, KeyCode::KeyW, KeyCode::Space] {
        if held.contains(&key) {
            if !keys.pressed(key) {
                keys.press(key);
            }
        } else if keys.pressed(key) {
            keys.release(key);
        }
    }
}
