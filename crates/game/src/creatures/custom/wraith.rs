//! Wraiths: prisoners who died in their irons, and are in them still. One
//! body, one mind, one pair of chains (`irons`) for all of them; how each
//! died (`Death`) gives it its own ways of killing you.
//!
//! The **chain wraith**, hanged, is what they all come from, and keeps
//! you where it wants you. What it does, it does with one chain or the other:
//! - the **front** one it whirls overhead and lashes (hooked, you're dragged
//!   in and raked: dash, parry, or cut the chain), or, crowded, whirls
//!   round itself with the other;
//! - the **back** one it throws past you into a wall and hauls itself along,
//!   through you; or up into the roof over you, and pulls it down; or it
//!   drives both into the rock and goes in after them, and comes out behind
//!   you: you hear the chain in the wall, and see the dust it shakes out.
//!
//! A chain struck enough, or parried, parts, and it can't do what it did
//! with it. With neither it's loose: fast, frantic, at you with its hands,
//! and far easier hurt.
//!
//! The **frost wraith**, drowned, is in `frost`: a breath that sweeps the
//! room and leaves a ridge of rime, a chain that freezes to a spear. All
//! it needs, it has with it: no water, no ice.
//!
//! In rock they can't be hurt; out of the deep dark they fade at dawn. The
//! hanged one can't cross water. Dead, they leave their chains.

mod frost;
mod irons;

use bevy::prelude::*;
use platypus_sim::{CellPos, Kind, WorldEdit};
use serde::Deserialize;
use std::sync::{Arc, LazyLock};

use super::{CustomCreature, CustomSet, frame_anchor};
use crate::camera::MainCamera;
use crate::canvas::{Canvas, CanvasSprite, CanvasSprites, Pixels};
use crate::cloth::{ClothDef, Drapes};
use crate::combat::{Hit, Invulnerable, LiveBlades, Stamina};
use crate::creatures::body::animation::Animator;
use crate::creatures::body::elements::{Chilled, chill};
use crate::creatures::brain::villager::Hiding;
use crate::creatures::ghosts::{Shade, Terrified, dying};
use crate::creatures::haunt::Haunting;
use crate::creatures::{Controls, Disguised, Harm, Health, Kinematics, Phasing, Team, Took};
use crate::fx::{Flare, Trauma};
use crate::gear::shield::{Guard, RIPOSTE_WINDOW};
use crate::light::{Haze, LightSource};
use crate::magic::runes::Emitter;
use crate::magic::{CastRequest, Spellbook};
use crate::sound::PlaySound;
use crate::vfx::Sparks;
use crate::world::{ChunkLoader, SimWorld};
use irons::{Chain, Lying, Stone, cut};

/// How it died.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum Death {
    /// Hanged in its irons: the chain wraith.
    #[default]
    Chained,
    /// Drowned under ice: the frost wraith.
    Drowned,
}

/// Its settings (`params`) and what it's doing.
#[derive(Component, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Wraith {
    pub death: Death,
    /// How far its chain goes (cells), how far off you it keeps.
    pub reach: f32,
    pub keep: f32,
    /// What a chain takes before it parts (a blade's damage; a parry's
    /// `PARRIED`).
    pub irons: f32,
    /// Its rake: what it does (damage), how cold it leaves you (0..1 of a
    /// chill) and how long.
    pub rake: f32,
    pub cold: f32,
    pub cold_secs: f32,
    /// A cold round it this far (cells; 0: none): what comes near is
    /// chilled.
    pub aura: f32,
    #[serde(skip)]
    act: Act,
    /// How long it's been at it, and about at all (s).
    #[serde(skip)]
    time: f32,
    #[serde(skip)]
    clock: f32,
    /// Its next attack no sooner than this (s); how long it's open after
    /// the last.
    #[serde(skip)]
    wait: f32,
    #[serde(skip)]
    rest: f32,
    #[serde(skip)]
    victim: Option<Entity>,
    #[serde(skip)]
    aim: Vec2,
    /// Where it goes into the rock, or its hook's set; where it comes out
    /// (and which way that faces).
    #[serde(skip)]
    set: Vec2,
    #[serde(skip)]
    out: (Vec2, Vec2),
    #[serde(skip)]
    above: bool,
    /// This attack's struck already; how many more pounces; its last attack;
    /// how many it's made (what the next is hangs on it).
    #[serde(skip)]
    struck: bool,
    #[serde(skip)]
    more: u8,
    #[serde(skip)]
    last: Act,
    #[serde(skip)]
    made: u64,
    #[serde(skip)]
    chains: [Chain; 2],
    #[serde(skip)]
    stones: Vec<Stone>,
    /// Whoever it's after has stood about this long (s).
    #[serde(skip)]
    stood: f32,
    /// How much of it shows (inside rock it's faint).
    #[serde(skip)]
    alpha: f32,
    /// In the deep dark (it stays at dawn), decided where it first was.
    #[serde(skip)]
    deep: Option<bool>,
    /// Held up by a blow so much longer; so much already, this attack; no
    /// blade counts on its chain again till then (one swing, one cut).
    #[serde(skip)]
    hitch: f32,
    #[serde(skip)]
    hitched: f32,
    #[serde(skip)]
    nicked: f32,
    /// How bright it is with what it's about to do (0..1).
    #[serde(skip)]
    lit: f32,
    #[serde(skip)]
    ice: frost::Ice,
    #[serde(skip)]
    only: String,
}

