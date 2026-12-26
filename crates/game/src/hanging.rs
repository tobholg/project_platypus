//! Interactive ceiling-anchored Verlet chains, hanging iron cages, swaying
//! wheel chandeliers & iron lanterns, plus opt-in `W`-to-climb heavy anchor
//! chains for vertical dungeon shafts (Oubliette Pit & Bell Spire).
//!
//! - **Brush-past physics**: players and enemies walking or dashing through
//!   hanging chains part them smoothly and send them swaying + clanking
//!   (emitting wall-muffled `SoundAlert`s that nearby guards can hear!).
//! - **Dynamic swaying light**: wheel chandeliers and lanterns carry a live
//!   `LightSource` on their bottom link, swinging shadows across gothic halls.
//! - **Cuttable chains**: slicing a cage, chandelier, or lantern chain with a
//!   sword, flying arrow, or nearby explosion snaps it free — crashing down
//!   onto enemies below for heavy blunt (and fire!) damage.
//! - **Opt-in heavy chain climbing**: holding `W` (Up) while overlapping a
//!   heavy `ClimbChain` latches on so you can climb up/down (`W`/`S`), pump
//!   pendulum swing momentum (`A`/`D`), and leap across chasms (`Space`).

use std::collections::HashSet;

use bevy::prelude::*;
use platypus_sim::CellPos;
use platypus_worldgen::HangingKind;

use crate::camera::MainCamera;
use crate::canvas::{Canvas, CanvasSprites, Pixels};
use crate::combat::{Felt, LiveBlades};
use crate::creatures::body::elements::Burning;
use crate::creatures::brain::senses::SoundAlert;
use crate::creatures::player::LocalPlayer;
use crate::creatures::{Controls, Creature, Dormant, Harm, Health, Kinematics, Team};
use crate::fx::{Explosion, Trauma};
use crate::light::LightSource;
use crate::sound::PlaySound;
use crate::vfx::Sparks;
use crate::world::{ChunkLoader, SimWorld, TICK_HZ, TickSet};

const DT: f32 = (1.0 / TICK_HZ) as f32;
/// Drawn cleanly behind creatures (10.0), above world/background, and shaded
/// per-pixel by `Z_LIGHT = 15.0`.
const Z_CHAINS: f32 = 6.2;

pub struct HangingPlugin;

impl Plugin for HangingPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(HangingCanvas(Canvas::new("HangingChains", Z_CHAINS)))
            .add_systems(FixedUpdate, (step_chains, climb_chains, step_falling).chain().after(TickSet::Bodies))
            .add_systems(PostUpdate, draw_chains.after(crate::creatures::interpolate).before(bevy::transform::TransformSystems::Propagate));
    }
}

#[derive(Resource)]
struct HangingCanvas(Canvas);

/// A ceiling-anchored Verlet chain with an optional bottom payload.
#[derive(Component, Clone, Debug)]
pub struct HangingChain {
    pub kind: HangingKind,
    pub anchor: Vec2,
    pub seg_len: f32,
    pub nodes: Vec<Vec2>,
    pub prev: Vec<Vec2>,
    clink_cd: f32,
    /// Optional swaying `LightSource` entity attached to the bottom link.
    pub light: Option<Entity>,
}

/// Attached to the `LocalPlayer` while climbing a `HangingKind::ClimbChain`.
#[derive(Component, Clone, Copy, Debug)]
pub struct ClimbingChain {
    pub chain: Entity,
    /// Distance down from the top anchor (cells).
    pub dist: f32,
    /// What they had left last tick (`Health::left`): hurt, they fall off.
    health: f32,
}

/// Knocked off a chain, this long till you can take hold again (seconds):
/// W is still held, and you'd be back on it before you'd fallen.
const KNOCKED_OFF: f32 = 0.7;

/// Cooldown after jumping off a climbable chain so `W` doesn't immediately re-grab.
#[derive(Component, Default, Clone, Copy, Debug)]
struct ChainGrabCooldown(f32);

/// A cut hanging cage, wheel chandelier, or lantern plunging downward!
#[derive(Component, Clone, Debug)]
pub struct FallingPayload {
    pub kind: HangingKind,
    pub pos: Vec2,
    pub vel: Vec2,
    pub angle: f32,
    pub omega: f32,
    pub light: Option<Entity>,
    hit: HashSet<Entity>,
}

impl HangingChain {
    pub fn new(kind: HangingKind, anchor: Vec2, length: f32) -> Self {
        let seg_len = match kind {
            HangingKind::ClimbChain => 8.0,
            HangingKind::Cage | HangingKind::Chandelier => 6.0,
            HangingKind::Chain | HangingKind::Lantern => 5.5,
        };
        let count = ((length / seg_len).round() as usize).clamp(3, 48) + 1;
        let mut nodes = Vec::with_capacity(count);
        for i in 0..count {
            nodes.push(anchor - Vec2::Y * (i as f32 * seg_len));
        }
        HangingChain { kind, anchor, seg_len, prev: nodes.clone(), nodes, clink_cd: 0.0, light: None }
    }

    pub fn total_len(&self) -> f32 {
        (self.nodes.len().saturating_sub(1) as f32) * self.seg_len
    }

    pub fn bottom(&self) -> Vec2 {
        *self.nodes.last().unwrap_or(&self.anchor)
    }

