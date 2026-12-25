//! Magic (DESIGN §7b, §7c): spells are made of runes (`spells.ron`,
//! `runes.ron`); wands and staffs are the foci that cast them (`spells.rs`).
//! `runes.rs` reads a spell's runes as casts, and this carries them out:
//!
//! - holding a focus asks for a cast of its spell every tick
//!   (`CastRequest`); the spell keeps its own time for each caster (a delay
//!   between casts, a recharge after its last; the caster's cast speed
//!   shortens both), the caster pays in mana, and its spell and element
//!   power make the cast stronger (`spells::empower`);
//! - bolts and orbs fly as `Spell`s through open cells and liquids, stop at
//!   solids and bodies (an orb bounces first), and land: their payloads go
//!   off there, through the same sim edits as everything else (a fireball's
//!   blast is a bomb's blast, smaller);
//! - a stream sprays burning cells (a flamethrower);
//! - lightning is the sky's lightning, from the wand: `WorldEdit::Zap` to up
//!   to N creatures near the aim (or the aim itself), a jagged bolt that
//!   burns what it passes and bursts where it ends;
//! - a beam is an instant line from the hand, held (`beam.rs`): what it
//!   carries goes off where it stops, every tick.
//!
//! A `Trigger` cast fires what's after it from where it lands.

pub mod beam;
mod brush;
pub mod conjure;
pub mod runes;
pub mod spells;
pub mod void;
pub mod ward;
pub mod warp;
pub mod field;
pub mod well;

use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use platypus_sim::cell::flags;
use platypus_sim::rng::Rng;
use platypus_sim::{CellPos, Kind, Landing, MaterialId, Particle, World, WorldEdit};

use crate::creatures::body::elements::{Coated, Coatings, catch_fire};
use crate::creatures::player::LocalPlayer;
use crate::creatures::{Health, Kinematics};
use crate::data::{Watched, data_path, load_ron};

use crate::light::LightSource;
use crate::vfx::{Halo, Sparks};
use well::Well;
use crate::world::{SimWorld, TICK_HZ, TickSet};
use runes::{Carrier, Cast, Payload, Runes, RunesFile};
pub use spells::{Element, SpellDef, SpellsFile};


pub struct MagicPlugin;

const DT: f32 = (1.0 / TICK_HZ) as f32;
/// What a thrown thing falls at (cells/s²); spells fall at a share of it.
const GRAVITY: f32 = 1350.0;
/// An orb falls at this share even without a `Gravity` rune.
const ORB_FALL: f32 = 0.3;
/// A spell can hit its own caster once it has flown this long (not as it
/// leaves the hand); one turned back (off a wall, a repulsor) at once.
const SELF_SAFE: f32 = 0.3;
/// Lightning looks for creatures within this angle of the aim (radians)...
const LIGHTNING_CONE: f32 = 0.6;
/// ... or this close to where the cursor is (cells).
const LIGHTNING_NEAR_AIM: f32 = 45.0;
/// How far ahead a cast set off where something landed looks for its aim.
const TRIGGERED_REACH: f32 = 120.0;
/// Seconds frost keeps what it hits chilled.
const FROST_CHILL: f32 = 3.0;
/// What frost bites (at its coldest) besides chilling.
const FROST_BITE: f32 = 5.0;
/// A stream sets alight what stands in it (a chance a cast, in 255ths)
/// and scalds it this much.
const STREAM_CATCH: u8 = 70;
const STREAM_DAMAGE: f32 = 2.0;
/// ... and heats what it plays on this much a cast (°C, radius 3).
const STREAM_HEAT: i16 = 12;
/// A stream starts this far ahead of the hand (so it doesn't douse its
/// caster).
const STREAM_AHEAD: f32 = 11.0;
/// Meeting a liquid: an orb skips off it (at most this many times) when it
/// comes in shallower than this (vertical to horizontal speed) and faster
/// than this (cells/s)...
const ORB_SKIPS: u8 = 3;
const SKIP_SLOPE: f32 = 0.6;
const SKIP_SPEED: f32 = 165.0;
/// ... anything else goes in, keeping this share of its speed a cell and
/// burning its life this much faster, gone below this speed.
const WET_STEP: f32 = 0.932;
const WET_AGE: f32 = 3.0;
const FIZZLE: f32 = 75.0;

/// What casting costs. Refills `regen` a second.
#[derive(Component, Clone, Copy, Debug)]
pub struct Mana {
    pub cur: f32,
    pub max: f32,
    pub regen: f32,
}

impl Default for Mana {
    fn default() -> Self {
        Mana { cur: 100.0, max: 100.0, regen: 45.0 }
    }
}

/// Cast a spell (by its index in the spellbook), from `from` toward
/// `toward` (held: every tick; the spell keeps its own time).
#[derive(Message, Clone, Copy, Debug)]
pub struct CastRequest {
    pub caster: Entity,
    pub spell: usize,
    pub from: Vec2,
    pub toward: Vec2,
    /// Cast with the other button (force: pull). Other spells ignore it.
    pub alt: bool,
}

/// Emitted only when a spell actually fires (after cooldown and mana checks),
/// so cast audio stays crisp and never spams while holding LMB on cooldown or
/// out of mana.
#[derive(Message, Clone, Copy, Debug)]
pub struct SpellCastFired {
    pub spell: usize,
    pub from: Vec2,
    pub toward: Vec2,
    pub by: Entity,
    /// Not heard each time (a beam's every tick, most of a stream's).
    pub quiet: bool,
}

/// A spell came down (each tick, for a beam): on what body (if it struck
/// one, or one drank it), its kind of hurt. (What drinks magic, drinks it: a
/// glutton.)
#[derive(Message, Clone, Copy, Debug)]
pub struct Landed {
    pub hit: Option<Entity>,
    pub harm: crate::creatures::Harm,
}

/// What drinks magic where it is (a glutton: its goo, a little past it),
/// and which kinds: a spell of one of them landing there is drunk (nothing
/// else happens). Kept by `creatures::body::goo::glut`.
#[derive(Resource, Default)]
pub struct Drinkers(pub Vec<Drinker>);

pub struct Drinker {
    pub who: Entity,
    pub lo: Vec2,
    pub hi: Vec2,
    pub harms: &'static [crate::creatures::Harm],
}

/// Every rune and spell (hot-reloaded), and each spell's runes read as
/// casts.
#[derive(Resource)]
pub struct Spellbook {
    pub runes: Runes,
    pub spells: Vec<SpellDef>,
    read: HashMap<usize, Arc<Vec<Arc<Cast>>>>,
    watch: Watched,
    spells_watch: Watched,
}

fn load_spells(path: &std::path::Path, runes: &Runes) -> Result<Vec<SpellDef>, String> {
    let file: SpellsFile = load_ron(path)?;
    for s in &file.spells {
        runes::casts(runes, &s.runes).map_err(|e| format!("spell `{}`: {e}", s.id))?;
    }
    Ok(file.spells)
}

impl Spellbook {
    fn load() -> Self {
        let path = data_path("runes.ron");
        let runes = load_ron::<RunesFile>(&path).and_then(Runes::new).unwrap_or_else(|e| panic!("{e}"));
        let spells_path = data_path("spells.ron");
        let spells = load_spells(&spells_path, &runes).unwrap_or_else(|e| panic!("{e}"));
        Spellbook { runes, spells, read: HashMap::new(), watch: Watched::new(path), spells_watch: Watched::new(spells_path) }
    }

    /// A spell's runes by name, and the mana of its first cast (with what it
    /// sets off), for a tooltip.
    pub fn describe(&self, ids: &[String]) -> (Vec<String>, f32) {
        let names = ids.iter().map(|id| self.runes.get(id).map_or(format!("?{id}"), |r| r.name.clone())).collect();
        let mana = runes::casts(&self.runes, ids).ok().and_then(|c| c.first().map(|c| c.total_mana())).unwrap_or(0.0);
        (names, mana)
    }

    /// How a spell's first cast flies, if it flies: its speed (cells/s)
    /// and how fast it falls (cells/s²), to aim a lob (a creature's spit).
    pub fn flight(&self, spell: usize) -> Option<(f32, f32)> {
        let cast = runes::casts(&self.runes, &self.spells.get(spell)?.runes).ok()?.into_iter().next()?;
        let (speed, fall) = match cast.carrier {
            Carrier::Bolt { speed, .. } => (speed, 0.0),
            Carrier::Orb { speed, .. } => (speed, ORB_FALL),
            _ => return None,
        };
        Some((speed * cast.speed_scale(), (fall + cast.gravity()) * GRAVITY))
    }

    /// A spell's casts, in order (read once, until the runes change).
    fn casts(&mut self, spell: usize) -> Arc<Vec<Arc<Cast>>> {
        if let Some(c) = self.read.get(&spell) {
            return c.clone();
        }
        let casts = self.spells.get(spell).map_or(Vec::new(), |s| runes::casts(&self.runes, &s.runes).unwrap_or_default());
        let casts = Arc::new(casts);
        self.read.insert(spell, casts.clone());
        casts
    }
}

/// Where a caster is in a spell's casts, how long until it can cast it
/// again, and the gravity well it's holding open.
#[derive(Default)]
struct WandState {
    next: usize,
    wait: f32,
    /// The wait it began with (how far through it is: `Wands::ready`).
    of: f32,
    well: Option<Entity>,
}

/// Each caster's timing of each spell.
#[derive(Resource, Default)]
pub struct Wands(HashMap<(Entity, usize), WandState>);

impl Wands {
    /// How ready a caster's spell is to cast again, 0 (just cast) to 1.
    pub fn ready(&self, caster: Entity, spell: usize) -> f32 {
        self.0.get(&(caster, spell)).map_or(1.0, |w| if w.of > 0.0 { 1.0 - w.wait / w.of } else { 1.0 })
    }
}

/// A cast going off this tick.
pub(crate) struct Fire {
    pub(crate) cast: Arc<Cast>,
    pub(crate) caster: Entity,
    pub(crate) from: Vec2,
    pub(crate) dir: Vec2,
    /// How far the aim is (lightning goes there when nothing's near it).
    pub(crate) reach: f32,
    /// The share of its speed it goes at (a spray's shards: each its own).
    pub(crate) pace: f32,
    /// A gun's shot: its kick pushes, it doesn't set you turning (the
    /// gun's held braced, its muzzle where the shot comes out).
    pub(crate) gun: bool,
}

