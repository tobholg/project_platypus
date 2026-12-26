//! Shields, Elden Ring's way: worn in the off hand (gear.ron `shield`),
//! raised while the right button is held (when what's in hand has no use of
//! its own for it: not a focus, not a vessel).
//!
//! - Raised, it costs stamina (`drain` a second; none comes back while it's
//!   up) and you walk slower.
//! - A blow from the side it faces (the side you face) is caught: it costs
//!   stamina by its weight (its damage × the shield's `stability`), and
//!   only a little of it gets through (`guard`: the share it stops).
//! - A blow that costs more stamina than you have left breaks your guard:
//!   what the stamina couldn't pay for gets through, in proportion (half
//!   its cost unpaid: half its damage), you stagger, and the shield's down
//!   a moment.
//! - From behind, it's no help.
//!
//! What's caught is what lands as a blow (`combat::Hit`: blades, claws,
//! arrows); spells and fire still find you.
//!
//! A ward (`gear.ward`: a repulsor ward) is held up the same way, but it's
//! magic: a repulsor bubble round you (`magic::field`), going where you go,
//! never throwing you out: what walks into it is thrown back, spells and
//! arrows shot into it turned back (yours now). It drinks mana while it's
//! up (`drain` a second, none coming back meanwhile), more for each blow
//! it turns; out of mana, it falls.

use bevy::prelude::*;
use serde::Deserialize;

use crate::combat::Stamina;
use crate::creatures::Kinematics;
use crate::creatures::body::animation::HandPos;
use crate::creatures::player::LocalPlayer;
use crate::gear::{Equipment, OFF_HAND};
use crate::hands::items::{Inventory, Items, Use};

/// A shield's make (gear.ron, `gear.shield`).
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct ShieldDef {
    /// The share of a caught blow it stops (the rest is chip).
    pub guard: f32,
    /// Stamina a caught blow costs, per point of its damage.
    pub stability: f32,
    /// Stamina a second while raised.
    pub drain: f32,
}

/// A ward's make (gear.ron, `gear.ward`): how far round you, the mana a
/// second while it's up, the mana a blow it turns costs (per second of
/// the field's wear).
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct WardDef {
    pub radius: f32,
    pub drain: f32,
    #[serde(default = "ward_blow")]
    pub blow: f32,
}

fn ward_blow() -> f32 {
    25.0
}

/// Run dry, a ward rises again only with this share of the mana back (or
/// the button let go and pressed again).
const WARD_AGAIN: f32 = 0.25;

/// Holding a ward up (no mana comes back meanwhile: `magic::recharge`).
#[derive(Component)]
pub struct Warding;

/// The player's guard: raised now; broken (seconds till it can rise again);
/// `parry`: timed deflect window (seconds left on a fresh raise); `sword`:
/// guarding with a melee blade rather than an off-hand shield; `riposte`:
/// critical counter window earned from a successful timed deflect.
#[derive(Component, Default, Clone, Copy, Debug)]
pub struct Guard {
    pub raised: bool,
    pub broken: f32,
    pub parry: f32,
    pub sword: bool,
    pub riposte: f32,
    /// How long it's been up (s): it's drawn coming up.
    pub held: f32,
}

