//! The player is a creature like any other (`creatures/player.ron`); its
//! brain is the keyboard. Co-op adds a network brain that writes the same
//! `Controls` from a remote peer's input.

use bevy::prelude::*;
use platypus_physics::Intent;
use serde::Deserialize;

use super::Controls;
use super::brain::RegisterBrain;
use crate::camera::{CursorWorld, FreeCamera};

pub struct PlayerPlugin;

/// The player controlled on this machine (camera follows, chunks load around it).
#[derive(Component)]
pub struct LocalPlayer {
    pub standing_half: f32,
}

/// Leave a cell of clearance under a three-block roof (standing takes four).
const CROUCH_HEIGHT: f32 = (3 * platypus_sim::BLOCK - 1) as f32;

impl LocalPlayer {
    /// Resize about the soles. Keep a low profile after Ctrl is released until
    /// the entire standing box clears the roof, even on a step or in mid-jump.
    pub fn stance(&self, grid: &impl platypus_physics::Grid, k: &mut super::Kinematics, intent: &mut Intent) {
        let mut low = intent.crouch && k.loco.grounded() && !k.loco.is_dashing();
        if !low && k.body.half.y < self.standing_half {
            let mut upright = k.body;
            upright.pos.y += self.standing_half - upright.half.y;
            upright.half.y = self.standing_half;
            let (min, max) = upright.cells_at(upright.pos);
            low = platypus_physics::body::overlaps_solid(grid, min, max);
        }
        intent.crouch = low;
        self.resize(k, low);
    }

    pub fn resize(&self, k: &mut super::Kinematics, low: bool) {
        let half = if low { self.standing_half.min(CROUCH_HEIGHT * 0.5) } else { self.standing_half };
        k.body.pos.y += half - k.body.half.y;
        k.body.half.y = half;
        k.loco.crouching = low;
    }
}

/// Reads the local keyboard. A/D or ←/→ move (Ctrl held: crouch and creep), Space jump, Shift dash, E
/// the grappling hook.
/// (W stays free: it is the free-camera fly key and will be "up/look up".)
#[derive(Component, Deserialize, Default)]
pub struct KeyboardBrain;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.register_brain::<KeyboardBrain>("keyboard")
            .init_resource::<HeldKeys>()
            .add_systems(PreUpdate, sample_keys)
            .add_systems(FixedUpdate, keyboard_brain.in_set(super::brain::BrainSet));
    }
}

/// Keys are sampled every frame and consumed every tick, so a tap between two
/// ticks is never lost (frames and ticks run at different rates).
#[derive(Resource, Default)]
pub(crate) struct HeldKeys {
    intent: Intent,
    jump_tapped: bool,
    dash_tapped: bool,
    hook_tapped: bool,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn sample_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    harpoon: Res<crate::gear::hook::HarpoonInHand>,
    cursor: Res<CursorWorld>,
    taken: Res<crate::dev::KeyboardTaken>,
    open: Res<crate::hands::InventoryOpen>,
    dying: Res<crate::death::Dying>,
    mut held: ResMut<HeldKeys>,
) {
    // (Dead, on the death screen: nothing moves it.)
    if taken.0 || dying.0.is_some() {
        // (The art editor has the keyboard: stand still, keep looking.)
        held.intent = Intent { aim: held.intent.aim, ..default() };
        return;
    }
    let right = keys.any_pressed([KeyCode::KeyD, KeyCode::ArrowRight]) as i32 as f32;
    let left = keys.any_pressed([KeyCode::KeyA, KeyCode::ArrowLeft]) as i32 as f32;
    held.intent.move_x = right - left;
    // Ctrl held: crouched, creeping (quiet: under what a hunter hears as
    // feet on the run, and lower to be seen over cover).
    // (With the inventory open, Shift and Ctrl are for clicking stacks:
    // no dash, no crouch.)
    let modifiers = !open.0;
    held.intent.crouch = modifiers && keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    held.intent.jump = keys.pressed(KeyCode::Space);
    held.intent.dash = modifiers && keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    // (A harpoon in hand: the left button fires it too.)
    let harpooning = harpoon.0 && !open.0;
    held.intent.hook = keys.pressed(KeyCode::KeyE) || (harpooning && mouse.pressed(MouseButton::Left));
    held.intent.down = keys.any_pressed([KeyCode::KeyS, KeyCode::ArrowDown]);
    held.intent.move_y = keys.any_pressed([KeyCode::KeyW, KeyCode::ArrowUp]) as i32 as f32 - held.intent.down as i32 as f32;
    held.jump_tapped |= keys.just_pressed(KeyCode::Space);
    held.dash_tapped |= modifiers && keys.any_just_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    held.hook_tapped |= keys.just_pressed(KeyCode::KeyE) || (harpooning && mouse.just_pressed(MouseButton::Left));
    if let Some(c) = cursor.0 {
        held.intent.aim = c;
    }
}