impl Default for Wraith {
    fn default() -> Self {
        Wraith {
            death: Death::Chained,
            reach: 132.0,
            keep: 82.0,
            irons: 60.0,
            rake: 28.0,
            cold: 0.0,
            cold_secs: 0.0,
            aura: 0.0,
            act: Act::Sleep,
            time: 0.0,
            clock: 0.0,
            wait: 0.6,
            rest: 0.0,
            victim: None,
            aim: Vec2::ZERO,
            set: Vec2::ZERO,
            out: (Vec2::ZERO, Vec2::Y),
            above: false,
            struck: false,
            more: 0,
            last: Act::Sleep,
            made: 0,
            chains: default(),
            stones: Vec::new(),
            stood: 0.0,
            alpha: 0.0,
            deep: None,
            ice: default(),
            hitch: 0.0,
            hitched: 0.0,
            nicked: 0.0,
            lit: 0.0,
            only: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Act {
    /// Hanging in its place, waiting; its head coming up.
    #[default]
    Sleep,
    Wake,
    /// Up through ice, whose top is there.
    Rise(f32),
    Stalk,
    /// The front chain: whirled overhead (the tell), lashed, hooked in them
    /// and drawn in; and the rake.
    Raise,
    Lash,
    Drag,
    Rake,
    /// Its hands: drawn back (the tell) and out, and on them.
    Reach,
    Hold,
    /// Both chains out (the tell), then round and round.
    Whirl,
    Sweep,
    /// Both driven into the rock, and it after them; under there; the rock
    /// cracking where it'll come out; out.
    Drive,
    Under,
    Crack,
    Burst,
    /// The back chain thrown (the tell: its arm back), set in the rock and
    /// taut; itself hauled along it; or the roof hauled down.
    Cast(bool),
    Bite(bool),
    Haul,
    Tug,
    /// A chain's parted; it's been hurt out of what it was doing.
    Snap,
    Hurt,
    /// Loose: down (the tell), and at them; then spent.
    Crouch,
    Pounce,
    Pant,
    /// The drowned one's: a breath in, and out, from the floor up (`true`)
    /// or the roof down; its chain stiffening, and thrust.
    Inhale(bool),
    Breathe(bool),
    Aim,
    Thrust,
    Rest,
    Fade,
}

impl CustomCreature for Wraith {
    const NAME: &'static str = "wraith";

    fn build(app: &mut App) {
        frost::build(app);
        app.init_resource::<irons::ChainCanvas>()
            .init_resource::<Lying>()
            .add_observer(on_spawn)
            .add_observer(let_fall)
            .add_systems(FixedUpdate, (tick, irons::lie).in_set(CustomSet::Think))
            .add_systems(FixedUpdate, on_death.in_set(crate::world::TickSet::Bodies))
            .add_systems(Update, (fade_in, irons::draw.after(crate::creatures::body::animation::animate)).after(crate::creatures::body::elements::tint));
    }
}

const DT: f32 = (1.0 / crate::world::TICK_HZ) as f32;
/// Hunting what's this near (cells); going this fast (in rock; loose), this
/// high over them.
const AGGRO: f32 = 440.0;
const PACE: (f32, f32, f32) = (120.0, 72.0, 165.0);
const HOVER: f32 = 12.0;
/// The lash: its tell, its going out, at most so long dragging in, how fast.
const RAISE: f32 = 0.62;
const LASH: f32 = 0.16;
const DRAG: (f32, f32) = (0.9, 215.0);
const RAKE: f32 = 0.42;
const REACH: f32 = 0.55;
const HOLD: f32 = 0.45;
/// The whirl: its tell; so long, round so many times, so far out; its blow.
const WHIRL: f32 = 0.42;
const SWEEP: (f32, f32, f32, f32) = (0.9, 2.4, 52.0, 20.0);
/// Into the rock: its tell; how fast it goes in there; for so long at least,
/// at most; the rock's tell where it'll come out; out, and its blow.
const DRIVE: f32 = 0.62;
const TRAVEL: f32 = 250.0;
const UNDER: (f32, f32) = (0.75, 2.6);
const CRACK: f32 = 0.46;
const BURST: (f32, f32) = (0.5, 22.0);
/// The hook: its tell; in the air; taut before it goes; how fast it goes;
/// its blow. The roof: pulled at this long; a stone's blow.
const CAST: f32 = 0.62;
const BITE: (f32, f32) = (0.12, 0.46);
const HAUL: (f32, f32) = (480.0, 22.0);
const TUG: f32 = 0.42;
const STONE: f32 = 14.0;
/// Loose: its tell (the first; the next), its going, its speed and blow;
/// how many; spent this long after. What weapons and light do it then.
const CROUCH: (f32, f32) = (0.36, 0.24);
const POUNCE: (f32, f32, f32) = (0.25, 440.0, 16.0);
const POUNCES: u8 = 3;
const PANT: f32 = 1.5;
const LOOSE: f32 = 1.8;
/// A chain parting; hurt out of what it was at; open after an attack.
const SNAP: f32 = 0.62;
const HURT: f32 = 0.65;
const REST: f32 = 0.7;
/// What a parry takes off a chain.
const PARRIED: f32 = 30.0;
/// A blow holds up what it's winding up to so long (s); all of them, so
/// long at most. And a chain pulled taut parts this much easier.
const HITCH: (f32, f32) = (0.08, 0.24);
const TAUT: f32 = 1.8;
/// Fading at dawn this long (s); deeper than this (cells under the
/// surface) it's in the deep dark and doesn't.
const FADE: f32 = 2.0;
const DEEP: i32 = 200;
/// Its cold (`aura`), every so often (s); how hard, how long.
const AURA_EVERY: f32 = 0.25;
const AURA_CHILL: (f32, f32) = (0.35, 0.6);

/// Dust shaken out of the rock it's going through; what flies where it
/// comes out; sparks off iron.
static DUST: LazyLock<Emitter> = LazyLock::new(|| Emitter { count: 1.0, life: (0.3, 0.9), colors: vec![(176, 168, 156), (140, 131, 122), (98, 90, 86)], speed: 40.0, spread: 1.0, gravity: 95.0, drag: 1.8, size: 2.2, jitter: 5.0, glow: false });
static RUBBLE: LazyLock<Emitter> = LazyLock::new(|| Emitter { count: 1.0, life: (0.4, 0.9), colors: vec![(132, 126, 122), (92, 86, 86), (56, 52, 56)], speed: 150.0, spread: 1.0, gravity: 420.0, drag: 0.6, size: 2.2, jitter: 6.0, glow: false });
static GLINT: LazyLock<Emitter> = LazyLock::new(|| Emitter { count: 1.0, life: (0.12, 0.35), colors: vec![(255, 244, 210), (255, 196, 110), (214, 120, 50)], speed: 130.0, spread: 1.6, gravity: 260.0, drag: 1.4, size: 1.2, jitter: 1.0, glow: true });

impl Act {
    /// An attack's name, as `drill` asks for it.
    fn word(self) -> &'static str {
        match self {
            Act::Raise => "raise",
            Act::Whirl => "whirl",
            Act::Reach => "reach",
            Act::Drive => "drive",
            Act::Cast(false) => "haul",
            Act::Cast(true) => "tug",
            Act::Inhale(_) => "inhale",
            Act::Aim => "aim",
            _ => "",
        }
    }
}

impl Wraith {
    /// What it's doing, in a word (for a scenario's log).
    pub fn doing(&self) -> &'static str {
        match self.act {
            Act::Sleep => "sleep",
            Act::Wake => "wake",
            Act::Rise(_) => "rise",
            Act::Stalk => "stalk",
            Act::Raise => "raise",
            Act::Lash => "lash",
            Act::Drag => "drag",
            Act::Rake => "rake",
            Act::Reach => "reach",
            Act::Hold => "hold",
            Act::Whirl => "whirl",
            Act::Sweep => "sweep",
            Act::Drive => "drive",
            Act::Under => "under",
            Act::Crack => "crack",
            Act::Burst => "burst",
            Act::Cast(_) => "cast",
            Act::Bite(_) => "bite",
            Act::Haul => "haul",
            Act::Tug => "tug",
            Act::Snap => "snap",
            Act::Hurt => "hurt",
            Act::Crouch => "crouch",
            Act::Pounce => "pounce",
            Act::Pant => "pant",
            Act::Inhale(_) => "inhale",
            Act::Breathe(_) => "breathe",
            Act::Aim => "aim",
            Act::Thrust => "thrust",
            Act::Rest => "rest",
            Act::Fade => "fade",
        }
    }

    /// Only this of its attacks (a scenario's; empty: any), its chains gone
    /// or not.
    pub fn drill(&mut self, only: &str, unchained: bool) {
        self.only = only.into();
        if unchained {
            self.chains.iter_mut().for_each(|c| c.iron = 0.0);
        }
    }

    /// How whole its chains are (0..1).
    pub fn irons_left(&self) -> [f32; 2] {
        [0, 1].map(|i| self.chains[i].iron.max(0.0).min(self.chains[i].grown))
    }

    /// Whom it's after.
    pub fn victim(&self) -> Option<Entity> {
        self.victim
    }

    /// How far on it is with what it's winding up to (0..1); nothing, if
    /// it's winding up to nothing.
    fn winding(&self) -> Option<f32> {
        let secs = match self.act {
            Act::Raise => RAISE,
            Act::Whirl => WHIRL,
            Act::Drive => DRIVE,
            Act::Cast(_) => CAST,
            Act::Crouch => CROUCH.0,
            Act::Reach => REACH,
            Act::Inhale(_) => frost::INHALE,
            Act::Aim => frost::AIM,
            _ => return None,
        };
        Some((self.time / secs).min(1.0))
    }

    /// In the middle of striking.
    fn striking(&self) -> bool {
        self.body_blow() || matches!(self.act, Act::Lash | Act::Sweep | Act::Bite(_) | Act::Tug | Act::Breathe(_) | Act::Thrust)
    }

    /// Striking with itself, or with its hands on them.
    fn body_blow(&self) -> bool {
        matches!(self.act, Act::Drag | Act::Rake | Act::Reach | Act::Hold | Act::Burst | Act::Haul | Act::Pounce)
    }

    /// Its light: a cold glow off it, unsteady; more as it winds up, and
    /// most as it strikes.
    fn glow(&self) -> [f32; 3] {
        let of = if self.death == Death::Drowned { [0.10, 0.34, 0.62] } else { [0.22, 0.31, 0.46] };
        // (A slow swell, and quick failings.)
        let t = self.clock;
        let sway = 0.82 + 0.18 * (t * 2.3).sin() * (t * 0.9 + 1.0).sin();
        let fails = (0.5 + 0.5 * (t * 9.1).sin() + 0.4 * (t * 21.0).sin()).clamp(0.0, 1.0).powi(4);
        of.map(|c| c * self.alpha * (sway - 0.35 * fails * (1.0 - self.lit)) * (1.0 + 2.6 * self.lit))
    }

    fn enter(&mut self, act: Act) {
        self.act = act;
        self.time = 0.0;
        (self.hitch, self.hitched) = (0.0, 0.0);
        self.struck = false;
    }

    /// They're frozen with fright: it looms over them, and lets go of what
    /// it was winding up to; what's coming up through the rock waits.
    fn spare(&mut self) {
        self.wait = self.wait.max(0.4);
        match self.act {
            Act::Crack | Act::Under => self.time = self.time.min(0.21),
            Act::Drive => {}
            Act::Reach if self.time >= REACH * 0.78 => {}
            _ if self.winding().is_some() => self.enter(Act::Stalk),
            _ => {}
        }
    }

    /// Struck, or burning: whatever it's winding up to waits a moment, so
    /// long in all (nothing stops it).
    fn hitch(&mut self) {
        if self.winding().is_some() && self.hitch <= 0.0 {
            let by = HITCH.0.min(HITCH.1 - self.hitched);
            self.hitch = by;
            self.hitched += by;
        }
    }

    /// Open, a while.
    fn rest(&mut self, secs: f32) {
        self.rest = secs;
        self.enter(Act::Rest);
    }

    /// Neither chain left on it (the drowned one's grow back).
    fn loose(&self) -> bool {
        self.death == Death::Chained && self.chains.iter().all(|c| !c.whole())
    }

    /// It's in the rock, or under the ice: not to be seen.
    fn hidden(&self) -> bool {
        match self.act {
            Act::Under => self.time > 0.2,
            Act::Crack => true,
            Act::Sleep => self.ice.lair.is_some() || self.ice.shelf.is_some(),
            Act::Rise(_) => self.time < 0.42,
            _ => false,
        }
    }

    /// Whether its front chain's ice, this far along (0..1).
    fn rimed(&self, u: f32) -> bool {
        match self.act {
            Act::Aim => self.time / frost::AIM * 1.2 >= u,
            Act::Thrust => true,
            _ => false,
        }
    }

    fn clip(&self) -> &'static str {
        match self.act {
            Act::Sleep => "idle",
            Act::Rise(_) if self.time < 0.8 => "idle",
            Act::Wake | Act::Rise(_) => "wake",
            Act::Raise => "raise",
            Act::Lash => "lash",
            Act::Drag | Act::Tug => "haul",
            Act::Rake => "rake",
            Act::Reach => "reach",
            Act::Hold => "hold",
            Act::Whirl | Act::Sweep => "whirl",
            Act::Drive => "drive",
            Act::Burst => "burst",
            Act::Cast(_) | Act::Bite(_) => "cast",
            Act::Haul | Act::Pounce => "flung",
            Act::Snap => "snap",
            Act::Hurt => "hurt",
            Act::Crouch => "crouch",
            Act::Pant => "pant",
            Act::Inhale(up) => if up { "inhale_up" } else { "inhale_down" },
            Act::Breathe(up) => if up { "breathe_up" } else { "breathe_down" },
            Act::Aim => "aim",
            Act::Thrust => "thrust",
            _ if self.loose() => "loose",
            _ => "watch",
        }
    }

    /// Some number of its own, `salt` by `salt` (0..1).
    fn roll(&self, e: Entity, salt: u64) -> f32 {
        (platypus_sim::rng::hash(&[e.to_bits(), self.made, salt]) % 1000) as f32 / 1000.0
    }

