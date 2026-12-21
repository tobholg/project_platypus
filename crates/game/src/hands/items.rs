//! Items (DESIGN §5): what goes in inventories, lies on the ground and sits in
//! chests. Made things (tools, torches, bombs) are data in
//! `assets/data/items.ron`; every solid or powder material also has a block
//! item, made from the materials table, so anything you mine you can carry
//! and place again.

use std::collections::HashMap;

use bevy::prelude::*;
use platypus_sim::{BLOCK, Kind, MaterialId, MaterialTable};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ItemId(pub u16);

/// What using an item does.
#[derive(Clone, Debug, Deserialize)]
pub enum Use {
    /// Mines blocks: the playfield (a pickaxe) or, with `back`, the
    /// background (an axe: trees, walls). `power` damage a hit, `speed` hits a
    /// second, up to `tier` hardness, within `reach` blocks. A pickaxe with an
    /// `area` (cells, a radius) has a second mode (C): it takes a round bite
    /// that size out of the rock nearest you, toward the cursor.
    Mine {
        back: bool,
        power: u8,
        tier: u8,
        speed: f32,
        reach: f32,
        #[serde(default)]
        area: f32,
    },
    /// Throw one toward the cursor.
    Throw(Throwable),
    /// Plant one on a block face within reach: it lights the place up.
    Torch,
    /// A hammer: a click makes the block of a building material under the
    /// cursor (within `reach` blocks) its next shape: half, the ramps,
    /// whole again (`platypus_sim::look::Shape`). The block in front, else
    /// the wall behind.
    Hammer {
        #[serde(default = "hammer_reach")]
        reach: f32,
    },
    /// Place a chest (the `chest` material's cells; the game keeps what's in
    /// it).
    Chest,
    /// A door: six blocks of `door` set in a gap on a floor (right-click
    /// one to open or shut it).
    Door,
    /// Place a crafting station (`crafting.ron`, by id): furniture that
    /// recipes are made at.
    Station(String),
    /// A focus (a wand, a staff): it holds its spells (`spells.ron`), the
    /// left button casting the first toward the cursor, the right button
    /// the second (a staff's; a wand's one spell again, "alt": force
    /// pulls). One found in the world rolls its spells instead: a wand one,
    /// a staff two, of its element (any, if it has none) up to its `tier`;
    /// unless it's `fixed` (a wand of one spell: it always holds that).
    Focus {
        tier: u8,
        #[serde(default)]
        element: Option<crate::magic::Element>,
        #[serde(default)]
        spells: Vec<String>,
        #[serde(default)]
        fixed: bool,
    },
    /// A weapon held in the hand (`weapons.ron`): the left button swings it
    /// at the cursor, holding it keeps swinging through the combo.
    Melee(String),
    /// A bow (`weapons.ron`): hold the left button to draw, let go to loose
    /// an arrow at the cursor (it takes one of your arrows).
    Bow(String),
    /// A potion (`potion.rs`): click it (or H, the first healing one
    /// carried) to drink it: `heal` health back over `over` seconds (0: at
    /// once), then `sickness` seconds when no healing potion works; and its
    /// `effect`, if it has one.
    Potion {
        #[serde(default)]
        heal: f32,
        #[serde(default)]
        over: f32,
        #[serde(default = "potion_sickness")]
        sickness: f32,
        #[serde(default)]
        effect: Option<crate::potion::Effect>,
        /// Eaten, not drunk (a raw herb): potion sickness doesn't stop it,
        /// it brings none, and it won't cut short a bigger mending.
        #[serde(default)]
        eaten: bool,
    },
    /// Field armour repair (`potion.rs`): mends `repair` dented Steel Hearts.
    ArmorPatch {
        #[serde(default = "one_u8")]
        repair: u8,
    },
    /// Permanent dark-fantasy relic vessel (`potion.rs`): claims `+1` max Red Heart (up to 10).
    HeartVessel,
    /// A vessel for liquids (a ladle, a bucket, a flask): the right button
    /// fills it (scooping the liquid at the cursor, or, at a furnace, melting
    /// bars and ore from the pack into it), the left pours it toward the
    /// cursor. It `holds` so many cells of one liquid; molten metal only if
    /// it's `hot`, acid only if it's `acidproof`.
    Vessel {
        holds: u32,
        #[serde(default)]
        hot: bool,
        #[serde(default)]
        acidproof: bool,
    },
    /// A gun (`guns.rs`): the left button fires `shot` (a spell in
    /// spells.ron: what flies, what it does) at the cursor, a round of
    /// `ammo` each (an item's `ammo`, from the ammo slots, then the pack),
    /// `rate` shots a second, held down with `auto`, a press each without;
    /// `spread` degrees either side; `kick` pushes you back each shot
    /// (weightless, it moves you).
    Gun {
        shot: String,
        ammo: String,
        rate: f32,
        #[serde(default)]
        auto: bool,
        #[serde(default)]
        spread: f32,
        #[serde(default)]
        kick: f32,
        #[serde(default)]
        sound: Option<String>,
    },
    /// A block of a material (made from the materials table, not written).
    #[serde(skip)]
    Block(MaterialId),
    /// Nothing (materials, loot).
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Throwable {
    Bomb,
    Dynamite,
    Glowstick,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ItemDef {
    pub id: String,
    pub name: String,
    /// Most in one slot (in whole items; blocks: whole blocks).
    #[serde(default = "one")]
    pub stack: u32,
    /// Icon colour until items have sprites.
    pub color: (u8, u8, u8),
    #[serde(rename = "use", default = "no_use")]
    pub use_: Use,
    /// A line for its tooltip, besides what it does.
    #[serde(default)]
    pub about: Option<String>,
    /// Worn or wielded, it's gear (`gear`): where it goes, its stats, how it
    /// looks on a body.
    #[serde(default)]
    pub gear: Option<crate::gear::GearDef>,
    /// What it is to a weapon that fires it ("arrow", "shot", "comet"):
    /// it goes in the ammo slots (`gear::Slot::Ammo`), a weapon taking it
    /// from there first.
    #[serde(default)]
    pub ammo: Option<String>,
    /// Held, it glows and gives off sparks at its tip (a fire wand's
    /// embers), more while it's used.
    #[serde(default)]
    pub aura: Option<Aura>,
    /// A light to carry: worn in the off hand (a torch, a flashlight, a
    /// lantern) or on the head (a mining helmet's lamp): `light/torch.rs`.
    #[serde(default)]
    pub light: Option<crate::light::LightKind>,
    /// A block's (or bar's) material as loot: ore, gem, wood or a plain
    /// block (from materials.ron: the pick-up filters).
    #[serde(skip)]
    pub loot: platypus_sim::Loot,
    /// What sort of thing it is, where what it does doesn't say (`Items::category`).
    #[serde(default)]
    pub category: Option<Category>,
}

impl ItemDef {
    /// The ammo it fires (`ItemDef::ammo` of what it takes), if it's a
    /// weapon that fires something.
    pub fn fires(&self) -> Option<&str> {
        match &self.use_ {
            Use::Bow(_) => Some("arrow"),
            Use::Gun { ammo, .. } => Some(ammo.as_str()),
            _ => None,
        }
    }
}

/// What sort of thing an item is: the crafting panel's tabs and the order
/// quick sort lays the pack out in. Worked out from what it does (`Items::category`),
/// unless items.ron says (`category:`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
pub enum Category {
    Tools,
    Weapons,
    Armour,
    Accessories,
    Lights,
    Magic,
    Potions,
    Furniture,
    Building,
    Materials,
    Other,
}

impl Category {
    pub const ALL: [Category; 11] = [
        Category::Tools,
        Category::Weapons,
        Category::Armour,
        Category::Accessories,
        Category::Lights,
        Category::Magic,
        Category::Potions,
        Category::Furniture,
        Category::Building,
        Category::Materials,
        Category::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Tools => "Tools",
            Category::Weapons => "Weapons",
            Category::Armour => "Armour",
            Category::Accessories => "Accessories",
            Category::Lights => "Lights",
            Category::Magic => "Magic",
            Category::Potions => "Potions",
            Category::Furniture => "Furniture",
            Category::Building => "Building",
            Category::Materials => "Materials",
            Category::Other => "Other",
        }
    }
}

/// What a held thing gives off at its tip: light, and sparks (`count` of
/// them a second; `casting` times as many while it's used).
#[derive(Clone, Debug, Deserialize)]
pub struct Aura {
    pub light: (u8, u8, u8),
    #[serde(default = "aura_strength")]
    pub strength: f32,
    #[serde(default)]
    pub sparks: Option<crate::magic::runes::Emitter>,
    #[serde(default = "aura_casting")]
    pub casting: f32,
}

fn hammer_reach() -> f32 {
    6.0
}

fn one_u8() -> u8 {
    1
}

fn potion_sickness() -> f32 {
    30.0
}

fn aura_strength() -> f32 {
    0.6
}

fn aura_casting() -> f32 {
    3.0
}

fn one() -> u32 {
    1
}

fn no_use() -> Use {
    Use::None
}

#[derive(Clone, Debug, Deserialize)]
pub struct ItemsFile {
    pub items: Vec<ItemDef>,
    /// What a new player starts with: `play` in a new game, `dev` in dev
    /// mode (`mode.rs`); the rest are for the dev menu to hand out.
    #[serde(default)]
    pub kits: Vec<KitFile>,
}

/// A kit as written: its name, what's carried (item id, count) and what's
/// worn (gear ids).
#[derive(Clone, Debug, Deserialize)]
pub struct KitFile {
    pub name: String,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub carry: Vec<(String, u32)>,
    #[serde(default)]
    pub wear: Vec<String>,
    #[serde(default)]
    pub loadout: bool,
}

/// A kit: what's carried (item, whole items) and worn. A `loadout` (dev):
/// put on in place of all you have (to try a stage of the game as it
/// would be played), not added to it.
#[derive(Clone, Debug, Default)]
pub struct Kit {
    pub name: String,
    pub about: String,
    pub carry: Vec<(ItemId, u32)>,
    pub wear: Vec<ItemId>,
    pub loadout: bool,
}

/// Every item there is.
#[derive(Resource, Clone, Debug)]
pub struct Items {
    defs: Vec<ItemDef>,
    /// The materials by name (what a vessel holds is saved by name).
    materials: HashMap<String, MaterialId>,
    names: HashMap<MaterialId, String>,
    by_id: HashMap<String, ItemId>,
    blocks: HashMap<MaterialId, ItemId>,
    /// The kits, in order (`play` and `dev` among them).
    pub kits: Vec<Kit>,
}

/// Blocks count in cells (so a half-mined block isn't lost): this many make a
/// whole block.
pub const BLOCK_CELLS: u32 = (BLOCK * BLOCK) as u32;

impl Items {
    pub fn new(file: ItemsFile, mats: &MaterialTable) -> Result<Items, String> {
        let mut defs = file.items;
        for d in &defs {
            if d.gear.is_some() && d.stack > 1 {
                return Err(format!("`{}`: gear doesn't stack", d.id));
            }
        }
        for (id, def) in mats.iter() {
            let ph = mats.phys(id);
            // (A metal's block is its bar: `item`.)
            if let Some(bar) = &def.item {
                let d = defs.iter_mut().find(|d| &d.id == bar).ok_or(format!("material `{}`: no item `{bar}`", def.name))?;
                d.use_ = Use::Block(id);
                d.loot = def.loot;
                continue;
            }
            if matches!(def.kind, Kind::Static | Kind::Powder) && ph.hardness < u8::MAX && !def.counted {
                let (r, g, b) = def.colors[def.colors.len() / 2];
                let mut name = def.name.replace('_', " ");
                if let Some(first) = name.get_mut(0..1) {
                    first.make_ascii_uppercase();
                }
                defs.push(ItemDef { id: format!("block:{}", def.name), name, stack: 999, color: (r, g, b), use_: Use::Block(id), about: None, gear: None, ammo: None, aura: None, light: None, loot: def.loot, category: None });
            }
        }
        let mut by_id = HashMap::new();
        let mut blocks = HashMap::new();
        for (i, d) in defs.iter().enumerate() {
            if by_id.insert(d.id.clone(), ItemId(i as u16)).is_some() {
                return Err(format!("item `{}` is defined twice", d.id));
            }
            if let Use::Block(m) = d.use_ {
                blocks.insert(m, ItemId(i as u16));
            }
        }
        let mut kits = Vec::new();
        for k in &file.kits {
            let find = |id: &String| by_id.get(id).copied().ok_or(format!("kit `{}`: no item `{id}`", k.name));
            let carry = k.carry.iter().map(|(id, n)| find(id).map(|i| (i, *n))).collect::<Result<_, _>>()?;
            let wear = k.wear.iter().map(find).collect::<Result<_, _>>()?;
            kits.push(Kit { name: k.name.clone(), about: k.about.clone(), carry, wear, loadout: k.loadout });
        }
        for need in ["play", "dev"] {
            if !kits.iter().any(|k| k.name == need) {
                return Err(format!("no `{need}` kit"));
            }
        }
        let materials: HashMap<String, MaterialId> = mats.iter().map(|(id, d)| (d.name.clone(), id)).collect();
        let names = materials.iter().map(|(n, &id)| (id, n.clone())).collect();
        Ok(Items { defs, materials, names, by_id, blocks, kits })
    }

