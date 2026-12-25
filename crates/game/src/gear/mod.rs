//! Gear (DESIGN §7c): things worn and wielded that change their wearer's
//! stats. Any item with a `gear` block is gear: armour and trinkets are
//! written in `assets/data/gear.ron`, weapons, tools and foci keep theirs in
//! `items.ron`. Every creature has `Equipment` (the humanoids wear it; any
//! holds what's in its hand) and the `Stats` it adds up to:
//!
//! - worn: head, body, hands, legs, feet, two trinkets and a grappling hook;
//! - held: whatever's in the hand, while it's there (a sword's damage, a
//!   staff's spell power);
//! - each piece gives its own stats, and its armour's weight some more
//!   (heavy plate costs stamina and mana regen: `weights` in gear.ron).
//!
//! When what it wears changes (or the creature files do), `apply` puts the
//! stats into what they change: its health and ward, mana, stamina, poise
//! and movement. Combat and magic read the rest where they happen.

pub mod boots;
pub mod hook;
pub mod look;
pub mod roll;
pub mod shield;
pub mod stats;
pub mod storm;

use std::collections::BTreeMap;

use bevy::prelude::*;
use serde::Deserialize;

use crate::creatures::def::Creatures;
use crate::creatures::{Creature, Health, MoveStats, Ward};
use crate::combat::{Stamina, Sturdy};
use crate::data::{data_path, load_ron};
use crate::hands::items::{ItemDef, Items, Stack};
use crate::magic::Mana;
pub use stats::{Stat, Stats};

/// Where a piece of gear goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
pub enum Slot {
    Head,
    Body,
    Hands,
    Legs,
    Feet,
    /// Rings, amulets, charms: two may be worn.
    Trinket,
    /// A grappling hook (`hook.rs`), on the belt.
    Hook,
    /// A cape, a cloak (`cloth.rs`: it hangs and swings).
    Back,
    /// In the hand (the hotbar slot in use): weapons, tools, foci.
    Held,
    /// The other hand: a light (a torch, a flashlight, a lantern).
    OffHand,
    /// What a weapon fires (arrows, starmetal shot, comet rockets: an
    /// item's `ammo`), taken from these first, then from the pack.
    Ammo,
}

impl Slot {
    pub fn label(self) -> &'static str {
        match self {
            Slot::Head => "Head",
            Slot::Body => "Body",
            Slot::Hands => "Hands",
            Slot::Legs => "Legs",
            Slot::Feet => "Feet",
            Slot::Trinket => "Trinket",
            Slot::Hook => "Hook",
            Slot::Back => "Back",
            Slot::Held => "Held",
            Slot::OffHand => "Off hand",
            Slot::Ammo => "Ammo",
        }
    }
}

/// The worn slots, in order (what `Equipment::worn` holds).
/// (New slots go at the end: a save keeps them by place.)
pub const WORN: [Slot; 14] = [Slot::Head, Slot::Body, Slot::Hands, Slot::Legs, Slot::Feet, Slot::Trinket, Slot::Trinket, Slot::Hook, Slot::Back, Slot::OffHand, Slot::Ammo, Slot::Ammo, Slot::Ammo, Slot::Ammo];

/// Where the ammo slots begin in `WORN` (they're its last).
pub const AMMO_FROM: usize = 10;

/// The off hand's place in `WORN`.
pub const OFF_HAND: usize = 9;

/// How heavy a piece of armour is: what kind of fighter wears it. Its
/// weight's stats (gear.ron `weights`) come with every piece.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
pub enum Weight {
    /// Cloth: mages.
    Light,
    /// Leather: rangers.
    Medium,
    /// Mail and plate: warriors.
    Heavy,
}

