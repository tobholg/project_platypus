//! Creatures (DESIGN §14): the player, enemies, villagers, critters,
//! anything with a body and a brain. Every creature is data, in layers;
//! a few also have code of their own.
//!
//! Where to go to change each:
//! - what a creature *is*: a RON file in `assets/data/creatures/` (`def.rs`)
//! - how it takes *hurt*: its kind's profile (`nature.rs`, `assets/data/kinds.ron`)
//! - its *body*: how it looks and animates, its legs, its wounds and
//!   flashes, what's on it (burning, wet, chilled) (`body/`)
//! - how it *decides*: a brain, registered by name (`brain/`; the player's
//!   is the keyboard, `player.rs`)
//! - its *moves*: the attacks it makes (`moves/`)
//! - code of its *own*, for what data can't say (`custom/`)
//! - how it *moves*: shared by all, `platypus_physics::Locomotion` driven by
//!   `move_creatures` here
//! - where it *appears*: `spawn.rs`

pub mod body;
pub mod brain;
pub mod custom;
pub mod def;
pub mod factions;
pub mod ghosts;
pub mod haunt;
pub mod moves;
pub mod nature;
pub mod player;
pub mod spawn;
pub mod stalk;
pub mod swim;

use bevy::prelude::*;
use platypus_physics::{Body, Grid, Intent, Locomotion, MovementStats, Occupancy, move_and_collide};
use platypus_sim::{CellPos, Kind, World, WorldEdit};
use serde::Deserialize;

use crate::world::{SimWorld, TICK_HZ, TickSet};

pub struct CreaturesPlugin;

impl Plugin for CreaturesPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Landed>()
            .add_message::<body::hurt::Reacted>()
            .add_message::<body::hurt::SpellImpact>()
            .add_message::<Took>()
            .add_message::<AirJumped>()
            .add_message::<Died>()
            .add_message::<Rocketed>()
            .add_plugins((def::CreaturePlugin, brain::BrainPlugin, spawn::SpawnPlugin, body::animation::AnimationPlugin, factions::FactionsPlugin))
            .add_plugins(ghosts::GhostsPlugin)
            .add_plugins((player::PlayerPlugin, brain::ai::AiPlugin, brain::critters::CrittersPlugin, brain::hunter::HunterPlugin, body::legs::LegsPlugin, body::spine::SpinePlugin, swim::SwimPlugin, custom::CustomPlugin, brain::villager::VillagerPlugin, moves::MovesPlugin, brain::way::WayPlugin, body::sight::SightPlugin))
            .add_systems(FixedUpdate, (move_creatures, fall_damage, body::elements::expose, tick_heart_pool, crate::combat::guard, body::hurt::spells, body::hurt::notice, nature::regenerate, tally, crate::observe::observe, body::rise::crush, body::rise::collapse, body::rise::shatter, deaths, body::rise::stand).chain().in_set(TickSet::Bodies))
            .insert_resource(body::elements::Coatings::load())
            .init_resource::<PlayerDeaths>()
            .init_resource::<StableIds>()
            .init_resource::<haunt::Haunts>()
            .add_systems(FixedUpdate, displace_liquid.after(move_creatures).in_set(TickSet::Bodies))
            .add_message::<body::webbed::Wrapped>()
            .add_systems(FixedUpdate, body::webbed::wrap.before(move_creatures).in_set(TickSet::Bodies))
            // What a grab holds stays in its grip.
            .add_systems(FixedUpdate, moves::pin.after(move_creatures).before(deaths).in_set(TickSet::Bodies))
            .add_systems(FixedUpdate, moves::struggle.before(moves::pin).after(move_creatures).in_set(TickSet::Bodies))
            .add_systems(Update, (body::elements::tint, body::elements::blaze, body::elements::reload_coatings, body::hurt::watch, body::hurt::float, body::signs::watch, body::signs::show, invuln_blink.after(body::elements::tint)))
            // Hits as they landed, shown (`hurt`); the badly hurt drip and falter.
            .add_systems(FixedUpdate, (body::hurt::react, body::hurt::finish, body::hurt::wounded).chain().after(crate::combat::Hits))
            // Blows on limbs wear them down and cut them off (`wounds`).
            .add_message::<body::wounds::Cut>()
            .init_resource::<body::wounds::LayerMasks>()
            .add_systems(FixedUpdate, (body::wounds::wound, body::wounds::sever, body::wounds::bleed).chain().after(crate::combat::Hits).before(TickSet::Cells))
            .add_systems(Update, (body::wounds::fade, body::wounds::sit.before(body::animation::animate), body::marks::settle))
            .add_systems(FixedUpdate, body::marks::mark.after(crate::combat::Hits).before(TickSet::Cells))
            .add_systems(FixedUpdate, body::rise::seek.after(brain::BrainSet).before(move_creatures))
            .add_systems(FixedUpdate, (body::elements::struck, body::elements::zapped, blasted, pelted.after(blasted)).after(TickSet::Cells))
            .add_systems(PostUpdate, interpolate.before(TransformSystems::Propagate))
            .add_systems(Update, (body::rise::assemble, body::rise::tint_waking))
            .add_systems(PreUpdate, dormancy)
            .add_systems(Update, body::tumble::spin.before(body::animation::animate))
            .add_systems(Update, body::animation::hug.before(body::animation::animate))
            .add_systems(Update, haunt::haunt.before(crate::camera::follow))
            .add_systems(FixedUpdate, voices.in_set(TickSet::Bodies))
            .add_systems(FixedUpdate, (spurts, bearings, stalk::stalk).chain().after(brain::BrainSet).before(move_creatures))
            // Soft elastic body separation (prevents enemies stacking on top of
            // the player or each other; dash-through & jumping over stay completely free!).
            .add_systems(FixedUpdate, separate_creatures.after(move_creatures).before(deaths).in_set(TickSet::Bodies))
            // A slime holds its goo round it.
            .add_systems(FixedUpdate, body::goo::hold.after(move_creatures).before(deaths).in_set(TickSet::Bodies))
            .add_systems(FixedUpdate, (body::goo::spike, body::goo::glut_strike).chain().after(brain::BrainSet).before(move_creatures))
            .add_systems(FixedUpdate, body::goo::tread.after(body::goo::hold).in_set(TickSet::Bodies))
            .add_systems(FixedUpdate, body::goo::merge.after(body::goo::hold).before(deaths).in_set(TickSet::Bodies))
            .add_systems(FixedUpdate, (body::goo::engulf, body::goo::digest).chain().after(body::goo::hold).before(deaths).in_set(TickSet::Bodies))
            .add_systems(FixedUpdate, (body::goo::glut.after(tally).before(deaths), body::goo::bounce.after(move_creatures), body::goo::pop_on_death.after(deaths)).in_set(TickSet::Bodies))
            // The dead come up out of the ground, and burn in the sun.
            .add_systems(FixedUpdate, (body::emerge::emerge, body::emerge::sunburn.before(body::elements::expose)).in_set(TickSet::Bodies))
            .add_systems(Update, body::emerge::draw)
            // A body that gets up, set alight, burns away for good.
            .add_systems(FixedUpdate, (body::rise::kindle, body::rise::pyre).chain().after(body::elements::expose).before(body::rise::shatter).in_set(TickSet::Bodies));
    }
}

/// Far from every player, or its ground not loaded: it rests. Its brain,
/// senses, legs, exposure and touch skip it (they ran for every creature in
/// the world, hundreds, most of them nowhere near: half the frame), as its
/// movement already did off the loaded ground. Looked at four times a
/// second; it wakes as a player comes within `DORMANT_FAR`.
#[derive(Component)]
pub struct Dormant;

const DORMANT_FAR: f32 = 1_400.0;

/// Passing for something it isn't (a mimic, a chest): no mind of its own
/// (`hunter`), no touch; its own code says when it's itself.
#[derive(Component)]
pub struct Disguised;

/// Goes through rock and everything (a wraith): it moves as its velocity
/// says, no gravity, nothing in the way (its own code steers it).
#[derive(Component)]
pub struct Phasing;

/// Drawn toward `to` at `speed` (cells/s) on top of how it moves (a dread
/// knight's void): it can run against it, slower; for `left` s.
#[derive(Component)]
pub struct Tugged {
    pub to: Vec2,
    pub speed: f32,
    pub left: f32,
}

/// Creatures, not the player.
type NotPlayer = (With<Creature>, Without<player::LocalPlayer>);

fn dormancy(
    mut commands: Commands,
    time: Res<Time>,
    mut clock: Local<f32>,
    sim: Res<SimWorld>,
    players: Query<&Kinematics, With<player::LocalPlayer>>,
    q: Query<(Entity, &Kinematics, Has<Dormant>), (NotPlayer, body::rise::NotDown)>,
) {
    *clock += time.delta_secs();
    if *clock < 0.25 {
        return;
    }
    *clock = 0.0;
    let near: Vec<Vec2> = players.iter().map(|k| k.body.pos).collect();
    for (e, k, dormant) in &q {
        let p = k.body.pos;
        let far = !sim.world.is_loaded(CellPos::from_world(p.x, p.y).chunk()) || near.iter().all(|n| n.distance(p) > DORMANT_FAR);
        if far && !dormant {
            commands.entity(e).insert(Dormant);
        } else if !far && dormant {
            commands.entity(e).remove::<Dormant>();
        }
    }
}

/// A creature's number, in the order creatures were made since the world
/// began (or was reset whole): what its rolls are seeded from, so the same
/// fight played again rolls the same (entity ids depend on everything
/// else ever made, menus too).
#[derive(Component, Clone, Copy, Debug)]
pub struct Stable(pub u64);

/// The next creature's number.
#[derive(Resource, Default)]
pub struct StableIds(pub u64);

/// Who a creature is through its risings: its lineage, else its number.
pub fn lineage_of(l: Option<(Option<&body::rise::Lineage>, Option<&Stable>)>) -> u64 {
    l.and_then(|(l, s)| l.map(|l| l.0).or(s.map(|s| s.0))).unwrap_or(0)
}

/// A creature's number for its rolls (an entity's bits, if it has none).
pub fn stable(ids: &Query<&Stable>, e: Entity) -> u64 {
    ids.get(e).map_or(e.to_bits(), |s| s.0)
}

/// Instance of a creature definition (file stem in `assets/data/creatures/`).
#[derive(Component, Clone, Debug)]
pub struct Creature {
    pub kind: String,
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Team {
    Player,
    Enemy,
    Neutral,
    /// The village's people: on the player's side (its blows pass them by),
    /// and hunted as the player is.
    Villager,
}

impl Team {
    /// On the same side: blows between them don't land (anyone can hit the
    /// neutral).
    pub fn allied(self, other: Team) -> bool {
        match (self, other) {
            (Team::Neutral, _) | (_, Team::Neutral) => false,
            (Team::Player, Team::Villager) | (Team::Villager, Team::Player) => true,
            (a, b) => a == b,
        }
    }

    /// What monsters hunt: the player and the villagers.
    pub fn hunted(self) -> bool {
        matches!(self, Team::Player | Team::Villager)
    }

    /// How far off one of them counts as, to a monster picking whom to go
    /// for: the player before any villager, however near.
    pub fn off(self, d: f32) -> f32 {
        if self == Team::Villager { d + 1.0e5 } else { d }
    }
}

/// Health points per discrete player heart (Silksong-style heart pool).
pub const HEART_HP: f32 = 20.0;
/// Starting Red Hearts for a fresh player (`5 * 20 = 100`).
pub const BASE_HEARTS: u8 = 5;
/// Hard cap on permanent max Red Hearts (after finding Heart Vessels).
pub const MAX_RED_HEARTS: u8 = 10;
/// Maximum Steel Hearts granted by top-tier armour sets.
pub const MAX_STEEL_HEARTS: u8 = 3;
/// Post-hit invulnerability window after taking a direct heart hit (seconds).
pub const HEART_INVULN_SECS: f32 = 0.95;
/// Quiet seconds without DoT before a cracked heart begins mending back.
const CRACK_CALM_SECS: f32 = 0.8;
/// Speed a cracked heart fades back to uncracked once safe (hearts/s).
const CRACK_RECOVER_RATE: f32 = 0.35;

/// Silksong-style discrete Heart Pool attached to `Health::hearts` for the
/// player (enemies keep numeric HP so weapons, crits & weaknesses stay rich).
#[derive(Clone, Debug, Default)]
pub struct HeartPool {
    /// Permanent extra Red Hearts claimed from Heart Vessels (`0..=5`).
    pub bonus_hearts: u8,
    /// Current maximum Steel Hearts granted by worn armour (`0..=3`).
    pub steel_max: u8,
    /// Battered/broken Steel Hearts persisted across unequipping until mended
    /// at an Anvil, with an Armor Patch, or by resting in a Bed / respawning.
    pub steel_damage: u8,
    /// Remaining post-hit invulnerability seconds after a direct hit.
    pub invuln: f32,
    /// Seconds brushing against stray embers, cools off between drops.
    pub ember_contact: f32,
    /// Prevent a series of distant pressure waves from pinning the player.
    pub pressure_cooldown: f32,
    /// A volley ends after a quiet gap, including when its first impacts
    /// were absorbed by the original blast's invulnerability window.
    pub rubble_quiet: f32,
    /// Continuous DoT "Cracking Heart" fill (`0.0..1.0`) on the active rightmost
    /// heart (fire, acid, poison, lava, drowning). At `1.0` the heart shatters!
    pub crack: f32,
    /// Which affliction is currently cracking the active heart (for HUD tint).
    pub crack_kind: Option<Harm>,
    /// Whether the current DoT bypasses Steel Hearts (poison, drowning).
    pub crack_bypasses_steel: bool,
    /// Seconds elapsed since the last DoT tick (drives safe crack recovery).
    pub crack_calm: f32,
    /// Hollow Knight-style audio muffle window remaining after taking a hit (seconds).
    pub muffle: f32,
    /// Peak muffle duration for smooth normalized octave release (`0.45..0.68 s`).
    pub muffle_peak: f32,
    /// One-shot audio/spark/hitstop feedback flags consumed by `tick_heart_pool`.
    pub pending_clang: bool,
    pub pending_shatter: Option<Harm>,
    /// Direct Red Heart loss just suffered (`1..=3`), triggering Hollow Knight-style
    /// hitstop, deep impact thud, camera shake & radial shard burst.
    pub pending_red_hit: u8,
    /// Direct Steel Heart loss just suffered (`1..=3`), triggering lighter hitstop & shake.
    pub pending_steel_hit: u8,
}

impl HeartPool {
    /// Steel Hearts granted by a total worn `Stat::Armor` rating.
    pub fn steel_max_for_armor(armor: f32) -> u8 {
        if armor >= 42.0 {
            3
        } else if armor >= 20.0 {
            2
        } else if armor >= 6.0 {
            1
        } else {
            0
        }
    }

