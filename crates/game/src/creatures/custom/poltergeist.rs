//! A poltergeist: it throws the room at you. Whatever stands about that
//! isn't fixed (a chair, a crate, a candelabra) comes up off the floor,
//! shakes, and hangs there a moment, turned toward you; then it's thrown
//! at where you'll be. It breaks on what it hits. So: step aside, or put a
//! wall between, or get to the furniture first (it can only throw what
//! there is). Nothing left, it's plates.
//!
//! The thing itself is a dust sheet: it burns.

use bevy::prelude::*;
use serde::Deserialize;

use super::{CustomCreature, CustomSet};
use crate::combat::Hit;
use crate::craft::{Crafting, Mount, Station};
use crate::creatures::body::animation::Animator;
use crate::creatures::brain::senses::Alert;
use crate::creatures::ghosts::{Shade, Terrified};
use crate::creatures::player::LocalPlayer;
use crate::creatures::{Harm, Kinematics, Phasing};
use crate::sound::PlaySound;
use crate::world::{SimWorld, TickSet};

const DT: f32 = 1.0 / crate::world::TICK_HZ as f32;

/// How far off it can lay hold of a thing (cells); how long it hangs in
/// the air before it's thrown (s), and how high it comes up.
const REACH: f32 = 200.0;
const HANGS: f32 = 0.95;
const LIFTS: f32 = 22.0;
/// Thrown at this (cells/s), falling a little; how long it flies at most.
const SPEED: f32 = 350.0;
const FALLS: f32 = 150.0;
const FLIES: f32 = 2.4;
/// Between throws (s): furniture, plates.
const RESTS: (f32, f32) = (1.7, 2.3);

#[derive(Component, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Poltergeist {
    /// How hard a chair hits; the bigger the thing the harder.
    pub damage: f32,
    #[serde(skip)]
    wait: f32,
    #[serde(skip)]
    fling: f32,
}

impl Default for Poltergeist {
    fn default() -> Self {
        Poltergeist { damage: 13.0, wait: 0.8, fling: 0.0 }
    }
}

/// Up in the air, on its way to you.
#[derive(Component, Debug)]
pub struct Hurled {
    by: Entity,
    /// Where it came up from; the middle of it now; how fast.
    from: Vec2,
    at: Vec2,
    vel: Vec2,
    half: Vec2,
    damage: f32,
    age: f32,
    hangs: f32,
    flying: bool,
    spin: f32,
    colors: Vec<(u8, u8, u8)>,
    plate: bool,
}

impl CustomCreature for Poltergeist {
    const NAME: &'static str = "poltergeist";
    fn build(app: &mut App) {
        app.add_observer(|add: On<Add, Poltergeist>, mut c: Commands| {
            c.entity(add.entity).insert((Phasing, Shade::default()));
        })
        .add_systems(FixedUpdate, think.in_set(CustomSet::Think))
        .add_systems(FixedUpdate, fly.in_set(TickSet::Bodies));
    }
}