    /// A kit by name (`play` and `dev` are always there).
    pub fn kit(&self, name: &str) -> &Kit {
        self.kits.iter().find(|k| k.name == name).unwrap_or(&self.kits[0])
    }

    /// How many items there are (ids are 0..len).
    pub fn len(&self) -> usize {
        self.defs.len()
    }

    pub fn def(&self, id: ItemId) -> &ItemDef {
        &self.defs[id.0 as usize]
    }

    pub fn id(&self, name: &str) -> Option<ItemId> {
        self.by_id.get(name).copied()
    }

    /// A material by name, and a material's name.
    pub fn material(&self, name: &str) -> Option<MaterialId> {
        self.materials.get(name).copied()
    }

    pub fn material_name(&self, id: MaterialId) -> Option<&str> {
        self.names.get(&id).map(|s| s.as_str())
    }

    /// The block item of a material, if it has one.
    pub fn block(&self, m: MaterialId) -> Option<ItemId> {
        self.blocks.get(&m).copied()
    }

    /// How many counted units make one whole item (blocks count in cells).
    pub fn unit(&self, id: ItemId) -> u32 {
        if matches!(self.def(id).use_, Use::Block(_)) { BLOCK_CELLS } else { 1 }
    }

    /// Most units in one slot.
    pub fn stack_units(&self, id: ItemId) -> u32 {
        self.def(id).stack * self.unit(id)
    }

