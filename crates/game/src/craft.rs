//! Crafting (DESIGN §7d): stations and recipes as data
//! (`assets/data/crafting.ron`), Terraria's way.
//!
//! - A station is furniture (a workbench, a furnace, an anvil, an arcane
//!   altar): placed from its item like a chest, a body that stands on the
//!   ground, knocked back into its item with a pickaxe.
//! - A recipe makes an item from others (counted in their own units: blocks
//!   as blocks), by hand or at a station within reach.
//! - The crafting panel (the inventory's Crafting button: `hands/crafting.rs`)
//!   lists what you can make (and, dimmed, what you're short of): a recipe
//!   shows once you've held anything that goes into it or comes out of it,
//!   and a `locked` one only once a milestone has unlocked it
//!   (`progress.rs`). Click one to make it.
//!
//! The recipes and stations written so far are a starting ladder to build
//! on: wood to planks to a workbench, stone and planks to a furnace, ore to
//! bars, bars to an anvil and on to tools, armour, hooks and foci.

mod hearth;
use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use platypus_physics::{Body, Locomotion};
use serde::Deserialize;

use crate::creatures::Kinematics;
use crate::creatures::player::LocalPlayer;
use crate::data::{Watched, data_path, load_ron};
use crate::hands::items::{Inventory, Items, Stack};
use crate::hands::placing::{Level, Tried, Why};
use crate::progress::{Progress, Toast};
use crate::props::Thrown;

/// Stations draw behind creatures, beside chests.
const Z: f32 = 5.9;
/// Hit points: a few blows of a pickaxe.
const TOUGHNESS: f32 = 80.0;

#[derive(Clone, Debug, Deserialize)]
pub struct StationDef {
    pub id: String,
    pub name: String,
    /// Its picture, one character a cell (top row first; '.' clear).
    pub art: Vec<String>,
    pub palette: HashMap<char, (u8, u8, u8)>,
    /// A glow (a furnace's).
    #[serde(default)]
    pub light: Option<[f32; 3]>,
    /// An off-centre flame, measured from the middle of the sprite in
    /// cells. Its light follows the furniture when moved or mirrored.
    #[serde(default)]
    pub light_offset: Option<(f32, f32)>,
    /// How much its glow flickers (a fire's a lot; a lamp's a little).
    #[serde(default = "flicker")]
    pub flicker: f32,
    /// Where it goes: standing on the ground (it falls, it's knocked
    /// about), hung from a ceiling, or on the wall behind (neither falls).
    #[serde(default)]
    pub mount: Mount,
    /// A bed: right-click it (or Q) and you wake there after dying.
    #[serde(default)]
    pub bed: bool,
    /// Rest by it (within `REST_REACH`, out of danger) and you heal this
    /// much a second (a campfire's): off Pilgrim, the only healing over time.
    #[serde(default)]
    pub rest: f32,
    /// Fire rises from here (cells from its middle, facing right): a
    /// campfire's.
    #[serde(default)]
    pub flame: Option<(f32, f32)>,
    /// How big that fire is (a torch's 1).
    #[serde(default)]
    pub flame_share: Option<f32>,
    /// Can be smashed in one satisfying weapon swing or explosion (crates,
    /// barrels, pots), scattering tumbling wood/clay debris and occasional loot.
    #[serde(default)]
    pub breakable: bool,
    /// Part of the place: no pickaxe knocks it back into an item (it has
    /// none). What does something to it is its own code (the bride's tomb).
    #[serde(default)]
    pub fixed: bool,
}

/// Marks a station placed by the player (so smashing a player-placed decorative
/// crate/barrel returns its item instead of rolling dungeon loot).
#[derive(Component)]
pub struct PlayerPlaced;

/// Tumbling plank / barrel-stave / iron-hoop / clay shard launched when a
/// breakable prop shatters; bounces cleanly off floors and fades out.
#[derive(Component)]
struct PropShard {
    vel: Vec2,
    omega: f32,
    age: f32,
    life: f32,
    rgb: [f32; 3],
}

/// How near a campfire you rest by it (cells).
pub const REST_REACH: f32 = 60.0;

/// The player heals over time (its `regen`) only playing Pilgrim; else only
/// resting by a campfire (`StationDef::rest`), slowly. Either way only out
/// of danger (`Regenerates::pause` after any hurt).
fn rest(
    difficulty: Res<crate::difficulty::Difficulty>,
    crafting: Res<Crafting>,
    stations: Query<(&Station, &Kinematics)>,
    mut player: Query<(&Kinematics, &mut crate::creatures::nature::Regenerates), With<crate::creatures::player::LocalPlayer>>,
) {
    let Ok((k, mut r)) = player.single_mut() else { return };
    r.per_sec = if *difficulty == crate::difficulty::Difficulty::Pilgrim {
        r.base
    } else {
        stations.iter().filter(|(_, sk)| sk.body.pos.distance(k.body.pos) < REST_REACH).filter_map(|(s, _)| crafting.stations.get(s.kind)).map(|d| d.rest).fold(0.0, f32::max)
    };
}

