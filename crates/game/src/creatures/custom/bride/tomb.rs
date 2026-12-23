//! Her tomb, and how she's set free. The other way to be done with her:
//! find where she lies (three stations, `crafting.ron`: sealed, open, burnt
//! out), have the slab off it (Q, or a pickaxe), and burn what's in it (Q
//! with a torch or a lantern about you; or any fire that gets to it).
//!
//! Then whatever she was doing she stops doing. She comes up out of the
//! fire, as she was, and thanks you (`converse.rs`, `talk/ghost_bride.ron`);
//! and goes. Killed already, nobody comes.

use bevy::prelude::*;
use platypus_sim::CellPos;

use super::{Bride, DT, HOVER, ground, walled_in};
use crate::boss::{Banner, Boss};
use crate::cloth::Drapes;
use crate::combat::Invulnerable;
use crate::converse::{Begin, Ended};
use crate::craft::{Crafting, Station};
use crate::creatures::body::animation::Animator;
use crate::creatures::haunt::Haunting;
use crate::creatures::player::LocalPlayer;
use crate::creatures::{Health, Kinematics, Team};
use crate::hands::items::{Inventory, Items};
use crate::light::{Carry, LightSource, LightToggles};
use crate::magic::runes::Emitter;
use crate::progress::{Progress, Toast};
use crate::sound::PlaySound;
use crate::world::SimWorld;

const SEALED: &str = "bride_tomb";
const OPEN: &str = "bride_tomb_open";
const ASH: &str = "bride_tomb_ash";

/// How near you've to be to have the slab off (cells, from its middle).
const REACH: f32 = 54.0;
/// Where she lies in it, from its middle; how far that goes either way.
const SHELF: (Vec2, Vec2) = (Vec2::new(0.0, -2.0), Vec2::new(24.0, 8.0));
/// It burns this long (s); she comes this far into it.
const BURNS: f32 = 6.5;
const COMES: f32 = 2.4;

/// How she goes, once it's lit: what she's at leaves off, and she with it;
/// up out of the fire; talking (whether it's begun); away.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Free {
    Off(f32),
    Up(f32),
    Talk(bool, f32),
    Away(f32),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Freed {
    pub(super) how: Free,
    /// The foot of her tomb.
    tomb: Vec2,
    fought: bool,
}

/// Her bones, burning.
#[derive(Component)]
pub(super) struct Pyre {
    age: f32,
    tomb: Entity,
    feet: Vec2,
    flip: bool,
    fought: bool,
    called: bool,
}

static DUST: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter { count: 1.0, life: (0.4, 1.1), colors: vec![(128, 124, 124), (90, 86, 92), (52, 50, 58)], speed: 42.0, spread: 1.6, gravity: 40.0, drag: 2.6, size: 1.5, jitter: 8.0, glow: false });
static EMBERS: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter { count: 1.0, life: (0.7, 1.7), colors: vec![(255, 236, 170), (255, 168, 70), (206, 74, 34), (70, 30, 30)], speed: 26.0, spread: 1.0, gravity: -46.0, drag: 1.1, size: 1.0, jitter: 16.0, glow: true });

static TONGUES: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter { count: 1.0, life: (0.28, 0.72), colors: vec![(255, 248, 206), (255, 206, 96), (250, 128, 38), (190, 48, 22), (62, 26, 26)], speed: 46.0, spread: 0.35, gravity: -150.0, drag: 1.6, size: 2.0, jitter: 5.0, glow: true });

fn flames(c: Carry) -> bool {
    matches!(c, Carry::Torch | Carry::Lantern | Carry::SafetyLamp)
}

