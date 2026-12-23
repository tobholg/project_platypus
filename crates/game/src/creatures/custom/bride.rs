//! The ghost bride: the lady of the manor's portraits, left waiting, still
//! in her gown. The first boss (`boss.rs`: her name on a bar). She waits
//! with her back to things until she's met, then hunts you, through walls
//! if she must, never hurrying, and stops to strike; every blow shows
//! itself first, and leaves her open after:
//!
//! - **Her nails**: she draws back, one hand high, and rushes through
//!   where you stood (dash through her, or jump). One pass, then two, then
//!   three; the last of them held back a beat.
//! - **Her wail**: she lifts her veil with both hands, the air drawn in to
//!   her. Then she screams: rings of it, out as far as the ring of motes
//!   shows. Rock stops it: get something between you; or be further off;
//!   or strike her hard enough, before it comes, and she never does.
//! - **Her flowers**, thrown up: they hang over her, and come at you one by
//!   one, each trembling first. Keep moving; cut them out of the air.
//! - **Her train**: she winds it round her, and spins, and it sweeps the
//!   floor. Jump it.
//! - **Her arms**, opened to you: she'll hold you, and take a kiss (two
//!   hearts, and it mends her). Get away before they close; caught, fight
//!   (strike, dash, jump) till she lets go. If she misses, she's open.
//! - **Gone**: she fades, and cold motes gather where she'll be.
//! - From her second verse (`TURNS`), **the wedding party**: her guests
//!   cross the room out of the wall: jump the ones that crawl, stay down
//!   under the ones that drift, or cut them down.
//!
//! What holds her here is her portraits (`lady_portrait`, crafting.ron).
//! While any hang near, a blow does her less (`held`): threads of light run
//! from her to them when she's struck, and their eyes follow you. Slash
//! one, or burn it, and it tears something out of her: she reels. All of
//! them gone, she's no more than a ghost. She can be beaten with every one
//! still on its wall: it only takes longer.
//!
//! Struck enough, she reels in any case. (Her figure:
//! crates/art/src/clay/bride.rs. Her train and her long veil are cloth.)

use std::sync::Arc;

use bevy::prelude::*;
use platypus_sim::{CellPos, Kind};
use serde::Deserialize;

use super::{CustomCreature, CustomSet};
use crate::boss::Boss;
use crate::camera::MainCamera;
use crate::canvas::{Canvas, CanvasSprite, CanvasSprites, Pixels};
use crate::cloth::{ClothDef, Drapes};
use crate::combat::{Hit, Invulnerable, LiveBlades};
use crate::craft::{Crafting, PlayerPlaced, Station};
use crate::creatures::body::animation::Animator;
use crate::creatures::moves::unwalled;
use crate::creatures::{Controls, Died, Harm, Health, Kinematics, Phasing, Team};
use crate::magic::runes::Emitter;
use crate::sound::PlaySound;
use crate::world::{ChunkLoader, SimWorld, TICK_HZ, TickSet};

const DT: f32 = (1.0 / TICK_HZ) as f32;

/// Her settings, and what she's about.
#[derive(Component, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Bride {
    /// How much each portrait holds off (a share of a blow), and how many
    /// count.
    pub ward: f32,
    pub most: usize,
    /// What a portrait's loss takes out of her (a share of her health).
    pub torn: f32,
    /// Only this, over and over (a scenario's).
    #[serde(skip)]
    pub only: Option<Act>,
    #[serde(skip)]
    doing: Doing,
    #[serde(skip)]
    verse: u8,
    /// Where she waits.
    #[serde(skip)]
    home: Option<Vec2>,
    #[serde(skip)]
    alpha: f32,
    #[serde(skip)]
    vel: Vec2,
    /// What she did last; how long till she may do each again.
    #[serde(skip)]
    last: Option<Act>,
    #[serde(skip)]
    ready: [f32; ACTS],
    /// What she'll do as she comes out of the air.
    #[serde(skip)]
    after: Option<Act>,
    /// What she's taken since she last reeled; good blows since she began
    /// her wail.
    #[serde(skip)]
    taken: f32,
    #[serde(skip)]
    lifted: f32,
    /// What she's taken since she last did anything.
    #[serde(skip)]
    pressed: f32,
    /// Not to reel again from blows alone for this long yet (s).
    #[serde(skip)]
    steeled: f32,
    /// Portraits that hold her; her threads to them, showing (s).
    #[serde(skip)]
    portraits: Vec<Vec2>,
    #[serde(skip)]
    threads: f32,
    #[serde(skip)]
    petals: Vec<Petal>,
    #[serde(skip)]
    guests: Vec<Guest>,
    #[serde(skip)]
    rings: Vec<Ring>,
    /// How far her scream gets, each way round (as she began it).
    #[serde(skip)]
    fan: Vec<f32>,
    /// How hard they've fought her hold, and whether their hands were busy
    /// last tick.
    #[serde(skip)]
    fought: (u32, bool),
}

impl Default for Bride {
    fn default() -> Self {
        Bride {
            ward: 0.13,
            most: 4,
            torn: 0.08,
            only: None,
            doing: Doing::Wait,
            verse: 1,
            home: None,
            alpha: 0.0,
            vel: Vec2::ZERO,
            last: None,
            ready: [0.0; ACTS],
            after: None,
            taken: 0.0,
            lifted: 0.0,
            pressed: 0.0,
            steeled: 0.0,
            portraits: Vec::new(),
            threads: 0.0,
            petals: Vec::new(),
            guests: Vec::new(),
            rings: Vec::new(),
            fan: Vec::new(),
            fought: (0, false),
        }
    }
}

/// What she can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Nails,
    Wail,
    Flowers,
    Train,
    Arms,
    Vanish,
    Party,
}

const ACTS: usize = 7;
const ALL: [Act; ACTS] = [Act::Nails, Act::Wail, Act::Flowers, Act::Train, Act::Arms, Act::Vanish, Act::Party];

impl Act {
    pub fn parse(s: &str) -> Option<Act> {
        ALL.into_iter().find(|a| format!("{a:?}").eq_ignore_ascii_case(s))
    }