/// What makes an item gear.
#[derive(Clone, Debug, Deserialize)]
pub struct GearDef {
    pub slot: Slot,
    /// Armour's weight (none: not armour).
    #[serde(default)]
    pub weight: Option<Weight>,
    /// What it gives (before any rolled bonuses).
    #[serde(default)]
    pub stats: BTreeMap<Stat, f32>,
    /// How it looks worn, on the humanoid rig (`look.rs`).
    #[serde(default)]
    pub look: Option<platypus_art::dress::Skin>,
    /// A named unique: always legendary, no random bonuses (its `stats`
    /// are all it has).
    #[serde(default)]
    pub unique: bool,
    /// A weapon's: a coating (`coatings.ron`) it leaves on what it hits
    /// (the Broodmother's Fang: venom, "acid").
    #[serde(default)]
    pub on_hit: Option<String>,
    /// Boots that fly (Terraria's rocket boots): holding jump in the air
    /// thrusts up (`boots.rs`).
    #[serde(default)]
    pub rocket: Option<RocketDef>,
    /// Boots whose double jump looses a storm (`storm.rs`).
    #[serde(default)]
    pub storm: Option<storm::StormDef>,
    /// Worn on the back: cloth that hangs and swings (`cloth.rs`).
    #[serde(default)]
    pub cape: Option<crate::cloth::ClothDef>,
    /// Occasional lift at a haunted cloak's hem, in fractions of gravity.
    #[serde(default)]
    pub cape_lift: f32,
    /// A grappling hook's rope (`hook.rs`).
    #[serde(default)]
    pub hook: Option<hook::HookDef>,
    /// A shield, in the off hand (`shield.rs`).
    #[serde(default)]
    pub shield: Option<shield::ShieldDef>,
    /// A ward, in the off hand: a repulsor round you held up (`shield.rs`).
    #[serde(default)]
    pub ward: Option<shield::WardDef>,
    /// Grants wall-slide and wall-jump when worn (Climbing Claws).
    #[serde(default)]
    pub wall_jump: bool,
}

/// Rocket boots: `time` s of thrust (refilled on landing), `thrust`
/// cells/s² against gravity up to `speed` rising, sideways up to `run`;
/// `fire`: the exhaust is flame (it burns what's under it, and lights what
/// it lands on).
#[derive(Clone, Debug, Deserialize)]
pub struct RocketDef {
    pub time: f32,
    #[serde(default = "rocket_thrust")]
    pub thrust: f32,
    #[serde(default = "rocket_speed")]
    pub speed: f32,
    /// Sideways while it fires, up to this fast (0: run speed).
    #[serde(default)]
    pub run: f32,
    #[serde(default)]
    pub fire: bool,
    /// Weightless, letting go of everything it slows you to a stop (a
    /// thruster pack's: `physics` `MovementStats::stabilise`).
    #[serde(default)]
    pub stabilise: bool,
    /// An item it burns for more (sunstone), and how many seconds of thrust
    /// one gives (`pack::refuel`): used as it runs low, from the pack.
    #[serde(default)]
    pub fuel: Option<(String, f32)>,
}

fn rocket_thrust() -> f32 {
    3900.0
}

fn rocket_speed() -> f32 {
    345.0
}

/// gear.ron: what armour's weight costs, the rarities and the bonuses
/// gear can roll, and the gear itself (items, as in items.ron).
#[derive(Clone, Debug, Deserialize)]
pub struct GearFile {
    #[serde(default)]
    pub weights: BTreeMap<Weight, BTreeMap<Stat, f32>>,
    pub rarities: Vec<roll::Rarity>,
    #[serde(default)]
    pub bonuses: Vec<roll::Bonus>,
    pub items: Vec<ItemDef>,
}

pub fn load() -> GearFile {
    load_ron(&data_path("gear.ron")).unwrap_or_else(|e| panic!("{e}"))
}

/// The rules gear follows (from gear.ron).
#[derive(Resource)]
pub struct GearRules {
    pub weights: BTreeMap<Weight, BTreeMap<Stat, f32>>,
    pub rarities: Vec<roll::Rarity>,
    pub bonuses: Vec<roll::Bonus>,
}

impl GearRules {
    /// A piece's rolled bonuses (stat, amount).
    pub fn bonuses(&self, items: &Items, s: &Stack) -> Vec<(Stat, f32)> {
        roll::bonuses(&self.rarities, &self.bonuses, items.def(s.item), &s.roll).into_iter().map(|(i, v)| (self.bonuses[i].stat, v)).collect()
    }

    /// What a stack is called: gear by its roll ("Sturdy iron helm of the
    /// Bear"), anything else by its name.
    pub fn name(&self, items: &Items, s: &Stack) -> String {
        let def = items.def(s.item);
        let rolled = roll::bonuses(&self.rarities, &self.bonuses, def, &s.roll);
        roll::name(&self.bonuses, def, &rolled)
    }

    /// A piece's rarity (none: not gear).
    pub fn rarity(&self, items: &Items, s: &Stack) -> Option<&roll::Rarity> {
        items.def(s.item).gear.as_ref()?;
        self.rarities.get(s.roll.rarity as usize)
    }
}

