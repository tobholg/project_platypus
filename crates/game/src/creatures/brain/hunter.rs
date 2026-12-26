//! `hunter`: the general fighting brain (DESIGN §14.1). Every creature that
//! hunts uses it, set in its file from a few choices:
//!
//! - `aggro`: it notices what it hunts (players and villagers, not one
//!   hiding at home) within this (cells).
//! - `close`: how it goes at what it's noticed:
//!   - `Walk(keep, jump_to_reach)`: on foot to `keep` cells off, jumping
//!     walls, and up at you when you're `jump_to_reach` higher and near
//!     (orcs, skeletons, the troll);
//!   - `Range(near, far)`: on foot, keeping between `near` and `far`
//!     (archers);
//!   - `Swoop(hover, dive_time, dive_every)`: flying in a band (cells over
//!     the ground) and diving at you now and then (bats, star wisps);
//!   - `Hop(every, lift)`: a hop at you every so often, each from `lift`
//!     of a full jump to all of it (slimes);
//!   - `Crawl(pounce_range, pounce_every, keep)`: over floors, walls and
//!     ceilings (its movement's `cling`), stopping `keep` cells off,
//!     pouncing when near or right above you (spiders).
//! - `attack`: `Touch` (what it touches it hurts: its file's `touch`, and
//!   its own moves), `Swing(reach, every, combo)` (what it wields, `combo`
//!   moves in a row when you're within `reach`, then a wait of `every` s),
//!   `Shoot(draw, every, wobble)` (its bow: a `draw` of a full draw, leading
//!   you, a shot every `every` s, `wobble` degrees off).
//! - `wander`: with no one about, on foot or crawling: how fast (a share of
//!   its run) and how often it changes its mind (seconds).
//! - `leash`: one keeping a place (`clock::Keeps`: a star's crater) goes
//!   for you only within this of it, and drifts back when you've gone.
//! - On the march (`Marching`: a raid), with no one to fight it walks there
//!   instead of wandering.
//!
//! What a creature file said as a brain of its own before (`melee_walker`,
//! `archer`, `swooper`, `hopper`, `crawler`) is one of these settings now.

use bevy::prelude::*;
use platypus_sim::rng::Rng;
use serde::Deserialize;

use super::RegisterBrain;
use super::ai::Marching;
use crate::creatures::{Controls, Kinematics, Team};
use crate::world::SimWorld;

pub struct HunterPlugin;

impl Plugin for HunterPlugin {
    fn build(&self, app: &mut App) {
        app.register_brain::<Hunter>("hunter")
            .add_message::<super::senses::SoundAlert>()
            .init_resource::<super::senses::Exposure>()
            .init_resource::<super::ahead::Threats>()
            .add_systems(FixedUpdate, (super::senses::perceive, super::ahead::look_out, crate::creatures::moves::start, hunt, crate::creatures::moves::run).chain().in_set(super::BrainSet));
    }
}

const TICKS: f32 = crate::world::TICK_HZ as f32;

/// A swooper further than this from what it's after flies at it (nearer,
/// it flits in its band and dives).
const SWOOP_NEAR: f32 = 160.0;
/// A swooper's tell before it dives: drawn back this long (s).
const SWOOP_TELL: f32 = 0.28;

/// The settings (its file's `brain.params`).
#[derive(Component, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Hunter {
    pub aggro: f32,
    pub close: Close,
    pub attack: Attack,
    pub wander: Wander,
    pub leash: f32,
    /// How it senses what it hunts (`senses.rs`: sight, in the dark,
    /// hearing, smell, memory).
    pub senses: super::senses::SensesDef,
    /// How it fights beyond going at you (`tactics.rs`: flee, ambush, shun
    /// the light, call, flank).
    pub tactics: super::tactics::TacticsDef,
}

impl Default for Hunter {
    fn default() -> Self {
        Hunter { aggro: 300.0, close: Close::default(), attack: Attack::Touch, wander: Wander::default(), leash: 0.0, senses: super::senses::SensesDef::default(), tactics: super::tactics::TacticsDef::default() }
    }
}

/// How it goes at what it's noticed.
#[derive(Deserialize, Clone, Debug)]
pub enum Close {
    Walk {
        #[serde(default = "keep")]
        keep: f32,
        #[serde(default = "jump_to_reach")]
        jump_to_reach: f32,
    },
    Range { near: f32, far: f32 },
    Swoop { hover: (f32, f32), dive_time: f32, dive_every: f32 },
    Hop {
        every: f32,
        /// Each hop held for a share of a full jump from this to all of it
        /// (1: every hop as high; a slime's are all different).
        #[serde(default = "full")]
        lift: f32,
    },
    Crawl {
        pounce_range: f32,
        pounce_every: f32,
        /// How near it comes, across (cells, middle to middle): a big
        /// spider stays a leg's length off and strikes from there.
        #[serde(default = "crawl_keep")]
        keep: f32,
        /// Scurrying (an insect's way of going): darts of about `dart.0`
        /// seconds, each followed by a freeze of about `dart.1` (each ±30 %);
        /// none: steady.
        #[serde(default)]
        dart: Option<(f32, f32)>,
    },
}

impl Default for Close {
    fn default() -> Self {
        Close::Walk { keep: keep(), jump_to_reach: jump_to_reach() }
    }
}

fn crawl_keep() -> f32 {
    3.0
}

fn keep() -> f32 {
    15.0
}

fn full() -> f32 {
    1.0
}

fn jump_to_reach() -> f32 {
    27.0
}

/// How it attacks.
#[derive(Deserialize, Clone, Debug, Default)]
pub enum Attack {
    #[default]
    Touch,
    Swing { reach: f32, every: f32, combo: u8 },
    Shoot { draw: f32, every: f32, wobble: f32 },
}

/// With no one about: how fast it potters (a share of its run), how often
/// it changes its mind (seconds, ±50 %).
#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(default)]
pub struct Wander {
    pub speed: f32,
    pub every: f32,
}

impl Default for Wander {
    fn default() -> Self {
        Wander { speed: 0.4, every: 2.5 }
    }
}

/// What a hunter remembers (ticks).
#[derive(Component, Default)]
pub struct HunterMind {
    /// Where it's wandering, until when, and stuck-progress tracking so idle
    /// creatures never walk indefinitely into walls, corners, or comrades.
    wander: Vec2,
    wander_until: u64,
    stuck_x: f32,
    stuck_ticks: u16,
    /// When it may act next (pounce, hop, attack, shot), a dive's end, its
    /// tell's end, the line it dives along (set as the tell ends).
    next: u64,
    dive_until: u64,
    windup_until: u64,
    aim: Vec2,
    /// A swing under way: moves still to ask for, whether one's on.
    swings_left: u8,
    attacking: bool,
    /// Drawing its bow since, and locked aim point during the final pre-release window.
    drawing: Option<(u64, Option<Vec2>)>,
    /// Hopping: its jump held till.
    hop_until: u64,
    /// Scurrying: frozen till, the next freeze from.
    still_until: u64,
    dart_until: u64,
    /// In a pack that flanks: the side of you it fights from (−1 left, 1
    /// right; 0: not chosen yet), chosen once as the hunt begins.
    side: f32,
    /// Skirmishing: coming in now (since), waiting out till, and whether
    /// it was busy with a move last tick (a move done: back out).
    charging: bool,
    /// Which crowd it charges with (its pack, or its kind after the same
    /// quarry), kept for the ticks it doesn't think.
    crowd: Option<u64>,
    charge_since: u64,
    /// Coming in with nothing in its way, so many times as fast as it runs
    /// (0: it isn't); and whether straight at it, not by a way.
    rush: f32,
    direct: bool,
    /// Its gait's share of its run (`stalk.rs`; 0: none, its run).
    pub gait: f32,
    wait_until: u64,
    out_since: u64,
    was_busy: bool,
    /// Headway: the nearest it's come to what it hunts (cells), when, and
    /// where it was then; burrowing (its way dug through if that's the
    /// way) till when.
    best: f32,
    best_at: u64,
    best_pos: Vec2,
    burrow_until: u64,
    /// Cowering from the light: whether it is (it stays so till it's well
    /// out of the light), its next hiss.
    cowered: bool,
    hiss_at: u64,
    /// Burrowing and still getting nowhere: digging straight at what it
    /// hunts till then, its way set aside (a smart cursor's dig).
    straight_until: u64,
    /// Jumping up at what it can't get to: where from last, how often from
    /// there, and no more of it till.
    reach_at: Vec2,
    reach_tries: u8,
    reach_rest: u64,
    reaching: bool,
    /// A crawler on the ground wanting up with nothing to climb: since
    /// when (a tick; 0: it isn't).
    up_since: u64,
    /// Looked ahead (`ahead.rs`) and thought better of it: what it presses
    /// instead, since when, till when.
    instead: Option<(super::ahead::Press, u64, u64)>,
    /// Which way it was going when it last looked.
    looked: (f32, f32),
}

impl HunterMind {
    /// Skirmishing, on its way in to strike, and it can get there.
    pub fn going_in(&self) -> bool {
        self.rush > 0.0
    }

