//! Hands (DESIGN §4, §5): mining and building in blocks with a smart cursor,
//! items, an inventory with a hotbar, items on the ground. Play mode; F1
//! switches to the dev tools (`tools.rs`) and back.
//!
//! 1–0 pick a hotbar slot · X the next hotbar · LMB use it · hold Ctrl: the
//! right tool for the target (auto tool) · Alt: smart cursor on/off · C: a
//! pickaxe's mode (a block at a time, or a round bite: `area_at`) · Esc or
//! I: inventory · RMB: open a chest or a body (R takes all) · ` (or F1): dev tools.

pub mod chests;
pub mod corpses;
pub(crate) mod crafting;
pub mod filter;
pub mod icons;
pub mod items;
pub mod lights;
pub mod placing;
pub mod target;
pub(crate) mod ui;

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use platypus_physics::{Body, Locomotion};
use platypus_sim::{BLOCK, CellPos, Kind, World, WorldEdit, block_cells};

use crate::creatures::player::LocalPlayer;
use crate::creatures::{Controls, Creature, Kinematics};
use crate::camera::CursorWorld;
use crate::data::{data_path, load_ron};
use crate::light::{LightSettings, plant_torch};
use crate::props::{Thrown, spawn_bomb, spawn_glowstick};
use crate::tools::ToolsConfig;
use crate::world::{SimWorld, TICK_HZ, TickSet};
use items::{BARS, HOTBAR, Inventory, Items, ItemsFile, Stack, Throwable, Use};

pub use ui::InventoryOpen;

pub struct HandsPlugin;

/// A tool actually bit into terrain. Vibration heard at the miner as well
/// as the (possibly buried) impact sound. Empty swings don't emit it.
#[derive(Message)]
pub struct PickStrike {
    pub from: Vec2,
    pub hard: bool,
}

const DT: f32 = (1.0 / TICK_HZ) as f32;
/// Slots in a player's pack: `BARS` hotbars, then five rows of pack.
pub const PACK: usize = HOTBAR * (BARS + PACK_ROWS);
pub const PACK_ROWS: usize = 5;
/// The arm keeps pointing this long after a cast (seconds).
const AIM_HOLD: f32 = 0.4;
/// Blocks placed per second while the button is held.
const PLACE_RATE: f32 = 8.0;
/// A vessel reaches this far (cells), scoops within this many cells of the
/// cursor, this many a tick, and pours this many a tick.
const VESSEL_REACH: f32 = 60.0;
const VESSEL_SCOOP: i32 = 5;
const VESSEL_RATE: u32 = 14;
const VESSEL_POUR: u32 = 2;
/// Items on the ground drift to a player within this many cells...
const MAGNET: f32 = 72.0;
/// ... and are picked up within this many (inside your box: canon42).
const GRAB: f32 = 11.0;

/// The dev toolbelt in hand instead of the hands (the dev menu's Tools tab).
#[derive(Resource, Default)]
pub struct DevTools(pub bool);

pub fn dev_tools(dev: Res<DevTools>) -> bool {
    dev.0
}

fn play(dev: Res<DevTools>) -> bool {
    !dev.0
}

/// The local player's hands: the hotbar slot in use, when it can swing again.
#[derive(Resource)]
pub struct Hand {
    /// The slot in the hotbar in use (0..HOTBAR), and which hotbar.
    pub slot: usize,
    pub bar: usize,
    /// Smart cursor (Alt): dig a tunnel the body fits toward the cursor,
    /// rather than the block under it.
    pub smart: bool,
    /// A pickaxe's area mode (C): a round bite out of the rock nearest you,
    /// not a block.
    pub area: bool,
    cooldown: f32,
    /// Glow sticks thrown (they alternate colours).
    thrown: u32,
    /// A throw readied: the left button held with something to throw (its
    /// arc shown, held up overhead); let go, it flies.
    pub readying: bool,
    /// A readied throw called off (the right button): nothing till the left
    /// is let go.
    called_off: bool,
    /// How long the left button's been held on a light (`lights`: a tap
    /// puts it down, held it's thrown).
    held: f32,
    /// T held: what's in the off hand (a torch, a light) readied to throw,
    /// its arc shown (`lights::toss`).
    pub tossing: bool,
}

impl Default for Hand {
    fn default() -> Self {
        // (A pickaxe bites round by default; the smart cursor's off till Alt.)
        Hand { slot: 0, bar: 0, smart: false, area: true, cooldown: 0.0, thrown: 0, readying: false, called_off: false, held: 0.0, tossing: false }
    }
}

impl Hand {
    /// The inventory slot in use.
    pub fn active(&self) -> usize {
        self.bar * HOTBAR + self.slot
    }

    /// The inventory slots of the hotbar in use.
    pub fn bar_slots(&self) -> std::ops::Range<usize> {
        self.bar * HOTBAR..(self.bar + 1) * HOTBAR
    }
}

/// Mouse and keys, sampled per frame, consumed per tick.
#[derive(Resource, Default)]
pub(crate) struct HandInput {
    primary: bool,
    /// The right button held (force: pull).
    secondary: bool,
    clicked: bool,
    auto: bool,
    cursor: Option<Vec2>,
}

/// Something lying on the ground.
#[derive(Component)]
pub struct Dropped {
    pub stack: Stack,
    pub(crate) age: f32,
    /// Taken anyway, though the player's filter leaves it (`filter`).
    pub(crate) forced: bool,
}

impl Plugin for HandsPlugin {
    fn build(&self, app: &mut App) {
        let mut file: ItemsFile = load_ron(&data_path("items.ron")).unwrap_or_else(|e| panic!("{e}"));
        // (Armour and trinkets: gear.ron.)
        file.items.extend(crate::gear::load().items);
        app.add_plugins(lights::LightsPlugin).add_message::<PickStrike>();
        app.insert_resource(PendingItems(Some(file)))
            .init_resource::<DevTools>()
            .init_resource::<Hand>()
            .init_resource::<HandInput>()
            .init_resource::<ActiveDoors>()
            .init_resource::<DoorArt>()
            .add_systems(Startup, build_items)
            .add_systems(PreUpdate, (q_is_right.after(bevy::input::InputSystems), sample_input.after(crate::camera::track_cursor).after(bevy::ui::UiSystems::Focus)).chain())
            .add_message::<ShutDoor>()
            .add_systems(Update, (toggle_dev, select, wield, give_start, outline.run_if(play), mark, icons::make_icons, icons::reload_icons, dress_bombs, doors, auto_doors, (shut_doors, animate_doors).chain(), beds, anvils))
            .add_systems(FixedUpdate, use_hands.run_if(play).in_set(TickSet::Intent))
            .add_systems(FixedUpdate, collect.after(crate::props::fly).in_set(TickSet::Bodies))
            .add_plugins((ui::UiPlugin, chests::ChestsPlugin, corpses::CorpsesPlugin, filter::FilterPlugin));
    }
}

/// Items need the materials table (every solid has a block item).
#[derive(Resource)]
struct PendingItems(Option<ItemsFile>);

fn build_items(mut commands: Commands, mut pending: ResMut<PendingItems>, sim: Res<SimWorld>) {
    let file = pending.0.take().expect("built once");
    let items = Items::new(file, sim.materials()).unwrap_or_else(|e| panic!("items.ron: {e}"));
    commands.insert_resource(items);
}

type NewPlayer = (With<LocalPlayer>, Without<Inventory>);

pub(crate) fn give_start(mut commands: Commands, items: Option<Res<Items>>, mode: Res<crate::mode::Mode>, mut new: Query<(Entity, &mut crate::gear::Equipment), NewPlayer>) {
    let Some(items) = items else { return };
    for (e, mut eq) in &mut new {
        let mut inv = Inventory::new(PACK);
        put_on(&items, items.kit(mode.kit()), &mut inv, &mut eq, false);
        commands.entity(e).insert(inv);
    }
}

/// A kit handed out (the dev menu's): a loadout in place of all you have
/// (the pack emptied, what's worn taken off; its first ten in the hotbar),
/// any other into the pack. What there was no room for comes back.
pub fn hand_out(items: &Items, kit: &items::Kit, inv: &mut Inventory, eq: &mut crate::gear::Equipment) -> Vec<Stack> {
    if kit.loadout {
        inv.slots.iter_mut().for_each(|s| *s = None);
        eq.worn.iter_mut().for_each(|w| *w = None);
    }
    put_on(items, kit, inv, eq, !kit.loadout)
}

/// A kit into a pack and onto a body (over what was worn there): a new
/// player's into its hotbar first (its first ten in hand), one handed out
/// later into the pack first (`Inventory::add_to_pack`). What the pack had
/// no room for comes back.
pub fn put_on(items: &Items, kit: &items::Kit, inv: &mut Inventory, eq: &mut crate::gear::Equipment, pack_first: bool) -> Vec<Stack> {
    let mut over = Vec::new();
    for &(item, n) in &kit.carry {
        let stack = Stack::new(item, n * items.unit(item));
        let left = if pack_first { inv.add_to_pack(items, stack, HOTBAR * BARS) } else { inv.add(items, stack) };
        if left > 0 {
            over.push(Stack::new(item, left));
        }
    }
    for &item in &kit.wear {
        let s = Stack::new(item, 1);
        if let Some(i) = eq.slot_for(items, &s) {
            eq.worn[i] = Some(s);
        }
    }
    over
}

fn toggle_dev(keys: Res<ButtonInput<KeyCode>>, mode: Res<crate::mode::Mode>, mut actions: MessageReader<crate::dev::DevAction>, mut dev: ResMut<DevTools>, mut hand: ResMut<Hand>) {
    if actions.read().any(|a| *a == crate::dev::DevAction::Hands) {
        dev.0 = false;
    }
    if keys.just_pressed(KeyCode::AltLeft) && !dev.0 {
        hand.smart = !hand.smart;
    }
    // (The dev toolbelt is picked in the dev menu: `devmenu.rs`. Never
    // while playing.)
    if !mode.dev() {
        dev.0 = false;
    }
}

/// Q is the right button too (a trackpad has no right button to hold):
/// pressed, the right button's pressed; let go, let go. Everything the
/// right button does, Q does: a focus's second spell, raising a shield or
/// a ward, a door, a chest, a light picked up. (Not with the pack open, a
/// key being typed, or the dev toolbelt in hand: Q's its own there.)
fn q_is_right(keys: Res<ButtonInput<KeyCode>>, mut mouse: ResMut<ButtonInput<MouseButton>>, open: Res<InventoryOpen>, typing: Res<crate::dev::KeyboardTaken>, dev: Res<DevTools>, mut held: Local<bool>) {
    if !*held && keys.pressed(chests::INTERACT) && !open.0 && !typing.0 && !dev.0 {
        mouse.press(MouseButton::Right);
        *held = true;
    }
    if *held && !keys.pressed(chests::INTERACT) {
        mouse.release(MouseButton::Right);
        *held = false;
    }
}

pub(crate) fn sample_input(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    cursor: Res<CursorWorld>,
    open: Res<InventoryOpen>,
    ui: Res<crate::dev::PointerOverUi>,
    dying: Res<crate::death::Dying>,
    terror: Query<&crate::creatures::ghosts::Terrified, With<LocalPlayer>>,
    mut input: ResMut<HandInput>,
) {
    // With the inventory open (or the pointer on a panel) the mouse is for
    // the UI; dead, or frightened stiff, for nothing.
    let free = !open.0 && !ui.0 && dying.0.is_none() && !terror.iter().any(|t| t.held());
    input.primary = free && mouse.pressed(MouseButton::Left);
    input.secondary = free && mouse.pressed(MouseButton::Right);
    input.clicked |= free && mouse.just_pressed(MouseButton::Left);
    input.auto = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    input.cursor = cursor.0;
}

const SLOT_KEYS: [KeyCode; HOTBAR] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
    KeyCode::Digit0,
];

/// Number keys pick a hotbar slot; the wheel steps through them (a notch a
/// slot; a trackpad's scroll is counted in lines' worth of pixels).
#[allow(clippy::too_many_arguments)]
fn select(keys: Res<ButtonInput<KeyCode>>, scroll: Res<AccumulatedMouseScroll>, dev: Res<DevTools>, open: Res<InventoryOpen>, over_ui: Res<crate::dev::PointerOverUi>, twisting: Res<crate::magic::well::WheelTaken>, mut hand: ResMut<Hand>, mut wheel: Local<f32>) {
    if dev.0 {
        return;
    }
    for (i, key) in SLOT_KEYS.iter().enumerate() {
        if keys.just_pressed(*key) {
            hand.slot = i;
        }
    }
    if keys.just_pressed(KeyCode::KeyC) {
        hand.area = !hand.area;
    }
    // (A scenario written for three hotbars reaches the pack's first two
    // rows with X, as it did those bars: they're the same slots.)
    if keys.just_pressed(KeyCode::KeyX) && std::env::var("PLATYPUS_SCENARIO").is_ok() {
        hand.bar = (hand.bar + 1) % 3;
    }
    const PIXELS_A_NOTCH: f32 = 40.0;
    *wheel += match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / PIXELS_A_NOTCH,
    };
    // (Over a panel the wheel scrolls it, not the hotbar; holding with a
    // well, it turns what's held: `magic::well::twist_input`.)
    if open.0 || over_ui.0 || twisting.0 {
        *wheel = 0.0;
    }
    while wheel.abs() >= 1.0 {
        // Up is the slot before, as in Terraria.
        let step = if *wheel > 0.0 { HOTBAR - 1 } else { 1 };
        hand.slot = (hand.slot + step) % HOTBAR;
        *wheel -= wheel.signum();
    }
}

/// A spell leaves a staff's head for the cursor when the cursor's this
/// far past the head (cells); nearer, it goes the way the staff points.
const HEAD_CLEAR: f32 = 6.0;

/// Where swings (and spells) come from: a little above the body's centre.
pub fn hand_at(k: &Kinematics) -> Vec2 {
    k.body.pos + Vec2::new(0.0, k.body.half.y * 0.4)
}

/// Does a block hold anything this tool can take?
pub fn minable(world: &World, block: CellPos, back: bool, tier: u8) -> bool {
    let mats = world.materials();
    block_cells(block).any(|p| {
        let Some(front) = world.get(p) else { return false };
        // (An axe: wood wherever it is, a felled log in front, a standing
        // tree or a wall behind, through tall grass: as `mine_block` takes it.)
        let c = if !back {
            front
        } else if !front.is_air() && mats.def(front.material).loot == platypus_sim::Loot::Wood && mats.phys(front.material).kind == Kind::Static {
            front
        } else if front.is_air() || mats.phys(front.material).kind == Kind::Plant {
            world.get_bg(p).unwrap_or(front)
        } else {
            return false;
        };
        let ph = mats.phys(c.material);
        // A pickaxe goes through tall grass; an axe takes leaves too.
        let kinds = if back { matches!(ph.kind, Kind::Static | Kind::Powder | Kind::Plant) } else { matches!(ph.kind, Kind::Static | Kind::Powder) };
        !c.is_air() && kinds && ph.hardness <= tier && ph.hardness < u8::MAX
    })
}

/// What in a block is too hard for this pickaxe (its hardest), if nothing
/// in it is soft enough to take.
pub fn too_hard(world: &World, block: CellPos, tier: u8) -> Option<platypus_sim::MaterialId> {
    if minable(world, block, false, tier) {
        return None;
    }
    let mats = world.materials();
    block_cells(block)
        .filter_map(|p| world.get(p))
        .filter(|c| !c.is_air() && matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder))
        .max_by_key(|c| mats.phys(c.material).hardness)
        .map(|c| c.material)
}