    /// Its next attack, of those it could make now (each so likely): not
    /// the last again, if there's another.
    fn choose(&mut self, e: Entity, could: &[(Act, f32)]) -> Option<Act> {
        self.made += 1;
        let could: Vec<_> = could.iter().filter(|(a, _)| self.only.is_empty() || a.word() == self.only).copied().collect();
        let same = |a: &Act| std::mem::discriminant(a) == std::mem::discriminant(&self.last) && !matches!(a, Act::Cast(up) if self.last != Act::Cast(*up));
        let other = could.iter().any(|(a, _)| !same(a));
        let of: Vec<_> = could.iter().filter(|(a, _)| !other || !same(a)).collect();
        let mut left = self.roll(e, 1) * of.iter().map(|(_, k)| k).sum::<f32>();
        let picked = of.iter().find(|(_, k)| {
            left -= k;
            left <= 0.0
        });
        let act = picked.or(of.last()).map(|(a, _)| *a)?;
        self.last = act;
        Some(act)
    }

    /// Struck on this chain, or it's been parried: what it does. Whether
    /// that parted it.
    fn struck_on(&mut self, hand: usize, by: f32, lying: &mut Lying) -> bool {
        let c = &mut self.chains[hand];
        // (`iron` is the share of it left.)
        c.iron -= by / self.irons;
        if c.iron > 0.0 {
            return false;
        }
        let mut off = c.part();
        if self.death == Death::Drowned {
            off.ice = true;
            self.chains[hand].iron = 1.0;
            self.chains[hand].grown = 0.0;
        }
        lying.0.push(off);
        true
    }
}

/// Spawned: it phases, its rags hang on it.
fn on_spawn(add: On<Add, Wraith>, mut commands: Commands, wraiths: Query<&Wraith>) {
    let Ok(w) = wraiths.get(add.entity) else { return };
    commands.entity(add.entity).insert((Phasing, Shade::default(), Haze(0.3), Haunting::default(), rags(w.death, add.entity.to_bits())));
}

