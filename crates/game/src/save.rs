//! Saving and loading (DESIGN §3.5). A save is a folder (`saves/<name>`):
//!
//! - `world.ron`: the format's version, the world (its kind and seed: the
//!   rest of it is regenerated from them), the tick (so the time of day), the
//!   materials by name in the order the chunks number them, the places whose
//!   spawns have been spawned, and the count of keys made for chests;
//! - `chunks.bin`: every chunk that's been changed (the sim's own bytes,
//!   lz4), loaded or not; the rest regenerate;
//! - `player.ron`: where you are, health and mana, the pack, what you wear,
//!   the hotbar in hand, the stack on the cursor and the discard slot's;
//! - `things.ron`: chests (and what's in every chest known, opened or not),
//!   crafting stations, items lying about, creatures; a body's belongings are kept as items
//!   lying where it lay.
//!
//! Items and materials are kept by name, so a save still reads after
//! items.ron or materials.ron change order (a name that's gone is dropped,
//! with a warning). Saved: every minute, on quitting, and with Ctrl+S.
//!
//! `PLATYPUS_SAVE=<name>` picks the save (default: the world and seed, as
//! `large-1`; scenarios and the arena and flat sandboxes save only when
//! it's given), `PLATYPUS_SAVE=off`
//! turns saving off, `PLATYPUS_FRESH=1` starts over (the next save
//! overwrites the old one).

use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use platypus_sim::{CellPos, ChunkPos, MaterialId, store};
use serde::{Deserialize, Serialize};

use crate::creatures::player::LocalPlayer;
use crate::creatures::spawn::Spawned;
use crate::creatures::{Creature, Health, Kinematics};
use crate::gear::Equipment;
use crate::hands::chests::{Chest, Chests};
use crate::hands::corpses::Corpse;
use crate::hands::items::{Inventory, Items, Roll, Stack};
use crate::hands::{Dropped, Hand, spawn_drop};
use crate::magic::Mana;
use crate::world::SimWorld;

/// The save format's version: a save of another is refused (and kept, moved
/// aside: `<name>.v<version>`). 2: the large world became 8× as big
/// (DESIGN §13).
const VERSION: u32 = 2;
/// Half the player's height when a save kept only its middle (`pos`), not
/// its feet: the 9 × 23 body before canon42 (2026-10-31). A save without
/// `feet` stands it on the same ground with whatever box it has now.
const MIDDLE_ONLY_HALF: f32 = 11.5;
/// Seconds between saves while playing.
const AUTOSAVE: f32 = 60.0;
/// What starts `chunks.bin`.
const MAGIC: &[u8; 4] = b"PLCH";

pub struct SavePlugin {
    /// The save's folder name (none: no saving).
    pub name: Option<String>,
    /// The world it's of (as `PLATYPUS_WORLD` names it) and its seed.
    pub kind: String,
    pub seed: u64,
    /// Play or dev (kept in the save).
    pub mode: crate::mode::Mode,
}

/// Save now (Ctrl+S, a scenario).
#[derive(Message, Clone, Copy, Debug)]
pub struct SaveNow;

/// The save in use: its folder, and when it's next saved.
#[derive(Resource)]
pub struct SaveSlot {
    pub dir: PathBuf,
    kind: String,
    seed: u64,
    mode: crate::mode::Mode,
    next: f32,
    /// A save to load, found at startup.
    load: bool,
    /// The last save's files being written (on a thread of its own).
    writing: Option<std::thread::JoinHandle<()>>,
    /// Not saving for now (the title's up: `title.rs`).
    pub hold: bool,
    /// What each loaded chunk was last saved as: a save encodes again only
    /// what's changed since (`Chunk::take_save_dirty`); encoding them all
    /// every time was a frame's stall that grew with the world explored.
    /// (Filled on the save's thread, read on the next save's: shared.)
    encoded: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<ChunkPos, store::Packed>>>,
}

impl SaveSlot {
    pub(crate) fn new(dir: PathBuf, kind: String, seed: u64, mode: crate::mode::Mode, load: bool) -> Self {
        info!("save: {} ({})", dir.display(), if load { "loading it" } else { "a new one" });
        Self { dir, kind, seed, mode, next: AUTOSAVE, load, writing: None, hold: false, encoded: Default::default() }
    }
}

impl Plugin for SavePlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<SaveNow>();
        if let Some(name) = &self.name {
            let dir = saves_dir().join(name);
            let load = !fresh_world() && dir.join("world.ron").exists();
            app.insert_resource(SaveSlot::new(dir,self.kind.clone(),self.seed,self.mode,load))
                .add_systems(PostStartup, load_world);
        }
        // A menu launch installs its save slot after Startup.
        app
            .add_systems(Update, (keys, apply_player.after(crate::hands::give_start)))
            .add_systems(Update, settle_hp.after(crate::gear::apply))
            // (After the window's closing is noticed, the same frame: closing
            // it is quitting, and quitting saves.)
            .add_systems(Last, save.after(bevy::window::ExitSystems).run_if(resource_exists::<SaveSlot>));
    }
}

