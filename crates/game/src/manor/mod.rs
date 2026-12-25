//! The haunted manor, as it's played (what's built, and who's in it:
//! `worldgen/src/sites/manor.rs`).
//!
//! The house was barred from within on the wedding night, and then it
//! snowed. What there is to know of it is lying about in it, by a dozen
//! different hands (`pages.rs`); nothing on the screen says what to do.
//!
//! - `locks.rs`: the barred doors (from inside, the bar lifts), the vault's
//!   door and its key, the hook that key hangs on, the bell.
//! - `pages.rs`: what's to be read, and reading it.
//! - `music.rs`: the harpsichord the guests dance to, and its stopping.
//! - `glimpse.rs`: the bride, stood in empty rooms; and gone.
//! - `after.rs`: the house once she's free, or once she's dead.
//!
//! The people in it are creatures (`creatures/custom/household.rs`,
//! `poltergeist.rs`). What's been done in it is noted on the player
//! (`Progress::done`, saved), by the names below.

use std::collections::HashMap;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::clock::Keeps;
use crate::creatures::{Controls, Creature, Disguised, Health, Kinematics};
use crate::creatures::player::LocalPlayer;
use crate::world::SimWorld;

pub mod after;
pub mod glimpse;
pub mod locks;
pub mod music;
pub mod pages;

/// The dance is broken: a guest touched, or the music stopped.
pub const WOKEN: &str = "manor:woken";
/// The bell's been rung three times, for the bridegroom.
pub const RUNG: &str = "manor:rung";
/// The vault's key's been had, some way or other.
pub const KEY: &str = "manor:key";
/// Lord Carrow's said it (`talk/father.ron`).
pub const TOLD: &str = "father_told";
/// She's free (`talk/ghost_bride.ron`).
pub const FREED: &str = "bride_freed";

pub struct ManorPlugin;

impl Plugin for ManorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Manor>().add_systems(PreUpdate, find).add_systems(FixedUpdate, (wrong, haunts));
        locks::install(app);
        pages::install(app);
        music::install(app);
        glimpse::install(app);
        after::install(app);
    }
}

/// Where things are in it: its pages, its places (`ChunkGenerator::marks`),
/// as the world stores them.
#[derive(Resource, Default)]
pub struct Manor {
    of: Option<usize>,
    pub pages: Vec<(String, Vec2)>,
    places: HashMap<String, Vec2>,
}

/// The copy of a place nearest the players (a world may go round).
pub fn seen(sim: &SimWorld, at: Vec2) -> Vec2 {
    Vec2::new(sim.world.near(at.x as i32) as f32 + 0.5, at.y)
}

impl Manor {
    /// A place in it, by name (`worldgen`: `place`), nearest the players.
    pub fn place(&self, sim: &SimWorld, name: &str) -> Option<Vec2> {
        self.places.get(name).map(|p| seen(sim, *p))
    }

    /// Every place whose name begins so (the rest of its name, where).
    pub fn places<'a>(&'a self, sim: &'a SimWorld, of: &'a str) -> impl Iterator<Item = (&'a str, Vec2)> + 'a {
        self.places.iter().filter_map(move |(n, p)| Some((n.strip_prefix(of)?, seen(sim, *p))))
    }
}

/// A new world: where its manor's things are.
fn find(sim: Option<Res<SimWorld>>, mut m: ResMut<Manor>) {
    let Some(sim) = sim else { return };
    let of = std::sync::Arc::as_ptr(&sim.generator) as *const () as usize;
    if m.of == Some(of) {
        return;
    }
    *m = Manor { of: Some(of), ..default() };
    for (at, what) in sim.generator.marks() {
        let at = Vec2::new(at.x as f32, at.y as f32);
        if let Some(id) = what.strip_prefix("page:") {
            m.pages.push((id.into(), at));
        } else if let Some(name) = what.strip_prefix("place:") {
            m.places.insert(name.into(), at);
        }
    }
}

/// A wraith of the house, in the room it haunts: it hangs there till
/// somebody comes in; it doesn't come up through three floors at the sound
/// of a door. (Its leash, `Keeps`: its place.)
#[derive(Component, Debug)]
struct Waits;

/// The house, from its front door (`worldgen`: 2816 x 1536).
const HOUSE: (Vec2, Vec2) = (Vec2::new(-548.0, -1024.0), Vec2::new(2268.0, 512.0));
/// It sees you this near, in the same room (cells).
const SEES: f32 = 230.0;
const STOREY: f32 = 84.0;