    /// What sort of thing an item is: what it does (a pickaxe's a tool, a
    /// focus magic), where it's worn (a helmet's armour, a ring an
    /// accessory), what its material is as loot (ore and gems are
    /// materials, the rest of the blocks building); items.ron's word first.
    pub fn category(&self, id: ItemId) -> Category {
        use crate::gear::Slot;
        let d = self.def(id);
        if let Some(c) = d.category {
            return c;
        }
        match &d.use_ {
            Use::Mine { .. } | Use::Vessel { .. } | Use::Hammer { .. } => Category::Tools,
            Use::Melee(_) | Use::Bow(_) | Use::Gun { .. } | Use::Throw(Throwable::Bomb | Throwable::Dynamite) => Category::Weapons,
            Use::Focus { .. } => Category::Magic,
            Use::Potion { .. } | Use::ArmorPatch { .. } | Use::HeartVessel => Category::Potions,
            Use::Station(_) | Use::Chest | Use::Door => Category::Furniture,
            Use::Torch | Use::Throw(Throwable::Glowstick) => Category::Lights,
            Use::Block(_) => match d.loot {
                platypus_sim::Loot::Ore | platypus_sim::Loot::Gem => Category::Materials,
                _ => Category::Building,
            },
            // (Worn: by where; a light to hold, in the off hand.)
            Use::None => match &d.gear {
                Some(g) => match g.slot {
                    Slot::Head | Slot::Body | Slot::Hands | Slot::Legs | Slot::Feet => Category::Armour,
                    Slot::Trinket | Slot::Hook | Slot::Back => Category::Accessories,
                    Slot::Held => Category::Weapons,
                    Slot::OffHand if d.light.is_some() => Category::Lights,
                    Slot::OffHand => Category::Armour,
                    Slot::Ammo => Category::Weapons,
                },
                None if d.light.is_some() => Category::Lights,
                None => Category::Materials,
            },
        }
    }
}

/// Some of one item: `count` units (cells for blocks); gear, one piece and
/// its roll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stack {
    pub item: ItemId,
    pub count: u32,
    pub roll: Roll,
    /// A vessel's contents: which liquid, how many cells.
    pub fill: Option<(MaterialId, u32)>,
}

