//! Watchers: a floating eye the size of you, nerves trailing under it,
//! hanging high in the dark (it flies, held up by its code) and keeping its
//! distance (its brain: `Range`). It has to see you: it looks one way, its
//! iris there, and turns that look after you only so fast.
//!
//! - **Gaze**: its lids go wide and its sight shows, a cone of it, turning
//!   slowly after you. In it you grow heavy, then turn to stone a moment
//!   (`body::stone`: struggle, and you crack out sooner). Outrun its turn
//!   (easier near it), or put something between: rock stops it, a block you
//!   lay as well. Ice throws it back: its look resting on ice, the eye
//!   turns to stone itself, and drops.
//! - **Charge**: it winds its nerves about itself (the tell: where it will
//!   go shows, its first bounce too), then shoots off, a ball, bouncing off
//!   rock as a ball does. Struck, it's batted off the way the blow went.
//!   Its bounces spent (or in a pool, or lava), it's dizzy a while, down
//!   low. It likes to follow its gaze with this, you being slow.
//! - **Spit**: it squints (the tell) and lobs a glob of blight at what it's
//!   looking at: glowing purple sludge that poisons, withers what grows,
//!   and gives itself up as a toxic mist. Out of its look, it doesn't.
//! - **Shards**: its iris splits, and a fan of it comes at you with one gap
//!   (where each will go shows, first): be in the gap, or behind something.
//!   They stick in rock, and burst a moment after (`eyefire.rs`).
//! - **Tears**: it wells up and lobs them, one after another, each at where
//!   you are as it's shed (marked on the ground): they splash, and pool.
//!   Keep moving, and it floods its own ground behind you.
//! - **Light**: a lamp near it (a torch, a glowstick) and it squints and
//!   backs off, and won't gaze; a flash (a blast, a radiant spell, a flare)
//!   or a radiant blow blinds it: its eye shut, it reels, a while, open to
//!   you.
//! - Dead, it bursts: blight.
//!
//! An elder's besides:
//! - **Eyes in the walls** (`eyes`; `wall_eye.rs`): it sheds them into the
//!   rock round you, on the sides it can't see you from (their threads show
//!   where, first). What they see, it sees; with rock between you and it,
//!   its gaze comes out of one of them. One lost and it flinches; the last
//!   of them, it reels.
//! - A second fan on the heels of the first, its gap moved (`fans`); its
//!   tears acid, more of them, the last where you're running to (`acid`).
//! - **Pupils** (`pupils`; `pupil.rs`): hurt enough, it lets two loose to
//!   circle you, shooting in turns. Strike a bolt and it goes back; one
//!   lost, it flinches.
//! - **Shut, it listens** (`listens`): blinded, it reels only a moment, then
//!   hunts by ear, its eye shut: feet running, a landing, a blow, a blast,
//!   what's shot or thrown landing: it charges at it. Stand still or creep,
//!   and it's lost you; make it hear something else, and it's off at that.

use bevy::prelude::*;
use platypus_sim::{CellPos, Kind};
use serde::Deserialize;

use super::{CustomCreature, CustomSet, frame_anchor};
use crate::camera::MainCamera;
use crate::canvas::{Canvas, CanvasSprites};
use crate::cloth::Links;
use crate::creatures::body::animation::Animator;
use crate::creatures::body::stone::{Gazed, Stony};
use crate::creatures::{Controls, Died, Harm, Kinematics, Team};
use crate::world::{ChunkLoader, SimWorld};

#[derive(Component, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Watcher {
    /// Its gaze: how wide (degrees to each side), how fast it turns (rad/s),
    /// how far it reaches (cells); in it, how long to stone (s).
    pub gaze: (f32, f32, f32),
    pub petrify: f32,
    /// Its charge: how fast (cells/s), how many bounces, what it does.
    pub charge: f32,
    pub bounces: u32,
    pub charge_hit: f32,
    /// Every this many spits, instead a cloud (a spell: `cloud`) lobbed at
    /// you, that lingers (0: none).
    pub cloud_every: u32,
    pub cloud: String,
    /// Fans of shards it shoots, one on the other, and what a shard does.
    pub fans: u32,
    pub shard_hit: f32,
    /// Tears it sheds at a time, what one does, how big; acid (or blight).
    pub tears: u32,
    pub tear_hit: f32,
    pub tear_size: f32,
    pub acid: bool,
    /// Eyes it sets in the walls round you, at most (0: none).
    pub eyes: u32,
    /// Pupils it lets loose, hurt (0: none).
    pub pupils: u32,
    /// Blinded, it hunts by ear this long (s; 0: it only reels).
    pub listens: f32,
    /// Its iris, at its pupil (darker out to its rim).
    pub iris: (u8, u8, u8),
    /// Only this of its shots (`fan`, `weep`, `loose`, `spit`): a scenario's.
    #[serde(skip)]
    pub only: String,
    #[serde(skip)]
    doing: Doing,
    /// Drawn this many times its picture's size (its creature file's
    /// `scale`): its iris, its pupil, its nerves with it.
    #[serde(skip)]
    scale: f32,
    /// Bounces left in this charge; struck out of it (`batted`); how long
    /// till it can hit again.
    #[serde(skip)]
    left: u32,
    #[serde(skip)]
    batted: bool,
    #[serde(skip)]
    again: f32,
    /// A blow that struck it this tick, the way it went.
    #[serde(skip)]
    struck: Option<Vec2>,
    /// Where it last saw what it's after.
    #[serde(skip)]
    seen: Vec2,
    /// Its gaze's rays: how far each goes, whether it ends on ice.
    #[serde(skip)]
    rays: Vec<(f32, bool)>,
    /// How fast it goes, charging; how high it holds, busy.
    #[serde(skip)]
    go: Vec2,
    #[serde(skip)]
    hold: f32,
    /// Where its charge will take it.
    #[serde(skip)]
    path: Vec<Vec2>,
    /// Spits since its last cloud.
    #[serde(skip)]
    spits: u32,
    /// Which of its shots is next (`SHOTS`), and which way its next gap is.
    #[serde(skip)]
    shot: usize,
    #[serde(skip)]
    gap: i32,
    /// Its pupils out.
    #[serde(skip)]
    loose: usize,
    /// Its waits: its shots, gaze, charge, wall eyes, pupils.
    #[serde(skip)]
    ready: [f32; 5],
    /// Its eyes in the walls: how many there are; where it's setting them
    /// (each, and the way out of the rock); the one its gaze comes out of.
    #[serde(skip)]
    set: usize,
    #[serde(skip)]
    spots: Vec<(Vec2, Vec2)>,
    #[serde(skip)]
    via: Option<Entity>,
    /// Its gaze: from where, along what, how far, from how far out.
    #[serde(skip)]
    beam: (Vec2, Vec2, f32, f32),
    /// Hunting by ear this long yet; what it's just heard; the last of it
    /// (where, how long ago).
    #[serde(skip)]
    hunts: f32,
    #[serde(skip)]
    heard: Option<Vec2>,
    #[serde(skip)]
    ping: (Vec2, f32),
    /// Its eye's middle (the world), and where its iris looks (from it).
    #[serde(skip)]
    eye: Vec2,
    #[serde(skip)]
    look: Vec2,
    /// How open its lids are (1 wide, 0 shut), for its iris.
    #[serde(skip)]
    lids: f32,
    /// The way it looks (or shoots along).
    #[serde(skip)]
    aim: Vec2,
    /// Blinded for this long more; squinting from a lamp near.
    #[serde(skip)]
    blind: f32,
    #[serde(skip)]
    glare: Option<Vec2>,
    /// Its next blink, and a blink under way.
    #[serde(skip)]
    blink: (f32, f32),
    #[serde(skip)]
    nerves: Vec<Links>,
    #[serde(skip)]
    clock: f32,
    #[serde(skip)]
    started: bool,
}

