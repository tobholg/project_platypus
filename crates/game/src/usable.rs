//! What's under the cursor that a right click would use, and how it's used
//! (`cursor.rs` shows it): asked with the same measures as the clicks
//! themselves, wherever they're answered (`hands`, `manor`, `talk`...).
//! Seen but out of reach, it's shown too, dimmed: step closer.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use platypus_sim::CellPos;

use crate::craft::{Crafting, Station};
use crate::creatures::custom::{bride, household, mimic};
use crate::creatures::player::LocalPlayer;
use crate::creatures::{Disguised, Kinematics};
use crate::hands::items::Items;
use crate::manor::{self, locks, pages};
use crate::world::SimWorld;

/// Out of reach, it's shown this near (cells), if nothing's in the way.
const SEEN: f32 = 170.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    /// Opened, shut, lifted, rung, slept in.
    Use,
    Take,
    Talk,
    Read,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Under {
    pub does: Does,
    /// In reach: a click does it.
    pub near: bool,
    pub words: Option<String>,
}

/// What's under it now.
#[derive(Resource, Default, Debug)]
pub struct Pointed(pub Option<Under>);

/// When it's looked for (the cursor's drawn after).
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Looked;

pub struct UsablePlugin;

impl Plugin for UsablePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Pointed>().add_systems(Update, look.in_set(Looked));
    }
}