fn keyboard_brain(mut held: ResMut<HeldKeys>, free: Res<FreeCamera>, mut q: Query<(&mut Controls, Option<&crate::combat::Stamina>, Option<&crate::gear::shield::Guard>), With<KeyboardBrain>>) {
    let mut intent = if free.0 { Intent { aim: held.intent.aim, ..default() } } else { held.intent };
    // A press released before this tick still counts as a press this tick.
    if !free.0 {
        intent.jump |= held.jump_tapped;
        intent.dash |= held.dash_tapped;
        intent.hook |= held.hook_tapped;
    }
    held.jump_tapped = false;
    held.dash_tapped = false;
    held.hook_tapped = false;
    for (mut c, stamina, guard) in &mut q {
        c.0 = intent;
        // (A dash is a dodge: too tired, no dodge.)
        if stamina.is_some_and(|s| s.cur < 1.0) {
            c.0.dash = false;
        }
        // (A shield up: walking, not running.)
        if guard.is_some_and(|g| g.raised) {
            c.0.move_x *= crate::gear::shield::GUARD_PACE;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creatures::Kinematics;
    use platypus_physics::{Body, Grid, Occupancy, move_and_collide};

    struct Tunnel(i32);

    impl Grid for Tunnel {
        fn occupancy(&self, x: i32, y: i32) -> Occupancy {
            if y < 0 || ((10..50).contains(&x) && y >= self.0) { Occupancy::Solid } else { Occupancy::Empty }
        }
    }

    #[test]
    fn crouch_crosses_three_blocks_and_waits_for_the_back_of_the_head_to_clear() {
        let player = LocalPlayer { standing_half: 14.5 };
        let pos = Vec2::new(0.0, player.standing_half);
        let mut k = Kinematics { body: Body::new(pos, Vec2::new(11.0, 29.0)), loco: default(), prev_pos: pos };
        k.body.step_height = 9;
        k.loco.contacts.ground = true;
        let tunnel = Tunnel(24);
        let walk = |k: &mut Kinematics, grid: &Tunnel, distance: f32| {
            k.body.vel = Vec2::new(distance, 0.0);
            move_and_collide(grid, &mut k.body, 1.0)
        };
        assert!(walk(&mut k, &tunnel, 20.0).wall_right);
        player.stance(&tunnel, &mut k, &mut Intent { crouch: true, ..default() });
        assert_eq!(k.body.bottom(), 0.0);
        assert_eq!(k.body.half, Vec2::new(5.5, 11.5));
        assert!(walk(&mut k, &Tunnel(16), 20.0).wall_right);
        assert!(!walk(&mut k, &tunnel, 20.0).wall_right);
        let mut released = Intent::default();
        player.stance(&tunnel, &mut k, &mut released);
        assert!(released.crouch && k.loco.crouching);
        k.body.pos.x = 55.0;
        k.loco.contacts.ground = false;
        player.stance(&tunnel, &mut k, &mut Intent::default());
        assert!(k.loco.crouching);
        k.body.pos.x = 55.5;
        player.stance(&tunnel, &mut k, &mut Intent::default());
        assert!(!k.loco.crouching);
        assert_eq!(k.body.half.y, player.standing_half);
        assert_eq!(k.body.bottom(), 0.0);
    }
}