    /// Intact Steel Hearts currently protecting the player.
    pub fn steel(&self) -> u8 {
        self.steel_max.saturating_sub(self.steel_damage)
    }

    /// Syncs `steel_max` from equipped armour without clearing `steel_damage`
    /// (so unequipping & re-equipping armour can never magically mend dents).
    pub fn sync_armor(&mut self, armor: f32) {
        self.steel_max = Self::steel_max_for_armor(armor).min(MAX_STEEL_HEARTS);
    }

    /// Mends up to `amount` damaged Steel Hearts (returns how many were mended).
    pub fn mend_steel(&mut self, amount: u8) -> u8 {
        let broken = self.steel_damage.min(self.steel_max);
        let fixed = broken.min(amount);
        self.steel_damage = self.steel_damage.saturating_sub(fixed);
        fixed
    }

    /// Permanently adds `+1` max Red Heart from a Heart Vessel (up to 10).
    pub fn add_vessel(&mut self) -> bool {
        if BASE_HEARTS + self.bonus_hearts >= MAX_RED_HEARTS {
            return false;
        }
        self.bonus_hearts += 1;
        true
    }

    /// Resets dents, cracks & invulnerability on respawn or bed rest.
    pub fn restore_all(&mut self) {
        self.steel_damage = 0;
        self.crack = 0.0;
        self.crack_kind = None;
        self.crack_bypasses_steel = false;
        self.crack_calm = 0.0;
        self.invuln = 0.0;
        self.ember_contact = 0.0;
        self.pressure_cooldown = 0.0;
        self.rubble_quiet = 0.0;
        self.muffle = 0.0;
        self.muffle_peak = 0.0;
        self.pending_red_hit = 0;
        self.pending_steel_hit = 0;
        self.pending_shatter = None;
        self.pending_clang = false;
    }

    /// Quantizes a normalized direct hit (Wayfarer = 1.0× base weapon/spell power)
    /// into discrete hearts (`1`, `2`, or `3` cap):
    /// - `< 34`: **1 Heart** (rats, zombies, spiders, skeletons, armoured skeletons' normal swings)
    /// - `< 88`: **2 Hearts** (boss overhead chops, falling chandeliers, mid-range bombs, big falls)
    /// - `>= 88`: **3 Hearts CAP** (point-blank bombs & dynamite — never wipes a full bar!)
    pub fn quantize_direct(raw: f32) -> u8 {
        if raw < 1.0 {
            0
        } else if raw >= 88.0 {
            3
        } else if raw >= 34.0 {
            2
        } else {
            1
        }
    }
}

#[derive(Component, Clone, Debug)]
pub struct Health {
    pub hp: f32,
    pub max: f32,
    /// What its gear stops (`gear::stats`): every hurt goes through `harm`.
    pub ward: Ward,
    /// How its kind takes each kind of hurt (`creatures::nature`).
    pub nature: Nature,
    /// The kinds of hurt it's felt since this was last looked at (a bit
    /// each, `Harm::bit`): what stops a troll's healing.
    pub felt: u16,
    /// What it's taken since the last tick's `tally`, by kind (`Harm as
    /// usize`): what was meant, and what got through (below 0: drunk in).
    pub took: [(f32, f32); 11],
    /// The blow that crossed zero survives tally clearing the per-tick totals.
    pub fatal: Option<Harm>,
    /// It keeps what hurt it lately (`recent`, for the death screen: the
    /// player's).
    pub records: bool,
    pub recent: Vec<crate::death::Hurt>,
    /// Silksong-style discrete Heart Pool (enabled for `LocalPlayer`).
    pub hearts: Option<HeartPool>,
    /// What doesn't hurt it at all, just now.
    pub shut: Shut,
}

/// What a body's closed to (`Health::shut`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shut {
    #[default]
    Open,
    /// Magic, and what it leaves behind: fire, frost, storm, acid, venom,
    /// light, void. (A blade with fire on it is still a blade: `combat`.)
    Magic,
    /// Everything.
    All,
}

pub use nature::{Harm, Nature};

/// Armour and resistances (shares 0..1 of each kind stopped), and the
/// share of what gets through that's taken at all (the player's difficulty:
/// `difficulty.rs`).
#[derive(Clone, Copy, Debug)]
pub struct Ward {
    pub armor: f32,
    pub fire: f32,
    pub frost: f32,
    pub storm: f32,
    pub acid: f32,
    pub fall: f32,
    pub taken: f32,
    /// Of hurt that goes on (burning, acid on it, poison, heat: `linger`),
    /// this share on top of `taken` (the player's off Hardened: blows land
    /// harder than what lingers, `difficulty.rs`).
    pub lingers: f32,
    /// While a potion lasts (`potion.rs`): this much more fire stopped
    /// (heat too); poison not felt at all.
    pub drunk_fire: f32,
    pub antidote: bool,
}

impl Default for Ward {
    fn default() -> Self {
        Ward { armor: 0.0, fire: 0.0, frost: 0.0, storm: 0.0, acid: 0.0, fall: 0.0, taken: 1.0, lingers: 1.0, drunk_fire: 0.0, antidote: false }
    }
}

/// Armour stops `armor / (armor + ARMOR_HALF)` of a physical hurt: half at
/// this much, never all.
pub const ARMOR_HALF: f32 = 35.0;

impl Ward {
    /// The share of a kind of hurt that gets through.
    pub fn through(&self, kind: Harm) -> f32 {
        if kind == Harm::Poison && self.antidote {
            return 0.0;
        }
        let stopped = match kind {
            Harm::Slash | Harm::Pierce | Harm::Blunt => self.armor.max(0.0) / (self.armor.max(0.0) + ARMOR_HALF),
            Harm::Fire => self.fire + self.drunk_fire,
            Harm::Frost => self.frost,
            Harm::Storm => self.storm,
            Harm::Acid => self.acid,
            Harm::Fall => self.fall,
            Harm::Poison | Harm::Radiant | Harm::Void => 0.0,
        };
        (1.0 - stopped.clamp(0.0, 0.9)) * self.taken
    }
}

impl Health {
    pub fn new(max: f32) -> Health {
        Health { hp: max, max, ward: Ward::default(), nature: Nature::default(), felt: 0, fatal: None, took: [(0.0, 0.0); 11], records: false, recent: Vec::new(), hearts: None, shut: Shut::Open }
    }

    /// How readily it catches fire: its kind's (`Nature::kindle`), less as
    /// its gear and potions keep fire off (the player's fire resistance).
    pub fn kindles(&self) -> f32 {
        if self.nature.cant(nature::Cant::Burn) {
            return 0.0;
        }
        self.nature.kindle.max(0.0) * (1.0 - (self.ward.fire + self.ward.drunk_fire).clamp(0.0, 0.9))
    }

    /// Hurt it: `amount` of a kind, less what its gear stops, times how its
    /// kind takes it. Returns what got through; below 0, it drank it in
    /// (its nature heals it: up to its maximum).
    pub fn harm(&mut self, amount: f32, kind: Harm) -> f32 {
        self.harm_by(amount, kind, || crate::death::Cause::of(kind))
    }

    /// Hurt that goes on (a tick's worth: burning, acid on it, poison,
    /// heat): for enemies, `harm_by * lingers`; for a HeartPool player, fills
    /// the visible Cracking Heart meter on the active rightmost heart until it
    /// shatters (`-1` heart) without unfair frame-1 full-heart loss.
    pub fn linger(&mut self, amount: f32, kind: Harm, cause: impl FnOnce() -> crate::death::Cause) -> f32 {
        if amount <= 0.0 {
            return 0.0;
        }
        if self.hearts.is_some() {
            return self.linger_hearts(amount, kind, matches!(kind, Harm::Poison), cause);
        }
        let amount = amount * self.ward.lingers;
        self.harm_by(amount, kind, cause)
    }

    /// Drowning / thin-air suffocation DoT: bypasses Steel Hearts and cracks
    /// the rightmost Red Heart icy-blue (or directly reduces HP without hearts).
    pub fn linger_suffocate(&mut self, amount: f32, cause: impl FnOnce() -> crate::death::Cause) -> f32 {
        if amount <= 0.0 {
            return 0.0;
        }
        if self.hearts.is_some() {
            return self.linger_hearts(amount, Harm::Frost, true, cause);
        }
        self.hp -= amount;
        if self.records {
            self.recent.push(crate::death::Hurt { cause: cause(), kind: Harm::Blunt, dealt: amount, age: 0.0 });
        }
        amount
    }

    fn linger_hearts(&mut self, amount: f32, kind: Harm, bypass_steel: bool, cause: impl FnOnce() -> crate::death::Cause) -> f32 {
        self.felt |= kind.bit();
        let m = self.nature.of(kind);
        if m < 0.0 {
            let heal = amount * -m;
            self.hp = (self.hp + heal).min(self.max);
            return -heal;
        }
        // Elemental/poison resists & `lingers` scale crack speed cleanly;
        // drowning (`bypass_steel` + `Frost` from `linger_suffocate`) ignores frost resist.
        let resist_through = if bypass_steel && kind == Harm::Frost {
            self.ward.taken
        } else {
            self.ward.through(kind) * self.ward.lingers
        };
        let step = amount * resist_through * m;
        if step <= 0.0 {
            return 0.0;
        }
        let mut shattered = 0u8;
        let mut red_lost = 0.0f32;
        if let Some(pool) = self.hearts.as_mut() {
            pool.crack += step / HEART_HP;
            pool.crack_kind = Some(kind);
            pool.crack_bypasses_steel = bypass_steel;
            pool.crack_calm = 0.0;
            while pool.crack >= 1.0 {
                pool.crack -= 1.0;
                shattered += 1;
                pool.pending_shatter = Some(kind);
                if !bypass_steel && pool.steel() > 0 {
                    pool.steel_damage = (pool.steel_damage + 1).min(MAX_STEEL_HEARTS);
                    pool.pending_clang = true;
                } else {
                    self.hp = (self.hp - HEART_HP).max(0.0);
                    red_lost += HEART_HP;
                }
            }
        }
        if shattered > 0 {
            let dealt = shattered as f32 * HEART_HP;
            let t = &mut self.took[kind as usize];
            t.0 += dealt;
            t.1 += red_lost.max(dealt);
            if self.records {
                self.recent.push(crate::death::Hurt { cause: cause(), kind, dealt, age: 0.0 });
            }
            return dealt;
        }
        0.0
    }

    /// `harm`, saying what did it (kept if it keeps what hurt it).
    pub fn harm_by(&mut self, amount: f32, kind: Harm, cause: impl FnOnce() -> crate::death::Cause) -> f32 {
        if amount <= 0.0 {
            return 0.0;
        }
        let got = self.hurt(amount, kind);
        if self.records && got > 0.0 {
            self.recent.push(crate::death::Hurt { cause: cause(), kind, dealt: got, age: 0.0 });
        }
        got
    }

    /// What it has left, steel hearts and all: down on last tick's, it's
    /// been hurt (a heart gone; not one only cracking).
    pub fn left(&self) -> f32 {
        self.hp - self.hearts.as_ref().map_or(0.0, |p| p.steel_damage as f32 * HEART_HP)
    }

    fn hurt(&mut self, amount: f32, kind: Harm) -> f32 {
        let physical = matches!(kind, Harm::Slash | Harm::Pierce | Harm::Blunt | Harm::Fall);
        if self.shut == Shut::All || self.shut == Shut::Magic && !physical {
            return 0.0;
        }
        self.felt |= kind.bit();
        let m = self.nature.of(kind);
        if m < 0.0 {
            let heal = amount * -m;
            self.hp = (self.hp + heal).min(self.max);
            let t = &mut self.took[kind as usize];
            t.0 += amount;
            t.1 -= heal;
            return -heal;
        }
        if self.hearts.is_some() {
            return self.hurt_hearts(amount, kind, m);
        }
        let got = amount * self.ward.through(kind) * m;
        if self.hp > 0.0 {
            self.fatal = (got >= self.hp).then_some(kind);
        }
        self.hp -= got;
        let t = &mut self.took[kind as usize];
        t.0 += amount;
        t.1 += got;
        got
    }

    fn hurt_hearts(&mut self, amount: f32, kind: Harm, nature_mult: f32) -> f32 {
        let is_physical = matches!(kind, Harm::Slash | Harm::Pierce | Harm::Blunt);
        // Normalize against Wayfarer's legacy 2.4× damage multiplier so standard
        // skeletons & armoured skeletons deal 1 Heart on Wayfarer, while bosses &
        // blasts deal 2–3 Hearts (Pilgrim 0.625×, Wayfarer 1.0×, Hardened 1.5×).
        let diff_scale = if self.ward.taken > 1.2 { self.ward.taken / 2.4 } else { self.ward.taken };
        let raw = if is_physical {
            amount * diff_scale * nature_mult
        } else {
            let elem_mult = if self.ward.taken > 0.0 { self.ward.through(kind) / self.ward.taken } else { 1.0 };
            amount * elem_mult * diff_scale * nature_mult
        };
        let mut hearts = HeartPool::quantize_direct(raw);
        if hearts == 0 {
            return 0.0;
        }
        let Some(pool) = self.hearts.as_mut() else { return 0.0 };
        if pool.invuln > 0.0 {
            return 0.0;
        }
        // Heavy armour (`armor >= 22`, with intact steel) downgrades matched
        // heavy physical blows (`2 -> 1`, `3 -> 2`) with a resonant metallic CLANG!
        if is_physical && self.ward.armor >= 22.0 && pool.steel() > 0 && hearts >= 2 {
            hearts -= 1;
            pool.pending_clang = true;
        }
        let steel_avail = pool.steel();
        let from_steel = hearts.min(steel_avail);
        if from_steel > 0 {
            pool.steel_damage = (pool.steel_damage + from_steel).min(MAX_STEEL_HEARTS);
            pool.pending_clang = true;
            pool.pending_steel_hit = pool.pending_steel_hit.max(from_steel);
        }
        let from_red = hearts - from_steel;
        if from_red > 0 {
            self.hp = (self.hp - from_red as f32 * HEART_HP).max(0.0);
            pool.pending_red_hit = pool.pending_red_hit.max(from_red);
        }
        pool.invuln = HEART_INVULN_SECS;
        let dealt = hearts as f32 * HEART_HP;
        let t = &mut self.took[kind as usize];
        t.0 += amount;
        t.1 += dealt;
        dealt
    }
}