/// Where a station or a piece of furniture goes (`StationDef::mount`).
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum Mount {
    #[default]
    Floor,
    Hang,
    Wall,
}

fn flicker() -> f32 {
    0.2
}

impl StationDef {
    pub fn size(&self) -> (i32, i32) {
        (self.art.first().map_or(1, |r| r.chars().count()) as i32, self.art.len() as i32)
    }
}

/// One recipe: what it makes (and how many), from what, where.
#[derive(Clone, Debug, Deserialize)]
pub struct Recipe {
    pub makes: String,
    #[serde(default = "one")]
    pub count: u32,
    /// (item, count in its units: blocks as blocks).
    pub needs: Vec<(String, u32)>,
    /// The station it's made at (none: by hand).
    #[serde(default)]
    pub at: Option<String>,
    /// Only once a milestone unlocks it.
    #[serde(default)]
    pub locked: bool,
}

fn one() -> u32 {
    1
}

#[derive(Clone, Debug, Deserialize)]
pub struct CraftingFile {
    /// How near a station must be (cells, to its middle).
    pub reach: f32,
    pub stations: Vec<StationDef>,
    pub recipes: Vec<Recipe>,
}

#[derive(Resource)]
pub struct Crafting {
    pub reach: f32,
    pub stations: Vec<StationDef>,
    pub recipes: Vec<Recipe>,
    art: Vec<Handle<Image>>,
    watch: Watched,
}

/// A station in the world: which, and how many more blows it takes.
#[derive(Component)]
pub struct Station {
    pub kind: usize,
    /// Drawn mirrored (it was set down facing left: the pictures face right).
    pub flip: bool,
    hp: f32,
    /// Struck with a pickaxe, and `fixed`: for whoever's it is to see to.
    pub struck: bool,
}

impl Station {
    /// A pickaxe's blow; the last one breaks it.
    pub fn hit(&mut self, power: f32) -> bool {
        self.hp -= power;
        self.hp <= 0.0
    }
}

impl Crafting {
    pub fn station(&self, id: &str) -> Option<usize> {
        self.stations.iter().position(|s| s.id == id)
    }

    /// A station set down with its feet at `feet` (`flip`: mirrored,
    /// facing left).
    pub fn spawn(&self, commands: &mut Commands, kind: usize, feet: Vec2, flip: bool) {
        self.spawn_inner(commands, kind, feet, flip, false);
    }

    /// A station placed by the player (breaking a decorative crate/barrel
    /// returns its item instead of rolling dungeon loot).
    pub fn spawn_placed(&self, commands: &mut Commands, kind: usize, feet: Vec2, flip: bool) {
        self.spawn_inner(commands, kind, feet, flip, true);
    }

    fn spawn_inner(&self, commands: &mut Commands, kind: usize, feet: Vec2, flip: bool, placed: bool) {
        let def = &self.stations[kind];
        let (w, h) = def.size();
        let size = Vec2::new(w as f32, h as f32);
        let centre = feet + Vec2::new(0.0, size.y / 2.0);
        let mut e = commands.spawn((
            Name::new(def.name.clone()),
            Station { kind, flip, hp: TOUGHNESS, struck: false },
            Kinematics { body: Body::new(centre, size), loco: Locomotion::default(), prev_pos: centre },
            Sprite { flip_x: flip, ..Sprite::from_image(self.art[kind].clone()) },
            Transform::from_translation(centre.extend(if def.mount == Mount::Wall { Z - 0.4 } else { Z })),
        ));
        if def.id == "campfire" {
            hearth::attach(&mut e);
        }
        if placed {
            e.insert(PlayerPlaced);
        }
        // (Hung or on a wall: it stays where it's put.)
        if def.mount == Mount::Floor {
            e.insert(Thrown { bounce: 0.0, slide: 0.75 });
        }
        if let Some(c) = def.light {
            let light = crate::light::LightSource { color: c, flicker: def.flicker };
            if let Some((x, y)) = def.light_offset {
                e.with_child((light, crate::light::Haze(0.10), Transform::from_xyz(if flip { -x } else { x }, y, 0.0)));
            } else {
                e.insert(light);
            }
        }
        if let Some((x, y)) = def.flame {
            // (Behind whoever stands at it: you walk in front of a fire.)
            let mut fire = crate::light::torch::Flame::at(Vec2::new(if flip { -x } else { x }, y));
            fire.behind = true;
            fire.share = def.flame_share;
            e.insert(fire);
        }
    }

    /// Where a station would go for the cursor (its feet), if it can.
    pub fn place_spot(&self, world: &platypus_sim::World, cursor: Vec2, kind: usize) -> Option<Vec2> {
        self.try_place(world, cursor, kind).spot()
    }

