//! PLATYPUS_WORLD=arena PLATYPUS_ARENA=cave PLATYPUS_SCENARIO=hollow
//! A playable hearing test. Use hollow_test for the scripted sequence.
//! `hollow_wall` (`PLATYPUS_ARENA=flat`): a big chasm's back wall, the
//! player out of the way on a ledge, noises here and there on it: how it
//! climbs, listens, rests and springs there.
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
    mut player: Query<(Entity, &mut Kinematics, &Health), With<LocalPlayer>>,
    creatures: Query<(Entity, &Creature)>,
    hollow: Query<(&Hollow, &Kinematics), Without<LocalPlayer>>,
    settings: Res<LightSettings>,
    art: Option<Res<TorchArt>>,
    items: Option<Res<crate::hands::items::Items>>,
    mut lights: MessageWriter<LightOut>,
    mut sound: MessageWriter<PlaySound>,
    mut state: ResMut<Stage>,
    mut picks: MessageReader<crate::hands::PickStrike>,
    mut toggles: ResMut<crate::light::LightToggles>,
) {
    let (Ok((me, mut pk, hp)), Some(art), Some(items)) = (player.single_mut(), art, items) else {
        return;
    };
    let t = s.elapsed;
    // Let the arena finish attaching the dummies' sprites and parts
    // before replacing them. A grounded player can exist on frame one.
    if state.step == 0 && t > 1.1 {
        menu.open = false;
        if s.name == "hollow_wall" {
            chasm(&mut sim);
            let at = Vec2::new(WALL.0 as f32 + 30., platypus_worldgen::arena::FLOOR as f32 + 125.);
            (pk.body.pos, pk.body.vel, pk.prev_pos) = (at, Vec2::ZERO, at);
            for (x, y) in (0..6).flat_map(|x| (0..4).map(move |y| (x, y))) {
                let at = Vec2::new((WALL.0 + 35 + x * 75) as f32, (platypus_worldgen::arena::FLOOR + 20 + y * 65) as f32);
                plant_torch(&mut commands, at, &settings, &art);
            }
        }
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
            "hollow_wall" => Some(Vec2::new(WALL.0 as f32 + 220., platypus_worldgen::arena::FLOOR as f32)),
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
    // (Seen close to, wherever it goes.)
    if s.name == "hollow_wall" && state.step == 1
        && let Some((e, _)) = creatures.iter().find(|(_, c)| c.kind == "hollow")
    {
        // (What the player can't see from its ledge is dark: shown anyway.)
        toggles.enabled = false;
        commands.entity(me).remove::<crate::camera::CameraTarget>();
        commands.entity(e).insert(crate::camera::CameraTarget);
    }
    let Ok((h, k)) = hollow.single() else { return };
    let (clip, target) = h.activity();
    if s.name == "hollow_wall"
        && let Some((_, x, y)) = CALLS.get(state.step as usize - 1).filter(|c| t > c.0)
    {
        sound.write(PlaySound::at("mine_stone", Vec2::new(WALL.0 as f32 + x, platypus_worldgen::arena::FLOOR as f32 + y)));
        state.step += 1;
    }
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
    if state.step < 5 || s.name == "hollow_wall" {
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

/// `hollow_wall`'s: its left and right edge, and how high it goes.
const WALL: (i32, i32, i32) = (780, 1230, 270);
/// When something sounds on it (s), and where (from its foot's left end).
const CALLS: [(f32, f32, f32); 5] = [(2.4, 390., 215.), (6.0, 120., 225.), (9.6, 400., 70.), (13.2, 230., 250.), (16.5, 230., 20.)];

fn chasm(sim: &mut crate::world::SimWorld) {
    use platypus_sim::{CellPos, WorldEdit};
    let Some(stone) = sim.materials().id("stone") else { return };
    let (b, floor) = (platypus_sim::edit::BLOCK, platypus_worldgen::arena::FLOOR);
    for bx in WALL.0 / b..WALL.1 / b {
        for by in floor / b..(floor + WALL.2) / b {
            sim.queue(WorldEdit::PlaceBlock { block: CellPos::new(bx, by), material: stone, back: true, most: u32::MAX });
        }
    }
    for x in (WALL.0..WALL.0 + 60).step_by(3) {
        sim.queue(WorldEdit::Paint { center: CellPos::new(x, floor + 104), radius: 3, material: stone, overwrite: true });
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