/// Stepping up a bump snaps the body up (a tick), and walking off one
/// down; what's drawn (and the camera) follows smoothly instead: this many
/// cells still to go (below: to rise; above: to come down).
#[derive(Component, Default)]
pub struct StepEase(pub f32);

/// How fast what's drawn rises after a step up (cells/s).
const STEP_EASE: f32 = 105.0;
/// And this share of what's left a second, if that's more: running up a steep
/// hill he keeps up with himself (he'd be drawn sunk in it).
const STEP_CATCH: f32 = 22.0;

/// How far it goes of `left` cells in `dt`.
fn eased(left: f32, dt: f32) -> f32 {
    STEP_EASE.max(left.abs() * STEP_CATCH) * dt
}

/// Physical state of a creature. `prev_pos` is for render interpolation.
#[derive(Component, Clone, Debug)]
pub struct Kinematics {
    pub body: Body,
    pub loco: Locomotion,
    pub prev_pos: Vec2,
}

#[derive(Component, Clone, Debug)]
pub struct MoveStats(pub MovementStats);

/// What the brain wants this tick. Brains write it in `TickSet::Intent`.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Controls(pub Intent);

/// A spurt under way (its speed's times this, for so long), and when it
/// may next (`CreatureDef::spurt`).
#[derive(Component, Default)]
pub struct Spurt {
    left: f32,
    times: f32,
    next: f32,
    /// Which way it's charging (−1, 1).
    dir: f32,
}

/// Charging, it lost its quarry behind it (jumped over): it skids on its
/// way a moment (`SKID`), then stands getting its bearings (`BEARINGS`),
/// looking this way and that, before it hunts again. Stunned through all
/// of it (no steering, no blows).
#[derive(Component)]
pub struct Bearings {
    t: f32,
    dir: f32,
    speed: f32,
}

/// A charge lost: its quarry this far behind it (cells).
const LOST_BEHIND: f32 = 3.0;
/// The skid (seconds), from at least this share of its charging speed;
/// then its bearings (seconds), its head turned this many times.
const SKID: f32 = 0.45;
const SKID_LEAST: f32 = 0.8;
const BEARINGS: f32 = 1.3;
const LOOKS: f32 = 3.0;

/// Hunting, one that spurts breaks into a run at its quarry now and then:
/// a snarl, suddenly fast for a couple of seconds, then as it was. Its
/// quarry got behind it mid-charge (jumped over), it's lost a moment:
/// `Bearings`.
#[allow(clippy::type_complexity)]
fn spurts(
    mut commands: Commands,
    time: Res<Time>,
    mut q: Query<(Entity, &body::animation::Animator, &Kinematics, &mut MoveStats, Option<&mut Spurt>, Option<&brain::senses::Alert>, Option<&Stable>), Without<Dormant>>,
    bodies: Query<&Kinematics>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
) {
    let now = time.elapsed_secs();
    let dt = time.delta_secs();
    for (e, anim, k, mut moves, spurt, alert, stable) in &mut q {
        let Some(def) = anim.def.spurt else { continue };
        let n = stable.map_or(e.to_bits(), |s| s.0);
        let roll = |salt: u64| ((n.wrapping_add(salt).wrapping_mul(0x9E37_79B9_7F4A_7C15)) >> 40) as f32 / (1u64 << 24) as f32;
        let wait = |at: f32| at + def.every.0 + (def.every.1 - def.every.0) * roll((at * 10.0) as u64);
        let Some(mut s) = spurt else {
            // (Its first any time: no safe first seconds.)
            commands.entity(e).insert(Spurt { left: 0.0, times: 1.0, next: now + def.every.1 * roll(7), dir: 1.0 });
            continue;
        };
        // (At what it's hunting.)
        let quarry = alert.filter(|a| a.engaged()).and_then(|a| a.target).and_then(|t| bodies.get(t).ok());
        if s.left > 0.0 {
            s.left -= dt;
            // Its quarry gone over its head, behind it: the charge carries
            // it on, then it stands, lost a moment (`bearings`).
            let lost = quarry.is_some_and(|qk| (qk.body.pos.x - k.body.pos.x) * s.dir < -LOST_BEHIND);
            if lost {
                let speed = k.body.vel.x.abs().max(moves.0.run_speed * SKID_LEAST);
                commands.entity(e).insert(Bearings { t: 0.0, dir: s.dir, speed });
                sounds.write(crate::sound::PlaySound::at("groan", k.body.pos).pitch(0.85));
                s.left = 0.0;
            }
            if s.left <= 0.0 {
                moves.0.run_speed /= s.times;
                s.times = 1.0;
                s.next = wait(now) + if lost { SKID + BEARINGS } else { 0.0 };
            }
            continue;
        }
        // (Near enough, not on top of it.)
        let Some(qk) = quarry else { continue };
        let d = qk.body.pos.distance(k.body.pos);
        if now < s.next || !(def.range.0..def.range.1).contains(&d) || !k.loco.grounded() {
            continue;
        }
        s.left = def.secs;
        s.times = def.speed;
        s.dir = (qk.body.pos.x - k.body.pos.x).signum();
        moves.0.run_speed *= def.speed;
        sounds.write(crate::sound::PlaySound::at("snarl", k.body.pos));
    }
}

/// A lost charge (`Bearings`): skidding on its way, easing off, dust from
/// its feet, leaning into it; then standing, looking one way, the other,
/// and back, before it hunts again.
fn bearings(
    mut commands: Commands,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut q: Query<(Entity, &mut Bearings, &mut Kinematics, &mut body::animation::Animator)>,
) {
    let dt = (1.0 / crate::world::TICK_HZ) as f32;
    for (e, mut b, mut k, mut anim) in &mut q {
        b.t += dt;
        let k = &mut *k;
        // (Stunned all through: it doesn't steer, or strike.)
        let vel = k.body.vel;
        k.loco.knock(&mut k.body, vel, dt * 2.0);
        if b.t < SKID {
            let ease = 1.0 - b.t / SKID;
            k.body.vel.x = b.dir * b.speed * ease * ease;
            k.loco.facing = b.dir;
            if anim.def.animations.contains_key("lunge") && anim.force.as_deref() != Some("lunge") {
                anim.play("lunge");
            }
            if k.loco.grounded() && (b.t * 30.0) as u32 % 2 == 0 {
                let feet = k.body.pos - Vec2::new(0.0, k.body.half.y - 0.5);
                sparks.emit(&SKID_DUST, 1, feet, Vec2::new(-b.dir, 0.4), Vec2::ZERO);
            }
            continue;
        }
        // Getting its bearings: still, its head turning.
        k.body.vel.x = 0.0;
        if anim.force.as_deref() != Some("idle") {
            anim.play("idle");
        }
        let look = ((b.t - SKID) / BEARINGS * LOOKS) as i32;
        k.loco.facing = if look % 2 == 0 { -b.dir } else { b.dir };
        if b.t >= SKID + BEARINGS {
            anim.force = None;
            commands.entity(e).remove::<Bearings>();
        }
    }
}

/// Dust off a skidding foot.
static SKID_DUST: std::sync::LazyLock<crate::magic::runes::Emitter> = std::sync::LazyLock::new(|| crate::magic::runes::Emitter {
    count: 1.0,
    life: (0.25, 0.5),
    colors: vec![(150, 140, 125), (110, 104, 96)],
    speed: 30.0,
    spread: 0.6,
    gravity: 40.0,
    drag: 3.0,
    size: 1.0,
    jitter: 0.0,
    glow: false,
});

/// When it next makes its sound (`CreatureDef::voice`).
#[derive(Component)]
pub struct Voice(f32);

/// Awake, each with a voice makes its sound now and then (a zombie's
/// groan), at its own times.
fn voices(mut commands: Commands, time: Res<Time>, q: Query<(Entity, &body::animation::Animator, &Kinematics, Option<&Voice>, Option<&Stable>), Without<Dormant>>, mut sounds: MessageWriter<crate::sound::PlaySound>) {
    let now = time.elapsed_secs();
    for (e, anim, k, voice, stable) in &q {
        let Some((sound, (lo, hi))) = anim.def.voice.as_ref() else { continue };
        // (Its own times: its number, and how often it's spoken.)
        let n = stable.map_or(e.to_bits(), |s| s.0);
        let u = |salt: u64| ((n.wrapping_add(salt).wrapping_mul(0x9E37_79B9_7F4A_7C15)) >> 40) as f32 / (1u64 << 24) as f32;
        match voice {
            None => {
                commands.entity(e).insert(Voice(now + lo + (hi - lo) * u(1)));
            }
            Some(v) if now >= v.0 => {
                sounds.write(crate::sound::PlaySound::at(sound.clone(), k.body.pos));
                commands.entity(e).insert(Voice(now + lo + (hi - lo) * u((now * 10.0) as u64)));
            }
            _ => {}
        }
    }
}

/// Its own pace (`CreatureDef::pace`): its run speed times this.
#[derive(Component, Clone, Copy, Debug)]
pub struct Pace(pub f32);

impl Pace {
    /// One of `spread` either way, picked by its number (the same each run).
    pub fn of(spread: f32, number: u64) -> Pace {
        let u = (number.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) as f32 / (1u64 << 24) as f32;
        Pace(1.0 + spread * (2.0 * u - 1.0))
    }

    pub fn moved(self, m: &platypus_physics::MovementStats) -> platypus_physics::MovementStats {
        let mut m = m.clone();
        m.run_speed *= self.0;
        m
    }
}

/// Fall damage, by how far it fell (Terraria-style; speed saturates at
/// max fall within ~50 cells, so it can't tell a double jump from a cliff):
/// falling further than `safe_height` cells, from where the fall started
/// (the highest point since it left the ground or last came down gently:
/// `GENTLE_FALL`), hurts `per_cell` a cell over; slamming into a wall
/// or ceiling faster than `slam_speed` (flung by a spell, a blast) hurts
/// `per_speed` per cell/s over.
#[derive(Component, Clone, Copy, Debug, Deserialize)]
pub struct FallDamage {
    pub safe_height: f32,
    pub per_cell: f32,
    #[serde(default = "slam_speed")]
    pub slam_speed: f32,
    #[serde(default = "slam_per")]
    pub per_speed: f32,
}

fn slam_speed() -> f32 {
    675.0
}

fn slam_per() -> f32 {
    0.167
}

/// Coming down slower than this (cells/s), a fall hasn't started yet: it
/// counts from where it last was this slow (the top of a jump, rocket boots
/// braking near the ground, a wall slide), not from the highest point.
const GENTLE_FALL: f32 = 120.0;

/// Where a body's fall started: the highest point since it last stood on
/// something or came down gently (for fall damage).
#[derive(Component, Default)]
pub struct FallTrack {
    top: Option<f32>,
}

/// Hitting a wall or ceiling slower than this isn't worth reporting (walking
/// into a wall).
const SLAM_MIN: f32 = 225.0;
/// Weightless, a body takes hold of what's this near it (cells).
const REACH: i32 = 2;
/// The world's top isn't a wall: within this of it (cells), a body's
/// pushed back down, up to this hard (cells/s²) at the very top.
const EDGE: f32 = 400.0;
const EDGE_PUSH: f32 = 240.0;

/// The push back down from the world's top, `gap` cells under it.
fn edge(gap: f32) -> f32 {
    if gap >= EDGE { 0.0 } else { EDGE_PUSH * (1.0 - gap.max(0.0) / EDGE) }
}

/// A creature's rocket boots fired this tick (`gear::boots`: the exhaust).
#[derive(Message, Clone, Copy, Debug)]
pub struct Rocketed {
    pub entity: Entity,
    /// Its feet, and how it's moving.
    pub at: Vec2,
    pub vel: Vec2,
    /// The fuel left (a share). (The way they push: `Locomotion::thrust`.)
    pub fuel: f32,
}

/// A body jumped off thin air (a double jump) with its feet at `at`: a puff
/// of cloud there (`vfx`), a soft flash of light (`light`).
#[derive(Message, Clone, Copy, Debug)]
pub struct AirJumped {
    pub at: Vec2,
    /// Who jumped (their boots may do more: `gear::storm`).
    pub who: Entity,
}

/// A body landed after falling `drop` cells, or slammed into a wall or
/// ceiling at `slam` cells/s: fall damage reads it.
#[derive(Message, Clone, Copy, Debug)]
pub struct Landed {
    pub entity: Entity,
    pub drop: f32,
    pub slam: f32,
}

/// Walks through webs freely (a spider: its creature file's `web_walker`).
#[derive(Component)]
pub struct WebWalker;

/// In something sticky, a body goes at this share of its speed.
const STUCK_SPEED: f32 = 0.3;

/// Whether any cell a body is in is sticky (cobweb).
pub(crate) fn stuck_in(world: &World, body: &Body) -> bool {
    let (lo, hi) = (body.pos - body.half, body.pos + body.half);
    (lo.y.floor() as i32..hi.y.ceil() as i32).any(|y| {
        (lo.x.floor() as i32..hi.x.ceil() as i32).any(|x| world.get(CellPos::new(x, y)).is_some_and(|c| !c.is_air() && world.materials().phys(c.material).sticky))
    })
}