/// Can a block be built into with this material: room in it, nothing else
/// solid there (but a part-built block of the same: the rest fills it), no
/// creature in the way.
fn free(world: &World, block: CellPos, bodies: &[Body], material: platypus_sim::MaterialId) -> bool {
    let mats = world.materials();
    let (mut room, mut hard) = (0, 0);
    for p in block_cells(block) {
        let Some(c) = world.get(p) else { return false };
        // (Inside a living slime: no.)
        if c.flags & platypus_sim::cell::flags::HELD != 0 {
            return false;
        }
        match mats.phys(c.material).kind {
            Kind::Static | Kind::Powder if c.material == material => {}
            // (Soft ground in the way is dug out for it: `PlaceBlock`.)
            Kind::Static | Kind::Powder if mats.soft(c.material) => {}
            Kind::Static | Kind::Powder => hard += 1,
            // (Air, tall grass, smoke, flames; liquid it pushes aside.)
            _ => room += 1,
        }
    }
    let (lo, hi) = (Vec2::new((block.x * BLOCK) as f32, (block.y * BLOCK) as f32), Vec2::new(((block.x + 1) * BLOCK) as f32, ((block.y + 1) * BLOCK) as f32));
    let blocked = bodies.iter().any(|b| b.pos.x + b.half.x > lo.x && b.pos.x - b.half.x < hi.x && b.pos.y + b.half.y > lo.y && b.pos.y - b.half.y < hi.y);
    // Some room in it (a whole block of ground is for a pickaxe), and no
    // more than a little rock (it stays; the block fills round it).
    room > 0 && hard * 4 <= BLOCK * BLOCK && !blocked
}

/// Where a block of this material would go (a wall: behind; air: a torch's
/// spot, an empty block).
fn place_spot(world: &World, from: Vec2, cursor: Vec2, bodies: &[Body], material: platypus_sim::MaterialId) -> Option<CellPos> {
    let reach = DOOR_REACH;
    if world.materials().def(material).wall {
        target::place_target(from, cursor, reach, |b| free_back(world, b), |b| supported_back(world, b))
    } else {
        target::place_target(from, cursor, reach, |b| free(world, b, bodies, material), |b| supported(world, b))
    }
}

/// Can a wall go here: room in the background (bodies don't matter).
fn free_back(world: &World, block: CellPos) -> bool {
    block_cells(block).any(|p| world.get_bg(p).is_some_and(|c| c.is_air()))
}

/// Is there something for a wall to join: a wall or a solid in or next to
/// its block.
fn supported_back(world: &World, block: CellPos) -> bool {
    let mats = world.materials();
    let any = |b: CellPos| block_cells(b).any(|p| world.get_bg(p).is_some_and(|c| !c.is_air()) || world.get(p).is_some_and(|c| matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder)));
    [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| any(CellPos::new(block.x + dx, block.y + dy)))
}

/// Is there something for a block to rest on, touching it: a solid against
/// one of its sides (not across a gap: a block left hanging over uneven
/// ground fell as soon as anything near it moved), rock it fills round, or
/// a wall behind it; or nothing at all, weightless.
fn supported(world: &World, block: CellPos) -> bool {
    let mats = world.materials();
    let solid = |p: CellPos| world.get(p).is_some_and(|c| matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder) && c.flags & platypus_sim::cell::flags::HELD == 0);
    let wall = block_cells(block).any(|p| world.get_bg(p).is_some_and(|c| !c.is_air()));
    let rock = block_cells(block).any(|p| world.get(p).is_some_and(|c| matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder) && !mats.soft(c.material)));
    let (x0, y0, b) = (block.x * BLOCK, block.y * BLOCK, BLOCK);
    let touching = (0..b).any(|i| solid(CellPos::new(x0 + i, y0 - 1)) || solid(CellPos::new(x0 + i, y0 + b)) || solid(CellPos::new(x0 - 1, y0 + i)) || solid(CellPos::new(x0 + b, y0 + i)));
    // (Weightless, nothing falls: a block holds where it's put.)
    let floats = world.gravity(y0 as f32) < crate::zerog::WEIGHTLESS;
    wall || rock || touching || floats
}

/// A bomb in flight looks as one in hand does: its item's picture.
fn dress_bombs(items: Option<Res<Items>>, icons: Option<Res<icons::Icons>>, mut new: Query<(&mut Sprite, &crate::props::Bomb), Added<crate::props::Bomb>>) {
    let (Some(items), Some(icons)) = (items, icons) else { return };
    for (mut sprite, bomb) in &mut new {
        let Some(picture) = items.id(bomb.item).and_then(|b| icons.get(b)) else { continue };
        sprite.image = picture.clone();
        sprite.color = Color::WHITE;
    }
}

/// A throw that lands where it's aimed: the arc to `to` (gravity's, a
/// longer one further off), as hard as an arm throws (`strength` ×
/// `THROW_REACH`, cells/s). Too far for that arc, the one needing least
/// (45° on the flat); beyond even that, as far as it goes toward it.
pub fn lob(from: Vec2, to: Vec2, strength: f32) -> Vec2 {
    let d = to - from;
    let g = crate::props::GRAVITY;
    let most = strength * THROW_REACH;
    // (In the air longer the further it goes: a lob, not a line.)
    let t = (d.length() / (strength * 0.8)).clamp(0.28, 1.0);
    let v = Vec2::new(d.x / t, d.y / t + 0.5 * g * t);
    if v.length() <= most {
        return v;
    }
    // (Launched halfway between the line to it and straight up: the
    // gentlest throw that gets there, v² = g x² / (2 cos²θ (x tanθ − y)).)
    let x = d.x.abs().max(1e-3);
    let up = std::f32::consts::FRAC_PI_4 + d.y.atan2(x) / 2.0;
    let under = 2.0 * up.cos().powi(2) * (x * up.tan() - d.y);
    let speed = if under > 0.0 { (g * x * x / under).sqrt().min(most) } else { most };
    Vec2::new(d.x.signum() * up.cos(), up.sin()) * speed
}

/// The hardest an arm throws: this many times a throw's `strength` (the
/// farthest on the flat, ~310 cells for a bomb).
const THROW_REACH: f32 = 1.8;

/// The block a mining tool would hit: with the smart cursor a tunnel the body
/// fits (a pickaxe) or the line toward the cursor (an axe, at trees);
/// without it the block under the cursor.
fn mine_at(world: &World, body: &Body, hand: Vec2, cursor: Vec2, smart: bool, (back, tier, reach): (bool, u8, f32)) -> Option<CellPos> {
    let reach = reach * BLOCK as f32;
    let can = |b: CellPos| minable(world, b, back, tier);
    match (smart, back) {
        (true, false) => target::tunnel_target(body.pos - body.half, body.pos + body.half, hand, cursor, reach, can),
        (true, true) => target::mine_target(hand, cursor, reach, can),
        (false, _) => target::cursor_target(hand, cursor, reach, can),
    }
}

/// A pickaxe's area mode keeps this share of its power (it takes many
/// cells a swing).
const AREA_POWER: f32 = 0.75;

/// A pickaxe's swing in area mode: its disc (centre, radius) and the cells
/// it takes. The disc sits where the line from the hand toward the cursor
/// first meets rock (a pick can't aim past it), else at the cursor (within
/// reach; with the smart cursor the line goes on to full reach past it).
/// What it takes is what it can get at from the hand: no more solid cells
/// between than the disc's radius (`World::within_reach`).
fn area_at(world: &World, hand: Vec2, cursor: Vec2, smart: bool, tier: u8, reach: f32, radius: f32) -> Option<(CellPos, i32, Vec<CellPos>)> {
    let reach = reach * BLOCK as f32;
    let to = cursor - hand;
    let dir = to.normalize_or(Vec2::X);
    let far = if smart { reach } else { to.length().min(reach) };
    let mats = world.materials();
    let solid = |p: Vec2| world.get(CellPos::from_world(p.x, p.y)).is_some_and(|c| matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder));
    let steps = (far * 2.0).ceil() as i32;
    let hit = (1..=steps).map(|i| hand + dir * (i as f32 * 0.5).min(far)).find(|&p| solid(p));
    let at = hit.unwrap_or(hand + dir * far);
    let (centre, radius) = (CellPos::from_world(at.x, at.y), radius.round() as i32);
    let cells = world.within_reach(centre, radius, CellPos::from_world(hand.x, hand.y), radius, tier);
    (!cells.is_empty()).then_some((centre, radius, cells))
}

/// With auto tool, the slot of the best tool for what's at the cursor.
fn auto_slot(world: &World, items: &Items, inv: &Inventory, bar: std::ops::Range<usize>, body: &Body, hand: Vec2, cursor: Vec2) -> Option<usize> {
    let first = bar.start;
    let tools: Vec<(usize, bool, u8, u8, f32)> = inv.slots[bar]
        .iter()
        .enumerate()
        .map(|(i, s)| (first + i, s))
        .filter_map(|(i, s)| match items.def(s.as_ref()?.item).use_ {
            Use::Mine { back, power, tier, reach, .. } => Some((i, back, tier, power, reach)),
            _ => None,
        })
        .collect();
    // The strongest tool of each kind that can reach something.
    let best = |want_back: bool| {
        tools
            .iter()
            .filter(|t| t.1 == want_back)
            .filter(|t| mine_at(world, body, hand, cursor, true, (want_back, t.2, t.4)).is_some())
            .max_by_key(|t| (t.2, t.3))
            .map(|t| t.0)
    };
    // What's under the cursor decides: something in the playfield wants a
    // pickaxe, a tree or wall with open air in front an axe.
    let at = CellPos::from_world(cursor.x, cursor.y);
    let front_solid = world.get(at).is_some_and(|c| matches!(world.materials().phys(c.material).kind, Kind::Static | Kind::Powder));
    if front_solid { best(false).or_else(|| best(true)) } else { best(true).or_else(|| best(false)) }
}

/// The player holds the weapon in its hand's slot (none in dev mode), and
/// what it holds counts toward its stats (held gear).
fn wield(
    items: Option<Res<Items>>,
    weapons: Option<Res<crate::combat::Weapons>>,
    hand: Res<Hand>,
    dev: Res<DevTools>,
    mut player: Query<(&Inventory, &mut crate::combat::Wielding, &mut crate::gear::Equipment), With<LocalPlayer>>,
    mut harpoon_in_hand: ResMut<crate::gear::hook::HarpoonInHand>,
) {
    let (Some(items), Some(weapons), Ok((inv, mut w, mut eq))) = (items, weapons, player.single_mut()) else { return };
    let held = inv.slots.get(hand.active()).copied().flatten().filter(|_| !dev.0);
    let in_hand = held.filter(|s| items.def(s.item).gear.is_some());
    if eq.held != in_hand {
        eq.held = in_hand;
    }
    // (A harpoon in hand: the left button fires it, `player::sample_keys`.)
    let harpoon = in_hand.is_some_and(|s| items.def(s.item).gear.as_ref().is_some_and(|g| g.hook.is_some()));
    if harpoon_in_hand.0 != harpoon {
        harpoon_in_hand.0 = harpoon;
    }
    // A weapon by its weapon id; anything else by its own, if it's held
    // (tools, wands, torches: `held` in weapons.ron).
    let want = held
        .map(|s| {
            let def = items.def(s.item);
            match &def.use_ {
                Use::Melee(id) | Use::Bow(id) => id.clone(),
                _ => def.id.clone(),
            }
        })
        .filter(|id| weapons.knows(id));
    if w.0 != want {
        w.0 = want;
    }
}