    /// Where a station would go for the cursor, or why it can't: on the
    /// ground under it (`placing::try_floor`), hung from the ceiling over
    /// it (empty below), or on a wall behind it (a wall all the way behind,
    /// nothing in front).
    pub fn try_place(&self, world: &platypus_sim::World, cursor: Vec2, kind: usize) -> Tried {
        let def = &self.stations[kind];
        let (w, h) = def.size();
        let mats = world.materials();
        let room = |c: platypus_sim::Cell| crate::hands::placing::room(mats, c);
        let solid = |p: platypus_sim::CellPos| world.get(p).is_some_and(|c| matches!(mats.phys(c.material).kind, platypus_sim::Kind::Static | platypus_sim::Kind::Powder));
        let x0 = cursor.x.floor() as i32 - w / 2;
        let in_way = |feet: i32| -> Vec<platypus_sim::CellPos> {
            (feet..feet + h).flat_map(|y| (x0..x0 + w).map(move |x| platypus_sim::CellPos::new(x, y))).filter(|&p| !world.get(p).is_some_and(room)).collect()
        };
        let tried = |floor: i32, at: Result<Level, Why>, cells: Vec<platypus_sim::CellPos>| Tried { x0, floor, size: (w, h), at, cells };
        match def.mount {
            Mount::Floor => crate::hands::placing::try_floor(world, cursor, (w, h)),
            Mount::Hang => {
                // The ceiling over the cursor's column: the first solid going up.
                let cx = cursor.x.floor() as i32;
                let Some(ceiling) = (0..48).map(|d| cursor.y.floor() as i32 + d).find(|&y| solid(platypus_sim::CellPos::new(cx, y))) else {
                    return tried(cursor.y.floor() as i32 - h / 2, Err(Why::Ceiling), Vec::new());
                };
                let feet = ceiling - h;
                let cells = in_way(feet);
                if cells.is_empty() { tried(feet, Ok(Level(None)), cells) } else { tried(feet, Err(Why::Room), cells) }
            }
            Mount::Wall => {
                let feet = cursor.y.floor() as i32 - h / 2;
                let cells = in_way(feet);
                if !cells.is_empty() {
                    return tried(feet, Err(Why::Room), cells);
                }
                let bare: Vec<platypus_sim::CellPos> = (feet..feet + h).flat_map(|y| (x0..x0 + w).map(move |x| platypus_sim::CellPos::new(x, y))).filter(|&p| !world.get_bg(p).is_some_and(|c| !c.is_air())).collect();
                if bare.is_empty() { tried(feet, Ok(Level(None)), bare) } else { tried(feet, Err(Why::Wall), bare) }
            }
        }
    }

    /// Which recipes the player sees (by index), and whether each can be
    /// made now: what it has, what's near.
    pub fn listed(&self, items: &Items, inv: &Inventory, progress: &Progress, near: &[usize]) -> Vec<(usize, bool)> {
        let mut list: Vec<(usize, bool)> = self
            .recipes
            .iter()
            .enumerate()
            .filter(|(_, r)| shown(r, progress))
            .map(|(i, r)| (i, self.can_make(r, items, inv, near)))
            .collect();
        // (What can be made first.)
        list.sort_by_key(|&(i, can)| (!can, i));
        list
    }

    pub fn can_make(&self, r: &Recipe, items: &Items, inv: &Inventory, near: &[usize]) -> bool {
        let here = r.at.as_ref().is_none_or(|at| self.station(at).is_some_and(|s| near.contains(&s)));
        here && r.needs.iter().all(|(id, n)| items.id(id).is_some_and(|item| inv.count(item) >= n * items.unit(item)))
    }
}

/// Seen: anything that goes in or comes out has been held; and unlocked,
/// if it's locked.
pub fn shown(r: &Recipe, p: &Progress) -> bool {
    (!r.locked || p.unlocked.contains(&r.makes)) && (p.seen.contains(&r.makes) || r.needs.iter().any(|(id, _)| p.seen.contains(id)))
}

/// Make a recipe: what goes in comes out of the pack, and what it makes
/// (all of it, or none, if something's short).
pub fn make(r: &Recipe, items: &Items, inv: &mut Inventory) -> Option<Stack> {
    let product = items.id(&r.makes)?;
    let needs: Vec<_> = r.needs.iter().map(|(id, n)| Some((items.id(id)?, *n))).collect::<Option<_>>()?;
    if needs.iter().any(|&(item, n)| inv.count(item) < n * items.unit(item)) {
        return None;
    }
    for (item, n) in needs {
        inv.take_item(items, item, n);
    }
    Some(Stack::new(product, r.count * items.unit(product)))
}

