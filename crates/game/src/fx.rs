//! Screen-space feedback that isn't simulated: camera shake, blast
//! flashes, lightning bolts and the sky flash that goes with them. Every explosion the sim applies (bombs, gas pockets, chains,
//! lightning, edits) is forwarded from `StepStats::detonated` as an
//! `Explosion` message.

use bevy::prelude::*;

use crate::camera::MainCamera;

pub struct FxPlugin;

/// Something blew up at `at` (cells) with this blast radius and power.
#[derive(Message, Clone, Copy, Debug)]
pub struct Explosion {
    pub at: Vec2,
    pub radius: f32,
    pub power: f32,
}

/// Blasts that flash their own colour, not fire's (a spell's of cold light):
/// where, the colour, how long it's waited (a blast the sim reports at that
/// spot within a moment takes it).
#[derive(Resource, Default)]
pub struct FlashTints(pub Vec<(Vec2, [f32; 3], f32)>);

/// A flare of light, a moment (`light`: what lights up, no blast): a
/// glutton's eruption.
#[derive(Message, Clone, Debug)]
pub struct Flare {
    pub at: Vec2,
    pub color: [f32; 3],
    pub life: f32,
}

/// Wand lightning struck (from the sim's `StepStats::zaps`).
#[derive(Message, Clone, Debug)]
pub struct Zapped(pub platypus_sim::Zap);

/// Lightning struck (from the sim's `StepStats::lightning`).
#[derive(Message, Clone, Debug)]
pub struct Lightning(pub platypus_sim::Strike);

/// 0..1, how bright the sky flashes right now (lightning).
#[derive(Resource, Default)]
pub struct SkyFlash(pub f32);

#[derive(Component)]
struct Bolt {
    age: f32,
}

/// Seconds a bolt stays on screen (it flickers).
const BOLT_LIFE: f32 = 0.35;

/// 0..1. Shake amplitude grows with its square, so small bumps stay subtle.
#[derive(Resource, Default)]
pub struct Trauma(pub f32);

/// Offset the camera by this (cells) after following; set by `shake`.
#[derive(Resource, Default)]
pub struct ShakeOffset(pub Vec2);

#[derive(Component)]
struct Flash {
    age: f32,
    radius: f32,
}

/// A blast's shockwave: nothing's drawn of it. A front racing out through
/// the air, shown by what it does: the picture bent where it is (the warp
/// pass, `assets/shaders/warp.wgsl`), and what it passes thrown about (the
/// grass flat, water kicked, dust off the ground: `render::shock_world`).
#[derive(Clone, Copy, Debug)]
pub struct Shock {
    pub at: Vec2,
    pub age: f32,
    /// The blast's radius (cells).
    pub radius: f32,
    /// How far out its front was a frame ago (cells).
    pub was: f32,
    /// Not a blast's, slowing as it goes, but one that keeps its pace (cells
    /// a second) as far as this (cells): a scream.
    pub steady: Option<(f32, f32)>,
}

impl Shock {
    /// How far out its front is (cells): fast at first, slowing.
    pub fn front(&self) -> f32 {
        if let Some((pace, _)) = self.steady {
            return self.age * pace;
        }
        let out = 1.0 - (1.0 - (self.age / SHOCK_LIFE).clamp(0.0, 1.0)).powi(3);
        self.radius * (0.5 + (SHOCK_REACH - 0.5) * out)
    }

    /// How hard it is now (0..1): a bigger blast's harder, and it dies away
    /// as it goes.
    pub fn strength(&self) -> f32 {
        if let Some((_, far)) = self.steady {
            return 1.0 - (self.front() / far).clamp(0.0, 1.0).powi(2);
        }
        let left = 1.0 - (self.age / SHOCK_LIFE).clamp(0.0, 1.0);
        (self.radius / 36.0).clamp(0.3, 1.0) * left.powf(1.5)
    }
}

impl Shock {
    fn over(&self) -> bool {
        self.steady.map_or(self.age >= SHOCK_LIFE, |(_, far)| self.front() >= far)
    }
}

/// The shockwaves in the air.
#[derive(Resource, Default)]
pub struct Shocks(pub Vec<Shock>);

#[derive(Resource)]
struct FlashAssets {
    mesh: Handle<Mesh>,
}