    /// Before she'll do it again (s).
    fn every(self) -> f32 {
        match self {
            Act::Nails => 0.0,
            Act::Wail => 11.0,
            Act::Flowers => 9.0,
            Act::Train => 2.5,
            Act::Arms => 7.0,
            Act::Vanish => 5.0,
            Act::Party => 24.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Doing {
    /// Not met yet; then turning to see who it is.
    #[default]
    Wait,
    Rouse(f32),
    /// Coming on, or keeping off, till it's time.
    Stalk(f32),
    /// Drawn back (passes still to come after this one, how long she holds
    /// it), then through you (which way, how long, whether it's struck).
    Draw(f32, u8, f32),
    Rake(f32, u8, Vec2, f32, bool),
    Lift(f32),
    Wail(f32),
    Toss(f32),
    Coil(f32),
    Sweep(f32, bool),
    Open(f32),
    Lunge(f32, Vec2),
    Hold(f32, Entity),
    /// Fading; gone, to be there; back.
    Fade(f32),
    Gone(f32, Vec2),
    Rise(f32),
    Call(f32),
    /// Done with it: open (for how long).
    Rest(f32),
    Reel(f32),
    /// Another verse.
    Turn(f32),
}

impl Doing {
    fn name(self) -> &'static str {
        match self {
            Doing::Wait => "wait",
            Doing::Rouse(_) => "rouse",
            Doing::Stalk(_) => "stalk",
            Doing::Draw(..) => "draw",
            Doing::Rake(..) => "rake",
            Doing::Lift(_) => "lift",
            Doing::Wail(_) => "wail",
            Doing::Toss(_) => "toss",
            Doing::Coil(_) => "coil",
            Doing::Sweep(..) => "sweep",
            Doing::Open(_) => "open",
            Doing::Lunge(..) => "lunge",
            Doing::Hold(..) => "hold",
            Doing::Fade(_) => "fade",
            Doing::Gone(..) => "gone",
            Doing::Rise(_) => "rise",
            Doing::Call(_) => "call",
            Doing::Rest(_) => "rest",
            Doing::Reel(_) => "reel",
            Doing::Turn(_) => "turn",
        }
    }

    fn clip(self) -> &'static str {
        match self {
            Doing::Wait | Doing::Rouse(_) | Doing::Rest(_) | Doing::Fade(_) | Doing::Gone(..) | Doing::Rise(_) => "float",
            Doing::Stalk(_) => "glide",
            Doing::Draw(t, ..) if t < 0.34 => "draw",
            Doing::Draw(..) => "poise",
            Doing::Rake(..) | Doing::Lunge(..) => "rake",
            Doing::Lift(_) => "lift",
            Doing::Wail(_) | Doing::Turn(_) => "wail",
            Doing::Toss(_) => "toss",
            Doing::Coil(_) => "coil",
            Doing::Sweep(..) => "whirl",
            Doing::Open(_) => "open",
            Doing::Hold(..) => "clasp",
            Doing::Call(_) => "call",
            Doing::Reel(_) => "reel",
        }
    }
}

/// One of her flowers: hanging, then gone at you.
#[derive(Clone, Copy, Debug)]
struct Petal {
    pos: Vec2,
    vel: Vec2,
    /// Where it hangs, from her; how long till it goes (below 0: gone).
    hang: Vec2,
    wait: f32,
    age: f32,
}

/// One of the wedding party: crossing, crawling or adrift.
#[derive(Clone, Copy, Debug)]
struct Guest {
    pos: Vec2,
    way: f32,
    low: bool,
    /// How long till it comes; how long it's been here; cut down (s).
    wait: f32,
    age: f32,
    cut: f32,
}

/// A ring of her scream.
#[derive(Clone, Copy, Debug)]
struct Ring {
    at: Vec2,
    age: f32,
    struck: bool,
}

// ---- her numbers ----

/// The shares of her health her second and third verses begin at.
const TURNS: [f32; 2] = [0.6, 0.28];
/// Nearer than this, she's crowded, and does what she'll do sooner; this
/// share of her health taken off her while she's only coming on, and she
/// answers it at once.
const CROWDED: f32 = 58.0;
const PRESSED: f32 = 0.028;
/// Everything she shows first, by verse: this much as long.
const HASTE: [f32; 3] = [1.0, 0.9, 0.8];
/// Between one thing and the next (s), by verse.
const PAUSE: [f32; 3] = [0.85, 0.55, 0.32];
/// Coming on: this fast, keeping this far off.
const DRIFT: f32 = 92.0;
const KEEP: f32 = 88.0;
/// Hanging this far off the ground.
const HOVER: f32 = 4.0;

/// Her nails: shown this long (a pass that follows on: shorter; the last of
/// several: held); how fast she comes, how far past you; what they do.
const DRAW: (f32, f32, f32) = (0.68, 0.42, 0.78);
const RUSH: (f32, f32) = (440.0, 62.0);
const NAILS: f32 = 30.0;
/// Her wail: her veil lifted this long, rings this far apart, how many by
/// verse; how fast, how far they go; what one does. This many good blows
/// while she lifts it, and it's stopped (a blow that takes this much or
/// more is one, whatever's swung; less, so much of one).
const LIFT: f32 = 1.15;
const RINGS: (f32, [u32; 3]) = (0.55, [2, 3, 4]);
const RING: (f32, f32) = (310.0, 215.0);
const WAIL: f32 = 30.0;
const HUSHED: (f32, f32) = (2.0, 10.0);
/// Her flowers: thrown in this long, this many by verse; the first goes
/// this long after, the rest this far apart; how each trembles first (s);
/// how fast it goes, for how long; what it does.
const TOSS: f32 = 0.62;
const FLOWERS: [usize; 3] = [5, 7, 9];
const PETAL_GOES: (f32, f32) = (0.75, 0.34);
const TREMBLE: f32 = 0.34;
const PETAL: (f32, f32) = (285.0, 1.6);
const PETAL_HIT: f32 = 22.0;
/// Her train: wound up this long, swept this long; how far it reaches, how
/// high off the ground; what it does.
const COIL: f32 = 0.6;
const SWEEP: f32 = 0.5;
/// It catches you for only this much of that: less than a jump lasts.
const CATCHES_FOR: f32 = 0.33;
const TRAIN: (f32, f32) = (84.0, 13.0);
const TRAIN_HIT: f32 = 28.0;
/// Her arms: open this long, the lunge, how fast; held this long, broken by
/// this many tries; what her kiss does, and gives her (a share).
const OPEN: f32 = 0.82;
const LUNGE: (f32, f32) = (0.27, 460.0);
const HOLD: f32 = 1.15;
const STRUGGLE: u32 = 4;
const KISS: f32 = 46.0;
const MENDS: f32 = 0.03;
/// Gone: fading, away (motes where she'll be), back.
const VANISH: (f32, f32, f32) = (0.34, 0.62, 0.2);
/// The party: how many by verse, this far apart (s), from this far off, how
/// fast; how high a crawler stands, how far up a drifter hangs, how wide
/// they are; what one does.
const PARTY: ([usize; 3], f32) = ([4, 5, 7], 1.05);
const GUEST_FROM: f32 = 250.0;
const GUEST: f32 = 150.0;
const CRAWLS: f32 = 19.0;
const DRIFTS: (f32, f32) = (38.0, 74.0);
const GUEST_WIDE: f32 = 7.0;
const GUEST_HIT: f32 = 24.0;
/// This share of her health taken off her and she reels, this long; a
/// portrait gone, this long.
const POSTURE: f32 = 0.15;
/// And not again for this long.
const STEELED: f32 = 14.0;
const REEL: f32 = 1.4;
const BEREFT: f32 = 2.4;
/// A portrait holds her from this far.
const HOLDS: f32 = 950.0;
/// The wall behind it hotter than this (°C over the air), a portrait takes
/// light.
const CATCHES: i16 = 150;

static MOTES: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter {
    count: 2.0,
    life: (0.35, 0.8),
    colors: vec![(235, 246, 255), (164, 200, 230), (84, 108, 150)],
    speed: 34.0,
    spread: 3.14,
    gravity: -14.0,
    drag: 2.0,
    size: 1.0,
    jitter: 6.0,
    glow: true,
});
static DRAWN_IN: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter { count: 1.0, life: (0.3, 0.4), colors: vec![(84, 108, 150), (190, 220, 240), (255, 255, 255)], speed: 190.0, spread: 0.05, gravity: 0.0, drag: 0.0, size: 1.0, jitter: 0.0, glow: true });
static DEAD_ROSE: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter { count: 5.0, life: (0.25, 0.7), colors: vec![(150, 50, 60), (90, 24, 38), (40, 12, 22)], speed: 70.0, spread: 3.14, gravity: 120.0, drag: 2.5, size: 1.0, jitter: 0.0, glow: false });
static CANVAS_BURNS: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter { count: 26.0, life: (0.4, 1.3), colors: vec![(255, 230, 150), (240, 130, 50), (90, 40, 30)], speed: 60.0, spread: 3.14, gravity: -50.0, drag: 1.6, size: 1.0, jitter: 14.0, glow: true });

/// What she'll do next: how likely each is, by how far off you are, how far
/// over her, which verse she's in; not what she's just done, if there's
/// anything else (`roll`: 0..1).
fn choose(verse: u8, dist: f32, above: f32, ready: &[f32; ACTS], last: Option<Act>, roll: f32) -> Act {
    let near = |a: f32, b: f32| if (a..b).contains(&dist) { 1.0 } else { 0.0 };
    let want = |a: Act| match a {
        Act::Nails => 0.6 + 2.4 * near(50.0, 290.0),
        Act::Wail => 1.8 * near(0.0, 190.0),
        Act::Flowers => 0.4 + 1.6 * near(70.0, 320.0),
        // (Up on something, her train can't reach you, nor her arms.)
        Act::Train => if above < 24.0 { 4.0 * near(0.0, 78.0) } else { 0.0 },
        Act::Arms => if above < 40.0 { 2.0 * near(0.0, 118.0) } else { 0.0 },
        Act::Vanish => 0.7 + 3.0 * near(230.0, 9999.0) + if above > 60.0 { 2.5 } else { 0.0 },
        Act::Party => if verse >= 2 { 2.6 } else { 0.0 },
    };
    let weigh = |i: usize| {
        if ready[i] > 0.0 {
            return 0.0;
        }
        want(ALL[i]) * if last == Some(ALL[i]) { 0.12 } else { 1.0 }
    };
    let all: f32 = (0..ACTS).map(weigh).sum();
    let mut left = roll.clamp(0.0, 0.9999) * all;
    for (i, act) in ALL.into_iter().enumerate() {
        let w = weigh(i);
        if w > 0.0 && left < w {
            return act;
        }
        left -= w;
    }
    Act::Nails
}

/// How much of a blow gets to her, by how many portraits hold her.
fn held(portraits: usize, ward: f32, most: usize) -> f32 {
    (1.0 - ward * portraits.min(most) as f32).max(0.1)
}

/// The verse she's in, at a share of her health (never back to an earlier).
fn verse_at(share: f32, now: u8) -> u8 {
    now.max(1 + TURNS.iter().filter(|t| share <= **t).count() as u8)
}

impl Bride {
    /// What she's doing, in a word; her verse; how many portraits hold her
    /// (a scenario's log).
    pub fn doing(&self) -> &'static str {
        self.doing.name()
    }
    pub fn verse(&self) -> u8 {
        self.verse
    }
    pub fn holds(&self) -> usize {
        self.portraits.len()
    }
    /// The nearest of her flowers in flight, and her guests (where, low).
    pub fn flower_near(&self, p: Vec2) -> Option<Vec2> {
        self.petals.iter().filter(|f| f.wait <= 0.0).map(|f| f.pos).min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
    }
    pub fn guests(&self) -> impl Iterator<Item = (Vec2, bool, f32)> + '_ {
        self.guests.iter().filter(|g| g.wait <= 0.0 && g.cut <= 0.0).map(|g| (g.pos, g.low, g.way))
    }

    fn begin(&mut self, act: Act, roll: f32) -> Doing {
        self.pressed = 0.0;
        self.last = Some(act);
        self.ready[act as usize] = act.every();
        let v = self.verse;
        match act {
            Act::Nails => {
                let more = v - 1;
                Doing::Draw(0.0, more, DRAW.0)
            }
            Act::Wail => {
                self.lifted = 0.0;
                Doing::Lift(0.0)
            }
            Act::Flowers => Doing::Toss(0.0),
            Act::Train => Doing::Coil(0.0),
            Act::Arms => Doing::Open(0.0),
            Act::Vanish => {
                // (What she comes back with: later on, anything near.)
                self.after = Some(match (v, (roll * 97.0).fract()) {
                    (1, _) => Act::Nails,
                    (_, r) if r < 0.4 => Act::Nails,
                    (_, r) if r < 0.7 => Act::Arms,
                    _ => Act::Train,
                });
                Doing::Fade(0.0)
            }
            Act::Party => Doing::Call(0.0),
        }
    }
}