/// The tomb, sealed or open, used; struck; or fire come to it.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn tombs(
    mut commands: Commands,
    mut tick: Local<u32>,
    mouse: Res<ButtonInput<MouseButton>>,
    (dev, open, over_ui, cursor): (Res<crate::hands::DevTools>, Res<crate::hands::InventoryOpen>, Res<crate::dev::PointerOverUi>, Res<crate::camera::CursorWorld>),
    sim: Res<SimWorld>,
    crafting: Res<Crafting>,
    items: Option<Res<Items>>,
    toggles: Res<LightToggles>,
    mut stations: Query<(Entity, &mut Station, &Kinematics)>,
    pyres: Query<&Pyre>,
    (lit, spells, beams): (Query<&crate::hands::lights::PlacedLight>, Query<&crate::magic::Spell>, Res<crate::magic::beam::Beams>),
    player: Query<(&Kinematics, &Inventory), With<LocalPlayer>>,
    brides: Query<(&Boss, &Health), With<Bride>>,
    (mut toasts, mut sounds): (MessageWriter<Toast>, MessageWriter<PlaySound>),
    (mut sparks, mut trauma): (ResMut<crate::vfx::Sparks>, ResMut<crate::fx::Trauma>),
) {
    *tick = tick.wrapping_add(1);
    let me = player.single().ok();
    let asked = mouse.just_pressed(MouseButton::Right) && !dev.0 && !open.0 && !over_ui.0;
    let burns = |item| items.as_ref().and_then(|i| i.def(item).light).is_some_and(|l| flames(l.carry()));
    for (e, mut s, k) in &mut stations {
        let Some(def) = crafting.stations.get(s.kind).filter(|d| d.id == SEALED || d.id == OPEN) else { continue };
        let (at, feet) = (k.body.pos, k.body.pos - Vec2::Y * k.body.half.y);
        let struck = std::mem::take(&mut s.bypass_change_detection().struck);
        // (In reach, and pointed at, or near enough not to need it.)
        let used = asked && me.is_some_and(|(p, _)| p.body.pos.distance(at) < REACH && cursor.0.is_none_or(|c| ((c - at).abs() - k.body.half).max_element() < 6.0 || p.body.pos.distance(at) < REACH * 0.6));
        if def.id == SEALED {
            if (used || struck) && let Some(kind) = crafting.station(OPEN) {
                info!("tomb: open at ({:.0}, {:.0})", at.x, at.y);
                commands.entity(e).despawn();
                crafting.spawn(&mut commands, kind, feet, s.flip);
                toasts.write(Toast("ELSPETH, BELOVED WIFE. The slab goes over.".into()));
                sounds.write(PlaySound::at("stone_shift", at).pitch(0.8));
                sounds.write(PlaySound::at("mine_stone", feet).pitch(0.5).volume(1.0));
                sparks.emit(&DUST, 46, at - Vec2::Y * 6.0, Vec2::Y, Vec2::ZERO);
                trauma.0 = (trauma.0 + 0.3).min(1.0);
            }
            continue;
        }
        if pyres.iter().any(|p| p.tomb == e) {
            continue;
        }
        let (mid, wide) = (at + SHELF.0, SHELF.1);
        let mut catches = false;
        if used {
            catches = flames(toggles.carry) || me.is_some_and(|(_, inv)| inv.slots.iter().flatten().any(|s| burns(s.item)));
            if !catches {
                toasts.write(Toast("Dry linen, dry bones, dead roses. They'd burn, if you had a flame.".into()));
            }
        }
        catches |= crate::magic::fire_in(spells.iter(), &beams, mid, wide);
        // (Any other fire that gets in there, a few times a second.)
        if !catches && (*tick).is_multiple_of(12) {
            let (lo, hi) = (mid - wide, mid + wide);
            catches = sim.world.exposure(CellPos::from_world(lo.x, lo.y), CellPos::from_world(hi.x, hi.y)).ignites
                || lit.iter().any(|l| burns(l.item) && ((l.at - mid).abs() - wide).max_element() < 3.0);
        }
        if catches {
            info!("tomb: burning");
            let fought = brides.iter().any(|(b, h)| b.fighting || h.hp < h.max);
            let mut pyre = commands.spawn((
                Name::new("Her bones, burning"),
                Pyre { age: 0.0, tomb: e, feet, flip: s.flip, fought, called: false },
                Transform::from_translation(mid.extend(6.2)),
                Visibility::default(),
            ));
            for i in 0..5 {
                let mut f = crate::light::torch::Flame::at(Vec2::new(0.0, 0.0));
                f.behind = true;
                f.share = Some(if i % 2 == 0 { 2.4 } else { 1.8 });
                let x = (i as f32 - 2.0) * 9.0;
                pyre.with_child((f, LightSource { color: [0.0; 3], flicker: 0.45 }, Transform::from_xyz(x, -2.0 + (i % 2) as f32 * 2.0, 0.0), Visibility::default()));
            }
            sounds.write(PlaySound::at("ignite", mid));
            sounds.write(PlaySound::at("cast_fire", mid).pitch(0.6));
            sparks.emit(&EMBERS, 40, mid, Vec2::Y, Vec2::ZERO);
        }
    }
}