/// A flash is a soft glow (bright at its heart, nothing at its edge: no
/// disc), drawn this much bigger than the blast for it.
const FLASH_SOFT: f32 = 1.7;
/// Seconds a flash lasts (a big blast's longer: `flash_life`).
const FLASH_LIFE: f32 = 0.2;
/// Blasts this big (radius, cells) and up leave a hot core that lingers.
const CORE_FROM: f32 = 16.0;
/// Blasts this big (radius, cells) and up throw a shockwave.
const SHOCK_FROM: f32 = 10.0;
/// Seconds a shockwave lasts, and how far it gets (× the radius).
const SHOCK_LIFE: f32 = 0.55;
const SHOCK_REACH: f32 = 3.2;
/// The shockwaves the warp pass shows at once.
const SHOCKS_SHOWN: usize = 4;

/// How long a blast's flash burns: a moment, longer the bigger it is.
fn flash_life(radius: f32) -> f32 {
    FLASH_LIFE * (radius / 12.0).clamp(1.0, 2.5)
}
/// Trauma lost per second.
const TRAUMA_DECAY: f32 = 1.4;
/// Maximum shake, in screen pixels.
const MAX_SHAKE_PX: f32 = 18.0;

impl Plugin for FxPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Explosion>()
            .add_message::<Flare>()
            .add_message::<Lightning>()
            .add_message::<Zapped>()
            .init_resource::<SkyFlash>()
            .init_resource::<FlashTints>()
            .init_resource::<Trauma>()
            .init_resource::<ShakeOffset>()
            .init_resource::<Shocks>()
            .add_systems(Startup, setup)
            .add_systems(Update, (on_explosion, shocks, on_lightning, on_zap, shake, fade_flashes, fade_bolts).chain());
    }
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    commands.insert_resource(FlashAssets { mesh: meshes.add(Rectangle::new(2.0, 2.0)) });
}

#[allow(clippy::too_many_arguments)]
fn on_explosion(
    mut commands: Commands,
    time: Res<Time>,
    mut tints: ResMut<FlashTints>,
    mut blasts: MessageReader<Explosion>,
    mut trauma: ResMut<Trauma>,
    mut shocks: ResMut<Shocks>,
    assets: Res<FlashAssets>,
    halo: Res<crate::vfx::Halo>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    cam: Single<&Transform, With<MainCamera>>,
) {
    // (Tints no blast came for go.)
    let dt = time.delta_secs();
    tints.0.retain_mut(|t| {
        t.2 += dt;
        t.2 < 0.5
    });
    for e in blasts.read() {
        // Closer and bigger shakes harder; far-off blasts are a rumble.
        let dist = cam.translation.truncate().distance(e.at);
        let near = (1.0 - dist / (e.radius * 14.0)).clamp(0.0, 1.0);
        trauma.0 = (trauma.0 + near * (e.radius / 39.0).min(1.5) * 0.75).min(1.0);
        // (Its own colour, paled, if a spell said so; else fire's.)
        let tint = tints.0.iter().position(|(at, ..)| at.distance(e.at) < 6.0).map(|i| tints.0.swap_remove(i).1);
        let color = tint.map_or(Color::srgba(1.0, 0.92, 0.7, 0.9), |[r, g, b]| Color::srgba(0.4 + r * 0.6, 0.4 + g * 0.6, 0.4 + b * 0.6, 0.85));
        commands.spawn((
            Flash { age: 0.0, radius: e.radius },
            Mesh2d(assets.mesh.clone()),
            MeshMaterial2d(materials.add(ColorMaterial { color, texture: Some(halo.0.clone()), ..default() })),
            Transform::from_translation(e.at.extend(16.0)).with_scale(Vec3::splat(e.radius * 0.6 * FLASH_SOFT)),
        ));
        if e.radius >= SHOCK_FROM {
            shocks.0.push(Shock { at: e.at, age: 0.0, radius: e.radius, was: 0.0, steady: None });
        }
        // A big one: a hot core that lingers (two flashes, the second
        // smaller and whiter).
        if e.radius >= CORE_FROM {
            commands.spawn((
                Flash { age: -0.04, radius: e.radius * 0.45 },
                Mesh2d(assets.mesh.clone()),
                MeshMaterial2d(materials.add(ColorMaterial { color: Color::srgba(1.0, 1.0, 0.95, 0.0), texture: Some(halo.0.clone()), ..default() })),
                Transform::from_translation(e.at.extend(16.2)).with_scale(Vec3::ZERO),
            ));
        }
    }
}

