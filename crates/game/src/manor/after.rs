//! The house, afterwards. Nothing says how it ended; it's how it's left.
//!
//! - She's **free** (`bride_freed`): the front door stands open, and there's
//!   nobody in the house. The harpsichord's shut. On the desk there's one
//!   letter, and it's finished (`pages.ron`: `last_letter`).
//! - She's **dead**, killed: the guests get up and dance. It's still barred,
//!   and it's still cold. They'll be at it when you've gone.

use bevy::prelude::*;

use super::{FREED, Manor, RUNG, WOKEN};
use crate::creatures::custom::bride::Bride;
use crate::creatures::custom::household::{Guest, of_the_house};
use crate::creatures::player::LocalPlayer;
use crate::creatures::{Creature, Kinematics, def::spawn_creature};
use crate::progress::Progress;
use crate::sound::PlaySound;
use crate::world::SimWorld;

/// They've been got up again to dance, she being dead.
const DANCING: &str = "manor:dancing";
/// Out of sight (cells): what changes in the house changes there.
const UNSEEN: f32 = 330.0;
/// Where the couples begin, from the gallery (`worldgen` puts the first
/// ones there; `household::waltz` has them from then on).
const COUPLES: [(f32, &str, &str); 4] = [(-264.0, "guest_lady", "guest_lord"), (-192.0, "guest_lord", "guest_lady"), (-124.0, "guest_lady", "guest_lord"), (-8.0, "guest_lord", "guest_lady")];

pub(super) fn install(app: &mut App) {
    app.add_systems(Update, (empty, open, dance));
}

/// Free, she's nowhere else (nor will be); and they've gone home.
#[allow(clippy::type_complexity)]
fn empty(mut commands: Commands, time: Res<Time>, mut next: Local<f32>, player: Query<(&Kinematics, &Progress), With<LocalPlayer>>, brides: Query<Entity, Added<Bride>>, come: Query<(Entity, &Creature), (Added<Creature>, Without<LocalPlayer>)>, house: Query<(Entity, &Creature, &Kinematics), Without<LocalPlayer>>) {
    let Ok((k, progress)) = player.single() else { return };
    if !progress.done.contains(FREED) {
        return;
    }
    for e in brides.iter().chain(come.iter().filter(|(_, who)| of_the_house(&who.kind)).map(|(e, _)| e)) {
        commands.entity(e).try_despawn();
    }
    *next -= time.delta_secs();
    if *next > 0.0 {
        return;
    }
    *next = 0.3;
    for (e, who, ck) in &house {
        if of_the_house(&who.kind) && ck.body.pos.distance(k.body.pos) > UNSEEN {
            commands.entity(e).try_despawn();
        }
    }
}

/// The front door, thrown open; and far off, the bell.
fn open(mut sim: ResMut<SimWorld>, manor: Res<Manor>, player: Query<&Progress, With<LocalPlayer>>, mut rang: Local<bool>, mut sounds: MessageWriter<PlaySound>) {
    let Ok(progress) = player.single() else { return };
    super::locks::throw_open(&mut sim, &manor, progress);
    // (In this sitting only: a save opened after's quiet.)
    if progress.done.contains(FREED) {
        if !std::mem::replace(&mut *rang, true) && !progress.done.contains("glimpse:door") {
            sounds.write(PlaySound::here("tower_bell").volume(0.45).pitch(1.12));
        }
    } else {
        *rang = false;
    }
}

/// Dead, there's nobody to say it's over.
fn dance(mut commands: Commands, sim: Res<SimWorld>, manor: Res<Manor>, mut player: Query<(&Kinematics, &mut Progress), With<LocalPlayer>>, guests: Query<(Entity, &Kinematics), With<Guest>>) {
    let Ok((k, mut progress)) = player.single_mut() else { return };
    if !progress.kills.contains_key("ghost_bride") || progress.done.contains(FREED) || progress.done.contains(DANCING) {
        return;
    }
    let Some(music) = manor.place(&sim, "music") else { return };
    let floor = music - Vec2::Y * 96.0;
    // (Loaded, and nobody there to see it.)
    let loaded = [-280.0, 0.0].iter().all(|x| sim.world.get(platypus_sim::CellPos::from_world(floor.x + x, floor.y + 4.0)).is_some());
    if !loaded || (k.body.pos - floor + Vec2::X * 130.0).abs().max_element() < UNSEEN {
        return;
    }
    info!("manor: they dance");
    for (e, g) in &guests {
        if g.body.pos.distance(floor) < 560.0 && (g.body.pos.y - floor.y).abs() < 60.0 {
            commands.entity(e).despawn();
        }
    }
    for (x, a, b) in COUPLES {
        for (who, dx) in [(a, -4.0), (b, 4.0)] {
            spawn_creature(&mut commands, who, floor + Vec2::new(x + dx, 0.0), |_| {});
        }
    }
    progress.done.remove(WOKEN);
    progress.done.remove(RUNG);
    progress.done.insert(DANCING.into());
}
