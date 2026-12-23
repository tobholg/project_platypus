//! Torches: planted in the world (G, the torch item) or held in the off
//! hand (L cycles to it, and to the flashlights: held in the off hand
//! too, `flashlight.ron`, the beam leaving its lens; both pointed at the
//! cursor). Drawn from `assets/art/torch.ron` held (sized to the hand)
//! and `torch_planted.ron` planted (sized to the blocks); alight with a
//! flame of rising motes, a wisp of smoke and the odd ember from its `flame`
//! anchor (`lighting.ron`'s `fire`: looks only, the sim never sees them, so
//! a torch sets nothing alight), and a light that flickers like fire.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use serde::Deserialize;

use super::{Carry, LightSettings, LightSource, LightToggles, PlantedTorch, rgb};
use crate::creatures::body::animation::HandPos;
use crate::creatures::player::LocalPlayer;
use crate::data::assets_dir;
use crate::magic::runes::Emitter;
use crate::vfx::Sparks;

/// What a torch's fire looks like: each emitter's `count` is a second's
/// worth.
#[derive(Clone, Debug, Deserialize)]
pub struct FireLook {
    pub flame: Emitter,
    pub smoke: Emitter,
    pub embers: Emitter,
}

/// The torch's picture, and where on it (from its centre, cells) the flame
/// rises (planted; held, it's `OffHandArt`).
#[derive(Resource)]
pub struct TorchArt {
    image: Handle<Image>,
    size: Vec2,
    flame: Vec2,
}

/// Burning: fire rises from `at` (from the entity, cells) as it goes.
#[derive(Component, Default)]
pub struct Flame {
    pub at: Vec2,
    /// Motes owed (flame, smoke, embers).
    owed: [f32; 3],
    /// A smaller fire than a torch's (a candle's): this share of its motes.
    pub share: Option<f32>,
    /// Its motes drawn behind the creatures (a campfire's: you walk in front
    /// of it).
    pub behind: bool,
}

impl Flame {
    /// Fire rising from `at` (from the entity, cells).
    pub fn at(at: Vec2) -> Self {
        Flame { at, owed: [0.0; 3], share: None, behind: false }
    }

    /// A smaller fire at `at`: `share` of a torch's motes.
    pub fn small(at: Vec2, share: f32) -> Self {
        Flame { at, owed: [0.0; 3], share: Some(share), behind: false }
    }
}

/// What's in the player's off hand for light (a torch, a flashlight).
#[derive(Component)]
pub struct HeldTorch;

/// A torch held in the off hand (behind the body): leaning this far ahead
/// of upright (degrees), its head out in front of you.
const TORCH_LEAN: f32 = -55.0;
/// A lantern hangs from the back hand (cells from it: none, its `grip` is
/// in the fist; standing, that hand's held out in front of the chest),
/// swinging back as you go: degrees a cell a second of speed, at most so
/// many.
const LANTERN_REACH: (f32, f32) = (0.0, 0.0);
const LANTERN_SWAY: f32 = 0.08;
const LANTERN_SWAY_MOST: f32 = 18.0;
/// And held this far ahead of the back hand and up (cells): just out past
/// the chest.
const TORCH_REACH: (f32, f32) = (1.2, 1.2);

/// A safety lamp's flame near methane.
const SAFETY_BLUE: (u8, u8, u8) = (110, 160, 255);

/// The held torch's fire (a child at its head, wherever it points).
#[derive(Component)]
pub struct HeldFlame;

/// The off hand's lights turned to every angle, and where on them (cells
/// from the grip, as drawn: the torch upright, the flashlight pointing
/// right) the flame and the lens are.
#[derive(Resource)]
pub struct OffHandArt {
    pub(crate) torch: crate::combat::Turned,
    flashlight: crate::combat::Turned,
    lantern: crate::combat::Turned,
    flame: Vec2,
    lens: Vec2,
    /// A lantern's flame, inside its glass.
    glow: Vec2,
}

/// A held flashlight's lens, from the player's middle (cells): the beam
/// leaves from there (`compute_light`).
#[derive(Resource, Default)]
pub struct OffLight {
    pub lens: Option<Vec2>,
}

