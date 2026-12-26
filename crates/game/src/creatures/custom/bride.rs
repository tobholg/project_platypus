//! The ghost bride: left waiting, still in her gown. The first boss
//! (`boss.rs`: her name on a bar). She waits with her back to things until
//! she's met, then hunts you, through walls if she must, never hurrying,
//! and stops to strike; every blow shows itself first, and leaves her open
//! after:
//!
//! - **Her nails**: she draws back, one hand high, and rushes through
//!   where you stood (dash through her, or jump). One pass, then two, then
//!   three; the last of them held back a beat.
//! - **Her wail**: she lifts her veil with both hands, the air drawn in to
//!   her. Then she screams: rings of it, out as far as the ring of motes
//!   shows. Rock stops it: get something between you; or be further off;
//!   or strike her very hard indeed before it comes, and she never does.
//! - **Her flowers**, thrown up, burn away to lances of cold fire: they hang
//!   over her, turning to keep you in their sights, and go one by one, each
//!   drawing itself in first. They bend after you a little as they start.
//!   Keep moving; cut them out of the air.
//! - **Her train**: she winds it round her, and spins, and it sweeps the
//!   floor. Jump it.
//! - **Her arms**, opened to you: she'll hold you, and take a kiss (two
//!   hearts, and it mends her). Get away before they close; caught, fight
//!   (strike, dash, jump) till she lets go. If she misses, she's open.
//! - **Gone**: she fades, and cold motes gather where she'll be.
//! - From her second verse (`TURNS`), **the wedding party**: her guests
//!   (`souls.rs`) cross the room out of the wall, screaming: jump the ones that crawl, stay down
//!   under the ones that drift, or cut them down.
//!
//! - From then too, **her look**: she stops, her head bowed, and the lights
//!   die; her eyes come up, burning. Meet them, face to face with her as
//!   they do, and you're frozen (`ghosts::Terrified`), longer than by any
//!   other ghost, while she comes right up to you; and when you've your
//!   wits back, her arms are opening. Look away: turn your back on her, or
//!   get something between you, or dash. Then she's open.
//!
//! Under her the ground freezes, and thaws where she's been. Lights fail
//! round her as round any ghost (`haunt.rs`), and go out as she screams, as
//! she vanishes, as her verse turns.
//!
//! The other way to be done with her is to find where she lies and burn
//! what's there (`bride/tomb.rs`): then she's free, and says so.
//!
//! **Magic** she turns back. Whenever she isn't in the middle of doing
//! something to you, her hand comes up against it, there's a pane of the
//! cold in the air, and it's on its way back to you and hers
//! (`magic/ward.rs`; an arrow's not magic, nor a blade). Striking, she's no
//! hand to spare for it, nor just after, while she hangs there spent:
//! anything hurts her then. Keep at her with it and she'll stop warding
//! and strike.
//!
//! She isn't fought till she's been spoken to: come right up to her where
//! she waits, crying (`talk/bride_chapel.ron`). Before that, and while
//! she's gone, there's nothing there to hit.
//!
//! Struck enough, she reels; but what she's begun she sees through first,
//! and only then reels, or turns to her next verse. (Her figure:
//! crates/art/src/clay/bride.rs. Her train and her long veil are cloth.)

mod tomb;
pub use tomb::{Pyre, REACH as TOMB_REACH, is_tomb};

use std::sync::Arc;

use bevy::prelude::*;
use platypus_sim::{CellPos, Kind, WorldEdit};
use serde::Deserialize;

use super::souls::{self, Soul, Torment, noise, tone};
use super::{CustomCreature, CustomSet};
use crate::boss::Boss;
use crate::camera::MainCamera;
use crate::canvas::{Canvas, CanvasSprite, CanvasSprites, Pixels};
use crate::cloth::{ClothDef, Drapes};
use crate::combat::{Hit, Invulnerable, LiveBlades, Untouched};
use crate::converse::{Begin, Ended};
use crate::creatures::body::animation::Animator;
use crate::creatures::ghosts::{Shade, Terrified, Terrify, dying};
use crate::creatures::haunt::Haunting;
use crate::creatures::moves::unwalled;
use crate::creatures::player::LocalPlayer;
use crate::creatures::{Controls, Harm, Health, Kinematics, Phasing, Shut, Team};
use crate::magic::runes::Emitter;
use crate::magic::ward::{Warded, Wards};
use crate::progress::Progress;
use crate::sound::PlaySound;
use crate::world::{ChunkLoader, SimWorld, TICK_HZ, TickSet};

const DT: f32 = (1.0 / TICK_HZ) as f32;

/// Her settings, and what she's about.
#[derive(Component, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Bride {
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
    /// What she's taken since she last reeled; and since she began to lift
    /// her veil.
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
    /// The ice under her; how far past herself it's reaching just now.
    #[serde(skip)]
    rime: Vec<Spike>,
    #[serde(skip)]
    spread: f32,
    #[serde(skip)]
    lances: Vec<Lance>,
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
    /// Her bones are burning, or burnt: how she goes.
    #[serde(skip)]
    freed: Option<tomb::Freed>,
    /// She's been spoken to.
    #[serde(skip)]
    met: bool,
    /// Her hand up against magic: for how much longer (s), for how long
    /// it's been, how far the pane of it's out (0..1), which way it faces;
    /// where it's been struck (which way, how long ago, by what colour);
    /// how long till it rings again.
    #[serde(skip)]
    hand: f32,
    #[serde(skip)]
    warding: f32,
    #[serde(skip)]
    pane: f32,
    #[serde(skip)]
    faces: Vec2,
    #[serde(skip)]
    ripples: Vec<(Vec2, f32, (u8, u8, u8))>,
    #[serde(skip)]
    rang: f32,
    /// How long till she cries out again (at a blow), or cries.
    #[serde(skip)]
    cries: f32,
}

impl Default for Bride {
    fn default() -> Self {
        Bride {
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
            rime: Vec::new(),
            spread: 0.0,
            lances: Vec::new(),
            guests: Vec::new(),
            rings: Vec::new(),
            fan: Vec::new(),
            fought: (0, false),
            freed: None,
            met: false,
            hand: 0.0,
            warding: 0.0,
            pane: 0.0,
            faces: Vec2::X,
            ripples: Vec::new(),
            rang: 0.0,
            cries: 0.0,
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
    Look,
}

const ACTS: usize = 8;
const ALL: [Act; ACTS] = [Act::Nails, Act::Wail, Act::Flowers, Act::Train, Act::Arms, Act::Vanish, Act::Party, Act::Look];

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
            Act::Look => 17.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Doing {
    /// Not met yet; then turning to see who it is.
    #[default]
    Wait,
    /// Somebody's come up to her: turning, then talking (whether it's
    /// begun).
    Speak(f32, bool),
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
    /// Her head bowed, then her eyes on you; and on her way to one she's
    /// caught.
    Look(f32),
    Near(f32, Entity),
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
            Doing::Speak(..) => "speak",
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
            Doing::Look(_) => "look",
            Doing::Near(..) => "near",
            Doing::Rest(_) => "rest",
            Doing::Reel(_) => "reel",
            Doing::Turn(_) => "turn",
        }
    }

    /// Whether she's a hand free for magic: whenever she isn't striking,
    /// about to, or getting over it.
    fn guards(self) -> bool {
        matches!(self, Doing::Rouse(_) | Doing::Stalk(_) | Doing::Fade(_) | Doing::Rise(_) | Doing::Turn(_))
    }

    /// Whether she's in the middle of doing something to you: she isn't put
    /// off it by being struck.
    fn striking(self) -> bool {
        matches!(
            self,
            Doing::Draw(..) | Doing::Rake(..) | Doing::Lift(_) | Doing::Wail(_) | Doing::Toss(_) | Doing::Coil(_) | Doing::Sweep(..) | Doing::Open(_) | Doing::Lunge(..) | Doing::Hold(..) | Doing::Call(_) | Doing::Look(_) | Doing::Near(..)
        )
    }

    /// Whether there's anything there to hit.
    fn away(self) -> bool {
        matches!(self, Doing::Wait | Doing::Speak(..) | Doing::Gone(..))
    }

    fn clip(self) -> &'static str {
        match self {
            Doing::Wait => "weep",
            Doing::Rest(_) => "spent",
            Doing::Speak(..) | Doing::Rouse(_) | Doing::Fade(_) | Doing::Gone(..) | Doing::Rise(_) => "float",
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
            Doing::Look(_) => "look",
            Doing::Near(..) => "stare",
            Doing::Reel(_) => "reel",
        }
    }
}