/// A station's picture from its text art.
fn picture(def: &StationDef) -> Result<Image, String> {
    let (w, h) = def.size();
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for row in &def.art {
        if row.chars().count() as i32 != w {
            return Err(format!("station `{}`: rows of {w}", def.id));
        }
        for c in row.chars() {
            let rgba = match c {
                '.' => [0, 0, 0, 0],
                c => {
                    let &(r, g, b) = def.palette.get(&c).ok_or(format!("station `{}`: `{c}` isn't in its palette", def.id))?;
                    [r, g, b, 255]
                }
            };
            data.extend(rgba);
        }
    }
    Ok(Image::new(Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD))
}

pub struct CraftPlugin;

impl Plugin for CraftPlugin {
    fn build(&self, app: &mut App) {
        hearth::install(app);
        let path = data_path("crafting.ron");
        let file: CraftingFile = load_ron(&path).unwrap_or_else(|e| panic!("{e}"));
        app.insert_resource(Crafting { reach: file.reach, stations: file.stations, recipes: file.recipes, art: Vec::new(), watch: Watched::new(path) })
            .add_systems(Startup, make_art)
            .add_message::<CraftRequest>()
            .add_systems(Update, (reload, craft, fly_shards))
            .add_systems(FixedUpdate, rest.in_set(crate::world::TickSet::Bodies))
            .add_systems(FixedUpdate, smash_props.after(crate::combat::Hits));
    }
}

fn make_art(mut crafting: ResMut<Crafting>, mut images: ResMut<Assets<Image>>) {
    let art = crafting
        .stations
        .iter()
        .map(|d| {
            images.add(picture(d).unwrap_or_else(|e| {
                warn!("crafting.ron: {e}");
                Image::default()
            }))
        })
        .collect();
    crafting.art = art;
}

fn reload(mut crafting: ResMut<Crafting>, mut images: ResMut<Assets<Image>>) {
    if !crafting.bypass_change_detection().watch.changed() {
        return;
    }
    match load_ron::<CraftingFile>(crafting.watch.path()) {
        Ok(f) => {
            // (Stations keep their places: new ones go on the end.)
            crafting.reach = f.reach;
            crafting.recipes = f.recipes;
            for (i, d) in f.stations.into_iter().enumerate() {
                if let Ok(img) = picture(&d)
                    && let Some(h) = crafting.art.get(i).cloned()
                {
                    images.insert(&h, img).ok();
                }
                match crafting.stations.get_mut(i) {
                    Some(s) => *s = d,
                    None => crafting.stations.push(d),
                }
            }
            info!("crafting reloaded");
        }
        Err(e) => warn!("crafting not reloaded: {e}"),
    }
}

/// A station at the cursor (the blow of a pickaxe): which, and where.
pub fn station_at<'a>(at: Vec2, mut stations: impl Iterator<Item = (Entity, &'a Station, &'a Kinematics)>) -> Option<(Entity, usize, Vec2)> {
    stations.find(|(_, _, k)| ((k.body.pos - at).abs() - k.body.half).max_element() <= 2.0).map(|(e, s, k)| (e, s.kind, k.body.pos))
}

/// The stations within reach of the player.
pub fn near(crafting: &Crafting, at: Vec2, stations: &Query<(&Station, &Kinematics)>) -> Vec<usize> {
    stations.iter().filter(|(_, k)| k.body.pos.distance(at) <= crafting.reach).map(|(s, _)| s.kind).collect()
}

/// Make a recipe (by its index), for the player: the panel's click, or a
/// script's.
#[derive(Message, Clone, Copy, Debug)]
pub struct CraftRequest(pub usize);

impl Crafting {
    /// The first recipe that makes an item.
    pub fn recipe(&self, makes: &str) -> Option<usize> {
        self.recipes.iter().position(|r| r.makes == makes)
    }
}

/// Make what's asked for, if it can be made here and now (into the pack;
/// what doesn't fit drops).
fn craft(
    mut commands: Commands,
    crafting: Res<Crafting>,
    items: Option<Res<Items>>,
    mut asks: MessageReader<CraftRequest>,
    mut player: Query<(&Kinematics, &mut Inventory, &mut Progress), With<LocalPlayer>>,
    stations: Query<(&Station, &Kinematics)>,
    mut toasts: MessageWriter<Toast>,
) {
    let Some(items) = items else { return };
    for ask in asks.read() {
        let Ok((k, mut inv, mut progress)) = player.single_mut() else { return };
        let Some(r) = crafting.recipes.get(ask.0) else { continue };
        let near = near(&crafting, k.body.pos, &stations);
        if !crafting.can_make(r, &items, &inv, &near) {
            continue;
        }
        let Some(made) = make(r, &items, &mut inv) else { continue };
        let left = inv.add_to_pack(&items, made, crate::hands::items::HOTBAR * crate::hands::items::BARS);
        if left > 0 {
            crate::hands::spawn_drop(&mut commands, &items, k.body.pos, Stack { count: left, ..made });
            toasts.write(Toast("No room: it's at your feet".into()));
        }
        *progress.crafted.entry(r.makes.clone()).or_default() += 1;
        info!("crafted {} x{}", r.makes, r.count);
    }
}