impl CustomCreature for Bride {
    const NAME: &'static str = "bride";

    fn build(app: &mut App) {
        app.init_resource::<Behind>()
            .init_resource::<Before>()
            .add_observer(on_spawn)
            .add_systems(FixedUpdate, (think, flying).chain().in_set(CustomSet::Think))
            .add_systems(FixedUpdate, (struck.after(crate::combat::Hits), portraits.after(crate::combat::Hits), on_death.in_set(TickSet::Bodies)))
            .add_systems(Update, (fade_in, draw).after(crate::creatures::body::elements::tint));
    }
}

fn on_spawn(add: On<Add, Bride>, mut commands: Commands) {
    let e = add.entity;
    let seed = e.to_bits();
    let mut drapes = Drapes::default();
    let gown = ((158, 172, 190), (92, 104, 130));
    // Her train, off the back of her waist, along the floor.
    drapes.own(Arc::new(ClothDef { color: gown.0, lining: gown.1, cols: 7, rows: 24, gap: 2.4, pin: (-8.0, -1.0, -3.0), torn: 0.45, weight: 0.6, front: false, behind: 260.0, arc: (-5.0, 120.0) }), seed);
    // Her long veil, off the back of her crown.
    drapes.own(Arc::new(ClothDef { color: (128, 144, 170), lining: (80, 92, 118), cols: 5, rows: 17, gap: 2.2, pin: (-4.5, -0.5, 23.0), torn: 0.55, weight: 0.35, front: false, behind: 170.0, arc: (0.0, 150.0) }), seed ^ 7);
    commands.entity(e).insert((Phasing, drapes));
}

fn solid(sim: &SimWorld, p: Vec2) -> bool {
    sim.world.get(CellPos::from_world(p.x, p.y)).is_none_or(|c| !c.is_air() && matches!(sim.world.materials().phys(c.material).kind, Kind::Static | Kind::Powder))
}

/// Whether she'd be in rock, there.
fn walled_in(sim: &SimWorld, at: Vec2, half: Vec2) -> bool {
    [(0.0, 0.0), (0.0, 0.8), (0.0, -0.6), (0.8, 0.0), (-0.8, 0.0)].iter().any(|&(x, y)| solid(sim, at + half * Vec2::new(x, y)))
}

/// The ground under a place (its top), looked for this far down.
fn ground(sim: &SimWorld, p: Vec2) -> Option<f32> {
    (0..140).map(|d| p.y.floor() - d as f32).find(|&y| solid(sim, Vec2::new(p.x, y))).map(|y| y + 1.0)
}

/// How far a scream gets from `at`, all the way round.
fn sounding(sim: &SimWorld, at: Vec2) -> Vec<f32> {
    (0..SPOKES)
        .map(|i| {
            let way = Vec2::from_angle(std::f32::consts::TAU * i as f32 / SPOKES as f32);
            let mut r = 6.0;
            while r < RING.1 && !solid(sim, at + way * r) {
                r += 2.0;
            }
            r
        })
        .collect()
}
const SPOKES: usize = 180;