/// What a creature wears, and what's in its hand.
#[derive(Component, Clone, Debug, Default)]
pub struct Equipment {
    pub worn: [Option<Stack>; WORN.len()],
    pub held: Option<Stack>,
}

impl Equipment {
    /// Does this item go in worn slot `i`?
    pub fn fits(items: &Items, i: usize, stack: &Stack) -> bool {
        let def = items.def(stack.item);
        // (A light to hold goes in the off hand, gear or not: a torch.)
        def.gear.as_ref().is_some_and(|g| WORN.get(i) == Some(&g.slot)) || (i == OFF_HAND && def.light.is_some_and(|l| l.held())) || (WORN.get(i) == Some(&Slot::Ammo) && def.ammo.is_some())
    }

    /// One round of ammo of `kind` (an item's `ammo`) taken: from the ammo
    /// slots first (the first that has some), then the pack. What was
    /// taken, or none (out of it).
    pub fn take_ammo(&mut self, inv: Option<&mut crate::hands::items::Inventory>, items: &Items, kind: &str) -> Option<crate::hands::items::ItemId> {
        let is = |s: &Stack| items.def(s.item).ammo.as_deref() == Some(kind);
        for slot in self.worn[AMMO_FROM..].iter_mut() {
            if let Some(s) = slot.as_mut()
                && is(s)
            {
                let item = s.item;
                let unit = items.unit(item);
                s.count = s.count.saturating_sub(unit);
                if s.count == 0 {
                    *slot = None;
                }
                return Some(item);
            }
        }
        let inv = inv?;
        let item = inv.slots.iter().flatten().find(|s| is(s)).map(|s| s.item)?;
        inv.take_item(items, item, 1).then_some(item)
    }

    /// How many rounds of `kind` there are (the ammo slots and the pack).
    pub fn ammo_count(&self, inv: Option<&crate::hands::items::Inventory>, items: &Items, kind: &str) -> u32 {
        let is = |s: &&Stack| items.def(s.item).ammo.as_deref() == Some(kind);
        let n: u32 = self.worn[AMMO_FROM..].iter().flatten().filter(is).map(|s| s.count / items.unit(s.item).max(1)).sum();
        n + inv.map_or(0, |inv| inv.slots.iter().flatten().filter(is).map(|s| s.count / items.unit(s.item).max(1)).sum())
    }

    /// The worn slot an item would go in: an empty one of its kind first.
    pub fn slot_for(&self, items: &Items, stack: &Stack) -> Option<usize> {
        let fits: Vec<usize> = (0..WORN.len()).filter(|&i| Self::fits(items, i, stack)).collect();
        fits.iter().copied().find(|&i| self.worn[i].is_none()).or(fits.first().copied())
    }

    /// Everything it has on it that counts: what it wears, and what it holds
    /// if that's held gear.
    pub fn pieces<'a>(&'a self, items: &'a Items) -> impl Iterator<Item = &'a Stack> + 'a {
        let held = self.held.iter().filter(|s| items.def(s.item).gear.as_ref().is_some_and(|g| g.slot == Slot::Held));
        self.worn.iter().flatten().chain(held)
    }

    /// Its stats, added up.
    pub fn total(&self, items: &Items, rules: &GearRules) -> Stats {
        let mut total = Stats::default();
        for s in self.pieces(items) {
            add_piece(&mut total, items, rules, s);
        }
        total
    }
}

/// One piece's stats (its own, its rolled bonuses and its weight's) into
/// `into`.
pub fn add_piece(into: &mut Stats, items: &Items, rules: &GearRules, s: &Stack) {
    let Some(g) = &items.def(s.item).gear else { return };
    for (&stat, &v) in &g.stats {
        into.add(stat, v);
    }
    for (stat, v) in rules.bonuses(items, s) {
        into.add(stat, v);
    }
    if let Some(w) = g.weight.and_then(|w| rules.weights.get(&w)) {
        for (&stat, &v) in w {
            into.add(stat, v);
        }
    }
}

/// One piece's stats alone (a tooltip's).
pub fn piece_stats(items: &Items, rules: &GearRules, s: &Stack) -> Stats {
    let mut st = Stats::default();
    add_piece(&mut st, items, rules, s);
    st
}

pub struct GearPlugin;

