//! Hauntings: what a ghost does to the world round it, whatever else it
//! does: every spirit (`kinds.ron`), as `CreatureDef::haunt` says or, saying
//! nothing, as `HauntDef::default`.
//!
//! - **Cold**: the air round it chills (`WorldEdit::Heat`, below zero, a
//!   few times a second): water near it freezes over, and stays frozen a
//!   while after it's gone.
//! - **Flames gutter**: torches, lanterns, candles, the player's own glow
//!   shrink toward it, guttering, almost going out, as if a draught off
//!   the grave caught them (`Haunts::flame`).
//! - **Lamps fail**: a flashlight's beam, a mining helmet's lamp stutter,
//!   brown out, black out for a moment and come back (`Haunts::electric`).
//!
//! What a ghost does can put them out altogether, a moment (`Haunting::out`:
//! the bride's scream), and what it sends about haunts as it does
//! (`Haunting::also`: her guests).
//!
//! Both fade with distance (`HauntDef::reach`): the dark closes in before
//! you see what's coming. The light pass reads `Haunts` (`light::compute_light`).

use bevy::prelude::*;
use serde::Deserialize;

use super::Kinematics;
use super::body::animation::Animator;
use crate::world::SimWorld;

/// A ghost's haunting (`CreatureDef::haunt`).
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default)]
pub struct HauntDef {
    /// How far its lights' failing reaches (cells).
    pub reach: f32,
    /// How far its cold reaches (cells), and how cold (heat a chill, below
    /// zero: `WorldEdit::Heat`).
    pub chill: (i32, i16),
}

impl Default for HauntDef {
    fn default() -> Self {
        HauntDef { reach: 260.0, chill: (48, -30) }
    }
}

/// How this creature haunts, if it does (every spirit does).
pub fn haunting(def: &super::def::CreatureDef) -> Option<HauntDef> {
    def.haunt.or_else(|| (def.kind.as_deref() == Some("spirit")).then(HauntDef::default))
}

/// More that a ghost does, just now, than be there: how far out every light
/// round it is (0..1); what else of its haunts (where, how far).
#[derive(Component, Default, Clone, Debug)]
pub struct Haunting {
    pub out: f32,
    pub also: Vec<(Vec2, f32)>,
    /// It haunts nothing any more.
    pub still: bool,
    /// No ghost, but it puts out what lights there are this far off (an
    /// elder watcher): only as far as `out` says.
    pub dims: f32,
}

/// Where the ghosts are this frame, and how far each haunts.
#[derive(Resource, Default, Clone)]
pub struct Haunts {
    pub at: Vec<(Vec2, f32)>,
    /// Where lights are being put out: how far round, how far out (0..1).
    pub out: Vec<(Vec2, f32, f32)>,
}

/// How far round someone terrified the lights gutter.
const FRIGHT: f32 = 70.0;
/// How often a ghost chills the air round it (s).
const CHILL_EVERY: f32 = 0.25;

impl Haunts {
    /// How haunted a point is: 1 at a ghost, nothing past its reach (eased:
    /// it comes on gently, then hard).
    pub fn at(&self, p: Vec2) -> f32 {
        self.at.iter().map(|&(g, r)| (1.0 - g.distance(p) / r).clamp(0.0, 1.0)).fold(0.0, f32::max).powf(1.6)
    }

    /// How far out a light at a point is being put (0..1).
    fn put_out(&self, p: Vec2) -> f32 {
        self.out.iter().map(|&(g, r, k)| (1.4 * (1.0 - g.distance(p) / r)).clamp(0.0, 1.0) * k).fold(0.0, f32::max)
    }