type User<'a> = (Entity, &'a Kinematics, &'a mut Inventory, Option<&'a crate::creatures::body::animation::HandPos>, (Option<&'a filter::PickupFilter>, Option<&'a crate::gear::Equipment>));
type StationHit<'a> = (Entity, &'a mut crate::craft::Station, &'a Kinematics);

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn use_hands(
    mut commands: Commands,
    mut input: ResMut<HandInput>,
    items: Option<Res<Items>>,
    tools: Res<ToolsConfig>,
    lights: Res<LightSettings>,
    torch_art: Option<Res<crate::light::TorchArt>>,
    mut hand: ResMut<Hand>,
    mut sim: ResMut<SimWorld>,
    mut chests: ResMut<chests::Chests>,
    mut player: Query<User, With<LocalPlayer>>,
    creatures: Query<&Kinematics, With<Creature>>,
    mut found: Query<(Entity, &mut chests::Chest, &Kinematics), Without<LocalPlayer>>,
    (crafting, mut stations): (Res<crate::craft::Crafting>, Query<StationHit, (Without<LocalPlayer>, Without<chests::Chest>)>),
    (book, weapons): (Res<crate::magic::Spellbook>, Option<Res<crate::combat::Weapons>>),
    (mut casts, mut swings, mut draws, mut sounds, mut drinks, mut dug, mut outs, mut recoils): (MessageWriter<crate::magic::CastRequest>, MessageWriter<crate::combat::MeleeRequest>, MessageWriter<crate::archery::DrawBow>, MessageWriter<crate::sound::PlaySound>, MessageWriter<crate::potion::Drink>, MessageWriter<crate::gold::Dug>, MessageWriter<lights::LightOut>, MessageWriter<crate::drift::Recoil>),
    (mut toasts, mut shots, mut picks): (MessageWriter<crate::progress::Toast>, MessageWriter<crate::guns::Shoot>, MessageWriter<PickStrike>),
) {
    let clicked = std::mem::take(&mut input.clicked);
    hand.cooldown = (hand.cooldown - DT).max(0.0);
    let (Some(items), Some(cursor)) = (items, input.cursor) else { return };
    let Ok((me, k, mut inv, hand_pos, (filter, eq))) = player.single_mut() else { return };
    // (A block the player won't pick up, dug, crumbles rather than drop.)
    let keeps = |s: &Stack| filter.is_none_or(|f| f.takes(&items, s));
    let from = hand_at(k);
    let slot = if input.auto { auto_slot(&sim.world, &items, &inv, hand.bar_slots(), &k.body, from, cursor).unwrap_or(hand.active()) } else { hand.active() };
    let Some(stack) = inv.slots[slot] else {
        hand.readying = false;
        return;
    };
    // A light (a torch, a flashlight, a lantern): a tap puts it down, held
    // its arc shows, let go it's thrown (`lights`).
    if let Some(kind) = lights::throwable(items.def(stack.item).light) {
        if input.primary {
            hand.held += DT;
            if input.secondary && hand.readying {
                hand.readying = false;
                hand.called_off = true;
            }
            if hand.held >= lights::HOLD_TO_THROW && !hand.called_off {
                hand.readying = true;
                let overhead = from + Vec2::new(k.loco.facing * 20.0, 24.0);
                commands.entity(me).insert(crate::creatures::body::animation::Aiming { at: overhead, left: 0.15 });
            }
            return;
        }
        let held = std::mem::take(&mut hand.held);
        if hand.readying {
            hand.readying = false;
            commands.entity(me).insert(crate::creatures::body::animation::Aiming { at: cursor, left: AIM_HOLD });
            let vel = lob(from, cursor, tools.bomb.throw_speed) + k.body.vel * 0.5;
            outs.write(lights::LightOut { by: me, item: stack.item, kind, how: lights::Out::Throw { from, vel } });
            inv.take(slot, 1);
        } else if held > 0.0 && !hand.called_off
            && let Some(block) = place_spot(&sim.world, from, cursor, &[], platypus_sim::MaterialId::AIR)
        {
            let at = Vec2::new((block.x as f32 + 0.5) * BLOCK as f32, block.y as f32 * BLOCK as f32);
            commands.entity(me).insert(crate::creatures::body::animation::Aiming { at, left: AIM_HOLD });
            let dir = Vec2::new(k.loco.facing, 0.08).normalize();
            outs.write(lights::LightOut { by: me, item: stack.item, kind, how: lights::Out::Place { at, dir } });
            inv.take(slot, 1);
        }
        hand.called_off = false;
        return;
    }
    hand.held = 0.0;
    // (Something else in hand: no throw readied.)
    if !matches!(items.def(stack.item).use_, Use::Throw(_)) {
        hand.readying = false;
    }
    match items.def(stack.item).use_.clone() {
        // (A pickaxe or axe swings while it's used: `combat`, by its id.)
        Use::Mine { back, power, tier, speed, reach, area } if input.primary && hand.cooldown == 0.0 => {
            swings.write(crate::combat::MeleeRequest { attacker: me, at: cursor, fresh: clicked });
            // A chest at the cursor, within reach, takes the hit (the last
            // one breaks it, spilling what's in it, and the chest).
            if !back
                && let Some((e, key, pos)) = chests::chest_at(cursor, found.iter())
                && pos.distance(from) <= reach * BLOCK as f32
            {
                hand.cooldown = 1.0 / speed.max(0.1);
                if let Ok((_, mut chest, _)) = found.get_mut(e)
                    && chest.hit(power as f32)
                {
                    chests.smash(&mut commands, &sim.world, &items, key, pos, true);
                    commands.entity(e).despawn();
                }
                return;
            }
            // So does a crafting station: the last blow knocks it back into
            // its item.
            if !back
                && let Some((e, kind, pos)) = crate::craft::station_at(cursor, stations.iter())
                && pos.distance(from) <= reach * BLOCK as f32
            {
                hand.cooldown = 1.0 / speed.max(0.1);
                if crafting.stations.get(kind).is_some_and(|d| d.fixed) {
                    if let Ok((_, mut station, _)) = stations.get_mut(e) {
                        station.struck = true;
                    }
                    sounds.write(crate::sound::PlaySound::at("mine_stone", pos));
                    return;
                }
                if let Ok((_, mut station, _)) = stations.get_mut(e)
                    && station.hit(power as f32)
                    && let Some(item) = crafting.stations.get(kind).and_then(|d| items.id(&d.id))
                {
                    spawn_drop(&mut commands, &items, pos, Stack::new(item, 1));
                    commands.entity(e).despawn();
                }
                return;
            }
            // Area mode: a round bite out of the rock nearest you.
            if !back && hand.area && area > 0.0 {
                let Some((centre, radius, _)) = area_at(&sim.world, from, cursor, hand.smart, tier, reach, area) else { return };
                let at = Vec2::new(centre.x as f32 + 0.5, centre.y as f32 + 0.5);
                let what = crate::sound::hooks::underfoot(&sim.world, centre);
                let power = ((power as f32 * AREA_POWER).round() as u8).max(1);
                let ore = ore_in(&sim.world, centre.offset(-radius, -radius), centre.offset(radius, radius));
                let report = sim.world.apply_edit(&WorldEdit::MineReach { center: centre, radius, from: CellPos::from_world(from.x, from.y), bite: radius, power, max_hardness: tier });
                if ore {
                    sounds.write(crate::sound::PlaySound::at("mine_ore", at));
                }
                let hit = match what {
                    Some("stone") => "mine_stone",
                    Some("sand") | Some("snow") => "mine_sand",
                    _ => "mine_dirt",
                };
                sounds.write(crate::sound::PlaySound::at(hit, at));
                picks.write(PickStrike { from, hard: matches!(hit, "mine_stone" | "mine_wood") });
                if !report.removed.is_empty() {
                    sounds.write(crate::sound::PlaySound::at("break", at).volume(0.8));
                }
                hand.cooldown = 1.0 / speed.max(0.1);
                recoils.write(crate::drift::Recoil { who: me, from, push: (from - at).normalize_or_zero() * crate::zerog::KICK_PICK, turns: true });
                for &(material, n) in &report.removed {
                    if let Some(item) = items.block(material) {
                        if keeps(&Stack::new(item, n)) {
                            spawn_drop(&mut commands, &items, at, Stack::new(item, n));
                        }
                    } else if sim.world.materials().def(material).counted {
                        dug.write(crate::gold::Dug(n));
                    } else if let Some(stack) = picked(&items, sim.world.materials(), material, n) {
                        spawn_drop(&mut commands, &items, at, stack);
                    }
                }
                return;
            }
            let Some(block) = mine_at(&sim.world, &k.body, from, cursor, hand.smart, (back, tier, reach)) else { return };
            // (What it sounds like: what's there, before the blow.)
            let centre = Vec2::new((block.x as f32 + 0.5) * BLOCK as f32, (block.y as f32 + 0.5) * BLOCK as f32);
            let what = if back { Some("wood") } else { crate::sound::hooks::underfoot(&sim.world, CellPos::from_world(centre.x, centre.y)) };
            let corner = CellPos::new(block.x * BLOCK, block.y * BLOCK);
            let ore = !back && ore_in(&sim.world, corner, corner.offset(BLOCK - 1, BLOCK - 1));
            let report = sim.world.apply_edit(&WorldEdit::MineBlock { block, power, max_hardness: tier, back });
            if ore {
                sounds.write(crate::sound::PlaySound::at("mine_ore", centre));
            }
            let hit = match what {
                Some("stone") => "mine_stone",
                Some("sand") | Some("snow") => "mine_sand",
                Some("wood") => "mine_wood",
                _ => "mine_dirt",
            };
            sounds.write(crate::sound::PlaySound::at(hit, centre));
            picks.write(PickStrike { from, hard: matches!(hit, "mine_stone" | "mine_wood") });
            if !report.removed.is_empty() {
                sounds.write(crate::sound::PlaySound::at("break", centre).volume(0.8));
            }
            debug!("hit {block:?} removed {:?}", report.removed);
            hand.cooldown = 1.0 / speed.max(0.1);
            // (Weightless, the blow pushes you back off what it struck.)
            recoils.write(crate::drift::Recoil { who: me, from, push: (from - centre).normalize_or_zero() * crate::zerog::KICK_PICK, turns: true });
            let centre = Vec2::new((block.x as f32 + 0.5) * BLOCK as f32, (block.y as f32 + 0.5) * BLOCK as f32);
            for &(material, n) in &report.removed {
                if let Some(item) = items.block(material) {
                    if keeps(&Stack::new(item, n)) {
                        spawn_drop(&mut commands, &items, centre, Stack::new(item, n));
                    }
                } else if sim.world.materials().def(material).counted {
                    dug.write(crate::gold::Dug(n));
                } else if let Some(stack) = picked(&items, sim.world.materials(), material, n) {
                    spawn_drop(&mut commands, &items, centre, stack);
                }
            }
        }
        Use::Vessel { holds, hot, acidproof } if input.primary || input.secondary => {
            let mats = sim.world.materials().clone();
            let mut st = stack;
            if input.secondary {
                let furnace = crate::craft::station_at(cursor, stations.iter())
                    .filter(|&(_, kind, pos)| crafting.stations.get(kind).is_some_and(|d| d.id == "furnace") && pos.distance(from) <= VESSEL_REACH);
                if furnace.is_some() {
                    // At a furnace: what the pack holds that melts, into it.
                    if hot && hand.cooldown == 0.0 && melt_into(&mut inv, &mut st, &items, &mats, holds) {
                        sounds.write(crate::sound::PlaySound::at("pour", cursor));
                        hand.cooldown = 0.4;
                    }
                } else if cursor.distance(from) <= VESSEL_REACH {
                    // Scoop the liquid at the cursor (one kind at a time).
                    let c = CellPos::from_world(cursor.x, cursor.y);
                    let mut taken = 0;
                    'scoop: for dy in -VESSEL_SCOOP..=VESSEL_SCOOP {
                        for dx in -VESSEL_SCOOP..=VESSEL_SCOOP {
                            let (have, n) = st.fill.map_or((None, 0), |(m, n)| (Some(m), n));
                            if n >= holds || taken >= VESSEL_RATE {
                                break 'scoop;
                            }
                            let p = c.offset(dx, dy);
                            let Some(cell) = sim.world.get(p) else { continue };
                            let ph = mats.phys(cell.material);
                            let fits = ph.kind == Kind::Liquid && (hot || !ph.hot) && (acidproof || ph.corrosive == 0) && have.is_none_or(|m| m == cell.material);
                            if fits && sim.world.pluck(p).is_some() {
                                st.fill = Some((cell.material, n + 1));
                                taken += 1;
                            }
                        }
                    }
                    if taken > 0 {
                        sounds.write(crate::sound::PlaySound::at("drip", cursor).volume(0.5));
                    }
                }
            } else if let Some((m, n)) = st.fill {
                // Pour: a stream from the hand that lands at the cursor (thrown
                // so, under gravity: a flight of `ticks`).
                let start = from + (cursor - from).normalize_or(Vec2::X) * 4.5;
                let to = cursor - start;
                let ticks = (to.length() / 2.25).clamp(6.0, 40.0);
                let g = platypus_sim::particles::GRAVITY;
                let aim = Vec2::new(to.x / ticks, to.y / ticks + 0.5 * g * ticks);
                let k = n.min(VESSEL_POUR);
                let mut rng = platypus_sim::rng::Rng::seeded(&[sim.world.tick(), n as u64, 0x7057]);
                for _ in 0..k {
                    // (Poured on purpose: it stays, not dried away as rain.)
                    let mut cell = mats.spawn(m, &mut rng);
                    cell.marks |= platypus_sim::cell::marks::KEPT;
                    let jiggle = (rng.next_u32() as f32 / u32::MAX as f32 - 0.5) * 0.06;
                    let v = aim * (1.0 + jiggle);
                    sim.world.emit(platypus_sim::Particle::new([start.x, start.y], [v.x, v.y], cell, 200, platypus_sim::Landing::Settle));
                }
                st.fill = (n > k).then_some((m, n - k));
            }
            inv.slots[slot] = Some(st);
        }
        // (A part of a block's worth is placed too: it fills what it can,
        // from the bottom, and the next fills the rest. A wall goes behind.)
        Use::Block(material) if input.primary && hand.cooldown == 0.0 && stack.count > 0 => {
            let bodies: Vec<Body> = creatures.iter().map(|k| k.body).collect();
            let wall = sim.world.materials().def(material).wall;
            let Some(block) = place_spot(&sim.world, from, cursor, &bodies, material) else { return };
            let report = sim.world.apply_edit(&WorldEdit::PlaceBlock { block, material, back: wall, most: stack.count });
            let centre = Vec2::new((block.x as f32 + 0.5) * BLOCK as f32, (block.y as f32 + 0.5) * BLOCK as f32);
            if report.placed > 0 {
                sounds.write(crate::sound::PlaySound::at("place", centre));
            }
            // (The soft ground it dug out to sit in: as if dug.)
            for &(dug, n) in &report.removed {
                if let Some(item) = items.block(dug) {
                    spawn_drop(&mut commands, &items, centre, Stack::new(item, n));
                }
            }
            inv.take(slot, report.placed);
            hand.cooldown = 1.0 / PLACE_RATE;
        }
        // Held, a throw readied: held up overhead, its arc shown (the
        // right button calls it off); let go, it flies, the arm after it.
        Use::Throw(_) if input.primary => {
            if input.secondary && hand.readying {
                hand.readying = false;
                hand.called_off = true;
            }
            if !hand.called_off {
                hand.readying = true;
                let overhead = from + Vec2::new(k.loco.facing * 20.0, 24.0);
                commands.entity(me).insert(crate::creatures::body::animation::Aiming { at: overhead, left: 0.15 });
            }
        }
        Use::Throw(_) if !hand.readying => hand.called_off = false,
        Use::Throw(what) => {
            hand.readying = false;
            commands.entity(me).insert(crate::creatures::body::animation::Aiming { at: cursor, left: AIM_HOLD });
            let strength = if what == Throwable::Dynamite { tools.dynamite.throw_speed } else { tools.bomb.throw_speed };
            let vel = lob(from, cursor, strength) + k.body.vel * 0.5;
            match what {
                Throwable::Bomb => spawn_bomb(&mut commands, from, vel, tools.bomb.clone()),
                Throwable::Dynamite => crate::props::spawn_dynamite(&mut commands, from, vel, tools.dynamite.clone()),
                Throwable::Glowstick => {
                    hand.thrown += 1;
                    let s = lights.glowstick.strength;
                    let color = if hand.thrown.is_multiple_of(2) { [0.25 * s, 1.0 * s, 0.45 * s] } else { [0.2 * s, 0.55 * s, 1.1 * s] };
                    spawn_glowstick(&mut commands, from, vel, color, lights.glowstick.secs, lights.glowstick.haze);
                }
            }
            inv.take(slot, 1);
        }
        // A focus casts its spell: the left button its first, the right
        // its second (or the first again, "alt"). The spell keeps its own
        // time (`magic::request`). The arm points at the cursor while
        // casting, and the spell leaves from its hand.
        Use::Focus { tier, element, ref spells, fixed } if input.primary || input.secondary => {
            let held = crate::magic::spells::focus_spells(&book.spells, tier, element, spells, &(if fixed { Default::default() } else { stack.roll }));
            let pick = if input.primary { held.first() } else { held.get(1).or(held.first()) };
            let Some(&spell) = pick else { return };
            commands.entity(me).insert(crate::creatures::body::animation::Aiming { at: cursor, left: AIM_HOLD });
            let from = hand_pos.and_then(|h| h.at).unwrap_or(from);
            // Out of the staff's head (its gem), not the hand that holds
            // it: unless that's through a wall, or the cursor's nearer
            // than the gem is (then the way the staff points, from it).
            let mats = sim.world.materials();
            let open = |p: Vec2| sim.world.get(CellPos::from_world(p.x, p.y)).is_some_and(|c| c.is_air() || !matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder));
            let head = weapons.as_ref().and_then(|w| w.pointer_tip(&items.def(stack.item).id, from, cursor, k.loco.facing)).filter(|&head| (0..=6).all(|i| open(from.lerp(head, i as f32 / 6.0))));
            let (from, toward) = match head {
                Some(head) if cursor.distance(from) > head.distance(from) + HEAD_CLEAR => (head, cursor),
                Some(head) => (head, head + (head - from).normalize_or(Vec2::X) * HEAD_CLEAR),
                None => (from, cursor),
            };
            casts.write(crate::magic::CastRequest { caster: me, spell, from, toward, alt: !input.primary });
        }
        Use::Melee(_) if input.primary => {
            swings.write(crate::combat::MeleeRequest { attacker: me, at: cursor, fresh: clicked });
        }
        // (Drawn while held, loosed on letting go: `archery::nock`.)
        Use::Bow(_) if input.primary && eq.map_or_else(|| items.id("arrow").map_or(0, |a| inv.count(a)), |eq| eq.ammo_count(Some(&inv), &items, "arrow")) > 0 => {
            draws.write(crate::archery::DrawBow { archer: me, at: cursor });
        }
        // (Fired at the cursor, a round of its ammo a shot: `guns`.)
        Use::Gun { .. } if input.primary => {
            commands.entity(me).insert(crate::creatures::body::animation::Aiming { at: cursor, left: AIM_HOLD });
            let from = hand_pos.and_then(|h| h.at).unwrap_or(from);
            shots.write(crate::guns::Shoot { shooter: me, item: stack.item, from, at: cursor, fresh: clicked });
        }
        // (Drunk, healed, the sickness after; or Armor Patch / Heart Vessel: `potion::drink`.)
        Use::Potion { .. } | Use::ArmorPatch { .. } | Use::HeartVessel if clicked => {
            drinks.write(crate::potion::Drink { who: me, slot });
        }
        Use::Chest if clicked => {
            let tried = placing::try_floor(&sim.world, cursor, platypus_worldgen::CHEST_SIZE).within(from, PLACE_REACH);
            let Some(feet) = set_down(&mut commands, &mut sim, &items, &tried, &mut toasts) else { return };
            chests.spawn_placed(&mut commands, feet);
            inv.take(slot, 1);
        }
        Use::Station(ref id) if clicked => {
            let Some(kind) = crafting.station(id) else { return warn!("crafting.ron: no station `{id}`") };
            let tried = crafting.try_place(&sim.world, cursor, kind).within(from, PLACE_REACH);
            let Some(feet) = set_down(&mut commands, &mut sim, &items, &tried, &mut toasts) else { return };
            // (Facing you: the pictures face right.)
            crafting.spawn_placed(&mut commands, kind, feet, from.x < feet.x);
            inv.take(slot, 1);
        }
        Use::Door if clicked => {
            let Some(bottom) = door_spot(&sim.world, from, cursor) else { return };
            let Some(door) = sim.world.materials().id("door") else { return };
            for dy in 0..DOOR_TALL {
                sim.world.apply_edit(&WorldEdit::PlaceBlock { block: bottom.offset(0, dy), material: door, back: false, most: u32::MAX });
            }
            let at = Vec2::new((bottom.x as f32 + 0.5) * BLOCK as f32, (bottom.y as f32 + 1.5) * BLOCK as f32);
            sounds.write(crate::sound::PlaySound::at("place", at));
            inv.take(slot, 1);
        }
        Use::Hammer { reach } if clicked => {
            let Some((block, back)) = hammer_at(&sim.world, from, cursor, reach) else { return };
            sim.world.apply_edit(&WorldEdit::ShapeBlock { block, back });
            let at = Vec2::new((block.x as f32 + 0.5) * BLOCK as f32, (block.y as f32 + 0.5) * BLOCK as f32);
            commands.entity(me).insert(crate::creatures::body::animation::Aiming { at, left: AIM_HOLD });
            sounds.write(crate::sound::PlaySound::at("place", at).pitch(1.5));
        }
        Use::Torch if clicked => {
            let Some(block) = place_spot(&sim.world, from, cursor, &[], platypus_sim::MaterialId::AIR) else { return };
            let Some(art) = torch_art.as_deref() else { return };
            let at = Vec2::new((block.x as f32 + 0.5) * BLOCK as f32, block.y as f32 * BLOCK as f32);
            commands.entity(me).insert(crate::creatures::body::animation::Aiming { at, left: AIM_HOLD });
            plant_torch(&mut commands, at, &lights, art);
            inv.take(slot, 1);
        }
        _ => {}
    }
}