/// Her mouth, from her middle.
fn mouth(face: f32) -> Vec2 {
    Vec2::new(3.0 * face, 19.0)
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn think(
    mut commands: Commands,
    sim: Res<SimWorld>,
    (mut sparks, mut trauma): (ResMut<crate::vfx::Sparks>, ResMut<crate::fx::Trauma>),
    mut brides: Query<(Entity, &mut Bride, &mut Animator, &mut Health, &Boss, &mut Drapes)>,
    mut bodies: Query<(Entity, &mut Kinematics, Option<&Team>, Option<&Controls>, Option<&Invulnerable>), Or<(With<Health>, With<Bride>)>>,
    mut swings: MessageReader<crate::combat::MeleeRequest>,
    mut hits: MessageWriter<Hit>,
    mut sounds: MessageWriter<PlaySound>,
    mut flares: MessageWriter<crate::fx::Flare>,
) {
    let swung: Vec<Entity> = swings.read().filter(|s| s.fresh).map(|s| s.attacker).collect();
    let tick = sim.world.tick();
    for (e, mut b, mut anim, mut health, boss, mut drapes) in &mut brides {
        let b = &mut *b;
        let Ok((_, k, ..)) = bodies.get(e) else { continue };
        let (mut pos, half, facing) = (k.body.pos, k.body.half, if k.loco.facing < 0.0 { -1.0 } else { 1.0 });
        let home = *b.home.get_or_insert(pos);
        let roll = |salt: u64| (platypus_sim::rng::hash(&[tick, e.to_bits(), salt]) % 10_000) as f32 / 10_000.0;
        let target = bodies
            .iter()
            .filter(|(o, _, t, ..)| *o != e && t.is_some_and(|t| t.hunted()))
            .map(|(o, ok, _, c, i)| (o, ok.body.pos, ok.body.half, c.is_some_and(|c| c.0.dash || c.0.jump), i.is_some_and(|i| i.dodge)))
            .min_by(|x, y| x.1.distance(pos).total_cmp(&y.1.distance(pos)));
        let mut face = facing;
        let toward = target.map_or(facing, |(_, tp, ..)| if tp.x < pos.x { -1.0 } else { 1.0 });
        // Not fought (yet, or any more): home, whole, waiting.
        if !boss.fighting && b.doing != Doing::Wait {
            let blank = Bride { ward: b.ward, most: b.most, torn: b.torn, only: b.only, home: Some(home), portraits: std::mem::take(&mut b.portraits), ..default() };
            *b = blank;
            drapes.shift(home - pos);
            pos = home;
        }
        for r in &mut b.ready {
            *r -= DT;
        }
        b.threads -= DT;
        b.steeled -= DT;
        if b.steeled > 0.0 {
            b.taken = 0.0;
        }
        health.ward.taken = held(b.portraits.len(), b.ward, b.most);
        let v = (b.verse as usize - 1).min(2);
        let haste = HASTE[v];
        let share = health.hp / health.max;
        // Another verse: she'll have it said, whatever she was doing (not
        // with someone in her arms).
        let next_verse = verse_at(share, b.verse);
        if next_verse > b.verse && !matches!(b.doing, Doing::Hold(..) | Doing::Gone(..) | Doing::Wait) {
            b.verse = next_verse;
            b.doing = Doing::Turn(0.0);
            b.rings.clear();
            b.taken = 0.0;
            sounds.write(PlaySound::at("wraith_wail", pos).pitch(0.62).volume(1.0));
            trauma.0 = (trauma.0 + 0.5).min(1.0);
            sparks.emit(&MOTES, 60, pos + mouth(facing), Vec2::Y, Vec2::ZERO);
        }
        // Struck enough, she reels.
        if b.taken > health.max * POSTURE && !matches!(b.doing, Doing::Reel(_) | Doing::Turn(_) | Doing::Gone(..) | Doing::Fade(_) | Doing::Hold(..) | Doing::Wait | Doing::Rouse(_)) {
            b.doing = Doing::Reel(REEL);
            b.steeled = STEELED;
            b.taken = 0.0;
            b.rings.clear();
            sounds.write(PlaySound::at("wraith_wail", pos).pitch(1.5).volume(0.9));
        }
        let mut vel = Vec2::ZERO;
        let mut shows = 0.94;
        let doing = b.doing;
        let floor = ground(&sim, pos);
        let hang = floor.map(|f| f + half.y + HOVER);
        // (Settling back to where she hangs, over the floor.)
        let settle = |pos: Vec2| hang.map_or(0.0, |y| ((y - pos.y) * 5.0).clamp(-90.0, 90.0));
        let next = match doing {
            Doing::Wait => {
                b.verse = 1;
                shows = 0.6;
                vel.y = settle(pos) * 0.5;
                if boss.fighting {
                    sounds.write(PlaySound::at("wraith_wail", pos).pitch(0.8).volume(0.8));
                    Doing::Rouse(0.0)
                } else {
                    doing
                }
            }
            Doing::Rouse(t) => {
                face = if t > 0.5 { toward } else { facing };
                vel.y = settle(pos);
                if t >= 1.5 { Doing::Stalk(0.5) } else { Doing::Rouse(t + DT) }
            }
            Doing::Stalk(left) => {
                face = toward;
                let Some((_, tp, th, ..)) = target else { continue };
                // A little way off, over the ground there; on the side she's
                // on, if there's room.
                let feet = ground(&sim, tp).filter(|f| tp.y - th.y - f < 60.0).unwrap_or(tp.y - th.y);
                let spot = |side: f32, off: f32| Vec2::new(tp.x + side * off, feet + half.y + HOVER);
                let to = [(-toward, KEEP), (-toward, KEEP * 0.55), (toward, KEEP), (toward, KEEP * 0.55)].into_iter().map(|(s, o)| spot(s, o)).find(|p| !walled_in(&sim, *p, half)).unwrap_or(pos);
                let d = to - pos;
                vel = d.normalize_or_zero() * DRIFT * (1.0 + 0.15 * v as f32) * (d.length() / 24.0).min(1.0);
                // (Through a wall, quicker: nothing comes out of there.)
                let inside = walled_in(&sim, pos, half);
                if inside {
                    vel *= 1.7;
                    shows = 0.4;
                }
                // Crowded, she won't wait; cut at, she won't stand for it:
                // her train round your ankles, or she's behind you.
                let near = tp.distance(pos) < CROWDED;
                let left = left - if near { DT * 1.6 } else { 0.0 };
                let answer = b.pressed > health.max * PRESSED && !inside && b.only.is_none();
                if answer {
                    let act = if b.ready[Act::Vanish as usize] <= 0.0 && roll(11) < 0.5 { Act::Vanish } else { Act::Train };
                    b.begin(act, roll(12))
                } else if left <= 0.0 && !inside && !(b.petals.iter().any(|p| p.wait > 0.0) && b.verse == 1) {
                    let act = b.only.unwrap_or_else(|| choose(b.verse, tp.distance(pos), tp.y - th.y - (pos.y - half.y), &b.ready, b.last, roll(1)));
                    b.begin(act, roll(2))
                } else {
                    Doing::Stalk(left - DT)
                }
            }
            Doing::Draw(t, more, holds) => {
                if t < holds * haste - 0.12 {
                    face = toward;
                }
                vel = Vec2::new(-face * 26.0, settle(pos));
                if t == 0.0 {
                    sounds.write(PlaySound::at("snarl", pos).pitch(1.9).volume(0.7));
                }
                if t + DT >= holds * haste {
                    let to = target.map_or(pos + Vec2::X * face * 100.0, |(_, tp, ..)| tp);
                    // (Not into the ground, and not nearly straight up.)
                    let mut way = (to - pos).normalize_or(Vec2::X * face);
                    if way.x.abs() < 0.4 {
                        way = Vec2::new(0.4 * face, way.y.signum() * 0.917);
                    }
                    let long = ((to.distance(pos) + RUSH.1).clamp(120.0, 330.0)) / RUSH.0;
                    sounds.write(PlaySound::at("swing_heavy", pos).pitch(1.3).volume(1.0));
                    face = way.x.signum();
                    Doing::Rake(0.0, more, way, long, false)
                } else {
                    Doing::Draw(t + DT, more, holds)
                }
            }
            Doing::Rake(t, more, way, long, struck) => {
                face = way.x.signum();
                vel = way * RUSH.0 * (1.0 - 0.7 * (t / long).powi(4));
                if let Some(f) = floor {
                    vel.y = vel.y.max((f + half.y * 0.72 - pos.y) / DT * 0.2);
                }
                let mut now = struck;
                if let Some((who, tp, th, _, dodges)) = target
                    && !struck
                    && !dodges
                    && ((tp - pos - Vec2::new(face * 13.0, 0.0)).abs() - th - Vec2::new(13.0, 20.0)).max_element() < 0.0
                {
                    now = true;
                    let away = Vec2::new(face, 0.45).normalize();
                    hits.write(Hit { by: Some(e), target: who, damage: NAILS, harm: Harm::Slash, knock: away * 230.0, stun: 0.22, at: tp, dir: away, weight: 1.2, crit: false });
                }
                sparks.emit(&MOTES, 1, pos - way * 14.0, -way, Vec2::ZERO);
                if t + DT < long {
                    Doing::Rake(t + DT, more, way, long, now)
                } else if more > 0 {
                    Doing::Draw(0.0, more - 1, if more == 1 { DRAW.2 } else { DRAW.1 })
                } else {
                    Doing::Rest(0.6)
                }
            }
            Doing::Lift(t) => {
                face = toward;
                vel.y = settle(pos);
                if t == 0.0 {
                    b.lifted = 0.0;
                    sounds.write(PlaySound::at("groan", pos).pitch(1.9).volume(0.8));
                }
                let m = pos + mouth(face);
                // (The air drawn in to her.)
                for i in 0..3 {
                    let a = roll(20 + i) * std::f32::consts::TAU;
                    let from = m + Vec2::from_angle(a) * (34.0 + 40.0 * roll(30 + i));
                    if !solid(&sim, from) {
                        sparks.emit(&DRAWN_IN, 1, from, m - from, Vec2::ZERO);
                    }
                }
                if b.lifted >= HUSHED.0 {
                    b.taken = 0.0;
                    sounds.write(PlaySound::at("wraith_wail", pos).pitch(1.6).volume(0.9));
                    Doing::Reel(REEL)
                } else if t + DT >= LIFT * haste {
                    b.fan = sounding(&sim, m);
                    Doing::Wail(0.0)
                } else {
                    Doing::Lift(t + DT)
                }
            }
            Doing::Wail(t) => {
                let n = RINGS.1[v];
                let m = pos + mouth(face);
                let beat = |t: f32| (t / RINGS.0).floor() as i32;
                if t == 0.0 || (beat(t) != beat(t - DT) && beat(t) < n as i32) {
                    b.rings.push(Ring { at: m, age: 0.0, struck: false });
                    sounds.write(PlaySound::at("wraith_wail", pos).pitch(1.15 + 0.1 * beat(t) as f32).volume(1.0));
                    sounds.write(PlaySound::at("groan", pos).pitch(2.4).volume(0.8));
                    trauma.0 = (trauma.0 + 0.35).min(0.8);
                    flares.write(crate::fx::Flare { at: m, color: [0.7, 0.95, 1.3], life: 0.25 });
                }
                if t + DT >= RINGS.0 * n as f32 + 0.25 { Doing::Rest(1.35) } else { Doing::Wail(t + DT) }
            }
            Doing::Toss(t) => {
                face = toward;
                vel.y = settle(pos);
                let when = TOSS * 0.72;
                if t < when && t + DT >= when {
                    let n = FLOWERS[v];
                    let up = pos + Vec2::new(5.0 * face, 26.0);
                    for i in 0..n {
                        let a = std::f32::consts::PI * (0.12 + 0.76 * i as f32 / (n - 1) as f32);
                        b.petals.push(Petal { pos: up, vel: Vec2::ZERO, hang: Vec2::new(a.cos() * 40.0, 30.0 + a.sin() * 24.0), wait: PETAL_GOES.0 + PETAL_GOES.1 * i as f32, age: 0.0 });
                    }
                    sparks.emit(&DEAD_ROSE, 16, up, Vec2::Y, Vec2::ZERO);
                    sounds.write(PlaySound::at("swing_light", up).pitch(0.8));
                }
                if t + DT >= TOSS + 0.2 { Doing::Stalk(if v == 0 { 1.2 } else { PAUSE[v] }) } else { Doing::Toss(t + DT) }
            }
            Doing::Coil(t) => {
                vel.y = settle(pos);
                if t == 0.0 {
                    sounds.write(PlaySound::at("swing_heavy", pos).pitch(0.5).volume(0.6));
                }
                if t + DT >= COIL * haste {
                    sounds.write(PlaySound::at("swing_heavy", pos).pitch(0.75).volume(1.0));
                    Doing::Sweep(0.0, false)
                } else {
                    Doing::Coil(t + DT)
                }
            }
            Doing::Sweep(t, struck) => {
                vel.y = settle(pos);
                let mut now = struck;
                let reach = TRAIN.0 * (t / 0.1).min(1.0);
                if let (Some((who, tp, th, _, dodges)), Some(f)) = (target, floor)
                    && !struck
                    && t < CATCHES_FOR
                    && !dodges
                    && (tp.x - pos.x).abs() - th.x < reach
                    && (-20.0..TRAIN.1).contains(&(tp.y - th.y - f))
                    && unwalled(&sim, Vec2::new(pos.x, f + 6.0), Vec2::new(tp.x, f + 6.0))
                {
                    now = true;
                    let away = Vec2::new((tp.x - pos.x).signum(), 0.9).normalize();
                    hits.write(Hit { by: Some(e), target: who, damage: TRAIN_HIT, harm: Harm::Blunt, knock: away * 250.0, stun: 0.25, at: Vec2::new(tp.x, f + 6.0), dir: away, weight: 1.0, crit: false });
                }
                if t + DT >= SWEEP {
                    // (Later on, she's gone again before you're at her.)
                    if b.only.is_none() && b.verse >= 2 && b.ready[Act::Vanish as usize] <= 0.0 && roll(3) < 0.45 { b.begin(Act::Vanish, roll(4)) } else { Doing::Rest(0.6) }
                } else {
                    Doing::Sweep(t + DT, now)
                }
            }
            Doing::Open(t) => {
                if t < OPEN * haste - 0.1 {
                    face = toward;
                }
                vel = Vec2::new(face * 16.0, settle(pos));
                if t == 0.0 {
                    sounds.write(PlaySound::at("necro_chant", pos).pitch(1.7).volume(0.8));
                }
                if t + DT >= OPEN * haste {
                    let way = target.map_or(Vec2::X * face, |(_, tp, ..)| Vec2::new(face, ((tp.y - pos.y) / (tp.x - pos.x).abs().max(20.0)).clamp(-0.5, 0.5)).normalize());
                    sounds.write(PlaySound::at("swing_heavy", pos).pitch(1.0));
                    Doing::Lunge(0.0, way)
                } else {
                    Doing::Open(t + DT)
                }
            }
            Doing::Lunge(t, way) => {
                vel = way * LUNGE.1;
                if let Some(f) = floor {
                    vel.y = vel.y.max((f + half.y * 0.8 - pos.y) / DT * 0.2);
                }
                let caught = target.filter(|&(_, tp, th, _, dodges)| !dodges && ((tp - pos - Vec2::new(face * 9.0, 0.0)).abs() - th - Vec2::new(8.0, 18.0)).max_element() < 0.0);
                if let Some((who, tp, ..)) = caught {
                    b.fought = (0, true);
                    sounds.write(PlaySound::at("frost_set", tp).pitch(0.8).volume(1.0));
                    Doing::Hold(0.0, who)
                } else if t + DT >= LUNGE.0 {
                    Doing::Rest(1.4)
                } else {
                    Doing::Lunge(t + DT, way)
                }
            }
            Doing::Hold(t, who) => {
                vel.y = settle(pos);
                let tries = target.filter(|x| x.0 == who).is_some_and(|x| x.3) || swung.contains(&who);
                if tries && !b.fought.1 {
                    b.fought.0 += 1;
                    sparks.emit(&MOTES, 6, pos + Vec2::new(face * 9.0, 4.0), Vec2::X * face, Vec2::ZERO);
                }
                b.fought.1 = tries;
                match bodies.get_mut(who) {
                    Ok((_, mut tk, ..)) => {
                        let to = pos + Vec2::new(face * 10.0, 2.0);
                        let tk = &mut *tk;
                        let pull = ((to - tk.body.pos) / 0.06).clamp_length_max(420.0);
                        tk.loco.knock(&mut tk.body, pull, 0.08);
                        let at = tk.body.pos;
                        if b.fought.0 >= STRUGGLE {
                            tk.loco.knock(&mut tk.body, Vec2::new(face * 190.0, 90.0), 0.08);
                            sounds.write(PlaySound::at("wraith_wail", pos).pitch(1.7).volume(0.8));
                            Doing::Reel(REEL * 0.6)
                        } else if t + DT >= HOLD {
                            let away = Vec2::new(face, 0.5).normalize();
                            hits.write(Hit { by: Some(e), target: who, damage: KISS, harm: Harm::Frost, knock: away * 260.0, stun: 0.3, at, dir: away, weight: 1.8, crit: false });
                            health.hp = (health.hp + health.max * MENDS).min(health.max);
                            sparks.emit(&MOTES, 30, at, -away, Vec2::ZERO);
                            flares.write(crate::fx::Flare { at, color: [0.7, 1.0, 1.4], life: 0.3 });
                            Doing::Rest(0.9)
                        } else {
                            Doing::Hold(t + DT, who)
                        }
                    }
                    _ => Doing::Rest(0.5),
                }
            }
            Doing::Fade(t) => {
                vel.y = settle(pos) + 10.0;
                shows = 0.0;
                sparks.emit(&MOTES, 2, pos + Vec2::new(0.0, half.y * (2.0 * roll(5) - 1.0)), Vec2::Y, Vec2::ZERO);
                if t == 0.0 {
                    sounds.write(PlaySound::at("frost_set", pos).pitch(0.6).volume(0.8));
                }
                if t + DT < VANISH.0 {
                    Doing::Fade(t + DT)
                } else {
                    // Behind them, or before, or either side further off:
                    // where there's room, and nothing between.
                    let to = target.and_then(|(who, tp, th, ..)| {
                        let back = bodies.get(who).map_or(1.0, |(_, tk, ..)| if tk.loco.facing < 0.0 { 1.0 } else { -1.0 });
                        let f = ground(&sim, tp).filter(|f| tp.y - th.y - f < 90.0).unwrap_or(tp.y - th.y);
                        [back * 64.0, -back * 64.0, back * 40.0, -back * 40.0, back * 96.0, -back * 96.0]
                            .into_iter()
                            .map(|x| Vec2::new(tp.x + x, f + half.y + HOVER))
                            .find(|p| !walled_in(&sim, *p, half) && unwalled(&sim, *p, tp))
                    });
                    Doing::Gone(0.0, to.unwrap_or(pos))
                }
            }
            Doing::Gone(t, to) => {
                shows = 0.0;
                b.alpha = 0.0;
                let up = to + Vec2::new(half.x * (2.0 * roll(6) - 1.0), half.y * (2.0 * roll(7) - 1.0));
                sparks.emit(&DRAWN_IN, 1, up + Vec2::from_angle(roll(8) * 6.3) * 40.0, up - (up + Vec2::from_angle(roll(8) * 6.3) * 40.0), Vec2::ZERO);
                sparks.emit(&MOTES, 1, up, Vec2::Y, Vec2::ZERO);
                if t == 0.0 {
                    sounds.write(PlaySound::at("wraith_wail", to).pitch(1.9).volume(0.35));
                }
                if t + DT >= VANISH.1 * haste {
                    drapes.shift(to - pos);
                    pos = to;
                    face = target.map_or(face, |(_, tp, ..)| if tp.x < pos.x { -1.0 } else { 1.0 });
                    sparks.emit(&MOTES, 24, pos, Vec2::Y, Vec2::ZERO);
                    Doing::Rise(0.0)
                } else {
                    Doing::Gone(t + DT, to)
                }
            }
            Doing::Rise(t) => {
                face = toward;
                vel.y = settle(pos);
                if t + DT >= VANISH.2 {
                    let act = b.after.take().unwrap_or(Act::Nails);
                    b.begin(act, roll(9))
                } else {
                    Doing::Rise(t + DT)
                }
            }
            Doing::Call(t) => {
                face = toward;
                // (Up over it all, to watch.)
                vel.y = hang.map_or(0.0, |y| ((y + 26.0 - pos.y) * 3.0).clamp(-70.0, 70.0));
                let n = PARTY.0[v];
                if t == 0.0 {
                    sounds.write(PlaySound::at("necro_chant", pos).pitch(0.8).volume(1.0));
                    if let Some((_, tp, th, ..)) = target {
                        let f = ground(&sim, tp).unwrap_or(tp.y - th.y);
                        // From behind her, across to you and past.
                        let way = toward;
                        for i in 0..n {
                            // (Never three of a kind together.)
                            let mut low = roll(40 + i as u64) < 0.5;
                            if i >= 2 {
                                let g = &b.guests[b.guests.len() - 2..];
                                if g[0].low == g[1].low {
                                    low = !g[0].low;
                                }
                            }
                            let y = if low { CRAWLS / 2.0 } else { (DRIFTS.0 + DRIFTS.1) / 2.0 };
                            b.guests.push(Guest { pos: Vec2::new(tp.x - way * GUEST_FROM, f + y), way, low, wait: 0.9 + PARTY.1 * haste * i as f32, age: 0.0, cut: 0.0 });
                        }
                    }
                }
                let last = 0.9 + PARTY.1 * haste * n as f32;
                if t + DT >= last { Doing::Rest(0.7) } else { Doing::Call(t + DT) }
            }
            Doing::Rest(left) => {
                b.pressed = 0.0;
                vel.y = settle(pos);
                if left <= 0.0 { Doing::Stalk(PAUSE[v]) } else { Doing::Rest(left - DT) }
            }
            Doing::Reel(left) => {
                vel.y = settle(pos) * 0.6;
                (b.taken, b.pressed) = (0.0, 0.0);
                if left <= 0.0 { Doing::Stalk(PAUSE[v] * 0.6) } else { Doing::Reel(left - DT) }
            }
            Doing::Turn(t) => {
                face = toward;
                vel.y = hang.map_or(0.0, |y| ((y + 10.0 - pos.y) * 4.0).clamp(-60.0, 60.0));
                sparks.emit(&MOTES, 2, pos, Vec2::Y, Vec2::ZERO);
                if t + DT >= 1.5 {
                    // (What her new verse has that the last didn't, first.)
                    let act = if b.verse == 2 { Act::Party } else { Act::Vanish };
                    if b.only.is_none() { b.begin(act, roll(10)) } else { Doing::Stalk(0.3) }
                } else {
                    Doing::Turn(t + DT)
                }
            }
        };
        // Gone, or turning to another verse: nothing touches her.
        if matches!(next, Doing::Gone(..) | Doing::Turn(_)) {
            commands.entity(e).try_insert(Invulnerable { left: 0.05, hp: health.hp, dodge: false });
        }
        b.doing = next;
        let clip = next.clip();
        if anim.force.as_deref() != Some(clip) {
            anim.play(clip);
        }
        let quick = if shows < b.alpha { 9.0 } else { 7.0 };
        b.alpha += (shows - b.alpha) * (DT * quick).min(1.0);
        for d in &mut drapes.0 {
            d.alpha = b.alpha;
        }
        // (Eased, except when she strikes.)
        let snap = matches!(next, Doing::Rake(..) | Doing::Lunge(..));
        b.vel = if snap { vel } else { b.vel + (vel - b.vel) * (DT * 9.0).min(1.0) };
        if let Ok((_, mut k, ..)) = bodies.get_mut(e) {
            if k.body.pos != pos {
                k.body.pos = pos;
                k.prev_pos = pos;
            }
            k.body.vel = b.vel;
            k.loco.facing = face;
        }
    }
}

/// What she's sent out: her rings, her flowers, her guests.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn flying(
    sim: Res<SimWorld>,
    blades: Res<LiveBlades>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut brides: Query<(Entity, &mut Bride, &Kinematics)>,
    targets: Query<(Entity, &Kinematics, &Team, Option<&Invulnerable>), (With<Health>, Without<Bride>)>,
    mut hits: MessageWriter<Hit>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let cut = |p: Vec2, near: Vec2, me: Entity| blades.0.iter().any(|bl| bl.who != me && bl.cells.iter().any(|c| ((*c - p).abs() - near).max_element() <= 0.0));
    for (e, mut b, k) in &mut brides {
        let b = &mut *b;
        let her = k.body.pos;
        let target = targets.iter().filter(|(_, _, t, _)| t.hunted()).map(|(o, k, _, i)| (o, k.body.pos, k.body.half, i.is_some_and(|i| i.dodge))).min_by(|x, y| x.1.distance(her).total_cmp(&y.1.distance(her)));
        let mut strike = |who: Entity, damage: f32, harm: Harm, at: Vec2, way: Vec2, knock: f32| {
            hits.write(Hit { by: Some(e), target: who, damage, harm, knock: way * knock, stun: 0.16, at, dir: way, weight: 0.9, crit: false });
        };
        // Her scream: a ring meets you where nothing's between.
        for r in &mut b.rings {
            let was = r.age * RING.0;
            r.age += DT;
            let now = r.age * RING.0;
            if let Some((who, tp, th, dodges)) = target
                && !r.struck
                && !dodges
            {
                let d = tp.distance(r.at);
                if d - th.x <= now.min(RING.1) && d + th.x >= was {
                    // (In the lee of something: it goes by.)
                    let seen = unwalled(&sim, r.at, tp) || unwalled(&sim, r.at, tp + Vec2::Y * th.y * 0.7);
                    if seen {
                        r.struck = true;
                        let way = (tp - r.at).normalize_or(Vec2::X);
                        strike(who, WAIL, Harm::Blunt, tp, (way + Vec2::Y * 0.3).normalize(), 210.0);
                    }
                }
            }
        }
        b.rings.retain(|r| r.age * RING.0 < RING.1);
        // Her flowers.
        b.petals.retain_mut(|p| {
            p.age += DT;
            p.wait -= DT;
            if p.wait > 0.0 {
                let to = her + p.hang + Vec2::new(0.0, (p.age * 3.0 + p.hang.x).sin() * 1.5);
                p.pos += (to - p.pos) * (DT * 7.0).min(1.0);
                return true;
            }
            if p.vel == Vec2::ZERO {
                let to = target.map_or(p.pos - Vec2::Y * 50.0, |(_, tp, ..)| tp);
                p.vel = (to - p.pos).normalize_or(Vec2::NEG_Y) * PETAL.0;
                p.age = 0.0;
                sounds.write(PlaySound::at("swing_light", p.pos).pitch(1.5).volume(0.7));
            }
            let from = p.pos;
            p.pos += p.vel * DT;
            let way = p.vel.normalize();
            let met = cut(p.pos, Vec2::splat(5.0), e);
            if met {
                sounds.write(PlaySound::at("swing_light", p.pos).pitch(2.0).volume(0.6));
            }
            let struck = target.filter(|&(_, tp, th, dodges)| !dodges && ((p.pos - tp).abs() - th - 2.0).max_element() < 0.0);
            if let Some((who, ..)) = struck.filter(|_| !met) {
                strike(who, PETAL_HIT, Harm::Pierce, p.pos, way, 120.0);
            }
            let rock = solid(&sim, p.pos) || solid(&sim, from.lerp(p.pos, 0.5));
            let over = met || struck.is_some() || rock || p.age > PETAL.1;
            if over {
                sparks.emit(&DEAD_ROSE, 7, from, -way, Vec2::ZERO);
            }
            !over
        });
        // Her guests.
        b.guests.retain_mut(|g| {
            g.wait -= DT;
            if g.wait > 0.0 {
                return true;
            }
            if g.age == 0.0 {
                sounds.write(PlaySound::at("groan", g.pos).pitch(if g.low { 0.8 } else { 1.7 }).volume(0.5));
            }
            g.age += DT;
            if g.cut > 0.0 {
                g.cut += DT;
                return g.cut < 0.35;
            }
            g.pos.x += g.way * GUEST * DT;
            let tall = if g.low { CRAWLS } else { DRIFTS.1 - DRIFTS.0 } / 2.0;
            let size = Vec2::new(GUEST_WIDE, tall);
            if g.age > 0.3 && cut(g.pos, size, e) {
                g.cut = DT;
                sparks.emit(&MOTES, 18, g.pos, Vec2::X * -g.way, Vec2::ZERO);
                sounds.write(PlaySound::at("wraith_wail", g.pos).pitch(2.2).volume(0.3));
            } else if let Some((who, tp, th, false)) = target
                && g.age > 0.3
                && ((g.pos - tp).abs() - th - size + 2.0).max_element() < 0.0
            {
                g.cut = DT;
                strike(who, GUEST_HIT, Harm::Frost, tp, Vec2::new(g.way, 0.4).normalize(), 190.0);
            }
            g.age * GUEST < GUEST_FROM * 2.1
        });
    }
}