    /// A flame's light near a ghost (times its own): shrunk, and guttering
    /// (dipping hard, near out, a moment, a few times a second near it,
    /// then swelling back); 1 where nothing haunts.
    pub fn flame(&self, p: Vec2, t: f32, salt: u64) -> f32 {
        let h = self.at(p);
        if h <= 0.0 {
            return 1.0;
        }
        let s = salt as f32 * 0.73;
        // (A slow sway and quick gutters, out of step light to light.)
        let sway = 0.5 + 0.5 * (t * 1.7 + s).sin() * (t * 0.61 + s * 1.9).sin();
        let gutter = (0.5 + 0.5 * (t * 6.3 + s * 3.1).sin() + 0.35 * (t * 13.7 + s).sin()).clamp(0.0, 1.0);
        let dip = (gutter * gutter * gutter) * h;
        ((1.0 - h * (0.45 + 0.25 * sway) - dip * 0.35) * (1.0 - self.put_out(p))).clamp(0.05, 1.0)
    }

    /// An electric lamp near a ghost (times its own): mostly on, then
    /// faults: a stutter, a brownout, a blackout a moment, coming back with
    /// a flicker; more and longer near it; 1 where nothing haunts.
    pub fn electric(&self, p: Vec2, t: f32, salt: u64) -> f32 {
        let h = self.at(p);
        if h <= 0.0 {
            return 1.0;
        }
        // (Put out: it strains, and goes.)
        let left = 1.0 - self.put_out(p);
        if left < 0.98 {
            let spit = (platypus_sim::rng::hash(&[salt, 9, (t * 22.0) as u64]) % 100) as f32 / 100.0;
            return if spit < left { left } else { 0.03 };
        }
        let roll = |a: u64, b: u64| (platypus_sim::rng::hash(&[salt, a, b]) % 10_000) as f32 / 10_000.0;
        // A fault now and then (a stretch of a second or so), likelier near
        // it; in a fault, the lamp stutters step by step (~16 a second).
        let stretch = (t / 0.9) as u64;
        let faulting = roll(1, stretch) < 0.15 + 0.75 * h;
        if !faulting {
            // (A faint unsteadiness even between faults.)
            return 1.0 - 0.08 * h * roll(2, (t * 30.0) as u64);
        }
        let step = (t * 16.0) as u64;
        let r = roll(3, step);
        if r < 0.35 + 0.4 * h {
            // Out: a blackout, or nearly.
            0.03 * roll(4, step)
        } else if r < 0.75 {
            // Browned out.
            0.25 + 0.3 * roll(5, step)
        } else {
            1.0
        }
    }
}

