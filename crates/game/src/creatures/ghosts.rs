//! What every ghost is to whoever walks into it, whatever else it does.
//!
//! - **Through one** (`Shade`): the cold of the grave, a heart's worth, if
//!   you walk through it, or it through you, once each time. A dash slips
//!   it. Its own blows (a pounce, an embrace) are that instead, not both;
//!   and what isn't there (in the rock, faded out) can't be walked into.
//! - **Terrified** (`Terrified`): and it freezes you: a deer in headlights,
//!   its eyes on what it saw, able to do nothing, for `FRIGHT`. Then your
//!   nerve holds a while (`STEADY`). A ghost leaves you be while you're
//!   frozen (their own code: `Terrified::held`), and one that's already
//!   striking doesn't terrify, so it's never a blow you can't answer.
//! - **How they die** (`dying.rs`).

use bevy::prelude::*;

use super::body::animation::Animator;
use super::player::LocalPlayer;
use super::{Controls, HEART_HP, Harm, Health, Kinematics, Team};
use crate::combat::{Hit, Invulnerable, Swing, Untouched};
use crate::sound::PlaySound;
use crate::world::TickSet;

pub mod dying;

const DT: f32 = (1.0 / crate::world::TICK_HZ) as f32;

/// Frozen this long by walking through one (s); and nothing terrifies you
/// for this long after.
pub const FRIGHT: f32 = 0.8;
const STEADY: f32 = 8.0;
/// What going through one costs.
pub const COLD: f32 = HEART_HP;
/// How much of its body, and of yours, has to meet (of their halves).
const DEEP: Vec2 = Vec2::new(0.6, 0.7);
const CLIP: &str = "terrified";

pub struct GhostsPlugin;

impl Plugin for GhostsPlugin {
    fn build(&self, app: &mut App) {
        dying::build(app);
        app.add_message::<Terrify>()
            .add_systems(FixedUpdate, freeze.after(super::brain::BrainSet).before(super::move_creatures))
            .add_systems(FixedUpdate, through.after(super::move_creatures).in_set(TickSet::Bodies));
    }
}

/// A ghost, as something to walk through: its own code keeps it so.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Shade {
    /// It isn't there to walk into, just now.
    gone: bool,
    /// What it's doing is a blow with its body: that, and not this.
    blow: bool,
    /// It's striking: its cold, but no terror.
    striking: bool,
    /// They're in one another already.
    within: bool,
}

impl Shade {
    pub fn set(&mut self, gone: bool, blow: bool, striking: bool) {
        (self.gone, self.blow, self.striking) = (gone, blow, striking);
    }
}

/// Frighten them stiff: whom, by what's there, for so long (s).
#[derive(Message, Clone, Copy, Debug)]
pub struct Terrify {
    pub who: Entity,
    pub of: Vec2,
    pub secs: f32,
}

#[derive(Component, Clone, Copy, Debug)]
pub struct Terrified {
    /// Frozen this long yet, and at first (s).
    pub left: f32,
    pub whole: f32,
    of: Vec2,
    /// Their nerve holds this long yet.
    steady: f32,
}

impl Terrified {
    pub fn held(&self) -> bool {
        self.left > 0.0
    }

    /// How much of it's left (0..1).
    pub fn share(&self) -> f32 {
        (self.left / self.whole.max(0.01)).clamp(0.0, 1.0)
    }

    /// How far their torch gutters (0..1): out, almost, at first.
    pub fn gutter(&self) -> f32 {
        if self.held() { 0.55 + 0.4 * self.share() } else { 0.0 }
    }
}

/// Whether two bodies are in one another, not only touching.
fn meet(at: Vec2, half: Vec2, other: Vec2, others: Vec2) -> bool {
    let d = (at - other).abs() - (half + others) * DEEP;
    d.max_element() < 0.0
}