    pub fn bottom_vel(&self) -> Vec2 {
        let n = self.nodes.len();
        if n == 0 {
            return Vec2::ZERO;
        }
        (self.nodes[n - 1] - self.prev[n - 1]) / DT
    }

    /// Interpolated world point & velocity at `dist` cells along the chain from anchor.
    pub fn sample(&self, dist: f32) -> (Vec2, Vec2) {
        let max_i = self.nodes.len().saturating_sub(1);
        if max_i == 0 {
            return (self.anchor, Vec2::ZERO);
        }
        let f = (dist / self.seg_len).clamp(0.0, max_i as f32);
        let i0 = (f.floor() as usize).min(max_i);
        let i1 = (i0 + 1).min(max_i);
        let t = f - i0 as f32;
        let pos = self.nodes[i0].lerp(self.nodes[i1], t);
        let v0 = (self.nodes[i0] - self.prev[i0]) / DT;
        let v1 = (self.nodes[i1] - self.prev[i1]) / DT;
        (pos, v0.lerp(v1, t))
    }

    /// Pure Verlet integration step (used by both live simulation and unit tests).
    pub fn integrate(&mut self, gravity: f32, is_solid: impl Fn(Vec2) -> bool) {
        let n = self.nodes.len();
        if n < 2 {
            return;
        }
        let damp = match self.kind {
            HangingKind::Cage | HangingKind::Chandelier => 0.991,
            HangingKind::ClimbChain => 0.988,
            HangingKind::Chain | HangingKind::Lantern => 0.984,
        };
        let g = gravity * DT * DT;
        self.nodes[0] = self.anchor;
        self.prev[0] = self.anchor;
        for i in 1..n {
            let v = ((self.nodes[i] - self.prev[i]) * damp).clamp_length_max(18.0);
            self.prev[i] = self.nodes[i];
            let weight = if i == n - 1 && matches!(self.kind, HangingKind::Cage | HangingKind::Chandelier) { 1.35 } else { 1.0 };
            self.nodes[i] += v + Vec2::new(0.0, -g * weight);
        }
        // Distance constraints (4 passes keeps heavy cages & tall climb chains taut).
        for _ in 0..4 {
            self.nodes[0] = self.anchor;
            for i in 0..n - 1 {
                let d = self.nodes[i + 1] - self.nodes[i];
                let len = d.length().max(1e-4);
                let diff = (len - self.seg_len) / len;
                if i == 0 {
                    self.nodes[i + 1] -= d * diff;
                } else {
                    let w1 = if i + 1 == n - 1 && matches!(self.kind, HangingKind::Cage | HangingKind::Chandelier) { 0.30 } else { 0.5 };
                    let w0 = 1.0 - w1;
                    self.nodes[i] += d * (diff * w0);
                    self.nodes[i + 1] -= d * (diff * w1);
                }
            }
            // Gently keep links out of solid rock/walls (skip top anchor link embedded in ceiling).
            for i in 2..n {
                let p = self.nodes[i];
                if is_solid(p) {
                    for off in [Vec2::X * 2.0, Vec2::NEG_X * 2.0, Vec2::Y * 2.0, Vec2::NEG_Y * 2.0] {
                        if !is_solid(p + off) {
                            self.nodes[i] = p + off;
                            break;
                        }
                    }
                }
            }
        }
    }

    /// Push a link by velocity impulse `dv` (cells/s).
    pub fn impulse_node(&mut self, i: usize, dv: Vec2) {
        if i > 0 && i < self.nodes.len() {
            self.prev[i] -= dv * DT;
        }
    }

    /// Cut this chain at link `idx`: shortens this chain into a swinging bare
    /// stub and returns the detached payload's `(kind, pos, vel)` if cuttable.
    pub fn cut_at(&mut self, idx: usize) -> Option<(HangingKind, Vec2, Vec2)> {
        if !matches!(self.kind, HangingKind::Cage | HangingKind::Chandelier | HangingKind::Lantern) {
            return None;
        }
        let kind = self.kind;
        let pos = self.bottom();
        let vel = self.bottom_vel();
        let keep = idx.clamp(2, self.nodes.len().saturating_sub(1).max(2));
        self.nodes.truncate(keep);
        self.prev.truncate(keep);
        self.kind = HangingKind::Chain;
        Some((kind, pos, vel))
    }
}

/// Spawn a ceiling-anchored interactive hanging chain / cage / chandelier / lantern.
pub fn spawn_hanging(commands: &mut Commands, kind: HangingKind, anchor: Vec2, length: f32) -> Entity {
    let mut chain = HangingChain::new(kind, anchor, length);
    let light = match kind {
        HangingKind::Chandelier => {
            let bot = chain.bottom();
            Some(
                commands
                    .spawn((
                        Name::new("ChandelierLight"),
                        LightSource { color: [1.52, 0.96, 0.51], flicker: 0.24 },
                        crate::light::Haze(0.105),
                        Transform::from_translation((bot - Vec2::Y * 4.0).extend(Z_CHAINS)),
                    ))
                    .id(),
            )
        }
        HangingKind::Lantern => {
            let bot = chain.bottom();
            Some(
                commands
                    .spawn((
                        Name::new("LanternLight"),
                        LightSource { color: [1.35, 0.86, 0.46], flicker: 0.18 },
                        crate::light::Haze(0.065),
                        Transform::from_translation((bot - Vec2::Y * 4.0).extend(Z_CHAINS)),
                    ))
                    .id(),
            )
        }
        _ => None,
    };
    chain.light = light;
    commands.spawn((Name::new(format!("Hanging({kind:?})")), chain)).id()
}

