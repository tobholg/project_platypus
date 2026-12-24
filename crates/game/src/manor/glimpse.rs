//! The bride, glimpsed. In some of the manor's empty rooms she's standing,
//! with her back to you and her face in her hands, crying quietly, to
//! herself: you hear her from the next room before you see her. You've
//! about a second of her; then there's nobody there, and the floor's white
//! where she stood. Once each, and she never does anything; nor can
//! anything be done to her: whatever you throw goes through.
//!
//! Where she stands there's always something to read.
//!
//! Free, she's seen once more: in the front door, going out.

use bevy::prelude::*;

use super::{FREED, Manor};
use crate::cloth::Drapes;
use crate::creatures::custom::household::Glimpse;
use crate::creatures::haunt::{Haunting, creep_surface_frost};
use crate::creatures::player::LocalPlayer;
use crate::creatures::body::animation::Animator;
use crate::creatures::{Health, Kinematics, Shut, def::spawn_creature};
use crate::magic::runes::Emitter;
use crate::progress::Progress;
use crate::sound::PlaySound;
use crate::world::SimWorld;

const DT: f32 = 1.0 / crate::world::TICK_HZ as f32;
/// She's there once you're this near (cells: past the edge of the screen);
/// left this far behind, not seen, she waits.
const THERE: (f32, f32) = (560.0, 700.0);
/// Seen, she stays this long (s); come this near her and she doesn't.
const STAYS: f32 = 1.05;
const NEAR: f32 = 38.0;
/// (But always this long: s.)
const LEAST: f32 = 0.6;
/// How far off she counts as seen (cells, across and up).
const SEEN: Vec2 = Vec2::new(250.0, 64.0);
const HALF: f32 = 26.0;
/// She's heard crying from this far off (cells); this long between one
/// bout of it and the next (s, and up to as much again of the second).
const HEARD: f32 = 430.0;
const CRIES: (f32, f32) = (3.4, 2.0);

static MIST: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter { count: 1.0, life: (0.6, 1.8), colors: vec![(214, 232, 246), (150, 176, 206), (84, 100, 132)], speed: 16.0, spread: 3.1, gravity: 12.0, drag: 1.6, size: 1.4, jitter: 9.0, glow: false });

pub(super) fn install(app: &mut App) {
    app.add_systems(FixedUpdate, (put, stand).chain()).add_systems(Update, fade.after(crate::creatures::body::elements::tint));
}