/// A door's height, in blocks (the player's drawn 42 cells tall: a block's
/// room over their head).
const DOOR_TALL: i32 = 6;

/// Where a door would go for the cursor: its bottom block, on something
/// solid, the column of `DOOR_TALL` above it free (the cursor's block or
/// one under it), within six blocks.
fn door_spot(world: &World, from: Vec2, cursor: Vec2) -> Option<CellPos> {
    let mats = world.materials();
    let room = |b: CellPos| block_cells(b).all(|p| world.get(p).is_some_and(|c| c.is_air() || matches!(mats.phys(c.material).kind, Kind::Plant | Kind::Gas | Kind::Fire)));
    let solid = |b: CellPos| block_cells(b).filter(|&p| world.get(p).is_some_and(|c| matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder))).count() as i32 * 2 >= BLOCK * BLOCK;
    let at = CellPos::new((cursor.x / BLOCK as f32).floor() as i32, (cursor.y / BLOCK as f32).floor() as i32);
    let centre = Vec2::new((at.x as f32 + 0.5) * BLOCK as f32, (at.y as f32 + 0.5) * BLOCK as f32);
    if centre.distance(from) > 6.0 * BLOCK as f32 {
        return None;
    }
    (0..DOOR_TALL).map(|d| at.offset(0, -d)).find(|&b| solid(b.offset(0, -1)) && (0..DOOR_TALL).all(|k| room(b.offset(0, k))))
}

/// Right-click a door within reach, or Q (`chests::INTERACT`): open it,
/// Active swinging door animations, read both by `animate_doors`
/// and `light::compute_light` (synchronized LOS room reveal as the door swings!).
#[derive(Clone, Copy, Debug)]
pub struct SwingingDoor {
    pub min: Vec2,
    pub max: Vec2,
    pub opening: bool,
    pub t: f32,
}

impl SwingingDoor {
    pub const DURATION: f32 = 0.28;
    pub const CLOSE_DURATION: f32 = 0.22;
    /// Smooth 0..1 progress (0 = shut, 1 = wide open).
    pub fn openness(&self) -> f32 {
        let dur = if self.opening { Self::DURATION } else { Self::CLOSE_DURATION };
        let u = (self.t / dur).clamp(0.0, 1.0);
        if self.opening {
            1.0 - (1.0 - u).powi(3)
        } else {
            1.0 - u * u * (3.0 - 2.0 * u)
        }
    }
}

#[derive(Resource, Default, Clone)]
pub struct ActiveDoors(pub Vec<SwingingDoor>);

/// Cached nearest-neighbor pixel-art textures for wide gothic door faces and
/// turning door thickness edges, keyed by door height in cells (e.g. 48 or 24).
#[derive(Resource, Default)]
pub struct DoorArt {
    faces: std::collections::HashMap<u32, Handle<Image>>,
    edges: std::collections::HashMap<u32, Handle<Image>>,
}

impl DoorArt {
    pub fn face_width(h: u32) -> u32 {
        ((h as f32 * 0.54).round() as u32).clamp(14, 28)
    }

    fn face(&mut self, images: &mut Assets<Image>, h: u32) -> Handle<Image> {
        self.faces
            .entry(h)
            .or_insert_with(|| images.add(make_door_face_image(Self::face_width(h), h)))
            .clone()
    }

    fn edge(&mut self, images: &mut Assets<Image>, h: u32) -> Handle<Image> {
        self.edges.entry(h).or_insert_with(|| images.add(make_door_edge_image(h))).clone()
    }
}

