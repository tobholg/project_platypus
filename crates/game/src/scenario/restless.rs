//! A moonlit stretch of level ground for walking, fighting or recording a take.
use super::Scenario;
use crate::creatures::{Creature, Kinematics, def::spawn_creature, player::LocalPlayer};
use crate::light::{LightSettings, TorchArt, plant_torch};
use bevy::prelude::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn stage(
    s: Res<Scenario>,
    mut commands: Commands,
    mut menu: ResMut<crate::devmenu::DevMenu>,
    player: Query<&Kinematics, With<LocalPlayer>>,
    creatures: Query<(Entity, &Creature)>,
    settings: Res<LightSettings>,
    art: Option<Res<TorchArt>>,
    mut started: Local<bool>,
) {
    if *started || s.elapsed < 1.1 {
        return;
    }
    let (Ok(pk), Some(art)) = (player.single(), art) else { return };
    menu.open = false;
    for (e, c) in &creatures {
        if matches!(c.kind.as_str(), "dummy" | "sandbag") {
            commands.entity(e).despawn();
        }
    }
    let floor = Vec2::new(pk.body.pos.x, platypus_worldgen::arena::FLOOR as f32);
    for i in -2..=2 {
        plant_torch(&mut commands, floor + Vec2::X * (i as f32 * 150. - 38.), &settings, &art);
    }
    let mode = std::env::var("PLATYPUS_ZOMBIE").unwrap_or_default();
    if mode != "solo" && mode != "reel" {
        let kind = if mode == "crimson" { "zombie_crimson" } else { "zombie" };
        spawn_creature(&mut commands, kind, floor + Vec2::X * 135., |_| {});
        if mode == "pack" {
            spawn_creature(&mut commands, "zombie", floor - Vec2::X * 142., |_| {});
            spawn_creature(&mut commands, "zombie_crimson", floor + Vec2::X * 154., |_| {});
        }
    }
    *started = true;
}

// A repeatable take using actual game input. Never press keys in play mode.
pub(super) fn reel(s: Res<Scenario>, mut keys: ResMut<ButtonInput<KeyCode>>) {
    let t = s.elapsed;
    for (key, held) in [
        (KeyCode::KeyD, (1.65..3.2).contains(&t)),
        (KeyCode::Space, (2.16..2.56).contains(&t)),
        (KeyCode::KeyA, (3.55..5.14).contains(&t)),
        (KeyCode::ControlLeft, (3.36..4.23).contains(&t)),
        (KeyCode::ShiftLeft, (4.45..5.04).contains(&t)),
        (KeyCode::KeyF, (5.53..5.62).contains(&t)),
    ] {
        if held { keys.press(key) } else { keys.release(key) }
    }
}
