//! Moves as data (DESIGN §14.1, PLAN BE 2): what creatures do to you, from
//! `assets/data/moves.ron`, named in a creature's file (`moves: [..]`, in
//! the order it tries them).
//!
//! A move is phases (a wind-up to read, the strike, the recovery), each
//! some seconds long, each easing the body's pose (`legs::Rear`: how high it
//! rears, how far it crouches back, how its tail curls) toward its own and
//! doing what it says: a lunge, a strike (what's within reach of a point
//! ahead of it is hit, once a move), a spell cast (aimed to lead a moving
//! target, lobbed if it falls), a slam round its feet, a summons, a
//! strand of silk that reels its catch in to be bitten (`web`). A move
//! starts when its target is in `range`, it's ready (`every` seconds after
//! the last), and its needs are met (`footing`: standing or clinging;
//! `line`: nothing solid between). While a move is under way the creature
//! stands (its brain's steering is put aside).
//!
//! Weapons' swings (`weapons.ron`), bows and touch are moves of their own
//! kinds already; this is for what a creature does with its own body.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use serde::Deserialize;

use crate::combat::Hit;
use crate::creatures::body::animation::Animator;
use crate::creatures::body::elements::Coatings;
use crate::creatures::body::legs::Rear;
use crate::creatures::{Controls, Harm, Kinematics, Team};
use crate::data::{Watched, data_path, load_ron};
use crate::world::{SimWorld, TICK_HZ};

pub mod web;

const DT: f32 = (1.0 / TICK_HZ) as f32;
/// After any move, this long before the next (a breath between).
const BREATH: f32 = 0.4;
/// A close move begun coming at its target: led by the time before it
/// reaches, this long at most (s), so many cells further out at most.
const MOVE_LEAD_MOST: f32 = 0.4;
const MOVE_LEAD_CELLS: f32 = 30.0;

pub struct MovesPlugin;

impl Plugin for MovesPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(MoveBook::load())
            .init_resource::<web::SilkCanvas>()
            .init_resource::<web::WrapCanvas>()
            .add_message::<Began>()
            .add_message::<web::Parried>()
            .add_message::<web::Singed>()
            .add_systems(Update, reload)
            // (Its strands fly after the moves that shoot them, before the
            // bodies move: what's caught is tugged this tick.)
            .add_systems(FixedUpdate, (web::fly, web::nets, web::stagger).chain().after(run).in_set(crate::creatures::brain::BrainSet))
            .add_systems(Update, (web::draw, web::draw_wrapped));
    }
}

#[derive(Deserialize)]
struct MovesFile {
    moves: Vec<MoveDef>,
}

/// One move.
#[derive(Clone, Debug, Deserialize)]
pub struct MoveDef {
    pub id: String,
    /// When it may start.
    #[serde(default)]
    pub when: When,
    /// Seconds after it ends before it may come again.
    pub every: f32,
    pub phases: Vec<Phase>,
}

/// What a move needs to start.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct When {
    /// The target this far off (cells, from its middle to theirs).
    pub range: (f32, f32),
    /// Standing on something or clinging to it.
    pub footing: bool,
    /// Nothing solid between them.
    pub line: bool,
    /// Coming at the target at least this fast (cells/s): a move made on
    /// the run.
    pub closing: f32,
}

impl Default for When {
    fn default() -> Self {
        When { range: (0.0, 1e9), footing: false, line: false, closing: 0.0 }
    }
}

/// A stretch of a move.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct Phase {
    /// What it is, for readouts and the bestiary: `windup`, `strike`,
    /// `recover` (or anything).
    pub name: String,
    pub secs: f32,
    /// The pose it eases to over this phase (the one before held if none).
    pub pose: Option<Pose>,
    pub ease: Ease,
    /// The curl trembling, this much, while it lasts.
    pub tremble: f32,
    /// An animation clip of its art played through it (a rig's pose: the
    /// troll's `reach`), till another phase's or the move's end.
    pub clip: Option<String>,
    pub acts: Vec<Act>,
    /// What it shows while it lasts (`legs::Tell`: a turret's sight line,
    /// its charge, a lock-on): you see it coming.
    pub tells: Vec<crate::creatures::body::legs::Tell>,
}

impl Default for Phase {
    fn default() -> Self {
        Phase { name: String::new(), secs: 0.0, pose: None, ease: Ease::Smooth, tremble: 0.0, clip: None, acts: Vec::new(), tells: Vec::new() }
    }
}

/// How it's held: the legs' pose (`legs::Rear`: lift, back, curl, coil,
/// reach, paw, pitch, its named limbs, its face, turned away), eased into
/// phase by phase.
pub use crate::creatures::body::legs::Rear as Pose;

/// How a phase moves into its pose.
#[derive(Clone, Copy, Debug, Deserialize, Default, PartialEq)]
pub enum Ease {
    /// At once.
    Snap,
    /// Evenly.
    Linear,
    /// Slow, fast, slow.
    #[default]
    Smooth,
}