impl Default for Watcher {
    fn default() -> Self {
        Watcher {
            gaze: (12.0, 0.55, 210.0),
            petrify: 1.0,
            charge: 235.0,
            bounces: 4,
            charge_hit: 14.0,
            cloud_every: 0,
            cloud: String::new(),
            fans: 1,
            shard_hit: 8.0,
            tears: 3,
            tear_hit: 8.0,
            tear_size: 1.0,
            acid: false,
            eyes: 0,
            pupils: 0,
            only: String::new(),
            listens: 0.0,
            iris: (210, 150, 40),
            doing: Doing::Hover,
            scale: 1.0,
            left: 0,
            batted: false,
            again: 0.0,
            struck: None,
            seen: Vec2::ZERO,
            rays: Vec::new(),
            go: Vec2::ZERO,
            hold: 0.0,
            path: Vec::new(),
            spits: 0,
            shot: 0,
            gap: 1,
            loose: 0,
            ready: [0.0; 5],
            set: 0,
            spots: Vec::new(),
            via: None,
            beam: (Vec2::ZERO, Vec2::X, 0.0, 0.0),
            hunts: 0.0,
            heard: None,
            ping: (Vec2::ZERO, 9.0),
            eye: Vec2::ZERO,
            look: Vec2::ZERO,
            lids: 0.0,
            aim: Vec2::ZERO,
            blind: 0.0,
            glare: None,
            blink: (0.0, 0.0),
            nerves: Vec::new(),
            clock: 0.0,
            started: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Doing {
    /// Hovering, keeping its distance, watching.
    #[default]
    Hover,
    /// Squinting to spit (the tell).
    Spit(f32),
    /// Its gaze: opening (harmless: the tell), then on.
    Gaze(f32),
    /// Winding itself up to charge (the tell).
    Curl(f32),
    /// Shooting off, a ball.
    Roll(f32),
    /// Its charge spent: this long yet.
    Dizzy(f32),
    /// Setting its eyes in the walls: threads to where they'll be, then
    /// they're there.
    Sow(f32),
    /// Its eye shut, listening.
    Listen(f32),
    /// Its iris splitting (the tell: where each shard goes shows), then its
    /// fans, one after another.
    Fan(f32),
    /// Welling up (the tell), then shedding tears, one after another.
    Weep(f32),
    /// Straining (the tell), then its pupils are loose.
    Loose(f32),
}

impl CustomCreature for Watcher {
    const NAME: &'static str = "watcher";

    fn build(app: &mut App) {
        app.init_resource::<WatcherCanvas>()
            .init_resource::<GazeCanvas>()
            .init_resource::<super::eyefire::EyeShots>()
            .init_resource::<super::eyefire::EyeShotsCanvas>()
            .add_systems(FixedUpdate, (dazzle, hark, think, super::eyefire::fly).chain().in_set(CustomSet::Think))
            .add_systems(FixedUpdate, burst.in_set(crate::world::TickSet::Bodies))
            .add_systems(Update, (draw, draw_gaze, super::eyefire::draw));
    }
}

impl Watcher {
    /// What it's doing, in a word (a scenario's log).
    pub fn doing(&self) -> &'static str {
        if self.blind > 0.0 {
            return "blind";
        }
        match self.doing {
            Doing::Hover if self.glare.is_some() => "glare",
            Doing::Hover => "hover",
            Doing::Spit(_) => "spit",
            Doing::Gaze(t) if t < OPENS => "opening",
            Doing::Gaze(_) => "gaze",
            Doing::Curl(_) => "curl",
            Doing::Roll(_) => "roll",
            Doing::Dizzy(_) => "dizzy",
            Doing::Sow(_) => "sow",
            Doing::Listen(_) => "listen",
            Doing::Fan(_) => "fan",
            Doing::Weep(_) => "weep",
            Doing::Loose(_) => "loose",
        }
    }

    /// Whether it can't see (its eyes in the walls no more than it).
    pub fn sightless(&self) -> bool {
        self.blind > 0.0 || self.hunts > 0.0
    }

    /// How many pupils it has loose.
    pub fn loose(&self) -> usize {
        self.loose
    }

    /// The way through the fan it's about to shoot, from its eye (a
    /// scenario stands in it).
    pub fn way_through(&self) -> Option<(Vec2, Vec2)> {
        let (_, gap) = self.volley().filter(|_| !matches!(self.doing, Doing::Fan(t) if t < FAN_TELL - FAN_LOCK))?;
        Some((self.eye, Vec2::from_angle(gap as f32 * FAN.1).rotate(self.aim)))
    }

    /// The fan it's about to shoot: how far it's on (0..1), and which of its
    /// slots is the gap (from its middle).
    fn volley(&self) -> Option<(f32, i32)> {
        let Doing::Fan(t) = self.doing else { return None };
        // (The first: a slot to a side of you. The next: back where you
        // were.)
        if t < FAN_TELL {
            Some((t / FAN_TELL, self.gap))
        } else {
            let n = ((t - FAN_TELL) / FAN_NEXT) as u32 + 1;
            let left = FAN_TELL + n as f32 * FAN_NEXT - t;
            (n < self.fans && left <= FAN_SHOWS).then(|| (1.0 - left / FAN_SHOWS, if n % 2 == 1 { 0 } else { self.gap }))
        }
    }

    /// How many eyes it has in the walls, and whether its gaze is one's.
    pub fn walls(&self) -> (usize, bool) {
        (self.set, self.via.is_some())
    }
}

const DT: f32 = (1.0 / crate::world::TICK_HZ) as f32;
const SPIT_I: usize = 0;
const GAZE_I: usize = 1;
const ROLL_I: usize = 2;
const SOW_I: usize = 3;
const LOOSE_I: usize = 4;
/// Hunting what's this near (cells).
const AGGRO: f32 = 330.0;
/// Bobbing this much as it floats (cells; `float_height`).
const BOB: f32 = 3.0;
/// Listening, it hangs this high: in reach.
const LISTENS_AT: f32 = 30.0;
/// Its eye's white (cells across, half), its iris and pupil.
const WHITE: f32 = 14.5;
const IRIS: f32 = 6.0;
const PUPIL: f32 = 2.6;
/// The spit: squinting this long; at what's this near; then it waits.
const SPIT: f32 = 0.35;
const SPIT_RANGE: f32 = 260.0;
const SPIT_EVERY: f32 = 2.8;
/// Its shots, in turn (one that can't be, the next), and how long it waits
/// after each (s).
const SHOTS: [&str; 4] = ["fan", "weep", "spit", "weep"];
const FAN_EVERY: f32 = 3.0;
const WEEP_EVERY: f32 = 3.2;
/// A fan: this many slots, this far apart (rad), one of them its gap; its
/// tell, it following you till this long before; the next this long after;
/// at what's from this near to this far.
const FAN: (i32, f32) = (7, 0.19);
const FAN_TELL: f32 = 0.95;
const FAN_LOCK: f32 = 0.5;
const FAN_NEXT: f32 = 1.2;
/// (The next's lines show only this long before it: the first is by you.)
const FAN_SHOWS: f32 = 0.65;
/// (Nearer, its gap's too narrow to stand in.)
const FAN_RANGE: (f32, f32) = (70.0, 220.0);
/// Its gap's never further to run to than this (cells, along the ground).
const GAP_RUN: f32 = 46.0;
/// And always wide enough for one of this size to stand in (you, and a
/// shard's breadth).
const GAP_FITS: Vec2 = Vec2::new(14.0, 32.0);
/// Its tears: welling this long, one shed this often; an elder's last, this
/// share of where you'll have run to; at what's this near.
const WELLS: f32 = 0.55;
const SHEDS: f32 = 0.32;
const LEADS: f32 = 0.8;
const WEEP_RANGE: f32 = 260.0;
/// Its pupils: it strains this long, and they're loose; once it's down to
/// this share of its health; more, this long after the last is gone.
const LOOSES: f32 = 0.9;
const HURT: f32 = 0.6;
const LOOSE_EVERY: f32 = 16.0;
/// Looking about it turns after you this fast (rad/s); it sees what's this
/// near its look (rad).
const LOOKS: f32 = 1.5;
const SIGHT: f32 = 0.38;
/// The gaze: opening this long, then on this long; at what's from this near
/// to its reach; then it waits. Stone, you're stone this long; it, by ice,
/// in this long, for this long.
const OPENS: f32 = 0.65;
const GAZE: f32 = 3.4;
const GAZE_NEAR: f32 = 24.0;
const GAZE_EVERY: f32 = 7.5;
const STONE: f32 = 1.4;
const SELF_STONE: (f32, f32) = (0.6, 3.2);
/// (A ray of it every so often, in degrees; its middle, this near its look,
/// more than half on ice: it's thrown back.)
const RAY: f32 = 1.0;
const MIDDLE: f32 = 5.0;
/// The charge: winding up this long, following you till this long before
/// it's off; at what's from this near to this far; at most this long; then
/// it's dizzy this long (batted, that long), and waits.
const CURL: f32 = 0.8;
const LOCK: f32 = 0.35;
const ROLL_RANGE: (f32, f32) = (26.0, 230.0);
const ROLL: f32 = 3.2;
const DIZZY: (f32, f32) = (1.3, 2.4);
const ROLL_EVERY: f32 = 6.5;
/// (It falls as it goes, this much (cells/s²).)
const DROP: f32 = 210.0;
/// (Hitting what it hits only this often; a blow from this near bats it.)
const ROLL_AGAIN: f32 = 0.6;
const BAT: f32 = 55.0;
/// A lamp this near (cells) and this bright (not a spell in flight: its own
/// spit glows) and it squints and backs off; a
/// flash this near and this bright blinds it this long; a radiant blow,
/// this long.
const GLARE: (f32, f32) = (46.0, 0.3);
const FLASH: (f32, f32, f32) = (90.0, 1.0, 2.6);
const RADIANT_BLIND: f32 = 3.2;
/// Its eyes in the walls: setting them this long (threads out for the first
/// of it); each within this of who it's after, no nearer than that, and as
/// far from the next; its gaze out of one reaches this far; more, this long
/// after the last is gone. One lost, it flinches this long; the last, that.
const SOW: (f32, f32) = (1.1, 0.7);
const SOW_AT: (f32, f32, f32) = (150.0, 40.0, 60.0);
const VIA: f32 = 170.0;
const SOW_EVERY: f32 = 14.0;
const LOSES: (f32, f32) = (0.7, 2.6);
/// Hunting by ear: it reels this long first; hears feet, a landing, a blow
/// this far off (cells); winds up this long to charge at it, this many
/// bounces; dizzy this long after.
const REELS: f32 = 1.3;
const HEARS: f32 = 300.0;
const EAR_CURL: f32 = 0.55;
const EAR_BOUNCES: u32 = 1;
const EAR_DIZZY: f32 = 1.9;
/// Feet slower than this (cells/s), or crouched, it doesn't hear.
const QUIET: f32 = 55.0;

pub(super) fn solid(sim: &SimWorld, p: Vec2) -> bool {
    sim.world.get(CellPos::from_world(p.x, p.y)).is_some_and(|c| !c.is_air() && matches!(sim.world.materials().phys(c.material).kind, Kind::Static | Kind::Powder))
}

pub(super) fn clear(sim: &SimWorld, a: Vec2, b: Vec2) -> bool {
    let n = (a.distance(b) / 2.0).ceil() as i32;
    (1..n).all(|i| !solid(sim, a.lerp(b, i as f32 / n as f32)))
}

/// Whether nothing solid's between (`clear`, over a `SimWorld` borrowed for
/// writing).
pub(super) fn sees_through(sim: &SimWorld, a: Vec2, b: Vec2) -> bool {
    clear(sim, a, b)
}

/// Where a line from `from` along `dir` first meets rock, within `reach`.
pub(super) fn trace(sim: &SimWorld, from: Vec2, dir: Vec2, reach: f32) -> Vec2 {
    let mut d = 0.0;
    while d < reach {
        let p = from + dir * d;
        if solid(sim, p) {
            return p;
        }
        d += 1.0;
    }
    from + dir * reach
}

/// The way `dir`, going from `at` (a ball `half` across each way), bounces
/// off what's there, if anything.
fn bounce(sim: &SimWorld, at: Vec2, half: Vec2, dir: Vec2) -> Option<Vec2> {
    let hit = |d: Vec2, side: Vec2| (-1..=1).any(|i| solid(sim, at + d + side * i as f32 * 0.7));
    let x = dir.x != 0.0 && hit(Vec2::X * (half.x + 1.5) * dir.x.signum(), Vec2::Y * half.y);
    let y = dir.y != 0.0 && hit(Vec2::Y * (half.y + 1.5) * dir.y.signum(), Vec2::X * half.x);
    if !x && !y {
        return None;
    }
    let mut d = Vec2::new(if x { -dir.x } else { dir.x }, if y { -dir.y } else { dir.y });
    // (Never skidding along the ground.)
    if d.y.abs() < 0.22 {
        d.y = 0.22 * if y { d.y.signum() } else { 1.0 };
    }
    Some(d.normalize_or(-dir))
}

/// Where a charge from `at` along `dir` goes: to its first bounce, and a
/// way on from there (falling, as a ball does).
fn foresee(sim: &SimWorld, at: Vec2, half: Vec2, dir: Vec2, speed: f32) -> Vec<Vec2> {
    let (mut p, mut v, mut left, mut path, mut bounced) = (at, dir * speed, 1.6, vec![at], false);
    while left > 0.0 {
        if let Some(n) = bounce(sim, p, half, v) {
            if bounced {
                break;
            }
            (v, left, bounced) = (n * speed, 0.35, true);
        }
        v.y -= DROP * DT;
        p += v * DT;
        left -= DT;
        path.push(p);
    }
    path
}

/// How far along the ground (level with `tp`) it is from `tp` to a fan's
/// `gap`, shot from `eye` along `aim`.
fn gap_run(eye: Vec2, aim: Vec2, tp: Vec2, gap: i32) -> f32 {
    let way = Vec2::from_angle(gap as f32 * FAN.1).rotate(aim);
    // (Level with it, or over its head: up or down to it, not along.)
    if way.y > -0.12 {
        return if (tp.y - eye.y).abs() < 20.0 { eye.distance(tp) * FAN.1 } else { f32::MAX };
    }
    let along = (tp.y - eye.y) / way.y;
    // (Near it, or slantwise, it's too narrow to stand in.)
    if along * FAN.1 * 2.0 < GAP_FITS.x * way.y.abs() + GAP_FITS.y * way.x.abs() {
        return f32::MAX;
    }
    (eye.x + way.x * along - tp.x).abs()
}

/// How far round from `a` to `b` (rad, -π..π).
fn round(a: Vec2, b: Vec2) -> f32 {
    a.angle_to(b)
}

/// Floating as a Terraria eye does: mostly high, out of reach (it shoots
/// from up there), and now and then sweeping down within it, beside you,
/// a while (to bite; to be hit), then up again. Its height over the ground
/// now (cells) and whether it's coming down or down (to close in on you
/// sideways). `seed` (0..1) staggers one from another.
pub(super) fn float_height(clock: f32, seed: f32) -> (f32, bool) {
    let period = FLOAT_PERIOD + FLOAT_PERIOD * 0.35 * seed;
    let t = (clock + seed * 31.0).rem_euclid(period);
    // (Down for the last stretch of its round, eased in and out.)
    let into = t - (period - FLOAT_DOWN);
    let ease = |x: f32| x.clamp(0.0, 1.0) * x.clamp(0.0, 1.0) * (3.0 - 2.0 * x.clamp(0.0, 1.0));
    let down = ease(into / FLOAT_EASE).min(ease((FLOAT_DOWN - into) / FLOAT_EASE));
    (FLOAT_HIGH + (FLOAT_LOW - FLOAT_HIGH) * down, into > 0.0 && into < FLOAT_DOWN - FLOAT_EASE)
}

/// Its float (`float_height`): up this high, down this low (cells over the
/// ground), round every so often (s, and up to a third longer), down this
/// long of it, easing this long each way; down, this far to your side.
const FLOAT_HIGH: f32 = 74.0;
const FLOAT_LOW: f32 = 14.0;
const FLOAT_PERIOD: f32 = 9.0;
const FLOAT_DOWN: f32 = 4.2;
const FLOAT_EASE: f32 = 0.9;
pub(super) const FLOAT_BESIDE: f32 = 24.0;

/// A creature's stagger for its float, from its entity.
pub(super) fn float_seed(e: Entity) -> f32 {
    (e.to_bits() % 97) as f32 / 97.0
}

pub(super) fn ground(sim: &SimWorld, at: Vec2, reach: i32) -> Option<f32> {
    (0..reach).map(|n| at - Vec2::Y * n as f32).find(|&p| solid(sim, p - Vec2::Y)).map(|p| p.y.floor())
}

fn sparkle() -> crate::magic::runes::Emitter {
    crate::magic::runes::Emitter {
        count: 0.0,
        life: (0.15, 0.4),
        colors: vec![(250, 230, 255), (200, 120, 255), (120, 40, 180)],
        speed: 90.0,
        spread: 1.2,
        gravity: 0.0,
        drag: 3.0,
        size: 1.2,
        jitter: 0.0,
        glow: true,
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) fn think(
    mut commands: Commands,
    sim: Res<SimWorld>,
    book: Res<crate::magic::Spellbook>,
    mut q: Query<(Entity, &mut Watcher, &mut Kinematics, &mut Controls, &mut Animator, Option<&Stony>, &crate::creatures::Health)>,
    hunted: Query<(Entity, &Kinematics, &Team, Option<&Stony>, Option<&crate::combat::Invulnerable>), Without<Watcher>>,
    lamps: Query<(&GlobalTransform, &crate::light::LightSource), (Without<crate::magic::Spell>, Without<super::wall_eye::WallEye>, Without<super::pupil::Pupil>)>,
    (walls, pupils, mut shots): (Query<(Entity, &super::wall_eye::WallEye, &crate::creatures::Health)>, Query<(&super::pupil::Pupil, &crate::creatures::Health)>, ResMut<super::eyefire::EyeShots>),
    (mut hits, mut casts, mut sounds, mut gazed): (MessageWriter<crate::combat::Hit>, MessageWriter<crate::magic::CastRequest>, MessageWriter<crate::sound::PlaySound>, MessageWriter<Gazed>),
    (mut sparks, mut trauma): (ResMut<crate::vfx::Sparks>, ResMut<crate::fx::Trauma>),
) {
    let lamps: Vec<(Vec2, f32)> = lamps.iter().map(|(t, l)| (t.translation().truncate(), l.color.iter().copied().fold(0.0f32, f32::max))).filter(|(_, b)| *b >= GLARE.1).collect();
    let ice = |p: Vec2| sim.world.get(CellPos::from_world(p.x, p.y)).is_some_and(|c| sim.world.materials().def(c.material).optics.as_ref().is_some_and(|o| o.mirror));
    for (e, mut o, mut k, mut c, mut anim, stony, health) in &mut q {
        let (pos, half) = (k.body.pos, k.body.half);
        o.eye = frame_anchor(&anim, &k, "eye", "").unwrap_or(pos);
        let eye = o.eye;
        let link = 2.6 * anim.def.scale;
        if !o.started {
            o.started = true;
            o.scale = anim.def.scale;
            o.ready = [1.2, 4.5, 6.0, 1.2, 1.0];
            o.nerves = vec![Links::new(6, link), Links::new(8, link), Links::new(6, link)];
            o.blink = (3.0, 0.0);
            o.lids = 1.0;
            o.aim = Vec2::NEG_Y;
        }
        let (white, iris) = (WHITE * o.scale, IRIS * o.scale);
        // Its nerves trailing under it.
        let hang = |o: &mut Watcher| {
            for (i, l) in o.nerves.iter_mut().enumerate() {
                let x = (i as f32 - 1.0) * 6.0 * o.scale;
                l.swing(eye + Vec2::new(x, -white + 1.5 + (i == 1) as u8 as f32 * -0.5), 300.0);
            }
        };
        // Stone itself (its gaze thrown back): it drops, staring.
        if stony.is_some_and(|s| s.stone()) {
            if o.doing != Doing::Hover {
                o.doing = Doing::Hover;
                o.ready = [2.0, GAZE_EVERY, 1.5, o.ready[SOW_I], o.ready[LOOSE_I]];
            }
            if anim.force.as_deref() != Some("idle") {
                anim.play("idle");
            }
            (c.0.move_x, c.0.move_y, o.lids) = (0.0, 0.0, 1.0);
            hang(&mut o);
            continue;
        }
        o.clock += DT;
        for r in o.ready.iter_mut() {
            *r -= DT;
        }
        o.again -= DT;
        let struck = o.struck.take();
        // Blinded (`dazzle`): what it was doing's over.
        if o.blind > 0.0 && !matches!(o.doing, Doing::Hover | Doing::Dizzy(_)) {
            o.doing = Doing::Hover;
        }
        o.blind = (o.blind - DT).max(0.0);
        o.ping.1 += DT;
        // Its eyes in the walls: one lost, it flinches; the last, it reels.
        let mine: Vec<(Entity, &super::wall_eye::WallEye)> = walls.iter().filter(|(_, w, h)| w.of == Some(e) && h.hp > 0.0).map(|(we, w, _)| (we, w)).collect();
        if mine.len() < o.set && !matches!(o.doing, Doing::Roll(_)) {
            let last = mine.is_empty();
            sounds.write(crate::sound::PlaySound::at("groan", eye).pitch(if last { 1.3 } else { 1.8 }).volume(if last { 1.0 } else { 0.7 }));
            let long = if last { LOSES.1 } else { LOSES.0 };
            o.doing = Doing::Dizzy(if let Doing::Dizzy(t) = o.doing { t.max(long) } else { long });
            if last {
                o.ready[SOW_I] = SOW_EVERY;
            }
        }
        o.set = mine.len();
        // Its pupils: one lost, it flinches.
        let loose = pupils.iter().filter(|(p, h)| p.of == Some(e) && h.hp > 0.0).count();
        if loose < o.loose && !matches!(o.doing, Doing::Roll(_)) {
            sounds.write(crate::sound::PlaySound::at("groan", eye).pitch(1.7).volume(0.9));
            o.doing = Doing::Dizzy(if let Doing::Dizzy(t) = o.doing { t.max(LOSES.0) } else { LOSES.0 });
            if loose == 0 {
                o.ready[LOOSE_I] = LOOSE_EVERY;
            }
        }
        o.loose = loose;
        let heard = o.heard.take();
        if o.hunts > 0.0 && o.blind <= 0.0 {
            o.hunts -= DT;
            // Awake again: its eye opens.
            if o.hunts <= 0.0 {
                o.hunts = 0.0;
                sounds.write(crate::sound::PlaySound::at("cast", eye).pitch(0.5).volume(0.8));
                o.ready[GAZE_I] = o.ready[GAZE_I].max(1.2);
            } else if matches!(o.doing, Doing::Hover) {
                o.doing = Doing::Listen(0.0);
            }
        }
        let shut = o.hunts > 0.0;
        // A lamp near: it squints, backs off from it, won't gaze.
        o.glare = lamps.iter().filter(|(at, _)| at.distance(eye) < GLARE.0).map(|(at, _)| *at).next();
        let target = hunted
            .iter()
            .filter(|(_, tk, t, ..)| t.hunted() && tk.body.pos.distance(pos) < AGGRO)
            .min_by(|a, b| a.1.body.pos.distance(pos).total_cmp(&b.1.body.pos.distance(pos)))
            .map(|(e, tk, _, st, _)| (e, tk.body.pos, st.is_some_and(|s| s.stone()), st.map_or(0.0, |s| s.load)));
        // It looks where it last saw them, turning only so fast.
        // (Or one of its eyes in the walls sees them.)
        let sees = !shut && target.is_some_and(|(_, tp, ..)| clear(&sim, eye, tp));
        let through = mine.iter().filter_map(|(we, w)| w.sees.map(|p| (*we, w, p.distance(w.home)))).min_by(|a, b| a.2.total_cmp(&b.2));
        if let Some((_, tp, ..)) = target.filter(|_| sees || !shut && through.is_some()) {
            o.seen = tp;
        }
        // (By ear: where it last heard something; not once it's set.)
        if let Some(at) = heard.filter(|_| shut) {
            o.ping = (at, 0.0);
            if !matches!(o.doing, Doing::Curl(t) if t >= CURL - LOCK) {
                o.seen = at;
            }
        }
        let turn = match o.doing {
            Doing::Gaze(_) => o.gaze.1,
            Doing::Curl(t) if t < CURL - LOCK => if shut { 14.0 } else { 6.0 },
            Doing::Listen(_) => 0.0,
            // (Its fan follows you, then it's set.)
            Doing::Fan(t) => if t < FAN_TELL - FAN_LOCK { 5.0 } else { 0.0 },
            Doing::Hover | Doing::Spit(_) | Doing::Weep(_) | Doing::Loose(_) if o.blind <= 0.0 => LOOKS,
            _ => 0.0,
        };
        if (target.is_some() || shut) && turn > 0.0 {
            let by = round(o.aim, (o.seen - eye).normalize_or(o.aim)).clamp(-turn * DT, turn * DT);
            o.aim = Vec2::from_angle(by).rotate(o.aim).normalize_or(Vec2::NEG_Y);
        }
        let ahead = target.is_some_and(|(_, tp, ..)| round(o.aim, tp - eye).abs() < SIGHT);
        // Its iris there (or wandering, with no one to watch).
        let want = if target.is_some() && o.blind <= 0.0 { o.aim * (white - iris - 1.5) } else { Vec2::new((o.clock * 0.7).sin(), (o.clock * 0.53).cos() * 0.6) * (white - iris - 3.0) };
        o.look = o.look.lerp(want, 1.0 - (-DT * 14.0f32).exp());
        // Blinking now and then.
        o.blink.0 -= DT;
        if o.blink.0 <= 0.0 {
            o.blink = (3.0 + (o.clock * 7.3).sin().abs() * 3.0, 0.14);
        }
        o.blink.1 = (o.blink.1 - DT).max(0.0);
        o.rays.clear();
        let mut next = o.doing;
        match o.doing {
            Doing::Hover if o.blind > 0.0 => {}
            Doing::Hover => {
                if let Some((_, tp, stone, load)) = target.filter(|_| sees && ahead) {
                    let dist = tp.distance(eye);
                    // (You slow, or stone: it comes for you.)
                    let wait = if stone || load > 0.5 { 3.5 } else { 0.0 };
                    // (Its next shot, or the one after, if that can't be.)
                    let can = |s: &str| match s {
                        "fan" => o.fans > 0 && (FAN_RANGE.0..FAN_RANGE.1).contains(&dist),
                        "weep" => o.tears > 0 && dist < WEEP_RANGE,
                        _ => dist < SPIT_RANGE,
                    };
                    let shot = (0..SHOTS.len()).map(|i| (o.shot + i) % SHOTS.len()).find(|&i| can(SHOTS[i]) && (o.only.is_empty() || o.only == SHOTS[i]));
                    if !o.only.is_empty() {
                        (o.ready[ROLL_I], o.ready[GAZE_I], o.ready[SOW_I]) = (9.0, 9.0, 9.0);
                    }
                    if o.pupils > 0 && o.loose == 0 && o.ready[LOOSE_I] <= 0.0 && (health.hp < health.max * HURT || o.only == "loose") {
                        sounds.write(crate::sound::PlaySound::at("groan", eye).pitch(0.6).volume(1.0));
                        next = Doing::Loose(0.0);
                    } else if o.glare.is_none() && o.ready[ROLL_I] <= wait && (ROLL_RANGE.0..ROLL_RANGE.1).contains(&dist) {
                        sounds.write(crate::sound::PlaySound::at("silk", eye).pitch(0.5).volume(0.9));
                        next = Doing::Curl(0.0);
                    } else if o.glare.is_none() && o.ready[GAZE_I] <= 0.0 && (GAZE_NEAR..o.gaze.2 * 0.9).contains(&dist) {
                        sounds.write(crate::sound::PlaySound::at("cast", eye).pitch(0.35).volume(0.9));
                        next = Doing::Gaze(0.0);
                    } else if let Some(i) = shot.filter(|_| o.ready[SPIT_I] <= 0.0) {
                        o.shot = (i + 1) % SHOTS.len();
                        next = match SHOTS[i] {
                            "fan" => {
                                sounds.write(crate::sound::PlaySound::at("frost_set", eye).pitch(0.7).volume(1.0));
                                o.gap = -o.gap;
                                Doing::Fan(0.0)
                            }
                            "weep" => {
                                sounds.write(crate::sound::PlaySound::at("pour", eye).pitch(0.45).volume(0.9));
                                Doing::Weep(0.0)
                            }
                            _ => {
                                sounds.write(crate::sound::PlaySound::at("pour", eye).pitch(0.7).volume(0.7));
                                Doing::Spit(0.0)
                            }
                        };
                    }
                }
                // Its eyes set in the walls round them, once it's seen them.
                if !matches!(next, Doing::Curl(_) | Doing::Loose(_))
                    && o.eyes > 0
                    && o.loose == 0
                    && mine.is_empty()
                    && o.ready[SOW_I] <= 0.0
                    && let Some((_, tp, ..)) = target.filter(|_| sees)
                {
                    o.spots = spots(&sim, eye, tp, o.eyes as usize);
                    if o.spots.is_empty() {
                        o.ready[SOW_I] = 3.0;
                    } else {
                        sounds.write(crate::sound::PlaySound::at("groan", eye).pitch(0.8).volume(0.9));
                        next = Doing::Sow(0.0);
                    }
                }
                // Rock between: its gaze, out of one of them.
                if next == Doing::Hover
                    && !sees
                    && o.glare.is_none()
                    && o.ready[GAZE_I] <= 4.0
                    && let Some((we, w, _)) = through
                {
                    sounds.write(crate::sound::PlaySound::at("cast", w.home).pitch(0.45).volume(0.9));
                    (o.via, o.beam) = (Some(we), (w.home, w.look, VIA, 5.0));
                    next = Doing::Gaze(0.0);
                }
            }
            Doing::Sow(t) => {
                if t < SOW.1 && t + DT >= SOW.1 {
                    for &(at, out) in &o.spots {
                        let eye = super::wall_eye::WallEye::new(e, at, out);
                        crate::creatures::def::spawn_creature(&mut commands, "wall_eye", at - Vec2::Y * 4.5, move |we| {
                            we.insert(eye);
                        });
                        sounds.write(crate::sound::PlaySound::at("spit", at).pitch(1.2).volume(0.7));
                        sparks.emit(&sparkle(), 10, at, out, Vec2::ZERO);
                    }
                }
                next = if t + DT >= SOW.0 {
                    o.ready[SOW_I] = SOW_EVERY;
                    Doing::Hover
                } else {
                    Doing::Sow(t + DT)
                };
            }
            Doing::Listen(t) => {
                // Something heard: at it.
                next = if !shut {
                    Doing::Hover
                } else if let Some(at) = heard.filter(|_| t > 0.3) {
                    sounds.write(crate::sound::PlaySound::at("silk", eye).pitch(0.6).volume(1.0));
                    o.aim = (at - eye).normalize_or(o.aim);
                    Doing::Curl(CURL - EAR_CURL)
                } else {
                    Doing::Listen(t + DT)
                };
            }
            Doing::Spit(t) => {
                next = if t + DT >= SPIT {
                    // Lobbed: aimed above them by how far they are; every
                    // so often a cloud instead (an elder's), on them.
                    // (Gone out of its look, at where it last saw them.)
                    o.spits += 1;
                    let clouds = o.cloud_every > 0 && o.spits >= o.cloud_every;
                    let (spell, lob) = if clouds { (o.cloud.clone(), 0.0) } else { ("blight_spit".to_string(), 0.22) };
                    if clouds {
                        o.spits = 0;
                    }
                    if let (Some(_), Some(i)) = (target, book.spells.iter().position(|s| s.id == spell)) {
                        let to = o.seen + Vec2::Y * (o.seen.distance(eye) * lob);
                        casts.write(crate::magic::CastRequest { caster: e, spell: i, from: eye + (to - eye).normalize_or(Vec2::NEG_Y) * (white + 2.0), toward: to, alt: false });
                        sounds.write(crate::sound::PlaySound::at("spit", eye).pitch(if clouds { 0.4 } else { 0.6 }).volume(1.0));
                    }
                    o.ready[SPIT_I] = SPIT_EVERY;
                    Doing::Hover
                } else {
                    Doing::Spit(t + DT)
                };
            }
            Doing::Fan(t) => {
                // (Its gap to the side it had in mind, if they can get there
                // in time; else the other. Settled as its aim is.)
                if t < FAN_TELL - FAN_LOCK
                    && let Some((_, tp, ..)) = target
                {
                    let run = |gap: i32| gap_run(eye, o.aim, tp, gap);
                    if run(o.gap) > GAP_RUN && run(-o.gap) < run(o.gap) {
                        o.gap = -o.gap;
                    }
                }
                let volley = |t: f32| if t < FAN_TELL { 0 } else { ((t - FAN_TELL) / FAN_NEXT) as u32 + 1 };
                next = Doing::Fan(t + DT);
                if volley(t + DT) > volley(t)
                    && let Some((_, gap)) = o.volley()
                {
                    for way in super::eyefire::fan(o.aim, FAN.0, FAN.1, gap) {
                        shots.shard(e, eye + way * (white + 1.0), way, o.shard_hit, 0.8 + o.scale * 0.25);
                    }
                    sounds.write(crate::sound::PlaySound::at("frost_set", eye).pitch(1.5).volume(1.0));
                    sounds.write(crate::sound::PlaySound::at("swing_heavy", eye).pitch(1.5).volume(0.7));
                    sparks.emit(&sparkle(), 14, eye + o.aim * white, o.aim, Vec2::ZERO);
                    // (It kicks it back.)
                    k.body.vel -= o.aim * 60.0;
                    if volley(t + DT) >= o.fans {
                        o.ready[SPIT_I] = FAN_EVERY;
                        next = Doing::Hover;
                    }
                }
            }
            Doing::Weep(t) => {
                // One shed, each at where they are now (seen or not: where
                // they were seen last); an elder's last, where they're off to.
                let shed = |t: f32| if t < WELLS { 0 } else { ((t - WELLS) / SHEDS) as u32 + 1 };
                next = Doing::Weep(t + DT);
                if shed(t + DT) > shed(t) {
                    let i = shed(t + DT);
                    let run = target.and_then(|(who, ..)| hunted.get(who).ok()).map_or(0.0, |w| w.1.body.vel.x);
                    let lead = if o.acid && i == o.tears { run * super::eyefire::TEAR_FLIES * LEADS } else { 0.0 };
                    let (at, hurts, size, acid) = (o.seen + Vec2::X * lead, o.tear_hit, o.tear_size, o.acid);
                    shots.tear(&sim, e, eye - Vec2::Y * (white - 1.0), at, hurts, size, acid);
                    sounds.write(crate::sound::PlaySound::at("spit", eye).pitch(0.5 + 0.08 * i as f32).volume(0.9));
                    if i >= o.tears {
                        o.ready[SPIT_I] = WEEP_EVERY;
                        next = Doing::Hover;
                    }
                }
            }
            Doing::Loose(t) => {
                next = if t + DT >= LOOSES {
                    for i in 0..o.pupils as usize {
                        let pupil = super::pupil::Pupil::new(e, i, o.pupils as usize);
                        let at = eye + Vec2::from_angle(i as f32 / o.pupils as f32 * std::f32::consts::TAU) * (white + 5.0);
                        crate::creatures::def::spawn_creature(&mut commands, "pupil", at - Vec2::Y * 4.5, move |p| {
                            p.insert(pupil);
                        });
                        sparks.emit(&sparkle(), 14, at, at - eye, Vec2::ZERO);
                    }
                    sounds.write(crate::sound::PlaySound::at("pod_pop", eye).pitch(0.7).volume(1.0));
                    o.ready[LOOSE_I] = LOOSE_EVERY;
                    o.ready[SPIT_I] = o.ready[SPIT_I].max(1.5);
                    Doing::Hover
                } else {
                    Doing::Loose(t + DT)
                };
            }
            Doing::Gaze(t) => {
                // Its rays, each to the rock it meets.
                // (Its own, or an eye's in the walls: from there, turning
                // after them as slowly.)
                if let Some(we) = o.via {
                    if let Some((_, w)) = mine.iter().find(|m| m.0 == we) {
                        let by = round(o.beam.1, (o.seen - w.home).normalize_or(o.beam.1)).clamp(-o.gaze.1 * DT, o.gaze.1 * DT);
                        o.beam.1 = Vec2::from_angle(by).rotate(o.beam.1).normalize_or(w.out);
                    } else {
                        o.via = None;
                    }
                } else {
                    o.beam = (eye, o.aim, o.gaze.2, white);
                }
                let (from, aim, reach, lip) = o.beam;
                let wide = o.gaze.0;
                let n = (wide / RAY) as i32;
                let (mut on_ice, mut middle) = (0, 0);
                for i in -n..=n {
                    let dir = Vec2::from_angle((i as f32 * RAY).to_radians()).rotate(aim);
                    let end = trace(&sim, from + dir * lip, dir, reach - lip);
                    let (long, iced) = (end.distance(from), ice(end));
                    if (i as f32 * RAY).abs() <= MIDDLE {
                        middle += 1;
                        on_ice += iced as i32;
                    }
                    o.rays.push((long, iced));
                }
                if t >= OPENS {
                    // On ice, it meets its own eye.
                    if on_ice * 2 > middle {
                        gazed.write(Gazed { who: e, much: 1.0 / SELF_STONE.0, secs: SELF_STONE.1 });
                    }
                    for (who, tk, tt, ..) in &hunted {
                        let b = &tk.body;
                        let within = [0.0, 0.8, -0.8].iter().map(|f| b.pos + Vec2::Y * b.half.y * *f).any(|p| p.distance(from) < reach && round(aim, p - from).abs() < wide.to_radians() && clear(&sim, from + aim * lip.min(2.0), p));
                        if tt.hunted() && within {
                            gazed.write(Gazed { who, much: 1.0 / o.petrify.max(0.1), secs: STONE });
                        }
                    }
                    if ((t + DT) / 0.45) as u32 != (t / 0.45) as u32 {
                        sounds.write(crate::sound::PlaySound::at("cast", eye).pitch(0.28).volume(0.35));
                    }
                }
                let caught = target.is_some_and(|(_, _, stone, _)| stone);
                next = if t + DT >= OPENS + GAZE || o.glare.is_some() || caught {
                    o.ready[GAZE_I] = GAZE_EVERY;
                    o.via = None;
                    o.ready[SPIT_I] = o.ready[SPIT_I].max(0.8);
                    Doing::Hover
                } else {
                    Doing::Gaze(t + DT)
                };
            }
            Doing::Curl(t) => {
                o.path = foresee(&sim, pos, half, o.aim, o.charge);
                next = if t + DT >= CURL {
                    sounds.write(crate::sound::PlaySound::at("swing_heavy", eye).pitch(0.8).volume(1.0));
                    (o.left, o.batted, o.again) = (if shut { EAR_BOUNCES } else { o.bounces }, false, 0.0);
                    o.go = o.aim * o.charge;
                    Doing::Roll(0.0)
                } else {
                    Doing::Curl(t + DT)
                };
            }
            Doing::Roll(t) => {
                next = Doing::Roll(t + DT);
                o.go.y -= DROP * DT;
                // Struck: batted off the way the blow went.
                if let Some(way) = struck {
                    o.go = way * o.charge * 1.1;
                    (o.batted, o.left) = (true, 1);
                    sounds.write(crate::sound::PlaySound::at("kick", eye).pitch(1.2).volume(1.0));
                }
                // Off rock.
                if let Some(d) = bounce(&sim, pos, half, o.go) {
                    let at = pos - (d - o.go.normalize_or_zero()).normalize_or_zero() * half;
                    o.go = d * o.charge;
                    sounds.write(crate::sound::PlaySound::at("land", at).pitch(1.5).volume(0.9));
                    sparks.emit(&sparkle(), 8, at, d, Vec2::ZERO);
                    trauma.0 = (trauma.0 + 0.08).min(1.0);
                    if o.left == 0 {
                        next = Doing::Dizzy(if o.batted { DIZZY.1 } else if shut { EAR_DIZZY } else { DIZZY.0 });
                    }
                    o.left = o.left.saturating_sub(1);
                }
                // Into you.
                for (who, tk, tt, _, safe) in &hunted {
                    if !tt.hunted() || o.batted || o.again > 0.0 || safe.is_some() {
                        continue;
                    }
                    if ((tk.body.pos - pos).abs() - tk.body.half - half).max_element() < 1.0 {
                        o.again = ROLL_AGAIN;
                        let at = (pos + tk.body.pos) * 0.5;
                        hits.write(crate::combat::Hit { by: Some(e), target: who, damage: o.charge_hit, harm: Harm::Blunt, knock: Vec2::new(o.aim.x * 150.0, 70.0), stun: 0.15, at, dir: o.aim, weight: 1.2, crit: false });
                        // (And back off them.)
                        let off = (pos - tk.body.pos).normalize_or(-o.aim);
                        o.go = (o.go - 2.0 * o.go.dot(off).min(0.0) * off).normalize_or(off) * o.charge;
                    }
                }
                o.aim = o.go.normalize_or(o.aim);
                if t > ROLL || k.loco.contacts.submerged > 0.4 {
                    next = Doing::Dizzy(DIZZY.0);
                }
                if matches!(next, Doing::Dizzy(_)) {
                    o.ready = [1.0, o.ready[GAZE_I].max(2.0), ROLL_EVERY, o.ready[SOW_I], o.ready[LOOSE_I]];
                }
            }
            Doing::Dizzy(t) => next = if t <= DT { Doing::Hover } else { Doing::Dizzy(t - DT) },
        }
        if std::mem::discriminant(&next) != std::mem::discriminant(&o.doing) {
            o.hold = pos.y;
        }
        o.doing = next;
        // Its lids: shut blinded, blinking or wound up; squinting at a lamp
        // or to spit; wide gazing.
        let (clip, lids) = match next {
            Doing::Curl(_) | Doing::Roll(_) | Doing::Listen(_) => ("shut", 0.0),
            _ if shut => ("shut", 0.0),
            Doing::Gaze(_) if o.via.is_some() => ("squint", 0.35),
            Doing::Sow(_) | Doing::Loose(_) => ("glare", 1.0),
            Doing::Fan(_) => ("idle", 1.0),
            Doing::Gaze(_) => ("idle", 1.0),
            _ if o.blind > 0.0 || o.blink.1 > 0.0 => ("shut", 0.0),
            Doing::Spit(_) | Doing::Weep(_) | Doing::Dizzy(_) => ("squint", 0.35),
            Doing::Hover if o.glare.is_some() => ("squint", 0.35),
            Doing::Hover => ("idle", 1.0),
        };
        if anim.force.as_deref() != Some(clip) {
            anim.play(clip);
        }
        o.lids = lids;
        // Floating: held high over the ground, bobbing; blinded or dizzy,
        // it sinks and reels; at a lamp, it backs off from it; busy, it
        // holds still.
        let feet = pos.y - half.y;
        let over = ground(&sim, Vec2::new(pos.x, feet + 2.0), 120).map(|g| feet - g);
        // (Mostly up out of reach, now and then down beside you: Terraria's
        // eyes.)
        let (float, down) = float_height(o.clock, float_seed(e));
        let reeling = o.blind > 0.0 || matches!(next, Doing::Dizzy(_));
        let height = if reeling { FLOAT_LOW * 0.5 } else if shut { LISTENS_AT } else { float } + (o.clock * 1.3).sin() * BOB;
        c.0.move_y = over.map_or(-0.5, |h| ((height - h) * 0.08).clamp(-1.0, 1.0));
        c.0.jump = false;
        match next {
            Doing::Roll(_) => {
                k.body.vel = o.go;
                (c.0.move_x, c.0.move_y) = (o.aim.x, o.aim.y);
            }
            Doing::Curl(t) => {
                // Drawing back, trembling.
                k.body.vel = k.body.vel.lerp(-o.aim * 22.0, 0.15);
                k.body.pos.x += (o.clock * 70.0).sin() * 0.25 * (t / CURL);
                (c.0.move_x, c.0.move_y) = (0.0, 0.0);
            }
            _ if reeling => c.0.move_x = (o.clock * 2.3).sin() * 0.6,
            Doing::Hover => {
                if let Some(at) = o.glare {
                    c.0.move_x = if at.x < pos.x { 1.0 } else { -1.0 };
                } else if let (true, Some((_, tp, ..))) = (down, target) {
                    let to = tp.x + FLOAT_BESIDE * (pos.x - tp.x).signum() - pos.x;
                    c.0.move_x = (to * 0.03).clamp(-1.0, 1.0);
                }
            }
            // (Listening: slowly over to where it last heard something.)
            Doing::Listen(_) => c.0.move_x = ((o.seen.x - pos.x) * 0.02).clamp(-0.45, 0.45),
            // (Busy, it hangs where it is.)
            _ => (c.0.move_x, c.0.move_y) = (0.0, ((o.hold - pos.y) * 0.1).clamp(-0.6, 0.6)),
        }
        hang(&mut o);
    }
}

/// A flash near (a blast, a radiant spell, a flare) or a radiant blow
/// blinds it.
fn dazzle(sim: Res<SimWorld>, mut q: Query<(Entity, &mut Watcher)>, who: Query<&Kinematics>, mut flashes: MessageReader<crate::fx::Flare>, mut struck: MessageReader<crate::combat::Hit>, mut sounds: MessageWriter<crate::sound::PlaySound>) {
    let flashes: Vec<(Vec2, f32)> = flashes.read().map(|f| (f.at, f.color.iter().copied().fold(0.0f32, f32::max))).filter(|(_, b)| *b >= FLASH.1).collect();
    let blows: Vec<crate::combat::Hit> = struck.read().copied().collect();
    let radiant: Vec<Entity> = blows.iter().filter(|h| h.harm == Harm::Radiant).map(|h| h.target).collect();
    for (e, mut o) in &mut q {
        if !o.started {
            continue;
        }
        let eye = o.eye;
        // (A blow struck by hand, for its charge.)
        let near = |h: &crate::combat::Hit| h.by.is_some_and(|b| b != e && who.get(b).is_ok_and(|k| k.body.pos.distance(eye) < BAT));
        o.struck = blows.iter().find(|h| h.target == e && h.dir != Vec2::ZERO && near(h)).map(|h| h.dir.normalize());
        let flashed = flashes.iter().any(|(at, _)| at.distance(eye) < FLASH.0 && clear(&sim, *at, eye));
        let hit = radiant.contains(&e);
        if flashed || hit {
            if o.blind <= 0.0 {
                sounds.write(crate::sound::PlaySound::at("groan", eye).pitch(1.9).volume(0.9));
            }
            // (One that listens reels a moment, then hunts by ear.)
            if o.listens > 0.0 {
                o.blind = o.blind.max(REELS);
                o.hunts = o.listens;
                o.via = None;
            } else {
                o.blind = o.blind.max(if hit { RADIANT_BLIND } else { FLASH.2 });
            }
        }
    }
}

/// Where it sets its eyes: in the rock round who it's after, each with them
/// in clear sight, spread out from it and from each other (so they see what
/// it can't).
fn spots(sim: &SimWorld, eye: Vec2, tp: Vec2, many: usize) -> Vec<(Vec2, Vec2)> {
    let mut all: Vec<(Vec2, Vec2)> = Vec::new();
    for i in 0..48 {
        let dir = Vec2::from_angle(i as f32 / 48.0 * std::f32::consts::TAU);
        let hit = trace(sim, tp, dir, SOW_AT.0);
        if !solid(sim, hit) || hit.distance(tp) < SOW_AT.1 {
            continue;
        }
        // (Out of the rock: away from most of what's solid round there.)
        let rock: Vec2 = (0..16).map(|j| Vec2::from_angle(j as f32 * std::f32::consts::TAU / 16.0)).filter(|d| solid(sim, hit + *d * 6.0)).sum();
        let out = (-rock).normalize_or(-dir);
        let at = hit + out * super::wall_eye::OUT;
        if clear(sim, at + out * 2.0, tp) && !solid(sim, at) {
            all.push((at, out));
        }
    }
    let mut picked: Vec<(Vec2, Vec2)> = Vec::new();
    while picked.len() < many {
        let apart = |p: Vec2| picked.iter().map(|(q, _)| q.distance(p)).fold(eye.distance(p), f32::min);
        // (Off the floor they walk on, if it can.)
        let score = |s: &(Vec2, Vec2)| apart(s.0).min(140.0) - if s.1.y > 0.8 { 45.0 } else { 0.0 };
        let Some(best) = all.iter().copied().filter(|s| apart(s.0) > SOW_AT.2).max_by(|a, b| score(a).total_cmp(&score(b))) else { break };
        picked.push(best);
    }
    picked
}

/// What one with its eye shut hears: feet running, a landing, a blow, a
/// blast, something shot or thrown coming down. The nearest of it.
#[allow(clippy::too_many_arguments)]
fn hark(
    mut q: Query<(Entity, &mut Watcher)>,
    hunted: Query<(Entity, &Kinematics, &Team), Without<Watcher>>,
    mut landed: MessageReader<crate::creatures::Landed>,
    mut blasts: MessageReader<crate::fx::Explosion>,
    mut felt: MessageReader<crate::combat::Felt>,
    mut played: MessageReader<crate::sound::PlaySound>,
    mut alerts: MessageReader<crate::creatures::brain::senses::SoundAlert>,
) {
    let mut noises: Vec<Vec2> = Vec::new();
    noises.extend(hunted.iter().filter(|(_, k, t)| t.hunted() && k.loco.grounded() && !k.loco.crouching && k.body.vel.x.abs() > QUIET).map(|(_, k, _)| k.body.pos));
    noises.extend(landed.read().filter(|l| l.drop > 6.0).filter_map(|l| hunted.get(l.entity).ok()).map(|(_, k, _)| k.body.pos));
    noises.extend(blasts.read().map(|b| b.at));
    noises.extend(alerts.read().map(|a| a.at));
    let blows: Vec<(Entity, Vec2)> = felt.read().map(|f| (f.target, f.at)).collect();
    // (What's shot or thrown, as it comes down.)
    noises.extend(played.read().filter(|s| matches!(&*s.name, "arrow_wood" | "arrow_dirt" | "arrow_stone" | "torch_land" | "clink" | "bounce")).filter_map(|s| s.at));
    for (e, mut o) in &mut q {
        if o.hunts <= 0.0 {
            continue;
        }
        let eye = o.eye;
        // (Struck itself: whoever's beside it.)
        let by = blows.iter().filter(|(t, _)| *t == e).filter_map(|_| hunted.iter().filter(|(_, _, t)| t.hunted()).map(|(_, k, _)| k.body.pos).min_by(|a, b| a.distance(eye).total_cmp(&b.distance(eye))));
        let near = noises.iter().copied().chain(blows.iter().filter(|(t, _)| *t != e).map(|b| b.1)).chain(by).filter(|p| p.distance(eye) < HEARS).min_by(|a, b| a.distance(eye).total_cmp(&b.distance(eye)));
        if near.is_some() {
            o.heard = near;
        }
    }
}

/// Dead, it bursts: blight.
fn burst(mut died: MessageReader<Died>, mut sim: ResMut<SimWorld>, mut sounds: MessageWriter<crate::sound::PlaySound>, mut sparks: ResMut<crate::vfx::Sparks>) {
    for d in died.read() {
        if d.def.custom.as_ref().is_none_or(|c| c.name != Watcher::NAME) {
            continue;
        }
        if let Some(blight) = sim.materials().id("blight") {
            // (An elder, more.)
            let radius = (4.0 * d.def.scale).round() as i32;
            sim.queue(platypus_sim::WorldEdit::Paint { center: CellPos::from_world(d.body.pos.x, d.body.pos.y), radius, material: blight, overwrite: false });
        }
        sparks.emit(&sparkle(), 40, d.body.pos, Vec2::Y, Vec2::ZERO);
        sounds.write(crate::sound::PlaySound::at("spit", d.body.pos).pitch(0.4).volume(1.0));
        sounds.write(crate::sound::PlaySound::at("groan", d.body.pos).pitch(2.2).volume(0.8));
    }
}

/// Its gaze, and where its charge will go: over the darkness, to be seen
/// in it.
#[derive(Resource)]
pub struct GazeCanvas(Canvas);

impl Default for GazeCanvas {
    fn default() -> Self {
        GazeCanvas(Canvas::new("Watchers' gaze", 15.6))
    }
}

fn draw_gaze(mut commands: Commands, mut canvas: ResMut<GazeCanvas>, mut images: ResMut<Assets<Image>>, camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>, q: Query<&Watcher>, (time, sim): (Res<Time>, Res<SimWorld>), mut sprites: CanvasSprites) {
    let Ok((cam, loader)) = camera.single() else { return };
    let any = q.iter().any(|o| matches!(o.doing, Doing::Gaze(_) | Doing::Curl(_) | Doing::Sow(_) | Doing::Fan(_) | Doing::Weep(_)) || o.hunts > 0.0);
    let Some(mut px) = canvas.0.frame(&mut commands, &mut images, &mut sprites, cam.translation().truncate(), loader.half_extent, any) else { return };
    let now = time.elapsed_secs();
    for o in &q {
        if let Doing::Gaze(t) = o.doing
            && !o.rays.is_empty()
        {
            // (Opening, thin and still; on, bands of it drifting out.)
            let on = t >= OPENS;
            let (from, aim, reach, white) = o.beam;
            let n = o.rays.len() as f32;
            let steps = ((reach * (o.rays.len() as f32 * RAY).to_radians() * 1.3) as i32).max(1);
            for i in 0..=steps {
                let at = i as f32 / steps as f32 * (n - 1.0);
                let (long, iced) = o.rays[at.round() as usize];
                let dir = Vec2::from_angle(((at - (n - 1.0) * 0.5) * RAY).to_radians()).rotate(aim);
                let edge = at < 0.6 || at > n - 1.6;
                let far = if on { long } else { long.min(white + (reach - white) * t / OPENS) };
                let mut d = white;
                while d < far {
                    let p = (from + dir * d).floor().as_ivec2();
                    let fade = 1.0 - (d / reach).powi(2) * 0.7;
                    let band = on && (d - now * 70.0).rem_euclid(26.0) < 5.0;
                    let a = if edge { 120.0 } else if band { 74.0 } else if on { 40.0 } else { 16.0 } * fade;
                    px.put(p.x, p.y, [226, 214, 176, a as u8]);
                    d += 0.8;
                }
                // Where it's thrown back: a glint, and a pale ray of it.
                if on && iced {
                    let end = (from + dir * long).floor().as_ivec2();
                    px.put(end.x, end.y, [235, 250, 255, 255]);
                    if i % 3 == 0 {
                        for b in 0..(long - white) as i32 {
                            if (b as f32 + now * 120.0).rem_euclid(9.0) < 4.0 {
                                let p = (from + dir * (long - b as f32)).floor().as_ivec2();
                                px.put(p.x, p.y, [200, 240, 255, 150]);
                            }
                        }
                    }
                }
            }
        }
        // Its threads out to where its eyes will be.
        if let Doing::Sow(t) = o.doing {
            let gone = (t / SOW.1).min(1.0);
            for (i, (to, _)) in o.spots.iter().enumerate() {
                let long = o.eye.distance(*to).max(1.0);
                let side = (*to - o.eye).perp().normalize_or_zero();
                let n = (long * 1.4) as i32;
                for s in 0..(n as f32 * gone) as i32 {
                    let u = s as f32 / n as f32;
                    let sway = (u * 9.0 + now * 11.0 + i as f32 * 2.0).sin() * 3.0 * (std::f32::consts::PI * u).sin();
                    let p = (o.eye.lerp(*to, u) + side * sway).floor().as_ivec2();
                    let fade = if t > SOW.1 { 1.0 - (t - SOW.1) / (SOW.0 - SOW.1) } else { 1.0 };
                    px.put(p.x, p.y, [206, 60, 84, (230.0 * fade) as u8]);
                }
            }
        }
        // Listening: rings in to it from all round; what it's just heard,
        // ringed.
        if o.hunts > 0.0 {
            let mut ring = |c: Vec2, r: f32, a: f32, gaps: bool| {
                let n = (r * 7.0) as i32;
                for s in 0..n {
                    let u = s as f32 / n as f32 * std::f32::consts::TAU;
                    if gaps && (u * 6.0 + r * 0.05).sin() < -0.2 {
                        continue;
                    }
                    let p = (c + Vec2::from_angle(u) * r).floor().as_ivec2();
                    px.put(p.x, p.y, [214, 90, 110, a.clamp(0.0, 255.0) as u8]);
                }
            };
            if matches!(o.doing, Doing::Listen(_)) {
                for i in 0..2 {
                    let u = (now * 0.8 + i as f32 * 0.5).fract();
                    ring(o.eye, WHITE * o.scale + 6.0 + (1.0 - u) * 34.0, 150.0 * u, true);
                }
            }
            if o.ping.1 < 0.6 {
                let u = o.ping.1 / 0.6;
                ring(o.ping.0, 5.0 + 22.0 * u, 255.0 * (1.0 - u), false);
                ring(o.ping.0, 3.0 + 10.0 * u, 200.0 * (1.0 - u), false);
            }
        }
        // Where each shard of its fan will go, running out to there; bright
        // once it's set. (Its gap is where there's none.)
        if let Some((on, gap)) = o.volley() {
            let set = !matches!(o.doing, Doing::Fan(t) if t < FAN_TELL - FAN_LOCK);
            for way in super::eyefire::fan(o.aim, FAN.0, FAN.1, gap) {
                let mut d = WHITE * o.scale + 2.0;
                // (To the rock it'll stick in.)
                let far = (210.0 * (on * 2.2).min(1.0)).min(trace(&sim, o.eye, way, 210.0).distance(o.eye));
                while d < far {
                    if (d - now * 60.0).rem_euclid(6.0) < 3.2 {
                        let p = (o.eye + way * d).floor().as_ivec2();
                        let fade = 1.0 - (d / 230.0).powi(2);
                        px.put(p.x, p.y, if set { [255, 214, 130, (225.0 * fade) as u8] } else { [226, 176, 90, (110.0 * fade) as u8] });
                    }
                    d += 0.7;
                }
            }
        }
        // Welling up: a tear swelling under it.
        if let Doing::Weep(t) = o.doing {
            let u = if t < WELLS { t / WELLS } else { ((t - WELLS) / SHEDS).fract() };
            let r = (1.0 + 3.0 * u) * o.tear_size;
            let c = o.eye - Vec2::Y * (WHITE * o.scale + r * 0.5);
            let (cr, cg, cb) = if o.acid { (130, 235, 60) } else { (170, 70, 220) };
            for y in -7..=7 {
                for x in -7..=7 {
                    let d = Vec2::new(x as f32, y as f32 * if y > 0 { 0.6 } else { 1.0 });
                    if d.length() < r {
                        let p = (c + Vec2::new(x as f32, y as f32)).floor().as_ivec2();
                        px.put(p.x, p.y, if d.length() < r * 0.4 { [245, 235, 255, 255] } else { [cr, cg, cb, 255] });
                    }
                }
            }
        }
        // Where it will go: dots, running along; bright once it's set.
        if let Doing::Curl(t) = o.doing {
            let set = t >= CURL - LOCK;
            let mut gone = 0.0;
            for w in o.path.windows(2) {
                let long = w[0].distance(w[1]);
                let mut d = 0.0;
                while d < long {
                    if gone + d > WHITE * o.scale && (gone + d - now * 90.0).rem_euclid(7.0) < 2.0 {
                        let p = w[0].lerp(w[1], d / long).floor().as_ivec2();
                        for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                            px.put(p.x + x, p.y + y, if set { [255, 120, 110, 235] } else { [214, 150, 150, 120] });
                        }
                    }
                    d += 0.5;
                }
                gone += long;
            }
        }
    }
}

/// Wound about itself by this much (0..1): its nerves, fleshy bands round
/// it, turning as it goes.
fn wound(px: &mut crate::canvas::Pixels, o: &Watcher, much: f32) {
    let r = WHITE * o.scale + 0.5;
    let spin = if let Doing::Roll(t) = o.doing { t * 14.0 * if o.aim.x < 0.0 { 1.0 } else { -1.0 } } else { 0.6 };
    for i in 0..4 {
        let tilt = i as f32 * std::f32::consts::FRAC_PI_4;
        let n = (r * 9.0 * much) as i32;
        for j in 0..n {
            let u = j as f32 / (r * 9.0) * std::f32::consts::PI;
            // (A half ring over its face, seen from its side.)
            let p = Vec2::new(u.cos() * r, u.sin() * r * (0.25 + 0.18 * i as f32));
            let p = o.eye + Vec2::from_angle(spin + tilt).rotate(p);
            let c = p.floor().as_ivec2();
            px.put(c.x, c.y, [150, 70, 84, 255]);
            px.put(c.x, c.y - 1, [84, 32, 46, 255]);
        }
    }
}

/// Its iris and pupil, its nerves.
#[derive(Resource)]
pub struct WatcherCanvas(Canvas);

impl Default for WatcherCanvas {
    fn default() -> Self {
        WatcherCanvas(Canvas::new("Watchers", 10.4))
    }
}

fn draw(mut commands: Commands, mut canvas: ResMut<WatcherCanvas>, mut images: ResMut<Assets<Image>>, camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>, q: Query<&Watcher>, mut sprites: CanvasSprites) {
    let Ok((cam, loader)) = camera.single() else { return };
    let any = q.iter().any(|o| o.started);
    let Some(mut px) = canvas.0.frame(&mut commands, &mut images, &mut sprites, cam.translation().truncate(), loader.half_extent, any) else { return };
    for o in q.iter().filter(|o| o.started) {
        // Its nerves: fleshy, thinning to their ends (or wound about it).
        let much = match o.doing {
            Doing::Curl(t) => (t / CURL * 1.4).min(1.0),
            Doing::Roll(_) => 1.0,
            _ => 0.0,
        };
        if much > 0.0 {
            wound(&mut px, o, much);
        }
        for l in o.nerves.iter().filter(|_| much < 0.6) {
            let pts = l.points();
            for i in 1..pts.len() {
                let (a, b) = (pts[i - 1], pts[i]);
                let w = if i < 3 { 1 } else { 0 };
                let n = (a.distance(b) * 2.0).ceil() as i32;
                for s in 0..=n {
                    let p = a.lerp(b, s as f32 / n.max(1) as f32).floor().as_ivec2();
                    px.put(p.x, p.y, [110, 48, 62, 255]);
                    if w > 0 {
                        px.put(p.x + 1, p.y, [80, 30, 44, 255]);
                    }
                }
            }
        }
        // Its iris and pupil, where it looks, inside its lids.
        let charge = match o.doing {
            Doing::Gaze(t) => (t / OPENS).min(1.0) * 0.8,
            _ => 0.0,
        };
        let (white, iris_r) = (WHITE * o.scale, IRIS * o.scale);
        // (Splitting, to shoot its shards.)
        let split = o.volley().map_or(0.0, |v| v.0);
        if o.lids > 0.0 {
            let c = o.eye + o.look;
            let n = iris_r.ceil() as i32 + 1;
            let pupil = PUPIL * o.scale * (1.0 - charge * 0.45);
            let (ir, ig, ib) = o.iris;
            let (inner, outer) = (Vec3::new(ir as f32, ig as f32, ib as f32), Vec3::new(ir as f32 * 0.7, ig as f32 * 0.6, ib as f32 * 0.5));
            for y in -n..=n {
                for x in -n..=n {
                    let d = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                    if d.length() > iris_r {
                        continue;
                    }
                    let p = (c + d).floor().as_ivec2();
                    // (Inside its white, and its lids' almond.)
                    let e = Vec2::new(p.x as f32 + 0.5, p.y as f32 + 0.5) - o.eye;
                    if e.length() > white - 0.5 {
                        continue;
                    }
                    let band = if o.lids >= 0.9 { white } else { o.lids * white * (1.0 - (e.x / (white + 0.5)).powi(2)).max(0.0).sqrt() };
                    if e.y.abs() > band {
                        continue;
                    }
                    let r = d.length();
                    let mix = |a: Vec3, b: Vec3, f: f32| a.lerp(b, f.clamp(0.0, 1.0));
                    let cracked = split > 0.0 && r > pupil && r < iris_r * (0.4 + split) && ((d.y.atan2(d.x) / std::f32::consts::TAU * 7.0).rem_euclid(1.0) - 0.5).abs() < 0.09;
                    let col = if cracked {
                        [255, 246, 214, 255]
                    } else if r <= pupil {
                        [10, 6, 8, 255]
                    } else if r > iris_r - 1.0 {
                        [60, 30, 16, 255]
                    } else {
                        // (Amber, darker out to its rim, in streaks; paling
                        // to stone's grey-gold as it gazes.)
                        let streak = ((r * 2.3 + (d.y.atan2(d.x) * 3.0).sin()) as i32 % 2) as f32 * 0.12;
                        let c = mix(mix(inner, outer, r / iris_r * 0.7 + streak), Vec3::new(240.0, 226.0, 180.0), charge);
                        [c.x as u8, c.y as u8, c.z as u8, 255]
                    };
                    px.put(p.x, p.y, col);
                }
            }
            // A glint.
            let g = (c + Vec2::new(-2.0, 2.0)).floor().as_ivec2();
            px.put(g.x, g.y, [255, 255, 255, 255]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_gaze_is_outrun_near_it_and_turns_you_to_stone_in_time_to_leave() {
        // A player runs about 100 cells/s: near it, going across its look,
        // they outrun its turn; and there's time enough in it to step out.
        for w in [Watcher::default(), Watcher { gaze: (15.0, 0.75, 250.0), petrify: 0.8, ..default() }] {
            assert!(w.gaze.1 * 90.0 < 100.0);
            assert!(w.petrify >= 0.7 && OPENS >= 0.5);
            // (And stone, you're out of it before it can be on you twice.)
            assert!(STONE < CURL + 1.0);
        }
    }

    /// A fan can be got out of: from it being set to its shards there, a run
    /// (about 100 cells/s) covers the slot over to its gap, from as near as
    /// it shoots to as far as its shards are thick; and a runner's off a
    /// tear's mark before it's down.
    #[test]
    fn its_shots_leave_time_to_be_elsewhere() {
        for dist in [FAN_RANGE.0, 100.0, 150.0, FAN_RANGE.1] {
            let flight = dist / super::super::eyefire::SHARD_PACE;
            // (A quarter second to see it.)
            assert!(GAP_RUN < 100.0 * (FAN_LOCK + flight - 0.25), "first, from {dist}");
            assert!(GAP_RUN < 100.0 * (FAN_SHOWS + flight - 0.25), "the next, from {dist}");
            // (Its lines not up till the first's all but by you.)
            assert!(FAN_NEXT - FAN_SHOWS > flight - 0.35, "the first by, from {dist}");
        }
        // Up where it hangs, one side of its fan at least is near enough,
        // however far off it is.
        for x in (30..210).step_by(10) {
            let (eye, tp) = (Vec2::new(0.0, 74.0), Vec2::new(x as f32, 0.0));
            let aim = (tp - eye).normalize();
            let near = gap_run(eye, aim, tp, 1).min(gap_run(eye, aim, tp, -1));
            // (At a run, a quarter second to see it.)
            let time = FAN_LOCK + eye.distance(tp) / super::super::eyefire::SHARD_PACE - 0.25;
            assert!(near < 100.0 * time, "{near} from {x} off, in {time} s");
        }
        assert!(super::super::eyefire::TEAR_FLIES * 100.0 > 40.0 && WELLS > 0.4);
    }

    #[test]
    fn it_turns_the_short_way_round() {
        assert!((round(Vec2::X, Vec2::Y) - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        assert!(round(Vec2::from_angle(3.0), Vec2::from_angle(-3.0)).abs() < 0.3);
    }

    /// Blinded, one that hunts by ear leaves time to stop: it reels, and
    /// winds up at what it heard, before it's off; and its eyes in the walls
    /// are far enough off you to be got away from.
    #[test]
    fn it_can_be_outwaited_by_ear_and_outrun_by_its_eyes() {
        assert!(REELS > 0.8 && EAR_CURL > LOCK && EAR_DIZZY > 1.0);
        assert!(SOW_AT.1 > 30.0 && VIA > SOW_AT.0 && LOSES.1 > LOSES.0);
        // (A walk's not heard; a run is.)
        assert!(QUIET < 100.0 && HEARS > SOW_AT.0);
    }
}
