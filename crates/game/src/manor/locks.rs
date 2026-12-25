//! What's shut in the manor, and what opens it.
//!
//! - A **barred** door (`barred_door`, its bar on its east side): from that
//!   side the bar lifts off, and it's a door like any other from then on.
//!   From the other it doesn't move.
//! - The **vault's** door (`vault_door`): nothing breaks it, nor the stone
//!   round it. Its key's Lord Carrow's, on a hook behind his chair. It goes
//!   up into the wall, slowly.
//! - The **hook** (`key_hook`): the key, taken; whether he sees that is his
//!   affair (`household::Father`).
//! - The **bell** (`tower_bell`): it rings. Three times, it means the
//!   bridegroom's come.

use bevy::prelude::*;
use platypus_sim::{CellPos, WorldEdit};

use super::{FREED, Hands, KEY, Manor, RUNG, TOLD};
use crate::craft::{Crafting, Station};
use crate::creatures::Kinematics;
use crate::creatures::player::LocalPlayer;
use crate::hands::items::{Inventory, Items, Stack};
use crate::magic::runes::Emitter;
use crate::progress::{Progress, Toast};
use crate::sound::PlaySound;
use crate::world::SimWorld;

/// How near you've to be to a door to be at it (cells, from its edge).
pub const REACH: f32 = 42.0;
pub const BELL_REACH: f32 = 34.0;
pub const HOOK_REACH: f32 = 24.0;
/// The vault's door goes up over this long (s).
const GRIND: f32 = 4.2;
/// The tolls that mean the bridegroom's at the gate, each within this long
/// of the last (s).
const TOLLS: (u32, f32) = (3, 9.0);

static DUST: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter { count: 1.0, life: (0.5, 1.4), colors: vec![(138, 134, 130), (96, 92, 96), (58, 56, 64)], speed: 34.0, spread: 1.6, gravity: 70.0, drag: 2.2, size: 1.5, jitter: 7.0, glow: false });

pub(super) fn install(app: &mut App) {
    app.init_resource::<Bell>().add_message::<Taken>().add_systems(Update, (doors, bell, hook)).add_systems(FixedUpdate, grind);
}

/// The key's been taken off its hook.
#[derive(Message, Clone, Copy, Debug)]
pub struct Taken;

/// How often it's rung, and when last.
#[derive(Resource, Default)]
struct Bell {
    tolls: u32,
    last: f32,
}

/// The vault's door, going up.
#[derive(Component)]
pub struct Grind {
    lo: CellPos,
    hi: CellPos,
    t: f32,
}

/// A door of this stuff at a cell: its cells (lowest left, highest right).
pub fn door_of(sim: &SimWorld, at: CellPos, stuff: &str) -> Option<(CellPos, CellPos)> {
    let m = sim.world.materials().id(stuff)?;
    let is = |p: CellPos| sim.world.get(p).is_some_and(|c| c.material == m);
    if !is(at) {
        return None;
    }
    let far = |dx: i32, dy: i32| (1..64).take_while(|&d| is(at.offset(dx * d, dy * d))).last().unwrap_or(0);
    Some((at.offset(-far(-1, 0), -far(0, -1)), at.offset(far(1, 0), far(0, 1))))
}

/// The nearest such door to a point, within a player's reach.
fn nearest(sim: &SimWorld, me: Vec2, stuff: &str) -> Option<(CellPos, CellPos)> {
    let (x, y) = (me.x.floor() as i32, me.y.floor() as i32);
    (0..=(REACH as i32 + 12)).step_by(3).flat_map(|d| [d, -d]).find_map(|dx| door_of(sim, CellPos::new(x + dx, y), stuff))
}

/// The one that cell's part of: its middle, half its size.
pub fn door_under(sim: &SimWorld, cell: CellPos, stuff: &str) -> Option<(Vec2, Vec2)> {
    door_of(sim, cell, stuff).map(|(lo, hi)| middle(lo, hi))
}

fn middle(lo: CellPos, hi: CellPos) -> (Vec2, Vec2) {
    let (a, b) = (Vec2::new(lo.x as f32, lo.y as f32), Vec2::new(hi.x as f32 + 1.0, hi.y as f32 + 1.0));
    ((a + b) * 0.5, (b - a) * 0.5)
}

/// A barred door made a plain one, shut.
pub fn unbar(sim: &mut SimWorld, lo: CellPos, hi: CellPos) {
    let mats = sim.world.materials().clone();
    let (Some(barred), Some(door)) = (mats.id("barred_door"), mats.id("door")) else { return };
    sim.world.apply_edit(&WorldEdit::Remove { min: lo, max: hi, material: barred });
    sim.world.apply_edit(&WorldEdit::Stamp { corner: lo, w: hi.x - lo.x + 1, h: hi.y - lo.y + 1, material: door });
}