/// What a climber's foot can hold at about `at` with nothing solid by it:
/// the wall behind, there; or a slung web's nearest thread.
pub(crate) fn gripped(world: &World, at: Vec2) -> Option<Vec2> {
    if backed(world, at) {
        return Some(at);
    }
    let (x, y) = (at.x.floor() as i32, at.y.floor() as i32);
    (0..=5i32).find_map(|r| (-r..=r).flat_map(|d| [(d, r), (d, -r), (r, d), (-r, d)]).find(|(dx, dy)| crate::webs::strung(world, x + dx, y + dy))).map(|(dx, dy)| Vec2::new((x + dx) as f32 + 0.5, (y + dy) as f32 + 0.5))
}

/// The cell world as bodies (and the planner) see it: `platypus_nav`.
pub use platypus_nav::world::{ByDoors, WorldGrid, backed};

/// Where a box of `half` round `center` sits clear of solid ground: there,
/// or the nearest place within `reach` cells (up first, then aside, then
/// down), if any.
pub fn free_spot(world: &platypus_sim::World, center: Vec2, half: Vec2, reach: i32) -> Option<Vec2> {
    let grid = WorldGrid(world);
    let clear = |c: Vec2| {
        let (lo, hi) = (c - half + 0.25, c + half - 0.25);
        let mut y = lo.y;
        loop {
            let mut x = lo.x;
            loop {
                if platypus_physics::Grid::occupancy(&grid, x.floor() as i32, y.floor() as i32) == platypus_physics::Occupancy::Solid {
                    return false;
                }
                if x >= hi.x {
                    break;
                }
                x = (x + 2.0).min(hi.x);
            }
            if y >= hi.y {
                break;
            }
            y = (y + 2.0).min(hi.y);
        }
        true
    };
    if clear(center) {
        return Some(center);
    }
    (1..=reach / 2).map(|r| (r * 2) as f32).find_map(|r| [Vec2::new(0.0, r), Vec2::new(-r, 0.0), Vec2::new(r, 0.0), Vec2::new(-r, r), Vec2::new(r, r), Vec2::new(0.0, -r)].into_iter().map(|d| center + d).find(|&c| clear(c)))
}

const DT: f32 = (1.0 / TICK_HZ) as f32;

#[derive(Clone, Copy, Debug, PartialEq)]
enum AttackStyle {
    /// Armed melee swing with explicit reach (skeletons, zombies, orcs, trolls).
    Swing(f32),
    /// Active strike/bite moves from `moves.ron` (spiders, mimics, centipedes, crabs).
    MoveStrike,
    /// Pure body-contact `Touch` attacker (rats, slimes, spiderlings): must be
    /// able to reach flush body contact (`half_a + half_b`) so its bite/bump lands!
    TouchOnly,
    /// Ranged / caster / non-melee.
    Other,
}

/// Compute the center-to-center player-vs-enemy separation distance tailored to
/// the enemy's actual attack class so:
/// - Armed fighters (skeletons, zombies) fight at natural blade/claw range
///   without ever being held outside their own swing reach;
/// - Pure `Touch` attackers (rats, slimes, spiderlings) can always reach flush
///   contact (`half_a + half_b - 0.5 <= half_a + half_b + 0.75`) to bite/bump
///   while still never walking dead-center inside the player's torso!
fn combat_spacing(
    p_half: Vec2,
    e_half: Vec2,
    e_facing_player: bool,
    style: AttackStyle,
) -> f32 {
    let body_sum = p_half.x + e_half.x;
    match style {
        AttackStyle::TouchOnly => (body_sum - 0.5).max(4.0),
        AttackStyle::MoveStrike => body_sum + 8.5,
        AttackStyle::Swing(reach) => {
            let p_front = p_half.x + 6.0;
            let hunched = e_half.x <= 5.0 && e_half.y >= 8.0 && e_half.y <= 11.5;
            let e_front = if e_facing_player && hunched {
                e_half.x + 11.5
            } else if e_facing_player {
                (e_half.x + 9.5).max(e_half.x * 2.1)
            } else {
                e_half.x + 5.5
            };
            let visual = p_front + e_front;
            // Never exceed the enemy's own swing reach (with 3 cells margin)!
            visual.min((reach - 3.0).max(body_sum + 2.0))
        }
        AttackStyle::Other => {
            let p_front = p_half.x + 6.0;
            let e_front = if e_facing_player { (e_half.x + 8.5).max(e_half.x * 1.8) } else { e_half.x + 5.0 };
            p_front + e_front
        }
    }
}

/// Whether a body has something to stand on with its middle at `x`: ground
/// or a platform within `deep` cells under its feet.
pub fn footing(world: &platypus_sim::World, body: &Body, x: f32, deep: i32) -> bool {
    use platypus_physics::{Grid, Occupancy};
    let grid = WorldGrid(world);
    let feet = (body.pos.y - body.half.y + 0.5).floor() as i32;
    let (lo, hi) = ((x - body.half.x + 0.5).floor() as i32, (x + body.half.x - 0.5).floor() as i32);
    (lo..=hi).any(|x| (1..=deep).any(|d| matches!(grid.occupancy(x, feet - d), Occupancy::Solid | Occupancy::Platform)))
}

/// Pushed no further down than this (cells) off what it's on.
const PUSHED_DOWN: i32 = 6;

/// Hybrid Soft Separation + Dash-Through:
/// - Keeps grounded hostile enemies cleanly face-to-face with the player at a
///   distance derived from how each enemy actually attacks (blade reach for
///   armed humanoids, strike reach for beasts, flush contact for touch critters).
/// - Fans enemy packs out into a readable frontline instead of overlapping blobs.
/// - Never hard-pins or corner-traps: dashing (`is_dashing`), dodge i-frames,
///   jumping over heads, friendly NPCs, and flyers/phasing spirits pass freely,
///   and wall checks guarantee separation never shoves anyone into solid terrain.
/// - Nor off a ledge: an enemy jumping up at the player from below, or on the
///   lip of what the player stands on, isn't pushed back off it (a skeleton
///   never got onto a ledge the player stood within its spacing of).
#[allow(clippy::type_complexity)]
fn separate_creatures(
    sim: Res<SimWorld>,
    mut q: Query<
        (
            Entity,
            &mut Kinematics,
            &Team,
            &MoveStats,
            Has<Phasing>,
            Has<moves::Held>,
            Has<player::LocalPlayer>,
            Option<&crate::combat::Invulnerable>,
            (
                Option<&brain::hunter::Hunter>,
                Option<&moves::Moves>,
                Has<crate::combat::Touch>,
                Option<&custom::dread::captain::Captain>,
                Option<&custom::household::cook::Cook>,
                Has<body::alive::Alive>,
            ),
        ),
        (
            With<Creature>,
            Without<Dormant>,
            Without<Disguised>,
            Without<crate::hands::corpses::Corpse>,
            Without<body::rise::Pile>,
            Without<body::rise::Assembling>,
            Without<body::emerge::Emerging>,
        ),
    >,
) {
    let grid = WorldGrid(&sim.world);
    // Snapshot lightweight descriptors so we can resolve pairwise separation cleanly.
    struct Entry {
        e: Entity,
        pos: Vec2,
        half: Vec2,
        vel: Vec2,
        facing: f32,
        wall_l: bool,
        wall_r: bool,
        team: Team,
        player: bool,
        rushing: bool,
        style: AttackStyle,
        ranged: bool,
        /// In the air; and with nothing to stand on a little to its left,
        /// to its right.
        air: bool,
        edge: [bool; 2],
        /// Holding a wall, a ceiling or the wall behind; or a thing that
        /// stays where it is (an egg sac): others get by.
        climbing: bool,
        rooted: bool,
    }
    let mut list: Vec<Entry> = Vec::new();
    for (e, k, team, stats, phasing, held, is_player, inv, (hunter, mv, has_touch, captain, cook, wild)) in &q {
        // (Wild things keep their own distance: brain/critters.rs.)
        if phasing || held || wild || stats.0.fly_speed > 0.0 {
            continue;
        }
        if k.loco.is_dashing() || inv.is_some_and(|i| i.dodge) {
            continue;
        }
        let ranged = hunter.is_some_and(|h| matches!(h.close, brain::hunter::Close::Range { .. }));
        let style = if is_player {
            AttackStyle::Other
        } else if let Some(brain::hunter::Attack::Swing { reach, .. }) = hunter.map(|h| &h.attack)
            && *reach > 0.0
        {
            AttackStyle::Swing(*reach)
        } else if mv.is_some_and(|m| m.has_moves()) {
            AttackStyle::MoveStrike
        } else if has_touch {
            AttackStyle::TouchOnly
        } else {
            AttackStyle::Other
        };
        list.push(Entry {
            e,
            pos: k.body.pos,
            half: k.body.half,
            vel: k.body.vel,
            facing: k.loco.facing,
            wall_l: k.loco.contacts.wall_left,
            wall_r: k.loco.contacts.wall_right,
            team: *team,
            player: is_player,
            rushing: captain.is_some_and(|a| a.rushing()) || cook.is_some_and(|c| c.act == custom::household::cook::Act::Run),
            style,
            ranged,
            air: !k.loco.grounded(),
            climbing: k.loco.clinging().is_some(),
            rooted: !is_player && hunter.is_none() && stats.0.run_speed <= 0.0,
            edge: [-4.0, 4.0].map(|d| !is_player && k.loco.grounded() && !footing(&sim.world, &k.body, k.body.pos.x + d, PUSHED_DOWN)),
        });
    }
    if list.len() < 2 {
        return;
    }

    let mut dx_push = vec![0.0f32; list.len()];
    let mut vx_push = vec![0.0f32; list.len()];
    // Track inward horizontal velocity clamps so sprinting/lunging enemies cannot
    // bulldoze their hunched heads & torsos through the separation margin.
    let mut block_right = vec![false; list.len()];
    let mut block_left = vec![false; list.len()];

    for i in 0..list.len() {
        for j in (i + 1)..list.len() {
            let (a, b) = (&list[i], &list[j]);
            // The shoulder hit handles the shove. Body separation would
            // clamp Strake's velocity and trap him on the near side.
            if (a.player && b.rushing) || (b.player && a.rushing) {
                continue;
            }
            // Friendly/Neutral NPCs never block the player!
            if (a.player && b.team != Team::Enemy) || (b.player && a.team != Team::Enemy) {
                continue;
            }
            // Only separate horizontally when bodies overlap vertically, keeping
            // player jumping cleanly over enemy heads 100% free! If a hostile
            // enemy drops onto the player's shoulders/head, slide it cleanly off
            // to the side so it never perches or falls dead-center onto you.
            let dy = (a.pos.y - b.pos.y).abs();
            let a_above_b = (a.pos.y - a.half.y) >= (b.pos.y + b.half.y - 3.5);
            let b_above_a = (b.pos.y - b.half.y) >= (a.pos.y + a.half.y - 3.5);
            let player_vs_enemy = (a.player && b.team == Team::Enemy) || (b.player && a.team == Team::Enemy);
            let both_enemies = a.team == Team::Enemy && b.team == Team::Enemy;
            let both_friendly = !a.player && !b.player && a.team != Team::Enemy && b.team != Team::Enemy;
            // (A nest's egg sacs were walls to its own spider: it hung 43
            // cells short of one for good. On walls they climb by.)
            if !player_vs_enemy && (a.climbing || b.climbing || a.rooted || b.rooted) {
                continue;
            }
            if !player_vs_enemy && !both_enemies && !both_friendly {
                continue;
            }
            let enemy_on_player_head = player_vs_enemy
                && ((a.player && b_above_a) || (b.player && a_above_b))
                && dy < (a.half.y + b.half.y + 3.0);
            if (a_above_b || b_above_a) && !enemy_on_player_head {
                continue;
            }
            let max_y = (a.half.y + b.half.y) * 0.92;
            if dy >= max_y && !enemy_on_player_head {
                continue;
            }

            let dx = b.pos.x - a.pos.x;
            let abs_dx = dx.abs();
            let sign = if abs_dx > 0.25 {
                dx.signum()
            } else if a.player {
                // Dead-center on player: push enemy cleanly onto the side the player faces!
                if a.facing >= 0.0 { 1.0 } else { -1.0 }
            } else if b.player {
                if b.facing >= 0.0 { -1.0 } else { 1.0 }
            } else if (a.e.to_bits() ^ b.e.to_bits()) & 1 == 0 {
                1.0
            } else {
                -1.0
            };

            let spacing = if enemy_on_player_head {
                a.half.x + b.half.x + 7.0
            } else if player_vs_enemy {
                let (p, en, e_toward_p) = if a.player { (a, b, -sign) } else { (b, a, sign) };
                combat_spacing(p.half, en.half, en.facing * e_toward_p > 0.0, en.style)
            } else if both_enemies {
                if a.style == AttackStyle::TouchOnly && b.style == AttackStyle::TouchOnly {
                    // Tight lively pack spacing for rats/slimes/spiderlings.
                    a.half.x + b.half.x + 5.0
                } else {
                    // Keep armed humanoid packs spaced into a readable frontline (~28–32 cells).
                    (a.half.x + b.half.x) * 2.1 + 9.0
                }
            } else {
                (a.half.x + b.half.x) * 0.9
            };
            if abs_dx >= spacing {
                continue;
            }
            // (Jumping up at the player from below: over the lip first.)
            // (And not off the lip it's on: `sign` is which way `b` goes.)
            if player_vs_enemy && !enemy_on_player_head {
                let (p, en, away) = if a.player { (a, b, sign) } else { (b, a, -sign) };
                let (feet, floor) = (en.pos.y - en.half.y, p.pos.y - p.half.y);
                let over_edge = if en.air {
                    let body = Body::new(en.pos, en.half * 2.0);
                    !footing(&sim.world, &body, en.pos.x + away * 4.0, (feet - floor).max(0.0) as i32 + PUSHED_DOWN)
                } else {
                    en.edge[(away > 0.0) as usize]
                };
                if en.air && feet < floor - 1.0 || over_edge {
                    continue;
                }
            }
            // Never separate two creatures across a solid wall or closed door!
            // (Prevents an invisible forcefield from blocking the player from
            // walking up to a closed door when an enemy is on the other side.)
            if !moves::unwalled(&sim, a.pos, b.pos) {
                continue;
            }

            // Combat squad yielding: when a ranged archer backs up while a
            // melee fighter advances (or two allies intentionally cross in
            // opposite directions), soften separation & skip hard velocity
            // clamps so archers don't wall off melee comrades in corridors!
            let squad_crossing = both_enemies
                && ((a.ranged != b.ranged && (a.vel.x.abs() > 10.0 || b.vel.x.abs() > 10.0))
                    || (a.vel.x * b.vel.x < -144.0));

            let pen = spacing - abs_dx;
            let (wa, wb, stiffness, max_step) = if enemy_on_player_head {
                // Slide enemy off the player's head without jerking the player.
                if a.player { (0.0, 1.0, 0.78, 8.0) } else { (1.0, 0.0, 0.78, 8.0) }
            } else if player_vs_enemy {
                // Motion-aware resistance: neither the player nor enemies can
                // bulldoze each other across the room! Whoever is actively
                // walking into the other takes the brunt of the stop, while
                // keeping 100% enemy push if the player is backed against a wall.
                let (p_vel, e_vel, p_to_e, p_pinned) = if a.player {
                    let pinned = (sign > 0.0 && a.wall_l) || (sign < 0.0 && a.wall_r);
                    (a.vel.x, b.vel.x, sign, pinned)
                } else {
                    let pinned = (sign > 0.0 && b.wall_r) || (sign < 0.0 && b.wall_l);
                    (b.vel.x, a.vel.x, -sign, pinned)
                };
                let p_pushing = p_vel * p_to_e > 12.0;
                let e_pushing = e_vel * (-p_to_e) > 12.0;
                let (wp, we) = if p_pinned {
                    (0.0, 1.0)
                } else if p_pushing && !e_pushing {
                    // Player walking into enemy: stop the player cleanly (no bulldozing!).
                    (0.84, 0.16)
                } else if e_pushing && !p_pushing {
                    // Enemy rushing into player: hold ground and stop/push enemy back.
                    (0.08, 0.92)
                } else {
                    // Mutual clash or idle overlap: balanced 50/50 stance separation.
                    (0.50, 0.50)
                };
                if a.player { (wp, we, 0.92, 11.0) } else { (we, wp, 0.92, 11.0) }
            } else if squad_crossing {
                (0.5, 0.5, 0.18, 2.0)
            } else if both_enemies {
                (0.5, 0.5, 0.82, 8.0)
            } else {
                (0.5, 0.5, 0.15, 1.5)
            };

            let step = (pen * stiffness).min(max_step);
            dx_push[i] -= sign * step * wa;
            dx_push[j] += sign * step * wb;

            // Clamp inward horizontal velocity on BOTH player-vs-enemy AND
            // non-crossing enemy-vs-enemy contact so packs queue cleanly.
            if (player_vs_enemy || (both_enemies && !squad_crossing)) && !enemy_on_player_head {
                if sign > 0.0 {
                    block_right[i] = true;
                    block_left[j] = true;
                } else {
                    block_left[i] = true;
                    block_right[j] = true;
                }
            }

            let rel_v = (b.vel.x - a.vel.x) * sign;
            let v_sep = (pen * 16.0 + (-rel_v).max(0.0) * 0.75).min(210.0);
            vx_push[i] -= sign * v_sep * wa;
            vx_push[j] += sign * v_sep * wb;
        }
    }

    for (idx, item) in list.iter().enumerate() {
        let pdx = dx_push[idx].clamp(-10.5, 10.5);
        let pvx = vx_push[idx].clamp(-210.0, 210.0);
        if pdx.abs() < 0.01 && pvx.abs() < 0.5 && !block_left[idx] && !block_right[idx] {
            continue;
        }
        let Ok((_, mut k, ..)) = q.get_mut(item.e) else { continue };
        // (Nor off the edge of what it stands on.)
        let way = if pdx.abs() >= 0.01 { pdx } else { pvx };
        if !item.player && !item.air && !footing(&sim.world, &k.body, k.body.pos.x + pdx + way.signum() * 3.0, PUSHED_DOWN) {
            continue;
        }
        if block_right[idx] && k.body.vel.x > 0.0 {
            k.body.vel.x = 0.0;
        }
        if block_left[idx] && k.body.vel.x < 0.0 {
            k.body.vel.x = 0.0;
        }
        if pdx.abs() >= 0.01 {
            let next_pos = Vec2::new(k.body.pos.x + pdx, k.body.pos.y);
            let lo = (next_pos - k.body.half + Vec2::splat(0.5)).floor().as_ivec2();
            let hi = (next_pos + k.body.half - Vec2::splat(0.5)).floor().as_ivec2();
            if !platypus_physics::body::overlaps_solid(&grid, lo, hi) {
                k.body.pos.x = next_pos.x;
            }
        }
        // Only apply separation velocity if it doesn't push straight into a solid wall.
        if (pvx < 0.0 && !k.loco.contacts.wall_left) || (pvx > 0.0 && !k.loco.contacts.wall_right) {
            k.body.vel.x += pvx * DT * 16.0;
        }
    }
}