    /// And straight at it, over ground it can walk.
    pub fn straight_in(&self) -> bool {
        self.rush > 0.0 && self.direct
    }

    /// How many times its run speed it goes.
    pub fn pace(&self) -> f32 {
        (if self.rush > 0.0 { self.rush } else { 1.0 }) * if self.gait > 0.0 { self.gait } else { 1.0 }
    }

    /// No way to find: straight at what it's after.
    /// Swooping (`Close::Swoop`): about to dive (false), diving (true).
    pub fn swooping(&self, tick: u64) -> Option<bool> {
        (tick < self.dive_until).then_some(tick >= self.windup_until)
    }

    pub fn straight(&self) -> bool {
        self.direct
    }

    /// In the air on a jump it made to get out of trouble (`ahead.rs`).
    pub fn escaping(&self) -> bool {
        self.instead.is_some_and(|(p, ..)| p.jump > 0)
    }
}

/// After what's out of its sight, one that opens doors goes this near where
/// it last knew it to be (cells).
const AFTER_KEEP: f32 = 8.0;

/// What hunters go after (a villager hiding at home is let be).
type Hunted<'w, 's> = Query<'w, 's, (&'static Kinematics, &'static Team), Without<super::villager::Hiding>>;

/// Its way (`way.rs`), what it is (its profile's kind), how wary, its pack.
type Finding<'a> = (&'a crate::creatures::Creature, Option<&'a mut super::way::Way>, Option<&'a mut super::senses::Alert>, Option<&'a super::tactics::Pack>);

type Hunting<'a> = (
    Entity,
    &'a Hunter,
    &'a Kinematics,
    &'a mut Controls,
    Option<&'a mut HunterMind>,
    Option<&'a Marching>,
    Option<&'a crate::clock::Keeps>,
    Has<crate::combat::Swing>,
    Option<&'a crate::combat::Wielding>,
    Option<&'a crate::creatures::moves::Moves>,
    Finding<'a>,
);

/// 0..1 from a roll seeded by the world, the tick, the creature and a salt.
fn unit(sim: &SimWorld, id: u64, salt: u64) -> f32 {
    let mut rng = Rng::seeded(&[sim.world.seed(), sim.world.tick(), id, salt]);
    (rng.next_u32() % 10_001) as f32 / 10_000.0
}

/// Seconds as ticks.
fn ticks(secs: f32) -> u64 {
    (secs.max(0.0) * TICKS) as u64
}

/// Which way a march goes from `x` (0: there, or not marching).
fn march(m: Option<&Marching>, x: f32) -> f32 {
    super::ai::march(m, x)
}