impl Stack {
    pub fn new(item: ItemId, count: u32) -> Stack {
        Stack { item, count, roll: Roll::default(), fill: None }
    }

    /// The same item, the same roll, the same contents: they stack.
    pub fn same(&self, other: &Stack) -> bool {
        self.item == other.item && self.roll == other.roll && self.fill == other.fill
    }
}

/// What's particular to one piece of gear: how rare it is, its item level
/// (how good its bonuses are: where it was found), and the seed they're
/// rolled from (`gear::roll`: the bonuses are worked out from these, so a
/// roll is all a piece needs to carry). Nothing else has one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Roll {
    pub rarity: u8,
    pub level: u8,
    pub seed: u32,
}

/// Slots of stacks: a creature's pack, a chest. A player's first `HOTBAR`
/// slots are its hotbar (one, as Terraria's: `BARS`), the rest its pack.
#[derive(Component, Clone, Debug)]
pub struct Inventory {
    pub slots: Vec<Option<Stack>>,
}

pub const HOTBAR: usize = 10;
/// Hotbars a player has.
pub const BARS: usize = 1;

impl Inventory {
    pub fn new(slots: usize) -> Inventory {
        Inventory { slots: vec![None; slots] }
    }

    /// Put in as much as fits (topping up stacks of the same item first);
    /// returns what didn't fit.
    pub fn add(&mut self, items: &Items, stack: Stack) -> u32 {
        let max = items.stack_units(stack.item);
        let mut left = stack.count;
        for s in self.slots.iter_mut().flatten().filter(|s| s.same(&stack)) {
            let n = left.min(max.saturating_sub(s.count));
            s.count += n;
            left -= n;
        }
        for slot in self.slots.iter_mut().filter(|s| s.is_none()) {
            if left == 0 {
                break;
            }
            let n = left.min(max);
            *slot = Some(Stack { count: n, ..stack });
            left -= n;
        }
        left
    }