/// One movement code path for every creature.
type Movers<'a> = (Entity, &'a mut Kinematics, &'a MoveStats, &'a Controls, (Option<&'a body::elements::Chilled>, Option<&'a body::elements::Coated>, Has<body::goo::Goo>, Has<Phasing>, Option<&'a mut Tugged>, Option<&'a crate::magic::field::Slowed>, Option<&'a body::webbed::Webbed>), Option<&'a mut FallTrack>, Has<WebWalker>, Option<&'a crate::gear::hook::Rope>, Option<&'a player::LocalPlayer>, Option<&'a mut StepEase>, (Has<body::hurt::Faltering>, Option<&'a brain::hunter::HunterMind>));

pub(crate) fn move_creatures(
    sim: Res<SimWorld>,
    mut q: Query<Movers, Without<crate::death::SleepingHealth>>,
    mut landed: MessageWriter<Landed>,
    mut air: MessageWriter<AirJumped>,
    mut rockets: MessageWriter<Rocketed>,
    mut dashed: MessageWriter<crate::combat::Dashed>,
    tempo: Res<crate::tempo::Tempo>,
    coatings: Res<body::elements::Coatings>,
) {
    let grid = WorldGrid(&sim.world);
    let top = sim.generator.sky_layers().map(|s| s.top as f32);
    for (entity, mut k, stats, controls, (chilled, coated, gooey, phasing, tug, slowed, wrapped), track, web_walker, rope, local, ease, (faltering, mind)) in &mut q {
        // Frozen until the ground under it is loaded.
        if !sim.world.is_loaded(CellPos::from_world(k.body.pos.x, k.body.pos.y).chunk()) {
            continue;
        }
        let k = &mut *k;
        let player = local.is_some();
        let mut intent = controls.0;
        if let Some(local) = local {
            local.stance(&grid, k, &mut intent);
        }
        // Interpolate motion from the resized centre, keeping the feet still.
        k.prev_pos = k.body.pos;
        // (In a slow field, its time runs slow: `magic::field`.)
        let dt = DT * crate::magic::field::share(slowed);
        // (Through everything, as it's steered.)
        if phasing {
            k.body.pos += k.body.vel * dt;
            continue;
        }
        let slowed;
        // At the game's tempo (`tempo.rs`).
        let mut paced = tempo.apply(&stats.0, player);
        // (A hunter coming in at a rush: `tactics`' `skirmish`.)
        paced.run_speed *= mind.map_or(1.0, |m| m.pace());
        // Chilled, wading through something sticky (cobweb), coated in
        // something that clogs (a slime's goo), or hurt badly
        // (`hurt::Faltering`): slowed.
        let webbed = !web_walker && stuck_in(&sim.world, &k.body);
        // (A body of goo isn't clogged by goo.)
        let clogged = if gooey { 1.0 } else { coated.map_or(1.0, |c| c.speed(&coatings.by_name)) };
        let speed = chilled.map_or(1.0, |c| c.speed()).min(wrapped.map_or(1.0, |w| w.speed())).min(clogged).min(if webbed { STUCK_SPEED } else { 1.0 }).min(if faltering { body::hurt::FALTER_SPEED } else { 1.0 });
        let stats = if speed < 1.0 {
            slowed = paced.slowed(speed);
            &slowed
        } else {
            &paced
        };
        // High in the sky gravity fades (to none in the void): it falls
        // slower, and a jump (as fast off the ground as ever) goes higher;
        // all but gone, it floats (`Locomotion::float`).
        let light;
        let g = crate::zerog::gravity_at(&sim, k.body.pos.y);
        let weightless = g < crate::zerog::WEIGHTLESS;
        let stats = if g < 1.0 {
            // (The player bounces off what it hits, never taking hold: its
            // grappling hook holds it.)
            light = platypus_physics::MovementStats { weightless, bounces: weightless && player, ..crate::zerog::lighter(stats, g) };
            &light
        } else {
            stats
        };
        // On a grappling hook's rope: it swings, held at the rope's length
        // (reeling in pulls it up: `gear::hook`).
        let tether = rope.and_then(|r| r.tether());
        k.loco.swinging = tether.is_some();
        // (Weightless, it can reach for what's by it.)
        k.loco.reach = if weightless {
            platypus_physics::within_reach(&grid, &k.body, REACH)
        } else if stats.hugs_rock > 0.0 {
            platypus_physics::within_reach(&grid, &k.body, platypus_physics::HUG_REACH)
        } else {
            [false; 4]
        };
        // (At the world's top: nothing there to take hold of, and a gentle
        // push back down, `edge`.)
        let head = k.body.pos.y + k.body.half.y;
        let at_top = top.is_some_and(|t| head >= t - REACH as f32 - 1.0);
        k.loco.reach[3] &= !at_top;
        if let Some(t) = top {
            k.body.vel.y -= edge(t - head) * dt;
        }
        // (A climber can hold on to the wall behind it; a spider to its
        // web, anywhere in it.)
        k.loco.backed = stats.cling && (backed(&sim.world, k.body.pos) || (web_walker && stuck_in(&sim.world, &k.body)));
        // (In the jet stream it steers through the air, and the air's
        // going somewhere: off the ground and out of the lee, it's carried
        // along.)
        let jet = if k.loco.contacts.ground { 0.0 } else { crate::sky::wind_at(&sim, k.body.pos, k.body.half.y) };
        k.body.vel.x -= jet;
        let ev = k.loco.steer(stats, &intent, &mut k.body, dt);
        if player {
            // Steering normally clears crouch off the ground, even under a roof.
            k.loco.crouching = intent.crouch;
        }
        k.body.vel.x += jet;
        if let Some((at, len)) = tether {
            platypus_physics::tether(&mut k.body, at, len, dt);
        }
        if ev.dashed {
            dashed.write(crate::combat::Dashed(entity));
        }
        if ev.rocketed {
            rockets.write(Rocketed { entity, at: k.body.pos - Vec2::new(0.0, k.body.half.y), vel: k.body.vel, fuel: k.loco.fuel(stats) });
        }
        if ev.air_jumped {
            air.write(AirJumped { at: k.body.pos - Vec2::new(0.0, k.body.half.y), who: entity });
        }
        // A jump off air or a wall starts the fall over (a double jump just
        // before landing saves you, as in Terraria).
        // (So does hanging from a hook.)
        let rejumped = ev.air_jumped || ev.wall_jumped || tether.is_some();
        let before = k.body.vel;
        // (Tugged: drawn that way too, this tick only; how it steers isn't.)
        let drift = tug.map_or(Vec2::ZERO, |mut t| {
            t.left -= dt;
            if t.left > 0.0 { (t.to - k.body.pos).normalize_or_zero() * t.speed } else { Vec2::ZERO }
        });
        k.body.vel += drift;
        let mut contacts = move_and_collide(&grid, &mut k.body, dt);
        contacts.ceiling &= !at_top;
        // (Swung into a wall on a rope: back off it, not stopped dead. Not
        // hauled in: reeled up to the rock it bit, it stays against it.)
        if tether.is_some() && !rope.is_some_and(|r| r.hauling()) {
            platypus_physics::swing_rebound(&mut k.body, before + drift, &contacts);
        }
        // (What a wall stopped is stopped; the rest goes back as it steers.)
        let v = k.body.vel;
        k.body.vel = Vec2::new(if v.x == 0.0 { 0.0 } else { v.x - drift.x }, if v.y == 0.0 { 0.0 } else { v.y - drift.y });
        if let Some(mut e) = ease {
            let most = 2.0 * stats.step_height as f32;
            e.0 = (e.0 - contacts.stepped as f32 + contacts.snapped).clamp(-most, most);
        }
        // (A down-strike's dive lasts the tick it was given for.)
        k.loco.dive = 0.0;
        // Slammed into a wall or a ceiling (flung by a spell, a blast): an
        // impact like a landing, by the speed it hit at. (Not on a hook's
        // rope: it reels you in fast, right up to the rock it bit.)
        let walled = if (contacts.wall_left && before.x < 0.0) || (contacts.wall_right && before.x > 0.0) { before.x.abs() } else { 0.0 };
        let roofed = if contacts.ceiling && before.y > 0.0 { before.y } else { 0.0 };
        // (Weightless, nothing falls: coming down on the ground is a slam
        // too, by the speed it hit at.)
        let floored = if weightless && contacts.ground && before.y < 0.0 { -before.y } else { 0.0 };
        let slam = if tether.is_some() { 0.0 } else { walled.max(roofed).max(floored) };
        let y = k.body.pos.y;
        let drop = track.map_or(0.0, |mut t| {
            if rejumped {
                t.top = None;
            }
            let top = t.top.unwrap_or(y).max(y);
            // (Standing on something, or in water: the fall starts over.
            // Nearly still, or coming down gently (rocket boots braking, a
            // wall slide): it starts from here.)
            t.top = if contacts.ground || contacts.submerged > 0.5 || weightless {
                None
            } else if k.body.vel.y > -GENTLE_FALL {
                Some(y)
            } else {
                Some(top)
            };
            top - y
        });
        if k.loco.after_move(contacts).is_some() {
            landed.write(Landed { entity, drop, slam });
        } else if slam > SLAM_MIN {
            landed.write(Landed { entity, drop: 0.0, slam });
        }
    }
}