pub fn fresh_world() -> bool {
    std::env::var("PLATYPUS_FRESH").is_ok_and(|v| !v.is_empty())
}

/// Where saves go: `PLATYPUS_SAVE_DIR`, or `saves/` beside the assets.
pub fn saves_dir() -> PathBuf {
    std::env::var("PLATYPUS_SAVE_DIR").map(PathBuf::from).unwrap_or_else(|_| crate::data::assets_dir().join("..").join("saves"))
}

/// A stack as saved: its item by name, and its roll.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedStack {
    pub id: String,
    pub count: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rarity: u8,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub level: u8,
    #[serde(default, skip_serializing_if = "is_zero32")]
    pub seed: u32,
    /// A vessel's contents: the liquid by name, and cells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<(String, u32)>,
}

fn is_zero(v: &u8) -> bool {
    *v == 0
}

fn is_zero32(v: &u32) -> bool {
    *v == 0
}

pub fn stack_out(items: &Items, s: &Stack) -> SavedStack {
    let fill = s.fill.and_then(|(m, n)| items.material_name(m).map(|name| (name.to_string(), n)));
    SavedStack { id: items.def(s.item).id.clone(), count: s.count, rarity: s.roll.rarity, level: s.roll.level, seed: s.roll.seed, fill }
}

/// A saved stack as a stack, if its item still exists.
pub fn stack_in(items: &Items, s: &SavedStack) -> Option<Stack> {
    let Some(item) = items.id(&s.id) else {
        warn!("save: no item `{}` any more; dropped", s.id);
        return None;
    };
    let fill = s.fill.as_ref().and_then(|(name, n)| items.material(name).map(|m| (m, *n)));
    Some(Stack { item, count: s.count, roll: Roll { rarity: s.rarity, level: s.level, seed: s.seed }, fill })
}

fn slots_out(items: &Items, slots: &[Option<Stack>]) -> Vec<Option<SavedStack>> {
    slots.iter().map(|s| s.as_ref().map(|s| stack_out(items, s))).collect()
}

fn slots_in(items: &Items, slots: &[Option<SavedStack>]) -> Vec<Option<Stack>> {
    slots.iter().map(|s| s.as_ref().and_then(|s| stack_in(items, s))).collect()
}

#[derive(Serialize, Deserialize)]
struct WorldFile {
    version: u32,
    // Old saves must generate untouched chunks with their original water tables.
    #[serde(default)]
    shared_water: bool,
    kind: String,
    seed: u64,
    tick: u64,
    materials: Vec<String>,
    spawned: Vec<(i32, i32)>,
    keys: u64,
    /// Hours skipped (the dev key's), so the day and the clock carry on.
    #[serde(default)]
    skipped: f32,
    /// The world clock (`clock.rs`).
    #[serde(default)]
    clock: crate::clock::ClockFile,
    /// Play or dev (`mode.rs`; saves from before it are dev).
    #[serde(default = "dev_mode_name")]
    mode: String,
    /// How hard it hits (`difficulty.rs`; saves from before it: Wayfarer).
    #[serde(default = "wayfarer")]
    difficulty: String,
}

fn wayfarer() -> String {
    "Wayfarer".into()
}

fn dev_mode_name() -> String {
    "dev".into()
}

/// A save as the title screen lists it.
#[derive(Clone, Debug)]
pub struct SlotInfo {
    pub shared_water: bool,
    pub name: String,
    pub kind: String,
    pub seed: u64,
    pub mode: crate::mode::Mode,
    pub difficulty: crate::difficulty::Difficulty,
    /// When it was last saved.
    pub saved: std::time::SystemTime,
}

/// What a save is (its `world.ron`), if it's there and of this version.
pub fn peek(name: &str) -> Option<SlotInfo> {
    let path = saves_dir().join(name).join("world.ron");
    let file: WorldFile = read_ron(&path).ok()?;
    let saved = std::fs::metadata(&path).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
    (file.version == VERSION).then(|| SlotInfo { shared_water: file.shared_water, name: name.to_string(), kind: file.kind, seed: file.seed, mode: crate::mode::Mode::parse(&file.mode).unwrap_or_default(), difficulty: crate::difficulty::Difficulty::parse(&file.difficulty).unwrap_or_default(), saved })
}

/// Every save there is, the last saved first.
pub fn slots() -> Vec<SlotInfo> {
    let mut v: Vec<SlotInfo> = std::fs::read_dir(saves_dir())
        .map(|d| d.filter_map(|e| e.ok()).filter(|e| e.path().is_dir()).filter_map(|e| peek(&e.file_name().to_string_lossy())).collect())
        .unwrap_or_default();
    v.sort_by(|a, b| b.saved.cmp(&a.saved));
    v
}