    /// A player's pack: what it gains goes onto stacks of the same first,
    /// then into the pack (the slots after the hotbar's `bars`), and only
    /// then into an empty hotbar slot: what you pick up doesn't push into
    /// what you've laid out in hand. What's left over comes back.
    pub fn add_to_pack(&mut self, items: &Items, stack: Stack, bars: usize) -> u32 {
        let max = items.stack_units(stack.item);
        let mut left = stack.count;
        for s in self.slots.iter_mut().flatten().filter(|s| s.same(&stack)) {
            let n = left.min(max.saturating_sub(s.count));
            s.count += n;
            left -= n;
        }
        let bars = bars.min(self.slots.len());
        let order = (bars..self.slots.len()).chain(0..bars);
        for i in order {
            if left == 0 {
                break;
            }
            if self.slots[i].is_none() {
                let n = left.min(max);
                self.slots[i] = Some(Stack { count: n, ..stack });
                left -= n;
            }
        }
        left
    }

    /// Would any of it fit?
    pub fn has_room(&self, items: &Items, stack: &Stack) -> bool {
        let max = items.stack_units(stack.item);
        self.slots.iter().any(|s| s.is_none_or(|s| s.same(stack) && s.count < max))
    }

    /// Take up to `n` units from a slot; returns how many.
    pub fn take(&mut self, slot: usize, n: u32) -> u32 {
        let Some(s) = &mut self.slots[slot] else { return 0 };
        let got = n.min(s.count);
        s.count -= got;
        if s.count == 0 {
            self.slots[slot] = None;
        }
        got
    }