/// What each blow took off her: toward her reeling, toward her wail
/// stopped; and her threads, showing where it went.
fn struck(mut felt: MessageReader<crate::combat::Felt>, mut brides: Query<&mut Bride>) {
    for f in felt.read() {
        if let Ok(mut b) = brides.get_mut(f.target) {
            b.taken += f.dealt.max(0.0);
            b.lifted += (f.dealt / HUSHED.1).clamp(0.0, 1.0);
            b.pressed += f.dealt.max(0.0);
            b.threads = 0.7;
        }
    }
}

/// Her portraits: which hang near enough to hold her; a blade through one,
/// a blast or a fire at it, and it's gone (not one you hung yourself).
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn portraits(
    mut commands: Commands,
    crafting: Res<Crafting>,
    sim: Res<SimWorld>,
    blades: Res<LiveBlades>,
    mut blasts: MessageReader<crate::fx::Explosion>,
    hung: Query<(Entity, &Station, &Kinematics), Without<PlayerPlaced>>,
    mut brides: Query<(&mut Bride, &Kinematics, &mut Health, &mut Boss)>,
    (mut sparks, mut trauma): (ResMut<crate::vfx::Sparks>, ResMut<crate::fx::Trauma>),
    mut sounds: MessageWriter<PlaySound>,
) {
    let blasts: Vec<crate::fx::Explosion> = blasts.read().copied().collect();
    let Some(kind) = crafting.station("lady_portrait") else { return };
    let mut left: Vec<Vec2> = Vec::new();
    for (e, s, k) in &hung {
        if s.kind != kind {
            continue;
        }
        let (at, half) = (k.body.pos, k.body.half);
        let slashed = blades.0.iter().any(|b| b.cells.iter().any(|c| ((*c - at).abs() - half).max_element() <= 0.0));
        let blown = blasts.iter().any(|b| at.distance(b.at) < b.radius * 1.4 + 10.0 && unwalled(&sim, b.at, at));
        // (A few places on it felt, a few times a second.)
        let hot = (sim.world.tick() + e.to_bits()) % 5 == 0
            && (-2..=2).any(|x| (-2..=2).any(|y| {
                let p = at + half * Vec2::new(x as f32, y as f32) * 0.45;
                let c = CellPos::from_world(p.x, p.y);
                // (Flames before it, or the wall it's on hot.)
                sim.world.get(c).is_some_and(|c| sim.world.materials().phys(c.material).kind == Kind::Fire) || sim.world.get_bg(c).is_some_and(|c| c.heat > CATCHES)
            }));
        if !(slashed || blown || hot) {
            left.push(at);
            continue;
        }
        commands.entity(e).despawn();
        if slashed && !hot {
            // (Cut to ribbons, it stays on its nail.)
            if let Some(torn) = crafting.station("slashed_portrait") {
                crafting.spawn(&mut commands, torn, at - Vec2::Y * half.y, s.flip);
            }
            sparks.emit(&DEAD_ROSE, 12, at, Vec2::Y, Vec2::ZERO);
        } else {
            sparks.emit(&CANVAS_BURNS, 34, at, Vec2::Y, Vec2::ZERO);
            sounds.write(PlaySound::at("ignite", at));
        }
        sounds.write(PlaySound::at("wraith_wail", at).pitch(1.35).volume(0.9));
        trauma.0 = (trauma.0 + 0.25).min(0.8);
        info!("bride: a portrait gone at ({:.0}, {:.0}) ({})", at.x, at.y, if hot { "burnt" } else if slashed { "slashed" } else { "blown up" });
        for (mut b, bk, mut h, mut boss) in &mut brides {
            if bk.body.pos.distance(at) > HOLDS {
                continue;
            }
            // It tears something out of her: she feels it wherever she is
            // (it can't be the death of her).
            h.hp = (h.hp - h.max * b.torn).max(1.0);
            boss.fighting = true;
            b.taken = 0.0;
            b.threads = 1.2;
            b.rings.clear();
            if !matches!(b.doing, Doing::Turn(_) | Doing::Gone(..)) {
                b.doing = Doing::Reel(BEREFT);
            }
            sparks.emit(&MOTES, 40, bk.body.pos, Vec2::Y, Vec2::ZERO);
            sounds.write(PlaySound::at("wraith_wail", bk.body.pos).pitch(1.5).volume(1.0));
        }
    }
    for (mut b, k, ..) in &mut brides {
        b.portraits.clear();
        b.portraits.extend(left.iter().filter(|p| p.distance(k.body.pos) < HOLDS));
    }
}