#[derive(Clone, Serialize, Deserialize)]
pub struct PlayerFile {
    /// Its middle (kept for a game from before `feet`).
    pos: (f32, f32),
    /// Where its feet are: its box can change (canon42), the ground can't.
    #[serde(default)]
    feet: Option<(f32, f32)>,
    #[serde(default)]
    crouching: bool,
    hp: f32,
    #[serde(default)]
    mana: Option<f32>,
    bar: usize,
    slot: usize,
    pack: Vec<Option<SavedStack>>,
    worn: Vec<Option<SavedStack>>,
    /// What it has done and found (`progress.rs`).
    #[serde(default)]
    pub progress: crate::progress::Progress,
    /// Its gold (`gold.rs`).
    #[serde(default)]
    gold: u32,
    /// What it picks up (`hands::filter`).
    #[serde(default)]
    pickup: crate::hands::filter::PickupFilter,
    /// Where it wakes after dying (`respawn.rs`; none: the start).
    #[serde(default)]
    checkpoint: Option<(f32, f32)>,
    /// The stack on the cursor (picked up in the pack, the game left before
    /// it was put down: back into the pack), and the discard slot's.
    #[serde(default)]
    cursor: Option<SavedStack>,
    #[serde(default)]
    trash: Option<SavedStack>,
    /// Permanent extra Red Hearts from Heart Vessels (`HeartPool::bonus_hearts`).
    #[serde(default)]
    bonus_hearts: u8,
    /// Damaged Steel Hearts persisted across saves (`HeartPool::steel_damage`).
    #[serde(default)]
    steel_damage: u8,
}

#[derive(Serialize, Deserialize)]
struct SavedStash {
    key: u64,
    origin: (i32, i32),
    contents: Option<Vec<Option<SavedStack>>>,
}

#[derive(Serialize, Deserialize)]
struct SavedCreature {
    kind: String,
    feet: (f32, f32),
    hp: f32,
    /// A lair's keeper: where it was put (`clock::Keeps`).
    #[serde(default)]
    keeps: Option<(i32, i32)>,
}

#[derive(Serialize, Deserialize, Default)]
struct ThingsFile {
    chests: Vec<(u64, (f32, f32))>,
    /// Crafting stations (by id), where their feet are.
    #[serde(default)]
    stations: Vec<(String, (f32, f32))>,
    /// Which of them face left (mirrored), by their place in `stations`.
    #[serde(default)]
    stations_flipped: Vec<bool>,
    stashes: Vec<SavedStash>,
    drops: Vec<((f32, f32), SavedStack)>,
    creatures: Vec<SavedCreature>,
    /// Lights put down (torches planted, flashlights, lanterns: by item id),
    /// where, which way a beam goes (`hands::lights`).
    #[serde(default)]
    lights: Vec<(String, (f32, f32), (f32, f32))>,
    /// Fallen torches store a grip and direction. Older saves planted every torch.
    #[serde(default)]
    lights_fallen: Vec<bool>,
    /// Drifters (`drift`): their box's bottom-left and size, where they
    /// float and wander about.
    #[serde(default)]
    drifters: Vec<((i32, i32), (i32, i32), f32, f32)>,
}

fn write_ron<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let text = ron::ser::to_string_pretty(value, ron::ser::PrettyConfig::default()).map_err(|e| e.to_string())?;
    write_file(path, text.as_bytes())
}

/// Written beside, then moved over the old one (a crash mid-save leaves
/// the last save whole).
fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    std::fs::File::create(&tmp).and_then(|mut f| f.write_all(bytes)).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

fn read_ron<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, String> {
    crate::data::load_ron(path)
}

/// The changed chunks: count, then each chunk's position, length and bytes.
fn write_chunks(path: &Path, chunks: &[(ChunkPos, store::Packed)]) -> Result<(), String> {
    let mut out = Vec::with_capacity(12 + chunks.iter().map(|(_, b)| b.len() + 12).sum::<usize>());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
    for (p, b) in chunks {
        out.extend_from_slice(&p.x.to_le_bytes());
        out.extend_from_slice(&p.y.to_le_bytes());
        out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        out.extend_from_slice(b);
    }
    write_file(path, &out)
}

fn read_chunks(path: &Path) -> Result<Vec<(ChunkPos, Vec<u8>)>, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path).and_then(|mut f| f.read_to_end(&mut bytes)).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut at = 0usize;
    let mut take = |n: usize| -> Result<&[u8], String> {
        let s = bytes.get(at..at + n).ok_or("chunks.bin is cut short")?;
        at += n;
        Ok(s)
    };
    if take(4)? != MAGIC {
        return Err("chunks.bin isn't a chunk file".into());
    }
    let word = |b: &[u8]| u32::from_le_bytes(b.try_into().expect("four bytes"));
    let version = word(take(4)?);
    if version != VERSION {
        return Err(format!("chunks.bin is version {version}, this reads {VERSION}"));
    }
    let n = word(take(4)?) as usize;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let x = word(take(4)?) as i32;
        let y = word(take(4)?) as i32;
        let len = word(take(4)?) as usize;
        out.push((ChunkPos::new(x, y), take(len)?.to_vec()));
    }
    Ok(out)
}