#[allow(clippy::too_many_arguments)]
fn hunt(
    mut commands: Commands,
    sim: Res<SimWorld>,
    weapons: Option<Res<crate::combat::Weapons>>,
    hunted: Hunted,
    mut q: Query<Hunting, (Without<crate::creatures::Dormant>, Without<crate::creatures::Disguised>)>,
    mut swings: MessageWriter<crate::combat::MeleeRequest>,
    mut draws: MessageWriter<crate::archery::DrawBow>,
    ids: Query<&crate::creatures::Stable>,
    (mut ways, creatures, tempo, mut load): (ResMut<super::way::Ways>, Res<crate::creatures::def::Creatures>, Res<crate::tempo::Tempo>, ResMut<crate::load::Load>),
    packs: Query<(&super::tactics::Pack, &Kinematics)>,
    (threats, teams): (Res<super::ahead::Threats>, Query<&Team>),
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    // Skirmishers coming in, per pack (or per kind and quarry: `shared`):
    // last tick's count, this tick's.
    mut charging: Local<(std::collections::HashMap<u64, u32>, std::collections::HashMap<u64, u32>)>,
) {
    let tick = sim.world.tick();
    // (Under load, `load`: the planner gets less time, far hunters think
    // every few ticks, each on its own tick. The quarry, for how far.)
    ways.tick_budget = load.plan_micros();
    ways.load = load.level;
    let quarry: Vec<Vec2> = hunted.iter().filter(|(_, t)| t.hunted()).map(|(pk, _)| pk.body.pos).collect();
    load.hunters = q.iter().count() as u32;
    let (charging_then, charging_now) = &mut *charging;
    std::mem::swap(charging_then, charging_now);
    charging_now.clear();
    // Each pack's leader: its first still living, and where it is.
    let mut leaders: std::collections::HashMap<u64, (u32, Vec2)> = std::collections::HashMap::new();
    for (p, pk) in &packs {
        let l = leaders.entry(p.id).or_insert((p.rank, pk.body.pos));
        if p.rank < l.0 {
            *l = (p.rank, pk.body.pos);
        }
    }
    // Lightweight peer snapshot for idle look-ahead so comrades yield/turn
    // cleanly before ever bumping into each other.
    let peers: Vec<(Entity, Vec2, Vec2)> = q.iter().map(|(e, _, k, ..)| (e, k.body.pos, k.body.half)).collect();
    for (e, h, k, mut c, mind, marching, keeps, swinging, wielding, moves, (kind, way, mut alert_mut, pack)) in &mut q {
        let alert = alert_mut.as_deref();
        let (Some(mut m), Some(mut way)) = (mind, way) else {
            commands.entity(e).insert((HunterMind::default(), super::way::Way::default()));
            continue;
        };
        let id = crate::creatures::stable(&ids, e);
        let pos = k.body.pos;
        // (Not its tick to think: it goes on as it was, its controls held.
        // A skirmisher coming in still counts as coming in.)
        let far = quarry.iter().map(|q| q.distance(pos)).fold(f32::MAX, f32::min);
        let every = load.think_every(far);
        if every > 1 && (tick.wrapping_add(id)) % every != 0 {
            if m.charging
                && let Some(c) = m.crowd
            {
                *charging_now.entry(c).or_default() += 1;
            }
            continue;
        }
        // (On a leash: only what's near its place.)
        let home = keeps.filter(|_| h.leash > 0.0).map(|kp| Vec2::new(kp.0.0 as f32, kp.0.1 as f32));
        // What it goes for: what its senses tell it (`senses.rs`): its
        // quarry where it is when it senses it, else where it last knew it
        // to be (suspicious, searching); nothing, idle. (No senses yet: the
        // nearest quarry in its aggro, as before.)
        let target = match alert {
            Some(a) => a.goal().map(|g| match a.target.filter(|_| a.engaged()).and_then(|t| hunted.get(t).ok()) {
                Some((pk, _)) => (pk.body.pos, pk.body.vel, pk.body.half),
                None => (g, Vec2::ZERO, Vec2::new(4.0, 8.0)),
            }),
            None => hunted
                .iter()
                .filter(|(pk, t)| t.hunted() && pk.body.pos.distance(pos) < h.aggro && home.is_none_or(|hm| pk.body.pos.distance(hm) < h.leash))
                .min_by(|a, b| a.1.off(a.0.body.pos.distance(pos)).total_cmp(&b.1.off(b.0.body.pos.distance(pos))))
                .map(|(pk, _)| (pk.body.pos, pk.body.vel, pk.body.half)),
        };
        // (Only what it senses now does it strike at; looking, suspicious or
        // searching, it goes slower.)
        let blind = alert.is_some_and(|a| !a.engaged());
        let looking = alert.is_some_and(|a| a.looking());
        // Its tactics (`tactics.rs`): running for it; kept off by the light
        // on its quarry; its pack's leader (not itself), to follow.
        let fleeing = alert.is_some_and(|a| a.fleeing);
        // (Once cowering, it stays so till it's well out of the light: not
        // in and out at its edge.)
        let reach = h.tactics.shun_light * if m.cowered { SHUN_LEAVE } else { 1.0 };
        let shy = h.tactics.shun_light > 0.0 && alert.is_some_and(|a| a.quarry_lit > SHUN_LIT) && target.is_some_and(|t| t.0.distance(pos) < reach);
        m.cowered = shy;
        let leader = pack.and_then(|p| leaders.get(&p.id).filter(|l| l.0 != p.rank)).map(|l| l.1);
        // (Burrowing: a digger hunting what it can't get nearer to, for a
        // while, goes the way its planner finds, digging where that's
        // quicker than round: through what's in the way, a crack too small,
        // a tunnel you dug. Hunting: what it sees, or lost a moment ago.)
        let digger = creatures.get(&kind.kind).is_some_and(|d| d.dig.is_some());
        let hunting = alert.is_some_and(|a| a.wary == super::senses::Wary::Hunting && !a.fleeing) && !shy;
        let burrowing = match target {
            Some((t, ..)) if digger && hunting => {
                let d = t.distance(pos);
                // (Headway: nearer, or on the move: climbing a face under
                // what it hunts is getting there.)
                if d < m.best - HEADWAY || m.best_at == 0 || pos.distance(m.best_pos) > MOVED_ON {
                    m.best = if m.best_at == 0 { d } else { m.best.min(d) };
                    m.best_at = tick.max(1);
                    m.best_pos = pos;
                }
                if tick.saturating_sub(m.best_at) > ticks(NO_HEADWAY) && d > STUCK_NEAR && tick >= m.burrow_until {
                    m.burrow_until = tick + ticks(BURROW);
                    m.best = d;
                    m.best_at = tick;
                    m.best_pos = pos;
                    if std::env::var("PLATYPUS_ALERTLOG").is_ok() {
                        info!("burrow: {e:?} {} burrows ({d:.0} off, no nearer for {NO_HEADWAY} s)", kind.kind);
                    }
                }
                // (Burrowing and still nowhere: straight at it a while.)
                if tick < m.burrow_until && tick.saturating_sub(m.best_at) > ticks(STRAIGHT_AFTER) && tick >= m.straight_until {
                    m.straight_until = tick + ticks(STRAIGHT);
                    m.best_at = tick;
                    m.best_pos = pos;
                    if std::env::var("PLATYPUS_ALERTLOG").is_ok() {
                        info!("burrow: {e:?} {} digs straight at it ({d:.0} off)", kind.kind);
                    }
                }
                tick < m.burrow_until
            }
            _ => {
                m.best_at = 0;
                m.burrow_until = 0;
                false
            }
        };

        // The way to it, where it can't be gone at straight (`way.rs`):
        // what to press, if a way's known.
        let feet = pos - Vec2::Y * k.body.half.y;
        let route = |ways: &mut super::way::Ways, way: &mut super::way::Way, goal: Vec2| ways.steer(&sim.world, &creatures, &tempo, kind, k, way, goal, burrowing, tick);
        let def = creatures.get(&kind.kind);
        let dread = def.map_or([0.0; 3], |d| d.dread());
        let opens = def.is_some_and(|d| d.opens_doors());
        let walkable = |t: Vec2, th: Vec2| super::way::straight(&sim.world, feet, t - Vec2::Y * th.y, k.body.half, k.body.step_height as f32, &dread, opens);
        // After what went out of its sight, and it opens doors: right to
        // where that went, through whatever door it shut behind it.
        let after = opens && blind && alert.is_some_and(|a| matches!(a.wary, super::senses::Wary::Hunting | super::senses::Wary::Searching));
        let mut steer: Option<super::way::Steer> = None;
        let contacts = k.loco.contacts;
        let grounded = k.loco.grounded();
        // (Stunned, or busy with a move of its own: no swing, no shot.)
        let stunned = k.loco.state == platypus_physics::MoveState::Stunned || moves.is_some_and(|m| m.busy()) || blind || shy;
        c.0.aim = target.map_or(Vec2::ZERO, |t| t.0);
        // (A shut door just ahead: whether it's one it can open.)
        let door_ahead = target.and_then(|(t, ..)| {
            let door = sim.world.materials().id("door")?;
            let face = if (t.x - pos.x).abs() > 0.5 { (t.x - pos.x).signum() } else { k.loco.facing };
            let cell = [3.0, 9.0, 15.0].into_iter().find_map(|off| sim.world.get(platypus_sim::CellPos::from_world(pos.x + face * (k.body.half.x + off), pos.y)).filter(|c| c.material == door))?;
            Some(opens && cell.marks & platypus_sim::cell::marks::PLAYER_BUILT == 0)
        });
        let mut jump = false;
        let mut move_y = 0.0;
        let mut rushing = 0.0;
        // (A flanker on its way round: no move started till it's there.)
        let mut en_route = false;
        // (Skirmishing: waiting `back` off, coming in when its turn
        // comes (a pack's `together` at a time), out again once its
        // move is done.)
        let hold = match &h.tactics.skirmish {
            _ if target.is_none() => None,
            Some(sk) if !blind => {
                let busy = moves.is_some_and(|mv| mv.busy());
                // (Its blow made, or it couldn't get there. A shot on the way
                // isn't a blow: a spider that spat as it came in turned
                // straight round again.)
                let struck = m.was_busy && !busy && moves.is_some_and(|mv| mv.was_close);
                if m.charging && struck && unit(&sim, id, 0x57A9) < sk.stay {
                    m.charge_since = tick;
                } else if m.charging && (struck || !busy && tick > m.charge_since + ticks(CHARGE_MOST)) {
                    m.charging = false;
                    m.out_since = tick;
                    m.wait_until = tick + ticks(sk.wait * (0.6 + 0.8 * unit(&sim, id, 0x5C1)));
                }
                m.was_busy = busy;
                // (Those in last tick, or gone in already this one: of its
                // pack, or, shared, of its kind after the same one.)
                let crowd = if sk.shared {
                    alert.and_then(|a| a.target).map(|t| platypus_sim::rng::hash(&[kind.kind.bytes().fold(0u64, |h, b| h.wrapping_mul(31).wrapping_add(b as u64)), t.to_bits()]))
                } else {
                    pack.map(|p| p.id)
                };
                let room = crowd.is_none_or(|c| charging_then.get(&c).copied().unwrap_or(0).max(charging_now.get(&c).copied().unwrap_or(0)) < sk.together);
                let crowded = target.is_some_and(|t| t.0.distance(pos) < sk.guard) && tick >= m.out_since + ticks(OUT_LEAST);
                // (Who's right on top of it it goes for, its turn or not.)
                if !m.charging && (crowded || tick >= m.wait_until && room) {
                    m.charging = true;
                    m.charge_since = tick;
                }
                m.crowd = crowd;
                if m.charging
                    && let Some(c) = crowd
                {
                    *charging_now.entry(c).or_default() += 1;
                }
                (!m.charging).then_some(sk.back)
            }
            _ => {
                m.charging = false;
                None
            }
        };
        let touch_only = matches!(h.attack, Attack::Touch) && moves.is_none_or(|mv| !mv.has_moves());
        let mut move_x: f32 = match (&h.close, target) {
            // On foot at it: up to `ideal_keep` off (scaled to actual weapon
            // reach so swordsmen/clawers fight at proper striking distance
            // instead of crowding onto the player), its weapon's combo when near.
            (Close::Walk { keep, jump_to_reach }, Some((t, _, th))) => {
                let d = t - pos;
                let body_sum = k.body.half.x + th.x;
                let min_stance = match h.attack {
                    Attack::Swing { reach, .. } if reach > 0.0 => (body_sum + 15.0).min((reach - 3.0).max(body_sum + 2.0)),
                    _ if touch_only => (body_sum - 1.0).max(4.0),
                    _ => body_sum + 8.0,
                };
                let ideal_keep = match h.attack {
                    Attack::Swing { reach, .. } if reach > 0.0 => keep.max(reach * 0.88).min(reach - 1.5).max(min_stance),
                    _ => keep.max(min_stance),
                };
                let (ideal_keep, min_stance) = if after { (AFTER_KEEP, 0.0) } else { (ideal_keep, min_stance) };
                // (Far across, or out of reach above or below, and not a
                // straight walk: the way there.)
                // (And a jump of its way's, begun, is seen through: up level with
                // you and near, it let go of it, and fell back down off every
                // ledge it jumped at.)
                if way.in_flight() || (d.x.abs() > ideal_keep || d.y.abs() > *jump_to_reach) && (!walkable(t, th) || burrowing) {
                    steer = route(&mut ways, &mut way, t - Vec2::Y * th.y);
                }
                // (Up at you when you're above and near; following a way,
                // the way says when to jump. Only where it's open over its
                // head up to where you stand: under a roof (a way that
                // can't get there ends under you), out from under it first,
                // to the nearest open side, and up from there.)
                // (A way that can't get there, with you just over it: no
                // use following it to under you; up at you instead.)
                if steer.is_some() && !way.whole && d.y > *jump_to_reach && d.x.abs() < OUT_FROM_UNDER as f32 {
                    steer = None;
                }
                // (Jumped up at you and got nowhere (`REACH_TRIES`): it backs
                // off a while, eyes on you, and tries again later.)
                let resting = tick < m.reach_rest && steer.is_none() && d.y > *jump_to_reach;
                let reaching = door_ahead.is_none() && !resting && steer.is_none() && d.y > *jump_to_reach && d.x.abs() < keep + JUMP_ACROSS;
                let open = |x: f32| {
                    let head = pos.y + k.body.half.y;
                    let up = (t.y - th.y + k.body.half.y * 2.0 - head).max(2.0) as i32;
                    !(1..=up).any(|dy| [-1.0, 0.0, 1.0].iter().any(|s| sim.world.is_solid(platypus_sim::CellPos::from_world(x + s * (k.body.half.x + 1.0), head + dy as f32))))
                };
                let mut out = None;
                if reaching && !open(pos.x) {
                    out = (1..=OUT_FROM_UNDER / 2).map(|i| i as f32 * 2.0).find_map(|dx| [d.x.signum(), -d.x.signum()].into_iter().find(|&side| side != 0.0 && open(pos.x + side * (dx + k.body.half.x))));
                }
                jump = reaching && grounded && out.is_none();
                // (Up at you: toward you till it's down again, over the lip
                // of what you stand on, a blow under way or not.)
                m.reaching = if grounded { jump } else { m.reaching && steer.is_none() };
                // Never jump frantically against a closed door via pathfinder steer either!
                if door_ahead.is_some() && let Some(s) = &mut steer {
                    s.jump = false;
                }
                if let Attack::Swing { reach, every, combo } = h.attack {
                    // (Coming at you, it swings as it comes: begun far
                    // enough out that the blow lands as it gets there, not
                    // after it's stopped there.)
                    let went = (k.body.pos.x - k.prev_pos.x) * TICKS;
                    let closing = (k.body.vel.x * d.x.signum()).max(went * d.x.signum()).max(0.0);
                    let near = d.x.abs() < reach + (closing * SWING_LEAD).min(SWING_LEAD_MOST) && d.y.abs() < reach;
                    if m.attacking && !swinging && m.swings_left == 0 {
                        m.attacking = false;
                        m.next = tick + ticks(every * (0.7 + 0.6 * unit(&sim, id, 0xA77)));
                    }
                    if near && !stunned && reach > 0.0 && tick >= m.next && !m.attacking && !swinging {
                        m.swings_left = combo.max(1);
                        m.attacking = true;
                    }
                    if m.swings_left > 0 && !stunned {
                        swings.write(crate::combat::MeleeRequest { attacker: e, at: t, fresh: true });
                        // (A request during a swing queues the next move: one each.)
                        if !swinging || combo > 1 {
                            m.swings_left -= 1;
                        }
                    }
                }
                // (Flanking: each of a pack takes a side of you as the hunt
                // begins, and keeps it: the leader's and the even places' the
                // side the pack came from, the odd places' the far side,
                // gone round to over you if they must.)
                let flanks = h.tactics.flank && pack.is_some() && !blind;
                if !flanks {
                    m.side = 0.0;
                } else if m.side == 0.0 {
                    let came = (leader.unwrap_or(pos).x - t.x).signum();
                    let came = if came == 0.0 { 1.0 } else { came };
                    m.side = if pack.is_some_and(|p| p.rank % 2 == 1) { -came } else { came };
                }
                let far = flanks.then_some(m.side);
                let backed_to_wall = (d.x > 0.0 && contacts.wall_left) || (d.x < 0.0 && contacts.wall_right);
                let crowd_dist = (ideal_keep - 3.0).max(min_stance);
                match (steer, far, hold) {
                    (Some(s), ..) if way.in_flight() => s.move_x,
                    _ if m.reaching && !grounded => if d.x.abs() < 3.0 { 0.0 } else { d.x.signum() },
                    // (Swinging, it comes on in to `ideal_keep`, then stands
                    // its ground so its blade/claws land at proper reach.)
                    _ if swinging => if d.x.abs() > ideal_keep && d.y.abs() < *jump_to_reach { d.x.signum() * SWING_CLOSING } else { 0.0 },
                    // (Only suspicious, or it's no door it can open: it stands
                    // poised inside, not pressed to the wood. After you, it
                    // goes on, and through.)
                    _ if blind && door_ahead.is_some_and(|can| !(can && after)) => 0.0,
                    _ if resting => {
                        let side = if pos.x >= t.x { 1.0 } else { -1.0 };
                        let gx = t.x + side * REACH_BACK - pos.x;
                        if gx.abs() < 6.0 || gx * side > 0.0 && backed_to_wall { 0.0 } else { gx.signum() * 0.6 }
                    }
                    (Some(s), ..) => s.move_x,
                    (None, Some(f), _) => {
                        let gx = t.x + f * hold.unwrap_or(ideal_keep + FLANK_PAST) - pos.x;
                        let wrong_side = (pos.x - t.x).signum() != f;
                        if wrong_side && d.x.abs() < VAULT && grounded {
                            jump = true;
                        }
                        en_route = wrong_side || hold.is_some() || gx.abs() > ideal_keep * 0.5 + 4.0;
                        if gx.abs() < 4.0 { 0.0 } else { gx.signum() }
                    }
                    (None, None, Some(back)) => {
                        let side = if pos.x >= t.x { 1.0 } else { -1.0 };
                        let gx = t.x + side * back - pos.x;
                        en_route = true;
                        if gx.abs() < 6.0 { 0.0 } else { gx.signum() }
                    }
                    (None, None, None) if out.is_some() => out.unwrap_or(0.0),
                    // (Jumping at you: toward you, to come down where you are.)
                    (None, None, None) if reaching && !grounded => d.x.signum(),
                    // Too crowded inside weapon reach: smoothly backstep into
                    // proper fighting stance (unless backed against a wall).
                    (None, None, None) if !backed_to_wall && d.x.abs() < crowd_dist && d.y.abs() < *jump_to_reach => {
                        let away = if d.x.abs() > 0.25 { -d.x.signum() } else { -k.loco.facing };
                        // (Not back off the ledge it's on.)
                        if !grounded || crate::creatures::footing(&sim.world, &k.body, pos.x + away * 4.0, k.body.step_height + 4) { away * 0.78 } else { 0.0 }
                    }
                    (None, None, None) if d.x.abs() <= ideal_keep => 0.0,
                    (None, None, None) => d.x.signum(),
                }
            }
            // On foot, at a distance: back off, close in, draw and loose.
            (Close::Range { near, far }, Some((t, tv, th))) => {
                let d = t - pos;
                // (Out of its sight, there's no shot to keep its distance for:
                // after you.)
                let (near, far) = if after { (&0.0, &AFTER_KEEP) } else { (near, far) };
                // (Too far, and not straight there: the way round.)
                if way.in_flight() || d.x.abs() > *far && (!walkable(t, th) || burrowing) {
                    steer = route(&mut ways, &mut way, t - Vec2::Y * th.y);
                }
                let bow = match (&h.attack, &weapons) {
                    (Attack::Shoot { .. }, Some(w)) => wielding.and_then(|wd| wd.0.as_deref()).and_then(|id| w.bow_index(id)).map(|i| w.bow(i).clone()),
                    _ => None,
                };
                match (h.attack.clone(), bow, &weapons) {
                    (Attack::Shoot { draw, every, wobble }, Some(bow), Some(w)) => {
                        if let Some((since, locked)) = m.drawing {
                            // Longer, smoother enemy draw (ENEMY_DRAW_SCALE) with an aim-lock
                            // window in the last ~18% so dodging/jumping on the glint works!
                            let held = (tick - since) as f32 / TICKS;
                            let target_dur = bow.draw * crate::archery::ENEMY_DRAW_SCALE * draw;
                            if stunned || held >= target_dur {
                                m.drawing = None;
                                m.next = tick + ticks(every * (0.75 + 0.55 * unit(&sim, id, 0xB0E)));
                            } else {
                                let frac = (held / target_dur.max(0.01)).clamp(0.0, 1.0);
                                let aim = if let Some(fixed) = locked {
                                    fixed
                                } else {
                                    // Lead using the actual enemy arrow speed so shots stay fair & accurate.
                                    let speed = (bow.speed.0 + (bow.speed.1 - bow.speed.0) * draw.min(1.0)) * crate::archery::ENEMY_ARROW_SPEED;
                                    let flight = d.length() / speed.max(1.0);
                                    let g = w.arrow_def().map_or(0.0, |a| a.gravity);
                                    let lead = t + tv * (flight * 0.85) + Vec2::new(0.0, 0.5 * g * flight * flight);
                                    // (A wobble per shot, not per tick.)
                                    let mut rng = Rng::seeded(&[sim.world.seed(), since, id, 0xA1A]);
                                    let off = ((rng.next_u32() % 2001) as f32 / 1000.0 - 1.0) * wobble.to_radians();
                                    let a = pos + Vec2::from_angle(off).rotate(lead - pos);
                                    if frac >= 0.80 {
                                        m.drawing = Some((since, Some(a)));
                                    }
                                    a
                                };
                                draws.write(crate::archery::DrawBow { archer: e, at: aim });
                            }
                            0.0
                        } else if !stunned && tick >= m.next && d.x.abs() <= far * 1.2 && grounded {
                            m.drawing = Some((tick, None));
                            draws.write(crate::archery::DrawBow { archer: e, at: t });
                            0.0
                        } else {
                            steer.map_or_else(|| range(d, *near, *far), |s| s.move_x)
                        }
                    }
                    _ => steer.map_or_else(|| range(d, *near, *far), |s| s.move_x),
                }
            }
            // Flying: a dive at it now and then, else hovering in its band.
            // Far off, or out of sight behind something: there (the way
            // round, flying, if it can't go straight).
            (Close::Swoop { .. }, Some((t, _, th))) if pos.distance(t) > SWOOP_NEAR || !crate::creatures::moves::clear(&sim, pos, t) => {
                let s = if crate::creatures::moves::clear(&sim, pos, t) {
                    let d = (t - pos).normalize_or_zero();
                    super::way::Steer { move_x: d.x, move_y: d.y, ..default() }
                } else {
                    steer = route(&mut ways, &mut way, t - Vec2::Y * th.y);
                    steer.unwrap_or_default()
                };
                move_y = s.move_y;
                s.move_x
            }
            // Near: Hollow Knight's flyers. Hovering round it, bobbing,
            // jinking side to side; now and then a tell (it draws back and
            // up), then a dash along the line it had at the tell's end, on
            // past where it was, and back up round.
            (Close::Swoop { hover, dive_time, dive_every }, Some((t, _, th))) => {
                // (Knocked out of a dive (a parry): the dive's over, the next
                // a while off.)
                if k.loco.state == platypus_physics::MoveState::Stunned && tick < m.dive_until {
                    m.dive_until = tick;
                    m.next = m.next.max(tick + ticks(dive_every * 0.8));
                }
                let tell = ((pos - t).normalize_or_zero() + Vec2::Y * 0.6).normalize_or_zero() * 0.35;
                let steer = if tick < m.dive_until {
                    if tick < m.windup_until {
                        tell
                    } else {
                        if m.aim == Vec2::ZERO {
                            m.aim = (t - pos).normalize_or(Vec2::NEG_Y);
                        }
                        // Once a swoop closes right onto the quarry, peel smoothly
                        // up and away instead of hovering stuck on top of the player!
                        if pos.distance(t) < k.body.half.x + th.x + 7.5 {
                            m.dive_until = tick;
                            ((pos - t).normalize_or(Vec2::Y) + Vec2::Y * 0.9).normalize_or_zero()
                        } else {
                            m.aim
                        }
                    }
                } else if tick >= m.next {
                    m.windup_until = tick + ticks(SWOOP_TELL);
                    m.dive_until = m.windup_until + ticks(*dive_time);
                    m.next = m.dive_until + ticks(dive_every * (0.7 + 0.6 * unit(&sim, id, 7)));
                    m.aim = Vec2::ZERO;
                    tell
                } else {
                    orbit(&sim, id, tick, &mut m, pos, t, *hover)
                };
                move_y = if steer.y == 0.0 { 0.15 } else { steer.y };
                steer.x
            }
            (Close::Swoop { hover, .. }, None) => {
                // Dark ceiling-roost ambush: when idle indoors/underground with a
                // ceiling overhead, cling silently up against the rafters instead of
                // buzzing around in plain sight!
                let ceil = (6..=110).step_by(6).find(|&dy| {
                    sim.world.get(platypus_sim::CellPos::from_world(pos.x, pos.y + dy as f32))
                        .is_some_and(|c| matches!(sim.world.materials().phys(c.material).kind, platypus_sim::Kind::Static | platypus_sim::Kind::Powder))
                });
                if let Some(dy) = ceil {
                    move_y = if dy > 10 { 0.45 } else { 0.05 };
                    0.0
                } else {
                    let steer = flit(&sim, id, tick, &mut m, pos, *hover, home, h.leash);
                    move_y = if steer.y == 0.0 { 0.15 } else { steer.y };
                    let go = march(marching, pos.x);
                    if go != 0.0 { go } else { steer.x }
                }
            }
            // Hopping: down, it waits; a hop at it every so often. Not a
            // straight way there: along the way as the way says.
            (Close::Hop { every, lift }, target) => {
                if let Some((t, _, th)) = target
                    && (!walkable(t, th) || burrowing)
                {
                    steer = route(&mut ways, &mut way, t - Vec2::Y * th.y);
                }
                match steer {
                    // (Following a way it goes as the way says: a hop's
                    // landing is too rough to line up a jump from.)
                    Some(s) => {
                        jump = s.jump;
                        s.move_x
                    }
                    None => {
                        let mut mx = 0.0;
                        if grounded && tick >= m.next {
                            let dir = match (target, steer) {
                                (Some((t, _, th)), _) => {
                                    // Touch-only hoppers (slimes) close to flush body
                                    // contact so their bump hits; strike-move hoppers
                                    // (mimics) land right at chomp reach.
                                    let stand = if touch_only { k.body.half.x + th.x - 1.5 } else { k.body.half.x + th.x + 6.5 };
                                    let dx = t.x - pos.x;
                                    if !touch_only && dx.abs() < stand * 0.82 {
                                        if dx.abs() > 0.25 { -dx.signum() * 0.65 } else { -k.loco.facing * 0.65 }
                                    } else {
                                        dx.signum()
                                    }
                                }
                                // (Idle: a hop now and then, either way.)
                                (None, _) if unit(&sim, id, 4) < 0.3 => {
                                    if unit(&sim, id, 5) < 0.5 {
                                        -1.0
                                    } else {
                                        1.0
                                    }
                                }
                                (None, _) => 0.0,
                            };
                            if dir != 0.0 {
                                jump = true;
                                mx = dir;
                                // (Held for a share of a full jump: each hop its own height.)
                                m.hop_until = tick + ticks(HOP_HOLD * (*lift + (1.0 - *lift) * unit(&sim, id, 0x40B)));
                            }
                            let every = if target.is_some() { *every } else { every * 2.5 };
                            m.next = tick + ticks(every * (0.7 + 0.6 * unit(&sim, id, 6)));
                        }
                        // (Airborne, steer toward the front edge of the quarry so
                        // slimes/mimics strike at body's edge instead of homing dead
                        // onto the player's torso.)
                        match target {
                            _ if grounded => mx,
                            Some((t, _, th)) => {
                                let stand = if touch_only { (k.body.half.x + th.x - 1.5).max(2.0) } else { k.body.half.x + th.x + 6.5 };
                                let side = if pos.x >= t.x { 1.0 } else { -1.0 };
                                let gx = t.x + side * stand - pos.x;
                                if gx.abs() > 2.5 { gx.signum() } else { 0.0 }
                            }
                            None => c.0.move_x,
                        }
                    }
                }
            }
            // Crawling: up walls toward it, along ceilings; a pounce when
            // near, or dropping on it from above.
            (Close::Crawl { pounce_range, pounce_every, keep, dart }, Some((t, _, th))) => {
                let d = t - pos;
                move_y = if d.y > 6.0 {
                    1.0
                } else if d.y < -6.0 {
                    -1.0
                } else {
                    0.0
                };
                // Out of sight, or burrowing: the way round, over walls and
                // ceilings (and through, a digger). In sight but not a
                // straight walk (a gap, a pit, a cleft between): the way too,
                // down one side and up the other; straight at it, it paced
                // the near edge for ever.
                let across = d.length() > keep.max(12.0) + 4.0 && !walkable(t, th);
                let clear = crate::creatures::moves::clear(&sim, pos, t);
                if way.in_flight() || !clear || burrowing || across {
                    steer = route(&mut ways, &mut way, t - Vec2::Y * th.y);
                    if let Some(s) = steer {
                        move_y = s.move_y;
                    }
                }
                // (Coming in: at a rush where it's straight there; a way's
                // jumps are timed for its run.)
                let rush = match &h.tactics.skirmish {
                    Some(sk) if m.charging && (steer.is_none() && !across && clear || steer.is_some() && way.whole) => if steer.is_none() { sk.rush } else { 1.0 },
                    _ => 0.0,
                };
                if rush > 1.0 && m.rush <= 1.0 && d.length() > RUSH_HEARD && !moves.is_some_and(|mv| mv.busy()) {
                    sounds.write(crate::sound::PlaySound::at("spider_hiss", pos).pitch(1.15));
                }
                rushing = rush;
                let ideal_keep = if touch_only {
                    keep.max((k.body.half.x + th.x - 1.5).max(3.0))
                } else {
                    keep.max(k.body.half.x + th.x + 7.5)
                };
                let clinging = k.loco.clinging();
                // (On a ceiling, near enough across that it would go no
                // nearer (its `keep`): it lets go, down at you.)
                let over_you = clinging == Some(Vec2::Y) && d.y < 0.0 && d.x.abs() < ideal_keep + 4.0;
                // Only pounce when at true pounce range (touch-only critters like
                // rats pounce cleanly from just outside body contact!).
                let min_pounce = if touch_only { k.body.half.x + th.x + 1.0 } else { ideal_keep * 0.85 };
                let near = d.length() < *pounce_range && d.x.abs() >= min_pounce;
                if tick >= m.next && !way.in_flight() && (over_you || (near && clear && (grounded || clinging.is_some()))) {
                    jump = true;
                    steer = None;
                    way.leave();
                    m.next = tick + ticks(pounce_every * (0.7 + 0.6 * unit(&sim, id, 1)));
                }
                let backed_to_wall = (d.x > 0.0 && contacts.wall_left) || (d.x < 0.0 && contacts.wall_right);
                let mx = match (steer, hold) {
                    (Some(s), _) => s.move_x,
                    // (Skirmishing, not its turn: waiting `back` off on its
                    // side, its moves still made from there: a spider's
                    // spit. Not off a wall or ceiling.)
                    (None, Some(back)) if clinging.is_none() => {
                        let side = if pos.x >= t.x { 1.0 } else { -1.0 };
                        let gx = t.x + side * back - pos.x;
                        if gx.abs() < 6.0 { 0.0 } else { gx.signum() }
                    }
                    (None, _) if !touch_only && clinging.is_none() && !backed_to_wall && d.x.abs() < ideal_keep - 3.5 && d.y.abs() < 26.0 => {
                        let away = if d.x.abs() > 0.25 { -d.x.signum() } else { -k.loco.facing };
                        away * 0.55
                    }
                    (None, _) if d.x.abs() > ideal_keep => d.x.signum(),
                    (None, _) => 0.0,
                };
                // (Scurrying: a dart, a freeze, a dart. Not up close: there
                // it strikes.)
                let mut mx = mx;
                if let Some((go, rest)) = *dart
                    && d.length() > keep * 1.5
                {
                    if tick >= m.dart_until && tick >= m.still_until {
                        m.still_until = tick + ticks(rest * (0.7 + 0.6 * unit(&sim, id, 7)));
                        m.dart_until = m.still_until + ticks(go * (0.7 + 0.6 * unit(&sim, id, 8)));
                    }
                    if tick < m.still_until && !way.in_flight() {
                        mx = 0.0;
                        move_y = 0.0;
                    }
                }
                // (Digging, its way's next step: none of the climbing below;
                // the face it digs into isn't a wall to go up.)
                let digging = way.dig.is_some();
                // (Nor one on its way: the way says how each step's climbed.)
                let led = steer.is_some() && !digging;
                // (Unless what it holds is a lip, clear above a step over its
                // feet: off the ground (its acid's pitted the floor) it
                // can't step, and a dig takes nothing under its feet, so it
                // hung there pressing on it.)
                let lip = clinging.is_some_and(|w| {
                    let x = pos.x + w.x * (k.body.half.x + 1.0);
                    let feet = pos.y - k.body.half.y;
                    w.x != 0.0 && (k.body.step_height + 1..(k.body.half.y * 2.0) as i32).all(|d| !sim.world.is_solid(platypus_sim::CellPos::from_world(x, feet + d as f32)))
                });
                // (Holding a wall it's going into, with nowhere up or down to
                // go: it climbs it, over (its own acid's crater, a step too
                // high), not pressing on it for ever.)
                if !led
                    && (!digging || lip)
                    && move_y == 0.0
                    && let Some(wall) = clinging
                    && wall.x != 0.0
                    && mx * wall.x > 0.0
                {
                    move_y = 1.0;
                }
                // (Holding a wall, its way on along the ceiling just over it
                // (an overhang's corner), away from the wall: up into the
                // corner first, so it touches the ceiling and takes hold. The
                // way finder's grid may have it a little under the ceiling,
                // a little down: up all the same.)
                if !led
                    && !digging
                    && move_y <= 0.0
                    && let Some(wall) = clinging
                    && wall.x != 0.0
                    && mx * wall.x < 0.0
                {
                    let top = pos.y + k.body.half.y;
                    let near = (1..=6).any(|d| [-0.5, 0.0, 0.5].iter().any(|s| sim.world.is_solid(platypus_sim::CellPos::from_world(pos.x + s * k.body.half.x, top + d as f32))));
                    if near {
                        move_y = 1.0;
                    }
                }
                // (On the ceiling, its way on up (round the ceiling's edge,
                // onto the face over it): along to the edge first, the side
                // that's open over it.)
                if !led && !digging && clinging == Some(Vec2::Y) && move_y > 0.0 && mx == 0.0 {
                    let top = pos.y + k.body.half.y;
                    let open = |x: f32| !(2..=8).any(|d| sim.world.is_solid(platypus_sim::CellPos::from_world(x, top + d as f32)));
                    let (left, right) = (open(pos.x - k.body.half.x - 2.0), open(pos.x + k.body.half.x + 2.0));
                    mx = match (left, right) {
                        (true, false) => -1.0,
                        (false, true) => 1.0,
                        _ => 0.0,
                    };
                }
                // (On the ground, its way straight up, nothing beside it to
                // climb (a ledge over a hole's mouth, its lip out of reach):
                // a moment pressing at nothing, then a leap, up and toward
                // what it's after. It stood there pressing up for ever.)
                let pressing = grounded && clinging.is_none() && move_y > 0.0 && mx == 0.0 && k.body.vel.length() < 10.0 && !digging && !led;
                if !pressing {
                    m.up_since = 0;
                } else if m.up_since == 0 {
                    m.up_since = tick;
                } else if tick >= m.up_since + ticks(UP_LEAP_AFTER) && tick >= m.next {
                    jump = true;
                    mx = if d.x.abs() > 2.0 { d.x.signum() } else { 0.0 };
                    m.up_since = 0;
                    m.next = tick + ticks(0.6);
                }
                // (In the air off nothing's way, a pounce: it flies, and takes
                // hold of the wall behind only where it comes to rest.)
                if steer.is_none() && !grounded && clinging.is_none() {
                    move_y = 0.0;
                }
                // (An ambusher on a ceiling stays up there: still till what
                // it's after comes near under it, then along the ceiling over
                // it, and down on it. Not yet hunting: up to a ceiling. What
                // it's after above it, it goes at as any crawler.)
                if h.tactics.ambush && !jump && d.y < 0.0 {
                    if clinging == Some(Vec2::Y) {
                        move_y = 1.0;
                        mx = if blind || d.x.abs() > AMBUSH_REACH || d.x.abs() < 10.0 { 0.0 } else { d.x.signum() };
                    } else if blind {
                        (mx, move_y) = lurk(&sim, id, tick, &mut m, pos);
                    }
                }
                // (PLATYPUS_STEERLOG: how it steers, every 15 ticks.)
                // (Read once: this runs for every crawler every tick.)
                static STEERLOG: std::sync::LazyLock<Option<u64>> = std::sync::LazyLock::new(|| std::env::var("PLATYPUS_STEERLOG").ok().and_then(|v| if v == "1" { Some(0) } else { v.parse().ok() }));
                if STEERLOG.is_some_and(|from| tick >= from) && tick.is_multiple_of(15) {
                    info!("steer: t {tick} at {:?} to {:?} clear {} steer {:?} clinging {:?} grounded {grounded} → x {mx} y {move_y}", pos.round(), t.round(), crate::creatures::moves::clear(&sim, pos, t), steer, clinging);
                }
                mx
            }
            // (An ambusher with no one about: up to a ceiling, and still
            // there.)
            (Close::Crawl { .. }, None) if h.tactics.ambush => {
                let mx;
                (mx, move_y) = if k.loco.clinging() == Some(Vec2::Y) { (0.0, 1.0) } else { lurk(&sim, id, tick, &mut m, pos) };
                mx
            }
            (Close::Crawl { .. }, None) => {
                if tick >= m.wander_until {
                    m.wander = Vec2::from_angle(unit(&sim, id, 2) * std::f32::consts::TAU);
                    m.wander_until = tick + ticks(1.0 + 2.0 * unit(&sim, id, 3));
                }
                move_y = m.wander.y.signum();
                m.wander.x.signum() * h.wander.speed
            }
            // On foot, no one about: on the march, or smart dungeon guard patrol.
            (Close::Walk { .. } | Close::Range { .. }, None) => {
                let go = march(marching, pos.x);
                if go != 0.0 {
                    go
                } else {
                    if tick >= m.wander_until {
                        let mut rng = Rng::seeded(&[sim.world.seed(), tick, id]);
                        // Natural guard rhythm: ~48% stand watch, ~26% patrol left, ~26% patrol right.
                        let roll = rng.next_u32() % 100;
                        m.wander.x = if roll < 48 {
                            0.0
                        } else if roll < 74 {
                            -1.0
                        } else {
                            1.0
                        };
                        m.wander_until = tick + ticks(h.wander.every * (0.65 + (rng.next_u32() % 1000) as f32 / 1000.0));
                        m.stuck_x = pos.x;
                        m.stuck_ticks = 0;
                    }
                    if m.wander.x != 0.0 {
                        let dir = m.wander.x.signum();
                        // 1. Stuck-detector: if trying to walk but making < 2.5 cells
                        //    progress over ~0.36 s (blocked by crate, corner, or peer), abort!
                        if (pos.x - m.stuck_x).abs() >= 2.5 {
                            m.stuck_x = pos.x;
                            m.stuck_ticks = 0;
                        } else {
                            m.stuck_ticks = m.stuck_ticks.saturating_add(1);
                        }
                        let stuck = m.stuck_ticks >= 22;

                        // 2. Peer look-ahead: detect comrades ahead BEFORE hitting
                        //    the 32-cell separation boundary so two skeletons never
                        //    march endlessly into each other.
                        let peer_ahead = peers.iter().any(|&(oe, op, oh)| {
                            if oe == e {
                                return false;
                            }
                            let dx = (op.x - pos.x) * dir;
                            let dy = (op.y - pos.y).abs();
                            dx > -2.0 && dx < (k.body.half.x + oh.x + 28.0) && dy < (k.body.half.y + oh.y) && crate::creatures::moves::unwalled(&sim, pos, op)
                        });

                        // 3. Wall, closed door, or hazard look-ahead.
                        let mats = sim.world.materials();
                        let wall_hit = (dir > 0.0 && k.loco.contacts.wall_right) || (dir < 0.0 && k.loco.contacts.wall_left);
                        let obstacle_ahead = wall_hit
                            || [k.body.half.x + 6.0, k.body.half.x + 12.0, k.body.half.x + 18.0].into_iter().any(|off| {
                                sim.world.get(platypus_sim::CellPos::from_world(pos.x + dir * off, pos.y)).is_some_and(|cell| {
                                    let ph = mats.phys(cell.material);
                                    let name = mats.def(cell.material).name.as_str();
                                    name == "door"
                                        || (ph.kind == platypus_sim::Kind::Static && !ph.platform && off <= k.body.half.x + 12.0)
                                        || ph.kind == platypus_sim::Kind::Fire
                                        || (ph.kind == platypus_sim::Kind::Liquid && (ph.hot || name.contains("acid")))
                                })
                            });

                        // 4. Ledge / drop-off look-ahead while grounded so idle guards
                        //    don't wander blindly off castle platforms.
                        let ledge_ahead = grounded && {
                            let check_x = (pos.x + dir * (k.body.half.x + 8.0)).floor() as i32;
                            let feet_y = (pos.y - k.body.half.y).floor() as i32;
                            !(1..=18).any(|dy| {
                                sim.world.get(platypus_sim::CellPos::new(check_x, feet_y - dy)).is_some_and(|cell| {
                                    let ph = mats.phys(cell.material);
                                    ph.platform || ph.kind == platypus_sim::Kind::Static || ph.kind == platypus_sim::Kind::Powder
                                })
                            })
                        };

                        if peer_ahead || obstacle_ahead || ledge_ahead || stuck {
                            let mut rng = Rng::seeded(&[sim.world.seed(), tick, id, 0x5709]);
                            // Pause to stand watch ~55% of the time when meeting a peer or wall,
                            // or smoothly turn around (always turn away from ledges/hazards).
                            if (peer_ahead || obstacle_ahead || stuck) && !ledge_ahead && rng.next_u32() % 100 < 55 {
                                m.wander.x = 0.0;
                                m.wander_until = tick + ticks(1.4 + 2.0 * (rng.next_u32() % 1000) as f32 / 1000.0);
                            } else {
                                m.wander.x = -dir;
                                m.wander_until = tick + ticks(h.wander.every * (0.6 + 0.8 * (rng.next_u32() % 1000) as f32 / 1000.0));
                            }
                            m.stuck_x = pos.x;
                            m.stuck_ticks = 0;
                        }
                    } else {
                        m.stuck_x = pos.x;
                        m.stuck_ticks = 0;
                    }
                    // (One of a pack strayed from its leader: back to it.)
                    match leader {
                        Some(l) if (l.x - pos.x).abs() > super::tactics::FOLLOW => (l.x - pos.x).signum() * h.wander.speed.max(0.5),
                        _ => m.wander.x * h.wander.speed,
                    }
                }
            }
        };
        m.rush = if fleeing || shy { 0.0 } else { rushing };
        m.direct = steer.is_none();
        // Digging straight at it (burrowing and getting nowhere): a round
        // hole its way, at its own height (up or down if it's well above or
        // under), whatever its way says.
        if let Some((t, ..)) = target
            && burrowing
            && tick < m.straight_until
            && !fleeing
        {
            let d = t - pos;
            let dir = Vec2::new(d.x.signum(), if d.y.abs() > k.body.half.y * 2.0 { d.y.signum() } else { 0.0 });
            steer = None;
            move_x = dir.x;
            move_y = dir.y.max(0.0);
            way.dig = Some(platypus_nav::NodePos::new(((pos.x + dir.x * k.body.half.x * 1.5) / platypus_nav::NODE as f32).floor() as i32, ((pos.y - k.body.half.y) / platypus_nav::NODE as f32).floor() as i32));
            way.dig_down = dir.y < 0.0;
            way.dig_feet = pos - Vec2::Y * k.body.half.y + Vec2::new(dir.x * k.body.half.x * 1.5, dir.y * k.body.half.y);
        }
        // Running for it: away from what it fought (up and away, flying).
        // Kept off by the light: back to the light's edge, and waiting.
        if let Some((t, ..)) = target {
            let away = (pos.x - t.x).signum();
            if fleeing {
                move_x = if away == 0.0 { 1.0 } else { away };
                steer = None;
                if matches!(h.close, Close::Swoop { .. }) {
                    move_y = 0.6;
                }
            } else if shy && !(matches!(h.close, Close::Swoop { .. }) && tick < m.dive_until) {
                // (Out of the light, further than it reaches, and waiting
                // there, rearing; a hiss now and then. A swooper's dive
                // comes in through the light all the same: the light keeps
                // it circling further off, not off you.)
                move_x = if t.distance(pos) < h.tactics.shun_light * SHUN_BACK { away } else { 0.0 };
                steer = None;
                if tick >= m.hiss_at {
                    m.hiss_at = tick + ticks(1.6 + 1.2 * unit(&sim, id, 0x815));
                    sounds.write(crate::sound::PlaySound::at("spider_hiss", pos));
                }
            }
        }
        // On foot or hopping, a wall it's walking into: jump it (unless a
        // way's being followed: it knows when to).
        // (Not at a door: that's opened, not jumped.)
        if steer.is_none() && door_ahead.is_none() && matches!(h.close, Close::Walk { .. } | Close::Range { .. }) && ((move_x > 0.0 && contacts.wall_right) || (move_x < 0.0 && contacts.wall_left)) {
            jump = grounded;
        }
        // (Jumping where it stands and coming down where it was, over and
        // over: a few times, then not for a while.)
        if jump && grounded && steer.is_none() && !c.0.jump && matches!(h.close, Close::Walk { .. } | Close::Range { .. }) {
            if tick < m.reach_rest {
                jump = false;
            } else {
                let same = (pos - m.reach_at).abs().cmplt(Vec2::new(REACH_SAME, 5.0)).all();
                m.reach_tries = if same { m.reach_tries + 1 } else { 1 };
                m.reach_at = pos;
                if m.reach_tries > REACH_TRIES {
                    m.reach_tries = 0;
                    m.reach_rest = tick + ticks(REACH_REST * (0.7 + 0.6 * unit(&sim, id, 0x2EAC)));
                    jump = false;
                }
            }
        }
        let hold = steer.is_some_and(|s| s.hold);
        if let Some(s) = steer
            && !matches!(h.close, Close::Hop { .. })
        {
            jump |= s.jump;
        }
        c.0.move_x = if looking && !fleeing { move_x * 0.55 } else { move_x };
        if let Some(a) = alert_mut.as_mut() {
            if a.flanking != en_route {
                a.flanking = en_route;
            }
            if a.cowering != shy {
                a.cowering = shy;
            }
        }
        c.0.move_y = move_y;
        c.0.down = steer.is_some_and(|s| s.down);
        // (Told where to go, and not going (a swing, a freeze, its turn to
        // wait): that's not being stuck.)
        if c.0.move_x == 0.0 && steer.is_some_and(|s| s.move_x != 0.0) {
            way.pause(tick);
        }
        // Brains hold buttons; release after a press so the next press
        // registers (a way's jump is held as its arc was; a jump up at what
        // it's after is held as long as it's rising toward it: let go at
        // once, a jump was cut to a hop, and a skeleton under a ledge it
        // could jump onto never got up).
        let reaching = target.is_some_and(|t| t.0.y > pos.y - k.body.half.y) && k.body.vel.y > 0.0 && !grounded && !way.in_flight();
        // (A hopper holds its hop as long as it means to: its own height.)
        let reaching = if matches!(h.close, Close::Hop { .. }) { tick < m.hop_until } else { reaching };
        c.0.jump = if (hold || reaching) && c.0.jump { true } else { jump && !c.0.jump };
        // Looking ahead (`ahead.rs`): what it's about to press played
        // forward, and, if that ends in lava, or an arrow, something else.
        // (On its way the planner's kept it out of what hurts: only what's
        // flying at it. A jump of its way's is seen through.)
        let Some(def) = def else { continue };
        let flies = def.movement.fly_speed > 0.0;
        if k.loco.state == platypus_physics::MoveState::Stunned || moves.is_some_and(|m| m.busy()) || way.in_flight() || flies {
            m.instead = None;
            continue;
        }
        if let Some((p, since, until)) = m.instead {
            // (A jump's seen through to its landing.)
            let flying = p.jump > 0 && !grounded && tick < since + super::ahead::LANDING as u64;
            if tick < until || flying {
                let i = p.intent((tick - since) as u32);
                (c.0.move_x, c.0.move_y, c.0.down, c.0.jump) = (i.move_x, i.move_y, i.down, i.jump);
                continue;
            }
            m.instead = None;
            m.looked = (f32::NAN, 0.0);
        }
        let dodges = h.tactics.dodge > 0.0 && !threats.0.is_empty();
        let coming: Vec<super::ahead::Flying> = if dodges {
            let team = teams.get(e).ok().copied();
            let by_chance = |f: &super::ahead::Flying| (platypus_sim::rng::hash(&[f.born(tick), f.by.to_bits(), id, 0xD0D6]) % 1000) as f32 / 1000.0 < h.tactics.dodge;
            threats.0.iter().filter(|f| f.pos.distance(pos) < DODGE_FROM && f.seen(e, team, h.tactics.react) && by_chance(f)).copied().take(8).collect()
        } else {
            Vec::new()
        };
        let led = steer.is_some();
        let idle = grounded && c.0.move_x == 0.0 && !c.0.jump;
        if def.heedless || coming.is_empty() && (led || way.dig.is_some()) {
            continue;
        }
        // (Its tick to look; or just off on a jump, or going another way
        // than it looked.)
        let leaping = c.0.jump && grounded;
        let going = (c.0.move_x.signum() * (c.0.move_x != 0.0) as u8 as f32, c.0.move_y.signum() * (c.0.move_y != 0.0) as u8 as f32);
        let turned = std::mem::replace(&mut m.looked, going) != going;
        if coming.is_empty() && !leaping && !turned && !(tick.wrapping_add(id)).is_multiple_of(super::ahead::LOOKS as u64) {
            continue;
        }
        let mut base = tempo.apply(&def.movement, false);
        base.run_speed *= m.pace();
        let g = sim.world.gravity(pos.y);
        let stats = if g < 1.0 { crate::zerog::lighter(&base, g) } else { base };
        let ahead = super::ahead::Ahead { world: &sim.world, k, stats: &stats, dread, safe: def.fall_damage.map(|f| f.safe_height), webs: def.web_walker };
        if coming.is_empty() && idle && !ahead.in_it() {
            continue;
        }
        let held = match h.close {
            Close::Hop { .. } => m.hop_until.saturating_sub(tick) as u32,
            _ => 20,
        };
        let wish = super::ahead::Press { move_x: c.0.move_x, move_y: c.0.move_y, down: c.0.down, jump: if c.0.jump { held.max(1) } else { 0 } };
        if coming.is_empty() && ahead.plain(&wish) && !ahead.in_it() {
            continue;
        }
        if let Some(p) = ahead.instead(&wish, &coming) {
            if led {
                way.leave();
            }
            if std::env::var("PLATYPUS_AHEADLOG").is_ok() {
                info!("ahead: {} at {:?} not {wish:?} but {p:?} ({} coming)", kind.kind, pos.round(), coming.len());
            }
            m.instead = Some((p, tick, tick + p.jump.max(super::ahead::INSTEAD) as u64));
            let i = p.intent(0);
            (c.0.move_x, c.0.move_y, c.0.down, c.0.jump) = (i.move_x, i.move_y, i.down, i.jump);
        }
    }
}

