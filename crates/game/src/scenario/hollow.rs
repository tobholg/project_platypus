//! PLATYPUS_WORLD=arena PLATYPUS_ARENA=cave PLATYPUS_SCENARIO=hollow
//! A playable hearing test. Use hollow_test for the scripted sequence.
use super::Scenario;
use crate::creatures::{Creature, Health, Kinematics, custom::hollow::Hollow, player::LocalPlayer};
use crate::hands::lights::{LightOut, Out};
use crate::light::{LightKind, LightSettings, TorchArt, plant_torch};
use crate::sound::PlaySound;
use bevy::prelude::*;

#[derive(Default, Resource)]
pub(super) struct Stage {
    step: u8,
    last: &'static str,
    origin: Vec2,
    grip: Option<Vec2>,
    health: f32,
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn stage(
    s: Res<Scenario>,
    mut commands: Commands,
    mut sim: ResMut<crate::world::SimWorld>,
    mut menu: ResMut<crate::devmenu::DevMenu>,
    player: Query<(Entity, &Kinematics, &Health), With<LocalPlayer>>,
    creatures: Query<(Entity, &Creature)>,
    hollow: Query<(&Hollow, &Kinematics)>,
    settings: Res<LightSettings>,
    art: Option<Res<TorchArt>>,
    items: Option<Res<crate::hands::items::Items>>,
    mut lights: MessageWriter<LightOut>,
    mut sound: MessageWriter<PlaySound>,
    mut state: ResMut<Stage>,
    mut picks: MessageReader<crate::hands::PickStrike>,
) {
    let (Ok((me, pk, hp)), Some(art), Some(items)) = (player.single(), art, items) else {
        return;
    };
    let t = s.elapsed;
    // Let the arena finish attaching the dummies' sprites and parts
    // before replacing them. A grounded player can exist on frame one.
    if state.step == 0 && t > 1.1 {
        menu.open = false;
        state.origin = pk.body.pos;
        for (e, c) in &creatures {
            if matches!(c.kind.as_str(), "dummy" | "sandbag") {
                commands.entity(e).despawn();
            }
        }
        if matches!(s.name.as_str(), "hollow" | "hollow_climb" | "hollow_under" | "hollow_corner") && sim.generator.stage().is_some() {
            warren(&mut sim, state.origin.x as i32);
        }
        let floor = |dx: f32| {
            let x = pk.body.pos.x + dx;
            let y = crate::creatures::spawn::find_ground(&sim.world, x as i32, pk.body.pos.y as i32 + 20, 100)?;
            Some(Vec2::new(x, y as f32))
        };
        for dx in [-32.0, 143.0] {
            if let Some(at) = floor(dx) {
                plant_torch(&mut commands, at, &settings, &art);
            }
        }
        let spawn = match s.name.as_str() {
            "hollow_corner" => Some(Vec2::new(state.origin.x + 123., platypus_worldgen::arena::FLOOR as f32 + 43.)),
            "hollow_under" => Some(Vec2::new(state.origin.x, platypus_worldgen::arena::FLOOR as f32 - 75.)),
            "hollow_scent" => floor(52.),
            _ => floor(92.),
        };
        if let Some(at) = spawn {
            let corner = s.name == "hollow_corner";
            crate::creatures::def::spawn_creature(&mut commands, "hollow", at, move |e| {
                // Give it a grip under the roof before it starts its patrol.
                if corner && let Some(mut k) = e.get_mut::<Kinematics>() {
                    k.body.vel.y = 135.;
                }
            });
        }
        state.step = 1;
    }
    if s.name == "hollow" {
        return;
    }
    let Ok((h, k)) = hollow.single() else { return };
    let (clip, target) = h.activity();
    for pick in picks.read() {
        info!("hollow: real pick at {:?}", (pick.from - state.origin).round());
        state.step = 6;
    }
    if k.loco.clinging() != state.grip {
        state.grip = k.loco.clinging();
        info!("hollow: grip {:?} at {:?}", state.grip, (k.body.pos - state.origin).round());
    }
    if state.last != clip || hp.hp != state.health {
        state.health = hp.hp;
        info!("hollow: t {t:.2} {clip} at {:?} target {:?} hp {}", (k.body.pos - state.origin).round(), (target - state.origin).round(), hp.hp);
        state.last = clip;
    }
    if s.name == "hollow_climb" && state.step == 1 && state.grip == Some(Vec2::Y) && clip == "idle" {
        state.step = 5;
    }
    if s.name != "hollow_test" {
        return;
    }
    match state.step {
        1 if t > 2.4 => {
            // Hear a pick to the right. The listener should attack the
            // empty tunnel even with a lit player standing on its left.
            sound.write(PlaySound::at("mine_stone", state.origin + Vec2::X * 162.0));
            state.step += 1;
        }
        2 if t > 6.0 && clip == "idle" => {
            // Actual thrown torch, including flight and settling.
            lights.write(LightOut {
                by: me,
                item: items.id("torch").unwrap(),
                kind: LightKind::Torch,
                how: Out::Throw { from: pk.body.pos + Vec2::X * 9.0, vel: Vec2::new(232.0, 112.0) },
            });
            state.step += 1;
        }
        3 if clip == "recover" => state.step = 4,
        4 if clip == "idle" => state.step = 5,
        _ => {}
    }
}

/// A real pick stroke from the hotbar, through cursor targeting, hand
/// cooldown, tool power and the world edit, after testing both decoys.
pub(super) fn mine(
    state: Res<Stage>,
    s: Res<Scenario>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    player: Query<&Kinematics, With<LocalPlayer>>,
    mut cursor: ResMut<crate::camera::CursorOverride>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
) {
    if s.name == "hollow_under" {
        if (1.7..1.84).contains(&s.elapsed) {
            keys.press(KeyCode::KeyD);
        } else {
            keys.release(KeyCode::KeyD);
        }
    }
    if state.step < 5 {
        return;
    }
    let Ok(k) = player.single() else { return };
    if state.step == 5 {
        cursor.0 = Some(k.body.pos + Vec2::new(16., -33.));
        mouse.press(MouseButton::Left);
    } else {
        mouse.release(MouseButton::Left);
        cursor.0 = None;
    }
}

/// An inside corner up to a shelf, and a low return tunnel below the
/// player. Leave the uneven mining floor intact in the central chamber.
fn warren(sim: &mut crate::world::SimWorld, x: i32) {
    use platypus_sim::{Cell, CellPos};
    let y = platypus_worldgen::arena::FLOOR;
    let stone = sim.materials().id("stone").unwrap();
    let at = |dx, dy| CellPos::new(x + dx, y + dy);
    let mut tunnel = |a: (i32, i32), b: (i32, i32), radius| {
        let count = ((a.0 - b.0).abs() + (a.1 - b.1).abs()) / 5 + 1;
        for t in 0..=count {
            let center = at(a.0 + (b.0 - a.0) * t / count, a.1 + (b.1 - a.1) * t / count);
            for p in platypus_sim::edit::disc(center, radius) {
                sim.world.set(p, Cell::AIR);
            }
        }
    };
    tunnel((-145, 19), (-145, 99), 24);
    tunnel((-145, 101), (68, 127), 24);
    tunnel((65, 123), (139, 120), 29);
    tunnel((-35, 103), (-35, 46), 22);
    tunnel((-94, 5), (-94, -54), 22);
    tunnel((-94, -55), (43, -60), 20);
    tunnel((38, -60), (189, -55), 24);
    tunnel((205, -49), (221, 14), 24);
    // A column and an overhang. Leave the inner faces continuous so
    // the hands can walk the inside corner, roughen the outer stone.
    let mut rock = |dx, dy| {
        sim.world.set(at(dx, dy), Cell::new(stone, ((dx * 19 + dy * 37) & 255) as u8));
    };
    for dx in -6..=193 {
        let ragged = ((dx as f32 / 9.).sin() * 3.) as i32;
        let lip = ((30 - dx).max(0) as f32 * 0.3) as i32;
        for dy in (64 - lip)..=(84 + ragged) {
            if dx >= (dy - 78) / 2 - ragged {
                rock(dx, dy);
            }
        }
    }
    for dy in -9..=75 {
        let ragged = ((dy as f32 / 6.).sin() * 4.) as i32;
        for dx in 169..=(186 + ragged) {
            rock(dx, dy);
        }
    }
}