/// Ctrl+S saves.
fn keys(keys: Res<ButtonInput<KeyCode>>, mut now: MessageWriter<SaveNow>) {
    if keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight, KeyCode::SuperLeft, KeyCode::SuperRight]) && keys.just_pressed(KeyCode::KeyS) {
        now.write(SaveNow);
    }
}

type SavedPlayer<'a> = (&'a Kinematics, crate::death::PlayerHealth<'a>, Option<&'a Mana>, Option<&'a Inventory>, &'a Equipment, Option<&'a crate::progress::Progress>, Option<&'a crate::gold::Gold>, Option<&'a crate::hands::filter::PickupFilter>);
/// (More for `save`, past Bevy's count of parameters.)
type SavedAlso<'w, 's> = (Res<'w, crate::craft::Crafting>, Query<'w, 's, (&'static crate::craft::Station, &'static Kinematics)>, Res<'w, crate::light::Daylight>, Res<'w, crate::clock::WorldClock>, Res<'w, crate::respawn::Checkpoint>, Res<'w, crate::difficulty::Difficulty>);
type SavedCreatures<'a> = (&'a Creature, &'a Kinematics, &'a Health, Option<&'a crate::clock::Keeps>);

/// Save, when it's time, when asked, and on the way out.
#[allow(clippy::too_many_arguments)]
fn save(
    time: Res<Time<Real>>,
    mut slot: ResMut<SaveSlot>,
    mut now: MessageReader<SaveNow>,
    mut exit: MessageReader<AppExit>,
    sim: Res<SimWorld>,
    items: Option<Res<Items>>,
    chests: Res<Chests>,
    spawned: Res<Spawned>,
    (hand, held, lights_down, drifters): (Res<Hand>, Res<crate::hands::ui::Held>, Query<&crate::hands::lights::PlacedLight>, Query<&crate::drift::Drifter>),
    player: Query<SavedPlayer, With<LocalPlayer>>,
    boxes: Query<(&Chest, &Kinematics)>,
    drops: Query<(&Dropped, &Kinematics)>,
    bodies: Query<(&Corpse, &Kinematics)>,
    creatures: Query<SavedCreatures, Without<LocalPlayer>>,
    (crafting, stations, day, clock, checkpoint, difficulty): SavedAlso,
    mut toasts: MessageWriter<crate::progress::Toast>,
) {
    slot.next -= time.delta_secs();
    let asked = now.read().count() > 0;
    let leaving = exit.read().count() > 0;
    if !(asked || leaving || slot.next <= 0.0) {
        return;
    }
    slot.next = AUTOSAVE;
    if slot.hold {
        return;
    }
    let Some(items) = items else { return };
    // (Nothing to save until there's a player, loaded or new.)
    let Ok((k, health, mana, pack, eq, progress, gold, pickup)) = player.single() else { return };
    let Some(health) = crate::death::vitals(health) else { return };
    let started = std::time::Instant::now();
    let dir = slot.dir.clone();
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return error!("save: {}: {e}", dir.display());
    }
    let world = &sim.world;
    let mats = world.materials();
    let file = WorldFile {
        version: VERSION,
        shared_water: sim.generator.shared_water(),
        kind: slot.kind.clone(),
        seed: slot.seed,
        tick: world.tick(),
        materials: (0..mats.len()).map(|i| mats.def(MaterialId(i as u16)).name.clone()).collect(),
        spawned: spawned.0.iter().map(|p| (p.x, p.y)).collect(),
        keys: chests.placed(),
        skipped: day.skipped,
        clock: clock.save(),
        mode: slot.mode.name().into(),
        difficulty: difficulty.name().into(),
    };
    // (Each changed chunk copied, to be packed again on the save's thread;
    // the rest as last saved. What's no longer loaded is in the store.)
    // The last save's writing finishes first: it fills what this reads.
    let head_ms = started.elapsed().as_secs_f32() * 1e3;
    if let Some(last) = slot.writing.take() {
        let _ = last.join();
    }
    let joined_ms = started.elapsed().as_secs_f32() * 1e3 - head_ms;
    let mut chunks: Vec<(ChunkPos, store::Packed)> = Vec::new();
    let mut fresh: Vec<(ChunkPos, Vec<u8>)> = Vec::new();
    let chunks_from = std::time::Instant::now();
    {
        let mut cache = slot.encoded.lock().unwrap();
        let mut seen = std::collections::HashSet::new();
        for c in world.chunks().filter(|c| c.is_modified()) {
            seen.insert(c.pos);
            let changed = c.take_save_dirty();
            match cache.get(&c.pos) {
                Some(b) if !changed => chunks.push((c.pos, b.clone())),
                _ => fresh.push((c.pos, store::raw(c))),
            }
        }
        cache.retain(|p, _| seen.contains(p));
    }
    let encoded = fresh.len();
    let chunks_ms = chunks_from.elapsed().as_secs_f32() * 1e3;
    let stored_from = std::time::Instant::now();
    chunks.extend(sim.store.iter().map(|(p, b)| (p, b.clone())));
    let stored_ms = stored_from.elapsed().as_secs_f32() * 1e3;
    let things_from = std::time::Instant::now();
    // (Round a wrapping world, where things are as stored: x in 0 … its
    // width, whichever lap they were on.)
    let stored = |x: f32| sim.world.canon_f(x);
    let me = PlayerFile {
        pos: (stored(k.body.pos.x), k.body.pos.y),
        feet: Some((stored(k.body.pos.x), k.body.pos.y - k.body.half.y)),
        crouching: k.loco.crouching,
        hp: health.hp,
        mana: mana.map(|m| m.cur),
        bar: hand.bar,
        slot: hand.slot,
        pack: pack.map_or_else(Vec::new, |p| slots_out(&items, &p.slots)),
        worn: slots_out(&items, &eq.worn),
        progress: progress.cloned().unwrap_or_default(),
        gold: gold.map_or(0, |g| g.0),
        pickup: pickup.copied().unwrap_or_default(),
        checkpoint: checkpoint.0.map(|p| (stored(p.x), p.y)),
        cursor: held.kept().0.map(|s| stack_out(&items, &s)),
        trash: held.kept().1.map(|s| stack_out(&items, &s)),
        bonus_hearts: health.hearts.as_ref().map_or(0, |p| p.bonus_hearts),
        steel_damage: health.hearts.as_ref().map_or(0, |p| p.steel_damage),
    };
    let placed: Vec<(&String, (f32, f32), bool)> =
        stations.iter().filter_map(|(s, k)| Some((&crafting.stations.get(s.kind)?.id, (stored(k.body.pos.x), k.body.pos.y - k.body.half.y), s.flip))).collect();
    let mut things = ThingsFile {
        chests: boxes.iter().map(|(c, k)| (c.key, (stored(k.body.pos.x), k.body.pos.y - k.body.half.y))).collect(),
        stations: placed.iter().map(|&(id, feet, _)| (id.clone(), feet)).collect(),
        stations_flipped: placed.iter().map(|&(_, _, flip)| flip).collect(),
        stashes: chests
            .stashes()
            // (A body's belongings are kept as items where it lies.)
            .filter(|(key, ..)| !bodies.iter().any(|(b, _)| b.key == *key))
            .map(|(key, origin, contents)| SavedStash { key, origin: (sim.world.canon(origin.x), origin.y), contents: contents.map(|i| slots_out(&items, &i.slots)) })
            .collect(),
        drops: drops.iter().map(|(d, k)| ((stored(k.body.pos.x), k.body.pos.y), stack_out(&items, &d.stack))).collect(),
        lights_fallen: lights_down.iter().map(|l| l.fallen).collect(),
        lights: lights_down.iter().map(|l| (items.def(l.item).id.clone(), (stored(l.at.x), l.at.y), (l.dir.x, l.dir.y))).collect(),
        drifters: drifters
            .iter()
            .map(|d| {
                let off = stored(d.cell.x as f32) - d.cell.x as f32;
                ((d.cell.x + off as i32, d.cell.y), (d.size.x, d.size.y), d.rest, d.home + off)
            })
            .collect(),
        creatures: creatures.iter().map(|(c, k, h, keeps)| SavedCreature { kind: c.kind.clone(), feet: (stored(k.body.pos.x), k.body.pos.y - k.body.half.y), hp: h.hp, keeps: keeps.map(|k| k.0) }).collect(),
    };
    for (b, k) in &bodies {
        if let Some(inv) = chests.inventory(b.key) {
            things.drops.extend(inv.slots.iter().flatten().map(|s| ((stored(k.body.pos.x), k.body.pos.y), stack_out(&items, s))));
        }
    }
    // The files written on a thread of their own: the frame pays only for
    // gathering what's saved, and copying what changed (writing it all froze
    // the game a tenth of a second or more every minute; packing every chunk
    // on the frame, a stall growing with the world explored). Leaving,
    // it's written before the game goes.
    let gathered = started.elapsed().as_secs_f32() * 1e3;
    // (Where the frame's share went: the world's file, waiting on the last
    // save's writing, the loaded chunks, the stored ones, everything else.)
    let parts = format!("head {head_ms:.1}, last save {joined_ms:.1}, loaded {chunks_ms:.1}, stored {stored_ms:.1}, things {:.1}", things_from.elapsed().as_secs_f32() * 1e3);
    let cache = slot.encoded.clone();
    let write = move || {
        let mut chunks = chunks;
        {
            let mut cache = cache.lock().unwrap();
            for (pos, raw) in fresh {
                let b = store::share(store::pack(&raw));
                cache.insert(pos, b.clone());
                chunks.push((pos, b));
            }
        }
        let result = write_ron(&dir.join("world.ron"), &file)
            .and_then(|_| write_chunks(&dir.join("chunks.bin"), &chunks))
            .and_then(|_| write_ron(&dir.join("player.ron"), &me))
            .and_then(|_| write_ron(&dir.join("things.ron"), &things));
        match result {
            Ok(()) => info!("save: saved {} chunks ({encoded} changed, copied in {chunks_ms:.1} ms), {} chests, {} creatures in {:.1} ms ({gathered:.1} ms in the frame: {parts})", chunks.len(), things.chests.len(), things.creatures.len(), started.elapsed().as_secs_f32() * 1e3),
            Err(e) => error!("save: {e}"),
        }
    };
    if leaving {
        write();
    } else {
        slot.writing = Some(std::thread::spawn(write));
    }
    if asked {
        toasts.write(crate::progress::Toast("Saved".into()));
    }
}