/// It looks out for what's flying within this of it (cells).
const DODGE_FROM: f32 = 400.0;

/// So many jumps from the same place (cells across) that came to nothing,
/// and it lets it be so long (s, ±30 %), standing off so far (cells).
const REACH_TRIES: u8 = 2;
const REACH_SAME: f32 = 14.0;
const REACH_REST: f32 = 4.0;
const REACH_BACK: f32 = 48.0;

/// A crawler pressing up at nothing this long (seconds) leaps.
const UP_LEAP_AFTER: f32 = 0.35;

/// Burrowing: a digger no nearer (by `HEADWAY` cells) to what it hunts in
/// `NO_HEADWAY` s, and further than `STUCK_NEAR`, goes its planned way,
/// digging, for `BURROW` s (then sees again).
const HEADWAY: f32 = 6.0;
/// Moved this far since it last made headway, it's making it (cells).
const MOVED_ON: f32 = 12.0;
const NO_HEADWAY: f32 = 1.5;
const STUCK_NEAR: f32 = 40.0;
const BURROW: f32 = 6.0;
/// Burrowing and still no nearer in `STRAIGHT_AFTER` s: it digs straight at
/// what it hunts for `STRAIGHT` s.
const STRAIGHT_AFTER: f32 = 3.0;
const STRAIGHT: f32 = 2.5;