/// An art's anchor from its `grip` (cells, y up), first frame.
fn from_grip(art: &str, anchor: &str) -> Vec2 {
    let path = assets_dir().join("art").join(format!("{art}.ron"));
    let compiled = std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| platypus_art::parse(&t)).and_then(|f| platypus_art::compile(&f));
    let Ok(a) = compiled else { return Vec2::ZERO };
    let at = |n: &str| a.anchors.get(n).and_then(|m| m.get(&0)).copied();
    match (at(anchor), at("grip")) {
        (Some((x, y)), Some((gx, gy))) => Vec2::new((x - gx) as f32, (gy - y) as f32),
        _ => Vec2::ZERO,
    }
}

pub fn load_off_hand(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut layouts: ResMut<Assets<TextureAtlasLayout>>) {
    let turned = |art: &str, images: &mut Assets<Image>, layouts: &mut Assets<TextureAtlasLayout>| crate::combat::turned_art(art, None, images, layouts).unwrap_or_else(|e| panic!("{art}: {e}"));
    let torch = turned("torch", &mut images, &mut layouts);
    let flashlight = turned("flashlight", &mut images, &mut layouts);
    let lantern = turned("lantern", &mut images, &mut layouts);
    commands.insert_resource(OffHandArt { torch, flashlight, lantern, flame: from_grip("torch", "flame"), lens: from_grip("flashlight", "lens"), glow: from_grip("lantern", "flame") });
}

pub fn load_art(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let path = assets_dir().join("art").join("torch_planted.ron");
    let art = std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|t| platypus_art::parse(&t))
        .and_then(|f| platypus_art::compile(&f))
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let f = &art.frames[0];
    let size = Vec2::new(f.w as f32, f.h as f32);
    // A frame pixel's centre, from the picture's centre (y up).
    let from_centre = |name: &str| {
        art.anchors.get(name).and_then(|m| m.get(&0)).map_or(Vec2::ZERO, |&(x, y)| Vec2::new(x as f32 + 0.5 - size.x / 2.0, size.y / 2.0 - y as f32 - 0.5))
    };
    let image = images.add(Image::new(
        Extent3d { width: f.w, height: f.h, depth_or_array_layers: 1 },
        TextureDimension::D2,
        f.rgba.clone(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    ));
    commands.insert_resource(TorchArt { image, size, flame: from_centre("flame") });
}

/// All torches emit light at the wick, with motes rising one cell above it.
pub(crate) fn torch_fire(settings: &LightSettings) -> impl Bundle {
    (
        LightSource { color: rgb(settings.torch.color, settings.torch.strength), flicker: 1.0 },
        super::Haze(settings.torch.haze),
        Flame::at(Vec2::Y),
    )
}

/// A torch stuck in the ground, its foot at `at`. The light solver reads the
/// root transform, so centre the root on the wick and hang the sprite below it.
pub fn plant_torch(commands: &mut Commands, at: Vec2, settings: &LightSettings, art: &TorchArt) -> Entity {
    let centre = Vec2::new(0.0, art.size.y / 2.0 - 1.0);
    let wick = at + centre + art.flame;
    commands
        .spawn((
            Name::new("Torch"),
            PlantedTorch,
            torch_fire(settings),
            Transform::from_translation(wick.extend(9.0)),
            Visibility::default(),
            children![(Sprite::from_image(art.image.clone()), Transform::from_translation((-art.flame).extend(0.0)))],
        ))
        .id()
}

impl OffHandArt {
    /// What's held in the off hand (a torch, a flashlight, a lantern) as
    /// its own sprite, turned to `angle` (degrees: 0 right, 90 up), and
    /// where on it its light comes from (from its grip, turned with it).
    pub fn look(&self, carry: Carry, angle: f32) -> Option<(Sprite, Vec2)> {
        let (turned, tip, angle) = match carry {
            Carry::Torch => (&self.torch, self.flame, angle - 90.0),
            Carry::SmallBeam | Carry::BigBeam => (&self.flashlight, self.lens, angle),
            Carry::Lantern | Carry::SafetyLamp => (&self.lantern, self.glow, 0.0),
            Carry::Nothing => return None,
        };
        let (image, layout) = turned.atlas();
        let index = crate::combat::Turned::index(angle);
        let tip = Vec2::from_angle(crate::combat::Turned::angle_of(index).to_radians()).rotate(tip);
        Some((Sprite::from_atlas_image(image, TextureAtlas { layout, index }), tip))
    }
}