impl Plugin for GearPlugin {
    fn build(&self, app: &mut App) {
        storm::build(app);
        let file = load();
        app.insert_resource(GearRules { weights: file.weights, rarities: file.rarities, bonuses: file.bonuses })
            .init_resource::<look::Wardrobe>()
            .add_systems(Update, (outfit, apply, look::dress).chain().after(crate::creatures::def::hot_reload_creatures))
            .init_resource::<hook::RopeCanvas>()
            .init_resource::<hook::GunCanvas>()
            .add_systems(Update, (shield::raise, shield::ward, shield::draw).chain())
            .add_systems(PostUpdate, boots::lean.after(crate::zerog::turn).before(bevy::transform::TransformSystems::Propagate))
.init_resource::<hook::HarpoonInHand>()
            .add_systems(FixedUpdate, boots::refuel.before(crate::creatures::move_creatures).in_set(crate::world::TickSet::Bodies))
            .add_systems(FixedUpdate, (boots::exhaust.in_set(crate::world::TickSet::Bodies), hook::rope.in_set(crate::world::TickSet::Bodies).before(crate::creatures::move_creatures)))
            .add_systems(Update, hook::let_go.after(crate::death::DeathSet))
            .add_systems(PostUpdate, (hook::draw, hook::draw_guns).after(crate::creatures::interpolate).before(bevy::transform::TransformSystems::Propagate));
    }
}

/// Stamina regen with nothing on (`Stamina::new`'s).
const STAMINA_REGEN: f32 = 45.0;

type Wearer<'a> = (
    &'a Creature,
    Ref<'a, Equipment>,
    &'a mut Stats,
    &'a mut Health,
    &'a mut MoveStats,
    Option<&'a mut Stamina>,
    Option<&'a mut Mana>,
    Option<&'a mut Sturdy>,
    Option<&'a crate::creatures::body::parts::Severed>,
    Option<&'a crate::creatures::Pace>,
    Option<&'a crate::creatures::body::goo::Mass>,
);

/// Each piece of heavy armour worn, this much faster sinking in water (a
/// full set: 30 %).
const HEAVY_SINKS: f32 = 0.06;

/// What a creature wears changed (or its kind did, or it just got mana):
/// add its stats up again and put them where they go.
pub(crate) fn apply(items: Option<Res<Items>>, rules: Res<GearRules>, creatures: Res<Creatures>, mut q: Query<Wearer>) {
    let Some(items) = items else { return };
    let all = creatures.is_changed() || items.is_added();
    for (c, eq, mut stats, mut health, mut moves, stamina, mana, sturdy, severed, pace, mass) in &mut q {
        let mana_new = mana.as_ref().is_some_and(|m| m.is_added());
        if !(all || eq.is_changed() || mana_new) {
            continue;
        }
        let Some(def) = creatures.get(&c.kind) else { continue };
        let total = eq.total(&items, &rules);
        let armor_total = total.get(Stat::Armor);
        let max = if let Some(pool) = health.hearts.as_mut() {
            pool.sync_armor(armor_total);
            let gear_hearts = (total.get(Stat::Health) / crate::creatures::HEART_HP).floor().max(0.0) as u8;
            let total_hearts = (crate::creatures::BASE_HEARTS + pool.bonus_hearts + gear_hearts).min(crate::creatures::MAX_RED_HEARTS);
            total_hearts as f32 * crate::creatures::HEART_HP
        } else {
            ((def.health + total.get(Stat::Health)) * mass.map_or(1.0, |m| m.0)).max(1.0)
        };
        if max > health.max {
            health.hp += max - health.max;
        }
        health.max = max;
        health.hp = health.hp.min(max);
        health.ward = Ward {
            armor: armor_total,
            fire: total.share(Stat::FireResist, 0.9),
            frost: total.share(Stat::FrostResist, 0.9),
            storm: total.share(Stat::StormResist, 0.9),
            acid: total.share(Stat::AcidResist, 0.9),
            fall: total.share(Stat::FallResist, 0.9),
            taken: health.ward.taken,
            lingers: health.ward.lingers,
            drunk_fire: health.ward.drunk_fire,
            antidote: health.ward.antidote,
        };
        let mut m = def.movement.clone();
        // (Heavy armour sinks: each piece of it this much faster in water.)
        let heavy = eq.pieces(&items).filter(|s| items.def(s.item).gear.as_ref().is_some_and(|g| g.weight == Some(Weight::Heavy))).count();
        m.swim_max_fall *= 1.0 + HEAVY_SINKS * heavy as f32;
        m.swim_stroke *= total.mult(Stat::SwimSpeed);
        m.run_speed *= total.mult(Stat::MoveSpeed) * pace.map_or(1.0, |p| p.0);
        m.jump_height *= total.mult(Stat::JumpHeight);
        m.air_jumps = (m.air_jumps as f32 + total.get(Stat::AirJumps)).round().clamp(0.0, 9.0) as u8;
        m.wall_jump = m.wall_jump || eq.pieces(&items).any(|s| items.def(s.item).gear.as_ref().is_some_and(|g| g.wall_jump));
        // Rocket boots (the best worn).
        if let Some(r) = eq.pieces(&items).filter_map(|s| items.def(s.item).gear.as_ref()?.rocket.as_ref()).max_by(|a, b| a.time.total_cmp(&b.time)) {
            m.rocket_time = r.time;
            m.rocket_thrust = r.thrust;
            m.rocket_speed = r.speed;
            m.rocket_run = r.run;
            m.stabilise = r.stabilise;
        }
        // (And slower for what it's lost: `wounds`.)
        if let (Some(legs), Some(lost)) = (def.legs.as_ref(), severed) {
            m = crate::creatures::body::wounds::crippled(&m, legs, &lost.0);
        }
        moves.0 = m;
        if let (Some(mut st), Some(base)) = (stamina, def.stamina) {
            st.max = (base + total.get(Stat::Stamina)).max(1.0);
            st.cur = st.cur.min(st.max);
            st.regen = STAMINA_REGEN * total.mult(Stat::StaminaRegen);
        }
        if let Some(mut s) = sturdy {
            s.poise = def.poise + total.get(Stat::Poise);
        }
        // (A caster's mana, from `Mana::default`.)
        if let Some(mut mp) = mana {
            let base = Mana::default();
            mp.max = (base.max + total.get(Stat::Mana)).max(1.0);
            mp.cur = mp.cur.min(mp.max);
            mp.regen = base.regen * total.mult(Stat::ManaRegen);
        }
        *stats = total;
    }
}