/// Rags off its waist, trailing behind it; the drowned one's hair.
fn rags(death: Death, seed: u64) -> Drapes {
    type Rag = (f32, usize, (u8, u8, u8), (u8, u8, u8), f32, &'static str, f32);
    let all: &[Rag] = match death {
        Death::Chained => &[(-6.0, 13, (62, 54, 58), (34, 29, 35), 95.0, "mantle", 0.3), (-3.0, 15, (46, 40, 46), (24, 21, 27), 40.0, "mantle", 0.3)],
        Death::Drowned => &[(-6.0, 15, (54, 86, 112), (22, 40, 62), 112.0, "mantle", 0.5), (-3.0, 13, (36, 62, 88), (13, 24, 42), 47.0, "mantle", 0.5), (-2.0, 9, (24, 42, 62), (9, 16, 30), 60.0, "crown", 0.95)],
    };
    let mut d = Drapes::default();
    for (i, &(x, rows, color, lining, behind, anchor, lift)) in all.iter().enumerate() {
        d.own(Arc::new(ClothDef { color, lining, cols: 3, rows, gap: 2.15, pin: (x, x + 4.0, 0.0), torn: 0.45, weight: 0.48, behind, ..default() }), seed.wrapping_add(i as u64));
        let rag = d.0.last_mut().unwrap();
        rag.anchor = Some(anchor);
        rag.lift = lift;
        rag.alpha = 0.0;
    }
    d
}

/// Where its wrists are (front, back), as its picture has them.
fn hands_at(anim: &Animator, k: &Kinematics) -> [Vec2; 2] {
    let at = |name| frame_anchor(anim, k, name, "").unwrap_or(k.body.pos);
    [at("wrist_f"), at("wrist_b")]
}

fn solid_at(sim: &SimWorld, p: Vec2) -> bool {
    sim.world.get(CellPos::from_world(p.x, p.y)).is_some_and(|c| !c.is_air() && matches!(sim.world.materials().phys(c.material).kind, Kind::Static | Kind::Powder))
}

/// Water in the box round `pos`, or under it (the first thing below that
/// isn't air): a wraith can't go there.
fn watery(sim: &SimWorld, pos: Vec2, half: Vec2) -> bool {
    let Some(water) = sim.world.materials().id("water") else { return false };
    let wet = |p: Vec2| sim.world.get(CellPos::from_world(p.x, p.y)).is_some_and(|c| c.material == water);
    let (lo, hi) = (pos - half, pos + half);
    let mut y = lo.y;
    while y <= hi.y {
        let mut x = lo.x;
        while x <= hi.x {
            if wet(Vec2::new(x, y)) {
                return true;
            }
            x += 3.0;
        }
        y += 3.0;
    }
    // (Over it: what's under its middle and edges.)
    [lo.x, pos.x, hi.x].into_iter().any(|x| {
        (0..150).map(|d| Vec2::new(x, lo.y - d as f32)).find(|&p| sim.world.get(CellPos::from_world(p.x, p.y)).is_some_and(|c| !c.is_air())).is_some_and(wet)
    })
}

/// Whether any link segment in `pts` intersects the box round `pos` (expanded
/// slightly by 2 cells so fast-extending chains never skip over a target
/// between discrete link samples).
fn touches(pts: &[Vec2], pos: Vec2, half: Vec2) -> bool {
    let ext = half + Vec2::splat(2.0);
    let in_box = |p: Vec2| ((p - pos).abs() - ext).max_element() <= 0.0;
    if pts.iter().any(|&p| in_box(p)) {
        return true;
    }
    pts.windows(2).any(|seg| {
        let (a, b) = (seg[0], seg[1]);
        // Slab intersection of segment a..b against AABB [pos - ext, pos + ext].
        let d = b - a;
        let (mut tmin, mut tmax) = (0.0f32, 1.0f32);
        for axis in 0..2 {
            let (orig, dir, lo, hi) = (a[axis], d[axis], pos[axis] - ext[axis], pos[axis] + ext[axis]);
            if dir.abs() < 1e-6 {
                if orig < lo || orig > hi {
                    return false;
                }
            } else {
                let mut t1 = (lo - orig) / dir;
                let mut t2 = (hi - orig) / dir;
                if t1 > t2 {
                    std::mem::swap(&mut t1, &mut t2);
                }
                tmin = tmin.max(t1);
                tmax = tmax.min(t2);
                if tmin > tmax {
                    return false;
                }
            }
        }
        true
    })
}

/// Nothing solid between.
fn clear(sim: &SimWorld, a: Vec2, b: Vec2) -> bool {
    let n = a.distance(b).ceil() as usize;
    (1..n).all(|i| !solid_at(sim, a.lerp(b, i as f32 / n as f32)))
}

/// The first solid thing that way, within `most` (cells): the last open
/// point before it.
fn ray(sim: &SimWorld, from: Vec2, dir: Vec2, most: f32) -> Option<Vec2> {
    if solid_at(sim, from) {
        return None;
    }
    let n = most as usize;
    (1..=n).find(|&i| solid_at(sim, from + dir * i as f32)).map(|i| from + dir * (i - 1) as f32)
}

/// Rock's face over (`above`) or under a point, whether that's in it or out.
fn skin(sim: &SimWorld, p: Vec2, above: bool) -> Option<f32> {
    let up = if above { -1.0 } else { 1.0 };
    if solid_at(sim, p) {
        (1..60).map(|i| p.y + up * i as f32).find(|&y| !solid_at(sim, Vec2::new(p.x, y)))
    } else {
        ray(sim, p, Vec2::NEG_Y * up, 150.0).map(|q| q.y)
    }
}

/// The nearest rock to go into (within `most`), and which way it faces.
fn way_in(sim: &SimWorld, p: Vec2, most: f32) -> Option<(Vec2, Vec2)> {
    [Vec2::NEG_Y, Vec2::Y, Vec2::X, Vec2::NEG_X]
        .into_iter()
        .filter_map(|d| ray(sim, p, d, most).map(|at| (at, -d)))
        .min_by(|a, b| a.0.distance(p).total_cmp(&b.0.distance(p)))
}

/// Where to come out at them: behind them (`side` of them), out of a wall,
/// or the floor or (`above`) the roof it's going along.
fn way_out(sim: &SimWorld, tp: Vec2, side: f32, above: bool, roll: f32) -> Option<(Vec2, Vec2)> {
    let wall = || ray(sim, tp + Vec2::Y * 4.0, Vec2::X * side, 104.0).filter(|at| at.distance(tp) >= 22.0).map(|at| (at, Vec2::X * -side));
    let flat = || {
        let (way, off): (Vec2, &[f32]) = if above { (Vec2::Y, &[14.0, 30.0, 0.0]) } else { (Vec2::NEG_Y, &[48.0, 36.0, 60.0, 26.0]) };
        off.iter().map(|d| tp + Vec2::new(side * d, 6.0)).filter(|&p| clear(sim, tp, p)).find_map(|p| ray(sim, p, way, if above { 130.0 } else { 70.0 }).map(|at| (at, -way)))
    };
    if roll < 0.5 { wall().or_else(flat) } else { flat().or_else(wall) }
}

/// Rock past them that a hook would bite in, on a line that takes it through
/// them (`half` its own size: what it can't be hauled over water with).
fn hold_past(sim: &SimWorld, p: Vec2, tp: Vec2, half: Option<Vec2>) -> Option<Vec2> {
    let d = tp - p;
    let range = d.length();
    [0.0f32, 0.12, -0.1, 0.24, 0.36].into_iter().filter(|a| range * a.abs() <= 24.0).find_map(|a| {
        // (Up, whichever way it's going.)
        let dir = d.normalize_or(Vec2::X).rotate(Vec2::from_angle(a * d.x.signum()));
        let at = ray(sim, p, dir, 270.0)?;
        let wet = half.is_some_and(|h| (1..=4).any(|i| watery(sim, p.lerp(at, i as f32 / 4.5), h)));
        (at.distance(p) > range + 34.0 && !wet).then_some(at)
    })
}

fn ease(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// How a blow meets them.
#[derive(Clone, Copy, PartialEq)]
enum Met {
    Dodged,
    Parried,
    Guarded,
    Open,
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn tick(
    mut commands: Commands,
    mut sim: ResMut<SimWorld>,
    day: Res<crate::light::Daylight>,
    mut ghosts: Query<(Entity, &mut Wraith, &mut Animator, &mut Kinematics, &mut Health, &mut Drapes, &mut Haunting, Has<Disguised>, &mut Shade, Option<&mut LightSource>)>,
    mut prey: Query<(Entity, &mut Kinematics, &Team, &Health, Option<&Controls>, Option<&Chilled>, Option<&Invulnerable>, Option<&mut Guard>, Option<&mut Stamina>, Option<&Terrified>), (Without<Wraith>, Without<Hiding>)>,
    blades: Res<LiveBlades>,
    spells: Res<Spellbook>,
    (mut lying, mut ridges, mut trauma): (ResMut<Lying>, ResMut<frost::Ridges>, ResMut<Trauma>),
    mut casts: MessageWriter<CastRequest>,
    mut hits: MessageWriter<Hit>,
    mut took: MessageReader<Took>,
    mut sounds: MessageWriter<PlaySound>,
    mut sparks: ResMut<Sparks>,
    mut flares: MessageWriter<Flare>,
) {
    // Hurt, whatever by: it's held up a moment in what it's begun, and goes on.
    for hit in took.read().filter(|t| t.dealt > 0.0) {
        let Ok((_, mut w, ..)) = ghosts.get_mut(hit.target) else { continue };
        w.hitch();
        if w.death == Death::Drowned && hit.harm == Harm::Fire {
            w.ice.melt = 1.25;
        }
    }
    let night = !(0.22..0.8).contains(&day.time);
    for (e, mut w, mut anim, mut k, mut h, mut cloth, mut haunt, waiting, mut shade, light) in &mut ghosts {
        if h.hp <= 0.0 {
            continue;
        }
        let w = &mut *w;
        let p = k.body.pos;
        let first = w.deep.is_none();
        let deep = *w.deep.get_or_insert_with(|| sim.generator.surface_hint(p.x as i32).is_some_and(|s| s - p.y as i32 > DEEP));
        let drowned = w.death == Death::Drowned;
        if w.hitch > 0.0 {
            w.hitch -= DT;
        } else {
            w.time += DT;
        }
        w.nicked -= DT;
        w.clock += DT;
        w.wait -= DT;
        w.ice.melt -= DT;
        w.ice.aura -= DT;
        if first {
            w.enter(if drowned || waiting { Act::Sleep } else { Act::Stalk });
        }
        if drowned && w.act == Act::Sleep && w.ice.look <= 0.0 {
            // (Where it'll come from: up through ice, or out of the rock.)
            w.ice.look = 1.0;
            w.ice.shelf = frost::shelf(&sim, p);
            w.ice.lair = way_in(&sim, p, 110.0);
        }
        w.ice.look -= DT;
        let t = w.time;
        let rock = solid_at(&sim, p);
        let facing = if k.loco.facing < 0.0 { -1.0 } else { 1.0 };
        let hands = hands_at(&anim, &k);
        let mouth = frame_anchor(&anim, &k, "mouth", "").unwrap_or(p + Vec2::Y * 14.0);
        let loose = w.loose();
        let mut vel = Vec2::ZERO;
        let mut follow = 8.0;
        // (Which chains its attack lays out: the rest hang.)
        let mut held = [false; 2];
        if !deep && !night && !waiting && w.act != Act::Fade {
            w.enter(Act::Fade);
        }
        if matches!(w.act, Act::Sleep | Act::Stalk | Act::Rest) {
            // (You, while you're anywhere near, whoever else is nearer.)
            w.victim = prey
                .iter()
                .filter(|(_, tk, team, th, ..)| team.hunted() && th.hp > 0.0 && p.distance(tk.body.pos) < AGGRO)
                .min_by(|a, b| (*a.2 != Team::Player).cmp(&(*b.2 != Team::Player)).then(p.distance_squared(a.1.body.pos).total_cmp(&p.distance_squared(b.1.body.pos))))
                .map(|q| q.0);
        }
        // Its chains: struck by a blade while it's using them, they give.
        let using: &[usize] = match w.act {
            Act::Raise | Act::Lash | Act::Drag | Act::Aim | Act::Thrust => &[0],
            Act::Bite(_) | Act::Haul | Act::Tug => &[1],
            Act::Whirl | Act::Sweep => &[0, 1],
            _ => &[],
        };
        let taut = if matches!(w.act, Act::Drag | Act::Haul | Act::Tug) { TAUT } else { 1.0 };
        let met = using.iter().filter(|_| w.nicked <= 0.0).find_map(|&hand| cut(&blades, &w.chains[hand].pts, e).map(|(b, at)| (hand, b.damage.clamp(12.0, 45.0) * taut, at)));
        let target = w.victim.and_then(|who| prey.get_mut(who).ok()).filter(|(_, tk, _, th, ..)| th.hp > 0.0 && p.distance(tk.body.pos) < AGGRO + 60.0);
        // What stops it, on its way: a chain cut or parried (`struck`: which,
        // how hard, where).
        let mut struck: Option<(usize, f32, Vec2)> = met;
        if let Some((hand, by, at)) = met {
            // (A cut that doesn't part it stops nothing.)
            w.nicked = 0.3;
            if w.chains[hand].iron > by / w.irons {
                w.chains[hand].iron -= by / w.irons;
                w.hitch();
                sounds.write(PlaySound::at("clang", at));
                sparks.emit(if drowned { &frost::SHARDS } else { &GLINT }, 10, at, Vec2::Y, Vec2::ZERO);
                struck = None;
            }
        }

        if waiting {
            if w.act != Act::Sleep {
                w.enter(Act::Sleep);
            }
            follow = 60.0;
        } else if w.act == Act::Fade {
            if t >= FADE {
                commands.entity(e).despawn();
                continue;
            }
            vel = Vec2::Y * 12.0;
        } else if let Act::Rise(y) = w.act {
            // Up out of the ice: a knock under it, another; and out.
            if t <= DT * 1.5 || (t >= 0.42 && t - DT < 0.42) {
                sounds.write(PlaySound::at("hollow_knock", p).pitch(if t < 0.3 { 0.54 } else { 0.72 }));
                sparks.emit(&frost::RIME, 6, Vec2::new(p.x, y), Vec2::Y, Vec2::ZERO);
            }
            let u = ((t - 0.55) / 1.3).clamp(0.0, 1.0);
            let dest = y - 27.0 + 58.0 * u * u * (3.0 - 2.0 * u);
            vel.y = (dest - p.y) / DT;
            follow = 1.0 / DT;
            if t >= 1.85 {
                w.enter(Act::Stalk);
            }
        } else if let Some((who, mut tk, _, th, controls, cold, inv, mut guard, mut stam, terror)) = target {
            if terror.is_some_and(|t| t.held()) {
                w.spare();
            }
            let (tp, half) = (tk.body.pos, tk.body.half);
            let delta = tp - p;
            let range = delta.length();
            let dir = delta.normalize_or(Vec2::X * facing);
            w.stood = if tk.body.vel.length() < 24.0 { w.stood + DT } else { 0.0 };
            let dodges = tk.loco.is_dashing() || controls.is_some_and(|c| c.0.dash) || inv.is_some_and(|i| i.dodge && i.left > 0.0);
            let meets = |guard: &Option<Mut<Guard>>, tk: &Kinematics| {
                let up = guard.as_ref().filter(|g| g.raised && g.broken <= 0.0 && tk.loco.facing * delta.x <= 0.0);
                match up {
                    _ if dodges => Met::Dodged,
                    Some(g) if g.parry > 0.0 => Met::Parried,
                    Some(_) => Met::Guarded,
                    None => Met::Open,
                }
            };
            let near = |reach: Vec2| (delta.abs() - half - reach).max_element() <= 0.0;
            let blow = |damage: f32, harm: Harm, knock: Vec2, weight: f32| Hit { by: Some(e), target: who, damage, harm, knock, stun: 0.2, at: tp, dir, weight, crit: false };
            // A parry: the way back at it's open.
            let turned = |guard: &mut Option<Mut<Guard>>, stam: &mut Option<Mut<Stamina>>| {
                if let Some(g) = guard {
                    g.riposte = RIPOSTE_WINDOW;
                    g.parry = 0.0;
                }
                if let Some(s) = stam {
                    s.cur = (s.cur + 12.0).min(s.max);
                }
            };
            if matches!(w.act, Act::Sleep | Act::Wake | Act::Stalk | Act::Rest | Act::Reach) && delta.x.abs() > 5.0 {
                k.loco.facing = delta.x.signum();
            }
            let facing = if k.loco.facing < 0.0 { -1.0 } else { 1.0 };
            match w.act {
                Act::Sleep => {
                    // (Found, it doesn't wait; else till you're in the room.)
                    if !first && (range < 210.0 || t < DT * 2.5 && !drowned) {
                        w.wait = 0.5;
                        if let Some(y) = w.ice.shelf.take() {
                            w.ice.lair = None;
                            let dp = Vec2::Y * (y - 27.0 - p.y);
                            k.body.pos += dp;
                            k.prev_pos += dp;
                            cloth.shift(dp);
                            w.chains.iter_mut().for_each(|c| c.pts.clear());
                            w.enter(Act::Rise(y));
                        } else if let Some(out) = w.ice.lair.take() {
                            // Frost over the stone; and it, through it.
                            w.out = out;
                            w.ice.entering = true;
                            let dp = out.0 - out.1 * 16.0 - p;
                            k.body.pos += dp;
                            k.prev_pos += dp;
                            cloth.shift(dp);
                            w.enter(Act::Crack);
                        } else {
                            w.enter(Act::Wake);
                        }
                    }
                }
                Act::Wake => {
                    if (t - 0.4).abs() < DT * 0.5 {
                        sounds.write(PlaySound::at("wraith_wail", p).pitch(0.86));
                    }
                    if t >= 1.0 {
                        w.enter(Act::Stalk);
                    }
                }
                Act::Stalk => {
                    // On its side of them, a chain's length off, over them;
                    // going by lurches: a drag at its chains, and still.
                    let keep = if loose { 62.0 } else { w.keep };
                    let high = if loose { 2.0 } else { HOVER };
                    let at = |side: f32| tp + Vec2::new(side * keep, high + (w.clock * 2.4).sin() * 5.0);
                    let side = if delta.x == 0.0 { -facing } else { -delta.x.signum() };
                    // (No room that side of them: round to the other.)
                    let dest = if solid_at(&sim, at(side)) && !solid_at(&sim, at(-side)) { at(-side) } else { at(side) };
                    let off = if rock || solid_at(&sim, dest) || !clear(&sim, p, tp) { delta } else { dest - p };
                    let beat = (w.clock * 0.62).fract();
                    let frozen = terror.is_some_and(|t| t.held());
                    // (Off them, a little way, to look at what it's done.)
                    let lurch = if rock || frozen { 1.0 } else if beat < 0.42 { 1.5 * (beat / 0.42 * std::f32::consts::PI).sin() + 0.12 } else { 0.12 };
                    let pace = if rock { PACE.1 } else if loose { PACE.2 } else { PACE.0 };
                    vel = (off * 3.2).clamp_length_max(pace) * lurch;
                    if !rock && beat < DT * 0.62 * 1.01 && vel.length() + off.length() > 20.0 {
                        sounds.write(PlaySound::at("chain_clink", p).pitch(0.62).volume(0.7));
                    }
                    if rock || t < 0.3 || w.wait > 0.0 {
                    } else if let Some(act) = {
                        let open = clear(&sim, p, tp);
                        let mut could: Vec<(Act, f32)> = Vec::new();
                        if loose {
                            if open && range < 170.0 {
                                could.push((Act::Crouch, 1.0));
                            }
                        } else if drowned {
                            if open && range < 104.0 && clear(&sim, mouth, tp) {
                                // (Over them, from the floor up; else either.)
                                let up = w.roll(e, 7) < 0.5;
                                could.push((Act::Inhale(up), 4.0));
                            }
                            if open && w.chains[0].whole() && range < frost::SPEAR - 14.0 {
                                could.push((Act::Aim, 3.5));
                            }
                            if open && range < 44.0 && w.stood > 0.7 {
                                could.push((Act::Reach, 3.0));
                            }
                        } else {
                            let [front, back] = [w.chains[0].whole(), w.chains[1].whole()];
                            if open && range < 40.0 {
                                could.push((Act::Reach, if front { 0.8 } else { 3.0 }));
                            }
                            if open && range < 50.0 && front && back {
                                could.push((Act::Whirl, 3.0));
                            }
                            if open && front && range < w.reach - 6.0 {
                                could.push((Act::Raise, 3.0));
                            }
                            if back {
                                if open && range > 30.0 && hold_past(&sim, p, tp, Some(k.body.half)).is_some() {
                                    could.push((Act::Cast(false), 2.5));
                                }
                                if open && range < 150.0 && frost::roof(&sim, tp).is_some_and(|r| clear(&sim, p, r)) {
                                    could.push((Act::Cast(true), 1.8));
                                }
                            }
                        }
                        // Any of them, through the rock and out behind you
                        // (the hanged one hauls itself in: a chain it needs).
                        if (drowned || w.chains[1].whole())
                            && let Some(set) = way_in(&sim, p, 84.0)
                        {
                            let above = set.1.y < -0.5;
                            if way_out(&sim, tp, delta.x.signum(), above, 0.0).is_some() && (drowned || !watery(&sim, tp, half)) {
                                (w.set, w.above) = (set.0, above);
                                w.out.1 = set.1;
                                could.push((Act::Drive, if open && range < 200.0 { 2.2 } else { 6.0 }));
                            }
                        }
                        w.choose(e, &could)
                    } {
                        w.aim = tp;
                        w.enter(act);
                        w.more = POUNCES - 1;
                        match act {
                            Act::Raise | Act::Whirl => sounds.write(PlaySound::at("clank", p).pitch(0.55)),
                            Act::Inhale(_) => sounds.write(PlaySound::at("cast_frost", mouth).pitch(0.5)),
                            Act::Drive => sounds.write(PlaySound::at("wraith_wail", p).pitch(0.72)),
                            Act::Crouch => sounds.write(PlaySound::at("wraith_wail", p).pitch(1.3)),
                            Act::Reach => sounds.write(PlaySound::at("groan", p).pitch(0.8)),
                            _ => sounds.write(PlaySound::at("chain_clink", p).pitch(0.6)),
                        };
                    }
                }
                Act::Raise => {
                    // Round and round over its head, faster, longer.
                    vel = -dir * 14.0;
                    if t < RAISE - 0.14 {
                        w.aim = tp;
                    }
                    let u = t / RAISE;
                    let a = t * (6.0 + 13.0 * u) * facing;
                    let (c, s) = (a.cos(), a.sin());
                    let long = 5 + (u * 6.0) as usize;
                    w.chains[0].lay(long, |d| hands[0] + Vec2::new(c, s * 0.34) * d + Vec2::Y * (d * 0.12));
                    held[0] = true;
                    if (t / (0.16 - 0.08 * u)).fract() < DT / (0.16 - 0.08 * u) {
                        sounds.write(PlaySound::at("chain_clink", hands[0]).pitch(0.7 + 0.5 * u).volume(0.9));
                    }
                    if t >= RAISE {
                        sounds.write(PlaySound::at("swing_heavy", hands[0]).pitch(0.8));
                        w.enter(Act::Lash);
                    }
                }
                Act::Lash => {
                    let u = (t / LASH).min(1.0);
                    let way = (w.aim - hands[0]).normalize_or(dir);
                    let end = hands[0] + way * w.reach * u * (2.0 - u);
                    w.chains[0].stretch(hands[0], end, |v| (v * 9.0 - t * 40.0).sin() * 3.0 * (1.0 - u) * v);
                    held[0] = true;
                    if struck.is_none() && touches(&w.chains[0].pts, tp, half) && clear(&sim, hands[0], tp) {
                        match meets(&guard, &tk) {
                            Met::Dodged => {}
                            Met::Parried => {
                                turned(&mut guard, &mut stam);
                                struck = Some((0, PARRIED, tp));
                            }
                            Met::Guarded => {
                                hits.write(blow(12.0, Harm::Blunt, dir * 100.0, 1.0));
                                w.rest(REST);
                            }
                            Met::Open => {
                                sounds.write(PlaySound::at("clank", tp).pitch(0.54));
                                sparks.emit(&GLINT, 6, tp, -dir, Vec2::ZERO);
                                w.enter(Act::Drag);
                            }
                        }
                    } else if t >= LASH + 0.05 {
                        w.rest(REST + 0.15);
                    }
                }
                Act::Drag => {
                    w.chains[0].stretch(hands[0], tp, |v| (t * 60.0 + v * 7.0).sin() * 1.2 * (1.0 - t).max(0.0));
                    held[0] = true;
                    if dodges || !clear(&sim, p, tp) || t > DRAG.0 || range > w.reach + 30.0 {
                        if dodges {
                            sounds.write(PlaySound::at("clang", tp).pitch(0.8));
                        }
                        w.rest(REST);
                    } else if range < 34.0 {
                        let toward = tk.body.vel.dot(dir).min(0.0);
                        tk.body.vel -= dir * toward;
                        w.enter(Act::Rake);
                    } else {
                        // (Caught on something: it hauls itself in, to them.)
                        if t > 0.15 && tk.body.vel.length() < 40.0 {
                            vel = dir * 170.0;
                        }
                        // A pull isn't a stun: they can still swing, or dash.
                        tk.body.vel = -dir * ((range - 22.0) * 6.0).clamp(80.0, DRAG.1);
                        if (t / 0.13).fract() < DT / 0.13 {
                            sounds.write(PlaySound::at("chain_clink", hands[0]).pitch(0.85));
                        }
                    }
                }
                Act::Reach => {
                    if t >= REACH * 0.78 {
                        vel = dir * 70.0;
                        if range < 42.0 && delta.x * facing >= -3.0 {
                            match meets(&guard, &tk) {
                                Met::Dodged => w.rest(REST + 0.2),
                                Met::Parried => {
                                    turned(&mut guard, &mut stam);
                                    sounds.write(PlaySound::at("parry", tp));
                                    k.body.vel = -dir * 120.0;
                                    w.enter(Act::Hurt);
                                }
                                Met::Guarded => {
                                    hits.write(blow(12.0, Harm::Blunt, dir * 100.0, 1.0));
                                    w.rest(REST);
                                }
                                Met::Open => {
                                    sounds.write(PlaySound::at("clank", tp).pitch(0.54));
                                    w.enter(Act::Hold);
                                }
                            }
                        }
                    } else {
                        vel = (delta - Vec2::X * facing * 26.0) * 1.6;
                    }
                    if w.act == Act::Reach && t >= REACH + 0.08 {
                        w.rest(REST + 0.2);
                    }
                }
                Act::Hold => {
                    vel = (delta - Vec2::X * facing * 21.0) * 4.0;
                    if drowned {
                        chill(&mut commands, who, &th.nature, cold, 0.38 + t * 0.65, 0.4);
                    }
                    if dodges || range > 46.0 {
                        w.rest(REST);
                    } else if blades.across(hands[0], tp, e).is_some() {
                        sounds.write(PlaySound::at("clang", tp));
                        k.body.vel = -dir * 115.0;
                        w.enter(Act::Hurt);
                    } else if t >= HOLD {
                        w.enter(Act::Rake);
                    }
                }
                Act::Rake => {
                    // Held up in its other hand for it, till it lands.
                    if !w.struck && !dodges && range < 60.0 {
                        tk.body.vel = -dir * ((range - 24.0) * 7.0).clamp(0.0, DRAG.1);
                        vel = Vec2::new((delta.x - facing * 22.0) * 4.0, (delta.y - 2.0) * 3.0);
                        if w.chains[0].whole() {
                            w.chains[0].stretch(hands[0], tp, |_| 0.0);
                            held[0] = true;
                        }
                    }
                    if !w.struck && t >= RAKE * 0.4 {
                        w.struck = true;
                        sounds.write(PlaySound::at("swing_heavy", p).pitch(1.1));
                        if !dodges && range < 52.0 {
                            hits.write(blow(w.rake, if drowned { Harm::Frost } else { Harm::Slash }, Vec2::new(delta.x.signum() * 225.0, 90.0), 1.25));
                            if drowned {
                                chill(&mut commands, who, &th.nature, cold, w.cold, w.cold_secs);
                                sparks.emit(&frost::RIME, 12, tp, dir, dir * 42.0);
                            }
                        }
                    }
                    if t >= RAKE {
                        w.rest(REST);
                    }
                }
                Act::Whirl | Act::Sweep => {
                    // Both out; then round it, level, as a flail goes.
                    let sweeping = w.act == Act::Sweep;
                    let out = if sweeping { SWEEP.2 } else { SWEEP.2 * (t / WHIRL).min(1.0) };
                    let a = if sweeping { t / SWEEP.0 * SWEEP.1 * std::f32::consts::TAU } else { -0.9 * (t / WHIRL) };
                    for hand in 0..2 {
                        let a = a * facing + hand as f32 * std::f32::consts::PI + if facing < 0.0 { std::f32::consts::PI } else { 0.0 };
                        let n = ((out / irons::LINK) as usize).max(3);
                        w.chains[hand].lay(n, |d| hands[hand].lerp(p + Vec2::Y * 4.0, (d / 20.0).min(1.0)) + Vec2::from_angle(a - d * 0.012 * facing) * Vec2::new(1.0, 0.5) * d);
                    }
                    held = [true; 2];
                    vel = if sweeping { dir * 46.0 } else { Vec2::ZERO };
                    if sweeping && (t / 0.19).fract() < DT / 0.19 {
                        sounds.write(PlaySound::at("swing_heavy", p).pitch(0.72));
                    }
                    if !sweeping {
                        if t >= WHIRL {
                            w.enter(Act::Sweep);
                        }
                    } else if !w.struck
                        && struck.is_none()
                        && let Some(hand) = (0..2).find(|&i| touches(&w.chains[i].pts, tp, half))
                        && !dodges
                    {
                        w.struck = true;
                        if meets(&guard, &tk) == Met::Parried {
                            turned(&mut guard, &mut stam);
                            struck = Some((hand, PARRIED, tp));
                        } else {
                            hits.write(blow(SWEEP.3, Harm::Blunt, Vec2::new(delta.x.signum() * 250.0, 130.0), 1.1));
                            sounds.write(PlaySound::at("clank", tp).pitch(0.7));
                        }
                    }
                    if w.act == Act::Sweep && t >= SWEEP.0 && sweeping {
                        w.rest(REST + 0.2);
                    }
                }
                Act::Drive => {
                    // Its chains down into the rock; and it, dragged in by them.
                    let stab = DRIVE * 0.76;
                    if t >= stab {
                        let u = ((t - stab) / 0.06).min(1.0);
                        for hand in 0..2 {
                            if w.chains[hand].whole() {
                                let to = w.set + w.out.1.perp() * (hand as f32 * 10.0 - 5.0) - w.out.1 * 3.0;
                                w.chains[hand].stretch(hands[hand], hands[hand].lerp(to, u), |_| 0.0);
                                held[hand] = true;
                            }
                        }
                        if t - DT < stab {
                            sounds.write(PlaySound::at("break", w.set).pitch(0.8));
                            sounds.write(PlaySound::at("chain_snap", w.set).pitch(0.5));
                            sparks.emit(&RUBBLE, 12, w.set, w.out.1, Vec2::ZERO);
                        }
                    }
                    if t >= DRIVE + 0.08 {
                        w.enter(Act::Under);
                    }
                }
                Act::Under => {
                    follow = 1.0 / DT;
                    if t < 0.2 {
                        let into = w.set - w.out.1 * 18.0;
                        vel = (into - p) / (0.2 - t).max(DT);
                    } else {
                        let side = if tk.body.vel.x.abs() > 40.0 { tk.body.vel.x.signum() } else { (tp.x - w.set.x).signum() };
                        let roll = w.roll(e, 3);
                        if let Some(out) = way_out(&sim, tp, side, w.above, roll).or_else(|| way_out(&sim, tp, -side, w.above, roll)) {
                            w.out = out;
                        } else if w.out.0 == Vec2::ZERO || w.out.0.distance(tp) > 160.0 {
                            w.out = (tp - Vec2::X * side * 40.0, Vec2::X * side);
                        }
                        let into = w.out.0 - w.out.1 * 16.0;
                        // Along under the floor (or over the roof) till it's
                        // by where it's going.
                        let at = skin(&sim, p, w.above).map(|y| Vec2::new(p.x, y));
                        let dx = into.x - p.x;
                        vel = if dx.abs() > 14.0 {
                            let y = at.map_or(into.y, |a| a.y + if w.above { 15.0 } else { -15.0 });
                            Vec2::new(dx.signum() * TRAVEL, ((y - p.y) * 10.0).clamp(-420.0, 420.0))
                        } else {
                            ((into - p) * 12.0).clamp_length_max(TRAVEL * 1.4)
                        };
                        if let Some(at) = at.filter(|_| p.distance(into) > 10.0) {
                            let n = (t / DT) as u32;
                            let way = if w.above { Vec2::NEG_Y } else { Vec2::Y };
                            if n.is_multiple_of(2) {
                                sparks.emit(&DUST, 3, at, way, Vec2::ZERO);
                                sparks.emit(&RUBBLE, 1, at, way, Vec2::ZERO);
                            }
                            if drowned {
                                frost::creep(&mut sim, &mut sparks, &mut sounds, (at, way), n);
                            } else if n.is_multiple_of(7) {
                                sounds.write(PlaySound::at("chain_clink", at).pitch(0.55 + 0.1 * (n % 3) as f32));
                            }
                        }
                        if t > UNDER.1 || t > UNDER.0 && p.distance(into) < 10.0 {
                            w.enter(Act::Crack);
                        }
                    }
                }
                Act::Crack => {
                    follow = 1.0 / DT;
                    let long = if w.ice.entering { frost::ENTRY } else { CRACK };
                    let into = w.out.0 - w.out.1 * 16.0;
                    vel = (into - p) * 14.0;
                    let n = (t / DT) as u32;
                    let u = t / long;
                    if n == 1 {
                        sounds.write(PlaySound::at("stone_shift", w.out.0).pitch(1.3).volume(1.2));
                    }
                    if n.is_multiple_of(if u > 0.5 { 5 } else { 8 }) {
                        sounds.write(PlaySound::at("chain_clink", w.out.0).pitch(0.6 + 0.5 * u));
                    }
                    if n.is_multiple_of(2) {
                        let along = w.out.1.perp() * (w.roll(e, n as u64) - 0.5) * 26.0;
                        sparks.emit(&DUST, 1 + (u * 3.0) as usize, w.out.0 + along, w.out.1, w.out.1 * 40.0 * u);
                    }
                    if drowned {
                        frost::spread(&mut sim, &mut sparks, w.out, u, n);
                    }
                    if t >= long {
                        w.chains.iter_mut().for_each(|c| c.pts.clear());
                        w.aim = tp;
                        let to = tp - w.out.0;
                        if to.x.abs() > 2.0 {
                            k.loco.facing = to.x.signum();
                        }
                        sounds.write(PlaySound::at("wraith_wail", w.out.0).pitch(1.1));
                        sounds.write(PlaySound::at("crate_smash", w.out.0).pitch(0.7));
                        sparks.emit(&RUBBLE, 26, w.out.0, w.out.1, Vec2::ZERO);
                        if drowned {
                            sparks.emit(&frost::SHARDS, 24, w.out.0, w.out.1, Vec2::ZERO);
                        }
                        trauma.0 += 0.22;
                        w.enter(Act::Burst);
                    }
                }
                Act::Burst => {
                    follow = 26.0;
                    let away = (w.aim - w.out.0).normalize_or(w.out.1);
                    vel = if t < 0.26 { (w.out.1 * 0.5 + away * 0.8).normalize() * if w.ice.entering { 130.0 } else { 270.0 } } else { Vec2::ZERO };
                    if !w.struck && (0.03..0.36).contains(&t) && near(Vec2::new(17.0, 20.0)) && !dodges {
                        w.struck = true;
                        if meets(&guard, &tk) == Met::Parried {
                            turned(&mut guard, &mut stam);
                            sounds.write(PlaySound::at("parry", tp));
                            k.body.vel = -dir * 140.0;
                            w.enter(Act::Hurt);
                        } else {
                            hits.write(blow(BURST.1, Harm::Slash, Vec2::new(delta.x.signum() * 220.0, 110.0), 1.2));
                        }
                    }
                    if w.act == Act::Burst && t >= BURST.0 {
                        // (Out in the open, and spent.)
                        w.rest(if w.ice.entering { 0.4 } else { 1.0 });
                        w.ice.entering = false;
                    }
                }
                Act::Cast(up) => {
                    vel = -dir * 10.0;
                    if t >= CAST * 0.8 {
                        w.set = if up { frost::roof(&sim, tp) } else { hold_past(&sim, p, tp, Some(k.body.half)) }.unwrap_or(Vec2::ZERO);
                        w.aim = tp;
                        if w.set == Vec2::ZERO {
                            w.rest(0.3);
                        } else {
                            sounds.write(PlaySound::at("hook_throw", p).pitch(0.7));
                            w.enter(Act::Bite(up));
                        }
                    }
                }
                Act::Bite(up) => {
                    let u = (t / BITE.0).min(1.0);
                    let slack = 1.0 - ((t - BITE.0) / 0.12).clamp(0.0, 1.0);
                    let hand = hands[1];
                    w.chains[1].stretch(hand, hand.lerp(w.set, u), |v| if u < 1.0 { (v * 8.0 - t * 50.0).sin() * 4.0 * v } else { (v * std::f32::consts::PI).sin() * -5.0 * slack + (t * 90.0 + v * 9.0).sin() * 0.8 });
                    held[1] = true;
                    if t >= BITE.0 && t - DT < BITE.0 {
                        sounds.write(PlaySound::at("hook_bite", w.set).pitch(0.7));
                        let back = (hand - w.set).normalize_or(Vec2::Y);
                        sparks.emit(&RUBBLE, 6, w.set, back, Vec2::ZERO);
                        sparks.emit(&GLINT, 5, w.set, back, Vec2::ZERO);
                    }
                    if t >= BITE.1 && struck.is_none() {
                        if up {
                            w.enter(Act::Tug);
                        } else {
                            k.loco.facing = if w.set.x < p.x { -1.0 } else { 1.0 };
                            sounds.write(PlaySound::at("wraith_wail", p).pitch(1.2));
                            w.enter(Act::Haul);
                        }
                    }
                }
                Act::Haul => {
                    w.chains[1].stretch(hands[1], w.set, |v| (t * 80.0 + v * 9.0).sin() * 0.8);
                    held[1] = true;
                    let to = w.set - p;
                    follow = 20.0;
                    vel = to.normalize_or(Vec2::X * facing) * HAUL.0;
                    if (t / 0.07).fract() < DT / 0.07 {
                        sounds.write(PlaySound::at("chain_clink", p).pitch(1.2));
                    }
                    if !w.struck && near(Vec2::new(11.0, 15.0)) && !dodges && struck.is_none() {
                        w.struck = true;
                        if meets(&guard, &tk) == Met::Parried {
                            turned(&mut guard, &mut stam);
                            struck = Some((1, PARRIED, tp));
                        } else {
                            hits.write(blow(HAUL.1, Harm::Slash, Vec2::new(k.loco.facing * 260.0, 120.0), 1.2));
                        }
                    }
                    if w.act == Act::Haul && (to.length() < 24.0 || t > 1.1) {
                        sounds.write(PlaySound::at("clank", p).pitch(0.5));
                        sparks.emit(&RUBBLE, 8, w.set, -to.normalize_or(Vec2::X), Vec2::ZERO);
                        k.body.vel *= 0.15;
                        w.rest(REST + 0.25);
                    }
                }
                Act::Tug => {
                    w.chains[1].stretch(hands[1], w.set, |v| (t * 80.0 + v * 9.0).sin() * 1.2);
                    held[1] = true;
                    let n = (t / DT) as u32;
                    if n.is_multiple_of(3) {
                        sparks.emit(&DUST, 2, w.set + Vec2::X * (w.roll(e, n as u64) - 0.5) * 40.0, Vec2::NEG_Y, Vec2::ZERO);
                    }
                    if n == 1 {
                        sounds.write(PlaySound::at("stone_shift", w.set).pitch(1.2).volume(1.3));
                    }
                    if t >= TUG {
                        sounds.write(PlaySound::at("break", w.set).pitch(0.6));
                        sparks.emit(&RUBBLE, 18, w.set, Vec2::NEG_Y, Vec2::ZERO);
                        for i in 0..6u64 {
                            let r = w.roll(e, 20 + i);
                            w.stones.push(Stone { at: w.set + Vec2::new((i as f32 - 2.5) * 11.0 + r * 5.0, -4.0 - r * 9.0), vel: Vec2::new((r - 0.5) * 30.0, -20.0 - r * 50.0), size: 2.4 + r * 2.2 });
                        }
                        w.rest(REST + 0.1);
                    }
                }
                Act::Crouch => {
                    let long = if w.more == POUNCES - 1 { CROUCH.0 } else { CROUCH.1 };
                    vel = -dir * 34.0;
                    if delta.x.abs() > 4.0 {
                        k.loco.facing = delta.x.signum();
                    }
                    if t < long - 0.08 {
                        w.aim = tp;
                    }
                    if t >= long {
                        sounds.write(PlaySound::at("swing_heavy", p).pitch(1.3));
                        w.set = (w.aim - p).normalize_or(dir);
                        w.enter(Act::Pounce);
                    }
                }
                Act::Pounce => {
                    follow = 40.0;
                    vel = w.set * POUNCE.1;
                    // (Never into the floor: along it.)
                    if solid_at(&sim, p + Vec2::Y * (vel.y * DT * 3.0 - k.body.half.y)) {
                        vel.y = vel.y.max(0.0);
                    }
                    if !w.struck && near(Vec2::new(12.0, 13.0)) && !dodges {
                        w.struck = true;
                        if meets(&guard, &tk) == Met::Parried {
                            turned(&mut guard, &mut stam);
                            sounds.write(PlaySound::at("parry", tp));
                            k.body.vel = -dir * 160.0;
                            w.enter(Act::Hurt);
                        } else {
                            hits.write(blow(POUNCE.2, Harm::Slash, Vec2::new(w.set.x.signum() * 190.0, 90.0), 1.0));
                        }
                    }
                    if w.act == Act::Pounce && t >= POUNCE.0 {
                        if w.more > 0 {
                            w.more -= 1;
                            w.enter(Act::Crouch);
                        } else {
                            sounds.write(PlaySound::at("gasp", p).pitch(0.6));
                            w.enter(Act::Pant);
                        }
                    }
                }
                Act::Pant if t >= PANT => {
                    w.wait = 0.5;
                    w.enter(Act::Stalk);
                }
                Act::Inhale(up) => {
                    vel = -dir * 16.0;
                    if t < frost::INHALE - 0.2 && delta.x.abs() > 5.0 {
                        k.loco.facing = delta.x.signum();
                    }
                    frost::draw_in(mouth, p, t, w.clock, &mut sparks, &mut flares);
                    if t >= frost::INHALE {
                        w.ice.begin();
                        w.enter(Act::Breathe(up));
                    }
                }
                Act::Breathe(up) => {
                    let u = t / frost::BREATHE;
                    let way = frost::sweep(up, u, facing);
                    vel = -way * 12.0;
                    let n = (t / DT).round() as u32;
                    if !solid_at(&sim, mouth) {
                        if n % frost::EVERY == 1
                            && let Some(spell) = spells.spells.iter().position(|s| s.id == "drowned_breath")
                        {
                            casts.write(CastRequest { caster: e, spell, from: mouth, toward: mouth + way * 100.0, alt: false });
                            flares.write(Flare { at: mouth, color: [0.41, 0.84, 1.2], life: 0.11 });
                        }
                        ridges.raise(&mut sim, &mut w.ice, mouth, way, up, (tp, half), &mut sounds, &mut sparks);
                    }
                    if u >= 1.0 {
                        w.rest(REST + 0.2);
                    }
                }
                Act::Aim => {
                    // Drawn back level across it, and freezing, cuff to hook:
                    // what hangs of it still, straightening.
                    vel = (tp - dir * 78.0 - p).clamp_length_max(40.0);
                    if t < frost::AIM - 0.16 {
                        w.aim = tp;
                        if delta.x.abs() > 5.0 {
                            k.loco.facing = delta.x.signum();
                        }
                    }
                    let set = (t / frost::AIM * 1.2).min(1.0);
                    let way = (w.aim - hands[0]).normalize_or(dir);
                    // (The ice goes on past the hook, to a point.)
                    let long = irons::LINKS + (set * 7.0) as usize;
                    w.chains[0].lay(long, |d| {
                        let soft = (d / 40.0 - set).max(0.0) * (1.0 - set);
                        hands[0] + way * d * (1.0 - soft * 0.5) - Vec2::Y * soft * soft * 60.0
                    });
                    held[0] = true;
                    let point = hands[0] + way * long as f32 * irons::LINK;
                    if set >= 1.0 && (t - DT) / frost::AIM * 1.2 < 1.0 {
                        // Set hard: now.
                        sounds.write(PlaySound::at("frost_set", point).pitch(1.9).volume(1.3));
                        sparks.emit(&frost::RIME, 9, point, way, Vec2::ZERO);
                        flares.write(Flare { at: point, color: [0.8, 1.2, 1.5], life: 0.16 });
                    }
                    if (t / 0.09).fract() < DT / 0.09 {
                        sounds.write(PlaySound::at("frost_set", hands[0]).pitch(0.8 + set * 0.7).volume(0.6));
                        sparks.emit(&frost::RIME, 2, hands[0] + way * 40.0 * set, Vec2::Y, Vec2::ZERO);
                    }
                    if t >= frost::AIM {
                        sounds.write(PlaySound::at("swing_heavy", hands[0]).pitch(1.5));
                        w.enter(Act::Thrust);
                    }
                }
                Act::Thrust => {
                    let out = (t / 0.07).min(1.0) * (1.0 - ((t - 0.24) / 0.1).clamp(0.0, 1.0) * 0.6);
                    let way = (w.aim - hands[0]).normalize_or(dir);
                    let from = hands[0];
                    w.chains[0].stretch(from, from + way * (44.0 + (frost::SPEAR - 44.0) * out), |_| 0.0);
                    held[0] = true;
                    vel = if t < 0.1 { way * 150.0 } else { Vec2::ZERO };
                    if !w.struck && t < 0.24 && struck.is_none() && touches(&w.chains[0].pts, tp, half) && clear(&sim, p, tp) && !dodges {
                        w.struck = true;
                        if meets(&guard, &tk) == Met::Parried {
                            turned(&mut guard, &mut stam);
                            struck = Some((0, 999.0, tp));
                        } else {
                            hits.write(blow(frost::THRUST, Harm::Pierce, dir * 210.0 + Vec2::Y * 60.0, 1.2));
                            chill(&mut commands, who, &th.nature, cold, 0.6, 1.8);
                            sparks.emit(&frost::SHARDS, 6, tp, dir, Vec2::ZERO);
                        }
                    }
                    if w.act == Act::Thrust && t >= 0.36 {
                        w.rest(REST + 0.1);
                    }
                }
                Act::Rest => {
                    // Off them, along the floor, not up over their head; and
                    // not back into the wall, out of reach.
                    let away = if delta.x.abs() > 3.0 { -delta.x.signum() } else { -facing };
                    vel = Vec2::new(away * if range < 64.0 { 105.0 } else { 26.0 }, ((tp.y + HOVER - p.y) * 2.0).clamp(-70.0, 70.0) + (w.clock * 3.0).sin() * 6.0);
                    if solid_at(&sim, p + Vec2::X * (away * (k.body.half.x + 6.0))) {
                        vel.x = 0.0;
                    }
                    if t >= w.rest {
                        w.wait = 0.25 + 0.7 * w.roll(e, 5);
                        w.enter(Act::Stalk);
                    }
                }
                _ => {}
            }
        } else if !matches!(w.act, Act::Sleep | Act::Stalk | Act::Snap | Act::Hurt) {
            // (Nobody left to be at.)
            if w.act == Act::Crack || w.act == Act::Under {
                w.enter(Act::Burst);
                w.struck = true;
            } else if w.act != Act::Burst || t > BURST.0 {
                w.ice.entering = false;
                w.enter(Act::Stalk);
            }
        } else if w.act == Act::Stalk {
            vel = Vec2::new((w.clock * 0.45).sin() * 26.0, (w.clock * 0.8).cos() * 8.0);
        }
        if matches!(w.act, Act::Snap | Act::Hurt) {
            follow = 3.5;
            if w.time >= if w.act == Act::Snap { SNAP } else { HURT } {
                w.rest(0.25);
            }
        }
        // A chain cut into, or beaten aside.
        if let Some((hand, by, at)) = struck {
            let back = (p - at).normalize_or(Vec2::X * -facing);
            k.body.vel = back * 130.0 + Vec2::Y * 20.0;
            vel = Vec2::ZERO;
            follow = 3.5;
            sounds.write(PlaySound::at(if by == PARRIED || by > 900.0 { "parry" } else { "clang" }, at));
            sparks.emit(if drowned { &frost::SHARDS } else { &GLINT }, 10, at, Vec2::Y, Vec2::ZERO);
            held = [false; 2];
            if w.struck_on(hand, by, &mut lying) {
                sounds.write(PlaySound::at("chain_snap", at).pitch(if drowned { 1.4 } else { 0.8 }).volume(1.3));
                sparks.emit(if drowned { &frost::SHARDS } else { &GLINT }, 22, at, Vec2::Y, Vec2::ZERO);
                trauma.0 += 0.18;
                w.enter(Act::Snap);
                if w.loose() {
                    sounds.write(PlaySound::at("wraith_wail", p).pitch(1.4).volume(1.2));
                    // (Nothing holds it, or holds it together.)
                    h.nature = h.nature.worse(&[Harm::Slash, Harm::Pierce, Harm::Blunt], LOOSE);
                }
            } else {
                w.enter(Act::Hurt);
            }
        }
        // What's come down.
        w.stones.retain_mut(|s| {
            s.vel.y -= 560.0 * DT;
            s.at += s.vel * DT;
            let hit = prey.iter().find(|(_, tk, team, th, ..)| team.hunted() && th.hp > 0.0 && ((s.at - tk.body.pos).abs() - tk.body.half - Vec2::splat(s.size * 0.6)).max_element() <= 0.0);
            if let Some((who, tk, ..)) = hit {
                hits.write(Hit { by: Some(e), target: who, damage: STONE, harm: Harm::Blunt, knock: Vec2::new((tk.body.pos.x - s.at.x).signum() * 90.0, -40.0), stun: 0.12, at: s.at, dir: Vec2::NEG_Y, weight: 1.0, crit: false });
            }
            let down = hit.is_some() || solid_at(&sim, s.at) && s.vel.y < -110.0;
            if down {
                sparks.emit(&RUBBLE, 5, s.at, Vec2::Y, Vec2::ZERO);
                sounds.write(PlaySound::at("land", s.at).pitch(1.3));
            }
            !down && s.vel.y > -900.0
        });
        if w.death == Death::Chained && !watery(&sim, p, k.body.half) && matches!(w.act, Act::Stalk | Act::Rest) {
            if watery(&sim, p + Vec2::X * vel.x * DT, k.body.half) {
                vel.x = 0.0;
            }
            if watery(&sim, p + Vec2::Y * vel.y * DT, k.body.half) {
                vel.y = 0.0;
            }
        }
        haunt.still = w.ice.melt > 0.0 || w.act == Act::Fade;
        let hidden = w.hidden();
        if rock || hidden {
            commands.entity(e).insert(Invulnerable { left: 0.1, hp: h.hp, dodge: false });
        }
        k.body.vel = k.body.vel.lerp(vel, (follow * DT).min(1.0));
        let clip = w.clip();
        if anim.force.as_deref() != Some(clip) {
            anim.play(clip);
        }
        for hand in 0..2 {
            let c = &mut w.chains[hand];
            // (The drowned one's come back, as ice.)
            if drowned && c.grown < 1.0 {
                c.grown = (c.grown + DT / frost::GROWS).min(1.0);
            }
            if !held[hand] {
                c.hang(hands[hand], |q| solid_at(&sim, q));
            }
        }
        let shows = if hidden {
            0.0
        } else if w.act == Act::Fade {
            0.9 * (1.0 - w.time / FADE).max(0.0)
        } else if rock && !matches!(w.act, Act::Burst | Act::Haul | Act::Rise(_)) {
            0.28
        } else if w.act == Act::Sleep {
            0.7
        } else {
            0.96
        };
        let quick = if matches!(w.act, Act::Under | Act::Burst) { 22.0 } else { 7.0 };
        w.alpha = if hidden { 0.0 } else { w.alpha + (shows - w.alpha) * (DT * quick).min(1.0) };
        shade.set(rock || hidden || waiting || w.alpha < 0.5, w.body_blow(), w.striking());
        let lit = w.winding().map_or(if w.striking() { 1.0 } else { 0.0 }, |u| u * u);
        w.lit += (lit - w.lit) * (DT * if lit > w.lit { 14.0 } else { 4.0 }).min(1.0);
        if let Some(mut l) = light {
            l.color = w.glow();
        }
        for (i, d) in cloth.0.iter_mut().enumerate() {
            d.alpha = w.alpha * 0.92;
            if d.anchor == Some("mantle") {
                d.lift = 0.34 + (w.clock * 2.4 + i as f32).sin() * 0.18;
            }
        }
        if drowned && w.ice.aura <= 0.0 && !rock && !hidden && w.ice.melt <= 0.0 && !matches!(w.act, Act::Sleep | Act::Fade) {
            w.ice.aura = AURA_EVERY;
            for (who, tk, team, th, _, cold, ..) in &prey {
                if team.hunted() && th.hp > 0.0 && p.distance(tk.body.pos) < w.aura && clear(&sim, p, tk.body.pos) {
                    chill(&mut commands, who, &th.nature, cold, AURA_CHILL.0, AURA_CHILL.1);
                }
            }
            sparks.emit_behind(&frost::MIST, 3, p - Vec2::Y * 13.0, Vec2::NEG_Y, Vec2::ZERO);
        }
    }
}

/// How much of it shows, on its picture (after the tint, which sets its
/// colour).
fn fade_in(wraiths: Query<(&Wraith, &Children)>, mut sprites: Query<&mut Sprite, Without<CanvasSprite>>) {
    for (w, children) in &wraiths {
        for c in children.iter() {
            if let Ok(mut s) = sprites.get_mut(c) {
                s.color.set_alpha(w.alpha);
            }
        }
    }
}

/// Dead: its chains hang on it while it's seized, and then they fall.
fn let_fall(gone: On<Remove, Wraith>, mut wraiths: Query<(&mut Wraith, &Health)>, mut lying: ResMut<Lying>) {
    let Ok((mut w, h)) = wraiths.get_mut(gone.entity) else { return };
    if h.hp > 0.0 {
        return;
    }
    let ice = w.death == Death::Drowned;
    for c in w.chains.iter_mut().filter(|c| c.pts.len() > 1) {
        lying.0.push(c.dropped(dying::SEIZED, ice));
    }
}

/// Torn apart: its iron rings on the floor.
fn on_death(mut commands: Commands, mut torn: MessageReader<dying::Torn>, items: Option<Res<crate::hands::items::Items>>, mut sounds: MessageWriter<crate::sound::PlaySound>) {
    for d in torn.read() {
        if !matches!(d.kind.as_str(), "chain_wraith" | "frost_wraith") {
            continue;
        }
        sounds.write(crate::sound::PlaySound::at("clank", d.at).pitch(0.45));
        if let Some(items) = items.as_ref()
            && let Some(id) = items.id("wraith_chain")
        {
            crate::hands::spawn_drop(&mut commands, items, d.at, crate::hands::items::Stack::new(id, 2));
        }
    }
}