/// Casts to go off (set off by a wand, or by a spell landing: next tick).
#[derive(Resource, Default)]
pub(crate) struct Firing(pub(crate) Vec<Fire>);

/// A rocket steering for the cursor this near it is there (cells): it
/// goes on straight.
const SEEK_THERE: f32 = 6.0;
/// It's past the cursor once it's come this near it and the cursor's
/// behind it (cells).
const SEEK_PASS: f32 = 24.0;

/// A bolt or orb in flight.
#[derive(Component)]
pub struct Spell {
    cast: Arc<Cast>,
    caster: Entity,
    /// Where it was cast from.
    from: Vec2,
    pos: Vec2,
    prev: Vec2,
    vel: Vec2,
    age: f32,
    life: f32,
    bounces: u8,
    /// Share of `GRAVITY` it falls at.
    fall: f32,
    /// In a liquid (dragged, burning out); times an orb can still skip off
    /// one.
    wet: bool,
    skips: u8,
    /// Held in stasis this tick (`void::stasis`): it waits.
    held: bool,
    /// The share of time it flies at (a slow field's: `field::mark`).
    slow: f32,
    /// Turned back (off a wall, a repulsor): it can hit its caster at once.
    pub(super) back: bool,
    /// Shot, not cast (`Fire::gun`): no ward turns it.
    gun: bool,
    /// Still steering for the cursor (`SeekCursor`): not yet there or past;
    /// and the nearest it's come to it (cells).
    seeking: bool,
    closest: f32,
}

impl Spell {
    /// Where it is and how it's moving (cells, cells a second).
    pub fn flight(&self) -> (Vec2, Vec2) {
        (self.pos, self.vel)
    }
}

impl Spell {
    /// Where it is, and who cast it.
    pub fn at(&self) -> Vec2 {
        self.pos
    }

    /// Who cast it, how long it's flown, how fast it falls (cells/s²), if
    /// it hurts what it hits and isn't held still.
    pub fn coming(&self) -> Option<(Entity, f32, f32)> {
        (!self.held && !self.cast.payloads.is_empty()).then_some((self.caster, self.age, self.fall * GRAVITY))
    }

    /// Where it was last tick.
    pub fn was(&self) -> Vec2 {
        self.prev
    }

    pub fn caster(&self) -> Entity {
        self.caster
    }

    /// Whether it's web (a phase spider's net).
    pub fn silk(&self) -> bool {
        self.cast.payloads.iter().any(|p| matches!(p, Payload::Matter { material, .. } if material == "cobweb"))
    }

    /// Whether it burns.
    pub fn fire(&self) -> bool {
        self.cast.harm == crate::creatures::Harm::Fire
    }
}

type Hittable<'a> = (Entity, &'a mut Kinematics, &'a mut Health, Option<&'a Coated>);
/// Everybody a spell can find.
type Bodies<'w, 's> = Query<'w, 's, Hittable<'static>, Without<crate::combat::Untouched>>;

impl Plugin for MagicPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Spellbook::load())
            .init_resource::<Wands>()
            .init_resource::<Firing>()
            .init_resource::<well::Twist>()
            .init_resource::<well::WheelTaken>()
            .add_systems(PreUpdate, well::twist_input.after(bevy::input::InputSystems))
            .add_message::<CastRequest>()
            .add_message::<SpellCastFired>()
            .add_message::<Landed>()
            .init_resource::<Drinkers>()
            .init_resource::<ward::Wards>()
            .init_resource::<brush::Strokes>()
            .init_resource::<brush::Painted>()
            .init_resource::<brush::Kept>()
            .init_resource::<field::Fields>()
            .add_plugins(bevy::core_pipeline::fullscreen_material::FullscreenMaterialPlugin::<warp::Warp>::default())
            .init_resource::<warp::Bends>()
            .init_resource::<beam::Beams>()
            .init_resource::<beam::BeamCanvas>()
            .init_resource::<beam::BeamLights>()
            .add_systems(Update, (reload_runes, give_mana, place_spells, well::give_warp, well::show, field::show.after(well::show)))
            .add_systems(PostUpdate, beam::draw.before(bevy::transform::TransformSystems::Propagate))
            .init_resource::<void::Acts>()
            .init_resource::<void::Pairs>()
            .init_resource::<void::Recent>()
            .init_resource::<void::VoidCanvas>()
            // (Spells fly before bodies move: what they hit is where it was,
            // and a blade swung this tick meets what's on its way in first:
            // `combat::swing` cuts a spit out of the air a plunge closes on.
            // Unordered, the plunge sometimes moved onto it and was struck.)
            .add_systems(FixedUpdate, (recharge, request, fire, void::stasis, field::age, field::mark, fly.before(crate::creatures::move_creatures), void::act, well::channel, conjure::hold, brush::keep, brush::flare).chain().in_set(TickSet::Bodies).before(crate::creatures::body::hurt::spells))
            // (What hunts stops at a painted wall of fire: after brains have
            // their say, before bodies move.)
            .add_systems(FixedUpdate, brush::wary.after(crate::creatures::brain::BrainSet).before(crate::creatures::move_creatures))
            // (A repulsor throws back what moved into it; what's loose in an
            // updraft rises, and what's in a slow field waits, before the
            // cells step; what flew there, after.)
            .add_systems(FixedUpdate, field::repel.in_set(TickSet::Bodies).after(crate::creatures::move_creatures).before(crate::creatures::body::hurt::spells))
            .add_systems(FixedUpdate, field::cells.in_set(TickSet::Cells).before(crate::world::step_cells))
            .add_systems(FixedUpdate, field::motes.in_set(TickSet::Cells).after(crate::world::step_cells))
            .add_systems(
                FixedUpdate,
                (void::pin, void::through, void::age).chain().in_set(TickSet::Bodies).after(void::act).after(crate::creatures::move_creatures).after(crate::props::fly),
            )
            .add_systems(PostUpdate, void::draw.before(bevy::transform::TransformSystems::Propagate));
    }
}

/// Whether a spell's fire is in the box about `mid` (half its size each way):
/// a bolt passing through, a beam held on it.
pub fn fire_in<'a>(spells: impl Iterator<Item = &'a Spell>, beams: &beam::Beams, mid: Vec2, half: Vec2) -> bool {
    let crosses = |a: Vec2, b: Vec2| {
        let n = (a.distance(b) / 4.0).ceil().max(1.0) as usize;
        (0..=n).any(|i| ((a.lerp(b, i as f32 / n as f32) - mid).abs() - half).max_element() <= 0.0)
    };
    spells.filter(|s| s.cast.fiery() && !s.wet).any(|s| crosses(s.prev, s.pos)) || beams.lines.iter().filter(|l| l.fiery).any(|l| l.path.windows(2).any(|w| crosses(w[0], w[1])))
}

fn reload_runes(mut book: ResMut<Spellbook>) {
    let polled = book.bypass_change_detection();
    let (a, b) = (polled.watch.changed(), polled.spells_watch.changed());
    if !a && !b {
        return;
    }
    let loaded = load_ron::<RunesFile>(book.watch.path()).and_then(Runes::new).and_then(|r| load_spells(book.spells_watch.path(), &r).map(|s| (r, s)));
    match loaded {
        Ok((runes, spells)) => {
            book.runes = runes;
            book.spells = spells;
            book.read.clear();
            info!("runes and spells reloaded");
        }
        Err(e) => warn!("spells not reloaded: {e}"),
    }
}

fn give_mana(mut commands: Commands, new: Query<Entity, (With<LocalPlayer>, Without<Mana>)>) {
    for e in &new {
        commands.entity(e).insert(Mana::default());
    }
}

/// Wands recharge; mana comes back, except to someone holding a field open
/// (a channelled spell runs it down) or a ward up.
fn recharge(mut wands: ResMut<Wands>, mut mana: Query<(Entity, &mut Mana, Has<crate::gear::shield::Warding>)>, fields: Query<&Well>) {
    for w in wands.0.values_mut() {
        w.wait = (w.wait - DT).max(0.0);
    }
    for (e, mut m, warding) in &mut mana {
        if warding || fields.iter().any(|f| f.caster == e) {
            continue;
        }
        m.cur = (m.cur + m.regen * DT).min(m.max);
    }
}

