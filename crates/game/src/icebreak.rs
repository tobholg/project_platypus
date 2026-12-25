//! Under ice, with a hand up to it: jump, and you hit it. The first cracks
//! it, the next breaks a hole in it, wide enough to come up through (the
//! leap out: `platypus_physics::locomotion`). Thin ice only.

use bevy::prelude::*;
use platypus_sim::{CellPos, WorldEdit};

use crate::creatures::player::LocalPlayer;
use crate::creatures::{Controls, Kinematics};
use crate::sound::PlaySound;
use crate::vfx::Sparks;
use crate::world::{SimWorld, TICK_HZ, TickSet};

/// Ice this thick at most; no more than this much water between it and
/// their head (cells).
const THIN: i32 = 11;
const REACH: i32 = 15;
/// The hole: this far to each side of them.
const HALF: i32 = 13;
/// Held, they hit it again after so long (s); a crack's good for so long.
const AGAIN: f32 = 0.42;
const LASTS: f32 = 4.0;

static CHIPS: std::sync::LazyLock<crate::magic::runes::Emitter> =
    std::sync::LazyLock::new(|| crate::magic::runes::Emitter { count: 1.0, life: (0.3, 0.8), colors: vec![(236, 248, 255), (178, 216, 240), (120, 170, 210)], speed: 90.0, spread: 1.4, gravity: 240.0, drag: 1.2, size: 2.0, jitter: 9.0, glow: false });

pub struct IceBreakPlugin;

impl Plugin for IceBreakPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(FixedUpdate, knock.after(TickSet::Intent).before(TickSet::Bodies));
    }
}

/// Where it's been cracked, how long ago; since they last hit it.
#[derive(Default)]
struct Cracked {
    at: Option<(Vec2, f32)>,
    since: f32,
    held: bool,
}

/// The ice over a head at `x`, `y`: its underside and its top, if it's
/// near, thin, and there's air on it.
fn lid(kind: impl Fn(i32, i32) -> Lid, x: i32, y: i32) -> Option<(i32, i32)> {
    // (The water may have gone down under it, and left a gap.)
    let under = (y..=y + REACH).find(|&y| !matches!(kind(x, y), Lid::Water | Lid::Air))?;
    let top = (under..=under + THIN).find(|&y| kind(x, y) != Lid::Ice)?;
    (top > under && kind(x, top) == Lid::Air).then_some((under, top - 1))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Lid {
    Water,
    Ice,
    Air,
    Rock,
}

fn knock(mut sim: ResMut<SimWorld>, player: Query<(&Kinematics, &Controls), With<LocalPlayer>>, mut was: Local<Cracked>, mut sounds: MessageWriter<PlaySound>, mut sparks: ResMut<Sparks>, mut trauma: ResMut<crate::fx::Trauma>) {
    let dt = 1.0 / TICK_HZ as f32;
    let was = &mut *was;
    was.since += dt;
    was.at = was.at.map(|(p, t)| (p, t + dt)).filter(|(_, t)| *t < LASTS);
    let Ok((k, c)) = player.single() else { return };
    let pressed = c.0.jump && (!was.held || was.since > AGAIN);
    was.held = c.0.jump;
    if !pressed || was.since < 0.16 || k.loco.contacts.submerged < 0.35 {
        return;
    }
    let mats = sim.world.materials();
    let (Some(ice), Some(rime)) = (mats.id("ice"), mats.id("rime")) else { return };
    let kind = |x: i32, y: i32| match sim.world.get(CellPos::new(x, y)) {
        Some(c) if c.material == ice || c.material == rime => Lid::Ice,
        Some(c) if c.is_air() => Lid::Air,
        Some(c) if sim.world.materials().phys(c.material).kind == platypus_sim::Kind::Liquid => Lid::Water,
        _ => Lid::Rock,
    };
    let (_, max) = k.body.cells_at(k.body.pos);
    let x = k.body.pos.x.floor() as i32;
    let Some((under, top)) = lid(kind, x, max.y) else { return };
    was.since = 0.0;
    let at = Vec2::new(k.body.pos.x, under as f32);
    if was.at.is_none_or(|(p, _)| p.distance(at) > 16.0) {
        was.at = Some((at, 0.0));
        sounds.write(PlaySound::at("wound_crack", at).pitch(1.3).volume(1.4));
        sparks.emit(&CHIPS, 8, at + Vec2::Y * (top - under + 2) as f32, Vec2::Y, Vec2::ZERO);
        trauma.0 = trauma.0.max(0.14);
        info!("ice: cracked, from under");
        return;
    }
    was.at = None;
    info!("ice: broken through, {} thick", top - under + 1);
    for material in [ice, rime] {
        // (Ragged: a cell or two in at the edges, row by row.)
        for y in under - 2..=top {
            let rag = (y * 7 + x).rem_euclid(3);
            sim.queue(WorldEdit::Remove { min: CellPos::new(x - HALF + rag, y), max: CellPos::new(x + HALF - (rag + y).rem_euclid(3), y), material });
        }
    }
    let over = at + Vec2::Y * (top - under + 2) as f32;
    sounds.write(PlaySound::at("wound_crack", at).pitch(1.0).volume(1.8));
    sounds.write(PlaySound::at("frost_set", at).pitch(0.7).volume(1.4));
    sparks.emit(&CHIPS, 34, over, Vec2::Y, Vec2::ZERO);
    trauma.0 = trauma.0.max(0.26);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Thin ice near their head, with air over it: that, and nothing else.
    #[test]
    fn it_knows_a_lid_it_can_break() {
        let at = |gap: i32, thick: i32, over: Lid| lid(|_, y| if y < gap { Lid::Water } else if y < gap + thick { Lid::Ice } else { over }, 0, 0);
        assert_eq!(at(3, 8, Lid::Air), Some((3, 10)));
        assert_eq!(at(0, 1, Lid::Air), Some((0, 0)));
        assert_eq!(at(3, THIN + 3, Lid::Air), None, "too thick");
        assert_eq!(at(REACH + 2, 8, Lid::Air), None, "out of reach");
        assert_eq!(at(3, 8, Lid::Rock), None, "rock on it");
        assert_eq!(at(3, 0, Lid::Air), None, "no ice");
    }
}