/// Casts organic creeping frost probes from `origin` toward nearby exposed
/// solid surfaces (floors, walls, pillars, ceiling arches) and water surfaces,
/// gradually glazing ONLY exposed surfaces with crystalline hoarfrost instead
/// of stamping blobby circles deep inside solid stone!
pub fn creep_surface_frost(
    sim: &mut SimWorld,
    sparks: &mut crate::vfx::Sparks,
    sounds: &mut MessageWriter<crate::sound::PlaySound>,
    origin: Vec2,
    vel: Vec2,
    reach: f32,
    amount: i16,
    seed: u64,
    tick: u64,
) {
    use platypus_sim::{CellPos, Kind};
    let mats = sim.materials().clone();
    let water_id = mats.id("water");
    let frost_mist = crate::magic::runes::Emitter {
        count: 2.0,
        life: (0.45, 1.05),
        colors: vec![(198, 232, 255), (146, 194, 236), (92, 134, 178)],
        speed: 10.0,
        spread: 1.4,
        gravity: -16.0,
        drag: 2.6,
        size: 1.35,
        jitter: 3.0,
        glow: false,
    };
    let max_steps = (reach * 1.15).clamp(16.0, 84.0) as i32;
    let mut creaked = false;
    // 10 probes: 6 biased downward/diagonally toward floors & walls beneath the
    // ghost's path, plus 4 radial probes toward pillars & arches.
    for k_i in 0..10u64 {
        let h = platypus_sim::rng::hash(&[seed, tick, k_i, 0xF057]);
        let ang = if k_i < 6 {
            // Downward fan (-165° to -15°), slightly trailing behind motion.
            let u = (h % 1000) as f32 / 1000.0;
            -std::f32::consts::PI * (0.08 + 0.84 * u)
        } else {
            (h % 3600) as f32 * (std::f32::consts::TAU / 3600.0)
        };
        let dir = Vec2::from_angle(ang);
        let start = origin - vel.normalize_or_zero() * (4.0 + ((h >> 12) % 8) as f32);
        let mut hit_surface: Option<(CellPos, bool)> = None;
        let mut saw_air = false;
        for step in (2..=max_steps).step_by(2) {
            let p = CellPos::from_world(start.x + dir.x * step as f32, start.y + dir.y * step as f32);
            let Some(c) = sim.world.get(p) else { break };
            let kind = mats.phys(c.material).kind;
            if c.is_air() || matches!(kind, Kind::Gas | Kind::Plant) {
                saw_air = true;
                continue;
            }
            if !saw_air {
                // Ghost is currently inside rock — wait until probe exits into open space.
                continue;
            }
            if water_id == Some(c.material) {
                hit_surface = Some((p, true));
                break;
            }
            if matches!(kind, Kind::Static | Kind::Powder) {
                hit_surface = Some((p, false));
                break;
            }
        }
        let Some((p, is_water)) = hit_surface else { continue };
        if is_water {
            // Glaze water surface into ice directly underneath the ghost.
            sim.queue(platypus_sim::WorldEdit::Heat { center: p, radius: 3, amount: (amount as f32 * 1.4).min(-35.0) as i16 });
        } else {
            // Cool ONLY the thin exposed surface skin (`radius: 2`) + creep 2–3 cells
            // laterally along the exposed face so hoarfrost visibly spiderwebs across stone!
            let chill = (amount as f32 * 0.90) as i16;
            sim.queue(platypus_sim::WorldEdit::Heat { center: p, radius: 2, amount: chill });
            let tangent = if dir.y.abs() >= dir.x.abs() {
                if (h >> 20) & 1 == 0 { (2, 0) } else { (-2, 0) }
            } else if (h >> 20) & 1 == 0 {
                (0, 2)
            } else {
                (0, -2)
            };
            let creep = p.offset(tangent.0, tangent.1);
            if sim.world.get(creep).is_some_and(|c| !c.is_air() && matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder)) {
                sim.queue(platypus_sim::WorldEdit::Heat { center: creep, radius: 2, amount: (chill as f32 * 0.75) as i16 });
            }
        }
        if (h >> 24) % 3 == 0 {
            sparks.emit(&frost_mist, 1, Vec2::new(p.x as f32 + 0.5, p.y as f32 + 1.5), Vec2::Y, Vec2::ZERO);
        }
        if !creaked && (h >> 28) % 9 == 0 {
            creaked = true;
            sounds.write(crate::sound::PlaySound::at("glance", Vec2::new(p.x as f32, p.y as f32)).pitch(0.56).volume(0.18));
        }
    }
}