    /// Take `n` of an item from wherever it is: all of them, or none.
    pub fn take_item(&mut self, items: &Items, item: ItemId, n: u32) -> bool {
        let n = n * items.unit(item);
        if self.count(item) < n {
            return false;
        }
        let mut left = n;
        for i in 0..self.slots.len() {
            if left > 0 && self.slots[i].is_some_and(|s| s.item == item) {
                left -= self.take(i, left);
            }
        }
        true
    }

    pub fn count(&self, item: ItemId) -> u32 {
        self.slots.iter().flatten().filter(|s| s.item == item).map(|s| s.count).sum()
    }

    /// Quick sort (the pack's button): the stacks in `range` merged where
    /// they're the same, then laid out from its start by category, then
    /// name (the finest gear of a kind first, then the fullest stack).
    pub fn sort(&mut self, items: &Items, range: std::ops::Range<usize>) {
        let mut all: Vec<Stack> = self.slots[range.clone()].iter_mut().filter_map(Option::take).collect();
        all.sort_by_key(|s| (items.category(s.item), items.def(s.item).name.to_lowercase(), s.item, std::cmp::Reverse((s.roll.rarity, s.roll.level)), s.roll.seed, std::cmp::Reverse(s.count)));
        // (In order, each tops up the one before it if it's the same.)
        let mut laid = Inventory::new(range.len());
        for s in all {
            laid.add(items, s);
        }
        self.slots[range].copy_from_slice(&laid.slots);
    }
}