/// Step all hanging Verlet chains: brush-past momentum from creatures, weapon/arrow
/// slicing & cutting, explosion blasts, velocity-scaled clinking audio + stealth alerts.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn step_chains(
    mut commands: Commands,
    sim: Res<SimWorld>,
    blades: Res<LiveBlades>,
    mut blasts: MessageReader<Explosion>,
    mut chains: Query<(Entity, &mut HangingChain)>,
    creatures: Query<(&Kinematics, Has<LocalPlayer>), (With<Creature>, Without<Dormant>)>,
    arrows: Query<(&Transform, &crate::archery::Arrow)>,
    mut lights: Query<&mut Transform, (With<LightSource>, Without<crate::archery::Arrow>)>,
    mut sounds: MessageWriter<PlaySound>,
    mut alerts: MessageWriter<SoundAlert>,
    mut sparks: ResMut<Sparks>,
) {
    let blasts: Vec<Explosion> = blasts.read().copied().collect();
    let bodies: Vec<(Vec2, Vec2, Vec2, bool)> = creatures.iter().map(|(k, p)| (k.body.pos, k.body.half, k.body.vel, p)).collect();
    let flying_arrows: Vec<(Vec2, Vec2)> = arrows.iter().filter(|(_, a)| a.flying()).map(|(tf, a)| (tf.translation.truncate(), a.vel)).collect();

    let solid = |p: Vec2| sim.world.is_solid(CellPos::from_world(p.x, p.y));

    for (_e, mut chain) in &mut chains {
        // Skip chains far from loaded world chunks.
        if !sim.world.is_loaded(CellPos::from_world(chain.anchor.x, chain.anchor.y).chunk()) {
            continue;
        }
        chain.clink_cd = (chain.clink_cd - DT).max(0.0);

        // 1. Brush-past momentum from walking/dashing players & creatures.
        let mut max_bump = 0.0f32;
        let mut bump_at = chain.bottom();
        let mut bumped_by_player = false;
        let push_scale = match chain.kind {
            HangingKind::Cage => 0.42,
            HangingKind::Chandelier => 0.52,
            HangingKind::ClimbChain => 0.60,
            HangingKind::Chain | HangingKind::Lantern => 0.92,
        };
        let n = chain.nodes.len();
        for &(bpos, bhalf, bvel, is_player) in &bodies {
            let spd = bvel.length();
            if spd < 12.0 {
                continue;
            }
            // Quick vertical/horizontal reject.
            if (bpos.x - chain.anchor.x).abs() > chain.total_len() + bhalf.x + 28.0 {
                continue;
            }
            if bpos.y - bhalf.y > chain.anchor.y + 8.0 || bpos.y + bhalf.y < chain.anchor.y - chain.total_len() - 28.0 {
                continue;
            }
            for i in 1..n {
                let np = chain.nodes[i];
                let extra = if i == n - 1 && matches!(chain.kind, HangingKind::Cage | HangingKind::Chandelier) { 10.0 } else { 3.5 };
                let d = (np - bpos).abs();
                if d.x <= bhalf.x + extra && d.y <= bhalf.y + extra {
                    let nvel = (chain.nodes[i] - chain.prev[i]) / DT;
                    let rel = bvel - nvel;
                    let kick = Vec2::new(rel.x * 0.34 * push_scale, rel.y * 0.10 * push_scale).clamp_length_max(195.0);
                    if kick.length() > 4.0 {
                        chain.impulse_node(i, kick);
                        if kick.length() > max_bump {
                            max_bump = kick.length();
                            bump_at = np;
                            bumped_by_player = is_player;
                        }
                    }
                }
            }
        }

        // 2. Explosions violently whip chains and can snap cuttable payloads!
        let mut cut_index: Option<usize> = None;
        for b in &blasts {
            let reach = b.radius * 2.4 + 36.0;
            if chain.anchor.distance(b.at) > reach + chain.total_len() {
                continue;
            }
            for i in 1..n {
                let d = chain.nodes[i].distance(b.at);
                if d < reach && crate::creatures::moves::unwalled(&sim, b.at, chain.nodes[i]) {
                    let away = (chain.nodes[i] - b.at).normalize_or(Vec2::Y);
                    let falloff = 1.0 - d / reach;
                    chain.impulse_node(i, away * (b.power * 3.8 * falloff).min(260.0));
                    max_bump = max_bump.max(140.0 * falloff);
                    bump_at = chain.nodes[i];
                    if d < b.radius * 1.25 + 10.0 && cut_index.is_none() {
                        cut_index = Some(i);
                    }
                }
            }
        }

        // 3. Weapon swings (`LiveBlades`) & flying arrows whip or cut chains!
        for blade in &blades.0 {
            for i in 1..n {
                let np = chain.nodes[i];
                if blade.cells.iter().any(|&c| c.distance_squared(np) < 30.0) {
                    if matches!(chain.kind, HangingKind::Cage | HangingKind::Chandelier | HangingKind::Lantern) {
                        cut_index = Some(i);
                        break;
                    } else {
                        chain.impulse_node(i, blade.dir * 165.0);
                        max_bump = max_bump.max(120.0);
                        bump_at = np;
                    }
                }
            }
            if cut_index.is_some() {
                break;
            }
        }
        if cut_index.is_none() {
            for &(apos, avel) in &flying_arrows {
                for i in 1..n {
                    if chain.nodes[i].distance_squared(apos) < 36.0 {
                        if matches!(chain.kind, HangingKind::Cage | HangingKind::Chandelier | HangingKind::Lantern) {
                            cut_index = Some(i);
                            break;
                        } else {
                            chain.impulse_node(i, avel.normalize_or(Vec2::X) * 110.0);
                            max_bump = max_bump.max(90.0);
                            bump_at = chain.nodes[i];
                        }
                    }
                }
                if cut_index.is_some() {
                    break;
                }
            }
        }

        // Handle chain snap -> spawn falling cage / chandelier / lantern!
        if let Some(ci) = cut_index {
            let cut_pos = chain.nodes[ci.min(n - 1)];
            if let Some((payload_kind, pos, vel)) = chain.cut_at(ci) {
                let light = chain.light.take();
                sounds.write(PlaySound::at("chain_snap", cut_pos));
                alerts.write(SoundAlert { at: cut_pos, reach: 170.0, sure: 0.45 });
                sparks.emit(&IRON_SPARKS, 14, cut_pos, Vec2::Y, Vec2::ZERO);
                commands.spawn((
                    Name::new(format!("Falling({payload_kind:?})")),
                    FallingPayload {
                        kind: payload_kind,
                        pos,
                        vel: vel + Vec2::new(0.0, -35.0),
                        angle: 0.0,
                        omega: if vel.x >= 0.0 { 2.4 } else { -2.4 },
                        light,
                        hit: HashSet::new(),
                    },
                ));
            }
        }

        // Emit velocity-scaled iron clink audio + stealth sound alert!
        if max_bump > 16.0 && chain.clink_cd <= 0.0 {
            let intensity = ((max_bump - 14.0) / 110.0).clamp(0.18, 1.0);
            let pitch = match chain.kind {
                HangingKind::Cage | HangingKind::ClimbChain => 0.72,
                HangingKind::Chandelier => 0.86,
                HangingKind::Chain | HangingKind::Lantern => 1.08,
            };
            sounds.write(PlaySound::at("chain_clink", bump_at).pitch(pitch).volume(0.35 + 0.65 * intensity));
            chain.clink_cd = 0.22;
            // Loud chain clatter alerts nearby dungeon guards (stealth tie-in!).
            if bumped_by_player && intensity > 0.35 {
                alerts.write(SoundAlert { at: bump_at, reach: 85.0 + intensity * 105.0, sure: 0.28 * intensity });
            }
        }

        // 4. Integrate Verlet chain physics.
        let grav = 960.0 * sim.world.gravity(chain.anchor.y);
        chain.integrate(grav, solid);

        // 5. Sync swaying LightSource to the bottom link (real moving shadows!).
        if let Some(le) = chain.light
            && let Ok(mut tf) = lights.get_mut(le)
        {
            let bot = chain.bottom();
            tf.translation.x = bot.x;
            tf.translation.y = bot.y - 4.0;
        }
    }
}