type NewCreature = (Added<Creature>, Without<crate::creatures::player::LocalPlayer>, Without<crate::creatures::body::rise::Outfitted>);

/// A creature just come into the world is armed and dressed: the item of the
/// weapon it holds (if there is one: it's held gear, and on its body when it
/// dies), and whatever of its `wears` its chances give it, each rolled as
/// found where it stands.
fn outfit(
    items: Option<Res<Items>>,
    rules: Res<GearRules>,
    creatures: Res<Creatures>,
    chests: Res<crate::hands::chests::Chests>,
    sim: Res<crate::world::SimWorld>,
    mut q: Query<(Entity, &Creature, &mut Equipment, &crate::creatures::Kinematics), NewCreature>,
    ids: Query<&crate::creatures::Stable>,
) {
    use crate::hands::items::{ItemId, Use};
    let Some(items) = items else { return };
    for (e, c, mut eq, k) in &mut q {
        let Some(def) = creatures.get(&c.kind) else { continue };
        let level = chests.level_at(&sim.world, k.body.pos);
        let mut rng = platypus_sim::rng::Rng::seeded(&[sim.world.seed(), sim.world.tick(), crate::creatures::stable(&ids, e), 0x0F17]);
        let roll = |item: ItemId, rng: &mut platypus_sim::rng::Rng| Stack { roll: roll::roll(&rules.rarities, items.def(item), level, 0.0, rng), ..Stack::new(item, 1) };
        if eq.held.is_none()
            && let Some(w) = &def.weapon
            && let Some(item) = (0..items.len()).map(|i| ItemId(i as u16)).find(|&i| {
                let d = items.def(i);
                matches!(&d.use_, Use::Melee(id) | Use::Bow(id) if id == w) && d.gear.as_ref().is_some_and(|g| !g.unique)
            })
        {
            eq.held = Some(roll(item, &mut rng));
        }
        for (id, chance) in &def.wears {
            let Some(item) = items.id(id) else {
                warn!("{}: wears no such item `{id}`", c.kind);
                continue;
            };
            if (rng.next_u32() as f32 / u32::MAX as f32) >= *chance {
                continue;
            }
            let stack = roll(item, &mut rng);
            if let Some(i) = (0..WORN.len()).find(|&i| eq.worn[i].is_none() && Equipment::fits(&items, i, &stack)) {
                eq.worn[i] = Some(stack);
            }
        }
    }
}