/// A spell ready to cast casts its next cast, if the caster has the mana,
/// made as strong as the caster makes it.
#[allow(clippy::too_many_arguments)]
fn request(
    mut commands: Commands,
    mut wells: Query<&mut Well>,
    mut requests: MessageReader<CastRequest>,
    mut cast_fired: MessageWriter<SpellCastFired>,
    mut book: ResMut<Spellbook>,
    mut wands: ResMut<Wands>,
    mut firing: ResMut<Firing>,
    mut mana: Query<&mut Mana>,
    stats: Query<&crate::gear::Stats>,
    mut sprays: Local<u64>,
) {
    let none = crate::gear::Stats::default();
    for r in requests.read() {
        let Some(def) = book.spells.get(r.spell) else { continue };
        let st = stats.get(r.caster).unwrap_or(&none);
        let quick = st.mult(crate::gear::Stat::CastSpeed);
        let (delay, recharge) = (&(def.delay / quick), &(def.recharge / quick));
        let (power, harm) = (spells::power(st, def.element), def.element.map_or(crate::creatures::Harm::Blunt, |e| e.harm()));
        let casts = book.casts(r.spell);
        let w = wands.0.entry((r.caster, r.spell)).or_default();
        if casts.is_empty() {
            continue;
        }
        let cast = spells::empower(&casts[w.next % casts.len()], power, harm);
        let channelled = matches!(cast.carrier, Carrier::Well { .. } | Carrier::Force { .. });
        // An open field stays open while it's held and paid for, a tick at
        // a time (whatever the wand's recharge).
        if channelled && let Some(e) = w.well {
            if let Ok(mut well) = wells.get_mut(e) {
                let drain = match cast.carrier {
                    Carrier::Well { drain, .. } | Carrier::Force { drain, .. } => drain,
                    _ => 0.0,
                };
                let paid = mana.get_mut(r.caster).map_or(true, |mut m| {
                    let ok = m.cur >= drain * DT;
                    if ok {
                        m.cur -= drain * DT;
                    }
                    ok
                });
                if paid {
                    well.feed(r.from, r.toward, r.alt);
                }
                continue;
            }
            w.well = None;
        }
        if w.wait > 0.0 {
            continue;
        }
        if let Ok(mut m) = mana.get_mut(r.caster) {
            let cost = cast.total_mana();
            if m.cur < cost {
                continue;
            }
            m.cur -= cost;
        }
        if channelled {
            w.well = well::spawn_field(&mut commands, cast.clone(), r.caster, r.from, r.toward, r.alt);
            w.wait = *recharge;
            w.of = w.wait;
            cast_fired.write(SpellCastFired { spell: r.spell, from: r.from, toward: r.toward, by: r.caster, quiet: false });
            continue;
        }
        let silent_continuous = matches!(cast.carrier, Carrier::Brush { .. } | Carrier::Beam { .. });
        let stream_tick = matches!(cast.carrier, Carrier::Stream { .. });
        let quiet = silent_continuous || (stream_tick && !(*sprays).is_multiple_of(8));
        cast_fired.write(SpellCastFired { spell: r.spell, from: r.from, toward: r.toward, by: r.caster, quiet });
        if !quiet {
        }
        if stream_tick {
            *sprays = sprays.wrapping_add(1);
        }
        w.next = (w.next + 1) % casts.len();
        w.wait = if w.next == 0 { *recharge } else { *delay };
        w.of = w.wait;
        let aim = r.toward - r.from;
        let dir = aim.normalize_or(Vec2::X);
        // A spray: so many at once, each its own way in the cone and its
        // own pace (a shard here, a laggard there: it flares, not a fan).
        if let Some((count, spread, (slow, fast))) = cast.spray() {
            for i in 0..count {
                *sprays += 1;
                let roll = |salt: u64| platypus_sim::rng::hash(&[r.caster.to_bits(), *sprays, i as u64, salt]) as f32 / u64::MAX as f32;
                // (Bunched toward the middle: two rolls averaged.)
                let off = (roll(1) + roll(2) - 1.0) * spread;
                let pace = slow + (fast - slow) * roll(3);
                firing.0.push(Fire { cast: cast.clone(), caster: r.caster, from: r.from, dir: Vec2::from_angle(off.to_radians()).rotate(dir), reach: aim.length(), pace, gun: false });
            }
            continue;
        }
        firing.0.push(Fire { cast, caster: r.caster, from: r.from, dir, reach: aim.length(), pace: 1.0, gun: false });
    }
}