/// The player as saved, put back once it exists (after its start kit).
/// (While it waits, progress isn't tracked: the start kit isn't the save.)
#[derive(Resource)]
pub(crate) struct PendingPlayer(PlayerFile);

/// A loaded player's health & heart pool state, put back once gear has been added up.
#[derive(Component)]
struct PendingHp {
    hp: f32,
    bonus_hearts: u8,
    steel_damage: u8,
}

/// Read a save, if there is one: the world's changed chunks go where
/// unloaded chunks wait to load, the tick is set, chests, items and
/// creatures come back, and the player waits to be put back.
#[allow(clippy::too_many_arguments)]
fn load_world(
    commands: Commands,
    slot: Res<SaveSlot>,
    mut sim: ResMut<SimWorld>,
    items: Option<Res<Items>>,
    chests: ResMut<Chests>,
    spawned: ResMut<Spawned>,
    crafting: Res<crate::craft::Crafting>,
    (day, clock): (ResMut<crate::light::Daylight>, ResMut<crate::clock::WorldClock>),
) {
    if !slot.load {
        return;
    }
    let dir = &slot.dir;
    let file: WorldFile = match read_ron(&dir.join("world.ron")) {
        Ok(f) => f,
        Err(e) => return error!("save: {e}; starting a new world"),
    };
    if file.version != VERSION || file.kind != slot.kind || file.seed != slot.seed {
        // (Never lost: moved aside, and a new world begun in its place.)
        let aside = (0..).map(|n| dir.with_extension(if n == 0 { format!("v{}", file.version) } else { format!("v{}-{n}", file.version) })).find(|p| !p.exists()).expect("a free name");
        let kept = std::fs::rename(dir, &aside).map_or_else(|e| format!("could not move it aside: {e}"), |_| format!("kept as {}", aside.display()));
        return error!("save: {} is of {} (seed {}, version {}), not {} (seed {}, version {VERSION}); {kept}; starting a new world", dir.display(), file.kind, file.seed, file.version, slot.kind, slot.seed);
    }
    let chunks = match read_chunks(&dir.join("chunks.bin")) {
        Ok(c) => c,
        Err(e) => return error!("save: {e}; starting a new world"),
    };
    let n=chunks.len();
    restore_chunks(&mut sim, &file, chunks, false).expect("lenient restore");
    let things: ThingsFile = read_ron(&dir.join("things.ron")).unwrap_or_else(|e| {
        warn!("save: {e}");
        ThingsFile::default()
    });
    let player=read_ron::<PlayerFile>(&dir.join("player.ron")).map_err(|e| warn!("save: {e}; a new player")).ok();
    apply_snapshot(Snapshot{file,things,player,n},commands,items,chests,spawned,crafting,(day,clock));
}