/// Opt-in `W`-to-climb heavy anchor chains (`HangingKind::ClimbChain`).
/// - Walking or jumping past without holding `W` never snags you.
/// - Hold `W` while overlapping a `ClimbChain` to latch on, climb up/down
///   with `W`/`S`, pump pendulum swing with `A`/`D`, and leap off with `Space`!
#[allow(clippy::type_complexity)]
fn climb_chains(
    mut commands: Commands,
    sim: Res<SimWorld>,
    mut player: Query<(Entity, &mut Kinematics, &crate::creatures::MoveStats, &Controls, Option<&mut ClimbingChain>, Option<&mut ChainGrabCooldown>, &Health), With<LocalPlayer>>,
    mut chains: Query<(Entity, &mut HangingChain)>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let Ok((pe, mut k, stats, ctrl, climbing, cooldown, health)) = player.single_mut() else { return };
    let mut cd = match cooldown {
        Some(mut c) => {
            c.0 = (c.0 - DT).max(0.0);
            c.0
        }
        None => {
            commands.entity(pe).insert(ChainGrabCooldown(0.0));
            0.0
        }
    };

    if let Some(mut climb) = climbing {
        let Ok((_, mut chain)) = chains.get_mut(climb.chain) else {
            commands.entity(pe).remove::<ClimbingChain>();
            return;
        };
        if chain.kind != HangingKind::ClimbChain {
            commands.entity(pe).remove::<ClimbingChain>();
            return;
        }
        // Hurt: off it, thrown as the blow threw you.
        if health.left() < climb.health - 0.5 {
            sounds.write(PlaySound::at("chain_clink", k.body.pos).pitch(0.6).volume(0.8));
            commands.entity(pe).remove::<ClimbingChain>();
            commands.entity(pe).insert(ChainGrabCooldown(KNOCKED_OFF));
            return;
        }
        climb.health = health.left();
        // Jump or dash cleanly detaches with swing momentum boost!
        if ctrl.0.jump || ctrl.0.dash {
            let (_, swing_vel) = chain.sample(climb.dist);
            if ctrl.0.jump {
                k.body.vel = Vec2::new((swing_vel.x * 1.4 + ctrl.0.move_x * 115.0).clamp(-260.0, 260.0), 295.0);
                sounds.write(PlaySound::at("jump", k.body.pos));
                sounds.write(PlaySound::at("chain_clink", k.body.pos).pitch(0.76).volume(0.55));
            }
            commands.entity(pe).remove::<ClimbingChain>();
            commands.entity(pe).insert(ChainGrabCooldown(0.28));
            return;
        }
        // Climb up/down along the chain with W / S.
        climb.dist -= ctrl.0.move_y * 118.0 * DT;
        // Pop cleanly off the top onto upper platforms or slide off the bottom!
        if climb.dist < 6.0 && ctrl.0.move_y > 0.2 {
            k.body.vel = Vec2::new(ctrl.0.move_x * 95.0, 200.0);
            commands.entity(pe).remove::<ClimbingChain>();
            commands.entity(pe).insert(ChainGrabCooldown(0.25));
            return;
        }
        if climb.dist > chain.total_len() + 6.0 {
            commands.entity(pe).remove::<ClimbingChain>();
            commands.entity(pe).insert(ChainGrabCooldown(0.22));
            return;
        }
        // Pump gentle pendulum swing with A / D!
        let idx = ((climb.dist / chain.seg_len).round() as usize).clamp(1, chain.nodes.len() - 1);
        if ctrl.0.move_x.abs() > 0.15 {
            chain.impulse_node(idx, Vec2::new(ctrl.0.move_x * 14.0, 0.0));
        }
        let (target, svel) = chain.sample(climb.dist);
        // Only move player into non-solid space so wall-clipping is impossible.
        if !sim.world.is_solid(CellPos::from_world(target.x, target.y)) {
            k.prev_pos = k.body.pos;
            k.body.pos = target;
            k.body.vel = svel * 0.4;
        }
        k.loco.refresh_air(&stats.0);
        return;
    }

    // Not climbing: opt-in latch when holding W (Up) and overlapping a ClimbChain!
    if cd > 0.0 || ctrl.0.move_y <= 0.35 || ctrl.0.crouch {
        return;
    }
    let mut best: Option<(Entity, f32, f32)> = None;
    for (ce, chain) in &chains {
        if chain.kind != HangingKind::ClimbChain {
            continue;
        }
        if (k.body.pos.x - chain.anchor.x).abs() > chain.total_len() + 24.0 {
            continue;
        }
        for (i, &np) in chain.nodes.iter().enumerate().skip(1) {
            let d = np.distance(k.body.pos);
            if d < k.body.half.x + 11.0 && best.is_none_or(|(_, _, bd)| d < bd) {
                best = Some((ce, i as f32 * chain.seg_len, d));
            }
        }
    }
    if let Some((ce, dist, _)) = best {
        if let Ok((_, mut chain)) = chains.get_mut(ce) {
            let idx = ((dist / chain.seg_len).round() as usize).clamp(1, chain.nodes.len() - 1);
            chain.impulse_node(idx, Vec2::new(k.body.vel.x * 0.45, 0.0));
        }
        sounds.write(PlaySound::at("chain_clink", k.body.pos).pitch(0.74).volume(0.60));
        commands.entity(pe).insert(ClimbingChain { chain: ce, dist, health: health.left() });
        let _ = &mut cd;
    }
}