/// Generates a hand-crafted pixel-art gothic oak door panel (`w × h`), hinge on the
/// left (`x = 0`), latch/handle on the right (`x = w - 1`). Flipped horizontally
/// when swinging left so iron strap hinges always stay anchored on the hinge jamb!
pub fn make_door_face_image(w: u32, h: u32) -> Image {
    let (wi, hi) = (w as i32, h as i32);
    let mut px = vec![0u8; (w * h * 4) as usize];
    let mut put = |x: i32, y_up: i32, rgba: [u8; 4]| {
        if x < 0 || x >= wi || y_up < 0 || y_up >= hi {
            return;
        }
        let row = (hi - 1 - y_up) as usize;
        let i = (row * w as usize + x as usize) * 4;
        px[i..i + 4].copy_from_slice(&rgba);
    };

    const OUTLINE: [u8; 4] = [14, 10, 8, 255];
    const DEEP_RECESS: [u8; 4] = [24, 16, 11, 255];
    const DARK_OAK: [u8; 4] = [44, 30, 20, 255];
    const MID_OAK: [u8; 4] = [66, 45, 30, 255];
    const WARM_OAK: [u8; 4] = [84, 59, 39, 255];
    const LIT_BEVEL: [u8; 4] = [108, 78, 52, 255];
    const IRON_DARK: [u8; 4] = [26, 28, 34, 255];
    const IRON_MID: [u8; 4] = [52, 56, 66, 255];
    const IRON_LIT: [u8; 4] = [90, 96, 110, 255];
    const RIVET: [u8; 4] = [122, 128, 142, 255];
    const BRASS_DARK: [u8; 4] = [116, 86, 38, 255];
    const BRASS_LIT: [u8; 4] = [174, 138, 66, 255];

    let stile = if wi >= 22 { 3 } else { 2 };
    let rail_top = if hi >= 36 { 4 } else { 3 };
    let rail_bot = if hi >= 36 { 4 } else { 3 };
    let mid_y = (hi * 42) / 100;
    let rail_mid_lo = mid_y - 2;
    let rail_mid_hi = mid_y + 1;

    // 1. Base aged oak planks + stiles + rails + outer frame outline.
    for y in 0..hi {
        for x in 0..wi {
            if x == 0 || x == wi - 1 || y == 0 || y == hi - 1 {
                put(x, y, OUTLINE);
                continue;
            }
            let in_stile = x <= stile || x >= wi - 1 - stile;
            let in_rail = y >= hi - 1 - rail_top || y <= rail_bot || (y >= rail_mid_lo && y <= rail_mid_hi);
            let h_val = platypus_sim::rng::hash(&[0xD00A, (x / 2) as u64, (y / 3) as u64]);
            let grain = ((y as f32 * 0.45 + x as f32 * 1.1).sin() > 0.55) as i32;
            let c = if in_stile || in_rail {
                // Raised outer frame timber with subtle top/left catchlight.
                if y == hi - 2 || x == 1 {
                    LIT_BEVEL
                } else if y == 1 || x == wi - 2 {
                    DARK_OAK
                } else if (h_val % 5) == 0 {
                    WARM_OAK
                } else if grain > 0 {
                    DARK_OAK
                } else {
                    MID_OAK
                }
            } else {
                // Interior vertical tongue-and-groove oak planks.
                let seam = (x - stile).rem_euclid(4) == 0;
                if seam {
                    DEEP_RECESS
                } else {
                    let plank_idx = ((x - stile) / 4) as u64;
                    let p_tone = (platypus_sim::rng::hash(&[0xB0A8, plank_idx]) % 3) as i32;
                    match (p_tone - grain).clamp(-1, 2) {
                        -1 => DARK_OAK,
                        0 => MID_OAK,
                        1 => WARM_OAK,
                        _ => MID_OAK,
                    }
                }
            };
            put(x, y, c);
        }
    }

    // 2. Gothic pointed-arch upper recessed panel + rectangular lower wainscot panel.
    let px0 = stile + 1;
    let px1 = wi - 2 - stile;
    let up_y0 = rail_mid_hi + 2;
    let up_y1 = hi - 2 - rail_top;
    if px1 - px0 >= 5 && up_y1 - up_y0 >= 6 {
        let mid_x = (px0 + px1) as f32 * 0.5;
        let half_w = (px1 - px0) as f32 * 0.5;
        let arch_start = if hi >= 32 { up_y1 - ((up_y1 - up_y0) / 3).max(4) } else { up_y1 + 1 };
        let inside_upper = |x: i32, y: i32| -> bool {
            if x < px0 || x > px1 || y < up_y0 || y > up_y1 {
                return false;
            }
            if y <= arch_start {
                return true;
            }
            let frac = (y - arch_start) as f32 / (up_y1 - arch_start).max(1) as f32;
            // Pointed gothic lancet curve.
            let max_dx = half_w * (1.0 - frac * frac * 0.85 - frac * 0.15);
            (x as f32 - mid_x).abs() <= max_dx + 0.35
        };
        for y in up_y0..=up_y1 {
            for x in px0..=px1 {
                if !inside_upper(x, y) {
                    continue;
                }
                let top_edge = !inside_upper(x, y + 1);
                let left_edge = !inside_upper(x - 1, y);
                let bot_edge = !inside_upper(x, y - 1);
                let right_edge = !inside_upper(x + 1, y);
                if top_edge || left_edge {
                    put(x, y, DEEP_RECESS);
                } else if bot_edge || right_edge {
                    put(x, y, LIT_BEVEL);
                } else {
                    // Recessed darker plank interior so gothic relief pops!
                    let seam = (x - px0).rem_euclid(4) == 0 && x != px0;
                    let grain = ((y as f32 * 0.6 + x as f32 * 1.4).sin() > 0.6) as i32;
                    put(x, y, if seam { OUTLINE } else if grain > 0 { DEEP_RECESS } else { DARK_OAK });
                }
            }
        }
    }

    let lo_y0 = rail_bot + 2;
    let lo_y1 = rail_mid_lo - 2;
    if px1 - px0 >= 5 && lo_y1 - lo_y0 >= 4 {
        for y in lo_y0..=lo_y1 {
            for x in px0..=px1 {
                if y == lo_y1 || x == px0 {
                    put(x, y, DEEP_RECESS);
                } else if y == lo_y0 || x == px1 {
                    put(x, y, LIT_BEVEL);
                } else {
                    let seam = (x - px0).rem_euclid(4) == 0 && x != px0;
                    put(x, y, if seam { OUTLINE } else { DARK_OAK });
                }
            }
        }
    }

    // 3. Forged wrought-iron strap hinges anchored on the left (hinge side `x = 0`)!
    let strap_len = ((wi as f32 * 0.68).round() as i32).clamp(8, wi - 4);
    let straps = [((hi * 76) / 100).min(hi - 4), ((hi * 20) / 100).max(3)];
    for &sy in &straps {
        // Hinge knuckle curl right on the hinge edge.
        for dy in -1..=2 {
            put(0, sy + dy, IRON_DARK);
            put(1, sy + dy, if dy == 1 { IRON_LIT } else { IRON_MID });
        }
        // Horizontal iron strap tapering to a gothic spear-tip.
        for x in 1..strap_len {
            let tip = x >= strap_len - 3;
            // Drop shadow directly below the iron strap.
            put(x, sy - 1, OUTLINE);
            put(x, sy, IRON_DARK);
            put(x, sy + 1, if tip && x == strap_len - 1 { IRON_DARK } else { IRON_MID });
            if !tip || x == strap_len - 3 {
                put(x, sy + 2, IRON_LIT);
            }
            // Fleur/spear flare near the tip on tall doors.
            if hi >= 34 && x == strap_len - 3 {
                put(x, sy + 3, IRON_MID);
                put(x, sy - 1, IRON_DARK);
            }
            // Hammered steel rivets spaced along the strap.
            if x >= 4 && x <= strap_len - 4 && (x - 4) % 4 == 0 {
                put(x, sy + 1, RIVET);
            }
        }
    }

    // 4. Forged iron corner L-brackets on latch corners (tall gothic doors).
    if hi >= 36 && wi >= 20 {
        for &(cy, dy) in &[(hi - 2, -1), (1, 1)] {
            for k in 0..4 {
                put(wi - 2 - k, cy, IRON_MID);
                put(wi - 2 - k, cy + dy, IRON_DARK);
                put(wi - 2, cy + dy * k, IRON_MID);
                put(wi - 3, cy + dy * k, IRON_DARK);
            }
            put(wi - 2, cy, IRON_LIT);
        }
    }

    // 5. Forged iron escutcheon plate + keyhole + antique brass drop-ring handle (latch side).
    let hx = wi - 4;
    let hy = mid_y;
    for dy in -3i32..=3 {
        for dx in -1i32..=1 {
            if dy.abs() == 3 && dx != 0 {
                continue;
            }
            let c = if dx == 0 && dy == 1 {
                OUTLINE // keyhole!
            } else if dy == 2 || dx == -1 {
                IRON_LIT
            } else {
                IRON_DARK
            };
            put(hx + dx, hy + dy, c);
        }
    }
    // Tarnished antique brass drop-ring hanging below the latch boss.
    put(hx, hy - 1, BRASS_LIT);
    put(hx - 1, hy - 2, BRASS_LIT);
    put(hx + 1, hy - 2, BRASS_DARK);
    put(hx - 1, hy - 3, BRASS_DARK);
    put(hx + 1, hy - 3, BRASS_DARK);
    put(hx, hy - 4, BRASS_LIT);
    put(hx, hy - 3, OUTLINE); // hole inside ring

    let mut image = Image::new(
        bevy::render::render_resource::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        px,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = bevy::image::ImageSampler::nearest();
    image
}

/// Generates the `6 × h` edge-on oak door thickness strip shown during the 3D swing
/// (`0° → 90°`) so the closed door edge seamlessly unfolds into the wide gothic face.
fn make_door_edge_image(h: u32) -> Image {
    let (w, hi) = (6u32, h as i32);
    let mut px = vec![0u8; (w * h * 4) as usize];
    let mut put = |x: i32, y_up: i32, rgba: [u8; 4]| {
        if x < 0 || x >= w as i32 || y_up < 0 || y_up >= hi {
            return;
        }
        let row = (hi - 1 - y_up) as usize;
        let i = (row * w as usize + x as usize) * 4;
        px[i..i + 4].copy_from_slice(&rgba);
    };
    let straps = [((hi * 76) / 100).min(hi - 4), ((hi * 20) / 100).max(3)];
    for y in 0..hi {
        let on_strap = straps.iter().any(|&sy| y >= sy && y <= sy + 1);
        for x in 0..6 {
            let c = if y == 0 || y == hi - 1 {
                [14, 10, 8, 255]
            } else if on_strap {
                if x == 1 || x == 4 { [90, 96, 110, 255] } else { [46, 50, 60, 255] }
            } else {
                match x {
                    0 => [28, 19, 13, 255],
                    1 => [96, 68, 45, 255],
                    2 | 3 => [66, 45, 30, 255],
                    4 => [46, 31, 21, 255],
                    _ => [24, 16, 11, 255],
                }
            };
            put(x, y, c);
        }
    }
    let mut image = Image::new(
        bevy::render::render_resource::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        px,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = bevy::image::ImageSampler::nearest();
    image
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DoorPhase {
    Opening,
    Open,
    Closing,
}

/// A swinging or wide-open gothic wooden door leaf rendered at `Z = -0.25`
/// (in front of background walls, recessed behind foreground stone, characters,
/// furniture, and dynamic lighting/LOS!).
#[derive(Component)]
pub struct DoorVisual {
    pub cell: CellPos,
    pub min: Vec2,
    pub max: Vec2,
    /// `+1.0` swings wide open to the right, `-1.0` swings wide open to the left.
    pub dir: f32,
    pub full_w: f32,
    pub auto_close: bool,
    phase: DoorPhase,
    t: f32,
    edge: Entity,
}

#[derive(Component)]
struct DoorEdgeVisual;

/// In front of background walls (`-1.0`) and foreground platforms/world tiles
/// (`0.0`) so wide-open door leaves never tuck behind wooden platforms, while
/// staying cleanly behind furniture (`5.9`), creatures (`10..11`), and light (`15.0`).
const Z_DOOR_FACE: f32 = 0.25;
const Z_DOOR_EDGE: f32 = 0.26;

impl DoorVisual {
    fn hinge_x(&self) -> f32 {
        if self.dir > 0.0 { self.max.x - 1.0 } else { self.min.x + 1.0 }
    }

    fn openness(&self) -> f32 {
        match self.phase {
            DoorPhase::Open => 1.0,
            DoorPhase::Opening => {
                let u = (self.t / SwingingDoor::DURATION).clamp(0.0, 1.0);
                1.0 - (1.0 - u).powi(3)
            }
            DoorPhase::Closing => {
                let u = (self.t / SwingingDoor::CLOSE_DURATION).clamp(0.0, 1.0);
                1.0 - u * u * (3.0 - 2.0 * u)
            }
        }
    }

    /// True if `pt` (world coords) lies over either the doorway opening OR the
    /// wide swung-open wooden door leaf itself (so RMB clicking the wide door shuts it!).
    pub fn contains(&self, pt: Vec2) -> bool {
        if pt.y < self.min.y || pt.y > self.max.y {
            return false;
        }
        if pt.x >= self.min.x && pt.x <= self.max.x {
            return true;
        }
        let open = self.openness();
        let face_w = self.full_w * (open * std::f32::consts::FRAC_PI_2).sin();
        let hinge = self.hinge_x();
        let (x0, x1) = if self.dir > 0.0 { (hinge, hinge + face_w) } else { (hinge - face_w, hinge) };
        pt.x >= x0 && pt.x <= x1
    }
}

/// Checks whether the room side `dir` (`+1.0` right / `-1.0` left) next to a doorway
/// has clear air space for the wide door leaf to swing into.
fn swing_side_clear(world: &World, min: Vec2, max: Vec2, dir: f32) -> bool {
    let start_x = if dir > 0.0 { max.x as i32 + 1 } else { min.x as i32 - 2 };
    let y0 = min.y as i32 + 6;
    let y1 = (max.y as i32 - 6).max(y0 + 1);
    let mut solid = 0;
    let mut total = 0;
    for step in (0..18).step_by(3) {
        let x = start_x + (dir as i32) * step;
        for y in (y0..y1).step_by(6) {
            total += 1;
            if world.is_solid(CellPos::new(x, y)) {
                solid += 1;
            }
        }
    }
    total == 0 || solid * 3 < total
}

fn choose_swing_dir(world: &World, min: Vec2, max: Vec2, opener_x: f32) -> f32 {
    let mid_x = (min.x + max.x) * 0.5;
    let preferred = if opener_x <= mid_x { 1.0 } else { -1.0 };
    if swing_side_clear(world, min, max, preferred) {
        preferred
    } else if swing_side_clear(world, min, max, -preferred) {
        -preferred
    } else {
        preferred
    }
}

fn emit_door_dust(sparks: &mut crate::vfx::Sparks, min: Vec2, max: Vec2) {
    let mid_x = (min.x + max.x) * 0.5;
    let dust = crate::magic::runes::Emitter {
        count: 6.0,
        life: (0.16, 0.36),
        colors: vec![(126, 112, 94), (88, 76, 64)],
        speed: 18.0,
        spread: std::f32::consts::PI,
        gravity: 28.0,
        drag: 3.0,
        size: 1.2,
        jitter: 4.0,
        glow: false,
    };
    sparks.emit(&dust, 5, Vec2::new(mid_x, min.y + 3.0), Vec2::Y, Vec2::ZERO);
}

#[allow(clippy::too_many_arguments)]
fn open_door_visual(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    art: &mut DoorArt,
    active: &mut ActiveDoors,
    sparks: &mut crate::vfx::Sparks,
    world: &World,
    existing: &mut Query<(Entity, &mut DoorVisual)>,
    cell: CellPos,
    min: Vec2,
    max: Vec2,
    opener_x: f32,
    auto_close: bool,
    immediate: bool,
) {
    // Reuse if a visual for this doorway is already mid-close or open.
    for (_, mut v) in existing.iter_mut() {
        if (v.min - min).length_squared() < 4.0 {
            let cur = v.openness();
            v.auto_close = auto_close;
            v.phase = if immediate { DoorPhase::Open } else { DoorPhase::Opening };
            v.t = if immediate { SwingingDoor::DURATION } else { (1.0 - (1.0 - cur).cbrt()) * SwingingDoor::DURATION };
            if !immediate {
                active.0.retain(|d| (d.min - min).length_squared() > 4.0);
                active.0.push(SwingingDoor { min, max, opening: true, t: v.t });
            }
            return;
        }
    }
    let dir = choose_swing_dir(world, min, max, opener_x);
    let h = ((max.y - min.y).round() as u32).max(8);
    let full_w = DoorArt::face_width(h) as f32;
    let face_img = art.face(images, h);
    let edge_img = art.edge(images, h);
    let mid_y = (min.y + max.y) * 0.5;
    let hinge_x = if dir > 0.0 { max.x - 1.0 } else { min.x + 1.0 };
    let initial_face_w = if immediate { full_w } else { 0.01 };
    let initial_edge_w = if immediate { 0.01 } else { 6.0 };

    let edge = commands
        .spawn((
            Name::new("DoorEdge"),
            DoorEdgeVisual,
            Sprite {
                image: edge_img,
                custom_size: Some(Vec2::new(initial_edge_w, h as f32)),
                ..default()
            },
            Transform::from_xyz(hinge_x - dir * initial_edge_w * 0.5, mid_y, Z_DOOR_EDGE),
            if immediate { Visibility::Hidden } else { Visibility::Visible },
        ))
        .id();

    commands.spawn((
        Name::new("DoorLeaf"),
        DoorVisual {
            cell,
            min,
            max,
            dir,
            full_w,
            auto_close,
            phase: if immediate { DoorPhase::Open } else { DoorPhase::Opening },
            t: if immediate { SwingingDoor::DURATION } else { 0.0 },
            edge,
        },
        Sprite {
            image: face_img,
            flip_x: dir < 0.0,
            color: Color::srgb(0.88, 0.88, 0.88),
            custom_size: Some(Vec2::new(initial_face_w, h as f32)),
            ..default()
        },
        Transform::from_xyz(hinge_x + dir * initial_face_w * 0.5, mid_y, Z_DOOR_FACE),
        if immediate { Visibility::Visible } else { Visibility::Hidden },
    ));

    if !immediate {
        active.0.retain(|d| (d.min - min).length_squared() > 4.0);
        active.0.push(SwingingDoor { min, max, opening: true, t: 0.0 });
        emit_door_dust(sparks, min, max);
    }
}

fn begin_close_door(
    active: &mut ActiveDoors,
    v: &mut DoorVisual,
    sounds: &mut MessageWriter<crate::sound::PlaySound>,
) {
    if v.phase == DoorPhase::Closing {
        return;
    }
    let cur = v.openness();
    v.phase = DoorPhase::Closing;
    v.t = ((1.0 - cur) * SwingingDoor::CLOSE_DURATION).clamp(0.0, SwingingDoor::CLOSE_DURATION * 0.85);
    active.0.retain(|d| (d.min - v.min).length_squared() > 4.0);
    active.0.push(SwingingDoor { min: v.min, max: v.max, opening: false, t: v.t });
    sounds.write(crate::sound::PlaySound::at("door_swing", (v.min + v.max) * 0.5).volume(0.75));
}

/// The open door nearest here, this near (cells), shut by somebody else (a
/// footman); not on anyone.
#[derive(Message, Clone, Copy, Debug)]
pub struct ShutDoor(pub Vec2);

fn shut_doors(mut asked: MessageReader<ShutDoor>, bodies: Query<&Kinematics, With<Creature>>, mut active: ResMut<ActiveDoors>, mut visuals: Query<&mut DoorVisual>, mut sounds: MessageWriter<crate::sound::PlaySound>) {
    const NEAR: f32 = 120.0;
    for ShutDoor(at) in asked.read() {
        let near = visuals.iter_mut().filter(|v| v.phase == DoorPhase::Open).map(|v| (((v.min + v.max) * 0.5).distance(*at), v)).filter(|(d, _)| *d < NEAR).min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, mut v)) = near else { continue };
        if bodies.iter().any(|b| b.body.pos.x + b.body.half.x > v.min.x - 4.0 && b.body.pos.x - b.body.half.x < v.max.x + 4.0 && (b.body.pos.y - (v.min.y + v.max.y) * 0.5).abs() < 48.0) {
            continue;
        }
        v.auto_close = false;
        begin_close_door(&mut active, &mut v, &mut sounds);
    }
}

#[allow(clippy::too_many_arguments)]
fn animate_doors(
    mut commands: Commands,
    time: Res<Time>,
    mut sim: ResMut<SimWorld>,
    mut images: ResMut<Assets<Image>>,
    mut art: ResMut<DoorArt>,
    mut active: ResMut<ActiveDoors>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    player: Query<&Kinematics, With<LocalPlayer>>,
    bodies: Query<&Kinematics, With<Creature>>,
    mut visuals: Query<(Entity, &mut DoorVisual, &mut Sprite, &mut Transform, &mut Visibility), Without<DoorEdgeVisual>>,
    mut edges: Query<(&mut Sprite, &mut Transform, &mut Visibility), With<DoorEdgeVisual>>,
    mut scan_timer: Local<f32>,
) {
    let dt = time.delta_secs();
    for d in &mut active.0 {
        d.t += dt;
    }
    active.0.retain(|d| d.t < if d.opening { SwingingDoor::DURATION } else { SwingingDoor::CLOSE_DURATION });

    let blocked = |min: Vec2, max: Vec2, pad: f32| {
        bodies.iter().any(|b| {
            let (bl, bh) = (b.body.pos - b.body.half, b.body.pos + b.body.half);
            bl.x < max.x + pad && bh.x > min.x - pad && bl.y < max.y && bh.y > min.y
        })
    };

    for (e, mut v, mut sp, mut tf, mut vis) in &mut visuals {
        // Validate that the doorway still exists and is open in the sim world.
        let Some((_, shut)) = sim.world.door_at(v.cell) else {
            commands.entity(v.edge).despawn();
            commands.entity(e).despawn();
            continue;
        };
        if shut {
            commands.entity(v.edge).despawn();
            commands.entity(e).despawn();
            continue;
        }

        match v.phase {
            DoorPhase::Opening => {
                v.t += dt;
                if v.t >= SwingingDoor::DURATION {
                    v.t = SwingingDoor::DURATION;
                    v.phase = DoorPhase::Open;
                }
            }
            DoorPhase::Open => {
                if v.auto_close && !blocked(v.min, v.max, DOOR_CLEAR) {
                    begin_close_door(&mut active, &mut v, &mut sounds);
                }
            }
            DoorPhase::Closing => {
                // If anyone steps back into the doorway mid-close, swing smoothly back open!
                if blocked(v.min, v.max, 1.5) {
                    let cur = v.openness();
                    v.phase = DoorPhase::Opening;
                    v.t = (1.0 - (1.0 - cur).cbrt()) * SwingingDoor::DURATION;
                    active.0.retain(|d| (d.min - v.min).length_squared() > 4.0);
                    active.0.push(SwingingDoor { min: v.min, max: v.max, opening: true, t: v.t });
                } else {
                    v.t += dt;
                    if v.t >= SwingingDoor::CLOSE_DURATION {
                        sim.world.apply_edit(&WorldEdit::ToggleDoor { cell: v.cell });
                        emit_door_dust(&mut sparks, v.min, v.max);
                        sounds.write(crate::sound::PlaySound::at("door_close", (v.min + v.max) * 0.5));
                        commands.entity(v.edge).despawn();
                        commands.entity(e).despawn();
                        continue;
                    }
                }
            }
        }

        // 3D hinge projection (`θ ∈ [0, π/2]`):
        // - Face width unfolds from `0` → `full_w` (`~26px` wide!) as `sin(θ)`
        // - Edge thickness foreshortens from `6px` → `0` as `cos(θ)`
        let open = v.openness();
        let theta = open * std::f32::consts::FRAC_PI_2;
        let face_w = v.full_w * theta.sin();
        let edge_w = 6.0 * theta.cos();
        let h = (v.max.y - v.min.y).max(8.0);
        let hinge_x = v.hinge_x();
        let mid_y = (v.min.y + v.max.y) * 0.5;

        if face_w >= 0.6 {
            *vis = Visibility::Visible;
            sp.custom_size = Some(Vec2::new(face_w, h));
            sp.flip_x = v.dir < 0.0;
            // Subtle directional shading as the door rotates into view, settling at 0.88 against the wall.
            let shade = 0.72 + 0.16 * theta.sin();
            sp.color = Color::srgb(shade, shade, shade);
            tf.translation = Vec3::new(hinge_x + v.dir * face_w * 0.5, mid_y, Z_DOOR_FACE);
        } else {
            *vis = Visibility::Hidden;
        }

        if let Ok((mut esp, mut etf, mut evis)) = edges.get_mut(v.edge) {
            if edge_w >= 0.5 {
                *evis = Visibility::Visible;
                esp.custom_size = Some(Vec2::new(edge_w, h));
                let eshade = 0.85 + 0.15 * theta.cos();
                esp.color = Color::srgb(eshade, eshade, eshade);
                etf.translation = Vec3::new(hinge_x - v.dir * edge_w * 0.5, mid_y, Z_DOOR_EDGE);
            } else {
                *evis = Visibility::Hidden;
            }
        }
    }

    // Periodic hydration: if a save loaded with already-open doors nearby, spawn their wide leaves!
    *scan_timer += dt;
    if *scan_timer >= 0.5 {
        *scan_timer = 0.0;
        if let Ok(pk) = player.single() {
            let pcell = CellPos::from_world(pk.body.pos.x, pk.body.pos.y);
            let (pbx, pby) = (pcell.x.div_euclid(BLOCK), pcell.y.div_euclid(BLOCK));
            let mut seen_mins: Vec<Vec2> = visuals.iter().map(|(_, v, ..)| v.min).collect();
            for dx in -28..=28 {
                for dy in -18..=18 {
                    let probe = CellPos::new((pbx + dx) * BLOCK + 2, (pby + dy) * BLOCK + 4);
                    let Some((blocks, false)) = sim.world.door_at(probe) else { continue };
                    let (lo, hi) = (blocks[0], blocks[blocks.len() - 1]);
                    let min = Vec2::new((lo.x * BLOCK) as f32, (lo.y * BLOCK) as f32);
                    if seen_mins.iter().any(|m| (*m - min).length_squared() < 4.0) {
                        continue;
                    }
                    seen_mins.push(min);
                    let max = Vec2::new(((hi.x + 1) * BLOCK) as f32, ((hi.y + 1) * BLOCK) as f32);
                    let dir = choose_swing_dir(&sim.world, min, max, pk.body.pos.x);
                    let h = ((max.y - min.y).round() as u32).max(8);
                    let full_w = DoorArt::face_width(h) as f32;
                    let face_img = art.face(&mut images, h);
                    let edge_img = art.edge(&mut images, h);
                    let mid_y = (min.y + max.y) * 0.5;
                    let hinge_x = if dir > 0.0 { max.x - 1.0 } else { min.x + 1.0 };
                    let edge = commands
                        .spawn((
                            Name::new("DoorEdge"),
                            DoorEdgeVisual,
                            Sprite { image: edge_img, custom_size: Some(Vec2::new(0.01, h as f32)), ..default() },
                            Transform::from_xyz(hinge_x, mid_y, Z_DOOR_EDGE),
                            Visibility::Hidden,
                        ))
                        .id();
                    commands.spawn((
                        Name::new("DoorLeaf"),
                        DoorVisual {
                            cell: probe,
                            min,
                            max,
                            dir,
                            full_w,
                            auto_close: false,
                            phase: DoorPhase::Open,
                            t: SwingingDoor::DURATION,
                            edge,
                        },
                        Sprite {
                            image: face_img,
                            flip_x: dir < 0.0,
                            color: Color::srgb(0.88, 0.88, 0.88),
                            custom_size: Some(Vec2::new(full_w, h as f32)),
                            ..default()
                        },
                        Transform::from_xyz(hinge_x + dir * full_w * 0.5, mid_y, Z_DOOR_FACE),
                    ));
                }
            }
        }
    }
}

/// Right-click a door (or its wide open leaf!) within reach, or Q (`chests::INTERACT`):
/// actively open it (leaves it propped wide open!) or swing it shut.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn doors(
    mut commands: Commands,
    (mouse, keys, dev, cursor, over_ui): (
        Res<ButtonInput<MouseButton>>,
        Res<ButtonInput<KeyCode>>,
        Res<crate::hands::DevTools>,
        Res<crate::camera::CursorWorld>,
        Res<crate::dev::PointerOverUi>,
    ),
    (mut sim, mut images, mut art, mut active, mut sparks): (
        ResMut<SimWorld>,
        ResMut<Assets<Image>>,
        ResMut<DoorArt>,
        ResMut<ActiveDoors>,
        ResMut<crate::vfx::Sparks>,
    ),
    containers: Query<&Kinematics, With<chests::Container>>,
    player: Query<&Kinematics, With<LocalPlayer>>,
    bodies: Query<&Kinematics, With<Creature>>,
    crafting: Res<crate::craft::Crafting>,
    stations: Query<(&crate::craft::Station, &Kinematics)>,
    mut visuals: Query<(Entity, &mut DoorVisual)>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
) {
    let key = keys.just_pressed(chests::INTERACT) && !dev.0;
    if !(mouse.just_pressed(MouseButton::Right) || key) || over_ui.0 {
        return;
    }
    let (Some(at), Ok(k)) = (cursor.0, player.single()) else { return };
    let reach = DOOR_REACH;
    let under_world = (at.distance(k.body.pos) <= reach)
        .then(|| CellPos::from_world(at.x, at.y))
        .filter(|&c| sim.world.door_at(c).is_some());
    let under_leaf = (at.distance(k.body.pos) <= reach + LEAF_REACH)
        .then(|| visuals.iter().find(|(_, v)| v.contains(at)).map(|(_, v)| v.cell))
        .flatten();
    let under = under_world.or(under_leaf);
    // (Q, nothing under the cursor: the nearest door in reach; not if a
    // chest's nearer, or a bed.)
    let cell = match under {
        Some(c) => c,
        None if key => {
            let Some((c, d)) = nearest_door(&sim.world, k.body.pos, reach) else { return };
            if containers.iter().any(|ck| ck.body.pos.distance(k.body.pos) < d.min(chests::REACH))
                || nearest_bed(&crafting, &stations, k.body.pos, reach).is_some_and(|(_, b)| b < d)
            {
                return;
            }
            c
        }
        None => return,
    };
    let Some((blocks, shut)) = sim.world.door_at(cell) else { return };
    let (lo, hi) = (blocks[0], blocks[blocks.len() - 1]);
    let (min, max) = (Vec2::new((lo.x * BLOCK) as f32, (lo.y * BLOCK) as f32), Vec2::new(((hi.x + 1) * BLOCK) as f32, ((hi.y + 1) * BLOCK) as f32));
    if shut {
        sim.world.apply_edit(&WorldEdit::ToggleDoor { cell });
        open_door_visual(&mut commands, &mut images, &mut art, &mut active, &mut sparks, &sim.world, &mut visuals, cell, min, max, k.body.pos.x, false, false);
        sounds.write(crate::sound::PlaySound::at("door_open", (min + max) * 0.5));
    } else {
        // (Not shut on anyone standing in the doorway.)
        if bodies.iter().any(|b| {
            let (bl, bh) = (b.body.pos - b.body.half, b.body.pos + b.body.half);
            bl.x < max.x && bh.x > min.x && bl.y < max.y && bh.y > min.y
        }) {
            return;
        }
        if let Some((_, mut v)) = visuals.iter_mut().find(|(_, v)| (v.min - min).length_squared() < 4.0) {
            v.auto_close = false;
            begin_close_door(&mut active, &mut v, &mut sounds);
        } else {
            sim.world.apply_edit(&WorldEdit::ToggleDoor { cell });
            sounds.write(crate::sound::PlaySound::at("door_close", (min + max) * 0.5));
        }
    }
}