#[allow(clippy::too_many_arguments)]
fn doors(
    mut commands: Commands,
    hands: Hands,
    mut sim: ResMut<SimWorld>,
    items: Option<Res<Items>>,
    mut player: Query<(&mut Inventory, &mut Progress), With<LocalPlayer>>,
    grinding: Query<&Grind>,
    (mut toasts, mut sounds): (MessageWriter<Toast>, MessageWriter<PlaySound>),
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut trauma: ResMut<crate::fx::Trauma>,
) {
    if !hands.asking() {
        return;
    }
    let Some(me) = hands.me() else { return };
    if let Some((lo, hi)) = nearest(&sim, me, "barred_door") {
        let (at, half) = middle(lo, hi);
        if hands.using(at, half, REACH) {
            if me.x > at.x {
                info!("manor: a bar lifted at ({:.0}, {:.0})", at.x, at.y);
                unbar(&mut sim, lo, hi);
                sounds.write(PlaySound::at("bar_lift", at));
                sounds.write(PlaySound::at("wood_creak", at).pitch(0.8).volume(1.6));
                sparks.emit(&DUST, 18, at + Vec2::new(half.x + 1.0, 4.0), Vec2::X, Vec2::ZERO);
                trauma.0 = (trauma.0 + 0.12).min(1.0);
                if let Ok((_, mut p)) = player.single_mut() {
                    p.done.insert(format!("manor:unbarred:{}", lo.y.rem_euclid(1 << 14)));
                }
            } else {
                sounds.write(PlaySound::at("door_barred", at));
                sparks.emit(&DUST, 5, at - Vec2::X * (half.x + 1.0), -Vec2::X, Vec2::ZERO);
                toasts.write(Toast("It's barred on the other side".into()));
            }
            return;
        }
    }
    if !grinding.is_empty() {
        return;
    }
    if let Some((lo, hi)) = nearest(&sim, me, "vault_door") {
        let (at, half) = middle(lo, hi);
        if !hands.using(at, half, REACH) {
            return;
        }
        let (Some(items), Ok((mut inv, progress))) = (items, player.single_mut()) else { return };
        // (Had, and lost since, dropped down a well or burnt: it's as good
        // as had. Nobody's shut out of this for good.)
        let key = items.id("vault_key").filter(|k| inv.count(*k) > 0);
        if key.is_none() && !progress.done.contains(KEY) {
            sounds.write(PlaySound::at("clank", at).pitch(0.5).volume(0.6));
            toasts.write(Toast("It's locked".into()));
            return;
        }
        info!("manor: the vault's opening");
        if let Some(key) = key {
            inv.take_item(&items, key, 1);
        }
        sounds.write(PlaySound::at("bar_lift", at).pitch(1.3));
        commands.spawn((Name::new("The vault's door"), Grind { lo, hi, t: 0.0 }));
    }
}

/// It goes up into the wall, a row of it at a time, shedding dust.
fn grind(mut commands: Commands, mut sim: ResMut<SimWorld>, mut q: Query<(Entity, &mut Grind)>, mut sparks: ResMut<crate::vfx::Sparks>, mut sounds: MessageWriter<PlaySound>, mut trauma: ResMut<crate::fx::Trauma>) {
    for (e, mut g) in &mut q {
        let tall = g.hi.y - g.lo.y + 1;
        // (A moment, with the lock turning; then up.)
        let up = |t: f32| (((t - 0.7) / (GRIND - 0.7)).clamp(0.0, 1.0) * tall as f32) as i32;
        let was = up(g.t);
        let before = g.t;
        g.t += 1.0 / crate::world::TICK_HZ as f32;
        let now = up(g.t);
        let foot = Vec2::new((g.lo.x + g.hi.x + 1) as f32 * 0.5, (g.lo.y + now) as f32);
        if now > was && let Some(m) = sim.world.materials().id("vault_door") {
            let (min, max) = (CellPos::new(g.lo.x, g.lo.y + was), CellPos::new(g.hi.x, g.lo.y + now - 1));
            sim.world.apply_edit(&WorldEdit::Remove { min, max, material: m });
            sparks.emit(&DUST, 3, foot, -Vec2::Y, Vec2::ZERO);
            trauma.0 = trauma.0.max(0.16);
        }
        if (g.t / 0.55) as u32 != (before / 0.55) as u32 && g.t > 0.7 {
            sounds.write(PlaySound::at("mine_stone", foot).pitch(0.38).volume(0.8));
        }
        if before < 0.7 && g.t >= 0.7 {
            sounds.write(PlaySound::at("stone_shift", foot).pitch(0.6).volume(2.0));
        }
        if g.t >= GRIND {
            sounds.write(PlaySound::at("mine_stone", foot).pitch(0.26).volume(1.2));
            sparks.emit(&DUST, 30, foot, -Vec2::Y, Vec2::ZERO);
            trauma.0 = (trauma.0 + 0.35).min(1.0);
            commands.entity(e).despawn();
        }
    }
}