/// Step falling cut cages, wheel chandeliers & lanterns: crush enemies on the
/// way down and smash violently on solid ground!
#[allow(clippy::too_many_arguments)]
fn step_falling(
    mut commands: Commands,
    mut sim: ResMut<SimWorld>,
    mut payloads: Query<(Entity, &mut FallingPayload)>,
    mut creatures: Query<(Entity, &mut Kinematics, &mut Health, &Team, Option<&mut Burning>), (With<Creature>, Without<crate::combat::Untouched>)>,
    mut lights: Query<&mut Transform, With<LightSource>>,
    mut felt: MessageWriter<Felt>,
    mut sounds: MessageWriter<PlaySound>,
    mut alerts: MessageWriter<SoundAlert>,
    mut sparks: ResMut<Sparks>,
    mut trauma: ResMut<Trauma>,
) {
    let fire_mat = sim.materials().fire();
    for (e, mut fp) in &mut payloads {
        let g = 1120.0 * sim.world.gravity(fp.pos.y);
        fp.vel.y = (fp.vel.y - g * DT).max(-460.0);
        let vel = fp.vel;
        let omega = fp.omega;
        fp.pos += vel * DT;
        fp.angle += omega * DT;

        if let Some(le) = fp.light
            && let Ok(mut tf) = lights.get_mut(le)
        {
            tf.translation.x = fp.pos.x;
            tf.translation.y = fp.pos.y;
        }

        // Trail bright embers when a lit chandelier/lantern plunges!
        if matches!(fp.kind, HangingKind::Chandelier | HangingKind::Lantern) {
            sparks.emit(&EMBER_TRAIL, 2, fp.pos, Vec2::Y, fp.vel * 0.25);
        }

        // Crush any creature caught underneath the falling iron weight!
        let radius = match fp.kind {
            HangingKind::Chandelier => 20.0,
            HangingKind::Cage => 16.0,
            _ => 9.0,
        };
        let (dmg, ignites) = match fp.kind {
            HangingKind::Cage => (62.0, false),
            HangingKind::Chandelier => (52.0, true),
            _ => (26.0, true),
        };
        for (ce, mut ck, mut ch, _team, burning) in &mut creatures {
            if fp.hit.contains(&ce) {
                continue;
            }
            if (ck.body.pos - fp.pos).abs().cmple(ck.body.half + Vec2::splat(radius)).all() {
                fp.hit.insert(ce);
                let dealt = ch.harm(dmg, Harm::Blunt);
                ck.body.vel.y = ck.body.vel.y.min(-140.0);
                felt.write(Felt { target: ce, at: ck.body.pos, dir: Vec2::NEG_Y, meant: dmg, dealt, share: (dealt / ch.max.max(1.0)).clamp(0.0, 1.0), harm: Harm::Blunt, weight: 1.0, crit: true });
                if ignites {
                    match burning {
                        Some(mut b) => b.share = b.share.max(0.85),
                        None => {
                            commands.entity(ce).insert(Burning::new(0.85));
                        }
                    }
                }
                sounds.write(PlaySound::at("cage_crash", ck.body.pos).pitch(1.05));
            }
        }

        // Floor impact -> shatter into sparks, embers & cellular fire!
        let floor_hit = sim.world.is_solid(CellPos::from_world(fp.pos.x, fp.pos.y - radius * 0.65));
        if floor_hit {
            sounds.write(PlaySound::at("cage_crash", fp.pos));
            alerts.write(SoundAlert { at: fp.pos, reach: 260.0, sure: 0.85 });
            trauma.0 = (trauma.0 + if fp.kind == HangingKind::Lantern { 0.08 } else { 0.18 }).min(0.55);
            sparks.emit(&IRON_SPARKS, 28, fp.pos, Vec2::Y, Vec2::ZERO);
            if ignites {
                sparks.emit(&EMBER_BURST, 24, fp.pos, Vec2::Y, Vec2::ZERO);
                let n_fire = if fp.kind == HangingKind::Chandelier { 22 } else { 10 };
                sim.world.splash([fp.pos.x, fp.pos.y + 4.0], fire_mat, n_fire, 2.8);
            }
            if let Some(le) = fp.light {
                commands.entity(le).despawn();
            }
            commands.entity(e).despawn();
        }
    }
}