/// Bodies push liquid aside: whatever flowed into a creature's box moves up
/// its column (the level rises around it), splashing if it arrived fast.
fn displace_liquid(mut sim: ResMut<SimWorld>, q: Query<&Kinematics, Without<Dormant>>) {
    for k in &q {
        let (lo, hi) = k.body.cells_at(k.body.pos);
        let grid = WorldGrid(&sim.world);
        let wet = (lo.y..=hi.y).any(|y| (lo.x..=hi.x).any(|x| grid.occupancy(x, y) == Occupancy::Liquid));
        if !wet {
            continue;
        }
        // Cells per tick, in sixteenths (edits hold integers).
        let v = k.body.vel / TICK_HZ as f32 * 16.0;
        sim.queue(WorldEdit::Displace {
            min: CellPos::new(lo.x, lo.y),
            max: CellPos::new(hi.x, hi.y),
            vel: [v.x.round() as i16, v.y.round() as i16],
        });
    }
}

fn fall_damage(mut landed: MessageReader<Landed>, mut q: Query<(&FallDamage, &mut Health), Without<crate::magic::well::Carried>>) {
    for l in landed.read() {
        if let Ok((f, mut h)) = q.get_mut(l.entity) {
            let fell = (l.drop - f.safe_height).max(0.0) * f.per_cell;
            let slammed = (l.slam - f.slam_speed).max(0.0) * f.per_speed;
            h.harm_by(fell.max(slammed), Harm::Fall, || if slammed > fell { crate::death::Cause::new("A wall", "slammed into it") } else { crate::death::Cause::new("A fall", "fell") });
        }
    }
}

/// How many times the player has died (the HUD shows it).
#[derive(Resource, Default)]
pub struct PlayerDeaths(pub u32);

/// Particles of solid, powder or liquid (not rain, dust or embers) faster
/// than this (cells/s) hurt what they fly through...
const PELT_SAFE: f32 = 135.0;
/// (Liquids: faster than this: a death's burst of blood doesn't hurt what's
/// beside it; water flung from a well still does.)
const PELT_SAFE_LIQUID: f32 = 375.0;
/// ... by their weight (density against water's; liquids half) × how many
/// times faster × this, and are mostly stopped by it, shoving it.
const PELT: f32 = 0.8;

// A spray of fragments costs at most one heart. Ignore individual
// grains and the little upward fountain of coins when breaking a crate.
fn fragment_hit(total: f32, hits: u32) -> f32 {
    if hits < 3 || total < 8.0 { 0.0 } else { (total * 0.25).min(12.0) }
}

type Pelted<'a> = (&'a mut Kinematics, &'a mut Health, Option<&'a brain::way::DigFace>, Option<&'a body::hurt::Bleeds>, Has<player::LocalPlayer>);

/// The player takes this share of what flies or falls into it (rubble,
/// a falling trunk, a dropped boulder), on any difficulty; creatures all
/// of it (bury a skeleton under the rubble of a bomb).
pub const PLAYER_DEBRIS: f32 = 0.5;

/// Heavy things flying fast hurt what they hit: a ball of rock dropped
/// from a well, blast debris, a flung stream of sand (not a digger at its
/// face: what it digs rains on it).
/// (Not a heap of bones or a loose skull: its own dust, flung as it fell,
/// would wear it down; nor its own blood, spurting from a wound; nor
/// what goes through rock: rubble goes through it.)
fn pelted(mut sim: ResMut<SimWorld>, mut q: Query<Pelted, (Without<crate::combat::Untouched>, Without<Phasing>, Without<body::rise::Pile>, Without<body::rise::Skull>, Without<custom::explosive::Explosive>)>) {
    let boxes: Vec<(Vec2, Vec2)> = q.iter().map(|(k, ..)| (k.body.pos - k.body.half, k.body.pos + k.body.half)).collect();
    // (How fast it hits is how fast it goes against the body: dust
    // drifting along with you in space doesn't batter you.)
    let moving: Vec<Vec2> = q.iter().map(|(k, ..)| k.body.vel).collect();
    let bloods: Vec<Option<platypus_sim::MaterialId>> = q.iter().map(|(.., b, _)| b.map(|b| b.0)).collect();
    if boxes.is_empty() {
        return;
    }
    let mats = sim.world.materials().clone();
    let gold = mats.id("gold");
    let mut hits = vec![0u32; boxes.len()];
    let mut hurt = vec![0.0f32; boxes.len()];
    let mut shove = vec![Vec2::ZERO; boxes.len()];
    for p in sim.world.particles_mut() {
        if p.landing != platypus_sim::Landing::Settle || Some(p.cell.material) == gold {
            continue;
        }
        let ph = mats.phys(p.cell.material);
        if !matches!(ph.kind, Kind::Static | Kind::Powder | Kind::Liquid) {
            continue;
        }
        let safe = if ph.kind == Kind::Liquid { PELT_SAFE_LIQUID } else { PELT_SAFE };
        if Vec2::new(p.vel[0], p.vel[1]).length() * (TICK_HZ as f32) < safe * 0.5 {
            continue;
        }
        let at = Vec2::new(p.pos[0], p.pos[1]);
        let Some(i) = boxes.iter().position(|(lo, hi)| at.cmpge(*lo).all() && at.cmple(*hi).all()) else { continue };
        let v = Vec2::new(p.vel[0], p.vel[1]) * TICK_HZ as f32 - moving[i];
        let speed = v.length();
        if speed < safe {
            continue;
        }
        if bloods[i] == Some(p.cell.material) {
            continue;
        }
        let weight = (ph.density as f32 / 1000.0).clamp(0.2, 5.0) * if ph.kind == Kind::Liquid { 0.5 } else { 1.0 };
        hits[i] += 1;
        hurt[i] += weight * (speed - safe) / safe * PELT;
        shove[i] += v * weight * 0.02;
        p.vel = [p.vel[0] * 0.3, p.vel[1] * 0.3];
    }
    for (i, (mut k, mut h, dig, _, player)) in q.iter_mut().enumerate() {
        // (A digger shrugs off the dirt it's digging.)
        if hurt[i] > 0.0 && dig.is_none_or(|d| d.face.is_empty()) {
            let damage = if player { fragment_hit(hurt[i], hits[i]) } else { hurt[i] };
            if player && damage > 0.0 && let Some(pool) = h.hearts.as_mut() {
                let same_shower = pool.rubble_quiet > 0.0;
                pool.rubble_quiet = 1.35;
                if same_shower {
                    continue;
                }
            }
            let dealt = h.harm_by(damage, Harm::Blunt, || crate::death::Cause::new("Flying rubble", "pelted"));
            if !player {
                k.body.vel += shove[i];
            } else if dealt > 0.0 {
                k.body.vel += shove[i].clamp_length_max(85.0);
            }
        }
    }
}

/// The pressure wave extends past the damaging part of the blast.
fn blast_damage(power: f32, falloff: f32, player: bool) -> f32 {
    let f = if player { ((falloff - 0.30) / 0.70).max(0.0) } else { falloff };
    power * 0.65 * f
}

type Blasted<'a> = (Entity, &'a mut Kinematics, &'a mut Health, Option<&'a mut body::tumble::Tumble>, Has<player::LocalPlayer>, Option<&'a crate::combat::Sturdy>, Option<&'a mut custom::explosive::Explosive>);

fn blasted(mut commands: Commands, sim: Res<SimWorld>, mut blasts: MessageReader<crate::fx::Explosion>, mut q: Query<Blasted, Without<crate::combat::Untouched>>, (named, who): (Res<crate::death::NamedBlasts>, crate::death::Who), mut wards: ResMut<crate::magic::ward::Wards>) {
    wards.forget(sim.world.tick());
    for b in blasts.read() {
        let cast = wards.cast(b.at);
        let reach = b.radius * 1.6;
        for (e, mut k, mut health, tumble, is_player, sturdy, explosive) in &mut q {
            let d = k.body.pos - b.at;
            let dist = d.length();
            if dist >= reach || !moves::unwalled(&sim, b.at, k.body.pos) {
                continue;
            }
            // (A spell's, on what's closed to magic.)
            if cast && health.shut == Shut::Magic {
                continue;
            }
            let f = 1.0 - dist / reach;
            if let Some(mut x) = explosive {
                // A nearby blast lights a fuse. Direct weapon hits can
                // still break the charge instantly.
                if b.power * f >= 28.0 {
                    x.light();
                }
                continue;
            }
            if is_player && health.hearts.as_ref().is_some_and(|h| h.invuln > 0.0) {
                continue;
            }
            let dealt = health.harm_by(blast_damage(b.power, f, is_player), Harm::Blunt, || named.blamed(&who, b.at, reach));
            // (The player's blown apart only by what kills it.)
            let gibs = health.hp <= 0.0 || !is_player && dealt >= health.max * GIB_SHARE;
            let dir = (d.normalize_or(Vec2::Y) + Vec2::new(0.0, 0.6)).normalize();
            let k = &mut *k;
            if gibs {
                commands.entity(e).insert(Gibbed(dir * b.power * 1.2));
            }
            if is_player {
                // A distant shock can nudge you without stun-locking you.
                if dealt > 0.0 {
                    k.loco.knock(&mut k.body, dir * (b.power * 2.6 * f).min(360.0), 0.18);
                } else if b.power * f > 8.0 && let Some(pool) = health.hearts.as_mut() && pool.pressure_cooldown <= 0.0 {
                    k.body.vel += dir * (b.power * f).min(58.0);
                    pool.pressure_cooldown = 0.35;
                }
                continue;
            }
            let knock = dir * b.power * 4.5 * (0.4 + 0.6 * f);
            let knock = (knock * crate::combat::KNOCK_TAKEN / sturdy.map_or(1.0, |s| s.heft).max(1.0)).clamp_length_max(crate::combat::KNOCK_MOST * 1.5);
            k.loco.knock(&mut k.body, knock, 0.35);
            let spin = body::tumble::spin_of(knock, sturdy.map_or(1.0, |s| s.heft));
            match tumble {
                Some(mut t) => t.omega = (t.omega + spin).clamp(-30.0, 30.0),
                None => {
                    commands.entity(e).insert(body::tumble::Tumble { angle: 0.0, omega: spin });
                }
            }
        }
    }
}

/// A creature died (not the player): what its body leaves (`hands::corpses`)
/// needs to know what it was, where, how it looked and what it had on.
#[derive(Message, Clone)]
pub struct Died {
    /// What kind it was (its creature file's name), and that kind.
    pub kind: String,
    pub def: std::sync::Arc<def::CreatureDef>,
    pub body: platypus_physics::Body,
    pub facing: f32,
    /// How a wild thing held itself as it fell (`body::alive`).
    pub held: Option<(platypus_art::clay::wild::Wild, platypus_art::clay::wild::Pose)>,
    /// Its picture as it fell, and where it sat on the body.
    pub sprite: Option<(Sprite, Vec3)>,
    pub worn: Vec<crate::hands::items::Stack>,
    /// How it was turning as it died (`Tumble`): its body goes on so.
    pub spin: body::tumble::Tumble,
    /// It'll get up again (`body::rise`): its body is a heap of bones, with
    /// what it wore and held and no loot yet, and it isn't a kill.
    pub rising: Option<body::rise::RiseDef>,
    /// How many times it had got up already (`RiseDef::times`).
    pub risen: u32,
    /// What killed this creature, if known.
    pub fatal: Option<Harm>,
    /// Burnt away (a body that got up, set alight): it lies charred.
    pub charred: bool,
    /// The player's own body: dressed as it was, holding nothing (what it
    /// carried it still has, waking).
    pub empty: bool,
    /// Its limbs as they were (a walker's legs, arms, segments, tail: its
    /// `Parts`, weak spots left out): its ragdoll's pieces (`ragdoll`).
    pub limbs: Vec<body::parts::Part>,
    /// What it had lost (`wounds`): not drawn on its body.
    pub severed: Vec<body::parts::Limb>,
    /// Who it was, through every time it fell and got up (`rise::Lineage`).
    pub lineage: u64,
    /// Its wounds' marks (`marks`): its body keeps them.
    pub marks: Vec<body::marks::Mark>,
    /// Blown apart (a blast that killed it, or hurt it badly): the blast's
    /// push on its gibs (`corpses`).
    pub gib: Option<Vec2>,
}

/// A blast hurt it badly or killed it: if it dies of it, it's blown apart
/// (the push the blast gave it).
#[derive(Component, Clone, Copy, Debug)]
pub struct Gibbed(pub Vec2);

/// A blast that does this much of a creature's health, or kills it, blows
/// it apart if it dies.
const GIB_SHARE: f32 = 0.35;
/// The player killed by a blade's blow this far past dead loses its head;
/// by a blow this heavy (a blade's, a point's, a club's), an arm.
const HEAD_OFF_PAST: f32 = 6.0;
const ARM_OFF_BLOW: f32 = 30.0;

/// What a body took in a tick, of one kind (`Health::took`, from every
/// source: blows, spells, burning, falls): what was meant, what got through
/// (below 0: drunk in), and whether it's dead.
/// Written just before deaths, so the killing blow is in it.
#[derive(Message, Clone, Copy, Debug)]
pub struct Took {
    pub target: Entity,
    pub harm: Harm,
    pub meant: f32,
    pub dealt: f32,
    pub killed: bool,
}