fn plate() -> Image {
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    const ROWS: [&str; 7] = [".ooooo.", "owWWWwo", "oWbbbWo", "oWbwbWo", "oWbbbWo", "owWWWwo", ".ooooo."];
    let px = ROWS.iter().flat_map(|r| r.chars()).flat_map(|c| match c { 'o' => [28, 28, 40, 255], 'W' => [232, 234, 232, 255], 'w' => [186, 190, 198, 255], 'b' => [92, 116, 168, 255], _ => [0; 4] }).collect();
    let mut i = Image::new(Extent3d { width: 7, height: 7, depth_or_array_layers: 1 }, TextureDimension::D2, px, TextureFormat::Rgba8UnormSrgb, bevy::asset::RenderAssetUsages::RENDER_WORLD);
    i.sampler = bevy::image::ImageSampler::nearest();
    i
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn think(
    mut commands: Commands,
    sim: Res<SimWorld>,
    crafting: Res<Crafting>,
    mut images: ResMut<Assets<Image>>,
    mut plates: Local<Option<Handle<Image>>>,
    player: Query<(&Kinematics, Option<&Terrified>), (With<LocalPlayer>, Without<Poltergeist>)>,
    mut q: Query<(Entity, &mut Poltergeist, &Kinematics, &mut Animator, Option<&Alert>)>,
    stations: Query<(Entity, &Station, &Kinematics, &Sprite), (Without<Poltergeist>, Without<LocalPlayer>)>,
    up: Query<&Hurled>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let Ok((pk, terror)) = player.single() else { return };
    let you = pk.body.pos;
    for (e, mut p, k, mut anim, alert) in &mut q {
        let me = k.body.pos;
        if p.fling > 0.0 {
            p.fling -= DT;
            if p.fling <= 0.0 {
                anim.force = None;
            }
        }
        let hunting = alert.is_some_and(|a| matches!(a.wary, crate::creatures::brain::senses::Wary::Hunting));
        if !hunting || you.distance(me) > REACH * 1.6 {
            continue;
        }
        p.wait -= DT;
        if terror.is_some_and(|t| t.held()) {
            p.wait = p.wait.max(0.4);
        }
        if p.wait > 0.0 || up.iter().any(|h| h.by == e && !h.flying) {
            continue;
        }
        // Something stood about, that it can throw at you from where it is.
        let thing = stations
            .iter()
            .filter_map(|(s, st, sk, sprite)| {
                let def = crafting.stations.get(st.kind)?;
                let at = sk.body.pos + Vec2::Y * LIFTS;
                let light = sk.body.half.x <= 24.0 && sk.body.half.y <= 28.0;
                (def.mount == Mount::Floor && !def.fixed && light && at.distance(me) < REACH && (50.0..260.0).contains(&at.distance(you)) && crate::creatures::moves::unwalled(&sim, at, you)).then_some((s, sk, sprite, def, at.distance(me)))
            })
            .min_by(|a, b| a.4.total_cmp(&b.4));
        anim.play("gather");
        sounds.write(PlaySound::at("wraith_wail", me).pitch(1.5).volume(0.7));
        if let Some((s, sk, sprite, def, _)) = thing {
            info!("poltergeist: {} comes up off the floor", def.id);
            sounds.write(PlaySound::at("wood_creak", sk.body.pos).pitch(1.3).volume(1.8));
            commands.entity(s).despawn();
            let mut colors: Vec<(u8, u8, u8)> = def.palette.values().copied().collect();
            colors.sort_unstable();
            commands.spawn((
                Name::new("Thrown furniture"),
                Hurled { by: e, from: sk.body.pos, at: sk.body.pos, vel: Vec2::ZERO, half: sk.body.half * 0.8, damage: p.damage + 0.28 * (sk.body.half.x + sk.body.half.y), age: 0.0, hangs: HANGS, flying: false, spin: 0.0, colors, plate: false },
                sprite.clone(),
                Transform::from_translation(sk.body.pos.extend(12.6)),
            ));
            p.wait = RESTS.0 + HANGS;
        } else {
            let picture = plates.get_or_insert_with(|| images.add(plate())).clone();
            for i in 0..4 {
                let from = me + Vec2::new((i as f32 - 1.5) * 11.0, 16.0);
                commands.spawn((
                    Name::new("A plate"),
                    Hurled { by: e, from: from - Vec2::Y * LIFTS, at: from, vel: Vec2::ZERO, half: Vec2::splat(3.0), damage: p.damage * 0.55, age: 0.0, hangs: 0.55 + 0.16 * i as f32, flying: false, spin: 0.0, colors: vec![(232, 234, 232), (186, 190, 198), (92, 116, 168)], plate: true },
                    Sprite::from_image(picture.clone()),
                    Transform::from_translation(from.extend(12.6)),
                ));
            }
            p.wait = RESTS.1 + HANGS;
        }
    }
}

/// Up; held; thrown; broken.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn fly(
    mut commands: Commands,
    sim: Res<SimWorld>,
    player: Query<(Entity, &Kinematics), With<LocalPlayer>>,
    mut q: Query<(Entity, &mut Hurled, &mut Transform)>,
    mut ghosts: Query<(&mut Poltergeist, &mut Animator)>,
    mut hits: MessageWriter<Hit>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let you = player.single().ok();
    for (e, mut h, mut tf) in &mut q {
        h.age += DT;
        let mut breaks = None;
        if !h.flying {
            // (Whoever had hold of it's gone: it drops.)
            let held = ghosts.get(h.by).is_ok();
            let k = (h.age / (h.hangs * 0.7)).min(1.0);
            let shake = (h.age * 47.0).sin() * 1.3 * k;
            h.at = h.from + Vec2::new(shake, LIFTS * k * k * (3.0 - 2.0 * k));
            h.spin = (h.age * 31.0).sin() * 0.09 * k;
            if h.age >= h.hangs || !held {
                h.flying = true;
                h.age = 0.0;
                if let (Some((_, pk)), true) = (you, held) {
                    // At where they'll be, over what it'll fall on the way.
                    let far = pk.body.pos.distance(h.at);
                    let secs = far / SPEED;
                    let to = pk.body.pos + Vec2::new(pk.body.vel.x * secs * 0.7, 0.5 * FALLS * secs * secs);
                    h.vel = (to - h.at).normalize_or_zero() * SPEED;
                    sounds.write(PlaySound::at("swing_heavy", h.at).pitch(0.9));
                }
                if let Ok((mut p, mut anim)) = ghosts.get_mut(h.by) {
                    p.fling = 0.45;
                    anim.play("fling");
                }
            }
        } else {
            h.vel.y -= FALLS * DT * if h.vel.x == 0.0 { 4.0 } else { 1.0 };
            let step = h.vel * DT;
            h.at += step;
            h.spin += 7.5 * DT * h.vel.x.signum();
            let lead = h.at + h.vel.normalize_or_zero() * h.half.min_element();
            if sim.world.is_solid(platypus_sim::CellPos::from_world(lead.x, lead.y)) || h.age > FLIES {
                breaks = Some(h.at);
            }
            if let Some((p, pk)) = you {
                let gap = (pk.body.pos - h.at).abs() - pk.body.half - h.half;
                if gap.max_element() < 0.0 && h.vel != Vec2::ZERO {
                    let dir = h.vel.normalize_or_zero();
                    hits.write(Hit { by: Some(h.by), target: p, damage: h.damage, harm: Harm::Blunt, knock: Vec2::new(dir.x * 210.0, 80.0), stun: 0.25, at: h.at, dir, weight: 1.2, crit: false });
                    breaks = Some(h.at);
                }
            }
        }
        tf.translation = h.at.extend(12.6);
        tf.rotation = Quat::from_rotation_z(-h.spin);
        if let Some(at) = breaks {
            crate::craft::shards(&mut commands, &mut sparks, at, h.vel, &h.colors, if h.plate { 6 } else { 13 });
            sounds.write(PlaySound::at(if h.plate { "pot_smash" } else { "crate_smash" }, at));
            commands.entity(e).despawn();
        }
    }
}