#[allow(clippy::type_complexity)]
fn haunts(
    mut commands: Commands,
    sim: Res<SimWorld>,
    manor: Res<Manor>,
    come: Query<(Entity, &Creature, &Kinematics, Has<Keeps>), (Added<Creature>, Without<Waits>)>,
    mut waiting: Query<(Entity, &mut Kinematics, &mut Health, &mut Controls, Has<Wronged>), (With<Waits>, Without<LocalPlayer>)>,
    player: Query<&Kinematics, With<LocalPlayer>>,
) {
    for (e, who, k, kept) in &come {
        if !["frost_wraith", "chain_wraith"].contains(&who.kind.as_str()) {
            continue;
        }
        let Some(door) = manor.place(&sim, "door:front") else { continue };
        let off = k.body.pos - door;
        if off.cmpge(HOUSE.0).all() && off.cmplt(HOUSE.1).all() {
            commands.entity(e).insert((Waits, Disguised));
            if !kept {
                commands.entity(e).insert(Keeps((k.body.pos.x as i32, k.body.pos.y as i32)));
            }
        }
    }
    let Ok(pk) = player.single() else { return };
    for (e, mut k, mut h, mut c, wronged) in &mut waiting {
        // (Whatever it had begun to do as it came into the world.)
        c.0 = default();
        k.body.vel = Vec2::ZERO;
        let (at, you) = (k.body.pos, pk.body.pos);
        if struck(&mut h, wronged, at.distance(you)) || at.distance(you) < SEES && (at.y - you.y).abs() < STOREY && within(&sim, at, you) {
            info!("manor: a wraith stirs at ({:.0}, {:.0}), {:.0} of {:.0} left, {:.0} off", at.x, at.y, h.hp, h.max, at.distance(you));
            commands.entity(e).remove::<(Waits, Disguised)>();
        }
    }
}

/// One that hasn't minded you yet, and you've struck it.
#[derive(Component, Debug)]
pub struct Wronged;

fn wrong(mut commands: Commands, mut hits: MessageReader<crate::combat::Hit>, player: Query<Entity, With<LocalPlayer>>, sat: Query<(), With<Disguised>>) {
    let Ok(me) = player.single() else { return };
    for f in hits.read() {
        if f.by == Some(me) && sat.contains(f.target) {
            commands.entity(f.target).try_insert(Wronged);
        }
    }
}

/// Whether one of the house that hasn't minded you yet has been struck: by
/// you, that is. An ember off a hearth's nothing to them, nor what the rest
/// of the house gets up to with you nowhere near.
pub fn struck(h: &mut Health, wronged: bool, off: f32) -> bool {
    if wronged || h.hp < h.max * 0.92 && off < 360.0 {
        return true;
    }
    if h.hp < h.max && h.hp > 0.0 {
        h.hp = h.max;
    }
    false
}

/// Nothing solid between two places, and all of that there to be known
/// (what's not come in yet hides nothing).
pub fn within(sim: &SimWorld, a: Vec2, b: Vec2) -> bool {
    let n = (a.distance(b) / 24.0).ceil().max(1.0);
    (0..=n as i32).all(|i| {
        let p = a.lerp(b, i as f32 / n);
        sim.world.get(platypus_sim::CellPos::from_world(p.x, p.y)).is_some()
    }) && crate::creatures::moves::unwalled(sim, a, b)
}

/// Pointed at within this of it (cells).
pub const PAD: f32 = 5.0;

/// How far `me` is from a thing (its middle, half its size).
pub fn off(me: Vec2, at: Vec2, half: Vec2) -> f32 {
    ((me - at).abs() - half).max(Vec2::ZERO).length()
}

/// Whether that's on it, or within `pad` of it.
pub fn on(p: Vec2, at: Vec2, half: Vec2, pad: f32) -> bool {
    ((p - at).abs() - half).max_element() <= pad
}

/// Using something in the world: a right click on it, or Q near it.
#[derive(SystemParam)]
pub struct Hands<'w, 's> {
    mouse: Res<'w, ButtonInput<MouseButton>>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    dev: Res<'w, crate::hands::DevTools>,
    pack: Res<'w, crate::hands::InventoryOpen>,
    over_ui: Res<'w, crate::dev::PointerOverUi>,
    cursor: Res<'w, crate::camera::CursorWorld>,
    talk: Res<'w, crate::converse::Converse>,
    dying: Res<'w, crate::death::Dying>,
    me: Query<'w, 's, &'static Kinematics, With<LocalPlayer>>,
}

impl Hands<'_, '_> {
    /// Where the player is.
    pub fn me(&self) -> Option<Vec2> {
        self.me.single().ok().map(|k| k.body.pos)
    }

    /// Whether anything's being used at all (cheap: ask it first).
    pub fn asking(&self) -> bool {
        let click = self.mouse.just_pressed(MouseButton::Right) && !self.over_ui.0;
        let key = self.keys.just_pressed(crate::hands::chests::INTERACT);
        (click || key) && !self.dev.0 && !self.pack.0 && !self.talk.talking() && self.dying.0.is_none()
    }

    /// Whether it's this (its middle, half its size) that's being used:
    /// pointed at and clicked on, or Q'd at, and within reach either way.
    pub fn using(&self, at: Vec2, half: Vec2, reach: f32) -> bool {
        if !self.asking() {
            return false;
        }
        let Some(me) = self.me() else { return false };
        let off = off(me, at, half);
        if off > reach {
            return false;
        }
        let pointed = self.cursor.0.is_some_and(|c| on(c, at, half, PAD));
        if self.mouse.just_pressed(MouseButton::Right) { pointed } else { off < reach * 0.7 }
    }
}