impl Guard {
    /// How far a blade's come up to it, 0 to 1 (`RISE`).
    pub fn risen(&self) -> f32 {
        let t = (self.held / RISE).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

/// A blade's up on guard this soon (s; drawn: it guards at once).
const RISE: f32 = 0.07;

/// Walking with a shield or blade raised: this share of the speed.
pub const GUARD_PACE: f32 = 0.5;
/// A broken guard: down this long, and you stagger this long.
const BROKEN: f32 = 1.2;
pub const BROKEN_STAGGER: f32 = 0.5;
/// Timed deflect / parry window (seconds) on freshly pressing RMB.
pub const PARRY_WINDOW: f32 = 0.20;
/// Window (seconds) after a timed deflect where your next melee strike is a
/// high-damage critical riposte.
pub const RIPOSTE_WINDOW: f32 = 0.90;
/// Emergency blade-guard stats when holding RMB with a melee weapon and no
/// shield (more chip & stamina cost than a real shield, rewarding timed parries!).
pub const SWORD_GUARD: ShieldDef = ShieldDef { guard: 0.60, stability: 1.65, drain: 8.5 };

/// The shield worn in the off hand, if any.
pub fn worn(items: &Items, eq: &Equipment) -> Option<ShieldDef> {
    eq.worn[OFF_HAND].and_then(|s| items.def(s.item).gear.as_ref()?.shield)
}

/// The active guard definition: worn shield first, else sword-guard when raising a blade.
pub fn active_def(items: &Items, eq: &Equipment, guard: &Guard) -> Option<ShieldDef> {
    worn(items, eq).or_else(|| guard.sword.then_some(SWORD_GUARD))
}

/// The ward worn in the off hand, if any.
pub fn ward_worn(items: &Items, eq: &Equipment) -> Option<WardDef> {
    eq.worn[OFF_HAND].and_then(|s| items.def(s.item).gear.as_ref()?.ward)
}

/// The right button holds a ward up round you, while there's mana: it
/// drinks it, more for each blow it turns.
#[allow(clippy::too_many_arguments)]
pub fn ward(
    mut commands: Commands,
    time: Res<Time>,
    mouse: Res<ButtonInput<MouseButton>>,
    items: Option<Res<Items>>,
    hand: Res<crate::hands::Hand>,
    (open, over, dev): (Res<crate::hands::ui::InventoryOpen>, Res<crate::dev::PointerOverUi>, Res<crate::hands::DevTools>),
    mut fields: ResMut<crate::magic::field::Fields>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut player: Query<(Entity, &Equipment, &Inventory, &Kinematics, Option<&mut crate::magic::Mana>, Has<Warding>, Option<&crate::creatures::ghosts::Terrified>), With<LocalPlayer>>,
    mut spent: Local<bool>,
) {
    let Some(items) = items else { return };
    let Ok((e, eq, inv, k, mana, warding, terror)) = player.single_mut() else { return };
    let Some(def) = ward_worn(&items, eq) else {
        if warding {
            commands.entity(e).remove::<Warding>();
        }
        return;
    };
    let Some(mut mana) = mana else { return };
    // (What's in hand that wants the right button keeps it.)
    let busy = inv.slots.get(hand.active()).copied().flatten().is_some_and(|s| matches!(items.def(s.item).use_, Use::Focus { .. } | Use::Vessel { .. }));
    let dt = time.delta_secs();
    // (Run dry, it won't rise again till the button's let go, or there's a
    // quarter of the mana back: no flicker on the last drops.)
    let held = mouse.pressed(MouseButton::Right) && !terror.is_some_and(|t| t.held());
    if !held || mana.cur >= mana.max * WARD_AGAIN {
        *spent = false;
    }
    let up = held && !*spent && !busy && !open.0 && !over.0 && !dev.0 && mana.cur > def.drain * dt;
    if held && !up && mana.cur <= def.drain * dt {
        *spent = true;
    }
    if up {
        let worn = crate::magic::field::ward_up(&mut fields, &mut sparks, e, k.body.pos, def.radius);
        mana.cur = (mana.cur - def.drain * dt - worn * def.blow).max(0.0);
        if !warding {
            commands.entity(e).insert(Warding);
        }
    } else if warding {
        commands.entity(e).remove::<Warding>();
    }
}

/// The right button raises a shield or melee blade guard while there's stamina
/// and the guard isn't broken; freshly pressing RMB opens a crisp timed deflect
/// (parry) window. Right-clicking directly on an interactive door yields to the door.
#[allow(clippy::too_many_arguments)]
pub fn raise(
    mut commands: Commands,
    time: Res<Time>,
    mouse: Res<ButtonInput<MouseButton>>,
    items: Option<Res<Items>>,
    hand: Res<crate::hands::Hand>,
    cursor: Res<crate::camera::CursorWorld>,
    sim: Res<crate::world::SimWorld>,
    (open, over, dev): (Res<crate::hands::ui::InventoryOpen>, Res<crate::dev::PointerOverUi>, Res<crate::hands::DevTools>),
    open_doors: Query<&crate::hands::DoorVisual>,
    mut player: Query<(Entity, &Kinematics, &Equipment, &Inventory, Option<&mut Guard>, Option<&mut Stamina>, Option<&crate::creatures::ghosts::Terrified>), With<LocalPlayer>>,
) {
    let Some(items) = items else { return };
    let Ok((e, k, eq, inv, guard, stamina, terror)) = player.single_mut() else { return };
    let Some(mut guard) = guard else {
        commands.entity(e).insert(Guard::default());
        return;
    };
    let dt = time.delta_secs();
    guard.broken = (guard.broken - dt).max(0.0);
    guard.parry = (guard.parry - dt).max(0.0);
    guard.riposte = (guard.riposte - dt).max(0.0);
    let shield = worn(&items, eq);
    let held_use = inv.slots.get(hand.active()).copied().flatten().map(|s| &items.def(s.item).use_);
    // (What's in hand that wants the right button keeps it: a focus's
    // second spell, a vessel's scoop.)
    let busy = held_use.is_some_and(|u| matches!(u, Use::Focus { .. } | Use::Vessel { .. }));
    let melee_in_hand = held_use.is_some_and(|u| matches!(u, Use::Melee(_)));
    let on_door = cursor.0.is_some_and(|at| {
        at.distance(k.body.pos) <= 6.0 * platypus_sim::edit::BLOCK as f32 + 24.0
            && (sim.world.door_at(platypus_sim::CellPos::from_world(at.x, at.y)).is_some()
                || open_doors.iter().any(|d| d.contains(at)))
    });
    let Some(mut stamina) = stamina else { return };
    let def = shield.or_else(|| melee_in_hand.then_some(SWORD_GUARD));
    let can_raise = def.is_some() && !busy && !open.0 && !over.0 && !dev.0 && !on_door;
    let was_raised = guard.raised;
    let want = can_raise && mouse.pressed(MouseButton::Right) && !terror.is_some_and(|t| t.held());
    guard.raised = want && guard.broken <= 0.0 && stamina.cur > 0.0;
    guard.held = if guard.raised { guard.held + dt } else { 0.0 };
    guard.sword = guard.raised && shield.is_none() && melee_in_hand;
    if guard.raised && !was_raised && mouse.just_pressed(MouseButton::Right) {
        guard.parry = PARRY_WINDOW;
    } else if !guard.raised {
        guard.parry = 0.0;
    }
    if let (true, Some(s)) = (guard.raised, def) {
        stamina.spend(s.drain * dt);
    }
}

/// A blow against the guard: what gets through, the stamina it costs, and
/// whether it broke it. `front`: it came from the side the shield faces.
pub fn catch(shield: ShieldDef, stamina: f32, damage: f32) -> (f32, f32, bool) {
    let cost = damage * shield.stability;
    if cost <= stamina {
        // Caught: a little chips through.
        return (damage * (1.0 - shield.guard), cost, false);
    }
    // Broken: what stamina couldn't pay for gets through, in proportion.
    let unpaid = (cost - stamina) / cost.max(0.001);
    (damage * unpaid, stamina, true)
}

/// A broken guard: down for a moment.
pub fn break_guard(guard: &mut Guard) {
    guard.raised = false;
    guard.broken = BROKEN;
}

/// The shield shown on the player: lowered, at its off hand; raised, held
/// up in front of it, on the side it faces. Its item's picture.
#[derive(Component)]
pub struct ShieldSprite;

/// Its picture's size on the body (cells: its 16-cell icon, a forearm's
/// worth on the canon42 body, 42 drawn).
const SHIELD_SIZE: f32 = 14.4;

#[allow(clippy::type_complexity)]
pub fn draw(
    mut commands: Commands,
    items: Option<Res<Items>>,
    icons: Option<Res<crate::hands::icons::Icons>>,
    player: Query<(Entity, &Kinematics, &Equipment, Option<&Guard>, Option<&HandPos>), With<LocalPlayer>>,
    mut shown: Query<(Entity, &mut Transform, &mut Sprite, &ChildOf), With<ShieldSprite>>,
) {
    let (Some(items), Some(icons)) = (items, icons) else { return };
    let Ok((me, k, eq, guard, hand)) = player.single() else { return };
    let item = eq.worn[OFF_HAND].filter(|s| items.def(s.item).gear.as_ref().is_some_and(|g| g.shield.is_some()));
    let Some(item) = item else {
        for (e, ..) in &shown {
            commands.entity(e).despawn();
        }
        return;
    };
    let Some(picture) = icons.get(item.item) else { return };
    let facing = k.loco.facing;
    let raised = guard.is_some_and(|g| g.raised);
    // On the off hand's arm: raised, before it; lowered, behind.
    let off = hand.and_then(|h| h.off);
    let at = if raised { off.map_or(Vec3::new(facing * 5.0, 2.0, 0.0), |o| o + Vec3::new(facing, 0.0, 0.0)) + Vec3::Z * 0.06 } else { off.map_or(Vec3::new(-facing * 2.0, 0.0, -0.05), |o| o + Vec3::new(0.0, -1.0, -0.05)) };
    match shown.iter_mut().next() {
        Some((_, mut tf, mut sprite, _)) => {
            tf.translation = at;
            sprite.flip_x = facing < 0.0;
            if sprite.image != *picture {
                sprite.image = picture.clone();
            }
        }
        None => {
            commands.spawn((Name::new("Shield"), ShieldSprite, Sprite { image: picture.clone(), custom_size: Some(Vec2::splat(SHIELD_SIZE)), ..default() }, Transform::from_translation(at), ChildOf(me)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WOOD: ShieldDef = ShieldDef { guard: 0.85, stability: 1.4, drain: 6.0 };

    /// Caught with stamina to spare: a little through, the cost paid. Short
    /// of it: broken, and through in proportion to what wasn't paid.
    #[test]
    fn a_blow_is_caught_or_breaks_the_guard_by_the_stamina_left() {
        let (through, cost, broke) = catch(WOOD, 50.0, 20.0);
        assert!(!broke && (cost - 28.0).abs() < 1e-3 && (through - 3.0).abs() < 1e-3, "{through} {cost}");
        // 28 to pay, 14 left: half unpaid, half the blow through.
        let (through, cost, broke) = catch(WOOD, 14.0, 20.0);
        assert!(broke && (cost - 14.0).abs() < 1e-3 && (through - 10.0).abs() < 1e-3, "{through} {cost}");
    }
}