/// A door (or a bed, an anvil) is used from this near (cells); by its open
/// leaf, so much further.
pub const DOOR_REACH: f32 = 6.0 * BLOCK as f32;
pub const LEAF_REACH: f32 = 24.0;

/// How near a door (cells, from the player's side) opens it as they walk
/// at it, and how far clear of it everyone must be before it swings shut.
const DOOR_NEAR: f32 = 3.5;
const DOOR_CLEAR: f32 = 12.0;

/// - Walking into a shut door swings it wide open and marks `auto_close: true`
///   so `animate_doors` smoothly swings it shut behind you once clear
///   (doors opened manually via RMB/Q stay propped wide open!).
/// - Humanoid monsters chasing into unlocked non-player-built doors rattle them
///   briefly (`0.38s`) and push them wide open!
#[allow(clippy::too_many_arguments)]
fn auto_doors(
    mut commands: Commands,
    time: Res<Time>,
    mut sim: ResMut<SimWorld>,
    mut images: ResMut<Assets<Image>>,
    mut art: ResMut<DoorArt>,
    player: Query<(&Kinematics, Option<&Controls>), With<LocalPlayer>>,
    monsters: Query<(Entity, &Kinematics, Option<&Controls>, Option<&crate::creatures::body::animation::Animator>, Option<&crate::creatures::brain::senses::Alert>), (With<Creature>, Without<LocalPlayer>)>,
    mut visuals: Query<(Entity, &mut DoorVisual)>,
    mut pushes: Local<std::collections::HashMap<Entity, (IVec2, f32)>>,
    mut active: ResMut<ActiveDoors>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
) {
    let dt = time.delta_secs();
    let Ok((k, controls)) = player.single() else { return };
    let span = |world: &World, cell: CellPos| {
        world.door_at(cell).map(|(blocks, shut)| {
            let (lo, hi) = (blocks[0], blocks[blocks.len() - 1]);
            (Vec2::new((lo.x * BLOCK) as f32, (lo.y * BLOCK) as f32), Vec2::new(((hi.x + 1) * BLOCK) as f32, ((hi.y + 1) * BLOCK) as f32), shut)
        })
    };
    // 1. Player walking into a shut door: swings wide open & auto-closes once clear.
    if let Some(want) = controls.map(|c| c.0.move_x).filter(|w| w.abs() > 0.3) {
        let dir = want.signum();
        let ahead = k.body.pos + Vec2::new(dir * (k.body.half.x + DOOR_NEAR), 0.0);
        let cell = CellPos::from_world(ahead.x, ahead.y);
        if let Some((min, max, true)) = span(&sim.world, cell) {
            sim.world.apply_edit(&WorldEdit::ToggleDoor { cell });
            open_door_visual(&mut commands, &mut images, &mut art, &mut active, &mut sparks, &sim.world, &mut visuals, cell, min, max, k.body.pos.x, true, false);
            sounds.write(crate::sound::PlaySound::at("door_open", (min + max) * 0.5));
        }
    }
    // 2. Actively hunting or searching humanoid/undead monsters pushing open
    //    unlocked dungeon (non-player-built) doors! Idle/wandering creatures
    //    never randomly open closed manor/citadel doors before you engage them.
    let mut active_pushers = std::collections::HashSet::new();
    for (me, mk, mctrl, anim, alert) in &monsters {
        let Some(alert) = alert.filter(|a| matches!(a.wary, crate::creatures::brain::senses::Wary::Hunting | crate::creatures::brain::senses::Wary::Searching)) else {
            continue;
        };
        if !anim.is_some_and(|a| a.def.opens_doors()) {
            continue;
        }
        // Probe in the direction the monster is moving OR toward its quarry's
        // last known position (so hesitating/jumping at a shut door never drops it).
        let goal_dx = alert.last.x - mk.body.pos.x;
        let goal_dy = (alert.last.y - mk.body.pos.y).abs();
        let dir = if let Some(w) = mctrl.map(|c| c.0.move_x).filter(|w| w.abs() > 0.1) {
            w.signum()
        } else if goal_dx.abs() > 4.0 && goal_dy < 64.0 {
            goal_dx.signum()
        } else {
            continue;
        };
        // (From right in front of it to its reach: a door's no thicker than
        // that reach, and looking only at the end of it, one pressed to the
        // wood looked out past the other side.)
        let reach = [1.0, 0.5 * (DOOR_NEAR + 5.0), DOOR_NEAR + 5.0];
        let found = reach.into_iter().flat_map(|on| [0.0f32, -6.0, 6.0].map(|dy| (on, dy))).find_map(|(on, dy)| {
            let ahead = mk.body.pos + Vec2::new(dir * (mk.body.half.x + on), dy);
            let cell = CellPos::from_world(ahead.x, ahead.y);
            let (min, max, true) = span(&sim.world, cell)? else { return None };
            Some((cell, min, max))
        });
        let Some((cell, min, max)) = found else { continue };
        if sim.world.door_player_built(cell) {
            continue;
        }
        // Key by canonical door origin (not raw pixel cell!) so 1-pixel body
        // bobs/hops against the door never reset the rattle timer.
        let door_key = IVec2::new(min.x as i32, min.y as i32);
        active_pushers.insert(me);
        let entry = pushes.entry(me).or_insert((door_key, 0.0));
        if entry.0 != door_key {
            *entry = (door_key, 0.0);
        }
        let before = entry.1;
        entry.1 += dt;
        if before == 0.0 {
            sounds.write(crate::sound::PlaySound::at("door_rattle", (min + max) * 0.5));
        }
        if entry.1 >= 0.32 {
            sim.world.apply_edit(&WorldEdit::ToggleDoor { cell });
            open_door_visual(&mut commands, &mut images, &mut art, &mut active, &mut sparks, &sim.world, &mut visuals, cell, min, max, mk.body.pos.x, true, false);
            sounds.write(crate::sound::PlaySound::at("door_open", (min + max) * 0.5).pitch(0.92));
            pushes.remove(&me);
        }
    }
    pushes.retain(|e, _| active_pushers.contains(e));
}