fn put(mut commands: Commands, sim: Res<SimWorld>, manor: Res<Manor>, player: Query<(&Kinematics, &Progress), With<LocalPlayer>>, there: Query<(Entity, &Glimpse)>) {
    let Ok((k, progress)) = player.single() else { return };
    let (me, freed) = (k.body.pos, progress.done.contains(FREED));
    let dead = progress.kills.contains_key("ghost_bride");
    for (e, g) in &there {
        // (One out of a save: whose, nobody knows.)
        if g.of.is_empty() {
            commands.entity(e).despawn();
        }
    }
    let rooms = manor.places(&sim, "glimpse:").filter(|_| !freed && !dead).map(|(n, at)| (n.to_string(), at));
    let door = manor.place(&sim, "door:front").filter(|_| freed).map(|at| ("door".to_string(), at));
    for (name, at) in rooms.chain(door) {
        if at.distance(me) > THERE.0 || progress.done.contains(&format!("glimpse:{name}")) || there.iter().any(|(_, g)| g.of == name) {
            continue;
        }
        let free = name == "door";
        spawn_creature(&mut commands, "bride_glimpse", at, move |e| {
            if let Some(mut k) = e.get_mut::<Kinematics>() {
                k.body.pos = at + Vec2::Y * HALF;
                k.prev_pos = k.body.pos;
            }
            e.insert((Glimpse { of: name, alpha: 0.92, free, ..default() }, Haunting { still: free, ..default() }, crate::combat::Untouched));
            if let Some(mut h) = e.get_mut::<Health>() {
                h.shut = Shut::All;
            }
        });
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn stand(
    mut commands: Commands,
    mut tick: Local<u64>,
    mut sim: ResMut<SimWorld>,
    manor: Res<Manor>,
    mut player: Query<(&Kinematics, &mut Progress), (With<LocalPlayer>, Without<Glimpse>)>,
    mut q: Query<(Entity, &mut Glimpse, &mut Kinematics, &mut Drapes, &mut crate::creatures::Controls, &mut Animator)>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut sounds: MessageWriter<PlaySound>,
) {
    *tick += 1;
    let Ok((pk, mut progress)) = player.single_mut() else { return };
    let me = pk.body.pos;
    for (e, mut g, mut k, mut drapes, mut c, mut anim) in &mut q {
        let at = k.body.pos;
        c.0 = default();
        k.body.vel = Vec2::ZERO;
        let off = (at - me).abs();
        if off.length() > THERE.1 {
            commands.entity(e).despawn();
            continue;
        }
        // Her back to you.
        k.loco.facing = if at.x < me.x { -1.0 } else { 1.0 };
        let seen = off.x < SEEN.x && off.y < SEEN.y && super::within(&sim, me + Vec2::Y * 10.0, at + Vec2::Y * 12.0);
        let clip = if g.free { "freed" } else if g.seen > LEAST { "float" } else { "weep" };
        if anim.force.as_deref() != Some(clip) {
            anim.play(clip);
        }
        // Crying, till she's been seen.
        g.cries -= DT;
        if !g.free && g.seen == 0.0 && !seen && off.length() < HEARD && g.cries <= 0.0 {
            g.cries = CRIES.0 + CRIES.1 * crate::creatures::custom::souls::roll(*tick, e.to_bits());
            sounds.write(PlaySound::at("bride_sob", at));
        }
        if seen && g.seen == 0.0 {
            info!("manor: the bride, glimpsed ({})", g.of);
            if !g.free {
                // (She's heard you: it catches.)
                sounds.write(PlaySound::at("bride_breath", at).pitch(1.35).volume(0.6));
            }
            sounds.write(PlaySound::at("hall_draft", at).pitch(0.8).volume(1.4));
        }
        if seen || g.seen > 0.0 {
            g.seen += DT;
        }
        if !g.going && (g.seen > if g.free { 2.6 } else { STAYS } || g.seen > LEAST && off.length() < NEAR) {
            g.going = true;
            if !g.free {
                sounds.write(PlaySound::at("bride_whisper", at).pitch(0.85));
                sparks.emit(&MIST, 34, at, Vec2::Y, Vec2::ZERO);
            }
        }
        if g.free && g.going {
            // (Out by the door, like a guest.)
            let d = Vec2::new(-26.0 * DT, 0.0);
            k.body.pos += d;
            drapes.shift(d);
            k.loco.facing = -1.0;
        }
        if g.going {
            g.alpha = (g.alpha - DT * if g.free { 0.45 } else { 2.8 }).max(0.0);
        }
        k.prev_pos = k.body.pos;
        for d in &mut drapes.0 {
            d.alpha = g.alpha;
        }
        if g.alpha <= 0.0 {
            progress.done.insert(format!("glimpse:{}", g.of));
            if !g.free {
                let seed = e.to_bits();
                let sim = &mut *sim;
                for i in 0..5u64 {
                    creep_surface_frost(sim, &mut sparks, &mut sounds, at - Vec2::Y * 14.0, Vec2::ZERO, 52.0, -70, seed ^ (i * 977), *tick + i);
                }
                // What she was looking at: the cold goes that way.
                if let Some(p) = manor.pages.iter().map(|(_, p)| super::seen(sim, *p)).filter(|p| p.distance(at) < 90.0).min_by(|a, b| a.distance(at).total_cmp(&b.distance(at))) {
                    for i in 0..7 {
                        sparks.emit(&MIST, 2, at.lerp(p + Vec2::Y * 4.0, i as f32 / 6.0), Vec2::Y, Vec2::ZERO);
                    }
                }
            }
            commands.entity(e).despawn();
        }
    }
}

fn fade(q: Query<(&Glimpse, &Children)>, mut sprites: Query<&mut Sprite>) {
    for (g, kids) in &q {
        for c in kids.iter() {
            if let Ok(mut s) = sprites.get_mut(c) {
                if g.free {
                    s.color = Color::srgb(1.0, 0.9, 0.78);
                }
                s.color.set_alpha(g.alpha);
            }
        }
    }
}