/// How much of her shows, on her picture (after the tint, which sets its
/// colour).
fn fade_in(brides: Query<(&Bride, &Children)>, mut sprites: Query<&mut Sprite, Without<CanvasSprite>>) {
    for (b, children) in &brides {
        for c in children.iter() {
            if let Ok(mut s) = sprites.get_mut(c) {
                s.color.set_alpha(b.alpha);
            }
        }
    }
}

/// What she sends out, drawn over the dark (over the light pass, as eyes
/// are): what's coming at you is always to be seen.
#[derive(Resource)]
pub struct Behind(Canvas);
impl Default for Behind {
    fn default() -> Self {
        Behind(Canvas::new("Bride behind", 15.55))
    }
}
#[derive(Resource)]
pub struct Before(Canvas);
impl Default for Before {
    fn default() -> Self {
        Before(Canvas::new("Bride before", 15.7))
    }
}

fn dab(px: &mut Pixels, p: Vec2, c: [u8; 3], a: f32) {
    let q = p.floor().as_ivec2();
    px.put(q.x, q.y, [c[0], c[1], c[2], (a.clamp(0.0, 1.0) * 255.0) as u8]);
}

/// One of the party: a shape in a sheet, eyes in it, its hem going to
/// nothing.
fn draw_guest(px: &mut Pixels, g: &Guest, t: f32) {
    let come = (g.age / 0.3).min(1.0) * if g.cut > 0.0 { 1.0 - g.cut / 0.35 } else { 1.0 } * (1.0 - (g.age * GUEST / GUEST_FROM - 1.6).max(0.0) * 2.0).clamp(0.0, 1.0);
    let tall = if g.low { CRAWLS } else { DRIFTS.1 - DRIFTS.0 };
    let base = g.pos.y - tall / 2.0;
    let rows = tall as i32;
    for j in 0..rows {
        let u = j as f32 / tall;
        // (How wide it is, there: a head, shoulders, a sheet; a crawler all
        // back, its head out ahead of it.)
        let (wide, off) = if g.low {
            ((1.0 - u * u).sqrt() * 9.5, 0.0)
        } else if u > 0.76 {
            ((1.0 - ((u - 0.87) / 0.13).powi(2)).max(0.0).sqrt() * 4.2, 1.0)
        } else {
            (7.5 - 3.6 * u + (u * 14.0 + t * 5.0).sin() * 0.7, 0.0)
        };
        let sway = (t * 4.0 + u * 3.0 + g.pos.x * 0.02).sin() * (1.0 - u) * 1.6;
        let y = base + j as f32;
        let w = wide.round() as i32;
        for i in -w..=w {
            let x = g.pos.x + i as f32 + sway + off * g.way * 2.0;
            // (Its hem in holes.)
            if u < 0.3 && (i + j) % 2 != 0 {
                continue;
            }
            let lit = (i as f32 * g.way) / (w.max(1) as f32);
            let fold = ((i as f32) * 1.1 + sway).sin() * 0.12;
            let k = (0.55 + 0.25 * lit + 0.25 * u + fold).clamp(0.2, 1.0);
            let c = [(34.0 + 118.0 * k) as u8, (46.0 + 132.0 * k) as u8, (74.0 + 142.0 * k) as u8];
            dab(px, Vec2::new(x, y), if i.abs() == w { [34, 42, 66] } else { c }, come * 0.62);
        }
    }
    if g.low {
        let head = Vec2::new(g.pos.x + g.way * 9.0, base + tall * 0.52);
        for x in -4..=4i32 {
            for y in -4..=4i32 {
                if x * x + y * y <= 17 {
                    dab(px, head + Vec2::new(x as f32, y as f32), if x * x + y * y > 12 { [40, 48, 72] } else { [130, 152, 184] }, come * 0.7);
                }
            }
        }
        // (An arm, hauling.)
        let step = (t * 9.0).sin();
        for i in 0..9 {
            dab(px, head + Vec2::new(g.way * (i as f32 * 0.8 + 2.0 * step), -3.0 - i as f32 * 0.55), [120, 142, 174], come * 0.7);
        }
        for d in [1.0, 3.0] {
            dab(px, head + Vec2::new(g.way * d, 0.0), [10, 10, 20], come);
            dab(px, head + Vec2::new(g.way * d, 1.0), [10, 10, 20], come);
        }
        return;
    }
    let eyes = Vec2::new(g.pos.x + g.way * 3.0, base + tall * 0.87);
    for d in [-1.0, 1.5] {
        dab(px, eyes + Vec2::new(d, 0.0), [10, 10, 20], come);
        dab(px, eyes + Vec2::new(d, 1.0), [10, 10, 20], come);
    }
    for d in 0..3 {
        dab(px, eyes + Vec2::new(0.0, -2.0 - d as f32), [10, 10, 20], come);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<SimWorld>,
    mut behind: ResMut<Behind>,
    mut before: ResMut<Before>,
    mut images: ResMut<Assets<Image>>,
    camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>,
    brides: Query<(&Bride, &Kinematics)>,
    mut sprites: CanvasSprites,
) {
    let Ok((cam, loader)) = camera.single() else { return };
    let (centre, wide) = (cam.translation().truncate(), loader.half_extent);
    let t = time.elapsed_secs();
    let any = !brides.is_empty();
    if let Some(mut px) = behind.0.frame(&mut commands, &mut images, &mut sprites, centre, wide, any) {
        for (b, k) in &brides {
            // Her portraits' eyes, on you; her threads to them, when she's
            // struck.
            let met = !matches!(b.doing, Doing::Wait);
            for (n, p) in b.portraits.iter().enumerate() {
                if met {
                    let glow = 0.65 + 0.35 * (t * 2.2 + n as f32).sin();
                    for d in [-1.0, 2.0] {
                        dab(&mut px, *p + Vec2::new(d, 4.0), [205, 246, 255], glow);
                        for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                            dab(&mut px, *p + Vec2::new(d + x, 4.0 + y), [110, 170, 210], glow * 0.45);
                        }
                    }
                }
                if b.threads > 0.0 {
                    let to = k.body.pos + Vec2::Y * 9.0;
                    let far = p.distance(to);
                    let steps = far as i32;
                    let side = (to - *p).perp().normalize_or_zero();
                    for s in 0..steps {
                        let u = s as f32 / steps as f32;
                        let bow = (u * std::f32::consts::PI).sin();
                        let q = p.lerp(to, u) + side * bow * (6.0 * (u * 9.0 + t * 6.0 + n as f32 * 2.0).sin()) - Vec2::Y * bow * far * 0.06;
                        // (Light running along it, from her to them.)
                        let run = ((u * far / 22.0 + t * 9.0).sin() * 0.5 + 0.5).powi(3);
                        dab(&mut px, q, [170, 220, 245], (0.18 + 0.62 * run) * (b.threads / 0.5).min(1.0));
                    }
                }
            }
            for g in b.guests.iter().filter(|g| g.wait <= 0.0) {
                draw_guest(&mut px, g, t);
            }
        }
    }
    let any = brides.iter().any(|(b, _)| !b.petals.is_empty() || !b.rings.is_empty() || matches!(b.doing, Doing::Lift(_) | Doing::Wail(_) | Doing::Coil(_) | Doing::Sweep(..)));
    let Some(mut px) = before.0.frame(&mut commands, &mut images, &mut sprites, centre, wide, any) else { return };
    for (b, k) in &brides {
        let face = if k.loco.facing < 0.0 { -1.0 } else { 1.0 };
        let m = k.body.pos + mouth(face);
        // How far her scream will get: motes, a thin ring of them, closing
        // up as it comes.
        if let Doing::Lift(s) = b.doing {
            let near = (s / LIFT).min(1.0);
            let n = 150;
            for i in 0..n {
                let a = std::f32::consts::TAU * i as f32 / n as f32 + t * 0.25;
                let p = m + Vec2::from_angle(a) * (RING.1 - 1.0);
                if i as f32 % 5.0 < 1.0 + 3.0 * near && !solid(&sim, p) {
                    dab(&mut px, p, [150, 190, 225], 0.15 + 0.4 * near);
                }
            }
        }
        // Her scream, broken where rock's in the way.
        for r in &b.rings {
            let far = r.age * RING.0;
            let gone = (far / RING.1).clamp(0.0, 1.0);
            for band in 0..4 {
                let rad = far - band as f32 * 3.0;
                if rad < 4.0 {
                    continue;
                }
                let n = (rad * 7.0) as i32;
                for i in 0..n {
                    let a = std::f32::consts::TAU * i as f32 / n as f32;
                    let spoke = b.fan.get((a / std::f32::consts::TAU * SPOKES as f32) as usize % SPOKES).copied().unwrap_or(RING.1);
                    let wave = (a * 24.0 + t * 30.0).sin() * 1.6 + (a * 11.0 - t * 19.0).sin() * 1.4;
                    let rr = rad + wave;
                    if rr > spoke || (band > 0 && (i + band) % 2 == 0) {
                        continue;
                    }
                    let c = if band == 0 { [240, 252, 255] } else { [140, 184, 222] };
                    dab(&mut px, r.at + Vec2::from_angle(a) * rr, c, (0.95 - 0.2 * band as f32) * (1.0 - gone * gone * 0.75));
                }
            }
        }
        // Her train, wound round her, then flung out along the floor.
        let spin = match b.doing {
            Doing::Coil(s) => Some((s * 5.0, 15.0, (s / 0.2).min(1.0) * 0.8)),
            Doing::Sweep(s, _) => Some((3.0 + s / SWEEP * 13.0, TRAIN.0 * (s / 0.1).min(1.0), 1.0 - ((s - CATCHES_FOR) / (SWEEP - CATCHES_FOR)).max(0.0))),
            _ => None,
        };
        if let Some((a0, rad, a)) = spin {
            let base = k.body.pos - Vec2::Y * (k.body.half.y - 3.0);
            let long = 2.7;
            let n = 260;
            for i in 0..n {
                let u = i as f32 / n as f32;
                let ang = a0 - u * long;
                // (Its tail furthest out, thinnest.)
                let out = rad * (0.35 + 0.65 * (1.0 - u));
                let p = base + Vec2::new(ang.cos() * out, ang.sin() * out * 0.11 + 1.5 * (u * 9.0 + a0).sin() * u);
                let thick = 1.0 + 5.0 * (u * std::f32::consts::PI).sin();
                let front = ang.sin() < 0.0;
                for h in 0..thick as i32 {
                    if u > 0.75 && (i + h) % 2 != 0 {
                        continue;
                    }
                    let k = (0.55 + 0.45 * h as f32 / thick) * if front { 1.0 } else { 0.7 };
                    dab(&mut px, p + Vec2::Y * h as f32, [(158.0 * k) as u8, (178.0 * k) as u8, (204.0 * k) as u8], a * 0.85);
                }
            }
        }
        // Her flowers: each trembles, lit, before it goes.
        for p in &b.petals {
            let trembles = p.wait > 0.0 && p.wait < TREMBLE;
            let at = p.pos + if trembles { Vec2::new((t * 90.0).sin(), (t * 70.0).cos()) } else { Vec2::ZERO };
            for x in -2..=2i32 {
                for y in -2..=2i32 {
                    let d = x * x + y * y;
                    if d > 5 {
                        continue;
                    }
                    let c = match d {
                        5 | 4 => [58, 14, 28],
                        0 => [196, 84, 88],
                        _ if (x + y) % 2 == 0 => [150, 44, 56],
                        _ => [104, 26, 42],
                    };
                    dab(&mut px, at + Vec2::new(x as f32, y as f32), c, 1.0);
                }
            }
            if trembles {
                for i in 0..8 {
                    let q = Vec2::from_angle(i as f32 * std::f32::consts::FRAC_PI_4) * (3.6 + p.wait * 14.0);
                    dab(&mut px, at + q, [235, 246, 255], 0.9);
                }
            }
            if p.wait <= 0.0 {
                let way = p.vel.normalize_or_zero();
                for i in 3..13 {
                    dab(&mut px, p.pos - way * i as f32, [196, 120, 128], 0.7 * (1.0 - i as f32 / 13.0));
                }
            }
        }
    }
}