/// Kept off by the light: it backs off to this share of its `shun_light`
/// (out past the light's edge, so it's plainly keeping clear), and cowers
/// till it's past `SHUN_LEAVE` of it.
const SHUN_BACK: f32 = 1.2;
const SHUN_LEAVE: f32 = 1.3;

/// A quarry lit more than this keeps one that shuns the light off (a
/// torch, a lamp, day; the moon's is about 0.1).
const SHUN_LIT: f32 = 0.5;

/// A hop held this long is a full jump (s).
const HOP_HOLD: f32 = 0.5;

/// A flanker's place: this far past `keep` on your far side (cells); it
/// goes over you when it's within `VAULT` across on the wrong side.
const FLANK_PAST: f32 = 6.0;
/// A swing begun coming at you: this long ahead (s: about a wind-up) at
/// the speed it's coming, so many cells further out at most; and how fast
/// it comes on in while it swings (a share of its run).
const SWING_LEAD: f32 = 0.3;
const SWING_LEAD_MOST: f32 = 30.0;
const SWING_CLOSING: f32 = 0.6;
const VAULT: f32 = 45.0;
/// A hunter jumps up at you from no further across than this past `keep`.
const JUMP_ACROSS: f32 = 12.0;
/// How far aside (cells) a hunter under a roof looks for open sky to jump
/// up at you from.
const OUT_FROM_UNDER: i32 = 60;