/// One of her lances: hanging, then gone at you.
#[derive(Clone, Copy, Debug)]
struct Lance {
    pos: Vec2,
    vel: Vec2,
    /// Where it hangs, from her; how long till it goes (below 0: gone).
    hang: Vec2,
    wait: f32,
    age: f32,
    /// Which way it points; where it's been.
    aim: Vec2,
    trail: [Vec2; TRAIL],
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
    seed: u64,
}

/// A ring of her scream.
#[derive(Clone, Copy, Debug)]
struct Ring {
    at: Vec2,
    age: f32,
    /// How far it goes (cells).
    reach: f32,
    struck: bool,
}

// ---- her numbers ----

/// Spoken to, from this near (cells).
const SPEAKS: f32 = 100.0;
const MET: &str = "bride_met";
/// She's this long turning to see who it is (s); roused, she shrieks this
/// far into it.
const TURNS_ROUND: f32 = 1.0;
const ROUSED: f32 = 0.8;
/// Magic's turned this far out from her; her hand's up this long before it
/// gets there, and this long after (s); warding this long together, she
/// strikes instead.
const WARD: f32 = 37.0;
const HAND: (f32, f32) = (0.45, 0.5);
const WARDS_FOR: f32 = 1.1;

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
/// Her wail: her veil lifted this long, then three rings, this far apart (s),
/// each going farther than the last; how fast, how far; what one does. This
/// share of her health taken off her while she lifts it, and it's stopped:
/// more than a sword's few blows in that time, whatever it's of.
const LIFT: f32 = 1.15;
const RINGS: f32 = 0.55;
const RING: (f32, [f32; 3]) = (310.0, [160.0, 215.0, 270.0]);
const WAIL: f32 = 30.0;
const HUSHED: f32 = 0.08;
/// Her flowers: thrown in this long, this many by verse; the first goes
/// this long after, the rest this far apart; how long each
/// draws itself in first (s); what it does.
const TOSS: f32 = 0.62;
const FLOWERS: [usize; 3] = [5, 7, 9];
const LANCE_GOES: (f32, f32) = (0.75, 0.34);
const TREMBLE: f32 = 0.4;
/// (Off slowly, then this much faster a second, to so fast; how long it
/// flies; how fast it bends after you (radians a second), and for how long.)
const LANCE: (f32, f32) = (350.0, 1.5);
const LANCE_OFF: (f32, f32) = (90.0, 950.0);
const LANCE_BENDS: (f32, f32) = (1.7, 0.45);
const TRAIL: usize = 16;
const LANCE_HIT: f32 = 22.0;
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
/// Her look: her head bowed, and up (s); how far it reaches; how long it
/// holds you, and how near she's come by then.
const LOOK: f32 = 1.2;
const LOOKS: f32 = 300.0;
const FROZEN: f32 = 1.5;
const NEAR: f32 = 40.0;
/// Gone: fading, away (motes where she'll be), back.
const VANISH: (f32, f32, f32) = (0.34, 0.62, 0.2);
/// The party: how many by verse, this far apart (s), from this far off, how
/// fast; how high a crawler stands, how far up a drifter hangs, how wide
/// they are; what one does.
const PARTY: ([usize; 3], f32) = ([4, 5, 7], 1.05);
const GUEST_FROM: f32 = 250.0;
const GUEST: f32 = 185.0;
const CRAWLS: f32 = 19.0;
const DRIFTS: (f32, f32) = (38.0, 74.0);
const GUEST_WIDE: f32 = 7.0;
const GUEST_HIT: f32 = 24.0;
/// (Lights fail round each, this far.)
const GUEST_HAUNTS: f32 = 170.0;
/// This share of her health taken off her and she reels, this long (once
/// she's done with what she's begun).
const POSTURE: f32 = 0.15;
/// And not again for this long.
const STEELED: f32 = 14.0;
const REEL: f32 = 1.4;
/// The ice under her: this far either side; every so often (ticks); so much
/// colder each time, down to this (heat); how long a spike of it stands (s).
const ICE: (f32, u64) = (30.0, 5);
const ICE_COLD: (i16, i16) = (-30, -75);
const SPIKE: f32 = 4.5;

/// A spike of ice, off the ground.
#[derive(Clone, Copy, Debug)]
struct Spike {
    at: Vec2,
    tall: f32,
    lean: f32,
    age: f32,
}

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
/// What burns in her eyes, when she'll look at you.
static EYES: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter { count: 1.0, life: (0.05, 0.2), colors: vec![(255, 255, 255), (150, 226, 255), (40, 96, 190)], speed: 26.0, spread: 0.12, gravity: -30.0, drag: 1.5, size: 1.0, jitter: 0.0, glow: true });
static DRAWN_IN: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter { count: 1.0, life: (0.3, 0.4), colors: vec![(84, 108, 150), (190, 220, 240), (255, 255, 255)], speed: 190.0, spread: 0.05, gravity: 0.0, drag: 0.0, size: 1.0, jitter: 0.0, glow: true });
static DEAD_ROSE: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter { count: 5.0, life: (0.25, 0.7), colors: vec![(150, 50, 60), (90, 24, 38), (40, 12, 22)], speed: 70.0, spread: 3.14, gravity: 120.0, drag: 2.5, size: 1.0, jitter: 0.0, glow: false });
static COLD_FIRE: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter { count: 1.0, life: (0.2, 0.55), colors: vec![(240, 253, 255), (110, 190, 255), (90, 70, 210), (30, 18, 80)], speed: 55.0, spread: 0.9, gravity: -20.0, drag: 2.4, size: 1.0, jitter: 10.0, glow: true });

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
        Act::Look => if verse >= 2 { 2.4 * near(36.0, LOOKS - 40.0) } else { 0.0 },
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

/// The verse she's in, at a share of her health (never back to an earlier).
fn verse_at(share: f32, now: u8) -> u8 {
    now.max(1 + TURNS.iter().filter(|t| share <= **t).count() as u8)
}

impl Bride {
    /// What she's doing, in a word; her verse (a scenario's log).
    pub fn doing(&self) -> &'static str {
        self.doing.name()
    }
    /// Set free (`tomb.rs`).
    pub fn freed(&self) -> bool {
        self.freed.is_some()
    }
    pub fn verse(&self) -> u8 {
        self.verse
    }
    /// The nearest of her lances in flight, and her guests (where, low).
    pub fn lance_near(&self, p: Vec2) -> Option<Vec2> {
        self.lances.iter().filter(|f| f.wait <= 0.0).map(|f| f.pos).min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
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
            Act::Look => Doing::Look(0.0),
        }
    }
}

impl CustomCreature for Bride {
    const NAME: &'static str = "bride";

    fn build(app: &mut App) {
        app.init_resource::<Behind>()
            .init_resource::<Before>()
            .init_resource::<Ice>()
            .add_observer(on_spawn)
            .add_systems(FixedUpdate, (lower, tomb::burn, think, tomb::laid, flying).chain().in_set(CustomSet::Think))
            .add_systems(FixedUpdate, (struck.after(crate::combat::Hits), freeze, on_death.in_set(TickSet::Bodies)))
            .add_systems(Update, tomb::tombs)
            .add_systems(Update, (fade_in, draw).after(crate::creatures::body::elements::tint));
    }
}

fn on_spawn(add: On<Add, Bride>, mut commands: Commands) {
    commands.entity(add.entity).insert((Phasing, Shade::default(), Haunting::default()));
    dress(&mut commands, add.entity);
}

/// Everybody's ward down, till they put it up again (`think`).
fn lower(mut wards: ResMut<Wards>) {
    wards.up.clear();
}

/// Her train and her long veil, hung on her.
pub(crate) fn dress(commands: &mut Commands, e: Entity) {
    let seed = e.to_bits();
    let mut drapes = Drapes::default();
    let gown = ((158, 172, 190), (92, 104, 130));
    // Her train, off the back of her waist, along the floor.
    drapes.own(Arc::new(ClothDef { color: gown.0, lining: gown.1, cols: 7, rows: 24, gap: 2.4, pin: (-8.0, -1.0, -3.0), torn: 0.45, weight: 0.6, front: false, behind: 260.0, arc: (-5.0, 120.0) }), seed);
    // Her long veil, off the back of her crown.
    drapes.own(Arc::new(ClothDef { color: (128, 144, 170), lining: (80, 92, 118), cols: 5, rows: 17, gap: 2.2, pin: (-4.5, -0.5, 23.0), torn: 0.55, weight: 0.35, front: false, behind: 170.0, arc: (0.0, 150.0) }), seed ^ 7);
    commands.entity(e).insert(drapes);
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
            while r < RING.1[2] && !solid(sim, at + way * r) {
                r += 2.0;
            }
            r
        })
        .collect()
}
const SPOKES: usize = 180;