/// Fire rising from whatever burns.
pub fn burn(time: Res<Time>, settings: Res<LightSettings>, mut sparks: ResMut<Sparks>, mut flames: Query<(&GlobalTransform, &mut Flame)>) {
    let dt = time.delta_secs();
    let look = &settings.fire;
    for (tf, mut f) in &mut flames {
        let at = tf.translation().truncate() + f.at;
        let share = f.share.unwrap_or(1.0);
        for (i, e) in [&look.flame, &look.smoke, &look.embers].into_iter().enumerate() {
            f.owed[i] += e.count * share * dt;
            let n = f.owed[i].floor();
            f.owed[i] -= n;
            if n > 0.0 {
                if f.behind {
                    sparks.emit_behind(e, n as usize, at, Vec2::Y, Vec2::ZERO);
                } else {
                    sparks.emit(e, n as usize, at, Vec2::Y, Vec2::ZERO);
                }
            }
        }
    }
}

type HeldOnly = (With<HeldTorch>, Without<LocalPlayer>, Without<HeldFlame>);

/// What's worn in the off hand (`LightToggles::carry`): a torch, a
/// flashlight or a lantern, gripped at the back arm's hand, in front of the
/// body so it shows; a torch or a flashlight pointed at the cursor (the side
/// the player faces, up to straight up or down; the torch burns from its
/// head wherever it points, a flashlight's beam leaves its lens), a lantern
/// hanging upright, glowing from inside, steady.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn hold(
    mut commands: Commands,
    toggles: Res<LightToggles>,
    settings: Res<LightSettings>,
    art: Option<Res<OffHandArt>>,
    cursor: Res<crate::camera::CursorWorld>,
    mut off: ResMut<OffLight>,
    mut was: Local<Option<Carry>>,
    player: Query<(Entity, &crate::creatures::Kinematics, Option<&HandPos>, &crate::creatures::body::animation::Animator), With<LocalPlayer>>,
    mut held: Query<(Entity, &mut Transform, &mut Sprite), HeldOnly>,
    mut flames: Query<(&mut Transform, &mut LightSource, Option<&mut Flame>), (With<HeldFlame>, Without<HeldTorch>)>,
    methane: Option<Res<crate::hazards::Methane>>,
    (switched, mut sparks, mut flipped, time, mut sway, mut warn_t, mut sounds): (Res<super::switch::Switch>, ResMut<Sparks>, Local<u32>, Res<Time>, Local<f32>, Local<f32>, MessageWriter<crate::sound::PlaySound>),
) {
    off.lens = None;
    let (Some(art), Ok((me, k, hand, anim))) = (art, player.single()) else { return };
    let carry = if anim.by_fire.is_some() { Carry::Nothing } else { toggles.carry };
    // (Another thing in hand: the old one goes, the new one comes.)
    if *was != Some(carry) {
        *was = Some(carry);
        for (e, ..) in &held {
            commands.entity(e).despawn();
        }
        let turned = match carry {
            Carry::Torch => &art.torch,
            Carry::SmallBeam | Carry::BigBeam => &art.flashlight,
            Carry::Lantern | Carry::SafetyLamp => &art.lantern,
            Carry::Nothing => return,
        };
        let (image, layout) = turned.atlas();
        let mut e = commands.spawn((Name::new("Held light"), HeldTorch, Sprite::from_atlas_image(image, TextureAtlas { layout, index: 0 }), Transform::default(), ChildOf(me)));
        if matches!(carry, Carry::Lantern | Carry::SafetyLamp) {
            e.with_child((Name::new("Held lantern's light"), HeldFlame, LightSource { color: rgb(settings.lamp.color, settings.lamp.strength), flicker: 0.0 }, super::Haze(settings.lamp.haze), Transform::default(), Visibility::default()));
        }
        if carry == Carry::Torch {
            e.with_child((
                Name::new("Held torch's fire"),
                HeldFlame,
                torch_fire(&settings),
                Transform::default(),
                Visibility::default(),
            ));
        }
        return;
    }
    let Ok((_, mut tf, mut sprite)) = held.single_mut() else { return };
    let facing = k.loco.facing;
    let hand_at = hand.and_then(|h| h.off).unwrap_or(Vec3::ZERO);
    // At the cursor, on the side it faces (straight ahead with none).
    let d = cursor.0.map_or(Vec2::X, |c| c - (k.body.pos + hand_at.truncate()));
    let aim = d.y.atan2(d.x.abs()).to_degrees().clamp(-90.0, 90.0);
    // (The torch is drawn upright: turned a quarter less.)
    let (angle, tip) = match carry {
        // (A torch is held up, leaning a little ahead, wherever you look.)
        Carry::Torch => (TORCH_LEAN, art.flame),
        // (A lantern hangs from the hand, swinging back as you go.)
        Carry::Lantern | Carry::SafetyLamp => {
            let target = (k.body.vel.x * facing * LANTERN_SWAY).clamp(-LANTERN_SWAY_MOST, LANTERN_SWAY_MOST);
            *sway += (target - *sway) * (1.0 - (-time.delta_secs() / 0.25).exp());
            (*sway, art.glow)
        }
        _ => (aim, art.lens),
    };
    if let Some(atlas) = sprite.texture_atlas.as_mut() {
        atlas.index = crate::combat::Turned::index(angle);
    }
    sprite.flip_x = facing < 0.0;
    // (A torch, a flashlight: in the back hand behind the body, sticking
    // out ahead of it; a lantern carried out in front of you.)
    let z = if matches!(carry, Carry::Lantern | Carry::SafetyLamp) { 0.02 } else { -0.02 };
    let reach = match carry {
        Carry::Torch => Vec3::new(TORCH_REACH.0 * facing, TORCH_REACH.1, 0.0),
        Carry::Lantern | Carry::SafetyLamp => Vec3::new(LANTERN_REACH.0 * facing, LANTERN_REACH.1, 0.0),
        _ => Vec3::ZERO,
    };
    let hand_at = hand_at + reach;
    tf.translation = hand_at + Vec3::new(0.0, 0.0, z);
    let r = Vec2::from_angle(angle.to_radians()).rotate(tip);
    let tip_at = Vec2::new(r.x * facing, r.y);
    if matches!(carry, Carry::Torch | Carry::Lantern | Carry::SafetyLamp) {
        let lamp = if carry == Carry::Torch { settings.torch } else { settings.lamp };
        let damp = methane.map_or(0.0, |f| f.near);
        // - Safety lamp: burns steady bright blue & taller near volatile gas.
        // - Naked torch/lantern: crackles & flickers with nervous blue-white tips
        //   as an early diegetic warning before walking into ignition range!
        let now = time.elapsed_secs();
        let on = switched.hand_level(carry);
        let sputter = if carry != Carry::SafetyLamp && damp > 0.10 && on > 0.1 {
            ((now * 27.0).sin() * (now * 41.0).sin()).max(0.0) * (damp * 1.15).min(0.85)
        } else {
            0.0
        };
        let near = if carry == Carry::SafetyLamp { damp } else { (0.3 * damp + sputter).min(0.94) };
        // The lamp holds a steady blue column. An open wick skips and dims.
        let strength = lamp.strength * on * (1.0 + 0.35 * near - 0.85 * sputter);
        for (mut ftf, mut light, flame) in &mut flames {
            ftf.translation = tip_at.extend(0.0);
            let warm = rgb(lamp.color, strength);
            let blue = rgb(SAFETY_BLUE, strength);
            light.color = std::array::from_fn(|i| warm[i] + (blue[i] - warm[i]) * near);
            if let Some(mut f) = flame {
                f.share = Some(on * (1.0 - sputter));
            }
        }
        let safe = carry == Carry::SafetyLamp;
        let interval = if safe { 0.045 } else { 0.53 - 0.33 * damp };
        if damp > 0.14 && on > 0.1 && now - *warn_t >= interval {
            *warn_t = now;
            let at = k.body.pos + hand_at.truncate() + tip_at;
            let blue_sparks = crate::magic::runes::Emitter {
                count: 3.0,
                life: (0.14, 0.32),
                colors: vec![(145, 220, 255), (85, 175, 255), (240, 248, 255)],
                speed: if safe { 9.0 + 33.0 * damp } else { 34.0 },
                spread: if safe { 0.13 } else { 0.76 },
                gravity: -40.0,
                drag: 3.5,
                size: 1.25,
                jitter: 2.0,
                glow: true,
            };
            sparks.emit(&blue_sparks, if safe { 2 } else { 6 }, at, Vec2::Y, Vec2::ZERO);
            if !safe {
                sounds.write(crate::sound::PlaySound::at("gas_snap", at).volume(0.36 + 0.46 * damp));
            }
        }
        // A torch snuffed puffs smoke; lit again, a spark.
        if *flipped != switched.hand.flips() {
            *flipped = switched.hand.flips();
            if carry == Carry::Torch {
                let at = k.body.pos + hand_at.truncate() + tip_at;
                let (look, n) = if switched.hand.on { (&settings.fire.embers, 8) } else { (&settings.fire.smoke, 16) };
                sparks.emit(look, n, at, Vec2::Y, Vec2::ZERO);
            }
        }
    } else {
        off.lens = Some(hand_at.truncate() + tip_at);
    }
}