/// The bell in the tower: used, or struck, it tolls.
fn bell(
    time: Res<Time>,
    hands: Hands,
    crafting: Option<Res<Crafting>>,
    mut bell: ResMut<Bell>,
    mut stations: Query<(&mut Station, &Kinematics), Without<LocalPlayer>>,
    mut player: Query<&mut Progress, With<LocalPlayer>>,
    mut sounds: MessageWriter<PlaySound>,
    mut trauma: ResMut<crate::fx::Trauma>,
) {
    let Some(kind) = crafting.and_then(|c| c.station("tower_bell")) else { return };
    let now = time.elapsed_secs();
    for (mut s, k) in &mut stations {
        if s.kind != kind {
            continue;
        }
        let struck = std::mem::take(&mut s.bypass_change_detection().struck);
        if !(struck || hands.using(k.body.pos, k.body.half, BELL_REACH)) || now - bell.last < 0.9 && bell.tolls > 0 {
            continue;
        }
        bell.tolls = if now - bell.last > TOLLS.1 { 1 } else { bell.tolls + 1 };
        bell.last = now;
        info!("manor: the bell, {}", bell.tolls);
        // (It's heard all over the house: that's what it's for.)
        sounds.write(PlaySound::here("tower_bell"));
        trauma.0 = (trauma.0 + 0.18).min(1.0);
        if bell.tolls >= TOLLS.0 && let Ok(mut p) = player.single_mut() {
            p.done.insert(RUNG.into());
        }
    }
}

/// The key on its hook: taken; and once it's been had, the hook's bare.
#[allow(clippy::too_many_arguments)]
fn hook(
    mut commands: Commands,
    hands: Hands,
    crafting: Option<Res<Crafting>>,
    items: Option<Res<Items>>,
    stations: Query<(Entity, &Station, &Kinematics), Without<LocalPlayer>>,
    mut player: Query<(&mut Inventory, &mut Progress), With<LocalPlayer>>,
    mut taken: MessageWriter<Taken>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let (Some(crafting), Some(items)) = (crafting, items) else { return };
    let (Some(full), Some(bare)) = (crafting.station("key_hook"), crafting.station("key_hook_bare")) else { return };
    let Ok((mut inv, mut progress)) = player.single_mut() else { return };
    for (e, s, k) in &stations {
        if s.kind != full {
            continue;
        }
        let gone = progress.done.contains(KEY) || progress.done.contains(TOLD);
        if !gone && !hands.using(k.body.pos, k.body.half, HOOK_REACH) {
            continue;
        }
        commands.entity(e).despawn();
        crafting.spawn(&mut commands, bare, k.body.pos - Vec2::Y * k.body.half.y, s.flip);
        if gone {
            continue;
        }
        let Some(key) = items.id("vault_key") else { continue };
        info!("manor: the key's taken off its hook");
        let over = inv.add_to_pack(&items, Stack::new(key, 1), crate::hands::items::HOTBAR * crate::hands::items::BARS);
        if over > 0 {
            crate::hands::spawn_drop(&mut commands, &items, k.body.pos, Stack::new(key, 1));
        }
        progress.done.insert(KEY.into());
        sounds.write(PlaySound::at("clank", k.body.pos).pitch(1.7).volume(0.35));
        taken.write(Taken);
    }
}

/// The front door, once she's free: unbarred, and standing open.
pub(super) fn throw_open(sim: &mut SimWorld, manor: &Manor, progress: &Progress) -> bool {
    if !progress.done.contains(FREED) {
        return false;
    }
    let Some(at) = manor.place(sim, "door:front") else { return false };
    let cell = CellPos::from_world(at.x, at.y + 8.0);
    if let Some((lo, hi)) = door_of(sim, cell, "barred_door") {
        unbar(sim, lo, hi);
        sim.world.apply_edit(&WorldEdit::ToggleDoor { cell });
        return true;
    }
    false
}