/// Draw all visible hanging chains, cages, chandeliers, lanterns, and falling
/// payloads onto one crisp pixel `Canvas` at `Z_CHAINS = 6.2`.
fn draw_chains(
    mut commands: Commands,
    time: Res<Time>,
    camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>,
    mut canvas: ResMut<HangingCanvas>,
    mut images: ResMut<Assets<Image>>,
    mut sprites: CanvasSprites,
    chains: Query<&HangingChain>,
    falling: Query<&FallingPayload>,
) {
    let Ok((cam, loader)) = camera.single() else { return };
    let center = cam.translation().truncate();
    let half = loader.half_extent;
    let view_lo = center - half - Vec2::splat(64.0);
    let view_hi = center + half + Vec2::splat(64.0);
    let anything = chains.iter().any(|c| {
        let top = c.anchor.y;
        let bot = c.anchor.y - c.total_len() - 32.0;
        c.anchor.x + c.total_len() >= view_lo.x && c.anchor.x - c.total_len() <= view_hi.x && top >= view_lo.y && bot <= view_hi.y
    }) || !falling.is_empty();

    let Some(mut px) = canvas.0.frame(&mut commands, &mut images, &mut sprites, center, half, anything) else {
        return;
    };
    let t = time.elapsed_secs();

    for c in &chains {
        if c.anchor.x + c.total_len() < view_lo.x || c.anchor.x - c.total_len() > view_hi.x || c.anchor.y < view_lo.y || c.anchor.y - c.total_len() - 32.0 > view_hi.y {
            continue;
        }
        let thick = c.kind == HangingKind::ClimbChain;
        draw_chain_links(&mut px, &c.nodes, thick);
        let bot = c.bottom();
        let dir = if c.nodes.len() >= 2 { (bot - c.nodes[c.nodes.len() - 2]).normalize_or(Vec2::NEG_Y) } else { Vec2::NEG_Y };
        let tilt = (dir.x).clamp(-0.6, 0.6);
        match c.kind {
            HangingKind::Cage => draw_cage(&mut px, bot, tilt),
            HangingKind::Chandelier => draw_chandelier(&mut px, bot, tilt, t),
            HangingKind::Lantern => draw_lantern(&mut px, bot, tilt, t),
            HangingKind::ClimbChain => draw_anchor_weight(&mut px, bot),
            HangingKind::Chain => {}
        }
    }

    for fp in &falling {
        let tilt = fp.angle.sin() * 0.5;
        match fp.kind {
            HangingKind::Cage => draw_cage(&mut px, fp.pos, tilt),
            HangingKind::Chandelier => draw_chandelier(&mut px, fp.pos, tilt, t),
            HangingKind::Lantern => draw_lantern(&mut px, fp.pos, tilt, t),
            _ => {}
        }
    }
}

const IRON_OUT: [u8; 4] = [20, 20, 26, 255];
const IRON_DARK: [u8; 4] = [62, 66, 76, 255];
const IRON_MID: [u8; 4] = [106, 112, 124, 255];
const IRON_LIT: [u8; 4] = [164, 170, 184, 255];
const GOLD_TRIM: [u8; 4] = [196, 158, 72, 255];
const BONE_COL: [u8; 4] = [214, 206, 184, 255];