#[allow(clippy::type_complexity)]
fn through(
    mut shades: Query<(Entity, &mut Shade, &Kinematics, &Health, Has<Untouched>), Without<super::Dormant>>,
    who: Query<(Entity, &Kinematics, &Team, &Health, Option<&Invulnerable>), Without<Shade>>,
    mut hits: MessageWriter<Hit>,
    mut frights: MessageWriter<Terrify>,
    mut sounds: MessageWriter<PlaySound>,
    mut sparks: ResMut<crate::vfx::Sparks>,
) {
    for (ghost, mut shade, k, h, untouched) in &mut shades {
        let there = !shade.gone && !untouched && h.hp > 0.0;
        let met = who.iter().find(|(_, wk, team, wh, _)| there && team.hunted() && wh.hp > 0.0 && meet(k.body.pos, k.body.half, wk.body.pos, wk.body.half));
        let was = std::mem::replace(&mut shade.within, met.is_some());
        let Some((who, wk, _, _, inv)) = met.filter(|_| !was && !shade.blow) else { continue };
        // (Dashed through it, or only just struck: nothing, till they're
        // out of it and in again.)
        if wk.loco.is_dashing() || inv.is_some_and(|i| i.left > 0.0) {
            continue;
        }
        let at = wk.body.pos;
        // (From no side: there's no holding a shield up to it.)
        hits.write(Hit { by: Some(ghost), target: who, damage: COLD, harm: Harm::Frost, knock: Vec2::ZERO, stun: 0.0, at, dir: Vec2::X * wk.loco.facing, weight: 1.2, crit: false });
        sounds.write(PlaySound::at("ghost_through", at));
        sparks.emit(&dying::BREATH, 22, at, Vec2::Y, wk.body.vel * 0.3);
        if !shade.striking {
            frights.write(Terrify { who, of: k.body.pos, secs: FRIGHT });
        }
    }
}

#[allow(clippy::type_complexity)]
fn freeze(
    mut commands: Commands,
    mut frights: MessageReader<Terrify>,
    mut q: Query<(Entity, &mut Controls, &Kinematics, &Health, Option<&mut Terrified>, Option<&mut Animator>), With<LocalPlayer>>,
    shades: Query<(&Shade, &Kinematics), Without<LocalPlayer>>,
    mut sounds: MessageWriter<PlaySound>,
    mut trauma: ResMut<crate::fx::Trauma>,
) {
    for f in frights.read() {
        let Ok((e, _, k, h, on, _)) = q.get(f.who) else { continue };
        if h.hp <= 0.0 || on.is_some() {
            continue;
        }
        commands.entity(e).insert(Terrified { left: f.secs, whole: f.secs, of: f.of, steady: STEADY }).remove::<Swing>();
        sounds.write(PlaySound::at("gasp", k.body.pos).pitch(1.3).volume(1.4));
        trauma.0 = (trauma.0 + 0.3).min(1.0);
    }
    for (e, mut c, k, h, on, anim) in &mut q {
        let Some(mut on) = on else { continue };
        let mut anim = anim;
        if !on.held() || h.hp <= 0.0 {
            on.left = 0.0;
            on.steady -= DT;
            if let Some(a) = anim.as_mut().filter(|a| a.force.as_deref() == Some(CLIP)) {
                a.force = None;
            }
            if on.steady <= 0.0 {
                commands.entity(e).remove::<Terrified>();
            }
            continue;
        }
        // (Its heart: twice, and twice again.)
        let t = on.whole - on.left;
        if [0.1, 0.26, 0.6, 0.76, 1.1, 1.26].iter().any(|b| t <= *b && t + DT > *b) {
            sounds.write(PlaySound::at("heartbeat", k.body.pos));
        }
        // (All it does is stare at it, wherever it goes; not to and fro
        // while it's in it still.)
        let p = k.body.pos;
        if let Some(at) = shades.iter().filter(|s| !s.0.gone).map(|s| s.1.body.pos).min_by(|a, b| a.distance(on.of).total_cmp(&b.distance(on.of))) {
            on.of = at;
        }
        let look = if (on.of.x - p.x).abs() < 6.0 { p + Vec2::new(k.loco.facing * 40.0, 0.0) } else { on.of };
        c.0 = super::Intent { aim: look, ..default() };
        if let Some(a) = anim.as_mut().filter(|a| a.force.as_deref() != Some(CLIP)) {
            a.play(CLIP);
        }
        on.left -= DT;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// You can stand by one, and cut at it, without its cold; not in it.
    #[test]
    fn near_a_ghost_is_not_in_it() {
        let (ghost, you) = (Vec2::new(7.5, 17.0), Vec2::new(5.5, 14.5));
        assert!(meet(Vec2::ZERO, ghost, Vec2::new(4.0, -3.0), you));
        assert!(!meet(Vec2::ZERO, ghost, Vec2::new(12.0, 0.0), you));
        // (Jumped over.)
        assert!(!meet(Vec2::ZERO, ghost, Vec2::new(0.0, 26.0), you));
    }

    /// Frozen for less than your nerve holds after; never one on another.
    #[test]
    fn it_is_brief_and_not_again_soon() {
        assert!(FRIGHT < 1.0 && STEADY > 5.0 * FRIGHT);
        let t = Terrified { left: 0.0, whole: FRIGHT, of: Vec2::ZERO, steady: STEADY };
        assert!(!t.held() && t.gutter() == 0.0);
    }
}