fn shake(time: Res<Time>, mut trauma: ResMut<Trauma>, mut offset: ResMut<ShakeOffset>, zoom: Res<crate::camera::Zoom>) {
    let t = time.elapsed_secs();
    let amp = trauma.0 * trauma.0 * MAX_SHAKE_PX / zoom.0;
    // Sums of incommensurate sines: noisy enough, and smooth frame to frame.
    let n = |a: f32, b: f32| ((t * a).sin() + 0.6 * (t * b).sin()) / 1.6;
    offset.0 = Vec2::new(n(47.0, 71.0), n(53.0, 83.0)) * amp;
    trauma.0 = (trauma.0 - TRAUMA_DECAY * time.delta_secs()).max(0.0);
}

fn fade_flashes(
    mut commands: Commands,
    time: Res<Time>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut q: Query<(Entity, &mut Flash, &mut Transform, &MeshMaterial2d<ColorMaterial>)>,
) {
    for (entity, mut flash, mut tf, mat) in &mut q {
        flash.age += time.delta_secs();
        let f = flash.age.max(0.0) / flash_life(flash.radius);
        if f >= 1.0 {
            materials.remove(&mat.0);
            commands.entity(entity).despawn();
            continue;
        }
        tf.scale = Vec3::splat(flash.radius * (0.6 + 0.9 * f.sqrt()) * FLASH_SOFT);
        if let Some(mut m) = materials.get_mut(&mat.0) {
            m.color = Color::srgba(1.0, 0.92 - 0.4 * f, 0.7 - 0.5 * f, 0.9 * (1.0 - f) * (1.0 - f));
        }
    }
}

/// Shockwaves race out and die; the nearest the view's middle go to the
/// warp pass (where on screen, how far out, how hard).
pub fn shocks(time: Res<Time>, mut shocks: ResMut<Shocks>, mut camera: Query<(&Camera, &GlobalTransform, &mut crate::magic::warp::Warp), With<MainCamera>>) {
    let Ok((cam, cam_tf, mut warp)) = camera.single_mut() else { return };
    if shocks.0.is_empty() {
        if warp.fields.shocks.iter().any(|s| s.w != 0.0) {
            warp.fields.shocks = [Vec4::ZERO; SHOCKS_SHOWN];
        }
        return;
    }
    let dt = time.delta_secs();
    for s in &mut shocks.0 {
        s.was = s.front();
        s.age += dt;
    }
    shocks.0.retain(|s| !s.over());
    let size = cam.logical_viewport_size().unwrap_or(Vec2::ONE);
    let mid = cam_tf.translation().truncate();
    let uv = |p: Vec2| cam.world_to_viewport(cam_tf, p.extend(0.0)).ok().map(|v| v / size);
    let (Some(a), Some(b)) = (uv(mid), uv(mid + Vec2::Y)) else { return };
    let per_cell = (a.y - b.y).abs().max(1e-6);
    let mut near: Vec<&Shock> = shocks.0.iter().collect();
    near.sort_by(|x, y| x.at.distance(mid).total_cmp(&y.at.distance(mid)));
    let mut shown = [Vec4::ZERO; SHOCKS_SHOWN];
    for (slot, s) in shown.iter_mut().zip(near) {
        if let Some(p) = uv(s.at) {
            *slot = Vec4::new(p.x, p.y, s.front() * per_cell, s.strength());
        }
    }
    let w = &mut warp.fields;
    w.shocks = shown;
    w.aspect = size.x / size.y;
    w.scale = 1.0 / per_cell;
}

fn on_lightning(
    mut commands: Commands,
    mut strikes: MessageReader<Lightning>,
    mut images: ResMut<Assets<Image>>,
    mut trauma: ResMut<Trauma>,
    mut flash: ResMut<SkyFlash>,
    cam: Single<&Transform, With<MainCamera>>,
) {
    for Lightning(s) in strikes.read() {
        let near = (1.0 - cam.translation.truncate().distance(Vec2::new(s.x as f32, s.hit.y as f32)) / 1350.0).clamp(0.0, 1.0);
        trauma.0 = (trauma.0 + 0.35 * near).min(1.0);
        flash.0 = flash.0.max(0.4 + 0.6 * near);
        let (image, x0, y0) = bolt_image(s);
        let size = Vec2::new(image.width() as f32, image.height() as f32);
        commands.spawn((
            Bolt { age: 0.0 },
            Sprite { image: images.add(image), custom_size: Some(size), ..default() },
            Transform::from_xyz(x0 as f32 + size.x / 2.0, y0 as f32 + size.y / 2.0, 16.0),
        ));
        // Into water: the pool crackles.
        if let Some((image, x0, y0)) = charge_image(&s.charged) {
            let size = Vec2::new(image.width() as f32, image.height() as f32);
            commands.spawn((
                Bolt { age: 0.0 },
                Sprite { image: images.add(image), custom_size: Some(size), ..default() },
                Transform::from_xyz(x0 as f32 + size.x / 2.0, y0 as f32 + size.y / 2.0, 15.9),
            ));
        }
    }
}