fn restore_chunks(sim:&mut SimWorld,file:&WorldFile,chunks:Vec<(ChunkPos,Vec<u8>)>,strict:bool)->Result<(),String>{
    // Materials by name: a save made with them in another order still reads.
    let mats = sim.world.materials().clone();
    let map: Vec<MaterialId> = file
        .materials
        .iter()
        .map(|n| {
            mats.id(n).unwrap_or_else(|| {
                warn!("save: no material `{n}` any more; it's air now");
                MaterialId::AIR
            })
        })
        .collect();
    let same = map.iter().enumerate().all(|(i, m)| m.0 as usize == i);

    // (Asteroids have nothing behind them now: a save's from before, the
    // back walls it made them out in space taken away.)
    // (Only the basalt it made: walls built there stay.)
    let space = sim.generator.sky_layers().map(|s| s.weightless.1).zip(sim.materials().id("basalt"));
    for (pos, bytes) in chunks {
        match store::decode_remapped(pos, &bytes, (!same).then_some(map.as_slice())) {
            Ok(mut chunk) => {
                if let Some((floor, basalt)) = space {
                    let from = (floor - pos.y * platypus_sim::CHUNK).clamp(0, platypus_sim::CHUNK) as usize;
                    for ly in from..platypus_sim::CHUNK as usize {
                        for lx in 0..platypus_sim::CHUNK as usize {
                            if chunk.get_bg(lx, ly).material == basalt {
                                chunk.set_bg(lx, ly, platypus_sim::Cell::AIR);
                            }
                        }
                    }
                }
                sim.world.remember_roof(&chunk);
                sim.store.put(&chunk)
            }
            Err(e) if strict => return Err(e.to_string()),
            Err(e) => warn!("save: {e}"),
        }
    }
    sim.world.set_tick(file.tick);
    Ok(())
}