/// Each body's takings since the last tick, as `Took`s.
pub(crate) fn tally(mut took: MessageWriter<Took>, mut q: Query<(Entity, &mut Health)>) {
    for (e, mut h) in &mut q {
        if h.took.iter().all(|t| t.0 == 0.0) {
            continue;
        }
        let killed = h.hp <= 0.0;
        for (harm, t) in Harm::ALL.into_iter().zip(std::mem::take(&mut h.took)) {
            if t.0 > 0.0 {
                took.write(Took { target: e, harm, meant: t.0, dealt: t.1, killed });
            }
        }
    }
}

type Mortal<'a> = (
    Entity,
    &'a mut Health,
    &'a mut Kinematics,
    Has<player::LocalPlayer>,
    Option<&'a body::hurt::Bleeds>,
    Option<&'a body::animation::Animator>,
    Option<&'a Creature>,
    Option<&'a crate::gear::Equipment>,
    Option<&'a Children>,
);

#[allow(clippy::too_many_arguments)]
pub(crate) fn deaths(
    mut commands: Commands,
    mut sim: ResMut<SimWorld>,
    (mut deaths, mut player_died, mut cuts): (ResMut<PlayerDeaths>, MessageWriter<crate::death::PlayerDied>, MessageWriter<body::wounds::Cut>),
    mut died: MessageWriter<Died>,
    sprites: Query<(&Sprite, &Transform, Has<body::legs::LegBody>), Or<(With<body::animation::CreatureSprite>, With<body::legs::LegBody>)>>,
    mut q: Query<Mortal>,
    tumbles: Query<&body::tumble::Tumble>,
    parts: Query<&body::parts::Parts>,
    severed: Query<&body::parts::Severed>,
    lineages: Query<(Option<&body::rise::Lineage>, Option<&Stable>)>,
    wounds: Query<&body::marks::Marks>,
    gibbed: Query<&Gibbed>,
    (gases, alive): (Query<&body::hurt::DeathGas>, Query<&body::alive::Alive>),
) {
    for (entity, mut h, mut k, is_player, bleeds, anim, creature, eq, children) in &mut q {
        if h.hp > 0.0 {
            continue;
        }
        if let (Some(anim), true) = (anim, creature.is_some() || is_player) {
            // (A walker's body as its legs carried it, where they carried it,
            // level: its own sprite's hidden, somewhere else. Its tail and
            // legs are pinned on where they were.)
            let shown: Vec<_> = children.into_iter().flat_map(|ch| ch.iter()).filter_map(|e| sprites.get(e).ok()).collect();
            let sprite = shown.iter().find(|(.., legged)| *legged).or(shown.first()).map(|&(s, tf, legged)| {
                let mut s = s.clone();
                if let (true, Some(atlas)) = (legged, s.texture_atlas.as_mut()) {
                    atlas.index = crate::combat::Turned::index(0.0);
                }
                (s, tf.translation)
            });
            let worn = eq.map(|eq| eq.worn.iter().flatten().chain(eq.held.iter()).copied().collect()).unwrap_or_default();
            let kind = if is_player { String::new() } else { creature.map_or_else(String::new, |c| c.kind.clone()) };
            let spin = tumbles.get(entity).copied().unwrap_or_default();
            // (Its limbs, but what's been cut off already lies apart.)
            let cut = severed.get(entity).ok();
            let limbs = parts.get(entity).map(|p| p.limbs().into_iter().filter(|l| l.limb.is_none_or(|x| !cut.is_some_and(|c| c.has(x)))).collect()).unwrap_or_default();
            let mut lost = cut.map(|c| c.0.clone()).unwrap_or_default();
            let fatal = if is_player { None } else { h.fatal };
            let shatter = fatal == Some(Harm::Frost);
            let gib = gibbed.get(entity).ok().map(|g| g.0)
                .or_else(|| shatter.then_some(Vec2::Y * 38.0));
            // The player dies as it was killed: burnt, charred; a blade's
            // blow well past dead, its head off; a heavy one, an arm.
            let mut charred = fatal == Some(Harm::Fire);
            if is_player
                && gib.is_none()
                && let Some(last) = h.recent.iter().rev().find(|r| r.dealt > 0.0)
            {
                let over = -h.hp;
                let off = match last.kind {
                    Harm::Fire => {
                        charred = true;
                        None
                    }
                    Harm::Slash if over >= HEAD_OFF_PAST => Some(body::parts::Limb::Head),
                    Harm::Slash | Harm::Pierce | Harm::Blunt if last.dealt >= ARM_OFF_BLOW => Some(body::parts::Limb::Arm(1)),
                    _ => None,
                };
                if let Some(limb) = off {
                    lost.push(limb);
                    cuts.write(body::wounds::Cut { target: entity, limb, dir: Vec2::new(-k.loco.facing, 0.6) });
                }
            }
            died.write(Died { kind, def: anim.def.clone(), body: k.body, facing: k.loco.facing, held: alive.get(entity).ok().and_then(|a| a.last()), sprite, worn, spin, rising: None, risen: 0, fatal, charred, empty: is_player, limbs, severed: lost, lineage: lineage_of(lineages.get(entity).ok()), marks: wounds.get(entity).map(|m| m.list.clone()).unwrap_or_default(), gib });
        }
        if let Some(&body::hurt::Bleeds(blood, much)) = bleeds
            && (is_player || !matches!(h.fatal, Some(Harm::Fire | Harm::Frost)) || sim.world.materials().phys(blood).corrosive > 0 || sim.world.materials().phys(blood).hot) {
            // A burst of real blood cells: they fly, land, run and pool.
            sim.world.splash([k.body.pos.x, k.body.pos.y], blood, (body::hurt::DEATH_BLOOD as f32 * much) as usize, 3.9);
        }
        // (A plague rat's miasma, bursting from it.)
        if let Ok(body::hurt::DeathGas(gas, r)) = gases.get(entity) {
            sim.world.apply_edit(&platypus_sim::WorldEdit::Paint { center: platypus_sim::CellPos::from_world(k.body.pos.x, k.body.pos.y), radius: *r, material: *gas, overwrite: false });
        }
        if is_player {
            deaths.0 += 1;
            commands.entity(entity).remove::<(body::elements::Burning, body::elements::Coated, body::elements::Chilled)>();
            let over = -h.hp;
            h.hp = h.max;
            if let Some(pool) = h.hearts.as_mut() {
                pool.restore_all();
            }
            // (The death screen, then back at the checkpoint: `death.rs`; a
            // scenario or a replay, where it stands, so the run goes on as
            // written.)
            if !crate::respawn::heals_in_place() {
                // The separate corpse already has the velocity of the blow.
                k.body.vel = Vec2::ZERO;
                k.prev_pos = k.body.pos;
                crate::death::retire(&mut commands, entity, &h);
                player_died.write(crate::death::PlayerDied { at: k.body.pos, over });
            }
        } else {
            commands.entity(entity).despawn();
        }
    }
}

/// Ticks the player's Silksong-style `HeartPool`: decays post-hit `invuln`,
/// heals back safe partial `crack` damage once clean, and fires Hollow Knight-style
/// impact hitstop, camera shake, radial crack bursts, and bespoke hit/clang foley!
fn tick_heart_pool(
    mut q: Query<(&Kinematics, &mut Health)>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    mut stop: ResMut<crate::combat::HitStop>,
    mut trauma: ResMut<crate::fx::Trauma>,
) {
    static CLANG_SPARKS: std::sync::LazyLock<crate::magic::runes::Emitter> = std::sync::LazyLock::new(|| crate::magic::runes::Emitter {
        count: 1.0,
        life: (0.22, 0.48),
        colors: vec![(236, 242, 255), (186, 198, 220), (255, 224, 152)],
        speed: 112.0,
        spread: std::f32::consts::PI,
        gravity: 240.0,
        drag: 2.2,
        size: 1.5,
        jitter: 14.0,
        glow: true,
    });
    static HEART_HIT_BURST: std::sync::LazyLock<crate::magic::runes::Emitter> = std::sync::LazyLock::new(|| crate::magic::runes::Emitter {
        count: 1.0,
        life: (0.16, 0.42),
        colors: vec![(255, 248, 244), (242, 64, 72), (146, 22, 32)],
        speed: 145.0,
        spread: std::f32::consts::PI,
        gravity: 90.0,
        drag: 3.4,
        size: 2.0,
        jitter: 18.0,
        glow: true,
    });
    static SHATTER_SPARKS: std::sync::LazyLock<crate::magic::runes::Emitter> = std::sync::LazyLock::new(|| crate::magic::runes::Emitter {
        count: 1.0,
        life: (0.28, 0.55),
        colors: vec![(248, 92, 64), (255, 192, 74), (210, 44, 52)],
        speed: 88.0,
        spread: std::f32::consts::PI,
        gravity: 160.0,
        drag: 2.0,
        size: 1.6,
        jitter: 10.0,
        glow: true,
    });
    for (k, mut h) in &mut q {
        let Some(pool) = h.hearts.as_mut() else { continue };
        pool.pressure_cooldown = (pool.pressure_cooldown - DT).max(0.0);
        pool.rubble_quiet = (pool.rubble_quiet - DT).max(0.0);
        if pool.invuln > 0.0 {
            pool.invuln = (pool.invuln - DT).max(0.0);
        }
        if pool.muffle > 0.0 {
            pool.muffle = (pool.muffle - DT).max(0.0);
        }
        pool.crack_calm += DT;
        if pool.crack_calm >= CRACK_CALM_SECS && pool.crack > 0.0 {
            pool.crack = (pool.crack - CRACK_RECOVER_RATE * DT).max(0.0);
            if pool.crack <= 0.0 {
                pool.crack_kind = None;
                pool.crack_bypasses_steel = false;
            }
        }
        let red_hit = std::mem::take(&mut pool.pending_red_hit);
        let steel_hit = std::mem::take(&mut pool.pending_steel_hit);
        if red_hit > 0 {
            let heavy = red_hit >= 2;
            let dur = if heavy { 0.68 } else { 0.48 };
            pool.muffle = pool.muffle.max(dur);
            pool.muffle_peak = pool.muffle_peak.max(dur);
            stop.hit(if heavy { 0.095 } else { 0.06 });
            trauma.0 = (trauma.0 + if heavy { 0.46 } else { 0.28 }).min(1.0);
            let pitch = if heavy { 0.84 } else { 1.0 };
            let vol = if heavy { 1.12 } else { 1.0 };
            sounds.write(crate::sound::PlaySound::direct("player_heart_hit").pitch(pitch).volume(vol));
            sparks.emit(&HEART_HIT_BURST, if heavy { 26 } else { 16 }, k.body.pos, Vec2::Y, k.body.vel * 0.2);
        } else if steel_hit > 0 {
            let heavy = steel_hit >= 2;
            let dur = if heavy { 0.42 } else { 0.28 };
            pool.muffle = pool.muffle.max(dur);
            pool.muffle_peak = pool.muffle_peak.max(dur);
            stop.hit(if heavy { 0.07 } else { 0.045 });
            trauma.0 = (trauma.0 + if heavy { 0.30 } else { 0.18 }).min(1.0);
            let pitch = if heavy { 0.86 } else { 1.0 };
            sounds.write(crate::sound::PlaySound::direct("player_steel_hit").pitch(pitch));
        }
        if pool.pending_clang {
            pool.pending_clang = false;
            if steel_hit == 0 {
                sounds.write(crate::sound::PlaySound::direct("armor_clang"));
            }
            sparks.emit(&CLANG_SPARKS, 14, k.body.pos, Vec2::Y, k.body.vel * 0.25);
        }
        if pool.pending_shatter.take().is_some() {
            pool.muffle = pool.muffle.max(0.38);
            pool.muffle_peak = pool.muffle_peak.max(0.38);
            stop.hit(0.045);
            trauma.0 = (trauma.0 + 0.22).min(1.0);
            sounds.write(crate::sound::PlaySound::direct("heart_shatter"));
            sparks.emit(&SHATTER_SPARKS, 12, k.body.pos, Vec2::Y, k.body.vel * 0.2);
        }
    }
}

/// How solid it's drawn just after a hit (1: whole).
pub(crate) fn blink_alpha(h: &Health) -> f32 {
    let inv = h.hearts.as_ref().map_or(0.0, |p| p.invuln);
    if inv > 0.0 { 0.48 + 0.52 * ((inv * 24.0).sin() * 0.5 + 0.5) } else { 1.0 }
}

/// Crisp Silksong-style translucency pulse on the player sprite during post-hit
/// invulnerability frames so the player immediately feels their safe window.
fn invuln_blink(
    player: Query<(&Health, &Children, Option<&ghosts::Terrified>), With<player::LocalPlayer>>,
    mut sprites: Query<&mut Sprite, body::elements::BodySprites>,
) {
    let Ok((h, children, terror)) = player.single() else { return };
    // (Frozen with fright, it's all there: you see it shake.)
    let alpha = if terror.is_some_and(|t| t.held()) { 1.0 } else { blink_alpha(h) };
    for child in children.iter() {
        if let Ok(mut s) = sprites.get_mut(child) {
            s.color = s.color.with_alpha(alpha);
        }
    }
}

/// Where `interpolate` will draw it this frame (`over`: how far between
/// ticks it is).
pub(crate) fn drawn(k: &Kinematics, ease: Option<&StepEase>, over: f32, dt: f32) -> Vec2 {
    let e = ease.map_or(0.0, |e| e.0);
    k.prev_pos.lerp(k.body.pos, over) + Vec2::Y * e.signum() * (e.abs() - eased(e, dt)).max(0.0)
}