/// A torch put out (liquid over its flame): dark, there to be taken back up
/// and set down again.
#[derive(Component)]
pub struct Snuffed;

type Planted<'a> = (Entity, &'a GlobalTransform, &'a Flame);

/// Torches stuck in the ground, and lamps set down, with liquid over their
/// flames: out, hissing (`switch::drowns_flame`).
pub fn snuff(
    mut commands: Commands,
    sim: Res<crate::world::SimWorld>,
    torches: Query<Planted, (With<PlantedTorch>, Without<Snuffed>)>,
    lamps: Query<(&GlobalTransform, &Children), With<crate::hands::lights::PlacedLight>>,
    glows: Query<Entity, (With<LightSource>, Without<crate::hands::lights::BeamLight>, Without<PlantedTorch>)>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
) {
    let mut hiss = |at: Vec2, sparks: &mut crate::vfx::Sparks| {
        sounds.write(crate::sound::PlaySound::at("sizzle", at).volume(0.6));
        sparks.emit(&super::switch::STEAM, super::switch::STEAM.count as usize, at, Vec2::Y, Vec2::ZERO);
    };
    for (e, tf, flame) in &torches {
        let at = tf.translation().truncate() + flame.at;
        if super::switch::drowns_flame(&sim, at) {
            commands.entity(e).remove::<(LightSource, Flame, super::Haze)>().insert(Snuffed);
            hiss(at, &mut sparks);
        }
    }
    for (tf, children) in &lamps {
        let at = tf.translation().truncate();
        if !super::switch::drowns_flame(&sim, at) {
            continue;
        }
        for child in children.iter() {
            if glows.get(child).is_ok() {
                commands.entity(child).remove::<(LightSource, super::Haze)>();
                hiss(at, &mut sparks);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn planted_light_sits_on_the_wick_with_the_sprite_still_grounded() {
        let mut world = World::new();
        world.init_resource::<Assets<Image>>();
        world.run_system_once(load_art).unwrap();
        let art = world.remove_resource::<TorchArt>().unwrap();
        let settings = crate::data::load_ron(&crate::data::data_path("lighting.ron")).unwrap();
        let foot = Vec2::new(41.0, -75.0);
        let torch = plant_torch(&mut world.commands(), foot, &settings, &art);
        world.flush();

        let wick = world.get::<Transform>(torch).unwrap().translation.truncate();
        let sprite = world.get::<Children>(torch).unwrap()[0];
        let centre = wick + world.get::<Transform>(sprite).unwrap().translation.truncate();
        assert_eq!(centre, foot + Vec2::Y * (art.size.y / 2.0 - 1.0));
        assert_eq!(wick, centre + art.flame);
        assert!(wick.y > foot.y);
        assert_eq!(world.get::<Flame>(torch).unwrap().at, Vec2::Y);
        let source = world.get::<LightSource>(torch).unwrap();
        assert_eq!(source.color, rgb(settings.torch.color, settings.torch.strength));
        assert_eq!(source.flicker, 1.0);
        assert_eq!(world.get::<super::super::Haze>(torch).unwrap().0, settings.torch.haze);
    }
}
