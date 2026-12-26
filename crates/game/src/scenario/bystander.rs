//! `bystander` (`PLATYPUS_WORLD=arena PLATYPUS_ARENA=flat`): whom does a
//! monster go for, with somebody else nearer? A `PLATYPUS_KIND` (the fallen
//! templar) at 1000, one of the village 70 to its left, the player 170 to
//! its right, both held where they stand and kept whole. Logs the first
//! blow on each, how many, and which of them it was beside, at the end.

use super::*;
use crate::creatures::{Creature, Health, Team};

const MID: f32 = 1000.0;
const THEM: f32 = MID - 70.0;
const YOU: f32 = MID + 170.0;
/// It has this long (s).
const LONG: f32 = 14.0;

#[derive(Default)]
pub(super) struct Run {
    began: bool,
    said: bool,
    /// On the player, on the other: blows, the first of them.
    blows: [(u32, f32); 2],
    /// Ticks nearer the player, and nearer the other.
    beside: [u32; 2],
}

pub(super) fn bystander_script(mut commands: Commands, s: Res<Scenario>, mut bodies: Query<(Entity, &Creature, &Team, &mut Kinematics, &mut Health)>, mut felt: MessageReader<crate::combat::Felt>, mut run: Local<Run>) {
    if s.name != "bystander" {
        return;
    }
    let (t, fl) = (s.elapsed, platypus_worldgen::arena::FLOOR as f32);
    if t < 0.6 {
        return;
    }
    let kind = std::env::var("PLATYPUS_KIND").unwrap_or_else(|_| "fallen_templar".into());
    if !run.began {
        run.began = true;
        for (e, _, team, ..) in &bodies {
            if *team != Team::Player {
                commands.entity(e).despawn();
            }
        }
        crate::creatures::def::spawn_creature(&mut commands, &kind, Vec2::new(MID, fl), |_| {});
        crate::creatures::def::spawn_creature(&mut commands, "guide", Vec2::new(THEM, fl), |_| {});
        return;
    }
    for f in felt.read().filter(|f| f.dealt > 0.0) {
        let Ok((_, _, team, ..)) = bodies.get(f.target) else { continue };
        if team.hunted() {
            let b = &mut run.blows[(*team != Team::Player) as usize];
            *b = (b.0 + 1, if b.0 == 0 { t } else { b.1 });
        }
    }
    let mut at = None;
    for (_, c, team, mut k, mut h) in &mut bodies {
        if c.kind == kind {
            at = Some(k.body.pos.x);
        } else if team.hunted() {
            h.hp = h.max;
            k.body.pos.x = if *team == Team::Player { YOU } else { THEM };
            k.body.vel.x = 0.0;
        }
    }
    if let Some(x) = at {
        run.beside[((x - YOU).abs() > (x - THEM).abs()) as usize] += 1;
    }
    if t > LONG && !run.said {
        run.said = true;
        let [you, them] = run.blows;
        let near = run.beside[0] as f32 / (run.beside[0] + run.beside[1]).max(1) as f32;
        info!("bystander: {kind}: {} blows on the player (first at {:.1} s), {} on the other (first at {:.1} s); nearer the player {:.0}% of the time", you.0, you.1, them.0, them.1, near * 100.0);
    }
}