/// A skirmisher coming in goes back out after this long, its move made or
/// not (s).
const CHARGE_MOST: f32 = 2.5;
/// Out again, it goes this long before it minds who's near (s): `guard`.
const OUT_LEAST: f32 = 0.5;
/// Coming in at a rush from further off than this, it's heard (cells).
const RUSH_HEARD: f32 = 55.0;

/// An ambusher on a ceiling comes along it for what's within this across
/// (cells); further, it waits.
const AMBUSH_REACH: f32 = 120.0;

/// Lurking (an ambusher not yet up): up whatever it touches, along to the
/// nearer wall (within `LURK_LOOK` either way; neither, either way) to go
/// up to a ceiling (its steering: across, up).
fn lurk(sim: &SimWorld, id: u64, tick: u64, m: &mut HunterMind, pos: Vec2) -> (f32, f32) {
    if tick >= m.wander_until {
        let wall = |dir: f32| (1..LURK_LOOK / 4).map(|i| i as f32 * 4.0).find(|&d| sim.world.is_solid(platypus_sim::CellPos::from_world(pos.x + dir * d, pos.y)));
        let dir = match (wall(-1.0), wall(1.0)) {
            (Some(l), Some(r)) => if l < r { -1.0 } else { 1.0 },
            (Some(_), None) => -1.0,
            (None, Some(_)) => 1.0,
            (None, None) => if unit(sim, id, 0x1A) < 0.5 { -1.0 } else { 1.0 },
        };
        m.wander = Vec2::new(dir, 1.0);
        m.wander_until = tick + ticks(2.0 + 2.0 * unit(sim, id, 0x1B));
    }
    (m.wander.x, 1.0)
}