pub(crate) struct Snapshot {
    file: WorldFile,
    things: ThingsFile,
    player: Option<PlayerFile>,
    n: usize,
}

impl Snapshot {
    pub(crate) fn location(&self) -> Option<Vec2> {
        let player = self.player.as_ref()?;
        let (x, y) = player.feet.unwrap_or(player.pos);
        Some(Vec2::new(x, y))
    }
}

/// Menu loads are transactional. A bad save leaves the player at the title,
/// with no writable slot attached to the app.
pub(crate) fn prepare(slot: &SaveSlot, sim: &mut SimWorld) -> Result<Snapshot, String> {
    let dir = &slot.dir;
    let file: WorldFile = read_ron(&dir.join("world.ron"))?;
    if file.version != VERSION || file.seed != slot.seed || file.kind != slot.kind {
        return Err("World changed since opening the menu".into());
    }
    let chunks = read_chunks(&dir.join("chunks.bin"))?;
    let n = chunks.len();
    restore_chunks(sim, &file, chunks, true)?;
    let things = read_ron(&dir.join("things.ron"))?;
    let player = Some(read_ron(&dir.join("player.ron"))?);
    Ok(Snapshot { file, things, player, n })
}

pub(crate) fn attach(
    mut commands: Commands,
    mut snapshot: ResMut<StagedSave>,
    items: Option<Res<Items>>,
    chests: ResMut<Chests>,
    spawned: ResMut<Spawned>,
    crafting: Res<crate::craft::Crafting>,
    clocks: (ResMut<crate::light::Daylight>, ResMut<crate::clock::WorldClock>),
) {
    if let Some(data) = snapshot.0.take() {
        apply_snapshot(data, commands.reborrow(), items, chests, spawned, crafting, clocks);
    }
    commands.remove_resource::<StagedSave>();
}
#[derive(Resource)]
pub(crate) struct StagedSave(pub Option<Snapshot>);

fn apply_snapshot(
    Snapshot{file,things,player,n}:Snapshot, mut commands:Commands, items:Option<Res<Items>>,
    mut chests:ResMut<Chests>, mut spawned:ResMut<Spawned>, crafting:Res<crate::craft::Crafting>,
    (mut day,mut clock):(ResMut<crate::light::Daylight>,ResMut<crate::clock::WorldClock>),
){
    day.skipped = file.skipped;
    clock.load(&file.clock);
    spawned.0 = file.spawned.iter().map(|&(x, y)| CellPos::new(x, y)).collect::<HashSet<_>>();
    let Some(items) = items else { return error!("save: items aren't loaded") };
    let stashes = things
        .stashes
        .iter()
        .map(|s| (s.key, CellPos::new(s.origin.0, s.origin.1), s.contents.as_ref().map(|c| Inventory { slots: slots_in(&items, c) })))
        .collect();
    chests.restore(stashes, file.keys);
    for &(key, (x, y)) in &things.chests {
        chests.respawn(&mut commands, key, Vec2::new(x, y));
    }
    for (i, (id, (x, y))) in things.stations.iter().enumerate() {
        match crafting.station(id) {
            Some(kind) => crafting.spawn(&mut commands, kind, Vec2::new(*x, *y), things.stations_flipped.get(i).copied().unwrap_or(false)),
            None => warn!("save: no station `{id}` any more"),
        }
    }
    let lights = things.lights.iter().enumerate().filter_map(|(i, (id, (x, y), (dx, dy)))| {
        Some(crate::hands::lights::PlacedLight {
            item: items.id(id)?,
            at: Vec2::new(*x, *y),
            dir: Vec2::new(*dx, *dy),
            fallen: things.lights_fallen.get(i).copied().unwrap_or(false),
        })
    });
    commands.insert_resource(crate::hands::lights::PendingLights(lights.collect()));
    for ((x, y), s) in &things.drops {
        if let Some(stack) = stack_in(&items, s) {
            spawn_drop(&mut commands, &items, Vec2::new(*x, *y), stack);
        }
    }
    for &((x, y), (w, h), rest, home) in &things.drifters {
        commands.spawn(crate::drift::Drifter::saved(IVec2::new(x, y), IVec2::new(w, h), rest, home));
    }
    for c in &things.creatures {
        let (hp, keeps) = (c.hp, c.keeps);
        crate::creatures::def::spawn_creature(&mut commands, &c.kind, Vec2::new(c.feet.0, c.feet.1), move |e| {
            if let Some(mut h) = e.get_mut::<Health>() {
                h.hp = hp.min(h.max);
            }
            if let Some(k) = keeps {
                e.insert(crate::clock::Keeps(k));
            }
        });
    }
    if let Some(p)=player { commands.insert_resource(PendingPlayer(p)); }
    info!("save: loaded {n} chunks, {} chests, {} creatures, tick {}", things.chests.len(), things.creatures.len(), file.tick);
}