/// Smash breakable props (crates, barrels, potted plants) on weapon swings or
/// explosions: launches tumbling oak planks / barrel hoops / clay shards,
/// splinter & dust bursts, crisp layered SFX, and occasional rewarding loot
/// (glittering gold coins, a pulsing heart, or handy dungeon supplies).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn smash_props(
    mut commands: Commands,
    crafting: Res<Crafting>,
    sim: Res<crate::world::SimWorld>,
    blades: Res<crate::combat::LiveBlades>,
    mut blasts: MessageReader<crate::fx::Explosion>,
    stations: Query<(Entity, &Station, &Kinematics, Has<PlayerPlaced>)>,
    player: Query<&crate::creatures::Health, With<LocalPlayer>>,
    items: Option<Res<Items>>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    mut trauma: ResMut<crate::fx::Trauma>,
    mut gold: ResMut<crate::gold::GoldQueue>,
    mut hearts: ResMut<crate::hearts::DropHeart>,
) {
    let blasts: Vec<crate::fx::Explosion> = blasts.read().copied().collect();
    if blades.0.is_empty() && blasts.is_empty() {
        return;
    }
    let hp_share = player.single().ok().map_or(1.0, |h| (h.hp / h.max.max(1.0)).clamp(0.0, 1.0));
    let mut smashed = 0usize;

    for (entity, station, k, placed) in &stations {
        let Some(def) = crafting.stations.get(station.kind) else { continue };
        if !def.breakable {
            continue;
        }
        let pos = k.body.pos;
        let pad = k.body.half + Vec2::splat(3.0);

        // Check weapon swings first (biased along slash direction), then explosions.
        let mut hit_dir: Option<Vec2> = None;
        for b in &blades.0 {
            if b.cells.iter().any(|&c| (c - pos).abs().cmple(pad).all()) {
                hit_dir = Some(b.dir);
                break;
            }
        }
        if hit_dir.is_none() {
            for b in &blasts {
                if pos.distance(b.at) < b.radius * 1.65 + 14.0 && crate::creatures::moves::unwalled(&sim, b.at, pos) {
                    hit_dir = Some((pos - b.at).normalize_or(Vec2::Y));
                    break;
                }
            }
        }
        let Some(dir) = hit_dir else { continue };
        smashed += 1;

        let seed = platypus_sim::rng::hash(&[sim.world.seed(), sim.world.tick(), pos.x.to_bits() as u64, pos.y.to_bits() as u64, entity.to_bits()]);
        let mut rng = platypus_sim::rng::Rng::seeded(&[seed]);
        let u01 = |r: &mut platypus_sim::rng::Rng| (r.next_u32() % 10_000) as f32 / 10_000.0;

        // 1. Sample rich shard & splinter colors directly from the prop's own palette.
        let is_pot = def.id == "potted_plant" || def.id == "stone_urn";
        let is_armor = def.id == "armor_stand";
        let is_rack = def.id == "weapon_rack";
        let shard_palette: Vec<(u8, u8, u8)> = if def.id == "stone_urn" {
            vec![(176, 162, 144), (142, 130, 114), (108, 98, 86), (168, 134, 72)]
        } else if is_pot {
            vec![(170, 86, 52), (200, 110, 70), (220, 136, 92), (80, 168, 70), (54, 130, 54)]
        } else if is_armor {
            vec![(206, 212, 224), (158, 164, 178), (116, 120, 134), (76, 80, 92), (122, 74, 48)]
        } else if is_rack {
            vec![(168, 118, 66), (132, 90, 48), (210, 216, 228), (152, 158, 172), (196, 158, 66)]
        } else if def.id == "barrel" {
            vec![(176, 124, 70), (140, 96, 52), (104, 68, 38), (70, 44, 24), (112, 114, 124)]
        } else {
            vec![(206, 156, 96), (176, 124, 70), (140, 96, 52), (104, 68, 38), (120, 120, 130)]
        };

        // 2. Spawn 7–10 physical tumbling boards / barrel staves / clay shards!
        let n_shards = 7 + (rng.next_u32() % 4) as usize;
        let bias = Vec2::new(dir.x.clamp(-1.0, 1.0) * 0.75, (dir.y * 0.35 + 0.85).clamp(0.45, 1.2)).normalize_or(Vec2::Y);
        for i in 0..n_shards {
            let col = shard_palette[(rng.next_u32() as usize) % shard_palette.len()];
            let (sw, sh) = if is_pot {
                if i < 3 { (3.5 + u01(&mut rng) * 2.5, 2.5 + u01(&mut rng) * 2.0) } else { (2.5 + u01(&mut rng) * 2.0, 2.0 + u01(&mut rng) * 1.5) }
            } else if i % 4 == 3 && def.id == "barrel" {
                // Dark iron barrel hoop fragment
                (6.0 + u01(&mut rng) * 3.0, 1.8)
            } else {
                // Broken wooden plank / barrel stave
                (5.5 + u01(&mut rng) * 5.0, 2.0 + u01(&mut rng) * 1.4)
            };
            let spread = (u01(&mut rng) - 0.5) * 1.8;
            let launch = Vec2::from_angle(spread).rotate(bias);
            let spd = 85.0 + u01(&mut rng) * 145.0;
            let vel = Vec2::new(launch.x * spd + dir.x * 55.0, (launch.y * spd).abs() + 45.0 + u01(&mut rng) * 65.0);
            let off = Vec2::new((u01(&mut rng) - 0.5) * k.body.half.x * 1.4, (u01(&mut rng) - 0.5) * k.body.half.y * 1.4);
            let omega = (u01(&mut rng) - 0.5) * 22.0 + dir.x * 7.0;
            let life = 1.5 + u01(&mut rng) * 1.0;
            let rgb = [col.0 as f32 / 255.0, col.1 as f32 / 255.0, col.2 as f32 / 255.0];
            commands.spawn((
                PropShard { vel, omega, age: 0.0, life, rgb },
                Sprite::from_color(Color::srgb(rgb[0], rgb[1], rgb[2]), Vec2::new(sw, sh)),
                Transform::from_translation((pos + off).extend(Z + 1.2)).with_rotation(Quat::from_rotation_z(u01(&mut rng) * std::f32::consts::TAU)),
            ));
        }

        // 3. Flying splinters + billowing old-wood dust puff!
        let splinters = crate::magic::runes::Emitter {
            count: 0.0,
            life: (0.35, 0.85),
            colors: shard_palette,
            speed: 145.0,
            spread: 1.45,
            gravity: 370.0,
            drag: 1.5,
            size: 1.5,
            jitter: 6.0,
            glow: false,
        };
        let dust = crate::magic::runes::Emitter {
            count: 0.0,
            life: (0.45, 1.05),
            colors: vec![(190, 176, 154), (156, 144, 126), (124, 114, 102)],
            speed: 42.0,
            spread: std::f32::consts::PI,
            gravity: -14.0,
            drag: 3.2,
            size: 2.3,
            jitter: 7.0,
            glow: false,
        };
        sparks.emit(&splinters, 28, pos, bias, Vec2::new(dir.x * 45.0, 25.0));
        sparks.emit(&dust, 15, pos, Vec2::Y, Vec2::ZERO);

        // 4. Bespoke material-accurate smash foley + light tactile camera bump!
        let p_var = 0.93 + u01(&mut rng) * 0.16;
        let smash_sfx = if is_armor {
            "armor_smash"
        } else if is_pot {
            "pot_smash"
        } else if def.id == "barrel" || is_rack {
            "barrel_smash"
        } else {
            "crate_smash"
        };
        sounds.write(crate::sound::PlaySound::at(smash_sfx, pos).pitch(p_var));
        // A box breaking cannot shake a loose roof into a cave-in.
        trauma.0 = trauma.0.max((trauma.0 + 0.055).min(0.25));

        // 5. Loot! Player-placed decorative props return their item; world props
        //    occasionally burst out gold, a heart, or handy dungeon supplies (~42% total).
        if placed {
            if let Some(items) = items.as_deref()
                && let Some(id) = items.id(&def.id)
            {
                crate::hands::spawn_drop(&mut commands, items, pos, Stack::new(id, 1));
            }
        } else {
            let roll = u01(&mut rng);
            // Higher chance of a clutch heart when injured (0% at full HP).
            let heart_odds = if hp_share >= 0.96 {
                0.0
            } else if hp_share < 0.50 {
                0.22
            } else {
                0.11
            };
            let gold_odds = 0.22;
            let supply_odds = 0.10;
            let patch_odds = if is_armor || is_rack { 0.22 } else { 0.0 };
            if patch_odds > 0.0
                && roll < patch_odds
                && let Some(items) = items.as_deref()
                && let Some(id) = items.id("armor_patch")
            {
                crate::hands::spawn_drop(&mut commands, items, pos + Vec2::Y * 4.0, Stack::new(id, 1));
            } else if roll < patch_odds + heart_odds {
                let golden = hp_share < 0.35 && u01(&mut rng) < 0.20;
                hearts.0.push((pos + Vec2::Y * 4.0, golden));
            } else if roll < patch_odds + heart_odds + gold_odds {
                let coins = 7 + (rng.next_u32() % 13);
                gold.burst.push((pos + Vec2::Y * 3.0, coins));
                sounds.write(crate::sound::PlaySound::at("gold", pos).pitch(1.0 + u01(&mut rng) * 0.14).volume(0.65));
            } else if roll < patch_odds + heart_odds + gold_odds + supply_odds
                && let Some(items) = items.as_deref()
            {
                let pick = u01(&mut rng);
                let (item_id, count) = if pick < 0.36 {
                    ("torch", 1 + (rng.next_u32() % 2))
                } else if pick < 0.68 {
                    ("arrow", 3 + (rng.next_u32() % 4))
                } else if pick < 0.84 {
                    ("healroot", 1)
                } else if pick < 0.94 {
                    ("bomb", 1)
                } else {
                    ("small_health_potion", 1)
                };
                if let Some(id) = items.id(item_id) {
                    crate::hands::spawn_drop(&mut commands, items, pos + Vec2::Y * 4.0, Stack::new(id, count));
                }
            }
        }

        commands.entity(entity).despawn();
    }
    let _ = smashed;
}