/// Dead: she comes apart in motes, and leaves a heart.
fn on_death(mut commands: Commands, mut died: MessageReader<Died>, items: Option<Res<crate::hands::items::Items>>, mut sparks: ResMut<crate::vfx::Sparks>, mut sounds: MessageWriter<PlaySound>, mut flares: MessageWriter<crate::fx::Flare>, mut trauma: ResMut<crate::fx::Trauma>) {
    for d in died.read() {
        if d.kind != "ghost_bride" {
            continue;
        }
        let at = d.body.pos;
        sounds.write(PlaySound::at("wraith_wail", at).pitch(0.5).volume(1.0));
        sounds.write(PlaySound::at("frost_set", at).pitch(0.5).volume(1.0));
        trauma.0 = (trauma.0 + 0.6).min(1.0);
        flares.write(crate::fx::Flare { at, color: [0.9, 1.2, 1.6], life: 0.8 });
        for i in 0..9 {
            let y = d.body.half.y * (i as f32 / 4.0 - 1.0);
            sparks.emit(&MOTES, 16, at + Vec2::Y * y, Vec2::Y, Vec2::Y * 20.0);
        }
        sparks.emit(&DEAD_ROSE, 24, at + Vec2::Y * d.body.half.y * 0.8, Vec2::Y, Vec2::ZERO);
        if let Some(items) = items.as_ref()
            && let Some(id) = items.id("heart_vessel")
        {
            crate::hands::spawn_drop(&mut commands, items, at, crate::hands::items::Stack::new(id, 1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tally(verse: u8, dist: f32, above: f32, last: Option<Act>) -> [u32; ACTS] {
        let mut n = [0; ACTS];
        for i in 0..1000 {
            n[choose(verse, dist, above, &[0.0; ACTS], last, i as f32 / 1000.0) as usize] += 1;
        }
        n
    }

    #[test]
    fn she_varies_what_she_does_and_fits_it_to_where_you_are() {
        // Near, everything she has near; the party only from her second verse.
        let near = tally(1, 60.0, 0.0, None);
        assert!(near[Act::Train as usize] > 200 && near[Act::Arms as usize] > 50 && near[Act::Wail as usize] > 50, "{near:?}");
        assert_eq!(near[Act::Party as usize], 0);
        assert!(tally(2, 60.0, 0.0, None)[Act::Party as usize] > 80);
        // Far off, she closes, or throws; up on something, not her train.
        let far = tally(1, 260.0, 0.0, None);
        assert!(far[Act::Train as usize] == 0 && far[Act::Arms as usize] == 0 && far[Act::Vanish as usize] > 200, "{far:?}");
        assert_eq!(tally(1, 60.0, 50.0, None)[Act::Train as usize], 0);
        // Seldom the same thing twice running.
        for (i, a) in ALL.into_iter().enumerate() {
            assert!(tally(2, 72.0, 0.0, Some(a))[i] < 170, "{a:?} again");
        }
        // And whatever isn't ready isn't done.
        let mut ready = [9.0; ACTS];
        ready[Act::Flowers as usize] = 0.0;
        assert_eq!(choose(1, 100.0, 0.0, &ready, None, 0.5), Act::Flowers);
    }

    #[test]
    fn her_portraits_make_her_harder_to_hurt_never_past_hurting() {
        let b = Bride::default();
        let all = held(9, b.ward, b.most);
        assert!((0.4..0.6).contains(&all), "with every portrait up a blow still tells: {all}");
        assert!(held(0, b.ward, b.most) == 1.0 && held(1, b.ward, b.most) < 1.0);
        assert!(b.torn * 4.0 < 0.5, "four portraits don't finish her by themselves");
    }

    #[test]
    fn her_verses_come_in_turn_and_never_go_back() {
        assert_eq!(verse_at(1.0, 1), 1);
        assert_eq!(verse_at(0.5, 1), 2);
        assert_eq!(verse_at(0.1, 1), 3);
        assert_eq!(verse_at(0.9, 3), 3, "mended a little, she's still in it");
    }

    #[test]
    fn each_thing_she_does_shows_itself_long_enough_to_answer() {
        let quick = HASTE[2];
        // (A quick eye and hand want about a third of a second.)
        for (what, secs) in [("nails", DRAW.0), ("nails again", DRAW.1), ("train", COIL), ("arms", OPEN), ("wail", LIFT), ("coming back", VANISH.1)] {
            assert!(secs * quick > 0.33, "{what}: {:.2} s", secs * quick);
        }
        // Every blow of hers is one heart; her kiss, two.
        for d in [NAILS, WAIL, PETAL_HIT, TRAIN_HIT, GUEST_HIT] {
            assert!(d < 34.0);
        }
        assert!((34.0..88.0).contains(&KISS));
        // A jump (78 cells) clears her train and a crawler; a drifter goes
        // over a head (29).
        assert!(TRAIN.1 < 78.0 * 0.5 && CRAWLS < 78.0 * 0.5 && DRIFTS.0 > 29.0 + 4.0);
        // A jump's time over her train (up at 1650 cells/s², down 1.6 times
        // that): longer than it's there to catch you, with some to spare.
        let left = 78.0 - TRAIN.1;
        let over = (2.0 * left / 1650.0f32).sqrt() + (2.0 * left / (1650.0 * 1.6f32)).sqrt();
        assert!(over > CATCHES_FOR + 0.12, "over it for {over:.2} s");
        // Off a walk, her scream can be got away from as she lifts her veil,
        // from anywhere but beside her: 143 cells a second.
        assert!(RING.1 - LIFT * quick * 143.0 < KEEP);
    }
}