/// Fire along a line lights what burns behind it, in the background (a
/// tree's trunk, its leaves) where nothing stands in front: a few spots a
/// tick, wandering along it, so a tree held in a ray or a jet catches.
fn ignite_behind(world: &mut platypus_sim::World, from: Vec2, dir: Vec2, len: f32) {
    const SPOTS: u64 = 3;
    const GAP: f32 = 5.0;
    let mats = world.materials().clone();
    let n = (len / GAP) as u64;
    if n == 0 {
        return;
    }
    let tick = world.tick();
    for k in 0..SPOTS {
        let t = ((tick * SPOTS + k) * 7 % n) as f32 * GAP + GAP;
        let c = CellPos::from_world(from.x + dir.x * t, from.y + dir.y * t);
        let behind = world.get_bg(c).is_some_and(|b| !b.is_air() && mats.phys(b.material).flammability > 0);
        let open = world.get(c).is_some_and(|f| f.is_air() || matches!(mats.phys(f.material).kind, Kind::Gas | Kind::Fire | Kind::Plant));
        if behind && open {
            world.apply_edit(&WorldEdit::Ignite { center: c, radius: 1 });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn fire(
    mut commands: Commands,
    mut firing: ResMut<Firing>,
    mut sim: ResMut<SimWorld>,
    coatings: Res<Coatings>,
    halo: Option<Res<Halo>>,
    mut sparks: ResMut<Sparks>,
    mut beams: ResMut<beam::Beams>,
    mut blasts: MessageWriter<crate::fx::Explosion>,
    mut bodies: Bodies,
    (drinkers, mut wards): (Res<Drinkers>, ResMut<ward::Wards>),
    (parts, teams, players, mut trauma, mut acts): (Query<&crate::creatures::body::parts::Parts>, Query<&crate::creatures::Team>, Query<(), With<LocalPlayer>>, ResMut<crate::fx::Trauma>, ResMut<void::Acts>),
    (mut strokes, mut painted, mut kept, mut mana, mut sounds, mut fields): (ResMut<brush::Strokes>, ResMut<brush::Painted>, ResMut<brush::Kept>, Query<&mut Mana>, MessageWriter<crate::sound::PlaySound>, ResMut<field::Fields>),
    mut recoils: MessageWriter<crate::drift::Recoil>,
    pictures: Query<&crate::creatures::body::animation::Animator>,
) {
    let halo = halo.map(|h| h.0.clone());
    let mut booms = Vec::new();
    for f in std::mem::take(&mut firing.0) {
        let cast = f.cast.clone();
        // (What's shot kicks its caster the other way: on a drifter, the
        // drifter's.)
        let kick = match &cast.carrier {
            Carrier::Bolt { .. } | Carrier::Orb { .. } | Carrier::Lightning { .. } => crate::drift::KICK_BOLT,
            Carrier::Stream { .. } => crate::drift::KICK_STREAM,
            Carrier::Beam { .. } => crate::drift::KICK_BEAM,
            _ => 0.0,
        };
        if kick > 0.0 {
            recoils.write(crate::drift::Recoil { who: f.caster, from: f.from, push: -f.dir * kick * f.pace, turns: !f.gun });
        }
        // What's shot leaves the wand in a flash of its colour: a jet of
        // sparks the way it goes, a puff round the tip.
        if matches!(cast.carrier, Carrier::Bolt { .. } | Carrier::Orb { .. }) && !f.gun {
            let look = flash(cast.color);
            // (At the wand's tip: the cast comes from the arm behind it.)
            let tip = f.from + f.dir * MUZZLE;
            sparks.emit(&look.0, look.0.count as usize, tip, f.dir, Vec2::ZERO);
            sparks.emit(&look.1, look.1.count as usize, tip, f.dir, Vec2::ZERO);
        }
        match &cast.carrier {
            &Carrier::Bolt { speed, life } => spawn_spell(&mut commands, &f, speed, life, 0, 0.0, halo.clone()),
            &Carrier::Orb { speed, life, bounces } => spawn_spell(&mut commands, &f, speed, life, bounces, ORB_FALL, halo.clone()),
            Carrier::Stream { material, rate, speed, spread, burning, life } => {
                // (A stream's trail is what comes out of the wand with it.)
                for e in &cast.trails {
                    sparks.emit(e, e.count.round() as usize, f.from + f.dir * STREAM_AHEAD, f.dir, Vec2::ZERO);
                }
                // (Into a ward: no further, and as much of it back again.)
                let side = teams.get(f.caster).ok().copied();
                let met = wards.crossed(f.from, f.from + f.dir * speed * *life, f.caster, side, &teams);
                let life = &met.map_or(*life, |(_, at)| (at.distance(f.from) / speed).clamp(0.02, *life));
                stream(&mut sim.world, &f, material, *rate, *speed, *spread, *burning, *life);
                if let Some((who, at)) = met {
                    let to = bodies.get(f.caster).map_or(f.from, |(_, k, ..)| k.body.pos);
                    let dir = (to - at).normalize_or(-f.dir);
                    let turned = Fire { cast: cast.clone(), caster: who, from: at, dir, ..f };
                    stream(&mut sim.world, &turned, material, *rate, *speed, spread * 1.4, *burning, *life);
                    wards.met.push(ward::Met { who, at, color: cast.color, steady: true });
                    let lump = wards.owe(STREAM_DAMAGE * 0.35);
                    if lump > 0.0 && at.distance(to) < speed * *life + 20.0
                        && let Ok((_, mut k, mut h, _)) = bodies.get_mut(f.caster)
                    {
                        h.harm(lump, cast.harm);
                        k.body.vel += dir * 60.0;
                    }
                }
                let reach = speed * life;
                // Where it plays on something, it heats it (wood catches,
                // ice melts, rock glows if you keep at it).
                if *burning {
                    let world = &sim.world;
                    let mats = world.materials();
                    let open = |p: Vec2| world.get(CellPos::from_world(p.x, p.y)).is_some_and(|c| c.is_air() || matches!(mats.phys(c.material).kind, Kind::Gas | Kind::Fire | Kind::Plant));
                    let tip = (STREAM_AHEAD as i32..reach as i32).map(|t| f.from + f.dir * t as f32).find(|&p| !open(p));
                    // (And what grows behind it, where it passes: a tree catches.)
                    ignite_behind(&mut sim.world, f.from, f.dir, tip.map_or(reach, |t| t.distance(f.from)));
                    if let Some(tip) = tip {
                        sim.world.apply_edit(&WorldEdit::Heat { center: CellPos::from_world(tip.x, tip.y), radius: 5, amount: STREAM_HEAT });
                    }
                }
                // What stands in it is scalded, and may catch.
                let mut rng = Rng::seeded(&[sim.world.tick(), 0x57AE]);
                for (e, mut k, mut h, coated) in &mut bodies {
                    let d = k.body.pos - f.from;
                    if e == f.caster || wards.has(e) || d.length() > reach || d.normalize_or_zero().dot(f.dir) < (spread * 1.5 + 0.1).cos() {
                        continue;
                    }
                    let dealt = h.harm(STREAM_DAMAGE, cast.harm);
                    crate::creatures::body::hurt::spell(&mut commands, e, &h, STREAM_DAMAGE, dealt, cast.harm, k.body.pos - f.dir * k.body.half.x, f.dir, true);
                    if dealt > 0.0 { k.body.vel += f.dir * 9.0; }
                    if rng.chance(STREAM_CATCH) {
                        catch_fire(&mut commands, e, &h, coated, &coatings, 0.35);
                    }
                }
            }
            // (Held open by `request`, run by `well::channel`.)
            Carrier::Well { .. } | Carrier::Force { .. } => {}
            Carrier::Wall { material, width, height, range, hold } => {
                let boxes: Vec<(Vec2, Vec2)> = bodies.iter().map(|(_, k, ..)| (k.body.pos, k.body.half)).collect();
                let (tip, _) = beam::trace(&sim.world, std::iter::empty(), f.caster, f.from, f.dir, f.reach.min(*range), |_, _| false);
                if let Some((min, max)) = conjure::wall(&mut sim.world, material, tip, *width, *height, &boxes) {
                    for e in &cast.bursts {
                        for i in 0..4 {
                            let at = Vec2::new((min.x + max.x) as f32 / 2.0, min.y as f32 + (max.y - min.y) as f32 * i as f32 / 3.0);
                            sparks.emit(e, e.count as usize / 4, at, Vec2::Y, Vec2::ZERO);
                        }
                    }
                    if *hold > 0.0 {
                        commands.spawn((Name::new("Conjured wall"), conjure::Held { min, max, material: material.clone(), left: *hold }));
                    }
                }
            }
            Carrier::Brush { solid, loose, radius, range, per_cell, set, stream, through, lasts, sound } => {
                let boxes: Vec<(Entity, Vec2, Vec2)> = bodies.iter().filter(|(e, ..)| !wards.has(*e)).map(|(e, k, ..)| (e, k.body.pos, k.body.half)).collect();
                let b = brush::Brush { solid, loose, radius: *radius, range: *range, per_cell: *per_cell, look: set.as_ref(), stream: stream.as_ref(), through: *through, lasts: *lasts };
                // (What it paints with: the caster's mana, a cell at a time.)
                let mut left = mana.get(f.caster).map_or(f32::MAX, |m| m.cur);
                let before = left;
                let (laid, touched) = brush::paint(&mut sim.world, &mut strokes, &mut painted, &mut kept, &mut sparks, f.caster, f.from, f.dir, f.reach, &b, &mut left, &boxes);
                if let Ok(mut m) = mana.get_mut(f.caster) {
                    m.cur = (m.cur - (before - left)).max(0.0);
                }
                let any_touched = !touched.is_empty();
                if any_touched {
                    let side = teams.get(f.caster).ok().copied();
                    let ours = |e: Entity| teams.get(e).ok().zip(side).is_some_and(|(t, me)| t.allied(me));
                    for e in touched {
                        if !ours(e)
                            && let Ok((_, _, h, coated)) = bodies.get(e)
                        {
                            catch_fire(&mut commands, e, &h, coated, &coatings, 0.8);
                        }
                    }
                }
                // (Setting, it tinkles: now and then, not every tick.)
                if (laid || any_touched) && sim.world.tick().is_multiple_of(brush::SOUND_TICKS)
                    && let Some(name) = sound
                {
                    sounds.write(crate::sound::PlaySound::at(name.clone(), f.from + f.dir * f.reach.min(*range)).volume(0.5));
                }
            }
            Carrier::Field { kind, radius, range, lasts, most, through, sound } => {
                let c = field::Cast { kind: *kind, radius: *radius, range: *range, lasts: *lasts, most: *most, through: *through };
                let at = field::open(&sim.world, &mut fields, &mut sparks, f.caster, f.from, f.dir, f.reach, &c);
                if let Some(name) = sound {
                    sounds.write(crate::sound::PlaySound::at(name.clone(), at));
                }
            }
            &Carrier::Rift { range } => {
                // (Where it's aimed, short of what's in the way.)
                let (tip, _) = beam::trace(&sim.world, std::iter::empty(), f.caster, f.from, f.dir, f.reach.min(range), |_, _| false);
                let at = if tip.distance(f.from) < f.reach.min(range) - 0.5 { tip - f.dir * 8.0 } else { tip };
                acts.0.push(void::Act::Portal { caster: f.caster, at });
            }
            Carrier::Cloud { material, radius, range } => {
                let (tip, hit) = beam::trace(&sim.world, std::iter::empty(), f.caster, f.from, f.dir, f.reach.min(*range), |_, _| false);
                // (Just short of what stopped it.)
                let at = if tip.distance(f.from) < f.reach.min(*range) - 0.5 { tip - f.dir * (*radius as f32 * 0.5) } else { tip };
                if let Some(m) = sim.world.materials().id(material) {
                    sim.world.apply_edit(&WorldEdit::Paint { center: CellPos::from_world(at.x, at.y), radius: *radius, material: m, overwrite: false });
                }
                for e in &cast.bursts {
                    sparks.emit(e, e.count as usize, at, Vec2::Y, Vec2::ZERO);
                }
                land(&mut commands, &mut sim.world, &coatings, &mut bodies, &cast, at, hit, f.dir, false, false, &mut booms, &drinkers);
            }
            &Carrier::Call { range, height, speed, sky, lightning } => {
                let target = f.from + f.dir * f.reach.min(range);
                let above = target + Vec2::new(if lightning { 0.0 } else { -height * 0.35 }, height);
                if sky && !open_sky(&sim.world, target, height) {
                    // (No sky here: a puff, and nothing.)
                    sparks.emit(&FIZZLE_PUFF, FIZZLE_PUFF.count as usize, f.from + f.dir * 9.0, f.dir, Vec2::ZERO);
                    continue;
                }
                // The cloud it comes out of.
                sparks.emit(&CALL_CLOUD, CALL_CLOUD.count as usize, above, Vec2::Y, Vec2::ZERO);
                if lightning {
                    let x = target.x.floor() as i32;
                    sim.world.apply_edit(&WorldEdit::Weather { x, radius: STORM_RADIUS, storm: true });
                    sim.world.apply_edit(&WorldEdit::Lightning { x, from_y: above.y as i32 });
                    land(&mut commands, &mut sim.world, &coatings, &mut bodies, &cast, target, None, Vec2::NEG_Y, false, false, &mut booms, &drinkers);
                } else {
                    // Something falling (an orb that doesn't bounce), carrying the rest.
                    let falling = Arc::new(Cast { carrier: Carrier::Orb { speed, life: 6.0, bounces: 0 }, ..(*cast).clone() });
                    let fall = Fire { cast: falling, caster: f.caster, from: above, dir: (target - above).normalize_or(Vec2::NEG_Y), reach: height, pace: 1.0, gun: false };
                    spawn_spell(&mut commands, &fall, speed, 6.0, 0, ORB_FALL, halo.clone());
                }
            }
            &Carrier::Beam { range, width } => {
                // (Not through its caster's side: the player's rays pass villagers.)
                let side = teams.get(f.caster).ok().copied();
                let ours = |e: Entity| teams.get(e).ok().zip(side).is_some_and(|(t, me)| t.allied(me));
                // (As far as a ward, if there's one in its way.)
                let met = if f.gun { None } else { wards.crossed(f.from, f.from + f.dir * range, f.caster, side, &teams) };
                let whole = range;
                let range = met.map_or(range, |(_, at)| at.distance(f.from));
                // (Its parts, or its picture: a head drawn above its box,
                // as a bolt finds it: `fly`.)
                // (Light turns: off mirrors, through what's clear.)
                let (mut path, hit, dir) = if beam::is_light(&cast) {
                    beam::trace_light(&sim.world, bodies.iter().filter(|(e, ..)| !ours(*e)).map(|(e, k, ..)| (e, k.body.pos, k.body.half)), f.caster, f.from, f.dir, range, |e, p| touched(&parts, &pictures, &bodies, e, p))
                } else {
                    let (tip, hit) = beam::trace(&sim.world, bodies.iter().filter(|(e, ..)| !ours(*e)).map(|(e, k, ..)| (e, k.body.pos, k.body.half)), f.caster, f.from, f.dir, range, |e, p| touched(&parts, &pictures, &bodies, e, p));
                    (vec![f.from, tip], hit, f.dir)
                };
                let length = |path: &[Vec2]| path.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>();
                let mut tip = *path.last().unwrap_or(&f.from);
                let met = met.filter(|(_, at)| hit.is_none() && at.distance(tip) < 2.5);
                let tick = sim.world.tick();
                let mut rng = Rng::seeded(&[tick, f.caster.to_bits(), 0xBEA3]);
                let mut unit = || rng.next_u32() as f32 / u32::MAX as f32;
                // Held: it gathers at the staff a moment first (motes drawn
                // in, nothing landing), and a player's focuses on one spot.
                let held = beams.held(f.caster, tip, tick, players.contains(f.caster));
                let (age, focus) = held;
                let lands = met.is_none() && (length(&path) < range - 1.0 || hit.is_some());
                let beam_sfx = match cast.harm {
                    crate::creatures::Harm::Fire => "beam_fire",
                    crate::creatures::Harm::Frost => "beam_frost",
                    _ => "beam_radiant",
                };
                if age < beam::WINDUP {
                    let k = (age / beam::WINDUP).clamp(0.0, 1.0);
                    sounds.write(crate::sound::PlaySound::at(beam_sfx, f.from).volume(0.32 + 0.3 * k).pitch(0.76 + 0.16 * k));
                    beams.add(&cast, f.caster, path, width, tick, held, false);
                    for _ in 0..3 {
                        let out = Vec2::from_angle(unit() * std::f32::consts::TAU) * (7.0 + 9.0 * unit());
                        sparks.emit(&beam::mote(cast.color, 150.0, 0.1), 1, f.from + out, -out, Vec2::ZERO);
                    }
                    continue;
                }
                sounds.write(crate::sound::PlaySound::at(beam_sfx, f.from.lerp(tip, 0.35)).volume(0.62 + 0.35 * focus).pitch(0.94 + 0.28 * focus));
                let strong = (focus > 0.0).then(|| beam::focused(&cast, focus));
                let carried = strong.as_ref().unwrap_or(&cast);
                // A fire ray lights the trees it passes in front of.
                if cast.payloads.iter().any(|p| matches!(p, Payload::Ignite { .. })) {
                    ignite_behind(&mut sim.world, f.from, f.dir, tip.distance(f.from));
                }
                if lands {
                    for e in &cast.bursts {
                        sparks.emit(e, (e.count * (1.0 + 2.0 * focus)) as usize, tip, -dir, Vec2::ZERO);
                    }
                    // (What eats, throws what it ate back up itself, to the
                    // staff.)
                    if cast.payloads.iter().any(|p| matches!(p, Payload::Vaporise { .. })) && hit.is_none() {
                        let back = path[path.len().saturating_sub(2)].distance(tip);
                        for _ in 0..2 + (3.0 * focus) as usize {
                            sparks.emit(&beam::mote(cast.color, 520.0, back / 400.0), 1, tip + dir.perp() * (unit() - 0.5) * width, -dir, Vec2::ZERO);
                        }
                    }
                    land(&mut commands, &mut sim.world, &coatings, &mut bodies, carried, tip, hit, dir, false, true, &mut booms, &drinkers);
                    // At full focus it's through the body it's on, into the
                    // next (two more at most), and it shakes the ground.
                    if focus >= 1.0 {
                        trauma.0 = trauma.0.max(0.12);
                        let mut through: Vec<Entity> = hit.into_iter().collect();
                        while !through.is_empty() && through.len() < 3 {
                            let left = range - length(&path);
                            let (next, more) = beam::trace(&sim.world, bodies.iter().filter(|(e, ..)| !ours(*e) && !through.contains(e)).map(|(e, k, ..)| (e, k.body.pos, k.body.half)), f.caster, tip, dir, left, |e, p| touched(&parts, &pictures, &bodies, e, p));
                            let went = next.distance(tip);
                            tip = next;
                            if let Some(end) = path.last_mut() {
                                *end = tip;
                            }
                            if went < left - 0.5 || more.is_some() {
                                land(&mut commands, &mut sim.world, &coatings, &mut bodies, carried, tip, more, dir, false, true, &mut booms, &drinkers);
                            }
                            match more {
                                Some(e) => through.push(e),
                                None => break,
                            }
                        }
                    }
                }
                // Off a ward: back along its own way, onto whoever's holding
                // it (or what they've got behind).
                if let Some((who, at)) = met {
                    let aim = bodies.get(f.caster).map_or(f.from, |(_, k, ..)| k.body.pos + Vec2::Y * k.body.half.y * 0.35);
                    let way = (aim - at).normalize_or(-f.dir);
                    let theirs = teams.get(who).ok().copied();
                    let (end, struck) = beam::trace(&sim.world, bodies.iter().filter(|(e, ..)| !teams.get(*e).ok().zip(theirs).is_some_and(|(t, me)| t.allied(me))).map(|(e, k, ..)| (e, k.body.pos, k.body.half)), who, at, way, whole, |e, p| touched(&parts, &pictures, &bodies, e, p));
                    path.push(end);
                    wards.met.push(ward::Met { who, at, color: cast.color, steady: true });
                    for e in &cast.bursts {
                        sparks.emit(e, e.count as usize, at, way, Vec2::ZERO);
                        sparks.emit(e, e.count as usize, end, -way, Vec2::ZERO);
                    }
                    if let Some(e) = struck {
                        let tick: f32 = cast.payloads.iter().map(|p| if let Payload::Damage(d) = p { *d } else { 0.0 }).sum();
                        let lump = wards.owe(tick.max(0.3));
                        if lump > 0.0 && let Ok((_, mut k, mut h, _)) = bodies.get_mut(e) {
                            let dealt = h.harm(lump, cast.harm);
                            crate::creatures::body::hurt::spell(&mut commands, e, &h, lump, dealt, cast.harm, end, way, false);
                            let k = &mut *k;
                            k.loco.knock(&mut k.body, (way + Vec2::Y * 0.5).normalize() * 90.0, 0.12);
                        }
                    }
                }
                // Sparks along it.
                let len = length(&path);
                for e in &cast.trails {
                    let n = e.count * len * (1.0 + focus);
                    let whole = n as usize + (unit() < n.fract()) as usize;
                    for _ in 0..whole {
                        let at = beam::along(&path, len * unit());
                        let side = if unit() < 0.5 { 1.0 } else { -1.0 };
                        sparks.emit(e, 1, at, f.dir.perp() * side, Vec2::ZERO);
                    }
                }
                beams.add(&cast, f.caster, path, width, tick, held, lands);
            }
            // (Its hurt is the sim's: `elements::zapped`.)
            &Carrier::Lightning { range, targets } => {
                let mut ends = lightning_targets(&bodies, &f, range, targets as usize);
                if ends.is_empty() {
                    ends.push((f.from + f.dir * f.reach.clamp(18.0, range), None));
                }
                let side = teams.get(f.caster).ok().copied();
                for (to, target) in ends {
                    // (Into a ward, and out of it again at whoever called it.)
                    if let Some((who, at)) = wards.crossed(f.from, to, f.caster, side, &teams) {
                        let me = bodies.get(f.caster).map_or(f.from, |(_, k, ..)| k.body.pos);
                        sim.world.zap(CellPos::from_world(f.from.x, f.from.y), CellPos::from_world(at.x, at.y));
                        sim.world.zap(CellPos::from_world(at.x, at.y), CellPos::from_world(me.x, me.y));
                        wards.met.push(ward::Met { who, at, color: cast.color, steady: false });
                        for e in &cast.bursts {
                            sparks.emit(e, e.count as usize, at, -f.dir, Vec2::ZERO);
                        }
                        continue;
                    }
                    let end = sim.world.zap(CellPos::from_world(f.from.x, f.from.y), CellPos::from_world(to.x, to.y));
                    let at = Vec2::new(end.x as f32 + 0.5, end.y as f32 + 0.5);
                    // (Walled off: it hit the wall, not them.)
                    let hit = target.filter(|_| at.distance(to) < 6.0);
                    let dir = (to - f.from).normalize_or(f.dir);
                    for e in &cast.bursts {
                        sparks.emit(e, e.count as usize, at, -dir, Vec2::ZERO);
                    }
                    land(&mut commands, &mut sim.world, &coatings, &mut bodies, &cast, at, hit, dir, false, false, &mut booms, &drinkers);
                    if let Some(then) = &cast.then {
                        firing.0.push(Fire { cast: then.clone(), caster: f.caster, from: at - dir * 3.0, dir, reach: TRIGGERED_REACH, pace: 1.0, gun: false });
                    }
                }
            }
        }
    }
    blasts.write_batch(booms);
}


/// Whether a ray at `p` is on a body past its box: one of its parts, or
/// its picture.
fn touched(parts: &Query<&crate::creatures::body::parts::Parts>, pictures: &Query<&crate::creatures::body::animation::Animator>, bodies: &Bodies, e: Entity, p: Vec2) -> bool {
    parts.get(e).is_ok_and(|pp| pp.touch(p, 1.0).is_some()) || pictures.get(e).is_ok_and(|a| bodies.get(e).is_ok_and(|(_, k, ..)| crate::creatures::body::animation::on_picture(a, k, p)))
}

fn spawn_spell(commands: &mut Commands, f: &Fire, speed: f32, life: f32, bounces: u8, fall: f32, halo: Option<Handle<Image>>) {
    let c = &f.cast;
    let vel = f.dir * speed * c.speed_scale() * f.pace;
    let (r, g, b) = c.color;
    let color = [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0];
    let (size, glow) = if matches!(c.carrier, Carrier::Orb { .. }) { (Vec2::splat(7.5), 2.4) } else { (Vec2::new(6.0, 2.25), 1.4) };
    // A hot, pale core in a soft halo of its colour.
    let core = Color::srgb(0.5 + color[0] * 0.5, 0.5 + color[1] * 0.5, 0.5 + color[2] * 0.5);
    let mut spell = commands.spawn((
        Name::new("Spell"),
        Spell {
            cast: c.clone(),
            caster: f.caster,
            from: f.from,
            pos: f.from,
            prev: f.from,
            vel,
            age: 0.0,
            life,
            bounces,
            fall: fall + c.gravity(),
            wet: false,
            skips: if matches!(c.carrier, Carrier::Orb { .. }) { ORB_SKIPS } else { 0 },
            held: false,
            slow: 1.0,
            back: false,
            gun: f.gun,
            seeking: true,
            closest: f32::MAX,
        },
        LightSource { color: color.map(|x| x * glow), flicker: 0.15 },
        Sprite::from_color(core, size),
        Transform::from_translation(f.from.extend(12.5)).with_rotation(Quat::from_rotation_z(vel.to_angle())),
    ));
    if let Some(halo) = halo {
        let across = size.max_element() * 3.5;
        spell.with_child((
            Sprite { image: halo, color: Color::srgba(color[0], color[1], color[2], 0.6), custom_size: Some(Vec2::splat(across)), ..default() },
            Transform::from_xyz(0.0, 0.0, -0.1),
        ));
    }
}

/// Spray a stream's cells, from a little ahead of the wand: flames that
/// become real fire where they stop (rising, flickering, lighting what they
/// touch), and one in six the burning material (a little lingers; more
/// floods back under the caster's feet).
#[allow(clippy::too_many_arguments)]
fn stream(world: &mut World, f: &Fire, material: &str, rate: u32, speed: f32, spread: f32, burning: bool, life: f32) {
    let mats = world.materials().clone();
    let Some(m) = mats.id(material) else { return };
    let fire = mats.fire();
    let mut rng = Rng::seeded(&[world.tick(), f.from.x.to_bits() as u64, f.from.y.to_bits() as u64]);
    let unit = |rng: &mut Rng| rng.next_u32() as f32 / u32::MAX as f32;
    let at = f.from + f.dir * STREAM_AHEAD;
    for i in 0..rate {
        let a = (unit(&mut rng) - 0.5) * 2.0 * spread;
        let v = Vec2::from_angle(a).rotate(f.dir) * speed * (0.75 + 0.5 * unit(&mut rng)) / TICK_HZ as f32;
        let p = if burning && i % 6 != 5 && fire != MaterialId::AIR {
            let flame = mats.spawn(fire, &mut rng);
            // (Its life: `life` seconds, give or take a third.)
            let ticks = (life * TICK_HZ as f32 * (0.67 + 0.66 * unit(&mut rng))) as u16;
            Particle { gravity: -0.05, ..Particle::new([at.x, at.y], [v.x, v.y], flame, ticks.max(4), Landing::Settle) }
        } else {
            let mut cell = mats.spawn(m, &mut rng);
            if burning {
                cell.flags |= flags::BURNING;
                cell.life = mats.phys(m).burn_time;
            }
            Particle { gravity: 0.35, ..Particle::new([at.x, at.y], [v.x, v.y], cell, 90, Landing::Settle) }
        };
        world.emit(p);
    }
}

/// Up to `n` creatures lightning goes for: within `range`, toward the aim
/// (or near where it points), nearest the line first.
fn lightning_targets(bodies: &Bodies, f: &Fire, range: f32, n: usize) -> Vec<(Vec2, Option<Entity>)> {
    let aim_at = f.from + f.dir * f.reach;
    let mut found: Vec<(f32, Vec2, Entity)> = bodies
        .iter()
        .filter(|(e, ..)| *e != f.caster)
        .filter_map(|(e, k, ..)| {
            let d = k.body.pos - f.from;
            let dist = d.length();
            if dist > range || dist < 1.0 {
                return None;
            }
            let cos = d.dot(f.dir) / dist;
            (cos > LIGHTNING_CONE.cos() || k.body.pos.distance(aim_at) < LIGHTNING_NEAR_AIM).then_some((dist * (2.0 - cos), k.body.pos, e))
        })
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().take(n).map(|(_, p, e)| (p, Some(e))).collect()
}

/// A cast's payloads, where it landed (`hit`: the body it hit).
///
/// `doused`: it met water (or anything that puts fire out) burning: no fire,
/// and its heat flashes the water around it to steam.
///
/// `beam`: a beam's tip, every tick it's held (it hurts without throwing).
/// Blasts that leave the cells be (a nova) go in `booms`.
#[allow(clippy::too_many_arguments)]
/// (True: it was drunk, and that's all it did.)
fn land(commands: &mut Commands, world: &mut World, coatings: &Coatings, bodies: &mut Bodies, cast: &Cast, at: Vec2, hit: Option<Entity>, dir: Vec2, doused: bool, beam: bool, booms: &mut Vec<crate::fx::Explosion>, drinkers: &Drinkers) -> bool {
    let center = CellPos::from_world(at.x, at.y);
    let mats = world.materials().clone();
    let mut rng = Rng::seeded(&[world.tick(), center.x as u64, center.y as u64, 0x57EA]);
    // (On what drinks it (a glutton, its kind of magic): drunk, nothing
    // else; it takes it on.)
    // (A cloud of miasma is poison, whatever its wand's element.)
    let harm = match &cast.carrier {
        Carrier::Cloud { material, .. } if material == "miasma" => crate::creatures::Harm::Poison,
        _ => cast.harm,
    };
    let drunk = drinkers.0.iter().find(|d| d.harms.contains(&harm) && (hit == Some(d.who) || (at.cmpge(d.lo).all() && at.cmple(d.hi).all()))).map(|d| d.who);
    let landed = Landed { hit: drunk.or(hit), harm };
    commands.queue(move |w: &mut bevy::ecs::world::World| {
        w.write_message(landed);
    });
    if drunk.is_some() {
        return true;
    }
    if cast.payloads.iter().any(|p| matches!(p, Payload::Blast { .. } | Payload::Nova { .. })) {
        let tick = world.tick();
        commands.queue(move |w: &mut bevy::ecs::world::World| w.resource_mut::<ward::Wards>().went_off(at, tick));
    }
    for p in &cast.payloads {
        match p {
            &Payload::Damage(d) => {
                if let Some(e) = hit
                    && let Ok((_, mut k, mut h, ..)) = bodies.get_mut(e)
                {
                    let dealt = h.harm(d, cast.harm);
                    crate::creatures::body::hurt::spell(commands, e, &h, d, dealt, cast.harm, at, dir, beam);
                    if !beam && dealt > 0.0 {
                        let k = &mut *k;
                        k.loco.knock(&mut k.body, (dir + Vec2::new(0.0, 0.5)).normalize() * d * 7.5, 0.2);
                    }
                }
            }
            &Payload::Vaporise { radius, power, hardness } => {
                let gone = world.apply_edit(&WorldEdit::Mine { center, radius, power, max_hardness: hardness, back: false });
                // What it ate goes up in smoke.
                let n: u32 = gone.removed.iter().map(|r| r.1).sum();
                if n > 0
                    && let Some(smoke) = mats.id("smoke")
                {
                    for _ in 0..(n / 3).clamp(1, 30) {
                        let a = rng.next_u32() as f32 / u32::MAX as f32 * std::f32::consts::TAU;
                        let v = Vec2::from_angle(a) * 0.6 - dir * 0.45;
                        world.emit(Particle { gravity: -0.05, ..Particle::new([at.x, at.y], [v.x, v.y], mats.spawn(smoke, &mut rng), 30, Landing::Settle) });
                    }
                }
            }
            &Payload::Nova { radius, power } => booms.push(crate::fx::Explosion { at, radius, power }),
            // (Void: `fly` hands these to `void::act`.)
            Payload::Blink | Payload::Swap | Payload::Stasis { .. } => {}
            Payload::Arc => {
                let back = at - dir * 9.0;
                world.apply_edit(&WorldEdit::Zap { from: CellPos::from_world(back.x, back.y), to: center });
            }
            &Payload::Knock(power) => {
                if let Some(e) = hit
                    && let Ok((_, mut k, ..)) = bodies.get_mut(e)
                {
                    let k = &mut *k;
                    k.loco.knock(&mut k.body, (dir + Vec2::new(0.0, 0.35)).normalize() * power, 0.25);
                }
            }
            &Payload::Shatter { radius, hardness } => {
                // (Not a body it hit: the ground.)
                if hit.is_none() {
                    let back = at - dir * 9.0;
                    world.apply_edit(&WorldEdit::Shatter { center, from: CellPos::from_world(back.x, back.y), radius, max_hardness: hardness });
                }
            }
            &Payload::Blast { radius, power } => {
                world.apply_edit(&WorldEdit::Explode { center, radius, power });
            }
            &Payload::Heat { radius, amount } => {
                world.apply_edit(&WorldEdit::Heat { center, radius, amount });
                // Frost chills what it hits, and what's caught in it (not
                // the ice it leaves: that's only slippery), and bites a
                // little (frost, as its kind takes it).
                if amount < 0 {
                    let cold = (-amount as f32 / 150.0).clamp(0.3, 1.0);
                    for (e, k, mut h, _) in bodies.iter_mut() {
                        let near = (k.body.pos.distance(at) - k.body.half.max_element()).max(0.0) <= radius as f32;
                        if Some(e) == hit || near {
                            crate::creatures::body::elements::chill(commands, e, &h.nature, None, cold, FROST_CHILL);
                            if cold >= 0.35 {
                                commands.entity(e).remove::<crate::creatures::body::elements::Burning>();
                            }
                            let dealt = h.harm(FROST_BITE * cold, cast.harm);
                            // The direct payload already showed this target's impact.
                            if Some(e) != hit || !cast.payloads.iter().any(|p| matches!(p, Payload::Damage(_))) {
                                crate::creatures::body::hurt::spell(commands, e, &h, FROST_BITE * cold, dealt, cast.harm, k.body.pos, (k.body.pos - at).normalize_or(dir), beam);
                            }
                        }
                    }
                }
                // Hot into water: it flashes to steam. Cold: the water it
                // lands on or beside freezes (an ice patch to stand on).
                let r = radius + if amount < 0 { 5 } else { 0 };
                for dy in -r..=r {
                    for dx in -r..=r {
                        if dx * dx + dy * dy > r * r {
                            continue;
                        }
                        let q = CellPos::new(center.x + dx, center.y + dy);
                        let Some(c) = world.get(q) else { continue };
                        let ph = mats.phys(c.material);
                        if ph.kind != Kind::Liquid {
                            continue;
                        }
                        if amount < 0 && ph.below_into != MaterialId::AIR {
                            world.set(q, mats.spawn(ph.below_into, &mut rng));
                        } else if amount > 0 && doused && ph.above_into != MaterialId::AIR && rng.coin() {
                            let mut vapour = mats.spawn(ph.above_into, &mut rng);
                            vapour.heat = vapour.heat.max(amount / 3);
                            world.set(q, vapour);
                        }
                    }
                }
            }
            // (Doused, it lights nothing.)
            Payload::Ignite { .. } if doused => {}
            &Payload::Ignite { radius } => {
                world.apply_edit(&WorldEdit::Ignite { center, radius });
                for (e, k, h, coated) in bodies.iter() {
                    if k.body.pos.distance(at) < radius as f32 + k.body.half.max_element() {
                        catch_fire(commands, e, &h, coated, coatings, 0.8);
                    }
                }
            }
            Payload::Matter { material, cells } => {
                if let Some(m) = world.materials().id(material) {
                    world.splash([at.x, at.y], m, *cells as usize, 1.8);
                }
            }
        }
    }
    false
}

/// Spells fly through open cells and liquids a cell at a time, and land on
/// the first solid or body (an orb bounces off its first solids), or where
/// they are when their time is up.
#[allow(clippy::too_many_arguments)]
fn fly(
    mut commands: Commands,
    mut sim: ResMut<SimWorld>,
    coatings: Res<Coatings>,
    mut firing: ResMut<Firing>,
    mut spells: Query<(Entity, &mut Spell)>,
    mut bodies: Bodies,
    mut sparks: ResMut<Sparks>,
    mut blasts: MessageWriter<crate::fx::Explosion>,
    mut acts: ResMut<void::Acts>,
    parts: Query<&crate::creatures::body::parts::Parts>,
    teams: Query<&crate::creatures::Team>,
    (drinkers, mut wards): (Res<Drinkers>, ResMut<ward::Wards>),
    pictures: Query<&crate::creatures::body::animation::Animator>,
    mut tints: ResMut<crate::fx::FlashTints>,
    cursor: Res<crate::camera::CursorWorld>,
    (mut murks, mut caves): (ResMut<crate::murk::Murks>, ResMut<crate::cave_murk::CaveMurks>),
) {
    let mut booms = Vec::new();
    let mut landed = Vec::new();
    let mut trail = Vec::new();
    let mut shed = Vec::new();
    // Where spells met a liquid: splash so many cells of it up (and hiss
    // steam, if it doused fire).
    let mut surface: Vec<(Vec2, usize, bool)> = Vec::new();
    let mut quench: Vec<(CellPos, i32, i16)> = Vec::new();
    {
        let world = &sim.world;
        let mats = world.materials();
        let solid = |p: Vec2| world.get(CellPos::from_world(p.x, p.y)).is_none_or(|c| matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder));
        let liquid = |p: Vec2| world.get(CellPos::from_world(p.x, p.y)).filter(|c| mats.phys(c.material).kind == Kind::Liquid);
        for (e, mut s) in &mut spells {
            let s = &mut *s;
            s.prev = s.pos;
            if s.held {
                continue;
            }
            let dt = DT * s.slow;
            s.age += dt;
            // A homing one turns toward what it's after: the nearest body
            // ahead of it not on its caster's side (a missile salvo onto
            // the player).
            if let Some(rate) = s.cast.homing() {
                let side = teams.get(s.caster).ok().copied();
                let ahead = s.vel.normalize_or(Vec2::X);
                let quarry = bodies
                    .iter()
                    .filter(|(b, ..)| *b != s.caster && !teams.get(*b).ok().zip(side).is_some_and(|(t, me)| t.allied(me)))
                    .map(|(_, k, ..)| k.body.pos)
                    .filter(|p| p.distance(s.pos) < 320.0 && (*p - s.pos).normalize_or_zero().dot(ahead) > -0.2)
                    .min_by(|a, b| a.distance(s.pos).total_cmp(&b.distance(s.pos)));
                if let Some(q) = quarry {
                    let want = (q - s.pos).to_angle();
                    let now = s.vel.to_angle();
                    let d = (want - now + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
                    // (Turning harder the longer it flies: up and wide off
                    // the launch, then biting in, not circling.)
                    let most = rate.to_radians() * (0.4 + 1.2 * s.age).min(2.5) * dt;
                    s.vel = Vec2::from_angle(now + d.clamp(-most, most)) * s.vel.length();
                }
            }
            // One that steers for the cursor (a comet rocket): toward where
            // it is now (behind it too: it comes round), turning so fast at
            // most, till it gets there or goes past it; then on straight,
            // never back.
            if let (Some(rate), Some(aim), true) = (s.cast.seeks_cursor(), cursor.0, s.seeking) {
                let to = aim - s.pos;
                let d = to.length();
                // (There; or it came close and it's behind it now: past.)
                let past = s.closest < SEEK_PASS && to.dot(s.vel) < 0.0;
                s.closest = s.closest.min(d);
                if d < SEEK_THERE || past {
                    s.seeking = false;
                } else {
                    let now = s.vel.to_angle();
                    let d = (to.to_angle() - now + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
                    let most = rate.to_radians() * dt;
                    s.vel = Vec2::from_angle(now + d.clamp(-most, most)) * s.vel.length();
                }
            }
            // (A breath's shards slow as they go, and billow.)
            let drag = s.cast.drag();
            if drag > 0.0 {
                s.vel *= (1.0 - drag * dt).max(0.0);
            }
            s.vel.y -= GRAVITY * s.fall * sim.world.gravity(s.pos.y) * dt;
            let travel = s.vel * dt;
            let steps = travel.length().ceil().max(1.0) as i32;
            let step = travel / steps as f32;
            let mut end: Option<(Option<Entity>, Vec2)> = None;
            let mut doused = false;
            for i in 0..steps {
                let next = s.pos + step;
                // Into a ward: back at whoever cast it, and not theirs now.
                if !s.gun
                    && let Some((who, at)) = wards.crossed(s.pos, next, s.caster, teams.get(s.caster).ok().copied(), &teams)
                {
                    let from = bodies.get(s.caster).ok().map(|(_, k, ..)| k.body.pos);
                    s.vel = ward::back(s.vel, s.fall != 0.0, at, from);
                    if !ward::personal(&s.cast) {
                        s.caster = who;
                    }
                    s.cast = ward::turned(&s.cast);
                    (s.back, s.seeking, s.age, s.from) = (true, false, 0.0, s.pos);
                    wards.met.push(ward::Met { who, at, color: s.cast.color, steady: false });
                    break;
                }
                if solid(next) {
                    let n = Vec2::new(
                        if solid(Vec2::new(next.x, s.pos.y)) { -step.x.signum() } else { 0.0 },
                        if solid(Vec2::new(s.pos.x, next.y)) { -step.y.signum() } else { 0.0 },
                    );
                    let n = if n == Vec2::ZERO { -step.normalize_or_zero() } else { n.normalize() };
                    if s.bounces > 0 {
                        s.bounces -= 1;
                        s.back = true;
                        if let Some((material, cells, burning)) = s.cast.shed() {
                            shed.push((s.pos, material.to_string(), cells, burning));
                        }
                        s.vel = (s.vel - 2.0 * s.vel.dot(n) * n) * 0.7;
                        break;
                    }
                    end = Some((None, n));
                    break;
                }
                // Meeting a liquid's surface.
                match (liquid(next), s.wet) {
                    (Some(c), false) => {
                        let oil = mats.phys(c.material).flammability > 0;
                        let fiery = s.cast.fiery();
                        let douses = fiery && !oil;
                        // A fast orb coming in shallow skips off it, like a
                        // stone (steaming, if it's burning).
                        // (Fire meeting oil lights it instead.)
                        if s.skips > 0 && !(fiery && oil) && s.vel.y < 0.0 && s.vel.y.abs() < s.vel.x.abs() * SKIP_SLOPE && s.vel.length() > SKIP_SPEED {
                            s.skips -= 1;
                            debug!("spell skipped off a liquid at {next:?}");
                            s.vel = Vec2::new(s.vel.x * 0.85, s.vel.y.abs() * 0.5);
                            surface.push((next, 23, douses));
                            break;
                        }
                        // Fire into water is doused: it goes off at the
                        // surface in a burst of steam. Fire onto oil lights
                        // it; cold freezes it: both at the surface.
                        if fiery || s.cast.frosty() {
                            debug!("spell met a liquid at {next:?}: doused {douses}, oil {oil}");
                            doused = douses;
                            if douses {
                                surface.push((next, 36, true));
                            }
                            end = Some((None, Vec2::Y));
                            break;
                        }
                        // Anything else plunges in.
                        s.wet = true;
                        surface.push((next, 14, false));
                    }
                    (None, true) => s.wet = false,
                    _ => {}
                }
                // Through a liquid each cell slows it (a bolt dies within
                // ~20 cells), unless it's at home there.
                if s.wet && !s.cast.waterborne() {
                    s.vel *= WET_STEP;
                }
                s.pos = next;
                for e in &s.cast.trails {
                    sparks.trail(e, 1.0, s.pos, -s.vel, s.vel * 0.15);
                }
                // (And a streak of its colour behind it, whatever it is.)
                if s.pos.distance(s.from) > MUZZLE {
                    sparks.trail(&streak(s.cast.color), 1.0, s.pos, -s.vel, Vec2::ZERO);
                }
                let (caster, age) = (s.caster, if s.back { SELF_SAFE + 1.0 } else { s.age });
                // (Its body, one of its parts (a leg, a segment), or its
                // picture (a head drawn above its box: a bolt through a
                // zombie's head flew by it). Its caster's side it passes
                // through: a necromancer's skulls go by its zombies, the
                // player's bolts by villagers.)
                let side = teams.get(caster).ok().copied();
                let inside = |b: Entity, k: &Kinematics| {
                    ((next - k.body.pos).abs() - k.body.half).max_element() < 1.5 || parts.get(b).is_ok_and(|p| p.touch(next, 1.0).is_some()) || pictures.get(b).is_ok_and(|a| crate::creatures::body::animation::on_picture(a, k, next))
                };
                let ours = |b: Entity| b != caster && teams.get(b).ok().zip(side).is_some_and(|(t, me)| t.allied(me));
                let spares = s.cast.spares();
                if let Some((hit, ..)) = bodies.iter().find(|(b, k, ..)| (*b != caster || (age > SELF_SAFE && !spares)) && !ours(*b) && inside(*b, k)) {
                    end = Some((Some(hit), Vec2::ZERO));
                    break;
                }
                // (Into a murk's thick, or its heart: it stops there, and the
                // murk has what it does: `murk::take`.)
                let (space, cave) = (murks.thick(next), caves.thick(next));
                if space || cave {
                    let damage = s.cast.payloads.iter().map(|p| if let &Payload::Damage(d) = p { d } else { 0.0 }).sum();
                    let blast = s.cast.payloads.iter().map(|p| match *p { Payload::Blast { radius, .. } => radius as f32, Payload::Nova { radius, .. } => radius as f32, _ => 0.0 }).fold(0.0, f32::max);
                    let hit = crate::murk::MurkHit { at: next, dir: s.vel.normalize_or(Vec2::X), damage, blast, shown: true };
                    if space {
                        murks.struck(hit);
                    } else {
                        caves.struck(hit);
                    }
                    end = Some((None, Vec2::ZERO));
                    break;
                }
                if let Some((material, burning)) = s.cast.trail()
                    && (i + world.tick() as i32) % 2 == 0
                {
                    trail.push((s.pos, material.to_string(), burning));
                }
                // Frost projectiles (like Rimebreath's frost_breath) actively
                // quench flames and burning background wooden walls they billow
                // across in flight rather than passing straight over them!
                if s.cast.frosty() && i % 4 == 0 {
                    let cp = CellPos::from_world(s.pos.x, s.pos.y);
                    let fg_fire = world.get(cp).is_some_and(|c| !c.is_air() && (mats.phys(c.material).kind == Kind::Fire || c.flags & flags::BURNING != 0));
                    let bg_fire = world.get_bg(cp).is_some_and(|b| !b.is_air() && b.flags & flags::BURNING != 0);
                    if fg_fire || bg_fire {
                        let (r, amt) = s.cast.payloads.iter().find_map(|p| match *p {
                            Payload::Heat { radius, amount } if amount < 0 => Some((radius.max(5), amount.min(-80))),
                            _ => None,
                        }).unwrap_or((5, -85));
                        quench.push((cp, r, amt));
                    }
                }
            }
            // In a liquid: burning out fast, fizzling when slow (unless it's
            // at home there).
            if s.wet && !s.cast.waterborne() {
                s.age += dt * WET_AGE;
                if end.is_none() && s.vel.length() < FIZZLE {
                    end = Some((None, Vec2::ZERO));
                }
            }
            if end.is_none() && s.age >= s.life {
                end = Some((None, Vec2::ZERO));
            }
            if let Some((hit, n)) = end {
                landed.push((e, s.cast.clone(), s.caster, s.pos, hit, s.vel.normalize_or(Vec2::X), n, doused));
            }
        }
    }
    let world = &mut sim.world;
    let mats = world.materials().clone();
    let mut rng = Rng::seeded(&[world.tick(), 0x7A11]);
    for (at, material, burning) in trail {
        let Some(m) = mats.id(&material) else { continue };
        let mut cell = mats.spawn(m, &mut rng);
        if burning {
            cell.flags |= flags::BURNING;
            cell.life = mats.phys(m).burn_time;
        }
        let vel = [(rng.next_u8() as f32 / 255.0 - 0.5) * 0.45, 0.15 + rng.next_u8() as f32 / 255.0 * 0.3];
        world.emit(Particle { gravity: -0.1, ..Particle::new([at.x, at.y], vel, cell, 10 + rng.next_u8() as u16 / 32, Landing::Ember) });
    }
    for (at, material, cells, burning) in shed {
        let Some(m) = mats.id(&material) else { continue };
        for _ in 0..cells {
            let mut cell = mats.spawn(m, &mut rng);
            if burning {
                cell.flags |= flags::BURNING;
                cell.life = mats.phys(m).burn_time;
            }
            let a = rng.next_u32() as f32 / u32::MAX as f32 * std::f32::consts::PI;
            let s = 0.6 + rng.next_u8() as f32 / 255.0 * 1.2;
            world.emit(Particle::new([at.x, at.y], [a.cos() * s, a.sin() * s], cell, 90, Landing::Settle));
        }
    }
    for (at, n, steam) in surface {
        splash_surface(world, at, n, &mut rng);
        if steam {
            sparks.emit(&HISS, HISS.count as usize, at + Vec2::Y * 3.0, Vec2::Y, Vec2::ZERO);
        }
    }
    for (cp, r, amt) in quench {
        world.apply_edit(&WorldEdit::Heat { center: cp, radius: r, amount: amt });
        sparks.emit(&HISS, 3, Vec2::new(cp.x as f32 + 0.5, cp.y as f32 + 0.5), Vec2::Y, Vec2::ZERO);
    }
    for (e, cast, caster, at, hit, dir, n, doused) in landed {
        commands.entity(e).despawn();
        debug!("spell landed at {at:?} (hit {hit:?}, doused {doused})");
        // Off the surface it hit, or back the way it came.
        let off = if n == Vec2::ZERO { -dir } else { n };
        // (Doused, its fire bursts are steam instead.)
        if !doused {
            for b in &cast.bursts {
                sparks.emit(b, b.count as usize, at, off, Vec2::ZERO);
            }
            // (And a ring of its colour popping out from where it hit.)
            let pop = pop(cast.color);
            sparks.emit(&pop, pop.count as usize, at, off, Vec2::ZERO);
        }
        // (A blast not of fire flashes its own colour: `fx::FlashTints`.)
        if !cast.fiery() && cast.payloads.iter().any(|p| matches!(p, Payload::Blast { .. })) {
            let (r, g, b) = cast.color;
            tints.0.push((at, [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0], 0.0));
        }
        if land(&mut commands, world, &coatings, &mut bodies, &cast, at, hit, dir, doused, false, &mut booms, &drinkers) {
            continue;
        }
        // Void: carried out after (`void::act`).
        for p in &cast.payloads {
            match *p {
                Payload::Blink => acts.0.push(void::Act::Blink { caster, at, dir }),
                Payload::Swap => {
                    if let Some(with) = hit.filter(|&h| h != caster) {
                        acts.0.push(void::Act::Swap { caster, with });
                    }
                }
                Payload::Stasis { radius, secs } => acts.0.push(void::Act::Stasis { at, radius, secs }),
                _ => {}
            }
        }
        if let Some(then) = &cast.then {
            let dir = if n == Vec2::ZERO { dir } else { dir - 2.0 * dir.dot(n) * n };
            // (From just off what it hit: from in it, what it fires lands at once.)
            firing.0.push(Fire { cast: then.clone(), caster, from: at + off * 3.0, dir, reach: TRIGGERED_REACH, pace: 1.0, gun: false });
        }
    }
    blasts.write_batch(booms);
}

/// A forced storm's reach either side of a called lightning bolt (cells).
const STORM_RADIUS: i32 = 72;

/// Open sky over `at`: nothing solid for `height` cells up (or up to where
/// the world isn't loaded: the sky).
fn open_sky(world: &World, at: Vec2, height: f32) -> bool {
    let mats = world.materials();
    let (x, y0) = (at.x.floor() as i32, at.y.floor() as i32 + 1);
    (y0..y0 + height as i32).all(|y| world.get(CellPos::new(x, y)).is_none_or(|c| !matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder)))
}

/// A called spell's cloud, gathering (visual).
static CALL_CLOUD: std::sync::LazyLock<runes::Emitter> = std::sync::LazyLock::new(|| runes::Emitter {
    count: 40.0,
    life: (0.6, 1.4),
    colors: vec![(120, 124, 140), (80, 84, 100), (50, 52, 64)],
    speed: 45.0,
    spread: std::f32::consts::PI,
    gravity: 0.0,
    drag: 1.5,
    size: 3.0,
    jitter: 0.0,
    glow: false,
});

/// How far ahead of where a cast starts (the arm) the wand's tip is (cells).
const MUZZLE: f32 = 18.0;

/// A shot leaving the wand: a jet of sparks ahead, and a puff round it.
fn flash(color: (u8, u8, u8)) -> (runes::Emitter, runes::Emitter) {
    let jet = runes::Emitter { count: 9.0, life: (0.05, 0.16), colors: vec![(255, 255, 255), color], speed: 260.0, spread: 0.4, gravity: 0.0, drag: 7.0, size: 1.2, jitter: 0.0, glow: true };
    let puff = runes::Emitter { count: 7.0, life: (0.08, 0.2), colors: vec![(255, 255, 255), color], speed: 70.0, spread: std::f32::consts::PI, gravity: 0.0, drag: 6.0, size: 1.6, jitter: 0.0, glow: true };
    (jet, puff)
}

/// What a bolt leaves behind it as it flies: a streak, a mote a cell.
fn streak(color: (u8, u8, u8)) -> runes::Emitter {
    let (r, g, b) = color;
    let dim = (r / 3, g / 3, b / 3);
    runes::Emitter { count: 1.2, life: (0.09, 0.2), colors: vec![(255, 255, 255), color, dim], speed: 5.0, spread: std::f32::consts::PI, gravity: 0.0, drag: 0.0, size: 1.5, jitter: 0.0, glow: true }
}

/// Where a spell lands: a ring popping out, all round.
fn pop(color: (u8, u8, u8)) -> runes::Emitter {
    runes::Emitter { count: 20.0, life: (0.1, 0.2), colors: vec![(255, 255, 255), color], speed: 170.0, spread: std::f32::consts::PI, gravity: 0.0, drag: 7.0, size: 1.3, jitter: 0.0, glow: true }
}

/// A called spell with no sky to come from: a puff from the hand (visual).
static FIZZLE_PUFF: std::sync::LazyLock<runes::Emitter> = std::sync::LazyLock::new(|| runes::Emitter {
    count: 10.0,
    life: (0.2, 0.5),
    colors: vec![(200, 200, 210), (120, 120, 130)],
    speed: 38.0,
    spread: 1.0,
    gravity: -30.0,
    drag: 3.0,
    size: 1.0,
    jitter: 0.0,
    glow: false,
});

/// Throw up to `n` cells of a liquid's surface where a spell met it (real
/// cells: nothing made, nothing lost).
fn splash_surface(world: &mut World, at: Vec2, n: usize, rng: &mut Rng) {
    let mats = world.materials().clone();
    let unit = |rng: &mut Rng| rng.next_u32() as f32 / u32::MAX as f32;
    for _ in 0..n * 2 {
        let q = CellPos::from_world(at.x + (unit(rng) - 0.5) * 9.0, at.y - unit(rng) * 4.5);
        let Some(c) = world.get(q).filter(|c| mats.phys(c.material).kind == Kind::Liquid) else { continue };
        let Some(c) = world.pluck(q).map(|_| c) else { continue };
        let v = [(unit(rng) - 0.5) * 2.4, 1.5 + unit(rng) * 2.4];
        world.emit(Particle::new([q.x as f32 + 0.5, q.y as f32 + 2.25], v, c, 150, Landing::Settle));
    }
}

/// Steam hissing off doused fire (visual).
static HISS: std::sync::LazyLock<runes::Emitter> = std::sync::LazyLock::new(|| runes::Emitter {
    count: 34.0,
    life: (0.5, 1.4),
    colors: vec![(250, 250, 255), (210, 215, 225), (150, 155, 165)],
    speed: 68.0,
    spread: 1.2,
    gravity: -60.0,
    drag: 1.5,
    size: 2.0,
    jitter: 9.0,
    glow: false,
});

/// Draw spells between the last two ticks, pointing where they go.
fn place_spells(time: Res<Time<Fixed>>, mut q: Query<(&Spell, &mut Transform)>) {
    let a = time.overstep_fraction();
    for (s, mut tf) in &mut q {
        let p = s.prev.lerp(s.pos, a);
        tf.translation.x = p.x;
        tf.translation.y = p.y;
        tf.rotation = Quat::from_rotation_z(s.vel.to_angle());
    }
}