/// Render between the last two ticks so 120 Hz displays stay smooth.
/// (Paused, as the arena pauses to step a tick at a time: where it is now.)
pub(crate) fn interpolate(time: Res<Time<Fixed>>, virt: Res<Time<Virtual>>, mut q: Query<(&Kinematics, &mut Transform, Option<&mut StepEase>)>, zoom: Res<crate::camera::Zoom>, window: Option<Single<&Window, With<bevy::window::PrimaryWindow>>>) {
    let a = if virt.is_paused() { 1.0 } else { time.overstep_fraction() };
    let grid = uneven(zoom.0, window.filter(|_| !crate::camera::offscreen()).map_or(1.0, |w| w.scale_factor()));
    let dt = virt.delta_secs();
    for (k, mut tf, ease) in &mut q {
        let p = k.prev_pos.lerp(k.body.pos, a);
        tf.translation.x = p.x;
        tf.translation.y = p.y;
        // (A step: drawn going to it.)
        if let Some(mut e) = ease
            && e.0 != 0.0
        {
            let go = eased(e.0, dt);
            e.0 = if e.0 < 0.0 { (e.0 + go).min(0.0) } else { (e.0 - go).max(0.0) };
            tf.translation.y += e.0;
        }
        if let Some(px) = grid {
            tf.translation.x = (tf.translation.x * px).round() / px;
            tf.translation.y = (tf.translation.y * px).round() / px;
        }
    }
}

/// The screen's pixels to a cell, if that's not a whole number (2.5 on a
/// screen with one pixel to the window's one): a cell's two pixels or
/// three, by where it lies on them, and what moved by less than a pixel had
/// its cells swell and shrink as it went. Drawn on whole pixels, each keeps
/// the size it has.
fn uneven(zoom: f32, scale: f32) -> Option<f32> {
    let px = zoom * scale;
    (px.fract() > 0.01 && px.fract() < 0.99).then_some(px)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_uneven_levels_are_drawn_on_whole_pixels() {
        assert_eq!(uneven(2.5, 1.0), Some(2.5));
        assert_eq!(uneven(1.5, 1.0), Some(1.5));
        for (zoom, scale) in [(2.0, 1.0), (3.0, 1.0), (2.5, 2.0), (3.5, 2.0)] {
            assert_eq!(uneven(zoom, scale), None);
        }
    }

    #[test]
    fn the_player_comes_before_any_villager() {
        assert!(Team::Player.off(900.0) < Team::Villager.off(1.0));
        assert!(Team::Villager.off(1.0) < Team::Villager.off(2.0));
    }

    #[test]
    fn shut_to_magic_a_blade_still_hurts_and_shut_nothing_does() {
        let hurt = |shut: Shut, harm: Harm| {
            let mut h = Health { shut, ..Health::new(100.0) };
            h.harm(20.0, harm);
            100.0 - h.hp
        };
        assert!(hurt(Shut::Open, Harm::Fire) > 0.0 && hurt(Shut::Open, Harm::Slash) > 0.0);
        assert!(hurt(Shut::Magic, Harm::Fire) == 0.0 && hurt(Shut::Magic, Harm::Slash) > 0.0);
        assert!(hurt(Shut::All, Harm::Fire) == 0.0 && hurt(Shut::All, Harm::Slash) == 0.0);
    }

    #[test]
    fn separation_never_prevents_touch_or_strike_enemies_from_hitting_player() {
        let player = Vec2::new(5.5, 14.5);
        // Pure Touch attackers (rats, lithe rats, slimes, spiderlings):
        // combat::touch triggers at <= half_a + half_b + 0.75.
        for (name, half) in [
            ("rat", Vec2::new(14.0, 7.0)),
            ("rat_lithe", Vec2::new(8.5, 6.5)),
            ("slime", Vec2::new(10.5, 7.5)),
            ("spiderling", Vec2::new(4.0, 3.0)),
        ] {
            let s = combat_spacing(player, half, true, AttackStyle::TouchOnly);
            let touch_max = player.x + half.x + 0.75;
            assert!(s <= touch_max - 1.0, "{name} spacing ({s}) must stay strictly inside touch hitbox ({touch_max})");
            assert!(s >= player.x + half.x - 1.0, "{name} spacing ({s}) must keep flush contact without center overlap");
        }
        // Move-strike beasts (spiders, mimics, centipedes):
        let spider_s = combat_spacing(player, Vec2::new(12.0, 9.0), true, AttackStyle::MoveStrike);
        assert!(spider_s < 20.0 + 10.0 + player.x, "spider bite must reach past spacing ({spider_s})");
        let mimic_s = combat_spacing(player, Vec2::new(8.0, 8.0), true, AttackStyle::MoveStrike);
        assert!(mimic_s < 9.0 + 10.0 + player.x, "mimic chomp must reach past spacing ({mimic_s})");

        // Armed humanoids (skeletons, zombies): wide visual stance yet strictly inside swing reach!
        let skel_s = combat_spacing(player, Vec2::new(5.5, 14.5), true, AttackStyle::Swing(34.0));
        assert!(skel_s >= 24.0 && skel_s <= 31.0, "skeleton fights at clean sword range ({skel_s})");
        let zomb_s = combat_spacing(player, Vec2::new(4.5, 9.5), true, AttackStyle::Swing(29.0));
        assert!(zomb_s >= 24.0 && zomb_s <= 26.5, "zombie fights at clean claw range ({zomb_s})");
    }

    fn hazard_room() -> (App, Entity) {
        use platypus_sim::{MaterialTable, Cell, Chunk, ChunkPos};
        let mats = std::sync::Arc::new(MaterialTable::from_ron(include_str!("../../../../assets/data/materials.ron")).unwrap());
        let mut world = World::new(1, mats.clone());
        world.insert_chunk(Chunk::filled(ChunkPos::new(0, 0), Cell::AIR));
        let generator = std::sync::Arc::new(platypus_worldgen::FlatGen { width_chunks: 1, height_chunks: 1, floor: 1, stone: mats.expect_id("stone") });
        let mut app = App::new();
        app.insert_resource(SimWorld { world, generator, store: Default::default() });
        let pos = Vec2::splat(32.0);
        let player = app.world_mut().spawn((
            Kinematics { body: Body::new(pos, Vec2::new(4.0, 8.0)), loco: Locomotion::default(), prev_pos: pos },
            Health { hearts: Some(HeartPool::default()), ..Health::new(100.0) },
            player::LocalPlayer { standing_half: 4.0 },
        )).id();
        (app, player)
    }

    #[test]
    fn coins_and_stray_splinters_are_safe_and_a_stone_shower_hits_once() {
        use bevy::ecs::system::RunSystemOnce;
        let (mut app, e) = hazard_room();
        for (kind, count, hp) in [("gold", 20, 100.0), ("stone", 1, 100.0), ("water", 1, 100.0), ("stone", 45, 80.0), ("stone", 45, 80.0)] {
            let mut sim = app.world_mut().resource_mut::<SimWorld>();
            let cell = platypus_sim::Cell::new(sim.materials().expect_id(kind), 0);
            for _ in 0..count {
                sim.world.emit(platypus_sim::Particle::new([32.0, 32.0], [12.0, 0.0], cell, 90, platypus_sim::Landing::Settle));
            }
            app.world_mut().run_system_once(pelted).unwrap();
            assert_eq!(app.world().get::<Health>(e).unwrap().hp, hp, "{kind}");
            let speed = app.world().get::<Kinematics>(e).unwrap().body.vel.length();
            assert!(speed <= if hp == 100.0 { 0.0 } else { 85.01 });
            // Later debris can arrive after the general hit protection expires.
            app.world_mut().get_mut::<Health>(e).unwrap().hearts.as_mut().unwrap().invuln = 0.0;
        }
    }

    #[test]
    fn surviving_walls_shield_people_and_fuses_and_a_chain_has_a_delay() {
        use crate::creatures::custom::explosive::Explosive;
        use crate::fx::Explosion;
        let (mut app, e) = hazard_room();
        app.init_resource::<crate::death::NamedBlasts>().init_resource::<crate::magic::ward::Wards>().add_message::<Explosion>().add_systems(Update, blasted);
        let pos = Vec2::new(36.0, 32.0);
        let charge = app.world_mut().spawn((
            Kinematics { body: Body::new(pos, Vec2::splat(3.0)), loco: Locomotion::default(), prev_pos: pos },
            Health::new(8.0), Explosive::default(),
        )).id();
        let blast = Explosion { at: Vec2::new(10.0, 32.0), radius: 66.0, power: 180.0 };
        let stone = app.world().resource::<SimWorld>().materials().expect_id("stone");
        for blocked in [true, false] {
            let mut sim = app.world_mut().resource_mut::<SimWorld>();
            sim.world.set(CellPos::new(20, 32), if blocked { platypus_sim::Cell::new(stone, 0) } else { platypus_sim::Cell::AIR });
            app.world_mut().write_message(blast);
            app.update();
            assert_eq!(app.world().get::<Health>(e).unwrap().hp == 100.0, blocked);
            assert_eq!(app.world().get::<Explosive>(charge).unwrap().lit.is_none(), blocked);
            assert_eq!(app.world().get::<Health>(charge).unwrap().hp, 8.0);
        }
        assert_eq!(blast_damage(255.0, 0.2, true), 0.0);
        assert!(blast_damage(180.0, 1.0, true) >= 88.0);
        let mut x = app.world_mut().get_mut::<Explosive>(charge).unwrap();
        x.lit = Some(0.25);
        x.light();
        assert_eq!(x.lit, Some(0.25));
    }

    #[test]
    fn heart_pool_quantizes_hits_caps_massive_blasts_and_grants_invuln() {
        let mut h = Health { hearts: Some(HeartPool::default()), ..Health::new(100.0) };
        h.ward.taken = 2.4; // Wayfarer difficulty baseline
        // Regular skeleton (9) and armoured skeleton longsword (24) both deal 1 Heart on Wayfarer!
        assert_eq!(h.harm(24.0, Harm::Slash), HEART_HP);
        assert_eq!(h.hp, 80.0);
        assert_eq!(h.hearts.as_ref().unwrap().pending_red_hit, 1);
        assert!(h.hearts.as_ref().unwrap().invuln >= 0.9);
        // Second rapid hit inside i-frame window deals 0 damage!
        assert_eq!(h.harm(50.0, Harm::Blunt), 0.0);
        assert_eq!(h.hp, 80.0);
        // Clear i-frames, take Fallen Templar heavy chop (40) -> 2 Hearts!
        h.hearts.as_mut().unwrap().invuln = 0.0;
        assert_eq!(h.harm(40.0, Harm::Slash), 2.0 * HEART_HP);
        assert_eq!(h.hp, 40.0);
        // Reset full, take massive point-blank explosion (180 raw) -> capped at 3 hearts max!
        h.hp = 100.0;
        h.hearts.as_mut().unwrap().invuln = 0.0;
        assert_eq!(h.harm(180.0, Harm::Blunt), 3.0 * HEART_HP);
        assert_eq!(h.hp, 40.0, "massive blast capped at 3 hearts so 5-heart player survives on 2 hearts from full");
    }

    #[test]
    fn steel_hearts_absorb_hits_downgrade_heavy_blows_and_resist_unequip_exploit() {
        let mut h = Health { hearts: Some(HeartPool::default()), ..Health::new(100.0) };
        h.ward.armor = 28.0; // Iron-tier heavy armour: 2 Steel Hearts + heavy-hit downgrade!
        h.hearts.as_mut().unwrap().sync_armor(h.ward.armor);
        assert_eq!(h.hearts.as_ref().unwrap().steel_max, 2);
        assert_eq!(h.hearts.as_ref().unwrap().steel(), 2);

        // Heavy 2-heart physical cleave (45 raw) downgraded to 1 heart & absorbed by Steel!
        h.harm(45.0, Harm::Slash);
        assert_eq!(h.hp, 100.0, "Steel Heart absorbed hit with zero Red HP loss");
        assert_eq!(h.hearts.as_ref().unwrap().steel(), 1);
        assert!(h.hearts.as_ref().unwrap().pending_clang);

        // Unequip & re-equip armour must NOT magically mend dented Steel Hearts!
        h.hearts.as_mut().unwrap().sync_armor(0.0);
        assert_eq!(h.hearts.as_ref().unwrap().steel(), 0);
        h.hearts.as_mut().unwrap().sync_armor(28.0);
        assert_eq!(h.hearts.as_ref().unwrap().steel(), 1, "re-equipping armour preserves steel_damage");

        // Anvil mend restores all Steel Hearts cleanly!
        assert_eq!(h.hearts.as_mut().unwrap().mend_steel(MAX_STEEL_HEARTS), 1);
        assert_eq!(h.hearts.as_ref().unwrap().steel(), 2);
    }

    #[test]
    fn cracking_heart_accumulates_dot_shatters_and_respects_resistances() {
        let mut h = Health { hearts: Some(HeartPool::default()), ..Health::new(100.0) };
        h.ward.fire = 0.5; // 50% Fire Resistance slows cracking by half!
        // Tick 20 raw fire (= 10 after 50% resist = 0.5 crack) -> no heart lost yet!
        assert_eq!(h.linger(20.0, Harm::Fire, || crate::death::Cause::of(Harm::Fire)), 0.0);
        assert_eq!(h.hp, 100.0);
        let crack = h.hearts.as_ref().unwrap().crack;
        assert!((crack - 0.5).abs() < 1e-4, "expected 0.5 crack, got {crack}");

        // Another 20 raw fire fills crack to 1.0 -> shatters 1 Red Heart!
        assert_eq!(h.linger(20.0, Harm::Fire, || crate::death::Cause::of(Harm::Fire)), HEART_HP);
        assert_eq!(h.hp, 80.0);
        assert!(h.hearts.as_ref().unwrap().pending_shatter == Some(Harm::Fire));

        // Poison bypasses Steel Hearts straight into Red Hearts!
        h.ward.armor = 25.0;
        h.hearts.as_mut().unwrap().sync_armor(25.0);
        assert_eq!(h.linger(20.0, Harm::Poison, || crate::death::Cause::of(Harm::Poison)), HEART_HP);
        assert_eq!(h.hp, 60.0);
        assert_eq!(h.hearts.as_ref().unwrap().steel(), 2, "poison bypasses Steel Hearts");
    }

    #[test]
    fn heart_vessel_expands_max_hearts_up_to_ten() {
        let mut pool = HeartPool::default();
        for _ in 0..5 {
            assert!(pool.add_vessel());
        }
        assert_eq!(BASE_HEARTS + pool.bonus_hearts, MAX_RED_HEARTS);
        assert!(!pool.add_vessel(), "capped at 10 Red Hearts");
    }
}