/// The nearest door within `reach` of `pos`, by its blocks' middles, and
/// how far.
fn nearest_door(world: &World, pos: Vec2, reach: f32) -> Option<(CellPos, f32)> {
    let me = CellPos::from_world(pos.x, pos.y);
    let (bx, by) = (me.x.div_euclid(BLOCK), me.y.div_euclid(BLOCK));
    (-6..=6)
        .flat_map(|dx| (-4..=4).map(move |dy| CellPos::new((bx + dx) * BLOCK + BLOCK / 2, (by + dy) * BLOCK + BLOCK / 2)))
        .filter(|&c| world.door_at(c).is_some())
        .map(|c| (c, Vec2::new(c.x as f32, c.y as f32).distance(pos)))
        .filter(|&(_, d)| d <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// The nearest bed within `reach` of `pos` (where its feet are), and how far.
fn nearest_bed(crafting: &crate::craft::Crafting, stations: &Query<(&crate::craft::Station, &Kinematics)>, pos: Vec2, reach: f32) -> Option<(Vec2, f32)> {
    stations
        .iter()
        .filter(|(s, _)| crafting.stations.get(s.kind).is_some_and(|d| d.bed))
        .map(|(_, k)| (k.body.pos - Vec2::Y * k.body.half.y, k.body.pos.distance(pos)))
        .filter(|&(_, d)| d <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Right-click a bed (or Q, nothing nearer to open): you'll wake there
/// after dying (`respawn::Checkpoint`, kept in the save) and mend dented Steel Hearts.
#[allow(clippy::too_many_arguments)]
pub fn beds(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    dev: Res<crate::hands::DevTools>,
    cursor: Res<crate::camera::CursorWorld>,
    over_ui: Res<crate::dev::PointerOverUi>,
    sim: Res<SimWorld>,
    crafting: Res<crate::craft::Crafting>,
    stations: Query<(&crate::craft::Station, &Kinematics)>,
    containers: Query<&Kinematics, With<chests::Container>>,
    mut player: Query<(&Kinematics, &mut crate::creatures::Health), With<LocalPlayer>>,
    mut checkpoint: ResMut<crate::respawn::Checkpoint>,
    mut toasts: MessageWriter<crate::progress::Toast>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
) {
    let key = keys.just_pressed(chests::INTERACT) && !dev.0;
    if !(mouse.just_pressed(MouseButton::Right) || key) || over_ui.0 {
        return;
    }
    let (Some(at), Ok((k, mut health))) = (cursor.0, player.single_mut()) else { return };
    let reach = DOOR_REACH;
    let under = stations
        .iter()
        .filter(|(s, _)| crafting.stations.get(s.kind).is_some_and(|d| d.bed))
        .find(|(_, b)| ((b.body.pos - at).abs() - b.body.half).max_element() <= 2.0)
        .map(|(_, b)| (b.body.pos - Vec2::Y * b.body.half.y, b.body.pos.distance(k.body.pos)));
    let feet = match under {
        Some((feet, d)) if d <= reach => feet,
        Some(_) => return,
        // (Q: the nearest bed, unless a chest or a door's nearer: Q opens those.)
        None if key => {
            let Some((feet, d)) = nearest_bed(&crafting, &stations, k.body.pos, reach) else { return };
            if containers.iter().any(|c| c.body.pos.distance(k.body.pos) < d.min(chests::REACH))
                || nearest_door(&sim.world, k.body.pos, reach).is_some_and(|(_, door)| door <= d)
            {
                return;
            }
            feet
        }
        None => return,
    };
    checkpoint.0 = Some(feet);
    let mended = health.hearts.as_mut().map_or(0, |p| {
        p.crack = 0.0;
        p.crack_kind = None;
        p.mend_steel(crate::creatures::MAX_STEEL_HEARTS)
    });
    let msg = if mended > 0 { "You'll wake here — armour mended" } else { "You'll wake here" };
    toasts.write(crate::progress::Toast(msg.into()));
    sounds.write(crate::sound::PlaySound::at("place", feet).pitch(0.5));
    info!("bed: checkpoint ({:.0}, {:.0})", feet.x, feet.y);
}

/// Right-click an Anvil (or press Q near one): hammers out all battered Steel
/// Hearts with bright forge sparks and a ringing anvil strike!
#[allow(clippy::too_many_arguments)]
pub fn anvils(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    dev: Res<crate::hands::DevTools>,
    cursor: Res<crate::camera::CursorWorld>,
    over_ui: Res<crate::dev::PointerOverUi>,
    sim: Res<SimWorld>,
    crafting: Res<crate::craft::Crafting>,
    stations: Query<(&crate::craft::Station, &Kinematics)>,
    containers: Query<&Kinematics, With<chests::Container>>,
    mut player: Query<(&Kinematics, &mut crate::creatures::Health), With<LocalPlayer>>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut toasts: MessageWriter<crate::progress::Toast>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
) {
    static FORGE_SPARKS: std::sync::LazyLock<crate::magic::runes::Emitter> = std::sync::LazyLock::new(|| crate::magic::runes::Emitter {
        count: 1.0,
        life: (0.28, 0.65),
        colors: vec![(255, 246, 200), (255, 196, 86), (242, 114, 38), (220, 230, 248)],
        speed: 112.0,
        spread: 1.3,
        gravity: 290.0,
        drag: 1.6,
        size: 1.5,
        jitter: 14.0,
        glow: true,
    });
    let key = keys.just_pressed(chests::INTERACT) && !dev.0;
    if !(mouse.just_pressed(MouseButton::Right) || key) || over_ui.0 {
        return;
    }
    let (Some(at), Ok((k, mut health))) = (cursor.0, player.single_mut()) else { return };
    let reach = DOOR_REACH;
    let is_anvil = |s: &crate::craft::Station| crafting.stations.get(s.kind).is_some_and(|d| d.id == "anvil");
    let under = stations
        .iter()
        .filter(|(s, _)| is_anvil(s))
        .find(|(_, b)| ((b.body.pos - at).abs() - b.body.half).max_element() <= 3.0)
        .map(|(_, b)| (b.body.pos, b.body.pos.distance(k.body.pos)));
    let anvil_pos = match under {
        Some((pos, d)) if d <= reach => pos,
        Some(_) => return,
        None if key => {
            let Some((pos, d)) = stations
                .iter()
                .filter(|(s, _)| is_anvil(s))
                .map(|(_, b)| (b.body.pos, b.body.pos.distance(k.body.pos)))
                .filter(|&(_, d)| d <= reach)
                .min_by(|a, b| a.1.total_cmp(&b.1))
            else {
                return;
            };
            if containers.iter().any(|c| c.body.pos.distance(k.body.pos) < d.min(chests::REACH))
                || nearest_door(&sim.world, k.body.pos, reach).is_some_and(|(_, door)| door <= d)
                || nearest_bed(&crafting, &stations, k.body.pos, reach).is_some_and(|(_, bed)| bed <= d)
            {
                return;
            }
            pos
        }
        None => return,
    };
    let Some(pool) = health.hearts.as_mut() else { return };
    let fixed = pool.mend_steel(crate::creatures::MAX_STEEL_HEARTS);
    if fixed > 0 {
        sounds.write(crate::sound::PlaySound::at("anvil_mend", anvil_pos));
        sparks.emit(&FORGE_SPARKS, 24, anvil_pos + Vec2::Y * 4.0, Vec2::Y, Vec2::ZERO);
        toasts.write(crate::progress::Toast(format!("Armour mended at the anvil (+{fixed} Steel)")));
    } else if under.is_some() {
        let msg = if pool.steel_max == 0 {
            "Wear armour to forge Steel Hearts"
        } else {
            "Your armour is already mended"
        };
        toasts.write(crate::progress::Toast(msg.into()));
    }
}

/// How far from the hands a chest or a station can be set down.
const PLACE_REACH: f32 = 6.0 * BLOCK as f32;

/// A piece set down where it was tried, if it can be: its soft ground
/// levelled (what's dug out dropped, to be picked up), its feet returned;
/// if not, the player told why.
fn set_down(commands: &mut Commands, sim: &mut SimWorld, items: &Items, tried: &placing::Tried, toasts: &mut MessageWriter<crate::progress::Toast>) -> Option<Vec2> {
    let feet = match tried.at {
        Ok(_) => tried.feet(),
        Err(why) => {
            toasts.write(crate::progress::Toast(why.say().into()));
            return None;
        }
    };
    if let Some(edit) = tried.level() {
        let report = sim.world.apply_edit(&edit);
        for &(material, n) in &report.removed {
            if let Some(item) = items.block(material) {
                spawn_drop(commands, items, feet + Vec2::Y * 4.0, Stack::new(item, n));
            }
        }
    }
    Some(feet)
}

/// What a hammer would shape: the block under the cursor, within `reach`
/// blocks, of a building material (`tile`): the one in front, else the
/// wall behind.
fn hammer_at(world: &World, from: Vec2, cursor: Vec2, reach: f32) -> Option<(CellPos, bool)> {
    let block = CellPos::new((cursor.x / BLOCK as f32).floor() as i32, (cursor.y / BLOCK as f32).floor() as i32);
    let centre = Vec2::new((block.x as f32 + 0.5) * BLOCK as f32, (block.y as f32 + 0.5) * BLOCK as f32);
    if centre.distance(from) > reach * BLOCK as f32 {
        return None;
    }
    let mats = world.materials();
    let built = |back: bool| block_cells(block).filter(|&p| (if back { world.get_bg(p) } else { world.get(p) }).is_some_and(|c| !c.is_air() && mats.tile(c.material).is_some())).count() as i32 * 8 >= BLOCK * BLOCK * 3;
    if built(false) {
        Some((block, false))
    } else if built(true) {
        Some((block, true))
    } else {
        None
    }
}

/// A furnace melts what the pack holds that melts (a metal's bars, its ore:
/// blocks whose material melts into a hot liquid) into the vessel `st`, up to
/// what it `holds`, one liquid at a time: a bar gives its 36 cells, ore half
/// (the rest is slag). Whether anything went in.
fn melt_into(inv: &mut Inventory, st: &mut Stack, items: &Items, mats: &platypus_sim::MaterialTable, holds: u32) -> bool {
    let (have, mut n) = st.fill.map_or((None, 0), |(m, n)| (Some(m), n));
    let mut into = have;
    for slot in inv.slots.iter_mut() {
        let Some(s) = slot.as_mut() else { continue };
        let Use::Block(m) = items.def(s.item).use_ else { continue };
        let molten = mats.phys(m).above_into;
        if molten == platypus_sim::MaterialId::AIR || mats.phys(molten).kind != Kind::Liquid || !mats.phys(molten).hot || into.is_some_and(|i| i != molten) {
            continue;
        }
        // (Cells of it per cell of metal: a bar's all metal, ore half.)
        let per = if mats.def(m).item.is_some() { 1 } else { 2 };
        let take = ((holds - n) * per).min(s.count);
        if take < per {
            continue;
        }
        let take = take - take % per;
        s.count -= take;
        n += take / per;
        into = Some(molten);
        if s.count == 0 {
            *slot = None;
        }
        if n >= holds {
            break;
        }
    }
    let changed = into.is_some() && (have.is_none() || n > st.fill.map_or(0, |f| f.1));
    if let Some(m) = into {
        st.fill = Some((m, n));
    }
    changed
}

/// Put a stack on the ground at `at`, popping out a little.
pub fn spawn_drop(commands: &mut Commands, items: &Items, at: Vec2, stack: Stack) {
    let h = platypus_sim::rng::hash(&[at.x.to_bits() as u64, at.y.to_bits() as u64, stack.item.0 as u64]);
    let jitter = (h % 1000) as f32 / 1000.0 - 0.5;
    let mut body = Body::new(at, Vec2::splat(2.25));
    body.vel = Vec2::new(jitter * 90.0, 105.0);
    let (r, g, b) = items.def(stack.item).color;
    commands.spawn((
        Name::new("Dropped"),
        Dropped { stack, age: 0.0, forced: false },
        Thrown { bounce: 0.2, slide: 0.75 },
        Kinematics { body, loco: Locomotion::default(), prev_pos: at },
        Sprite::from_color(Color::srgb_u8(r, g, b), Vec2::splat(4.5)),
        Transform::from_translation(at.extend(12.5)),
    ));
}

/// Pick-ups closer together than this (seconds) are a streak, each a step
/// higher (`STREAK_STEP` of the pitch), up to `STREAK_MOST` steps.
const STREAK_GAP: f32 = 0.6;
const STREAK_STEP: f32 = 0.04;
const STREAK_MOST: u32 = 12;
/// "Inventory full" at most this often (seconds).
const FULL_EVERY: f32 = 3.0;

#[derive(Default)]
struct Streak {
    n: u32,
    since: f32,
    full: f32,
}

type Collector<'a> = (&'a Kinematics, &'a mut Inventory, Option<&'a crate::progress::Progress>, Option<&'a filter::PickupFilter>);

/// Items on the ground drift to a nearby player with room, and are picked
/// up (said over its head: `pickups`).
fn collect(
    mut commands: Commands,
    items: Option<Res<Items>>,
    mut drops: Query<(Entity, &mut Dropped, &mut Kinematics), Without<LocalPlayer>>,
    mut players: Query<Collector, With<LocalPlayer>>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    mut picked: MessageWriter<crate::pickups::PickedUp>,
    mut streak: Local<Streak>,
    dying: Res<crate::death::Dying>,
) {
    let Some(items) = items else { return };
    // (Dead, it takes nothing up.)
    if dying.0.is_some() {
        return;
    }
    streak.since += DT;
    streak.full += DT;
    for (e, mut d, mut k) in &mut drops {
        d.age += DT;
        if d.age < 0.4 {
            continue;
        }
        for (pk, mut inv, progress, filter) in &mut players {
            let to = pk.body.pos - k.body.pos;
            let dist = to.length();
            // (What it won't pick up stays where it is, unless it's asked for.)
            if dist > MAGNET || (!d.forced && filter.is_some_and(|f| !f.takes(&items, &d.stack))) {
                continue;
            }
            if !inv.has_room(&items, &d.stack) {
                // (Said once in a while, while it stands by what won't fit.)
                if dist < GRAB * 3.0 && streak.full >= FULL_EVERY {
                    streak.full = 0.0;
                    picked.write(crate::pickups::PickedUp::Full);
                }
                continue;
            }
            if dist < GRAB {
                // Pick-ups in quick succession climb in pitch.
                streak.n = if streak.since < STREAK_GAP { (streak.n + 1).min(STREAK_MOST) } else { 0 };
                streak.since = 0.0;
                sounds.write(crate::sound::PlaySound::here("pickup").pitch(1.0 + STREAK_STEP * streak.n as f32));
                let new = progress.is_some_and(|p| !p.seen.contains(&items.def(d.stack.item).id));
                let left = inv.add_to_pack(&items, d.stack, crate::hands::items::HOTBAR * crate::hands::items::BARS);
                picked.write(crate::pickups::PickedUp::Item { stack: crate::hands::items::Stack { count: d.stack.count - left, ..d.stack }, new });
                if left == 0 {
                    commands.entity(e).despawn();
                } else {
                    d.stack.count = left;
                }
                break;
            }
            // Pulled in, through whatever is in the way.
            let speed = 90.0 + (MAGNET - dist) * 6.0;
            k.body.vel = Vec2::ZERO;
            k.body.pos += to / dist * speed * DT;
            break;
        }
    }
}

/// A plant picked (a herb, `MaterialDef::picks`): its item, one for each
/// so many cells of it dug (a part of one counting whole).
fn picked(items: &Items, mats: &platypus_sim::MaterialTable, material: platypus_sim::MaterialId, cells: u32) -> Option<Stack> {
    let (item, per) = mats.def(material).picks.as_ref()?;
    Some(Stack::new(items.id(item)?, cells.div_ceil((*per).max(1))))
}

/// A plant that's picked (healroot) cut through with a blade: the whole of
/// it (every cell of it joined to the one cut, near), taken out of the
/// world and dropped as its item where it stood. How many cells it took.
pub(crate) fn harvest(commands: &mut Commands, sim: &mut SimWorld, items: &Items, at: CellPos) -> u32 {
    let Some(material) = sim.world.get(at).map(|c| c.material) else { return 0 };
    if sim.world.materials().def(material).picks.is_none() {
        return 0;
    }
    let mut todo = vec![at];
    let mut seen = std::collections::HashSet::from([at]);
    let mut taken = Vec::new();
    while let Some(p) = todo.pop() {
        if taken.len() >= HARVEST_MOST || sim.world.get(p).is_none_or(|c| c.material != material) {
            continue;
        }
        taken.push(p);
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)] {
            let q = p.offset(dx, dy);
            if (q.x - at.x).abs() <= HARVEST_REACH && (q.y - at.y).abs() <= HARVEST_REACH && seen.insert(q) {
                todo.push(q);
            }
        }
    }
    for &p in &taken {
        sim.world.set(p, platypus_sim::Cell::AIR);
    }
    let n = taken.len() as u32;
    let (sx, sy) = taken.iter().fold((0, 0), |(x, y), p| (x + p.x, y + p.y));
    let middle = Vec2::new(sx as f32 / n.max(1) as f32 + 0.5, sy as f32 / n.max(1) as f32 + 0.5);
    if let Some(stack) = picked(items, sim.world.materials(), material, n) {
        spawn_drop(commands, items, middle, stack);
    }
    n
}

/// A harvest takes at most this many cells, this far from where it was
/// cut (a sprig, not the whole cave's).
const HARVEST_MOST: usize = 200;
const HARVEST_REACH: i32 = 16;

/// What a mining tool would take, lit (`mark`).
#[derive(Component)]
struct Marked;

/// Over the dark (the light overlay is at 15–15.5), under creatures' eyes.
const Z_MARK: f32 = 16.1;
/// A block too hard for the pickaxe in hand is lit this red.
const HARD: (u8, u8, u8) = (255, 84, 70);

/// The cells the mining tool in hand would take next, lit as Terraria's
/// smart cursor lights them: a see-through warm yellow over them (a
/// block, or area mode's bite), a little stronger at their edge, breathing
/// gently; over the dark, so it shows in it. Nothing it can take there, the
/// block under the cursor too hard for it: that block, red.
#[allow(clippy::too_many_arguments)]
fn mark(
    mut commands: Commands,
    time: Res<Time>,
    input: Res<HandInput>,
    items: Option<Res<Items>>,
    hand: Res<Hand>,
    dev: Res<DevTools>,
    sim: Res<SimWorld>,
    player: Query<(&Kinematics, &Inventory), With<LocalPlayer>>,
    mut images: ResMut<Assets<Image>>,
    mut marked: Query<(&mut Sprite, &mut Transform, &mut Visibility), With<Marked>>,
    mut last: Local<Vec<CellPos>>,
    mut was_hard: Local<bool>,
) {
    let cells = (|| {
        let (items, cursor, (k, inv)) = (items.as_ref()?, input.cursor?, player.single().ok()?);
        if dev.0 {
            return None;
        }
        let from = hand_at(k);
        let world = &sim.world;
        let slot = if input.auto { auto_slot(world, items, inv, hand.bar_slots(), &k.body, from, cursor).unwrap_or(hand.active()) } else { hand.active() };
        let &Use::Mine { back, tier, reach, area, .. } = &items.def(inv.slots[slot]?.item).use_ else { return None };
        if !back && hand.area && area > 0.0 {
            return area_at(world, from, cursor, hand.smart, tier, reach, area).map(|(_, _, cells)| (cells, false));
        }
        if let Some(b) = mine_at(world, &k.body, from, cursor, hand.smart, (back, tier, reach)) {
            return Some((block_cells(b).collect(), false));
        }
        // Nothing it can take: the block under the cursor, in reach, too
        // hard for it, lit red (the cursor says what it needs: `cursor`).
        let b = platypus_sim::block_of(CellPos::from_world(cursor.x, cursor.y));
        let centre = Vec2::new((b.x as f32 + 0.5) * BLOCK as f32, (b.y as f32 + 0.5) * BLOCK as f32);
        (!back && centre.distance(from) <= reach * BLOCK as f32 && too_hard(world, b, tier).is_some()).then(|| (block_cells(b).collect(), true))
    })()
    .unwrap_or_default();
    let (cells, hard): (Vec<CellPos>, bool) = cells;
    let Ok((mut sprite, mut tf, mut vis)) = marked.single_mut() else {
        commands.spawn((Name::new("Mining mark"), Marked, Sprite::default(), Transform::from_xyz(0.0, 0.0, Z_MARK), Visibility::Hidden));
        return;
    };
    if cells.is_empty() {
        *vis = Visibility::Hidden;
        last.clear();
        return;
    }
    *vis = Visibility::Visible;
    if *last != cells || *was_hard != hard {
        *was_hard = hard;
        let lo = cells.iter().fold(IVec2::MAX, |m, p| m.min(IVec2::new(p.x, p.y)));
        let hi = cells.iter().fold(IVec2::MIN, |m, p| m.max(IVec2::new(p.x, p.y)));
        let (w, h) = ((hi.x - lo.x + 1) as u32, (hi.y - lo.y + 1) as u32);
        let color = if hard { HARD } else { PLACE };
        // (A whole block, or blocks: the build panel, the same mark as
        // where a block would go, `panel`. A bite: its own shape.)
        let (image, rim) = if cells.len() as u32 == w * h {
            (panel(w as i32, h as i32, color), 1)
        } else {
            let set: std::collections::HashSet<CellPos> = cells.iter().copied().collect();
            let mut px = vec![0u8; (w * h * 4) as usize];
            for p in &cells {
                let edge = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| !set.contains(&CellPos::new(p.x + dx, p.y + dy)));
                let i = (((hi.y - p.y) as u32 * w + (p.x - lo.x) as u32) * 4) as usize;
                let (r, g, b) = color;
                px[i..i + 4].copy_from_slice(&[r, g, b, if edge { 150 } else { 88 }]);
            }
            let mut image = Image::new(
                bevy::render::render_resource::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                bevy::render::render_resource::TextureDimension::D2,
                px,
                bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
                bevy::asset::RenderAssetUsages::RENDER_WORLD,
            );
            image.sampler = bevy::image::ImageSampler::nearest();
            (image, 0)
        };
        sprite.image = images.add(image);
        sprite.custom_size = Some(Vec2::new((w + 2 * rim) as f32, (h + 2 * rim) as f32));
        tf.translation = Vec3::new(lo.x as f32 + w as f32 / 2.0, lo.y as f32 + h as f32 / 2.0, Z_MARK);
        *last = cells;
    }
    let breath = 0.85 + 0.15 * (time.elapsed_secs() * 3.5).sin();
    sprite.color = Color::srgba(1.0, 1.0, 1.0, breath);
}

/// Where the hands would build, lit (`outline`).
#[derive(Component)]
struct Placing;

/// What a build's spot is lit with: the mining mark's warm yellow where it
/// can go, amber for the hammer, red where it can't.
const PLACE: (u8, u8, u8) = (255, 214, 90);
const SHAPE: (u8, u8, u8) = (255, 168, 84);
const BLOCKED: (u8, u8, u8) = (255, 92, 78);

/// A see-through panel `w` by `h` cells, still a square, only its very
/// corners taken off (a cell each: not harsh), brighter along its edge and
/// with a thin dark rim outside that: it shows on grass, on sky, on snow
/// and in the dark.
fn panel(w: i32, h: i32, (r, g, b): (u8, u8, u8)) -> Image {
    let (iw, ih) = (w + 2, h + 2);
    let round = 1;
    // (How far a cell is inside the rounded panel: 0 outside, 1 its edge.)
    let inside = |x: i32, y: i32| {
        if x < 0 || y < 0 || x >= w || y >= h {
            return false;
        }
        let (cx, cy) = (x.min(w - 1 - x), y.min(h - 1 - y));
        cx + cy >= round
    };
    let mut px = vec![0u8; (iw * ih * 4) as usize];
    for y in 0..ih {
        for x in 0..iw {
            let (cx, cy) = (x - 1, y - 1);
            let near = |d: i32| [(d, 0), (-d, 0), (0, d), (0, -d)].into_iter().any(|(dx, dy)| inside(cx + dx, cy + dy));
            let i = ((y * iw + x) * 4) as usize;
            if inside(cx, cy) {
                let edge = [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().any(|(dx, dy)| !inside(cx + dx, cy + dy));
                px[i..i + 4].copy_from_slice(&[r, g, b, if edge { 190 } else { 96 }]);
            } else if near(1) {
                px[i..i + 4].copy_from_slice(&[12, 16, 22, 120]);
            }
        }
    }
    let mut image = Image::new(
        bevy::render::render_resource::Extent3d { width: iw as u32, height: ih as u32, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        px,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = bevy::image::ImageSampler::nearest();
    image
}

/// The spot the hands would build on or set something down at, lit as
/// Terraria lights it: a see-through panel over it, its corners rounded,
/// brighter at its edge, breathing gently (`panel`; what a mining tool
/// would take is lit yellow: `mark`).
#[allow(clippy::too_many_arguments)]
fn outline(
    mut commands: Commands,
    time: Res<Time>,
    mut images: ResMut<Assets<Image>>,
    mut placing_mark: Query<(&mut Sprite, &mut Transform, &mut Visibility), With<Placing>>,
    mut last: Local<Option<(IVec2, (u8, u8, u8))>>,
    input: Res<HandInput>,
    items: Option<Res<Items>>,
    hand: Res<Hand>,
    sim: Res<SimWorld>,
    crafting: Res<crate::craft::Crafting>,
    player: Query<(&Kinematics, &Inventory), With<LocalPlayer>>,
    creatures: Query<&Kinematics, With<Creature>>,
    mut gizmos: Gizmos,
) {
    let Ok((mut sprite, mut tf, mut vis)) = placing_mark.single_mut() else {
        commands.spawn((Name::new("Placing mark"), Placing, Sprite::default(), Transform::from_xyz(0.0, 0.0, Z_MARK), Visibility::Hidden));
        return;
    };
    *vis = Visibility::Hidden;
    let (Some(items), Some(cursor)) = (items, input.cursor) else { return };
    let Ok((k, inv)) = player.single() else { return };
    let from = hand_at(k);
    let slot = if input.auto { auto_slot(&sim.world, &items, inv, hand.bar_slots(), &k.body, from, cursor).unwrap_or(hand.active()) } else { hand.active() };
    let Some(stack) = inv.slots[slot] else { return };
    let world = &sim.world;
    // (What's lit: its middle, its size in cells, its colour.)
    let mut lit: Option<(Vec2, IVec2, (u8, u8, u8))> = None;
    let framed = |(c, size, ok): (Vec2, IVec2, bool)| Some((c, size, if ok { PLACE } else { BLOCKED }));
    let (block, color) = match &items.def(stack.item).use_ {
        Use::Station(id) => {
            if let Some(kind) = crafting.station(id) {
                lit = framed(placing::outline(&mut gizmos, world, &crafting.try_place(world, cursor, kind).within(from, PLACE_REACH)));
            }
            (None, PLACE)
        }
        Use::Chest => {
            lit = framed(placing::outline(&mut gizmos, world, &placing::try_floor(world, cursor, platypus_worldgen::CHEST_SIZE).within(from, PLACE_REACH)));
            (None, PLACE)
        }
        Use::Block(m) => {
            let bodies: Vec<Body> = creatures.iter().map(|k| k.body).collect();
            (place_spot(world, from, cursor, &bodies, *m), PLACE)
        }
        Use::Torch => (place_spot(world, from, cursor, &[], platypus_sim::MaterialId::AIR), PLACE),
        Use::Hammer { reach } => (hammer_at(world, from, cursor, *reach).map(|(b, _)| b), SHAPE),
        Use::Door => {
            if let Some(b) = door_spot(world, from, cursor) {
                let size = Vec2::new(BLOCK as f32, (BLOCK * DOOR_TALL) as f32);
                let c = Vec2::new((b.x as f32 + 0.5) * BLOCK as f32, b.y as f32 * BLOCK as f32 + size.y / 2.0);
                lit = Some((c, IVec2::new(BLOCK, BLOCK * DOOR_TALL), PLACE));
                let _ = size;
            }
            (None, PLACE)
        }
        _ => (None, PLACE),
    };
    if let Some(b) = block {
        let c = Vec2::new((b.x as f32 + 0.5) * BLOCK as f32, (b.y as f32 + 0.5) * BLOCK as f32);
        lit = Some((c, IVec2::splat(BLOCK), color));
    }
    let Some((c, size, rgb)) = lit else { return };
    if *last != Some((size, rgb)) {
        sprite.image = images.add(panel(size.x, size.y, rgb));
        sprite.custom_size = Some(Vec2::new(size.x as f32 + 2.0, size.y as f32 + 2.0));
        *last = Some((size, rgb));
    }
    tf.translation = c.extend(Z_MARK);
    *vis = Visibility::Visible;
    sprite.color = Color::srgba(1.0, 1.0, 1.0, 0.88 + 0.12 * (time.elapsed_secs() * 3.5).sin());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A chunk of air, stone up to row 15, and what `paint` puts over it.
    fn ground(paint: &[(&str, std::ops::Range<i32>, std::ops::Range<i32>)]) -> World {
        use std::sync::Arc;
        let mats = Arc::new(platypus_sim::MaterialTable::from_ron(include_str!("../../../../assets/data/materials.ron")).unwrap());
        let mut w = World::new(1, mats.clone());
        w.insert_chunk(platypus_sim::Chunk::filled(platypus_sim::ChunkPos::new(0, 0), platypus_sim::Cell::AIR));
        let mut rng = platypus_sim::rng::Rng::seeded(&[1]);
        let mut put = |name: &str, xs: std::ops::Range<i32>, ys: std::ops::Range<i32>| {
            let id = mats.expect_id(name);
            for x in xs {
                for y in ys.clone() {
                    w.set(CellPos::new(x, y), mats.spawn(id, &mut rng));
                }
            }
        };
        put("stone", 0..64, 0..16);
        for (m, xs, ys) in paint {
            put(m, xs.clone(), ys.clone());
        }
        w
    }

    /// Every kit fits: nothing it carries left over, everything it wears
    /// worn (the dev kit's first ten in the hotbar).
    #[test]
    fn every_kit_fits() {
        let items = items::test_items();
        for kit in &items.kits {
            let (mut inv, mut eq) = (Inventory::new(PACK), crate::gear::Equipment::default());
            let over = put_on(&items, kit, &mut inv, &mut eq, false);
            assert!(over.is_empty(), "{}: no room for {:?}", kit.name, over.iter().map(|s| items.def(s.item).name.clone()).collect::<Vec<_>>());
            let worn = eq.worn.iter().flatten().count();
            assert_eq!(worn, kit.wear.len(), "{}: {worn} of {} worn", kit.name, kit.wear.len());
        }
        let dev = items.kit("dev");
        let (mut inv, mut eq) = (Inventory::new(PACK), crate::gear::Equipment::default());
        put_on(&items, dev, &mut inv, &mut eq, false);
        assert_eq!(inv.slots[0].as_ref().map(|s| s.item), items.id("mithril_pickaxe"));
        assert_eq!(inv.slots[1].as_ref().map(|s| s.item), items.id("mithril_longsword"));
        // (And a repulsor ward to try, in the pack.)
        let ward = items.id("repulsor_ward");
        assert!(ward.is_some() && inv.slots.iter().flatten().any(|s| Some(s.item) == ward), "the dev kit carries a repulsor ward");
    }

    /// Healroot dug with a pick: picked, one for every 24 cells of it (a
    /// part of one counting), no block of it.
    #[test]
    fn digging_a_herb_picks_it() {
        let mut w = ground(&[("healroot", 9..12, 16..19)]);
        let items = items::test_items();
        let herb = w.materials().expect_id("healroot");
        assert!(items.block(herb).is_none(), "no block of a herb");
        let report = w.apply_edit(&WorldEdit::MineBlock { block: CellPos::new(1, 2), power: 25, max_hardness: 70, back: false });
        let dug = report.removed.iter().find(|(m, _)| *m == herb).map_or(0, |&(_, n)| n);
        assert_eq!(dug, 9, "the tuft dug: {:?}", report.removed);
        let got = picked(&items, w.materials(), herb, dug).expect("picked");
        assert_eq!((items.def(got.item).id.as_str(), got.count), ("healroot", 1));
        assert_eq!(picked(&items, w.materials(), herb, 63).map(|s| s.count), Some(3), "a whole sprig: three");
    }

    /// Bricks on uneven ground: into the dirt's block, flush (the dirt dug
    /// out, given back), not hanging over it with a gap under.
    #[test]
    fn a_block_goes_down_into_uneven_ground_not_over_a_gap() {
        // Dirt 3 high on the stone over block column 2 (x 16..24), block row 2.
        let mut w = ground(&[("dirt", 16..24, 16..19), ("dirt", 20..24, 19..20)]);
        let brick = w.materials().expect_id("brick");
        let (into, over) = (CellPos::new(2, 2), CellPos::new(2, 3));
        assert!(free(&w, into, &[], brick) && supported(&w, into), "into the dirt's block");
        assert!(free(&w, over, &[], brick) && !supported(&w, over), "not over it, hanging");
        let report = w.apply_edit(&WorldEdit::PlaceBlock { block: into, material: brick, back: false, most: u32::MAX });
        assert!(report.removed.iter().any(|(m, n)| *m == w.materials().expect_id("dirt") && *n == 28), "the dirt dug out: {:?}", report.removed);
        let bottom = (16..24).filter(|&x| w.get(CellPos::new(x, 16)).is_some_and(|c| c.material == brick)).count();
        assert!(bottom >= 6, "sitting on the stone: {bottom} of its bottom row brick");
        // A whole block of ground is for a pickaxe.
        let solid = ground(&[("dirt", 24..32, 16..24)]);
        assert!(!free(&solid, CellPos::new(3, 2), &[], brick));
        // A little rock in it stays, the block round it; a lot, no.
        let rocky = ground(&[("stone", 32..40, 16..18)]);
        assert!(free(&rocky, CellPos::new(4, 2), &[], brick));
        let rockier = ground(&[("stone", 32..40, 16..21)]);
        assert!(!free(&rockier, CellPos::new(4, 2), &[], brick));
    }

    /// Into a puddle: the water's pushed up out of the block.
    #[test]
    fn a_block_pushes_water_aside() {
        let mut w = ground(&[("water", 16..24, 16..22)]);
        let (brick, water) = (w.materials().expect_id("brick"), w.materials().expect_id("water"));
        let block = CellPos::new(2, 2);
        assert!(free(&w, block, &[], brick) && supported(&w, block));
        w.apply_edit(&WorldEdit::PlaceBlock { block, material: brick, back: false, most: u32::MAX });
        let inside = platypus_sim::block_cells(block).filter(|&p| w.get(p).is_some_and(|c| c.material == water)).count();
        let above = (16..24).flat_map(|x| (24..40).map(move |y| CellPos::new(x, y))).filter(|&p| w.get(p).is_some_and(|c| c.material == water)).count();
        assert_eq!(inside, 0);
        assert_eq!(above, 48, "every cell of it above");
    }

    /// Where a throw from the origin comes back down to its own height.
    fn lands(v: Vec2) -> f32 {
        v.x * 2.0 * v.y / crate::props::GRAVITY
    }

    /// On the flat it lands where it's aimed, out to ~300 cells (both
    /// ways); aimed further, it goes as far as an arm throws, never less.
    #[test]
    fn a_throw_lands_where_aimed_out_to_its_reach() {
        for x in [20.0, 80.0, 160.0, 240.0, 300.0] {
            for side in [1.0, -1.0] {
                let at = lob(Vec2::ZERO, Vec2::new(side * x, 0.0), 360.0);
                assert!((lands(at) - side * x).abs() < 1.0, "{x} {side}: {}", lands(at));
            }
        }
        let far = lands(lob(Vec2::ZERO, Vec2::new(600.0, 0.0), 360.0));
        assert!(far > 300.0 && far < 320.0, "{far}");
        // (Up a slope too: the gentlest arc reaches a ledge it can.)
        let v = lob(Vec2::ZERO, Vec2::new(180.0, 80.0), 360.0);
        let t = 180.0 / v.x;
        assert!((v.y * t - 0.5 * crate::props::GRAVITY * t * t - 80.0).abs() < 1.0, "{v}");
    }
}

/// Ore or a gem anywhere from `lo` to `hi` (cells, inclusive): what a pick
/// struck rings for (`mine_ore`).
fn ore_in(world: &platypus_sim::World, lo: CellPos, hi: CellPos) -> bool {
    let mats = world.materials();
    (lo.y..=hi.y).any(|y| (lo.x..=hi.x).any(|x| world.get(CellPos::new(x, y)).is_some_and(|c| !c.is_air() && matches!(mats.def(c.material).loot, platypus_sim::Loot::Ore | platypus_sim::Loot::Gem))))
}