/// What says there's nothing to be used just now.
#[derive(SystemParam)]
struct Busy<'w, 's> {
    dev: Res<'w, crate::hands::DevTools>,
    pack: Res<'w, crate::hands::InventoryOpen>,
    over_ui: Res<'w, crate::dev::PointerOverUi>,
    talk: Res<'w, crate::converse::Converse>,
    dying: Res<'w, crate::death::Dying>,
    reading: Res<'w, pages::Reading>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
    fighting: Query<'w, 's, (Has<crate::archery::Nocked>, Option<&'static crate::gear::shield::Guard>), With<LocalPlayer>>,
}

impl Busy<'_, '_> {
    fn is(&self) -> bool {
        // (Striking, drawing or guarding, it's a crosshair that's wanted.)
        let fighting = self.mouse.pressed(MouseButton::Left) || self.fighting.single().is_ok_and(|(nocked, guard)| nocked || guard.is_some_and(|g| g.raised));
        fighting || self.dev.0 || self.pack.0 || self.over_ui.0 || self.talk.talking() || self.dying.0.is_some() || self.reading.open.is_some()
    }
}

type Not = Without<LocalPlayer>;

#[derive(SystemParam)]
struct Things<'w, 's> {
    containers: Query<'w, 's, (&'static crate::hands::chests::Container, &'static Kinematics), Not>,
    mimics: Query<'w, 's, &'static Kinematics, (With<mimic::Mimic>, With<Disguised>, Not)>,
    folk: Query<'w, 's, (&'static crate::creatures::brain::villager::Villager, &'static Kinematics), Not>,
    father: Query<'w, 's, (&'static household::Father, &'static Kinematics), Not>,
    sitters: Query<'w, 's, &'static Kinematics, (With<household::Sitter>, Not)>,
    drops: Query<'w, 's, (Entity, &'static crate::hands::Dropped, &'static Kinematics), Not>,
    filter: Query<'w, 's, &'static crate::hands::filter::PickupFilter, With<LocalPlayer>>,
    lights: Query<'w, 's, (&'static crate::hands::lights::PlacedLight, Has<crate::light::PlantedTorch>)>,
    stations: Query<'w, 's, (&'static Station, &'static Kinematics), Not>,
    doors: Query<'w, 's, &'static crate::hands::DoorVisual>,
    burning: Query<'w, 's, (), With<bride::Pyre>>,
    grinding: Query<'w, 's, (), With<locks::Grind>>,
    progress: Query<'w, 's, &'static crate::progress::Progress, With<LocalPlayer>>,
}

fn look(mut pointed: ResMut<Pointed>, busy: Busy, things: Things, sim: Res<SimWorld>, manor: Res<manor::Manor>, crafting: Option<Res<Crafting>>, items: Option<Res<Items>>, cursor: Res<crate::camera::CursorWorld>, player: Query<&Kinematics, With<LocalPlayer>>) {
    let found = match (cursor.0, player.single()) {
        (Some(at), Ok(k)) if !busy.is() => under(at, k.body.pos, &things, &sim, &manor, crafting.as_deref(), items.as_deref()),
        _ => None,
    };
    if pointed.0 != found {
        if let Some(u) = &found {
            debug!("usable: {u:?}");
        }
        pointed.0 = found;
    }
}

fn under(at: Vec2, me: Vec2, q: &Things, sim: &SimWorld, manor: &manor::Manor, crafting: Option<&Crafting>, items: Option<&Items>) -> Option<Under> {
    // In reach, or seen from here (the near side of it: it may be solid).
    let shown = |does, near: bool, mid: Vec2, half: Vec2, words: Option<String>| {
        let side = me.clamp(mid - half - 3.0, mid + half + 3.0);
        (near || me.distance(at) < SEEN && crate::creatures::moves::unwalled(sim, me, side)).then_some(Under { does, near, words })
    };
    let on = |k: &Kinematics, pad: f32| manor::on(at, k.body.pos, k.body.half, pad);
    let from = |k: &Kinematics| k.body.pos.distance(me);

    // Small things first, that may lie on or before a bigger.
    if let (Some(items), Ok(filter)) = (items, q.filter.single())
        && let Some((_, s)) = crate::hands::filter::left_under(at, me, items, filter, q.drops.iter())
    {
        // Something its filter leaves: it can be taken anyway.
        return Some(Under { does: Does::Take, near: true, words: Some(format!("{}: right-click to take", items.def(s.item).name)) });
    }
    if let Some(grip) = q.lights.iter().map(|(l, torch)| l.grip(torch)).filter(|g| g.distance(at) < crate::hands::lights::PICK_NEAR).min_by(|a, b| a.distance(at).total_cmp(&b.distance(at))) {
        return shown(Does::Take, grip.distance(me) < crate::hands::lights::PICK_REACH, grip, Vec2::ZERO, None);
    }
    if let Some((page, reach)) = pages::under(at, me, manor, sim) {
        return shown(Does::Read, manor::off(me, page, pages::HALF) <= reach, page, pages::HALF, None);
    }
    // Those who'll talk.
    if let Some((v, k)) = q.folk.iter().find(|(_, k)| on(k, 4.5)) {
        let near = from(k) <= crate::creatures::brain::villager::TALK_NEAR;
        return shown(Does::Talk, near, k.body.pos, k.body.half, near.then(|| crate::cursor::shown_name(&v.role)));
    }
    if let Some((_, k)) = q.father.iter().find(|(f, k)| on(k, manor::PAD) && f.hears(me, k)) {
        return shown(Does::Talk, manor::off(me, k.body.pos, k.body.half) <= household::FATHER_HEARS, k.body.pos, k.body.half, None);
    }
    if let Some(k) = q.sitters.iter().find(|k| on(k, manor::PAD)) {
        return shown(Does::Talk, manor::off(me, k.body.pos, k.body.half) <= household::SITTER_HEARS, k.body.pos, k.body.half, None);
    }
    // Chests, bodies; and what looks like a chest.
    let chest = |k: &Kinematics, name: &str| {
        let near = from(k) <= crate::hands::chests::REACH;
        shown(Does::Use, near, k.body.pos, k.body.half, near.then(|| name.to_string()))
    };
    if let Some((c, k)) = q.containers.iter().find(|(_, k)| on(k, 4.5)) {
        return chest(k, &c.name);
    }
    if let Some(k) = q.mimics.iter().find(|k| on(k, 4.5)) {
        return chest(k, "Chest");
    }
    // What stands about: not all of it does anything.
    if let Some(crafting) = crafting {
        let done = |d: &str| q.progress.single().is_ok_and(|p| p.done.contains(d));
        for (s, k) in &q.stations {
            let Some(def) = crafting.stations.get(s.kind) else { continue };
            let boxed = |reach: f32| manor::off(me, k.body.pos, k.body.half) <= reach;
            let (does, pad, near) = match def.id.as_str() {
                _ if def.bed => (Does::Use, 2.0, from(k) <= crate::hands::DOOR_REACH),
                "anvil" => (Does::Use, 3.0, from(k) <= crate::hands::DOOR_REACH),
                "tower_bell" => (Does::Use, manor::PAD, boxed(locks::BELL_REACH)),
                "key_hook" => (Does::Take, manor::PAD, boxed(locks::HOOK_REACH)),
                "harpsichord" if !done(manor::WOKEN) && !done(manor::FREED) => (Does::Use, manor::PAD, boxed(manor::music::KEYS_REACH)),
                id if bride::is_tomb(id) && q.burning.is_empty() => (Does::Use, 6.0, from(k) < bride::TOMB_REACH),
                _ => continue,
            };
            if on(k, pad) {
                return shown(does, near, k.body.pos, k.body.half, None);
            }
        }
    }
    // Doors: barred, the vault's, and any other.
    let cell = CellPos::from_world(at.x, at.y);
    for stuff in ["barred_door", "vault_door"] {
        if let Some((mid, half)) = locks::door_under(sim, cell, stuff).filter(|_| stuff != "vault_door" || q.grinding.is_empty()) {
            return shown(Does::Use, manor::off(me, mid, half) <= locks::REACH, mid, half, None);
        }
    }
    let leaf = q.doors.iter().find(|v| v.contains(at));
    if sim.world.door_at(cell).is_some() || leaf.is_some() {
        let near = at.distance(me) <= crate::hands::DOOR_REACH + if leaf.is_some() { crate::hands::LEAF_REACH } else { 0.0 };
        return shown(Does::Use, near, at, Vec2::splat(4.0), None);
    }
    None
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bevy::ecs::system::RunSystemOnce;
    use platypus_physics::{Body, Locomotion};
    use platypus_sim::store::ChunkStore;
    use platypus_sim::{Cell, Chunk, ChunkPos, MaterialTable, World as Cells};
    use platypus_worldgen::FlatGen;

    use super::*;

    const ME: Vec2 = Vec2::new(5.0, 20.0);

    /// A chunk of air, `wall`ed across the middle or not.
    fn app(wall: bool) -> App {
        let mats = Arc::new(MaterialTable::from_ron(include_str!("../../../assets/data/materials.ron")).unwrap());
        let mut world = Cells::new(1, mats.clone());
        world.insert_chunk(Chunk::filled(ChunkPos::new(0, 0), Cell::AIR));
        let stone = mats.expect_id("stone");
        if wall {
            let mut rng = platypus_sim::rng::Rng::seeded(&[1]);
            for (x, y) in (28..34).flat_map(|x| (0..60).map(move |y| (x, y))) {
                world.set(CellPos::new(x, y), mats.spawn(stone, &mut rng));
            }
        }
        let mut app = App::new();
        app.insert_resource(SimWorld { world, generator: Arc::new(FlatGen { width_chunks: 1, height_chunks: 1, floor: 1, stone }), store: ChunkStore::default() });
        app.init_resource::<manor::Manor>();
        app
    }

    fn put(app: &mut App, x: f32, what: impl Bundle) {
        let at = Vec2::new(x, 20.0);
        app.world_mut().spawn((what, Kinematics { body: Body::new(at, Vec2::new(5.0, 4.0)), loco: Locomotion::default(), prev_pos: at }));
    }

    fn shows(app: &mut App, x: f32) -> Option<Under> {
        app.world_mut().run_system_once(move |q: Things, sim: Res<SimWorld>, manor: Res<manor::Manor>| under(Vec2::new(x, 20.0), ME, &q, &sim, &manor, None, None)).unwrap()
    }

    fn chest() -> crate::hands::chests::Container {
        crate::hands::chests::Container { key: 1, name: "Chest".into() }
    }

    #[test]
    fn a_mimic_shows_just_as_a_chest_does() {
        // In reach, and out of it.
        for (x, near) in [(24.0, true), (56.0, false)] {
            let (mut a, mut b) = (app(false), app(false));
            put(&mut a, x, chest());
            put(&mut b, x, (mimic::Mimic::default(), Disguised));
            let shown = shows(&mut a, x);
            assert!(shown.as_ref().is_some_and(|u| u.does == Does::Use && u.near == near), "{shown:?}");
            assert_eq!(shown, shows(&mut b, x));
        }
    }

    #[test]
    fn a_mimic_awake_is_nothing_to_open() {
        let mut a = app(false);
        put(&mut a, 24.0, mimic::Mimic::default());
        assert_eq!(shows(&mut a, 24.0), None);
    }

    #[test]
    fn what_a_wall_hides_is_not_given_away() {
        let mut a = app(true);
        put(&mut a, 56.0, chest());
        assert_eq!(shows(&mut a, 56.0), None);
    }

    #[test]
    fn a_villager_is_for_talking_to() {
        let mut a = app(false);
        put(&mut a, 40.0, crate::creatures::brain::villager::Villager { role: "smith".into(), ..default() });
        assert!(shows(&mut a, 40.0).is_some_and(|u| u.does == Does::Talk && u.near && u.words.is_some()));
        assert_eq!(shows(&mut a, 20.0), None);
    }
}