/// Simulate tumbling wood boards, barrel hoops, and clay shards bouncing off
/// dungeon floors and fading cleanly after resting.
/// Something broken to bits in the air, going that way: planks of it, and
/// dust.
pub fn shards(commands: &mut Commands, sparks: &mut crate::vfx::Sparks, at: Vec2, vel: Vec2, colors: &[(u8, u8, u8)], n: usize) {
    let mut rng = platypus_sim::rng::hash(&[at.x.to_bits() as u64, at.y.to_bits() as u64]);
    let mut unit = || {
        rng = platypus_sim::rng::hash(&[rng, 1]);
        (rng % 10_000) as f32 / 10_000.0
    };
    for _ in 0..n {
        let c = colors[(unit() * colors.len() as f32) as usize % colors.len()];
        let rgb = [c.0 as f32 / 255.0, c.1 as f32 / 255.0, c.2 as f32 / 255.0];
        let away = Vec2::from_angle(unit() * std::f32::consts::TAU) * (50.0 + 110.0 * unit());
        commands.spawn((
            PropShard { vel: away + vel * 0.25 + Vec2::Y * 60.0, omega: (unit() - 0.5) * 24.0, age: 0.0, life: 1.4 + unit(), rgb },
            Sprite::from_color(Color::srgb(rgb[0], rgb[1], rgb[2]), Vec2::new(2.0 + 5.0 * unit(), 1.5 + 1.5 * unit())),
            Transform::from_translation((at + away * 0.03).extend(Z + 1.2)).with_rotation(Quat::from_rotation_z(unit() * std::f32::consts::TAU)),
        ));
    }
    let splinters = crate::magic::runes::Emitter { count: 0.0, life: (0.3, 0.8), colors: colors.to_vec(), speed: 130.0, spread: 1.6, gravity: 360.0, drag: 1.5, size: 1.3, jitter: 5.0, glow: false };
    sparks.emit(&splinters, 2 * n, at, Vec2::Y, vel * 0.15);
}