/// Every item as written (items.ron and gear.ron), for tests.
#[cfg(test)]
pub fn test_items() -> Items {
    let mats = MaterialTable::from_ron(include_str!("../../../../assets/data/materials.ron")).unwrap();
    let mut file: ItemsFile = crate::data::parse_ron(include_str!("../../../../assets/data/items.ron")).unwrap();
    let gear: crate::gear::GearFile = crate::data::parse_ron(include_str!("../../../../assets/data/gear.ron")).unwrap();
    file.items.extend(gear.items);
    Items::new(file, &mats).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Items {
        test_items()
    }

    #[test]
    fn every_solid_has_a_block_item_counted_in_cells() {
        let it = items();
        let stone = it.id("block:stone").expect("stone blocks");
        assert_eq!(it.unit(stone), BLOCK_CELLS);
        assert!(it.id("block:bedrock").is_none(), "no unbreakable blocks");
        assert!(it.id("block:water").is_none(), "no liquid blocks");
        assert!(!it.kit("play").carry.is_empty(), "a new player carries something");
        assert!(it.kit("dev").carry.len() > it.kit("play").carry.len(), "the dev kit is the bigger");
    }

    /// Each pickaxe opens the next ores: copper mines copper and iron, iron
    /// adds silver and gold, gold adds mithril; every ore and gem yields to
    /// some pickaxe.
    #[test]
    fn pickaxe_tiers_climb_with_the_ores() {
        let mats = MaterialTable::from_ron(include_str!("../../../../assets/data/materials.ron")).unwrap();
        let it = items();
        let tier = |id: &str| match it.def(it.id(id).unwrap()).use_ {
            Use::Mine { back: false, tier, .. } => tier,
            _ => panic!("{id} is not a pickaxe"),
        };
        let hard = |m: &str| mats.phys(mats.expect_id(m)).hardness;
        let first = |m: &str| ["copper_pickaxe", "iron_pickaxe", "gold_pickaxe", "mithril_pickaxe"].into_iter().find(|p| tier(p) >= hard(m));
        for (ore, pick) in [
            ("copper_ore", "copper_pickaxe"),
            ("iron_ore", "copper_pickaxe"),
            ("amethyst", "copper_pickaxe"),
            ("silver_ore", "iron_pickaxe"),
            ("gold_ore", "iron_pickaxe"),
            ("emerald", "iron_pickaxe"),
            ("ruby", "iron_pickaxe"),
            ("mithril_ore", "gold_pickaxe"),
            ("obsidian", "mithril_pickaxe"),
        ] {
            assert_eq!(first(ore), Some(pick), "{ore} (hardness {})", hard(ore));
        }
    }

    #[test]
    fn adding_tops_up_then_fills_empty_slots() {
        let it = items();
        let torch = it.id("torch").unwrap();
        let mut inv = Inventory::new(3);
        assert_eq!(inv.add(&it, Stack::new(torch, 150)), 0);
        assert_eq!(inv.slots[0], Some(Stack::new(torch, 99)));
        assert_eq!(inv.slots[1], Some(Stack::new(torch, 51)));
        assert_eq!(inv.add(&it, Stack::new(torch, 200)), 200 - 48 - 99, "tops up 48, one slot of 99, the rest is left");
        assert!(!inv.has_room(&it, &Stack::new(torch, 1)));
        assert_eq!(inv.take(0, 10), 10);
        assert_eq!(inv.count(torch), 297 - 10);
    }

    /// Quick sort merges what's the same and lays the rest out by
    /// category, then name, in its range only.
    #[test]
    fn quick_sort_merges_then_orders_by_category_and_name() {
        let it = items();
        let id = |s: &str| it.id(s).unwrap();
        let mut inv = Inventory::new(8);
        inv.slots[0] = Some(Stack::new(id("bomb"), 1));
        inv.slots[2] = Some(Stack::new(id("torch"), 40));
        inv.slots[3] = Some(Stack::new(id("block:stone"), 5 * BLOCK_CELLS));
        inv.slots[4] = Some(Stack::new(id("torch"), 70));
        inv.slots[6] = Some(Stack::new(id("copper_pickaxe"), 1));
        inv.slots[7] = Some(Stack::new(id("torch"), 5));
        inv.sort(&it, 2..8);
        assert_eq!(inv.slots[0], Some(Stack::new(id("bomb"), 1)), "outside the range: left alone");
        let laid: Vec<Option<(String, u32)>> = inv.slots[2..].iter().map(|s| s.map(|s| (it.def(s.item).id.clone(), s.count))).collect();
        let want = |id: &str, n: u32| Some((id.to_string(), n));
        assert_eq!(laid, vec![want("copper_pickaxe", 1), want("torch", 99), want("torch", 16), want("block:stone", 5 * BLOCK_CELLS), None, None]);
        assert_eq!(it.category(id("copper_pickaxe")), Category::Tools);
        assert_eq!(it.category(id("iron_helm")), Category::Armour);
        assert_eq!(it.category(id("ring_of_vigour")), Category::Accessories);
        assert_eq!(it.category(id("lantern")), Category::Lights);
        assert_eq!(it.category(id("copper_bar")), Category::Materials);
        assert_eq!(it.category(id("block:planks")), Category::Building);
        assert_eq!(it.category(id("arrow")), Category::Weapons, "items.ron's word");
    }

    /// What a player gains goes onto its stacks, then into the pack, and
    /// only then into the hotbars.
    #[test]
    fn gains_go_to_the_pack_before_the_hotbars() {
        let it = items();
        let (torch, sword) = (it.id("torch").unwrap(), it.id("shortsword").unwrap());
        let mut inv = Inventory::new(6);
        inv.slots[0] = Some(Stack::new(torch, 3));
        assert_eq!(inv.add_to_pack(&it, Stack::new(torch, 2), 3), 0);
        assert_eq!(inv.slots[0].map(|s| s.count), Some(5), "onto the stack in the hotbar");
        inv.add_to_pack(&it, Stack::new(sword, 1), 3);
        assert_eq!(inv.slots[3].map(|s| s.item), Some(sword), "into the pack, past the hotbars' empty slots");
        for _ in 0..2 {
            inv.add_to_pack(&it, Stack::new(sword, 1), 3);
        }
        assert_eq!(inv.add_to_pack(&it, Stack::new(sword, 1), 3), 0);
        assert_eq!(inv.slots[1].map(|s| s.item), Some(sword), "the pack full: a hotbar's empty slot");
    }
}