/// It burns: up, and down again to ash; she's called; the stone's left
/// black.
#[allow(clippy::too_many_arguments)]
pub(super) fn burn(
    mut commands: Commands,
    crafting: Res<Crafting>,
    mut pyres: Query<(Entity, &mut Pyre, &Transform, &Children)>,
    mut lights: Query<&mut LightSource, Without<Bride>>,
    mut brides: Query<(&mut Bride, &mut Boss)>,
    player: Query<&Progress, With<LocalPlayer>>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut sounds: MessageWriter<PlaySound>,
    mut toasts: MessageWriter<Toast>,
) {
    for (e, mut p, tf, kids) in &mut pyres {
        let mid = tf.translation.truncate();
        // Lit, she leaves off, whatever she was doing.
        for (mut b, mut boss) in &mut brides {
            if b.freed.is_none() {
                b.lances.clear();
                b.guests.clear();
                b.rings.clear();
                b.freed = Some(Freed { how: Free::Off(0.0), tomb: p.feet, fought: p.fought });
                boss.laid = true;
                sounds.write(PlaySound::at("wraith_wail", mid).pitch(1.25).volume(0.7));
                p.called = true;
            }
        }
        let was = p.age;
        p.age += DT;
        let hot = (p.age / 0.9).min(1.0) * ((BURNS - p.age) / 2.2).clamp(0.0, 1.0);
        for c in kids.iter() {
            if let Ok(mut l) = lights.get_mut(c) {
                l.color = [0.98 * hot, 0.36 * hot, 0.09 * hot];
            }
        }
        if (p.age * 24.0) as u32 != (was * 24.0) as u32 && hot > 0.05 {
            sparks.emit(&EMBERS, 1 + (3.0 * hot) as usize, mid + Vec2::X * (super::souls::roll((p.age * 60.0) as u64, 3) - 0.5) * 42.0, Vec2::Y, Vec2::ZERO);
        }
        // Tongues of it, up out of the niche, highest in the middle.
        for i in 0..(5.0 * hot).ceil() as u64 {
            let u = super::souls::roll((p.age * 60.0) as u64 * 7 + i, 11) * 2.0 - 1.0;
            let high = 1.0 - 0.75 * u * u;
            sparks.emit_behind(&TONGUES, 1, mid + Vec2::new(u * 22.0, -4.0 + 5.0 * high * hot), Vec2::Y, Vec2::Y * 46.0 * high * hot);
        }
        // (Nobody about: she comes from wherever she is; unless she's dead.)
        if !p.called && p.age > 1.0 {
            p.called = true;
            if player.single().is_ok_and(|p| p.kills.contains_key("ghost_bride")) {
                toasts.write(Toast("It burns quietly. Nobody comes.".into()));
            } else {
                crate::creatures::def::spawn_creature(&mut commands, "ghost_bride", p.feet, |_| {});
            }
        }
        if was < BURNS * 0.72 && p.age >= BURNS * 0.72 && let Some(kind) = crafting.station(ASH) {
            commands.entity(p.tomb).despawn();
            crafting.spawn(&mut commands, kind, p.feet, p.flip);
        }
        if p.age >= BURNS {
            commands.entity(e).despawn();
        }
    }
}