/// How far either way a lurker looks for a wall to go up (cells).
const LURK_LOOK: i32 = 300;

/// Keeping between `near` and `far` across.
fn range(d: Vec2, near: f32, far: f32) -> f32 {
    let dist = d.x.abs();
    if dist < near {
        -d.x.signum()
    } else if dist > far {
        d.x.signum()
    } else {
        0.0
    }
}

/// Flitting about in its band over the ground (and back toward its place,
/// strayed past half its leash).
#[allow(clippy::too_many_arguments)]
/// A swooper near what it hunts: round it on an orbit of its own (which
/// way round, how fast: its own), bobbing, out about the middle of its
/// hover band, and jinking: a kick sideways every so often. Steered at a
/// little over half its speed (its dives go at all of it).
fn orbit(sim: &SimWorld, id: u64, tick: u64, m: &mut HunterMind, pos: Vec2, t: Vec2, hover: (f32, f32)) -> Vec2 {
    let fixed = |salt: u64| (platypus_sim::rng::hash(&[id, salt]) % 10_000) as f32 / 10_000.0;
    let secs = tick as f32 / TICKS;
    let side = if fixed(21) < 0.5 { -1.0 } else { 1.0 };
    let a = secs * (1.3 + 0.7 * fixed(22)) * side + fixed(23) * std::f32::consts::TAU;
    let r = (hover.0 + hover.1) * 0.5 * (0.85 + 0.3 * (secs * 0.7 + fixed(24) * 6.0).sin());
    if tick >= m.wander_until {
        m.wander = Vec2::from_angle(unit(sim, id, 8) * std::f32::consts::TAU) * 22.0;
        m.wander_until = tick + ticks(0.3 + 0.35 * unit(sim, id, 9));
    }
    let goal = t + Vec2::new(a.cos() * r, (0.55 + 0.35 * a.sin().abs()) * r + (secs * 4.5 + fixed(25) * 6.0).sin() * 4.0) + m.wander;
    ((goal - pos) * 0.06).clamp_length_max(0.6)
}

fn flit(sim: &SimWorld, id: u64, tick: u64, m: &mut HunterMind, pos: Vec2, hover: (f32, f32), home: Option<Vec2>, leash: f32) -> Vec2 {
    if tick >= m.wander_until {
        m.wander = Vec2::from_angle(unit(sim, id, 8) * std::f32::consts::TAU);
        m.wander_until = tick + ticks(0.3 + 0.4 * unit(sim, id, 9));
    }
    let mut steer = m.wander;
    if let Some(h) = home
        && pos.distance(h) > leash * 0.5
    {
        steer.x = (h.x - pos.x).signum();
    }
    let h = crate::creatures::brain::critters::height(&sim.world, pos, (hover.1 as i32) * 2);
    if h < hover.0 {
        steer.y = steer.y.abs().max(0.7);
    } else if h > hover.1 {
        steer.y = -steer.y.abs().max(0.5);
    }
    steer
}