fn draw_chain_links(px: &mut Pixels<'_>, nodes: &[Vec2], thick: bool) {
    for (idx, seg) in nodes.windows(2).enumerate() {
        let (a, b) = (seg[0], seg[1]);
        let d = b - a;
        let steps = d.length().ceil().max(1.0) as i32;
        let perp = Vec2::new(-d.y, d.x).normalize_or(Vec2::X);
        let wide_link = idx % 2 == 0;
        for s in 0..=steps {
            let u = s as f32 / steps as f32;
            let p = a.lerp(b, u);
            let (ix, iy) = (p.x.round() as i32, p.y.round() as i32);
            if thick {
                // Heavy climbable anchor chain: 4px wide alternating open oval links + bright steel rim!
                let open_mid = wide_link && u > 0.22 && u < 0.78;
                let hw = if wide_link { 2 } else { 1 };
                for w in -hw..=hw {
                    let q = p + perp * w as f32;
                    let (qx, qy) = (q.x.round() as i32, q.y.round() as i32);
                    if open_mid && w == 0 {
                        continue;
                    }
                    let col = if w == -hw { IRON_LIT } else if w == hw { IRON_OUT } else { IRON_MID };
                    px.put(qx, qy, col);
                }
            } else {
                // Standard dungeon chain: crisp alternating 1px / 3px oval links!
                if wide_link && u > 0.25 && u < 0.75 {
                    let q1 = p + perp;
                    let q2 = p - perp;
                    px.put(q1.x.round() as i32, q1.y.round() as i32, IRON_LIT);
                    px.put(q2.x.round() as i32, q2.y.round() as i32, IRON_DARK);
                } else {
                    px.put(ix, iy, IRON_MID);
                    px.put(ix - 1, iy, IRON_OUT);
                }
            }
        }
    }
}

fn draw_anchor_weight(px: &mut Pixels<'_>, bot: Vec2) {
    let (cx, cy) = (bot.x.round() as i32, bot.y.round() as i32);
    for dy in -5i32..=1 {
        let hw: i32 = if dy == -5 || dy == 1 { 2 } else { 3 };
        for dx in -hw..=hw {
            let col = if dx.abs() == hw || dy == -5 { IRON_OUT } else if dx < 0 { IRON_LIT } else { IRON_MID };
            px.put(cx + dx, cy + dy, col);
        }
    }
}

fn draw_cage(px: &mut Pixels<'_>, bot: Vec2, tilt: f32) {
    let (cx, cy) = (bot.x.round() as i32, bot.y.round() as i32);
    // Wrought-iron gibbet prison cage (22 wide × 28 tall) hanging below `bot`, with eerie bones inside!
    for dy in 0..28 {
        let sy = cy - dy;
        let ox = (dy as f32 * tilt * 0.45).round() as i32;
        let hw = match dy {
            0..=1 => 3,
            2..=4 => 7 + (dy - 2) * 2,
            25..=27 => 11,
            _ => 11,
        };
        let is_ring = matches!(dy, 1 | 4 | 14 | 25 | 26 | 27);
        for dx in -hw..=hw {
            let is_bar = dx.abs() == hw || dx.abs() == hw - 1 || dx.abs() == 5 || dx == 0;
            if is_ring || is_bar {
                let col = if dx == -hw || dy == 27 { IRON_OUT } else if dx < 0 { IRON_LIT } else if is_ring { IRON_MID } else { IRON_DARK };
                px.put(cx + ox + dx, sy, col);
            } else if dy >= 19 && dy <= 24 && dx.abs() <= 4 {
                // Bleached skull & rib bones resting inside the bottom of the cage!
                let skull = dy >= 19 && dy <= 23 && dx >= -3 && dx <= 1;
                let eye = dy == 21 && (dx == -2 || dx == 0);
                if skull {
                    px.put(cx + ox + dx, sy, if eye { IRON_OUT } else { BONE_COL });
                }
            }
        }
    }
}

fn draw_chandelier(px: &mut Pixels<'_>, bot: Vec2, tilt: f32, t: f32) {
    let (cx, cy) = (bot.x.round() as i32, bot.y.round() as i32);
    // Draw in local coordinates so the bridle, wax and pendant move as
    // one with the ironwork, including when the chain is cut.
    let mut put = |x: i32, y: i32, colour| {
        let u = x - (y as f32 * tilt * 0.35).round() as i32;
        let v = y + (x as f32 * tilt * 0.35).round() as i32;
        px.put(cx + u, cy + v, colour);
    };
    for side in [-1, 1] {
        for i in 0..=18 {
            let y = -i * 2 / 3;
            put(i * side, y, IRON_OUT);
            put(i * side, y + 1, if i % 3 == 0 { IRON_LIT } else { IRON_DARK });
        }
    }
    for x in -20i32..=20 {
        let y = -17 + x * x / 60;
        put(x, y, IRON_MID);
        put(x, y - 1, IRON_DARK);
        put(x, y - 2, IRON_OUT);
        if x % 9 == 0 {
            for u in -2..=2 {
                put(x + u, y + 1, if u == 0 { GOLD_TRIM } else { IRON_LIT });
            }
            let h = 14 - x.abs() / 2;
            for v in 2..h {
                put(x - 1, y + v, [240, 224, 194, 255]);
                put(x, y + v, [186, 155, 124, 255]);
            }
            let flick = (t * 9.5 + x as f32).sin().round() as i32;
            put(x - 1, y + h, [255, 181, 78, 255]);
            put(x, y + h, [255, 240, 175, 255]);
            put(x, y + h + 1, [255, 204, 119, 255]);
            put(x + flick, y + h + 2, [255, 129, 49, 220]);
        }
    }
    for y in -3i32..=3 {
        for x in -3i32..=3 {
            let colour = match x.abs() + y.abs() {
                0 => [255, 222, 151, 255],
                1 => IRON_DARK,
                2 => GOLD_TRIM,
                3 => IRON_OUT,
                _ => continue,
            };
            put(x, y - 18, colour);
        }
    }
    for y in [0, -1, -22, -23, -24] {
        put(0, y, GOLD_TRIM);
    }
}