fn fly_shards(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<crate::world::SimWorld>,
    mut q: Query<(Entity, &mut PropShard, &mut Transform, &mut Sprite)>,
) {
    let dt = time.delta_secs().min(0.05);
    for (e, mut s, mut tf, mut sp) in &mut q {
        s.age += dt;
        if s.age >= s.life {
            commands.entity(e).despawn();
            continue;
        }
        s.vel.y -= 480.0 * dt;
        s.vel.x *= (1.0 - 0.6 * dt).max(0.0);
        let cur = tf.translation.truncate();
        let nx = cur.x + s.vel.x * dt;
        let ny = cur.y + s.vel.y * dt;

        // Simple solid-cell bounce off floor & walls so planks clatter onto the floor!
        let hit_x = sim.world.is_solid(platypus_sim::CellPos::from_world(nx, cur.y));
        if hit_x {
            s.vel.x = -s.vel.x * 0.45;
            s.omega = -s.omega * 0.6;
        } else {
            tf.translation.x = nx;
        }
        let hit_y = sim.world.is_solid(platypus_sim::CellPos::from_world(tf.translation.x, ny));
        if hit_y {
            if s.vel.y < -35.0 {
                s.vel.y = -s.vel.y * 0.36;
                s.vel.x *= 0.72;
                s.omega *= 0.65;
            } else {
                s.vel.y = 0.0;
                s.vel.x *= (1.0 - 8.0 * dt).max(0.0);
                s.omega *= (1.0 - 10.0 * dt).max(0.0);
            }
        } else {
            tf.translation.y = ny;
        }
        tf.rotate_z(s.omega * dt);

        let fade_start = s.life * 0.62;
        if s.age > fade_start {
            let a = (1.0 - (s.age - fade_start) / (s.life - fade_start)).clamp(0.0, 1.0);
            sp.color = Color::srgba(s.rgb[0], s.rgb[1], s.rgb[2], a);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Items, CraftingFile) {
        let items = crate::hands::items::test_items();
        let file: CraftingFile = crate::data::parse_ron(include_str!("../../../assets/data/crafting.ron")).unwrap();
        (items, file)
    }

    #[test]
    fn every_recipe_names_real_things_and_every_station_is_an_item() {
        let (items, file) = setup();
        for s in &file.stations {
            picture(s).unwrap();
            if s.fixed {
                assert!(items.id(&s.id).is_none(), "`{}` is part of the place, and an item", s.id);
                continue;
            }
            let item = items.id(&s.id).unwrap_or_else(|| panic!("no item for station `{}`", s.id));
            assert!(matches!(&items.def(item).use_, crate::hands::items::Use::Station(id) if *id == s.id), "`{}` places itself", s.id);
        }
        for r in &file.recipes {
            assert!(items.id(&r.makes).is_some(), "a recipe makes no such item `{}`", r.makes);
            for (id, _) in &r.needs {
                assert!(items.id(id).is_some(), "`{}` needs no such item `{id}`", r.makes);
            }
            if let Some(at) = &r.at {
                assert!(file.stations.iter().any(|s| &s.id == at), "`{}` is made at no such station `{at}`", r.makes);
            }
        }
    }

    /// Exercise the real station sizes against completed, weathered rooms.
    /// The spawn system remembers positions, so two spawns on the same
    /// cell would also silently lose the second object (or its guard).
    #[test]
    fn landmark_furniture_fits_its_rooms() {
        use platypus_worldgen::{Preset, Spawn, WorldPlan, sites::{SiteKind, SiteMat}};
        let (_, file) = setup();
        let mut wrong = std::collections::BTreeSet::new();
        for seed in 1..=3 {
            let plan = WorldPlan::new(seed, Preset::Medium);
            for site in &plan.sites.list {
                if !matches!(site.kind, SiteKind::HauntedMansion | SiteKind::RuinedCitadel) {
                    continue;
                }
                let mut taken = std::collections::HashMap::new();
                let mut occupied = std::collections::HashMap::new();
                for &(x, y, what) in &site.spawns {
                    let prior = taken.insert((x, y), what);
                    assert!(prior.is_none(), "seed {seed} {:?}: {what:?} and {prior:?} at {x},{y}", site.kind);
                    let Spawn::Station(id) = what else { continue };
                    let def = file.stations.iter().find(|st| st.id == id).unwrap_or_else(|| panic!("unknown furniture {id}"));
                    if y < site.y0 + 1024 {
                        continue; // Lower dungeons include intentional cave-ins.
                    }
                    let (w, h) = def.size();
                    let left = x - w / 2;
                    let span = left..left + w;
                    if def.mount == Mount::Floor {
                        let supported = span.clone().any(|u| site.cell_at(u, y - 1).is_some_and(|(fg, _)| fg.is_solid() || fg == SiteMat::Platform));
                        if !supported {
                            wrong.insert(format!("seed {seed}: {id} has no floor at {},{}", x - site.x0, y - site.y0));
                        }
                    }
                    for u in span {
                        for v in y..y + h {
                            let prior = occupied.insert((u,v), id);
                            if let Some(prior) = prior {
                                wrong.insert(format!("seed {seed}: {id} at {},{} overlaps a {prior}", x - site.x0, y - site.y0));
                            }
                            if let Some((fg, _)) = site.cell_at(u, v)
                                && fg.is_solid()
                            {
                                wrong.insert(format!("seed {seed}: {id} at {},{} is in the {fg:?}", x - site.x0, y - site.y0));
                            }
                        }
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "furniture that doesn't fit:\n{}", wrong.into_iter().collect::<Vec<_>>().join("\n"));
    }

    #[test]
    fn making_takes_what_goes_in_all_or_nothing() {
        let (items, file) = setup();
        let bar = file.recipes.iter().find(|r| r.makes == "copper_bar").expect("a copper bar recipe");
        let ore = items.id("block:copper_ore").unwrap();
        let mut inv = Inventory::new(10);
        // Two blocks of ore: short.
        inv.add(&items, Stack::new(ore, 2 * items.unit(ore)));
        assert!(make(bar, &items, &mut inv).is_none());
        assert_eq!(inv.count(ore), 2 * items.unit(ore), "nothing taken");
        inv.add(&items, Stack::new(ore, 2 * items.unit(ore)));
        let made = make(bar, &items, &mut inv).expect("enough now");
        assert_eq!(items.def(made.item).id, "copper_bar");
        assert_eq!(inv.count(ore), items.unit(ore), "three blocks went in, one left");
        // It shows once some of it's been held; a locked one only unlocked.
        let mut p = Progress::default();
        assert!(!shown(bar, &p));
        p.seen.insert("block:copper_ore".into());
        assert!(shown(bar, &p));
        let locked = file.recipes.iter().find(|r| r.locked).expect("a locked recipe");
        p.seen.insert(locked.makes.clone());
        assert!(!shown(locked, &p));
        p.unlocked.insert(locked.makes.clone());
        assert!(shown(locked, &p));
    }
}