/// She comes up out of it, says what she has to say, and goes.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn laid(
    mut commands: Commands,
    sim: Res<SimWorld>,
    mut brides: Query<(Entity, &mut Bride, &mut Kinematics, &mut Animator, &mut Drapes, &mut Haunting, &mut Team, &Health, Option<&mut LightSource>)>,
    player: Query<&Kinematics, (With<LocalPlayer>, Without<Bride>)>,
    mut begin: MessageWriter<Begin>,
    mut ended: MessageReader<Ended>,
    mut banner: MessageWriter<Banner>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut sounds: MessageWriter<PlaySound>,
    mut flares: MessageWriter<crate::fx::Flare>,
) {
    let over: Vec<Option<Entity>> = ended.read().map(|e| e.with).collect();
    for (e, mut b, mut k, mut anim, mut drapes, mut haunting, mut team, health, light) in &mut brides {
        let b = &mut *b;
        let Some(freed) = b.freed.as_mut() else { continue };
        let (half, mut pos) = (k.body.half, k.body.pos);
        let me = player.single().ok().map(|p| p.body.pos);
        let ease = |t: f32| t.clamp(0.0, 1.0).powi(2) * (3.0 - 2.0 * t.clamp(0.0, 1.0));
        // Nothing of hers haunts now, and nobody strikes her.
        haunting.out = 0.0;
        haunting.also.clear();
        haunting.still = true;
        if *team != Team::Villager {
            *team = Team::Villager;
            commands.entity(e).insert(Invulnerable { left: f32::MAX, hp: health.hp, dodge: false });
        }
        let warm = match freed.how {
            Free::Off(_) => 0.0,
            Free::Up(t) => ease(t / 1.6),
            Free::Talk(..) => 1.0,
            Free::Away(t) => 1.0 - ease(t / 3.4),
        };
        if let Some(mut l) = light {
            l.color = [0.72 * warm, 0.50 * warm, 0.30 * warm];
        }
        freed.how = match freed.how {
            Free::Off(t) => {
                b.alpha = b.alpha.min(1.0 - ease(t / 0.8));
                if t < COMES {
                    Free::Off(t + DT)
                } else {
                    // Beside her tomb, an arm's length and more from you.
                    let tomb = freed.tomb;
                    let floor = ground(&sim, tomb + Vec2::Y * half.y).unwrap_or(tomb.y);
                    let y = floor + half.y + HOVER;
                    let side = me.map_or(1.0, |m| if m.x < tomb.x { 1.0 } else { -1.0 });
                    let x = me.map_or(tomb.x, |m| m.x + side * 44.0).clamp(tomb.x - 46.0, tomb.x + 46.0);
                    let to = [Vec2::new(x, y), Vec2::new(tomb.x, y), Vec2::new(tomb.x - side * 40.0, y)].into_iter().find(|p| !walled_in(&sim, *p, half) && me.is_none_or(|m| (m.x - p.x).abs() > 24.0)).unwrap_or(Vec2::new(x, y));
                    let from = to - Vec2::Y * 12.0;
                    drapes.shift(from - pos);
                    pos = from;
                    flares.write(crate::fx::Flare { at: to, color: [1.5, 0.95, 0.5], life: 0.9 });
                    sparks.emit(&EMBERS, 60, to - Vec2::Y * 12.0, Vec2::Y, Vec2::ZERO);
                    sounds.write(PlaySound::at("vessel_claim", to).pitch(0.6).volume(0.7));
                    Free::Up(0.0)
                }
            }
            Free::Up(t) => {
                b.alpha = 0.95 * ease(t / 1.5);
                pos.y += 12.0 * (ease((t + DT) / 1.8) - ease(t / 1.8));
                if t < 2.0 { Free::Up(t + DT) } else { Free::Talk(false, 0.0) }
            }
            Free::Talk(begun, t) => {
                pos.y += (((t + DT) * 1.6).sin() - (t * 1.6).sin()) * 1.2;
                if !begun && me.is_some_and(|m| m.distance(pos) < 150.0) {
                    begin.write(Begin { id: "ghost_bride".into(), with: Some(e), is: if freed.fought { vec!["fought".into()] } else { Vec::new() } });
                    Free::Talk(true, t + DT)
                } else if begun && over.contains(&Some(e)) {
                    sounds.write(PlaySound::at("vessel_claim", pos).pitch(0.75).volume(0.6));
                    Free::Away(0.0)
                } else {
                    Free::Talk(begun, t + DT)
                }
            }
            Free::Away(t) => {
                b.alpha = 0.95 * (1.0 - ease(t / 3.4));
                pos.y += 22.0 * ease(t / 2.0) * DT;
                if (t * 30.0) as u32 != ((t + DT) * 30.0) as u32 {
                    let r = |n: u64| super::souls::roll((t * 60.0) as u64, n) * 2.0 - 1.0;
                    sparks.emit(&EMBERS, 2, pos + Vec2::new(r(1) * half.x, r(2) * half.y), Vec2::Y, Vec2::ZERO);
                }
                if t > 3.5 {
                    banner.write(Banner("THE BRIDE GOES FREE".into()));
                    commands.entity(e).despawn();
                }
                Free::Away(t + DT)
            }
        };
        if anim.force.as_deref() != Some("freed") {
            anim.play("freed");
        }
        for d in &mut drapes.0 {
            d.alpha = b.alpha;
        }
        if let Some(m) = me.filter(|_| !matches!(freed.how, Free::Away(_))) {
            k.loco.facing = if m.x < pos.x { -1.0 } else { 1.0 };
        }
        k.body.vel = Vec2::ZERO;
        k.body.pos = pos;
        k.prev_pos = pos;
    }
}