/// Her eyes alight, this far (0..1).
fn burning(sparks: &mut crate::vfx::Sparks, pos: Vec2, face: f32, how: f32, tick: u64) {
    for x in [-0.5, 3.5] {
        if how > 0.0 && tick.is_multiple_of(if how > 0.6 { 2 } else { 4 }) {
            sparks.emit(&EYES, 1, pos + Vec2::new(x * face, 18.5 + if x > 0.0 { 1.0 } else { 0.0 }), Vec2::Y, Vec2::ZERO);
        }
    }
}

/// Her mouth, from her middle.
fn mouth(face: f32) -> Vec2 {
    Vec2::new(3.0 * face, 19.0)
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn think(
    mut commands: Commands,
    sim: Res<SimWorld>,
    (mut sparks, mut trauma, mut shocks): (ResMut<crate::vfx::Sparks>, ResMut<crate::fx::Trauma>, ResMut<crate::fx::Shocks>),
    (mut wards, spells): (ResMut<Wards>, Query<&crate::magic::Spell>),
    (player, mut begin, mut ended): (Query<(Entity, &Progress), With<LocalPlayer>>, MessageWriter<Begin>, MessageReader<Ended>),
    mut brides: Query<(Entity, &mut Bride, &mut Animator, &mut Health, &mut Boss, &mut Drapes, &mut Haunting, Has<Untouched>, &mut Shade)>,
    mut bodies: Query<(Entity, &mut Kinematics, Option<&Team>, Option<&Controls>, Option<&Invulnerable>, Option<&Terrified>), Or<(With<Health>, With<Bride>)>>,
    mut swings: MessageReader<crate::combat::MeleeRequest>,
    mut hits: MessageWriter<Hit>,
    mut sounds: MessageWriter<PlaySound>,
    (mut flares, mut frights): (MessageWriter<crate::fx::Flare>, MessageWriter<Terrify>),
) {
    let swung: Vec<Entity> = swings.read().filter(|s| s.fresh).map(|s| s.attacker).collect();
    let tick = sim.world.tick();
    let over: Vec<Entity> = ended.read().filter_map(|e| e.with).collect();
    let met = std::mem::take(&mut wards.met);
    for (e, mut b, mut anim, mut health, mut boss, mut drapes, mut haunting, untouched, mut shade) in &mut brides {
        let b = &mut *b;
        // (Free: `tomb::laid` has her.)
        if b.freed.is_some() {
            health.shut = Shut::All;
            shade.set(true, false, false);
            continue;
        }
        let Ok((_, k, ..)) = bodies.get(e) else { continue };
        let (mut pos, half, facing) = (k.body.pos, k.body.half, if k.loco.facing < 0.0 { -1.0 } else { 1.0 });
        let home = *b.home.get_or_insert(pos);
        let roll = |salt: u64| (platypus_sim::rng::hash(&[tick, e.to_bits(), salt]) % 10_000) as f32 / 10_000.0;
        let target = bodies
            .iter()
            .filter(|(o, _, t, ..)| *o != e && t.is_some_and(|t| t.hunted()))
            .min_by(|x, y| x.2.map_or(f32::MAX, |t| t.off(x.1.body.pos.distance(pos))).total_cmp(&y.2.map_or(f32::MAX, |t| t.off(y.1.body.pos.distance(pos)))))
            .map(|(o, ok, _, c, i, _)| (o, ok.body.pos, ok.body.half, c.is_some_and(|c| c.0.dash || c.0.jump), i.is_some_and(|i| i.dodge)));
        // (Frozen with fright: she lets them be, but to come nearer. And
        // nobody's terrified twice running.)
        let terror = target.and_then(|t| bodies.get(t.0).ok()?.5.copied());
        let frozen = terror.is_some_and(|t| t.held());
        if terror.is_some() || !b.lances.is_empty() || !b.guests.is_empty() {
            let look = &mut b.ready[Act::Look as usize];
            *look = look.max(0.1);
        }
        let mut face = facing;
        let toward = target.map_or(facing, |(_, tp, ..)| if tp.x < pos.x { -1.0 } else { 1.0 });
        // Not fought (yet, or any more): home, whole, waiting.
        if !boss.fighting && !matches!(b.doing, Doing::Wait | Doing::Speak(..)) {
            let blank = Bride { only: b.only, home: Some(home), met: b.met, rime: std::mem::take(&mut b.rime), ..default() };
            *b = blank;
            drapes.shift(home - pos);
            pos = home;
        }
        for r in &mut b.ready {
            *r -= DT;
        }
        b.steeled -= DT;
        if b.steeled > 0.0 {
            b.taken = 0.0;
        }
        b.cries -= DT;
        // Magic, coming at her: her hand's up before it's there.
        b.ripples.retain_mut(|r| {
            r.1 += DT;
            r.1 < 0.7
        });
        (b.hand, b.rang) = (b.hand - DT, b.rang - DT);
        if b.doing.guards() {
            let theirs = |who: Entity| who != e && bodies.get(who).is_ok_and(|(_, _, t, ..)| t != Some(&Team::Enemy));
            let coming = spells
                .iter()
                .filter(|s| s.coming().is_some_and(|(who, ..)| theirs(who)))
                .map(|s| s.flight())
                .filter(|(p, v)| {
                    let to = pos - *p;
                    to.length() < WARD + 24.0 + v.length() * HAND.0 && v.normalize_or_zero().dot(to.normalize_or_zero()) > 0.8
                })
                .map(|(p, _)| p - pos)
                .min_by(|x, y| x.length().total_cmp(&y.length()));
            for m in met.iter().filter(|m| m.who == e) {
                let way = (m.at - pos).normalize_or(Vec2::X * facing);
                b.faces = way;
                b.hand = b.hand.max(HAND.1);
                if m.steady && b.rang > 0.0 {
                    continue;
                }
                b.rang = if m.steady { 0.16 } else { 0.05 };
                b.ripples.push((way, 0.0, m.color));
                let c = [m.color.0, m.color.1, m.color.2].map(|c| c as f32 / 255.0 * 1.4 + 0.2);
                flares.write(crate::fx::Flare { at: m.at, color: c, life: 0.22 });
                sparks.emit(&MOTES, if m.steady { 3 } else { 16 }, m.at, way, Vec2::ZERO);
                sounds.write(PlaySound::at("ward_turn", m.at).pitch(0.94 + 0.12 * roll(60)).volume(if m.steady { 0.3 } else { 1.0 }));
            }
            if let Some(way) = coming {
                b.faces = way.normalize_or(b.faces);
                b.hand = b.hand.max(HAND.1 * 0.5);
            }
            if b.hand > 0.0 && b.pane <= 0.0 {
                sounds.write(PlaySound::at("ward_up", pos + b.faces * 20.0));
            }
        } else {
            if b.pane > 0.5 {
                sparks.emit(&MOTES, 14, pos + b.faces * WARD * 0.8, b.faces, Vec2::ZERO);
            }
            b.hand = 0.0;
        }
        let warding = b.hand > 0.0;
        b.warding = if warding { b.warding + DT } else { (b.warding - DT * 2.0).max(0.0) };
        b.pane = if warding { (b.pane + DT / 0.12).min(1.0) } else { (b.pane - DT / if b.doing.guards() { 0.3 } else { 0.1 }).max(0.0) };
        let v = (b.verse as usize - 1).min(2);
        let haste = HASTE[v];
        let share = health.hp / health.max;
        // Another verse: she'll have it said, as soon as she's done with what
        // she's begun.
        let next_verse = verse_at(share, b.verse);
        if next_verse > b.verse && !b.doing.striking() && !b.doing.away() {
            b.verse = next_verse;
            b.doing = Doing::Turn(0.0);
            b.rings.clear();
            b.taken = 0.0;
            b.spread = 110.0;
            sounds.write(PlaySound::at("bride_moan", pos));
            sounds.write(PlaySound::at("bride_scream", pos).pitch(0.8));
            trauma.0 = (trauma.0 + 0.5).min(1.0);
            sparks.emit(&MOTES, 60, pos + mouth(facing), Vec2::Y, Vec2::ZERO);
        }
        // Struck enough, she reels: between one thing and the next, never
        // out of the middle of one. (What she's sent out comes on.)
        if b.taken > health.max * POSTURE && matches!(b.doing, Doing::Stalk(_) | Doing::Rest(_)) {
            b.doing = Doing::Reel(REEL);
            b.steeled = STEELED;
            b.taken = 0.0;
            sounds.write(PlaySound::at("bride_shriek", pos).pitch(0.82));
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
                let me = player.single().ok().and_then(|(who, p)| Some((bodies.get(who).ok()?.1.body.pos, p.done.contains(MET))));
                b.met |= me.is_some_and(|m| m.1);
                boss.holds = !b.met;
                let near = me.map(|m| m.0).filter(|m| m.distance(pos) < 460.0);
                if near.is_some() && b.cries <= 0.0 {
                    b.cries = 5.0 + 4.0 * roll(50);
                    sounds.write(PlaySound::at("bride_sob", pos).volume(0.9));
                }
                if !b.met {
                    // Till she's been spoken to, there's no fight.
                    boss.fighting = false;
                    let up = near.is_some_and(|m| m.distance(pos) < SPEAKS && crate::manor::within(&sim, pos, m));
                    if up && target.is_some() { Doing::Speak(0.0, false) } else { doing }
                } else if boss.fighting {
                    sounds.write(PlaySound::at("bride_breath", pos));
                    b.cries = 0.0;
                    Doing::Rouse(0.0)
                } else {
                    doing
                }
            }
            Doing::Speak(t, begun) => {
                boss.fighting = false;
                vel.y = settle(pos);
                let me = player.single().ok().and_then(|(who, _)| Some(bodies.get(who).ok()?.1.body.pos));
                if t > TURNS_ROUND * 0.6 {
                    face = me.map_or(facing, |m| if m.x < pos.x { -1.0 } else { 1.0 });
                }
                if begun && over.contains(&e) {
                    (b.met, boss.holds) = (true, false);
                    Doing::Wait
                } else if !begun && t > TURNS_ROUND {
                    begin.write(Begin { id: "bride_chapel".into(), with: Some(e), is: Vec::new() });
                    Doing::Speak(t + DT, true)
                } else {
                    Doing::Speak(t + DT, begun)
                }
            }
            Doing::Rouse(t) => {
                face = if t > 0.5 { toward } else { facing };
                vel.y = settle(pos);
                if t < ROUSED && t + DT >= ROUSED {
                    sounds.write(PlaySound::at("bride_shriek", pos).pitch(0.95).volume(1.1));
                    trauma.0 = (trauma.0 + 0.35).min(1.0);
                    b.spread = 60.0;
                }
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
                // (Her hand up, she keeps where she is; till she's had
                // enough of it.)
                let left = if warding { if b.warding > WARDS_FOR { 0.0 } else { left.max(DT * 2.0) } } else { left };
                if warding {
                    vel *= 0.3;
                    face = if b.faces.x < 0.0 { -1.0 } else { 1.0 };
                }
                let left = if frozen { left.max(0.35) } else { left };
                let answer = !frozen && b.pressed > health.max * PRESSED && !inside && b.only.is_none();
                if answer {
                    let act = if b.ready[Act::Vanish as usize] <= 0.0 && roll(11) < 0.5 { Act::Vanish } else { Act::Train };
                    b.begin(act, roll(12))
                } else if left <= 0.0 && !inside && !(b.lances.iter().any(|p| p.wait > 0.0) && b.verse == 1) {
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
                    sounds.write(PlaySound::at("bride_shriek", pos).pitch(if holds == DRAW.0 { 1.12 } else { 1.3 }).volume(if holds == DRAW.0 { 0.75 } else { 0.55 }));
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
                    sounds.write(PlaySound::at("bride_breath", pos).pitch(0.92 / haste).volume(1.2));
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
                if b.lifted >= health.max * HUSHED {
                    b.taken = 0.0;
                    sounds.write(PlaySound::at("bride_gasp", pos).pitch(1.1).volume(1.4));
                    Doing::Reel(REEL)
                } else if t + DT >= LIFT * haste {
                    b.fan = sounding(&sim, m);
                    Doing::Wail(0.0)
                } else {
                    Doing::Lift(t + DT)
                }
            }
            Doing::Wail(t) => {
                let m = pos + mouth(face);
                let beat = |t: f32| (t / RINGS).floor() as i32;
                if (t == 0.0 || beat(t) != beat(t - DT))
                    && let Some(reach) = RING.1.get(beat(t) as usize).copied()
                {
                    b.rings.push(Ring { at: m, age: 0.0, reach, struck: false });
                    b.spread = 75.0;
                    shocks.0.push(crate::fx::Shock { at: m, age: 0.0, radius: 30.0, was: 0.0, steady: Some((RING.0, reach)) });
                    // (Lower each time, and more of it.)
                    sounds.write(PlaySound::at("bride_scream", pos).pitch(1.12 - 0.12 * beat(t) as f32).volume(0.85 + 0.12 * beat(t) as f32));
                    trauma.0 = (trauma.0 + 0.28 + 0.08 * beat(t) as f32).min(0.8);
                    flares.write(crate::fx::Flare { at: m, color: [0.7, 0.95, 1.3], life: 0.25 });
                }
                if t + DT >= RINGS * RING.1.len() as f32 + 0.25 { Doing::Rest(1.35) } else { Doing::Wail(t + DT) }
            }
            Doing::Toss(t) => {
                face = toward;
                vel.y = settle(pos);
                if t == 0.0 {
                    sounds.write(PlaySound::at("bride_whisper", pos).volume(1.3));
                }
                let when = TOSS * 0.72;
                if t < when && t + DT >= when {
                    let n = FLOWERS[v];
                    let up = pos + Vec2::new(5.0 * face, 26.0);
                    for i in 0..n {
                        let a = std::f32::consts::PI * (0.12 + 0.76 * i as f32 / (n - 1) as f32);
                        b.lances.push(Lance { pos: up, vel: Vec2::ZERO, hang: Vec2::new(a.cos() * 40.0, 30.0 + a.sin() * 24.0), wait: LANCE_GOES.0 + LANCE_GOES.1 * i as f32, age: 0.0, aim: Vec2::Y, trail: [up; TRAIL] });
                    }
                    // (Her flowers, gone up in it.)
                    sparks.emit(&DEAD_ROSE, 16, up, Vec2::Y, Vec2::ZERO);
                    sparks.emit(&COLD_FIRE, 30, up, Vec2::Y, Vec2::ZERO);
                    flares.write(crate::fx::Flare { at: up, color: [0.5, 0.8, 1.4], life: 0.35 });
                    sounds.write(PlaySound::at("ignite", up).pitch(0.6));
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
                    sounds.write(PlaySound::at("bride_shriek", pos).pitch(1.2).volume(0.6));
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
                    // (Crying, her arms out.)
                    sounds.write(PlaySound::at("bride_sob", pos).pitch(1.05).volume(2.0));
                }
                if t + DT >= OPEN * haste {
                    let way = target.map_or(Vec2::X * face, |(_, tp, ..)| Vec2::new(face, ((tp.y - pos.y) / (tp.x - pos.x).abs().max(20.0)).clamp(-0.5, 0.5)).normalize());
                    sounds.write(PlaySound::at("swing_heavy", pos).pitch(1.0));
                    sounds.write(PlaySound::at("bride_shriek", pos).pitch(0.9).volume(0.9));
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
                            sounds.write(PlaySound::at("bride_shriek", pos).pitch(1.22));
                            Doing::Reel(REEL * 0.6)
                        } else if t + DT >= HOLD {
                            let away = Vec2::new(face, 0.5).normalize();
                            hits.write(Hit { by: Some(e), target: who, damage: KISS, harm: Harm::Frost, knock: away * 260.0, stun: 0.3, at, dir: away, weight: 1.8, crit: false });
                            health.hp = (health.hp + health.max * MENDS).min(health.max);
                            sparks.emit(&MOTES, 30, at, -away, Vec2::ZERO);
                            sounds.write(PlaySound::at("bride_whisper", at).pitch(0.8).volume(1.6));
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
                    sounds.write(PlaySound::at("bride_whisper", to).volume(1.2));
                }
                if t + DT >= VANISH.1 * haste {
                    drapes.shift(to - pos);
                    pos = to;
                    face = target.map_or(face, |(_, tp, ..)| if tp.x < pos.x { -1.0 } else { 1.0 });
                    sparks.emit(&MOTES, 24, pos, Vec2::Y, Vec2::ZERO);
                    b.spread = 40.0;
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
                    sounds.write(PlaySound::at("bride_moan", pos).pitch(1.1));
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
                            b.guests.push(Guest { pos: Vec2::new(tp.x - way * GUEST_FROM, f + y), way, low, wait: 0.9 + PARTY.1 * haste * i as f32, age: 0.0, cut: 0.0, seed: tick.wrapping_mul(31) + i as u64 });
                        }
                    }
                }
                let last = 0.9 + PARTY.1 * haste * n as f32;
                if t + DT >= last { Doing::Rest(0.7) } else { Doing::Call(t + DT) }
            }
            Doing::Look(t) => {
                // (All's still; what light there is goes; then her eyes.)
                let up = LOOK * haste;
                face = toward;
                vel.y = settle(pos);
                if t == 0.0 {
                    sounds.write(PlaySound::at("bride_breath", pos).pitch(0.8).volume(1.5));
                }
                if t < up * 0.5 && t + DT >= up * 0.5 {
                    sounds.write(PlaySound::at("bride_whisper", pos).pitch(0.72).volume(2.0));
                }
                burning(&mut sparks, pos, face, ((t / up - 0.6) / 0.4).clamp(0.0, 1.0), tick);
                if t + DT < up {
                    Doing::Look(t + DT)
                } else {
                    let eyes = pos + mouth(face) + Vec2::Y * 3.0;
                    flares.write(crate::fx::Flare { at: eyes, color: [1.0, 1.5, 2.0], life: 0.35 });
                    sparks.emit(&MOTES, 18, eyes, Vec2::X * face, Vec2::ZERO);
                    sounds.write(PlaySound::at("bride_shriek", pos).pitch(0.62).volume(0.9));
                    let met = target.filter(|&(who, tp, _, _, dodges)| {
                        let theirs = bodies.get(who).map_or(0.0, |x| x.1.loco.facing);
                        !dodges && terror.is_none() && (pos.x - tp.x) * theirs > 0.0 && tp.distance(pos) < LOOKS && unwalled(&sim, eyes, tp)
                    });
                    match met {
                        Some((who, ..)) => {
                            frights.write(Terrify { who, of: eyes, secs: FROZEN });
                            Doing::Near(0.0, who)
                        }
                        None => Doing::Rest(1.3),
                    }
                }
            }
            Doing::Near(t, who) => {
                face = toward;
                burning(&mut sparks, pos, face, 1.0, tick);
                let to = target.filter(|x| x.0 == who).map(|(_, tp, th, ..)| Vec2::new(tp.x - face * NEAR, ground(&sim, tp).filter(|f| tp.y - th.y - f < 60.0).unwrap_or(tp.y - th.y) + half.y + HOVER));
                if let Some(to) = to {
                    // (There as they come to themselves, however far it was.)
                    vel = ((to - pos) / (FROZEN - t).max(0.25) * 1.6).clamp_length_max(330.0);
                }
                if t + DT < FROZEN {
                    Doing::Near(t + DT, who)
                } else if to.is_some_and(|to| to.distance(pos) < 60.0) {
                    Doing::Open(0.0)
                } else {
                    Doing::Stalk(PAUSE[v])
                }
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
        // Not there to be hit; or turning magic; or anyone's.
        if next.away() != untouched {
            let mut her = commands.entity(e);
            if untouched { her.remove::<Untouched>() } else { her.insert(Untouched) };
        }
        shade.set(next.away() || b.alpha < 0.5, matches!(next, Doing::Rake(..) | Doing::Sweep(..) | Doing::Lunge(..) | Doing::Hold(..) | Doing::Near(..)), next.striking());
        health.shut = if next.away() { Shut::All } else if next.guards() { Shut::Magic } else { Shut::Open };
        if next.guards() {
            wards.up.push(Warded { who: e, at: pos, r: WARD });
        }
        // The lights round her: straining as she lifts her veil, out as she
        // screams; out while she's gone; out as her verse turns.
        let out = match next {
            Doing::Lift(t) => 0.75 * (t / (LIFT * haste)).powi(2),
            Doing::Wail(t) => if t.rem_euclid(RINGS) < 0.32 { 1.0 } else { 0.7 },
            Doing::Turn(t) => if t < 1.0 { 1.0 } else { 0.5 },
            Doing::Fade(t) => t / VANISH.0,
            Doing::Gone(..) => 0.95,
            Doing::Look(t) => 0.97 * (t / 0.4).min(1.0),
            Doing::Near(..) => 0.9,
            Doing::Rouse(t) if t > ROUSED => 0.9,
            _ => 0.0,
        };
        haunting.out = if out > haunting.out { out } else { (haunting.out - DT * 4.0).max(out) };
        haunting.also.clear();
        haunting.also.extend(b.guests.iter().filter(|g| g.wait <= 0.0 && g.cut <= 0.0).map(|g| (g.pos, GUEST_HAUNTS)));
        b.spread = (b.spread - DT * 90.0).max(0.0);
        let clip = match next {
            Doing::Rouse(_) | Doing::Stalk(_) | Doing::Rise(_) if b.pane > 0.0 && warding => if b.warding < 0.14 { "ward" } else { "warding" },
            _ => next.clip(),
        };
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
    mut flares: MessageWriter<crate::fx::Flare>,
) {
    let cut = |p: Vec2, near: Vec2, me: Entity| blades.0.iter().any(|bl| bl.who != me && bl.cells.iter().any(|c| ((*c - p).abs() - near).max_element() <= 0.0));
    for (e, mut b, k) in &mut brides {
        let b = &mut *b;
        let her = k.body.pos;
        let target = targets.iter().filter(|(_, _, t, _)| t.hunted()).min_by(|x, y| x.2.off(x.1.body.pos.distance(her)).total_cmp(&y.2.off(y.1.body.pos.distance(her)))).map(|(o, k, _, i)| (o, k.body.pos, k.body.half, i.is_some_and(|i| i.dodge)));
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
                if d - th.x <= now.min(r.reach) && d + th.x >= was {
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
        b.rings.retain(|r| r.age * RING.0 < r.reach);
        // Her lances.
        b.lances.retain_mut(|p| {
            p.age += DT;
            p.wait -= DT;
            let to = target.map_or(p.pos - Vec2::Y * 50.0, |(_, tp, ..)| tp);
            let at_you = (to - p.pos).normalize_or(Vec2::NEG_Y);
            if p.wait > 0.0 {
                // (Drawing itself in, back along its own aim.)
                let drawn = (1.0 - p.wait / TREMBLE).clamp(0.0, 1.0);
                p.aim = (p.aim + at_you * DT * 9.0).normalize_or(at_you);
                let to = her + p.hang + Vec2::new((p.age * 2.1 + p.hang.x).cos() * 2.0, (p.age * 3.0 + p.hang.x).sin() * 2.5) - p.aim * 9.0 * drawn;
                p.pos += (to - p.pos) * (DT * 9.0).min(1.0);
                p.trail = std::array::from_fn(|i| p.pos - p.aim * i as f32 * 0.7);
                return true;
            }
            if p.vel == Vec2::ZERO {
                p.aim = at_you;
                p.vel = at_you * LANCE_OFF.0;
                p.age = 0.0;
                sounds.write(PlaySound::at("wraith_wail", p.pos).pitch(2.3).volume(0.4));
                sounds.write(PlaySound::at("swing_light", p.pos).pitch(1.3).volume(0.7));
                sparks.emit(&COLD_FIRE, 14, p.pos, -at_you, Vec2::ZERO);
                flares.write(crate::fx::Flare { at: p.pos, color: [0.35, 0.6, 1.1], life: 0.18 });
            }
            if p.age < LANCE_BENDS.1 {
                let off = p.aim.angle_to(at_you).clamp(-LANCE_BENDS.0 * DT, LANCE_BENDS.0 * DT);
                p.aim = Vec2::from_angle(off).rotate(p.aim);
            }
            p.vel = p.aim * (LANCE_OFF.0 + LANCE_OFF.1 * p.age).min(LANCE.0);
            let from = p.pos;
            p.pos += p.vel * DT;
            p.trail.copy_within(0..TRAIL - 1, 1);
            p.trail[0] = from;
            let way = p.aim;
            sparks.emit(&COLD_FIRE, 1, from - way * 6.0, -way, p.vel * 0.15);
            let met = cut(p.pos, Vec2::splat(5.0), e);
            if met {
                sounds.write(PlaySound::at("glance", p.pos).pitch(1.5).volume(0.7));
            }
            let struck = target.filter(|&(_, tp, th, dodges)| !dodges && ((p.pos - tp).abs() - th - 2.0).max_element() < 0.0);
            if let Some((who, ..)) = struck.filter(|_| !met) {
                strike(who, LANCE_HIT, Harm::Pierce, p.pos, way, 120.0);
            }
            let rock = solid(&sim, p.pos) || solid(&sim, from.lerp(p.pos, 0.5));
            let over = met || struck.is_some() || rock || p.age > LANCE.1;
            if over {
                sparks.emit(&COLD_FIRE, 22, from, -way, Vec2::ZERO);
                sparks.emit(&MOTES, 10, from, -way, Vec2::ZERO);
                flares.write(crate::fx::Flare { at: from, color: [0.45, 0.75, 1.3], life: 0.22 });
                sounds.write(PlaySound::at("frost_set", from).pitch(1.7).volume(0.35));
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
                // (Each its own scream, over a groan.)
                sounds.write(PlaySound::at("groan", g.pos).pitch(if g.low { 0.7 } else { 1.6 }).volume(0.6));
                sounds.write(PlaySound::at("bride_scream", g.pos).pitch(if g.low { 0.55 } else { 0.78 } + 0.015 * (g.pos.x % 10.0)).volume(0.4));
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
/// stopped.
fn struck(mut felt: MessageReader<crate::combat::Felt>, mut brides: Query<&mut Bride>, mut sounds: MessageWriter<PlaySound>) {
    for f in felt.read() {
        if let Ok(mut b) = brides.get_mut(f.target) {
            if f.dealt > 6.0 && b.cries <= 0.0 && !matches!(b.doing, Doing::Wail(_) | Doing::Lift(_)) {
                b.cries = 1.9;
                sounds.write(PlaySound::at("bride_gasp", f.at).volume(0.9));
            }
            b.taken += f.dealt.max(0.0);
            b.lifted += f.dealt.max(0.0);
            b.pressed += f.dealt.max(0.0);
        }
    }
}

/// The ground under her freezes: colder and colder, and ice up out of it;
/// it thaws by itself when she's gone from there.
fn freeze(mut sim: ResMut<SimWorld>, mut brides: Query<(Entity, &mut Bride, &Kinematics)>, mut sounds: MessageWriter<PlaySound>) {
    let tick = sim.world.tick();
    for (e, mut b, k) in &mut brides {
        let b = &mut *b;
        b.rime.retain_mut(|s| {
            s.age += DT;
            s.age < SPIKE
        });
        let gone = matches!(b.doing, Doing::Gone(..)) || b.freed.is_some();
        let bursting = b.spread > 30.0;
        if gone || (tick + e.to_bits()) % if bursting { 2 } else { ICE.1 } != 0 {
            continue;
        }
        let feet = k.body.pos - Vec2::Y * k.body.half.y * 0.5;
        let wide = ICE.0 + b.spread;
        let under = |x: f32| ground(&sim, Vec2::new(x, feet.y)).filter(|y| feet.y - y < 70.0);
        let mut cold = Vec::new();
        let mut x = -wide;
        while x <= wide {
            if let Some(y) = under(feet.x + x) {
                let at = CellPos::from_world(feet.x + x, y - 1.0);
                if sim.world.get(at).is_some_and(|c| c.heat > ICE_COLD.1) {
                    cold.push(at);
                }
            }
            x += 3.0;
        }
        for i in 0..if bursting { 5 } else { 2 } {
            let u = souls::roll(tick + i, e.to_bits()) * 2.0 - 1.0;
            let x = feet.x + u * wide;
            if let Some(y) = under(x)
                && b.rime.len() < 130
                && !b.rime.iter().any(|s| (s.at.x - x).abs() < 2.2)
            {
                let near = 1.0 - u.abs();
                b.rime.push(Spike { at: Vec2::new(x.floor(), y), tall: 2.0 + (2.0 + 6.0 * near) * souls::roll(tick + i, 5), lean: u * 0.5 + (souls::roll(tick + i, 6) - 0.5) * 0.5, age: 0.0 });
                if souls::roll(tick + i, 7) < 0.08 {
                    sounds.write(PlaySound::at("glance", Vec2::new(x, y)).pitch(0.6).volume(0.2));
                }
            }
        }
        for at in cold {
            sim.queue(WorldEdit::Heat { center: at, radius: 2, amount: ICE_COLD.0 });
        }
    }
}

/// How much of her shows, on her picture (after the tint, which sets its
/// colour).
fn fade_in(brides: Query<(&Bride, &Children)>, mut sprites: Query<&mut Sprite, Without<CanvasSprite>>) {
    for (b, children) in &brides {
        for c in children.iter() {
            if let Ok(mut s) = sprites.get_mut(c) {
                // (Free, she's in the light of the fire, not of the grave.)
                if b.freed.is_some_and(|f| !matches!(f.how, tomb::Free::Off(_))) {
                    s.color = Color::srgb(1.0, 0.9, 0.78);
                }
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
/// (Her ice is in the world, and lit as it is.)
#[derive(Resource)]
pub struct Ice(Canvas);
impl Default for Ice {
    fn default() -> Self {
        Ice(Canvas::new("Bride's ice", 10.6))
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

/// One of the party.
fn draw_guest(px: &mut Pixels, g: &Guest) {
    let going = (g.age * GUEST / GUEST_FROM - 1.6).max(0.0) * 2.0;
    let come = (g.age / 0.3).min(1.0) * (1.0 - going).clamp(0.0, 1.0) * if g.cut > 0.0 { 1.0 - g.cut / 0.35 } else { 1.0 };
    let how = match g.seed % 3 {
        _ if g.low => Torment::Crawls,
        0 => Torment::Reaches,
        1 => Torment::Claws,
        _ => Torment::Racked,
    };
    souls::soul(px, &Soul { at: g.pos, way: g.way, how, seed: g.seed, t: g.age, alpha: come, apart: (g.cut / 0.35).clamp(0.0, 1.0) });
}

/// A ring of her scream: not a line but a wave of it, torn at its front,
/// streaming away behind, and in it the faces of everyone who's heard it.
fn draw_ring(px: &mut Pixels, r: &Ring, fan: &[f32], t: f32) {
    let far = r.age * RING.0;
    let left = 1.0 - (far / r.reach).clamp(0.0, 1.0).powi(3);
    let salt = r.at.x * 0.13 + r.at.y * 0.07;
    let deep = 66.0f32.min(far);
    let out = far + 6.0;
    for y in -out as i32..=out as i32 {
        let across = (out * out - (y * y) as f32).max(0.0).sqrt();
        let hole = ((far - deep).powi(2) - (y * y) as f32).max(0.0).sqrt();
        for x in -across as i32..=across as i32 {
            if (x as f32).abs() < hole {
                continue;
            }
            let p = Vec2::new(x as f32, y as f32);
            let d = p.length();
            let a = p.y.atan2(p.x).rem_euclid(std::f32::consts::TAU);
            let reach = fan.get((a / std::f32::consts::TAU * SPOKES as f32) as usize % SPOKES).copied().unwrap_or(r.reach);
            if d > reach {
                continue;
            }
            // Streaks, each its own length, all the way round (noise off a
            // circle, so it meets itself).
            let c = Vec2::from_angle(a);
            let streak = noise(c.x * 21.0 + 60.0 + salt, c.y * 21.0 + 60.0);
            let fine = noise(c.x * 62.0 + 90.0, c.y * 62.0 + 90.0 + salt);
            let edge = far + 7.0 * (streak - 0.55) + 2.5 * (fine - 0.5) + 1.2 * (t * 38.0 + fine * 20.0).sin();
            let behind = edge - d;
            if behind < 0.0 {
                continue;
            }
            let long = 12.0 + 48.0 * streak * streak + 9.0 * fine;
            if behind > long {
                continue;
            }
            let u = behind / long;
            let grain = noise(a * 34.0, d * 0.16 - t * 16.0);
            let hot = (1.0 - behind / 2.6).max(0.0);
            let k = (1.0 - u).powf(1.25) * (0.36 + 0.5 * grain + 0.25 * fine) + hot * 0.4 * (0.4 + streak);
            let alpha = ((1.0 - u).powf(0.9) * (0.2 + 0.75 * grain) + hot * 0.45) * left;
            // (Thin, it breaks up into cells.)
            if alpha < 0.3 && (x + y).rem_euclid(2) == 0 {
                continue;
            }
            px.over((r.at.x + p.x).floor() as i32, (r.at.y + p.y).floor() as i32, tone(k), alpha);
        }
    }
    let n = 8;
    let size = 0.9 + 1.2 * (far / RING.1[1]).min(1.2);
    if far < 26.0 {
        return;
    }
    for i in 0..n {
        let a = std::f32::consts::TAU * (i as f32 + 0.35 * (souls::roll(i as u64, salt.to_bits() as u64) - 0.5)) / n as f32 + 0.17 + salt;
        let c = Vec2::from_angle(a);
        let reach = fan.get((a.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * SPOKES as f32) as usize % SPOKES).copied().unwrap_or(r.reach);
        if reach < far - 2.0 {
            continue;
        }
        let way = if c.x < 0.0 { -1.0 } else { 1.0 };
        let gape = 0.75 + 0.25 * (t * 21.0 + i as f32 * 2.1).sin();
        let at = r.at + c * (far - 10.0 * size) + Vec2::new((t * 47.0 + i as f32).sin(), (t * 41.0 + i as f32 * 3.0).sin()) * 0.8;
        souls::face(px, at, way, (c.y * 0.55).clamp(-0.6, 0.6), size, gape, i as u64, 0.95 * left);
    }
}

/// One of her lances: a spearhead of cold fire, what burns off it twisting
/// away behind.
fn draw_lance(px: &mut Pixels, p: &Lance, t: f32) {
    const FIRE: [[u8; 3]; 6] = [[36, 20, 92], [78, 58, 190], [74, 132, 246], [118, 206, 255], [206, 246, 255], [255, 255, 255]];
    let fire = |k: f32| FIRE[(k.clamp(0.0, 0.999) * 6.0) as usize];
    let flies = p.wait <= 0.0;
    let drawn = if flies { 1.0 } else { (1.0 - p.wait / TREMBLE).clamp(0.0, 1.0) };
    let born = if flies { 1.0 } else { (p.age / 0.25).min(1.0) };
    let shake = if !flies && drawn > 0.0 { Vec2::new((t * 90.0).sin(), (t * 71.0).cos()) * drawn * 0.8 } else { Vec2::ZERO };
    let at = p.pos + shake;
    let side = p.aim.perp();
    if flies {
        // What's burning off it: a wake, and two strands wound round it.
        for i in (0..TRAIL - 1).rev() {
            let (a, b) = (p.trail[i], p.trail[i + 1]);
            let steps = a.distance(b).ceil().max(1.0) as i32;
            for s in 0..steps {
                let u = (i as f32 + s as f32 / steps as f32) / (TRAIL - 1) as f32;
                let q = a.lerp(b, s as f32 / steps as f32);
                let wide = 2.6 * (1.0 - u).powf(0.7);
                let lick = noise(q.x * 0.25 + q.y * 0.25, t * 13.0);
                let w = wide.ceil() as i32;
                for o in -w..=w {
                    let off = (o as f32 / wide.max(0.5)).abs();
                    if off <= 1.0 && lick > u * 0.85 {
                        let c = q + side * o as f32;
                        px.over(c.x.floor() as i32, c.y.floor() as i32, fire(0.62 * (1.0 - u) * (1.0 - 0.6 * off) + 0.1), 0.6 * (1.0 - u));
                    }
                }
                for strand in [0.0, std::f32::consts::PI] {
                    let turn = u * 15.0 - t * 26.0 + strand;
                    let c = q + side * turn.sin() * (1.5 + 5.0 * u);
                    px.over(c.x.floor() as i32, c.y.floor() as i32, fire(0.9 - 0.75 * u), (0.95 - 0.8 * u) * if turn.cos() > 0.0 { 1.0 } else { 0.45 });
                }
            }
        }
    } else {
        // Hanging: fire about it, and motes going round.
        for i in 0..3 {
            let a = t * 5.0 + i as f32 * 2.09 + p.hang.x;
            let c = at + Vec2::new(a.cos() * 7.0, a.sin() * 3.0);
            px.over(c.x.floor() as i32, c.y.floor() as i32, fire(0.7), 0.8 * born);
        }
    }
    // The head: long, barbed, white down its middle, burning at its edge.
    let long = (9.0 + 4.0 * drawn) * born;
    let r = 14;
    for y in -r..=r {
        for x in -r..=r {
            let v = Vec2::new(x as f32, y as f32);
            let (fore, off) = (v.dot(p.aim), v.dot(side).abs());
            // (From its tail's end, -1, to its point, 1.)
            let u = fore / long;
            if !(-1.0..=0.75).contains(&u) {
                continue;
            }
            let blade = if u > -0.1 { 3.1 * (0.75 - u) / 0.85 } else { 1.0 + 2.1 * (1.0 + (u + 0.1) / 0.32).max(0.0) };
            let lick = 1.5 * noise(x as f32 * 0.5 + t * 9.0, y as f32 * 0.5 - t * 14.0) * (1.0 - u);
            let wide = (blade + lick) * born;
            if off > wide {
                continue;
            }
            let k = 1.0 - (off / wide.max(0.6)).powf(1.3) * 0.75 - 0.25 * (-u).max(0.0) + 0.15 * drawn;
            px.over((at.x + v.x).floor() as i32, (at.y + v.y).floor() as i32, fire(k), 0.95 * born);
        }
    }
    // (Drawing itself in: a ring closing on it.)
    if !flies && drawn > 0.0 {
        for i in 0..14 {
            let q = at + Vec2::from_angle(i as f32 * std::f32::consts::TAU / 14.0 + t * 6.0) * (4.0 + 13.0 * (1.0 - drawn));
            px.over(q.x.floor() as i32, q.y.floor() as i32, fire(0.55 + 0.4 * drawn), 0.9);
        }
    }
}

/// Her ward: the cold itself, opened out from her palm like a second veil:
/// a dome of lace turned a little toward us, its edge torn, the far side
/// of it showing faintly through. Struck, a ring runs out over it from
/// there, in the colour of what struck it.
fn draw_pane(px: &mut Pixels, at: Vec2, faces: Vec2, out: f32, ripples: &[(Vec2, f32, (u8, u8, u8))], t: f32) {
    let r = WARD + 1.0;
    let open = 1.3 * (1.0 - (1.0 - out).powi(3));
    let tilted = |v: Vec2, z: f32| (v * (1.0 - z * z).sqrt()).extend(z);
    let axis = tilted(faces, 0.42);
    let side = faces.perp().extend(0.0);
    let up = axis.cross(side);
    let n = r.ceil() as i32;
    for y in -n..=n {
        for x in -n..=n {
            let flat = Vec2::new(x as f32, y as f32) / r;
            if flat.length_squared() > 1.0 {
                continue;
            }
            let deep = (1.0 - flat.length_squared()).sqrt();
            let glass = (1.0 - deep).powi(3);
            let (mut lit, mut color) = (0.0f32, Vec3::ZERO);
            // (The far side of it, then the near.)
            for (z, much) in [(-deep, 0.32), (deep, 1.0)] {
                let p = flat.extend(z);
                let round = p.dot(axis).clamp(-1.0, 1.0).acos();
                let turn = p.dot(up).atan2(p.dot(side));
                // Lace: spokes, and scallops hung between them, wider the
                // further out; at the edge they hang loose.
                let spokes = ((turn + 0.2 * t) * 16.0 / std::f32::consts::TAU).rem_euclid(1.0);
                let bow = (spokes - 0.5).abs() * 2.0;
                let torn = 0.10 * bow * bow + 0.12 * noise(turn * 3.0 + 20.0, t * 1.2);
                let edge = open - torn;
                if round > edge {
                    continue;
                }
                let rows = (round * 4.6 + 0.34 * bow * bow - t * 0.4).rem_euclid(1.0);
                let thread = (1.0 - (rows / 0.17).min(1.0)).max(1.0 - (spokes.min(1.0 - spokes) * round.sin() / 0.05).min(1.0));
                let rim = (1.0 - (edge - round) / 0.07).clamp(0.0, 1.0);
                let grain = noise(p.x * 9.0 + 40.0, p.y * 9.0 + 40.0 - t * 1.5);
                let mut l = 0.6 * thread * (0.35 + 0.65 * grain) + 0.6 * rim + 0.7 * glass + 0.10;
                for (way, age, c) in ripples {
                    let off = p.dot(tilted(*way, 0.25)).clamp(-1.0, 1.0).acos();
                    let left = 1.0 - age / 0.7;
                    // (It runs along the threads, mostly.)
                    let ring = (1.0 - (off - age * 4.2).abs() / 0.12).max(0.0) * left * left * (0.45 + 0.55 * thread);
                    let hit = ring + (1.0 - off / 0.45).max(0.0) * (1.0 - age / 0.16).max(0.0);
                    l += hit * 0.8;
                    color += Vec3::new(c.0 as f32, c.1 as f32, c.2 as f32) * hit.min(1.0) * much;
                }
                lit += l * much;
            }
            let alpha = (lit * out).min(0.92);
            if alpha < 0.13 || alpha < 0.3 && (x + y).rem_euclid(2) == 0 {
                continue;
            }
            let base = tone(0.35 + 0.6 * lit.min(1.0));
            let c = std::array::from_fn(|i| (base[i] as f32 * 0.9 + color[i] * 0.7).min(255.0) as u8);
            px.over((at.x + x as f32).floor() as i32, (at.y + y as f32).floor() as i32, c, alpha);
        }
    }
    // What it's all hung from: her palm.
    let palm = at + Vec2::new(11.0 * faces.x.signum(), 22.0);
    for i in 0..10 {
        let a = i as f32 * std::f32::consts::TAU / 10.0 + t * 5.0;
        let q = palm + Vec2::from_angle(a) * (2.0 + 2.5 * (t * 9.0 + i as f32 * 1.7).sin().abs());
        px.over(q.x.floor() as i32, q.y.floor() as i32, tone(0.95), 0.85 * out);
    }
}

/// The ice under her: spikes, lit down one side.
fn draw_ice(px: &mut Pixels, s: &Spike) {
    let up = (s.age / 0.35).min(1.0);
    let up = 1.0 - (1.0 - up).powi(3);
    let left = ((SPIKE - s.age) / 1.6).clamp(0.0, 1.0);
    let tall = s.tall * up * left;
    for y in 0..tall.ceil() as i32 {
        let u = y as f32 / tall.max(0.1);
        let wide = if s.tall > 5.0 { 1.6 * (1.0 - u) } else { 0.9 * (1.0 - u) };
        let mid = s.at.x + s.lean * y as f32;
        for x in -(wide.round() as i32)..=wide.round() as i32 {
            let c = if u > 0.75 { [244, 253, 255] } else if x as f32 * s.lean > 0.0 { [112, 160, 204] } else { [186, 222, 242] };
            px.over((mid + x as f32).floor() as i32, s.at.y as i32 + y, c, 0.55 + 0.35 * u);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<SimWorld>,
    mut ice: ResMut<Ice>,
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
    let any = brides.iter().any(|(b, _)| !b.rime.is_empty());
    if let Some(mut px) = ice.0.frame(&mut commands, &mut images, &mut sprites, centre, wide, any) {
        for s in brides.iter().flat_map(|(b, _)| &b.rime) {
            draw_ice(&mut px, s);
        }
    }
    let any = brides.iter().any(|(b, _)| !b.guests.is_empty());
    if let Some(mut px) = behind.0.frame(&mut commands, &mut images, &mut sprites, centre, wide, any) {
        for (b, _) in &brides {
            for g in b.guests.iter().filter(|g| g.wait <= 0.0) {
                draw_guest(&mut px, g);
            }
        }
    }
    let any = brides.iter().any(|(b, _)| !b.lances.is_empty() || !b.rings.is_empty() || b.pane > 0.0 || !b.ripples.is_empty() || matches!(b.doing, Doing::Lift(_) | Doing::Wail(_) | Doing::Coil(_) | Doing::Sweep(..)));
    let Some(mut px) = before.0.frame(&mut commands, &mut images, &mut sprites, centre, wide, any) else { return };
    for (b, k) in &brides {
        let face = if k.loco.facing < 0.0 { -1.0 } else { 1.0 };
        let m = k.body.pos + mouth(face);
        // How far each of her screams will get: motes, a thin ring of them,
        // closing up as she lifts her veil, there till that one's out.
        let (near, out) = match b.doing {
            Doing::Lift(s) => ((s / LIFT).min(1.0), 0),
            Doing::Wail(s) => (1.0, (s / RINGS) as usize + 1),
            _ => (0.0, RING.1.len()),
        };
        for (r, reach) in RING.1.iter().enumerate().skip(out) {
            let n = (reach * 0.7) as i32;
            let turn = if r % 2 == 0 { 0.25 } else { -0.2 };
            for i in 0..n {
                let a = std::f32::consts::TAU * i as f32 / n as f32 + t * turn;
                let p = m + Vec2::from_angle(a) * (reach - 1.0);
                if (i % 5) as f32 <= 3.0 * near && !solid(&sim, p) {
                    dab(&mut px, p, [150, 190, 225], (0.15 + 0.4 * near) * (1.0 - 0.22 * r as f32));
                }
            }
        }
        // Her scream, stopped where rock's in the way.
        for r in &b.rings {
            draw_ring(&mut px, r, &b.fan, t);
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
        for p in &b.lances {
            draw_lance(&mut px, p, t);
        }
        if b.pane > 0.0 {
            draw_pane(&mut px, k.body.pos, b.faces, b.pane, &b.ripples, t);
        }
    }
}

/// Torn apart: motes, dead roses, and she leaves a heart.
fn on_death(mut commands: Commands, mut torn: MessageReader<dying::Torn>, items: Option<Res<crate::hands::items::Items>>, mut sparks: ResMut<crate::vfx::Sparks>, mut sounds: MessageWriter<PlaySound>, mut flares: MessageWriter<crate::fx::Flare>, mut trauma: ResMut<crate::fx::Trauma>) {
    for d in torn.read() {
        if d.kind != "ghost_bride" {
            continue;
        }
        let at = d.at;
        sounds.write(PlaySound::at("bride_scream", at).pitch(0.72));
        sounds.write(PlaySound::at("bride_moan", at).pitch(0.7));
        sounds.write(PlaySound::at("frost_set", at).pitch(0.5).volume(1.0));
        trauma.0 = (trauma.0 + 0.6).min(1.0);
        flares.write(crate::fx::Flare { at, color: [0.9, 1.2, 1.6], life: 0.8 });
        for i in 0..9 {
            let y = 26.0 * (i as f32 / 4.0 - 1.0);
            sparks.emit(&MOTES, 16, at + Vec2::Y * y, Vec2::Y, Vec2::Y * 20.0);
        }
        sparks.emit(&DEAD_ROSE, 24, at + Vec2::Y * 20.0, Vec2::Y, Vec2::ZERO);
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
        // So does her look; and from no further than it reaches.
        assert!(near[Act::Look as usize] == 0 && tally(2, 120.0, 0.0, None)[Act::Look as usize] > 80 && tally(3, LOOKS, 0.0, None)[Act::Look as usize] == 0);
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
    fn she_turns_magic_only_with_a_hand_free_and_isnt_there_till_spoken_to() {
        let way = Vec2::X;
        for d in [Doing::Draw(0.0, 0, 0.5), Doing::Rake(0.0, 0, way, 0.5, false), Doing::Lift(0.0), Doing::Wail(0.0), Doing::Toss(0.0), Doing::Coil(0.0), Doing::Sweep(0.0, false), Doing::Open(0.0), Doing::Lunge(0.0, way), Doing::Hold(0.0, Entity::PLACEHOLDER), Doing::Call(0.0), Doing::Look(0.0), Doing::Near(0.0, Entity::PLACEHOLDER), Doing::Rest(0.5), Doing::Reel(1.0)] {
            assert!(!d.guards() && !d.away(), "{}: anything hurts her", d.name());
            assert_eq!(d.striking(), !matches!(d, Doing::Rest(_) | Doing::Reel(_)), "{}: seen through", d.name());
        }
        for d in [Doing::Rouse(0.0), Doing::Stalk(1.0), Doing::Rise(0.0)] {
            assert!(d.guards() && !d.away(), "{}: magic comes back, a blade doesn't", d.name());
            assert!(!d.striking());
        }
        for d in [Doing::Wait, Doing::Speak(0.0, true), Doing::Gone(0.0, way)] {
            assert!(d.away(), "{}: nothing there to hit", d.name());
        }
        // Warding, she's sure to strike before long; her hand's up in time.
        assert!(WARDS_FOR < 1.5 && HAND.0 > 0.3);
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
        for (what, secs) in [("nails", DRAW.0), ("nails again", DRAW.1), ("train", COIL), ("arms", OPEN), ("wail", LIFT), ("coming back", VANISH.1), ("her look", LOOK)] {
            assert!(secs * quick > 0.33, "{what}: {:.2} s", secs * quick);
        }
        // Every blow of hers is one heart; her kiss, two.
        for d in [NAILS, WAIL, LANCE_HIT, TRAIN_HIT, GUEST_HIT] {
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
        for (i, reach) in RING.1.iter().enumerate() {
            assert!(reach - (LIFT * quick + RINGS * i as f32) * 143.0 < KEEP, "scream {i}");
        }
        // Each goes farther than the last.
        assert!(RING.1.is_sorted_by(|a, b| a + 40.0 < *b));
    }
}