/// Where the ghosts are, for the light; and their eerie surface-creeping
/// grave-frost (hoarfrost crawling across exposed stone/water + cold breath
/// near the player!).
#[allow(clippy::too_many_arguments)]
pub fn haunt(
    time: Res<Time>,
    mut haunts: ResMut<Haunts>,
    mut sim: ResMut<SimWorld>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    mut last: Local<f32>,
    mut breath_t: Local<f32>,
    deaths: Res<super::ghosts::dying::Deaths>,
    player: Query<(&Kinematics, Option<&super::ghosts::Terrified>), With<super::player::LocalPlayer>>,
    ghosts: Query<(Entity, &Animator, &Kinematics, Option<&Haunting>), Without<super::Dormant>>,
) {
    haunts.at.clear();
    haunts.out.clear();
    let now = time.elapsed_secs();
    let chill = now - *last >= CHILL_EVERY;
    if chill {
        *last = now;
    }
    let mist = crate::magic::runes::Emitter {
        count: 2.0,
        life: (0.45, 1.05),
        colors: vec![(175, 215, 245), (118, 158, 204), (68, 92, 132)],
        speed: 12.0,
        spread: std::f32::consts::PI,
        gravity: -10.0,
        drag: 2.2,
        size: 1.4,
        jitter: 12.0,
        glow: false,
    };
    let tick = (now * 4.0) as u64;
    let mut cold = false;
    for (e, anim, k, more) in &ghosts {
        let Some(h) = haunting(&anim.def).filter(|_| more.is_none_or(|m| !m.still)) else {
            if let Some(m) = more.filter(|m| m.dims > 0.0 && m.out > 0.01) {
                haunts.at.push((k.body.pos, m.dims));
                haunts.out.push((k.body.pos, m.dims, m.out));
            }
            continue;
        };
        cold = true;
        haunts.at.push((k.body.pos, h.reach));
        if let Some(m) = more {
            haunts.at.extend(&m.also);
            if m.out > 0.01 {
                haunts.out.push((k.body.pos, h.reach, m.out));
            }
        }
        if chill && h.chill.0 > 0 {
            creep_surface_frost(&mut sim, &mut sparks, &mut sounds, k.body.pos, k.body.vel, h.chill.0 as f32, h.chill.1, e.to_bits(), tick);
            sparks.emit(&mist, 2, k.body.pos, Vec2::Y, k.body.vel * 0.25);
        }
    }
    // One dying takes the lights with it, and they come back.
    for (at, reach, out) in deaths.put_out().filter(|d| d.1 > 1.0) {
        haunts.at.push((at, reach));
        haunts.out.push((at, reach, out));
    }
    // (Frightened stiff: your own torch shakes, and all but goes.)
    if let Some((k, t)) = player.iter().find_map(|(k, t)| Some((k, t.filter(|t| t.held())?))) {
        haunts.at.push((k.body.pos, FRIGHT));
        haunts.out.push((k.body.pos, FRIGHT, t.gutter()));
    }
    // Visible cold breath puff from the player when standing inside a ghost's chill!
    if cold
        && let Ok((pk, _)) = player.single()
        && haunts.at(pk.body.pos) > 0.22
        && now - *breath_t >= 1.25
    {
        *breath_t = now;
        let breath = crate::magic::runes::Emitter {
            count: 3.0,
            life: (0.35, 0.75),
            colors: vec![(215, 234, 248), (175, 206, 230)],
            speed: 11.0,
            spread: 0.45,
            gravity: -14.0,
            drag: 3.2,
            size: 1.3,
            jitter: 1.2,
            glow: false,
        };
        let mouth = pk.body.pos + Vec2::new(pk.loco.facing * (pk.body.half.x * 0.65), pk.body.half.y * 0.55);
        sparks.emit(&breath, 3, mouth, Vec2::new(pk.loco.facing, 0.25).normalize(), pk.body.vel * 0.25);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lights_fail_near_a_ghost_and_not_far_off() {
        let h = Haunts { at: vec![(Vec2::ZERO, 200.0)], ..default() };
        let far = Vec2::new(500.0, 0.0);
        assert_eq!(h.flame(far, 1.0, 1), 1.0);
        assert_eq!(h.electric(far, 1.0, 1), 1.0);
        // Near: flames shrink on average; lamps black out some of the time.
        let near = Vec2::new(20.0, 0.0);
        let flame: f32 = (0..500).map(|i| h.flame(near, i as f32 * 0.013, 3)).sum::<f32>() / 500.0;
        assert!(flame < 0.6, "a flame near a ghost averages {flame}");
        let out = (0..2000).filter(|&i| h.electric(near, i as f32 * 0.011, 3) < 0.1).count();
        assert!((200..1600).contains(&out), "a lamp near a ghost out {out} of 2000 moments");
        // Put out, they're out; a room away, they're not.
        let h = Haunts { at: vec![(Vec2::ZERO, 200.0)], out: vec![(Vec2::ZERO, 200.0, 1.0)] };
        assert!((0..500).all(|i| h.electric(near, i as f32 * 0.013, 3) < 0.1 && h.flame(near, i as f32 * 0.013, 3) < 0.1));
        assert_eq!(h.electric(far, 1.0, 1), 1.0);
    }
}