fn on_zap(mut commands: Commands, mut zaps: MessageReader<Zapped>, mut images: ResMut<Assets<Image>>, mut trauma: ResMut<Trauma>) {
    for Zapped(z) in zaps.read() {
        trauma.0 = (trauma.0 + 0.08).min(1.0);
        let (image, x0, y0) = zap_image(z);
        let size = Vec2::new(image.width() as f32, image.height() as f32);
        commands.spawn((
            Bolt { age: 0.0 },
            Sprite { image: images.add(image), custom_size: Some(size), ..default() },
            Transform::from_xyz(x0 as f32 + size.x / 2.0, y0 as f32 + size.y / 2.0, 16.0),
        ));
        if let Some((image, x0, y0)) = charge_image(&z.charged) {
            let size = Vec2::new(image.width() as f32, image.height() as f32);
            commands.spawn((
                Bolt { age: 0.0 },
                Sprite { image: images.add(image), custom_size: Some(size), ..default() },
                Transform::from_xyz(x0 as f32 + size.x / 2.0, y0 as f32 + size.y / 2.0, 15.9),
            ));
        }
    }
}

/// What a zap charged (the pool it struck), crackling: every cell of it
/// pale blue at a random strength, some white. Flickers out with the bolt.
fn charge_image(cells: &[platypus_sim::CellPos]) -> Option<(Image, i32, i32)> {
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    use platypus_sim::rng::Rng;
    let first = cells.first()?;
    let (x0, x1) = cells.iter().fold((first.x, first.x), |(a, b), p| (a.min(p.x), b.max(p.x)));
    let (y0, y1) = cells.iter().fold((first.y, first.y), |(a, b), p| (a.min(p.y), b.max(p.y)));
    let (w, h) = ((x1 - x0 + 1) as u32, (y1 - y0 + 1) as u32);
    let mut image = Image::new_fill(
        Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    let data = image.data.as_mut().expect("fresh image");
    let mut rng = Rng::seeded(&[first.x as u64, first.y as u64, cells.len() as u64]);
    for p in cells {
        let i = (((y1 - p.y) as u32 * w + (p.x - x0) as u32) * 4) as usize;
        let c = if rng.chance(12) { [255, 255, 255, 230] } else { [150, 200, 255, 50 + rng.next_u8() / 2] };
        data[i..i + 4].copy_from_slice(&c);
    }
    Some((image, x0, y0))
}

/// Wand lightning: the cells the sim's bolt went through (`Zap::path`, its
/// forks too), one cell wide with a glow either side. Returns the image and
/// its bottom-left cell.
/// A zap's bolt shown (and what it charged crackling), as a wand's is:
/// for other sparks of lightning (storm boots').
pub(crate) fn spawn_bolt(commands: &mut Commands, images: &mut Assets<Image>, z: &platypus_sim::Zap) {
    let (image, x0, y0) = zap_image(z);
    let size = Vec2::new(image.width() as f32, image.height() as f32);
    commands.spawn((Bolt { age: 0.0 }, Sprite { image: images.add(image), custom_size: Some(size), ..default() }, Transform::from_xyz(x0 as f32 + size.x / 2.0, y0 as f32 + size.y / 2.0, 16.0)));
    if let Some((image, x0, y0)) = charge_image(&z.charged) {
        let size = Vec2::new(image.width() as f32, image.height() as f32);
        commands.spawn((Bolt { age: 0.0 }, Sprite { image: images.add(image), custom_size: Some(size), ..default() }, Transform::from_xyz(x0 as f32 + size.x / 2.0, y0 as f32 + size.y / 2.0, 15.9)));
    }
}

fn zap_image(z: &platypus_sim::Zap) -> (Image, i32, i32) {
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    let mut points: Vec<(i32, i32)> = z.path.iter().map(|p| (p.x, p.y)).collect();
    points.push((z.from.x, z.from.y));
    let (x0, x1) = points.iter().fold((i32::MAX, i32::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
    let (y0, y1) = points.iter().fold((i32::MAX, i32::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
    let (x0, x1, y0, y1) = (x0 - 2, x1 + 2, y0 - 2, y1 + 2);
    let (w, h) = ((x1 - x0 + 1) as u32, (y1 - y0 + 1) as u32);
    let mut image = Image::new_fill(
        Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    let data = image.data.as_mut().expect("fresh image");
    let mut put = |x: i32, y: i32, c: [u8; 4]| {
        let i = (((y1 - y) as u32 * w + (x - x0) as u32) * 4) as usize;
        if data[i + 3] < c[3] {
            data[i..i + 4].copy_from_slice(&c);
        }
    };
    for &(x, y) in &points {
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            put(x + dx, y + dy, [150, 170, 255, 110]);
        }
    }
    for &(x, y) in &points {
        put(x, y, [250, 250, 255, 255]);
    }
    (image, x0, y0)
}

/// A jagged bolt from the cloud to where it earthed (through a tree, down its
/// trunk), with a few forks, one cell wide with a glow either side. Returns the image and its bottom-left cell.
fn bolt_image(s: &platypus_sim::Strike) -> (Image, i32, i32) {
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    use platypus_sim::rng::Rng;
    let mut rng = Rng::seeded(&[s.x as u64, s.top as u64, s.earth.y as u64]);
    let height = (s.top - s.earth.y).max(1);
    let mut points: Vec<(i32, i32)> = Vec::new();
    let walk = |rng: &mut Rng, from: (i32, i32), steps: i32, pull: Option<i32>, out: &mut Vec<(i32, i32)>| {
        let (mut x, mut y) = from;
        for _ in 0..steps {
            y -= 1;
            let r = (rng.next_u8() % 5) as i32 - 2;
            let toward = pull.map_or(0, |t| (t - x).signum());
            // Jag: mostly straight down, now and then a kink.
            if rng.next_u8() < 90 {
                x += r.signum() + if rng.next_u8() < 60 { toward } else { 0 };
            }
            out.push((x, y));
        }
    };
    walk(&mut rng, (s.x, s.top), height, Some(s.earth.x), &mut points);
    // Pull the last stretch (`PULL` cells) onto where it earthed.
    const PULL: usize = 18;
    let main = points.clone();
    for (i, &(px, py)) in main.iter().enumerate().skip(main.len().saturating_sub(PULL)) {
        let k = (i + PULL - main.len()) as f32 / PULL as f32;
        points[i] = ((px as f32 + (s.earth.x - px) as f32 * k).round() as i32, py);
    }
    for _ in 0..3 {
        let at = main[(rng.next_u32() as usize) % main.len().max(1)];
        let len = (height / 6).max(6) + (rng.next_u8() as i32 % 30);
        walk(&mut rng, at, len, None, &mut points);
    }
    let (x0, x1) = points.iter().fold((i32::MAX, i32::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
    let (x0, x1) = (x0 - 2, x1 + 2);
    let (y0, y1) = (s.earth.y, s.top + 1);
    let (w, h) = ((x1 - x0 + 1) as u32, (y1 - y0 + 1) as u32);
    let mut image = Image::new_fill(
        Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    let data = image.data.as_mut().expect("fresh image");
    let mut put = |x: i32, y: i32, c: [u8; 4]| {
        if x < x0 || x > x1 || y < y0 || y > y1 {
            return;
        }
        let i = (((y1 - y) as u32 * w + (x - x0) as u32) * 4) as usize;
        if data[i + 3] < c[3] {
            data[i..i + 4].copy_from_slice(&c);
        }
    };
    for &(x, y) in &points {
        put(x - 1, y, [150, 170, 255, 120]);
        put(x + 1, y, [150, 170, 255, 120]);
    }
    for &(x, y) in &points {
        put(x, y, [250, 250, 255, 255]);
    }
    (image, x0, y0)
}

fn fade_bolts(mut commands: Commands, time: Res<Time>, mut flash: ResMut<SkyFlash>, mut q: Query<(Entity, &mut Bolt, &mut Sprite)>) {
    flash.0 = (flash.0 - time.delta_secs() * 3.0).max(0.0);
    for (entity, mut bolt, mut sprite) in &mut q {
        bolt.age += time.delta_secs();
        if bolt.age >= BOLT_LIFE {
            commands.entity(entity).despawn();
            continue;
        }
        // Flicker: on, dim, on, fading.
        let f = bolt.age / BOLT_LIFE;
        let on = if f < 0.2 || (0.35..0.55).contains(&f) { 1.0 } else { 0.35 };
        sprite.color = Color::srgba(1.0, 1.0, 1.0, on * (1.0 - f * f));
    }
}