/// What happens in a phase. Lunge, cast, slam, summon and sound go off as
/// it starts; a strike is live through it (from `from` of the way in) until
/// it lands.
#[derive(Clone, Debug, Deserialize)]
pub enum Act {
    /// Off at the target: `speed` cells/s, and `up` cells/s more upward.
    Lunge { speed: f32, #[serde(default)] up: f32 },
    /// Live through the phase: it goes on at the target, on its feet, till
    /// it's `to` cells off (every other phase it stands).
    Run { to: f32 },
    /// What's within `reach` of a point `at` cells toward the target is hit.
    Strike(Strike),
    /// A spell (spells.ref) cast from `at` cells toward the target and `up`
    /// above: aimed where they'll be, lobbed by as far as it falls. With
    /// `from` (a turret's name: `legs`), cast from its muzzle along where it
    /// points (outrun its swing), heating it. `count` of it, `every`
    /// seconds apart through the phase (a salvo); `launch`ed along that way
    /// instead (facing right, y up: mirrored to its facing), `spread`
    /// degrees either side shot by shot (missiles fanning up off its back,
    /// then homing in).
    Cast {
        spell: String,
        #[serde(default)]
        at: f32,
        #[serde(default)]
        up: f32,
        #[serde(default)]
        from: Option<String>,
        #[serde(default = "one_shot")]
        count: u32,
        #[serde(default = "salvo_every")]
        every: f32,
        #[serde(default)]
        launch: Option<(f32, f32)>,
        #[serde(default)]
        spread: f32,
    },
    /// What's within `radius` of its feet is hit.
    Slam(Slam),
    /// `count` of a creature, `spread` cells either side; with `rise`,
    /// each up out of the ground there (`emerge`: its hands first), one
    /// after another; at most `most` of what it's summoned up at once (the
    /// move waits till fewer are).
    Summon {
        kind: String,
        count: u32,
        #[serde(default)]
        spread: f32,
        #[serde(default)]
        rise: bool,
        #[serde(default)]
        most: Option<u32>,
    },
    /// A sound (sounds.ron) where it is.
    Sound(String),
    /// Live through the phase: what's within `reach` of a point `at` cells
    /// toward the target is caught (from `from` of the way in) and held
    /// there, helpless, until the move ends, a `Throw`, or the grabber is
    /// stunned (it lets go). Strikes in later phases land on what's held.
    /// A grab that catches nothing goes straight to the move's last phase.
    Grab(Grab),
    /// What's held let go, flung `speed` cells/s along the way it faces and
    /// `up` more upward (stunned `stun` s).
    Throw { speed: f32, #[serde(default)] up: f32, #[serde(default = "throw_stun")] stun: f32 },
    /// Live through the phase: a held spell (a ray: spells.ron) cast every
    /// tick from `at` cells toward the target, its aim swinging after them
    /// at most `turn` radians a second (outrun it, or get under it).
    Beam { spell: String, #[serde(default)] at: f32, #[serde(default = "beam_turn")] turn: f32 },
    /// Live through the phase: a strand of silk shot from its spinnerets
    /// (`web::Web`) at where the target will be. Caught, they're reeled in
    /// to its jaws and the phase ends there (on to the next: its bite);
    /// missed or broken free of, or the phase run out first, straight to
    /// the move's last phase.
    Web(web::Web),
}

impl Act {
    /// One that hits what's near it, or takes it there.
    fn reaches(&self) -> bool {
        matches!(self, Act::Lunge { .. } | Act::Strike(_) | Act::Grab(_) | Act::Slam(_))
    }
}

impl MoveDef {
    /// Made up close, from as near as you like: a bite, not a spit or a web.
    pub fn close(&self) -> bool {
        self.when.range.0 <= 0.0 && self.phases.iter().flat_map(|p| &p.acts).any(Act::reaches)
    }
}

/// Summoned up out of the ground: one this long after another (s).
const SUMMON_APART: f32 = 0.7;

fn one_shot() -> u32 {
    1
}
fn salvo_every() -> f32 {
    0.12
}

#[derive(Clone, Debug, Deserialize)]
pub struct Grab {
    pub at: f32,
    pub reach: f32,
    #[serde(default)]
    pub from: f32,
}

fn throw_stun() -> f32 {
    0.4
}

fn beam_turn() -> f32 {
    1.5
}

/// Summoned by that creature (a move's `Summon`).
#[derive(Component, Clone, Copy, Debug)]
pub struct Summoned(pub Entity);

/// Caught by a grab: held at `at` (where the grabber holds it) while it
/// lasts, its body pinned there (`pin`), no control of its own.
#[derive(Component, Clone, Copy, Debug)]
pub struct Held {
    pub by: Entity,
    pub at: Vec2,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Strike {
    pub at: f32,
    pub reach: f32,
    pub damage: f32,
    #[serde(default = "pierce")]
    pub harm: Harm,
    /// Knockback (cells/s) along the way it faces, and `up` of that upward.
    pub knock: f32,
    #[serde(default)]
    pub up: f32,
    pub stun: f32,
    /// Live from this share of the phase on.
    #[serde(default)]
    pub from: f32,
    /// A coating left on what it hits (coatings.ron: venom).
    #[serde(default)]
    pub coat: Option<String>,
    /// Struck from a named limb's end instead (`legs`: a leg's foot, an
    /// arm's claw), and `at` cells on toward the target from there.
    #[serde(default)]
    pub limb: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Slam {
    pub radius: f32,
    pub damage: f32,
    #[serde(default = "blunt")]
    pub harm: Harm,
    pub knock: f32,
    pub stun: f32,
}

fn pierce() -> Harm {
    Harm::Pierce
}

fn blunt() -> Harm {
    Harm::Blunt
}

/// Every move, by id.
#[derive(Resource)]
pub struct MoveBook {
    moves: Vec<Arc<MoveDef>>,
    by_id: HashMap<String, usize>,
    watch: Watched,
}

impl MoveBook {
    fn read(path: &std::path::Path) -> Result<Vec<MoveDef>, String> {
        let file: MovesFile = load_ron(path)?;
        for m in &file.moves {
            if m.phases.is_empty() {
                return Err(format!("move `{}` has no phases", m.id));
            }
        }
        Ok(file.moves)
    }

    pub(crate) fn load() -> Self {
        let path = data_path("moves.ron");
        let moves = Self::read(&path).unwrap_or_else(|e| panic!("moves.ron: {e}"));
        let mut book = MoveBook { moves: Vec::new(), by_id: HashMap::new(), watch: Watched::new(path) };
        book.set(moves);
        book
    }

    fn set(&mut self, moves: Vec<MoveDef>) {
        self.by_id = moves.iter().enumerate().map(|(i, m)| (m.id.clone(), i)).collect();
        self.moves = moves.into_iter().map(Arc::new).collect();
    }

    pub fn get(&self, id: &str) -> Option<&Arc<MoveDef>> {
        self.by_id.get(id).map(|&i| &self.moves[i])
    }

    pub fn has(&self, id: &str) -> bool {
        self.by_id.contains_key(id)
    }
}

fn reload(mut book: ResMut<MoveBook>, mut asked: MessageReader<crate::creatures::def::ReloadCreatures>) {
    // (Polled without marking it changed: the bestiary rereads on a change.)
    let changed = book.bypass_change_detection().watch.changed();
    if !changed && asked.read().count() == 0 {
        return;
    }
    asked.clear();
    match MoveBook::read(book.watch.path()) {
        Ok(moves) => {
            book.set(moves);
            info!("moves.ron reloaded");
        }
        Err(e) => error!("moves.ron not reloaded: {e}"),
    }
}

/// A creature's moves (its file's `moves`, in the order it tries them),
/// when each may come again, and the one under way.
/// A creature began a move (by id): what onlookers see (`observe`).
#[derive(Message, Clone, Debug)]
pub struct Began {
    pub who: Entity,
    pub id: String,
}

#[derive(Component, Debug)]
pub struct Moves {
    ids: Vec<String>,
    ready: Vec<f32>,
    doing: Option<Doing>,
    /// Whether the last it made was a blow from close to (not a shot).
    pub was_close: bool,
    /// Staggered (a web of its parried): it starts nothing till then.
    reels: f32,
}

impl Moves {
    /// True if this creature has at least one configured active move (lunge, bite, spit, etc.).
    pub fn has_moves(&self) -> bool {
        !self.ids.is_empty()
    }
}

/// Busy with an attack of its own (a custom creature's: a wraith's chain
/// lash): no move starts till it's off.
#[derive(Component, Debug)]
pub struct Occupied;

#[derive(Debug)]
struct Doing {
    /// Which of its moves, how far in (s), and the phase it's in.
    which: usize,
    t: f32,
    phase: usize,
    target: Entity,
    /// Toward the target as it started.
    dir: Vec2,
    struck: bool,
    /// What its grab holds, and where (cells toward the target).
    held: Option<(Entity, f32)>,
    /// Where a beam points (it swings after the target).
    aim: Vec2,
    /// When the phase began (s into the move).
    start: f32,
    /// The pose the phase eases from.
    from: Pose,
    /// Shots of the phase's casts fired so far (a salvo's go one by one).
    fired: u32,
    /// Its strand of silk out (`web`), and the phase it's in cut short by
    /// it (reeled in: on to the next; spent: to the last).
    strand: Option<Entity>,
    cut: Option<bool>,
}

impl Moves {
    pub fn new(ids: Vec<String>) -> Self {
        let ready = vec![0.0; ids.len()];
        Moves { ids, ready, doing: None, was_close: false, reels: 0.0 }
    }

    /// It starts nothing till then (s, the world's time).
    pub fn reel_till(&mut self, till: f32) {
        self.reels = till;
    }

    /// Its moves (ids), in the order it tries them.
    pub fn ids(&self) -> &[String] {
        &self.ids
    }

    /// Start move `which` at `target` now, whatever its range and wait (the
    /// bestiary's stage).
    pub fn force(&mut self, which: usize, target: Entity, dir: Vec2) {
        if which < self.ids.len() {
            let dir = dir.normalize_or(Vec2::X);
            self.doing = Some(Doing { which, t: 0.0, phase: usize::MAX, start: 0.0, target, dir, struck: false, held: None, aim: dir, from: Pose::default(), fired: 0, strand: None, cut: None });
        }
    }

    /// What its move can hit, from where it stands (`pos`): each a box's
    /// middle, its half size, what it is (`strike`, `grab`, `slam`) and
    /// whether it's live now (else coming: this phase's before it's live,
    /// or the next phase's while this one only winds up).
    pub fn shapes(&self, book: &MoveBook, pos: Vec2, half: Vec2) -> Vec<(Vec2, f32, &'static str, bool)> {
        let Some(d) = &self.doing else { return Vec::new() };
        let Some(m) = book.get(&self.ids[d.which]) else { return Vec::new() };
        let Some(p) = m.phases.get(d.phase) else { return Vec::new() };
        let f = if p.secs > 0.0 { ((d.t - d.start) / p.secs).clamp(0.0, 1.0) } else { 1.0 };
        let of = |acts: &[Act], now: bool| -> Vec<(Vec2, f32, &'static str, bool)> {
            acts.iter()
                .filter_map(|a| match a {
                    Act::Strike(s) => Some((pos + d.dir * s.at, s.reach, "strike", now && f >= s.from && !d.struck)),
                    Act::Grab(g) => Some((pos + d.dir * g.at, g.reach, "grab", now && f >= g.from && d.held.is_none())),
                    Act::Slam(s) => Some((pos - Vec2::Y * half.y, s.radius, "slam", now && !d.struck)),
                    _ => None,
                })
                .collect()
        };
        let here = of(&p.acts, true);
        if !here.is_empty() {
            return here;
        }
        m.phases.get(d.phase + 1).map_or_else(Vec::new, |next| of(&next.acts, false))
    }

    /// Busy with a move (its weapon waits: `hunter`).
    pub fn busy(&self) -> bool {
        self.doing.is_some()
    }

    /// The move under way, if any: its id, how far in (seconds) and the
    /// phase's name.
    pub fn doing<'a>(&'a self, book: &'a MoveBook) -> Option<(&'a str, f32, &'a str)> {
        let d = self.doing.as_ref()?;
        let m = book.get(&self.ids[d.which])?;
        Some((m.id.as_str(), d.t, m.phases.get(d.phase).map_or("", |p| p.name.as_str())))
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Nothing solid on the line from `a` to `b` (a look every two cells).
pub(crate) fn clear(sim: &SimWorld, a: Vec2, b: Vec2) -> bool {
    let n = (a.distance(b) / 2.0).ceil() as i32;
    (1..n).all(|i| {
        let p = a.lerp(b, i as f32 / n as f32);
        !sim.world.is_solid(platypus_sim::CellPos::from_world(p.x, p.y))
    })
}

/// No wall between `a` and `b`: nothing a body can't pass on the line (a
/// look a cell; a platform's no wall, nor rubble still falling). What a
/// blow has to have to land: a blade, a claw, a body's touch don't reach
/// through a wall.
pub(crate) fn unwalled(sim: &SimWorld, a: Vec2, b: Vec2) -> bool {
    let mats = sim.materials();
    let n = a.distance(b).ceil() as i32;
    (1..n).all(|i| {
        let p = a.lerp(b, i as f32 / n as f32);
        sim.world.get(platypus_sim::CellPos::from_world(p.x, p.y)).is_none_or(|c| {
            let ph = mats.phys(c.material);
            !matches!(ph.kind, platypus_sim::Kind::Static | platypus_sim::Kind::Powder) || ph.platform || c.flags & platypus_sim::cell::flags::LOOSE != 0
        })
    })
}

type Mover<'a> = (Entity, &'a mut Moves, &'a mut Kinematics, &'a mut Controls, Option<&'a mut Rear>, Option<&'a mut Animator>, Option<&'a crate::magic::field::Slowed>);
type Prey<'a> = (Entity, &'a Kinematics, &'a Team);

/// A strand that reels its catch in (not a wad flung).
fn pulls(a: &Act) -> bool {
    matches!(a, Act::Web(w) if w.wrap <= 0.0)
}

/// What a move goes for: where it is, how it's moving, its half size.
#[derive(Clone, Copy)]
struct Quarry {
    e: Entity,
    pos: Vec2,
    vel: Vec2,
    half: Vec2,
    /// Untouchable this moment (dashing through): a grab misses it.
    safe: bool,
}

/// What may start a move: it, its moves, its body, whether it's mid-swing,
/// its legs (a turret venting holds back what fires from it), what it
/// senses, and whether it's on a jump it must see through.
type Starter<'a> = (Entity, &'a mut Moves, &'a Kinematics, Has<crate::combat::Swing>, Option<&'a crate::creatures::body::legs::Legs>, Option<&'a crate::creatures::brain::senses::Alert>, Option<&'a crate::creatures::brain::way::Way>, Option<&'a crate::creatures::brain::hunter::HunterMind>);

/// Start a move when one's in reach and ready (before the brain, so it
/// knows: its weapon waits, `Moves::busy`); not mid-swing of what it
/// wields.
pub fn start(
    time: Res<Time>,
    sim: Res<SimWorld>,
    book: Res<MoveBook>,
    mut began: MessageWriter<Began>,
    mut movers: Query<Starter, (Without<crate::creatures::brain::Staged>, Without<crate::creatures::Disguised>, Without<Occupied>)>,
    prey: Query<Prey, Without<crate::creatures::brain::villager::Hiding>>,
    summoned: Query<&Summoned>,
    wrapped: Query<&crate::creatures::body::webbed::Webbed>,
) {
    let now = time.elapsed_secs();
    for (e, mut moves, k, swinging, legs, alert, way, mind) in &mut movers {
        // (Going in for a blow: nothing thrown on the way.)
        // (On the run only over ground it can walk: not over lava.)
        let going_in = mind.is_some_and(|m| m.going_in());
        let straight_in = mind.is_none_or(|m| m.straight_in());
        // (Not in the middle of a jump it's steering: a move holds it still,
        // and a spider that spat halfway over a lava pool fell in it.)
        if way.is_some_and(|w| w.in_flight()) || mind.is_some_and(|m| m.escaping()) {
            continue;
        }
        // (Not at what it doesn't sense: no bite through rock.)
        if moves.doing.is_some() || now < moves.reels || swinging || alert.is_some_and(|a| !a.engaged() || a.flanking) {
            continue;
        }
        let pos = k.body.pos;
        let holds = k.loco.grounded() || k.loco.clinging().is_some();
        // (At what it's hunting, a foe as much as you; no senses: the
        // nearest of the player and the villagers.)
        let hunting = alert.and_then(|a| a.target).and_then(|t| prey.get(t).ok());
        let Some((pe, pk, _)) = hunting.or_else(|| prey.iter().filter(|(p, _, t)| *p != e && t.hunted()).min_by(|x, y| x.1.body.pos.distance(pos).total_cmp(&y.1.body.pos.distance(pos)))) else { continue };
        let to = pk.body.pos - pos;
        let dist = to.length();
        // (How fast it's coming, as it went last tick: a walker on legs
        // moves by them, not by its body's speed.)
        let went = (k.body.pos - k.prev_pos) * TICK_HZ as f32;
        let closing = k.body.vel.max(went).dot(to.normalize_or_zero()).max(0.0);
        // (Wrapped up in web already, it's no more web they get: a blow.)
        let held = wrapped.get(pe).is_ok_and(|w| w.held());
        let start = (0..moves.ids.len()).find(|&i| {
            let Some(m) = book.get(&moves.ids[i]) else { return false };
            // (A close one begun coming at it: as far further out as it
            // comes in the time before it reaches, so it lands as it gets
            // there, not after it's stopped there.)
            let before: f32 = m.phases.iter().take_while(|p| !p.acts.iter().any(Act::reaches)).map(|p| p.secs).sum();
            if held && m.phases.iter().flat_map(|p| &p.acts).any(|a| matches!(a, Act::Web(_))) {
                return false;
            }
            if going_in && !m.close() || m.when.closing > 0.0 && (closing < m.when.closing || !straight_in) {
                return false;
            }
            let lead = if m.when.range.0 <= 0.0 { (closing * before.min(MOVE_LEAD_MOST)).min(MOVE_LEAD_CELLS) } else { 0.0 };
            // (Not one that fires from a turret that's venting.)
            let venting = legs.is_some_and(|l| m.phases.iter().flat_map(|p| &p.acts).any(|a| matches!(a, Act::Cast { from: Some(name), .. } if l.venting(name))));
            // (Not a summoning while as many as it may have are up.)
            let full = m.phases.iter().flat_map(|p| &p.acts).any(|a| matches!(a, Act::Summon { most: Some(n), .. } if summoned.iter().filter(|s| s.0 == e).count() >= *n as usize));
            now >= moves.ready[i] && !venting && !full && (m.when.range.0..m.when.range.1 + lead).contains(&dist) && (!m.when.footing || holds) && (!m.when.line || clear(&sim, pos, pk.body.pos))
        });
        if let Some(which) = start {
            // (`phase` past the end: the first phase's start is still to come.)
            let dir = to.normalize_or(Vec2::X);
            moves.doing = Some(Doing { which, t: 0.0, phase: usize::MAX, start: 0.0, target: pe, dir, struck: false, held: None, aim: dir, from: Pose::default(), fired: 0, strand: None, cut: None });
            began.write(Began { who: e, id: moves.ids[which].clone() });
        }
    }
}

/// Carry on the move under way (after the brain: a creature mid-move
/// stands).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn run(
    mut commands: Commands,
    time: Res<Time>,
    book: Res<MoveBook>,
    spells: Res<crate::magic::Spellbook>,
    coatings: Res<Coatings>,
    mut hits: MessageWriter<Hit>,
    mut casts: MessageWriter<crate::magic::CastRequest>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    mut q: ParamSet<(Query<Mover>, Query<Prey, Without<crate::creatures::brain::villager::Hiding>>)>,
    mut limbs: Query<&mut crate::creatures::body::legs::Legs>,
    dodging: Query<(), With<crate::combat::Invulnerable>>,
    mut strands: Query<&mut web::Strand>,
    sim: Res<SimWorld>,
) {
    let now = time.elapsed_secs();
    // (What a move may be at, as it stands before any of this tick's moves:
    // anything with a side, a foe as much as you.)
    let prey: Vec<Quarry> = q.p1().iter().map(|(e, k, _)| Quarry { e, pos: k.body.pos, vel: k.body.vel, half: k.body.half, safe: dodging.contains(e) }).collect();
    let mut movers = q.p0();
    for (e, mut moves, mut k, mut c, rear, mut anim, slowed) in &mut movers {
        let Some(mut rear) = rear else {
            commands.entity(e).insert(Rear::default());
            continue;
        };
        if moves.doing.is_none() {
            continue;
        }
        let pos = k.body.pos;
        let id = moves.doing.as_ref().map(|d| moves.ids[d.which].clone()).expect("a move under way");
        let Some(m) = book.get(&id).cloned() else {
            moves.doing = None;
            continue;
        };
        // It stands while it moves.
        c.0.move_x = 0.0;
        c.0.move_y = 0.0;
        c.0.jump = false;
        let d = moves.doing.as_mut().expect("a move under way");
        let target = prey.iter().find(|p| p.e == d.target).copied();
        if let Some(pk) = &target {
            // (Its back to them, if its pose says: it faces away.)
            c.0.aim = if rear.away { pos * 2.0 - pk.pos } else { pk.pos };
        }
        // (What its arms reach for.)
        rear.target = target.map(|t| t.pos);
        let dir = d.dir;
        let at = |along: f32| pos + dir * along;
        // Holding something: it's where it's held, unless it's gone, or
        // the grabber's been struck senseless (it lets go).
        let stunned = k.loco.state == platypus_physics::MoveState::Stunned;
        let mut let_go = false;
        if let Some((h, along)) = d.held {
            if stunned || target.is_none() {
                // (Struck senseless, or shaken off: it lets go, and the
                // move's over.)
                commands.entity(h).try_remove::<Held>();
                d.held = None;
                let_go = true;
            } else {
                commands.entity(h).try_insert(Held { by: e, at: at(along) });
            }
        }
        // Into each phase whose time has come (one of no length goes by at
        // once, its pose taken and what it does done).
        let mut done = let_go;
        while !done {
            let next = if d.phase == usize::MAX {
                0
            } else if (d.t >= d.start + m.phases[d.phase].secs && !(d.fired == 0 && m.phases[d.phase].acts.iter().any(|a| matches!(a, Act::Cast { .. })))) || d.cut.is_some() {
                // (Not before its first cast's gone off: a phase of no length
                // that casts, a spider's spit, went by at once, its glob
                // never thrown.)
                // (Cut short by its strand: on from now.)
                d.start = if d.cut.is_some() { d.t } else { d.start + m.phases[d.phase].secs };
                // (A grab that caught nothing, a strand that didn't reel
                // them in: straight to the last phase. Its strand's let go
                // either way: what it reeled in, it bites.)
                let acts = &m.phases[d.phase].acts;
                let missed = (d.held.is_none() && acts.iter().any(|a| matches!(a, Act::Grab(_)))) || (acts.iter().any(pulls) && d.cut != Some(true));
                d.cut = None;
                if let Some(mut s) = d.strand.take().and_then(|s| strands.get_mut(s).ok()) {
                    s.let_go();
                }
                if missed { (d.phase + 1).max(m.phases.len() - 1) } else { d.phase + 1 }
            } else {
                break;
            };
            let Some(p) = m.phases.get(next) else {
                done = true;
                break;
            };
            d.phase = next;
            d.struck = false;
            d.fired = 0;
            if let (Some(clip), Some(a)) = (&p.clip, anim.as_deref_mut()) {
                a.play(clip);
            }
            d.from = rear.clone();
            if let Some(pose) = &p.pose
                && (p.ease == Ease::Snap || p.secs == 0.0)
            {
                let target = rear.target;
                *rear = Pose { target, ..pose.clone() };
            }
            let mut vel = k.body.vel;
            begin(e, p, &k, dir, &mut vel, &mut sounds, &mut commands);
            k.body.vel = vel;
            for act in &p.acts {
                if let Act::Throw { speed, up, stun } = act
                    && let Some((h, _)) = d.held.take()
                {
                    let fling = dir * *speed + Vec2::Y * *up;
                    let stun = *stun;
                    commands.entity(h).try_remove::<Held>().queue_silenced(move |mut ew: EntityWorldMut| {
                        if let Some(mut hk) = ew.get_mut::<Kinematics>() {
                            let hk = &mut *hk;
                            hk.loco.knock(&mut hk.body, fling, stun);
                        }
                    });
                }
                // (Its strand shot at them.)
                if let Act::Web(w) = act
                    && let Some(pk) = &target
                {
                    let s = web::shoot(w, e, &k, limbs.get(e).ok(), pk);
                    sounds.write(crate::sound::PlaySound::at("silk", s.root));
                    let id = commands.spawn(s).id();
                    // (A wad's off on its own.)
                    if pulls(act) {
                        d.strand = Some(id);
                    }
                }
            }
        }
        if stunned && d.held.is_none() && m.phases.get(d.phase).is_some_and(|p| p.acts.iter().any(|a| matches!(a, Act::Grab(_) | Act::Beam { .. }) || pulls(a))) {
            // (Struck senseless mid-grab, mid-beam or mid-web: the move's
            // off.)
            done = true;
        }
        if done {
            if let Some((h, _)) = d.held.take() {
                commands.entity(h).try_remove::<Held>();
            }
            if let Some(mut s) = d.strand.take().and_then(|s| strands.get_mut(s).ok()) {
                s.let_go();
            }
            if let Some(a) = anim.as_deref_mut()
                && m.phases.iter().any(|p| p.clip.is_some())
            {
                a.force = None;
            }
            let which = d.which;
            moves.was_close = m.close();
            moves.ready[which] = now + m.every;
            for r in &mut moves.ready {
                *r = r.max(now + BREATH);
            }
            moves.doing = None;
            *rear = Rear::default();
            continue;
        }
        let (i, start) = (d.phase, d.start);
        let p = &m.phases[i];
        let f = if p.secs > 0.0 { ((d.t - start) / p.secs).clamp(0.0, 1.0) } else { 1.0 };
        // (What the phase shows, and how far into it.)
        rear.tells = p.tells.iter().map(|t| (t.clone(), f)).collect();
        // Its casts, shot by shot: the first as the phase begins, a salvo's
        // the rest `every` apart.
        let into = d.t - start;
        for act in &p.acts {
            let Act::Cast { spell, at: along, up, from, count, every, launch, spread } = act else { continue };
            // (A phase of no length: its whole salvo at once.)
            let due = if p.secs > 0.0 { (1 + (into / every.max(0.001)) as u32).min(*count) } else { *count };
            while d.fired < due {
                let shot = d.fired;
                d.fired += 1;
                // (Several, `a|b`: one of them, by chance.)
                let choice: Vec<&str> = spell.split('|').collect();
                let pick = choice[(platypus_sim::rng::hash(&[e.to_bits(), now.to_bits() as u64, shot as u64, 0x5E11]) % choice.len() as u64) as usize];
                if choice.len() > 1 {
                    debug!("{e:?} casts {pick} (of {spell})");
                }
                let Some(i) = spells.spells.iter().position(|s| s.id == pick) else { continue };
                let turret = from.as_deref().and_then(|name| limbs.get(e).ok().and_then(|l| l.muzzle(name)));
                // (Close in, from no further out than halfway to them: a
                // glob let go past them flew back at them.)
                let along = target.as_ref().map_or(*along, |pk| along.min(pk.pos.distance(pos) * 0.5));
                let origin = turret.map_or(at(along) + Vec2::Y * *up, |(m, _)| m);
                let toward = if let Some((x, y)) = launch {
                    // (Fanned: shot by shot across the spread, a little
                    // jitter.)
                    let side = if dir.x < 0.0 { -1.0 } else { 1.0 };
                    let fan = if *count > 1 { shot as f32 / (*count - 1) as f32 * 2.0 - 1.0 } else { 0.0 };
                    let way = Vec2::new(x * side, *y).normalize_or(Vec2::Y).rotate(Vec2::from_angle((fan * spread).to_radians()));
                    origin + way * 200.0
                } else if let Some((m, aim)) = turret {
                    m + aim * 200.0
                } else if let Some(pk) = &target {
                    // Where they'll be when it gets there, and above that
                    // by as far as it falls on the way.
                    match spells.flight(i) {
                        Some((speed, fall)) => {
                            let flight = origin.distance(pk.pos) / speed.max(1.0);
                            pk.pos + pk.vel * flight + Vec2::Y * 0.5 * fall * flight * flight
                        }
                        None => pk.pos,
                    }
                } else {
                    continue;
                };
                casts.write(crate::magic::CastRequest { caster: e, spell: i, from: origin, toward, alt: false });
                if let (Some(name), Ok(mut legs)) = (from, limbs.get_mut(e)) {
                    legs.fired(name);
                }
            }
        }
        if let Some(to) = &p.pose {
            let w = match p.ease {
                Ease::Snap => 1.0,
                Ease::Linear => f,
                Ease::Smooth => smooth(f),
            };
            let target = rear.target;
            *rear = Pose { target, ..Pose::blend(&d.from, to, w, p.tremble, d.t) };
        }
        // A strike, live (plus reach-aware lunge stopping so lunging enemies
        // clash cleanly inside their actual strike hitbox instead of either
        // stopping short or ghosting onto your torso!).
        let lunging = p.acts.iter().any(|a| matches!(a, Act::Lunge { .. }));
        if lunging && let Some(pk) = &target {
            let strike_reach = p.acts.iter().filter_map(|a| match a {
                Act::Strike(s) => Some(s.at + s.reach),
                Act::Grab(g) => Some(g.at + g.reach),
                _ => None,
            }).reduce(f32::max);
            let stop_dist = match strike_reach {
                Some(sr) => (sr + pk.half.x - 3.5).clamp(pk.half.x + k.body.half.x + 1.5, pk.half.x + k.body.half.x + 15.0),
                None => pk.half.x + k.body.half.x + 8.0,
            };
            let toward_dx = (pk.pos.x - pos.x) * dir.x;
            if toward_dx > -4.0
                && toward_dx < stop_dist
                && (pk.pos.y - pos.y).abs() < pk.half.y + k.body.half.y + 8.0
                && k.body.vel.x * dir.x > 0.0
            {
                // Hard-stop lunge right at strike distance (gentle rebound if already inside).
                k.body.vel.x = if toward_dx < stop_dist - 2.0 { -dir.x * 24.0 } else { 0.0 };
            }
        }
        for act in &p.acts {
            match act {
                // (On its feet or whatever it holds, not off its edge.)
                Act::Run { to } => {
                    if let Some(pk) = &target {
                        let to_it = pk.pos - pos;
                        let x = if to_it.x.abs() > *to { to_it.x.signum() } else { 0.0 };
                        match k.loco.clinging() {
                            Some(w) if w.x != 0.0 => c.0.move_y = if to_it.y.abs() > *to { to_it.y.signum() } else { 0.0 },
                            Some(_) => c.0.move_x = x,
                            None if k.loco.grounded() && crate::creatures::footing(&sim.world, &k.body, pos.x + x * 8.0, k.body.step_height + 4) => c.0.move_x = x,
                            None => {}
                        }
                    }
                }
                Act::Strike(s) if !d.struck && f >= s.from => {
                    if let Some(pk) = &target {
                        let head = match s.limb.as_deref().and_then(|name| limbs.get(e).ok().and_then(|l| l.limb_end(name))) {
                            Some(end) => end + dir * s.at,
                            None => at(s.at),
                        };

                        // (Not through a wall: from its body to where it lands on them.)
                        if ((pk.pos - head).abs() - pk.half).max_element() <= s.reach && unwalled(&sim, pos, head.clamp(pk.pos - pk.half, pk.pos + pk.half)) {
                            d.struck = true;
                            if lunging {
                                // Halt forward lunge momentum on contact with a crisp slight recoil!
                                k.body.vel.x = -dir.x * 38.0;
                            }
                            hits.write(Hit { by: Some(e), target: d.target, damage: s.damage, harm: s.harm, knock: (dir + Vec2::Y * s.up).normalize() * s.knock, stun: s.stun, at: head, dir, weight: s.damage / 12.0, crit: false });
                            if let Some(coat) = &s.coat
                                && coatings.by_name.contains_key(coat)
                            {
                                crate::creatures::body::elements::stain(&mut commands, d.target, coat, 1.0, &coatings);
                            }
                        }
                    }
                }
                Act::Grab(g) if d.held.is_none() && f >= g.from => {
                    if let Some(pk) = target.filter(|t| !t.safe).as_ref() {
                        let hand = at(g.at);
                        if ((pk.pos - hand).abs() - pk.half).max_element() <= g.reach {
                            d.held = Some((pk.e, g.at));
                            commands.entity(pk.e).try_insert(Held { by: e, at: hand });
                        }
                    }
                }
                Act::Beam { spell, at: along, turn } => {
                    if let (Some(pk), Some(i)) = (&target, spells.spells.iter().position(|s| &s.id == spell)) {
                        let from = at(*along);
                        // (Swinging after them, no faster than it can turn.)
                        let want = (pk.pos - from).normalize_or(d.aim);
                        let swing = d.aim.angle_to(want).clamp(-turn * DT, turn * DT);
                        d.aim = Vec2::from_angle(swing).rotate(d.aim);
                        c.0.aim = from + d.aim * 60.0;
                        casts.write(crate::magic::CastRequest { caster: e, spell: i, from, toward: from + d.aim * 60.0, alt: false });
                    }
                }
                // Its strand: reeled in, on to the bite; spent (missed,
                // broken free of), or never shot (no one to shoot at), to
                // the last phase. (Not out yet the tick it's shot.)
                Act::Web(w) if w.wrap <= 0.0 => match (d.strand, d.strand.and_then(|s| strands.get(s).ok()).map(|s| s.hold)) {
                    (_, Some(web::Hold::Reeled(_))) => d.cut = Some(true),
                    (_, Some(web::Hold::Spent { .. })) | (None, _) => d.cut = Some(false),
                    _ => {}
                },
                Act::Slam(s) if !d.struck && f >= 0.0 => {
                    d.struck = true;
                    let feet = pos - Vec2::Y * k.body.half.y;
                    for pk in prey.iter().filter(|p| p.e != e) {
                        if ((pk.pos - feet).abs() - pk.half).max_element() <= s.radius {
                            let away = Vec2::new((pk.pos.x - pos.x).signum(), 0.6).normalize();
                            hits.write(Hit { by: Some(e), target: pk.e, damage: s.damage, harm: s.harm, knock: away * s.knock, stun: s.stun, at: feet, dir: away, weight: s.damage / 12.0, crit: false });
                        }
                    }
                }
                _ => {}
            }
        }
        // (In a slow field, slowly.)
        d.t += DT * crate::magic::field::share(slowed);
    }
}

/// What's held stays where it's held: no fall, no control (stunned a
/// moment at a time while it lasts). Let go if the grabber's gone.
pub(crate) fn pin(mut commands: Commands, mut q: Query<(Entity, &Held, &mut Kinematics)>, grabbers: Query<(), With<Moves>>) {
    for (e, h, mut k) in &mut q {
        if grabbers.get(h.by).is_err() {
            commands.entity(e).remove::<Held>();
            continue;
        }
        let k = &mut *k;
        k.body.pos = h.at;
        k.loco.knock(&mut k.body, Vec2::ZERO, 2.0 * DT);
    }
}

/// Held, it struggles (the player: each press of jump or dash, each turn
/// of the keys the other way, works it looser); `STRUGGLE` presses and
/// it's free: its grabber's shoved off, senseless a moment (so it lets go
/// and its move's over), and it's untouchable a moment more.
#[derive(Component, Default)]
pub struct Struggle {
    pub loose: f32,
    last: (bool, bool, f32),
}

/// Presses to break free; seconds the grabber's senseless after.
const STRUGGLE: f32 = 8.0;
const SHOVED: f32 = 0.7;
const SHOVE: f32 = 110.0;
const FREE_SAFE: f32 = 0.5;

#[allow(clippy::type_complexity)]
pub(crate) fn struggle(
    mut commands: Commands,
    mut held: Query<(Entity, &Held, &crate::creatures::Controls, &Kinematics, &crate::creatures::Health, Option<&mut Struggle>), With<crate::creatures::player::LocalPlayer>>,
    mut grabbers: Query<&mut Kinematics, (With<Moves>, Without<crate::creatures::player::LocalPlayer>)>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
) {
    for (e, h, c, k, health, s) in &mut held {
        let Some(mut s) = s else {
            commands.entity(e).insert(Struggle { loose: 0.0, last: (c.0.jump, c.0.dash, c.0.move_x.signum()) });
            continue;
        };
        let x = if c.0.move_x.abs() > 0.3 { c.0.move_x.signum() } else { 0.0 };
        let (jump, dash, was_x) = s.last;
        let mut pressed = (c.0.jump && !jump) as u8 + (c.0.dash && !dash) as u8;
        if x != 0.0 && x != was_x {
            pressed += 1;
        }
        s.last = (c.0.jump, c.0.dash, if x != 0.0 { x } else { was_x });
        s.loose += pressed as f32 / STRUGGLE;
        if pressed > 0 {
            sounds.write(crate::sound::PlaySound::at("step_dirt", k.body.pos).volume(0.5));
        }
        if s.loose < 1.0 {
            continue;
        }
        commands.entity(e).remove::<(Held, Struggle)>().insert(crate::combat::Invulnerable { left: FREE_SAFE, hp: health.hp, dodge: false });
        if let Ok(mut gk) = grabbers.get_mut(h.by) {
            let away = Vec2::new((gk.body.pos.x - k.body.pos.x).signum(), 0.4);
            let gk = &mut *gk;
            gk.loco.knock(&mut gk.body, away * SHOVE, SHOVED);
        }
        sounds.write(crate::sound::PlaySound::at("hit", k.body.pos).pitch(0.7));
    }
}

/// What a phase does as it starts.
fn begin(e: Entity, p: &Phase, k: &Kinematics, dir: Vec2, vel: &mut Vec2, sounds: &mut MessageWriter<crate::sound::PlaySound>, commands: &mut Commands) {
    for act in &p.acts {
        match act {
            Act::Lunge { speed, up } => *vel = dir * *speed + Vec2::Y * *up,
            // (Casts go off shot by shot as the phase runs: `run`.)
            Act::Cast { .. } => {}
            Act::Summon { kind, count, spread, rise, most: _ } => {
                for n in 0..*count {
                    let dx = if *count > 1 { (n as f32 / (*count - 1) as f32 - 0.5) * 2.0 * spread } else { 0.0 };
                    let rise = *rise;
                    crate::creatures::def::spawn_creature(commands, kind, k.body.pos + Vec2::new(dx, 1.5 - k.body.half.y), move |w| {
                        w.insert(Summoned(e));
                        // (Up out of the ground, hidden and still till it's out.)
                        if rise {
                            w.insert((crate::creatures::body::emerge::Emerging::after(n as f32 * SUMMON_APART), crate::creatures::Dormant, Visibility::Hidden));
                        }
                    });
                }
            }
            Act::Sound(name) => {
                sounds.write(crate::sound::PlaySound::at(name.clone(), k.body.pos));
            }
            Act::Run { .. } | Act::Strike(_) | Act::Slam(_) | Act::Grab(_) | Act::Throw { .. } | Act::Beam { .. } | Act::Web(_) => {}
        }
    }
}
