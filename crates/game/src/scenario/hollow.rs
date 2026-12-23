//! PLATYPUS_WORLD=arena PLATYPUS_ARENA=cave PLATYPUS_SCENARIO=hollow
//! A playable hearing test. Use hollow_test for the scripted sequence.
use super::Scenario;
use crate::creatures::{Creature, Health, Kinematics, custom::hollow::Hollow, player::LocalPlayer};
use crate::hands::lights::{LightOut, Out};
use crate::light::{LightKind, LightSettings, TorchArt, plant_torch};
use crate::sound::PlaySound;
use bevy::prelude::*;

#[derive(Default)]
pub(super) struct Stage {
    step: u8,
    last: &'static str,
    origin: Vec2,
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn stage(
    s: Res<Scenario>,
    mut commands: Commands,
    sim: Res<crate::world::SimWorld>,
    mut menu: ResMut<crate::devmenu::DevMenu>,
    player: Query<(Entity, &Kinematics, &Health), With<LocalPlayer>>,
    creatures: Query<(Entity, &Creature)>,
    hollow: Query<(&Hollow, &Kinematics)>,
    settings: Res<LightSettings>,
    art: Option<Res<TorchArt>>,
    items: Option<Res<crate::hands::items::Items>>,
    mut lights: MessageWriter<LightOut>,
    mut sound: MessageWriter<PlaySound>,
    mut state: Local<Stage>,
) {
    let (Ok((me, pk, hp)), Some(art), Some(items)) = (player.single(), art, items) else {
        return;
    };
    let t = s.elapsed;
    if state.step == 0 && t > 1.1 {
        menu.open = false;
        state.origin = pk.body.pos;
        for (e, c) in &creatures {
            if matches!(c.kind.as_str(), "dummy" | "sandbag") {
                commands.entity(e).despawn();
            }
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
        if let Some(at) = floor(92.0) {
            crate::creatures::def::spawn_creature(&mut commands, "hollow", at, |_| {});
        }
        state.step = 1;
    }
    if s.name != "hollow_test" {
        return;
    }
    let Ok((h, k)) = hollow.single() else { return };
    let (clip, target) = h.activity();
    if state.last != clip {
        info!(
            "hollow: t {t:.2} {clip} at {:?} target {:?} hp {}",
            (k.body.pos - state.origin).round(),
            (target - state.origin).round(),
            hp.hp
        );
        state.last = clip;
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
                how: Out::Throw {
                    from: pk.body.pos + Vec2::X * 9.0,
                    vel: Vec2::new(232.0, 112.0),
                },
            });
            state.step += 1;
        }
        3 if t > 10.3 && clip == "idle" => {
            sound.write(PlaySound::at("mine_stone", pk.body.pos));
            state.step += 1;
        }
        _ => {}
    }
}