fn draw_lantern(px: &mut Pixels<'_>, bot: Vec2, tilt: f32, t: f32) {
    let (cx, cy) = (bot.x.round() as i32, bot.y.round() as i32);
    // Riveted hood, narrow amber side panes and a suspended wick.
    // Each row shifts with the swing so the loop stays on the last link.
    let pulse = 0.92 + 0.08 * (t * 7.2).sin();
    let pane = [227, (145.0 * pulse) as u8, 59, 255];
    let glass = [255, (204.0 * pulse) as u8, 109, 255];
    for (dy, row) in [
        ".....I.....",
        "....ioi....",
        "....iIi....",
        "...Iiiio...",
        "..Iiiiioo..",
        ".Igggggggo.",
        "oiiiiiiiiio",
        ".Iaipppiao.",
        ".Iaipwpiao.",
        ".Iaiwwwiao.",
        ".Iaiwwwiao.",
        ".Iaipwpiao.",
        "..iapppao..",
        ".iggggggio.",
        "..iiiiioo..",
        "....igo....",
        ".....o.....",
    ].iter().enumerate() {
        let ox = (dy as f32 * tilt * 0.4).round() as i32;
        for (dx, c) in row.bytes().enumerate() {
            let col = match c {
                b'I' => IRON_LIT,
                b'i' => IRON_DARK,
                b'o' => IRON_OUT,
                b'g' => GOLD_TRIM,
                b'a' => pane,
                b'p' => glass,
                b'w' => [255, 248, 208, 255],
                _ => continue,
            };
            px.put(cx + ox + dx as i32 - 5, cy - dy as i32, col);
        }
    }
}

static IRON_SPARKS: std::sync::LazyLock<crate::magic::runes::Emitter> = std::sync::LazyLock::new(|| crate::magic::runes::Emitter {
    count: 1.0,
    life: (0.18, 0.45),
    colors: vec![(255, 240, 190), (255, 184, 86), (168, 174, 188)],
    speed: 135.0,
    spread: 1.5,
    gravity: 340.0,
    drag: 1.8,
    size: 1.2,
    jitter: 4.0,
    glow: true,
});

static EMBER_TRAIL: std::sync::LazyLock<crate::magic::runes::Emitter> = std::sync::LazyLock::new(|| crate::magic::runes::Emitter {
    count: 1.0,
    life: (0.20, 0.48),
    colors: vec![(255, 230, 120), (255, 130, 36), (220, 62, 18)],
    speed: 28.0,
    spread: 0.9,
    gravity: -35.0,
    drag: 2.0,
    size: 1.3,
    jitter: 6.0,
    glow: true,
});

static EMBER_BURST: std::sync::LazyLock<crate::magic::runes::Emitter> = std::sync::LazyLock::new(|| crate::magic::runes::Emitter {
    count: 1.0,
    life: (0.35, 0.95),
    colors: vec![(255, 242, 170), (255, 160, 44), (225, 72, 20)],
    speed: 145.0,
    spread: 1.6,
    gravity: 220.0,
    drag: 1.4,
    size: 1.6,
    jitter: 8.0,
    glow: true,
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brush_impulse_sways_chain_and_settles_with_stable_links() {
        let mut chain = HangingChain::new(HangingKind::Chain, Vec2::new(100.0, 200.0), 66.0);
        let n = chain.nodes.len();
        chain.impulse_node(n / 2, Vec2::new(180.0, 0.0));
        let mut max_sway = 0.0f32;
        for _ in 0..90 {
            chain.integrate(960.0, |_| false);
            max_sway = max_sway.max((chain.bottom().x - 100.0).abs());
            // Verify every Verlet link stays taut near `seg_len`.
            for seg in chain.nodes.windows(2) {
                let len = seg[0].distance(seg[1]);
                assert!((len - chain.seg_len).abs() < 1.5, "link stretched: {len} vs {}", chain.seg_len);
            }
        }
        assert!(max_sway > 4.0, "chain should visibly sway when brushed: {max_sway}");
    }

    #[test]
    fn cutting_chandelier_spawns_payload_and_leaves_swinging_stub() {
        let mut chain = HangingChain::new(HangingKind::Chandelier, Vec2::new(50.0, 180.0), 72.0);
        let orig_nodes = chain.nodes.len();
        let cut = chain.cut_at(4);
        assert!(cut.is_some(), "chandelier chain must be cuttable");
        let (kind, pos, _) = cut.unwrap();
        assert_eq!(kind, HangingKind::Chandelier);
        assert!(pos.y < 120.0, "payload detaches from bottom: {pos}");
        assert_eq!(chain.kind, HangingKind::Chain, "remaining upper stub becomes bare chain");
        assert!(chain.nodes.len() < orig_nodes && chain.nodes.len() == 4);
        // Bare chains cannot be cut into payloads.
        assert!(chain.cut_at(2).is_none());
    }
}