/// Put the saved player back, once it's there with its pack and mana.
type Restored<'a> = (Entity, &'a LocalPlayer, &'a mut Kinematics, Option<&'a mut Mana>, Option<&'a mut Inventory>, &'a mut Equipment);

fn apply_player(mut commands: Commands, pending: Option<Res<PendingPlayer>>, items: Option<Res<Items>>, (mut hand, mut held): (ResMut<Hand>, ResMut<crate::hands::ui::Held>), mut player: Query<Restored, With<LocalPlayer>>) {
    let (Some(pending), Some(items)) = (pending, items) else { return };
    let Ok((e, local, mut k, mana, pack, mut eq)) = player.single_mut() else { return };
    let (Some(mut mana), Some(mut pack)) = (mana, pack) else { return };
    let p = &pending.0;
    let (x, feet) = p.feet.unwrap_or((p.pos.0, p.pos.1 - MIDDLE_ONLY_HALF));
    local.resize(&mut k, p.crouching);
    k.body.pos = Vec2::new(x, feet + k.body.half.y);
    k.body.vel = Vec2::ZERO;
    k.prev_pos = k.body.pos;
    if let Some(m) = p.mana {
        mana.cur = m.min(mana.max);
    }
    let saved = slots_in(&items, &p.pack);
    let size = pack.slots.len();
    pack.slots = (0..size).map(|i| saved.get(i).copied().flatten()).collect();
    // (A save from when there were three hotbars, 80 slots: the hotbar kept,
    // the rest packed into the pack in order, what doesn't fit dropped by you.)
    if saved.len() > size {
        let hotbar = crate::hands::items::HOTBAR;
        let mut rest = saved[hotbar..].iter().flatten().copied();
        for slot in &mut pack.slots[hotbar..] {
            *slot = rest.next();
        }
        for s in rest {
            spawn_drop(&mut commands, &items, k.body.pos, s);
        }
    }
    // (What was on the cursor: into the pack; with no room, at its feet.)
    if let Some(s) = p.cursor.as_ref().and_then(|s| stack_in(&items, s)) {
        let left = pack.add(&items, s);
        if left > 0 {
            spawn_drop(&mut commands, &items, k.body.pos, Stack { count: left, ..s });
        }
    }
    held.set_trash(p.trash.as_ref().and_then(|s| stack_in(&items, s)));
    let worn = slots_in(&items, &p.worn);
    for (i, w) in eq.worn.iter_mut().enumerate() {
        *w = worn.get(i).copied().flatten();
    }
    // (One hotbar now: a save's from when there were three is the first.)
    hand.bar = p.bar.min(crate::hands::items::BARS - 1);
    hand.slot = p.slot;
    commands.insert_resource(crate::respawn::Checkpoint(p.checkpoint.map(|(x, y)| Vec2::new(x, y))));
    commands.entity(e).insert((
        PendingHp { hp: p.hp, bonus_hearts: p.bonus_hearts, steel_damage: p.steel_damage },
        p.progress.clone(),
        crate::gold::Gold(p.gold),
        p.pickup,
    ));
    commands.remove_resource::<PendingPlayer>();
    info!("save: the player is back at ({:.0}, {:.0}), feet at {:.0}{}", k.body.pos.x, k.body.pos.y, feet, if p.feet.is_none() { " (a save from before its feet were kept)" } else { "" });
}

fn settle_hp(mut commands: Commands, mut q: Query<(Entity, &mut Health, &PendingHp)>) {
    for (e, mut h, p) in &mut q {
        if let Some(pool) = h.hearts.as_mut() {
            pool.bonus_hearts = p.bonus_hearts.min(crate::creatures::MAX_RED_HEARTS.saturating_sub(crate::creatures::BASE_HEARTS));
            pool.steel_damage = p.steel_damage.min(crate::creatures::MAX_STEEL_HEARTS);
            let total_hearts = (crate::creatures::BASE_HEARTS + pool.bonus_hearts).min(crate::creatures::MAX_RED_HEARTS);
            h.max = h.max.max(total_hearts as f32 * crate::creatures::HEART_HP);
        }
        h.hp = p.hp.min(h.max);
        commands.entity(e).remove::<PendingHp>();
    }
}

#[cfg(test)]
mod water_tests {
    use super::*;

    #[test]
    fn old_worlds_keep_their_water_tables_when_saved_again() {
        let old = r#"(version:2,kind:"large",seed:1,tick:0,materials:[],spawned:[],keys:0)"#;
        let mut file: WorldFile = ron::from_str(old).unwrap();
        assert!(!file.shared_water);
        for shared in [false, true] {
            file.shared_water = shared;
            let saved = ron::to_string(&file).unwrap();
            assert_eq!(ron::from_str::<WorldFile>(&saved).unwrap().shared_water, shared);
        }
    }
}
