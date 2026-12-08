//! Sparks: visual-only effects (spell trails, impact bursts, crackle), not
//! part of the simulation, drawn as one dynamic mesh like the sim's
//! particles. What a spell looks like is data (`runes.ron`, `Look`); this
//! only moves and draws the sparks it asks for. Also the soft halo image
//! spells glow with.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite_render::AlphaMode2d;
use platypus_sim::rng::Rng;

use crate::magic::runes::Emitter;

pub struct VfxPlugin;

/// Above creatures and spells, below the light's flashes; or (`behind`)
/// over the furniture, behind the creatures (a campfire's fire).
const Z_SPARKS: f32 = 13.0;
const Z_SPARKS_BEHIND: f32 = 6.0;
/// Most sparks alive (the oldest go first).
const MAX_SPARKS: usize = 8_000;
/// Sparks per mesh (see `particles::PER_MESH`).
const PER_MESH: usize = 4_096;
/// A glowing spark's halo, times its size, and how opaque.
const HALO: f32 = 3.0;
const HALO_ALPHA: f32 = 0.22;

struct Spark {
    pos: Vec2,
    vel: Vec2,
    age: f32,
    life: f32,
    colors: Vec<[f32; 3]>,
    gravity: f32,
    drag: f32,
    size: f32,
    jitter: f32,
    glow: bool,
    behind: bool,
}

/// Sparks alive.
#[derive(Resource)]
pub struct Sparks {
    live: Vec<Spark>,
    /// Drawn this frame only (a well's held cells): where, how big, colour.
    now: Vec<([f32; 2], f32, [f32; 4])>,
    rng: Rng,
}

impl Default for Sparks {
    fn default() -> Self {
        Sparks { live: Vec::new(), now: Vec::new(), rng: Rng::seeded(&[0x5EA4]) }
    }
}

impl Sparks {
    /// Sparks alive now.
    pub fn count(&self) -> usize {
        self.live.len()
    }

    /// A square drawn this frame only.
    pub fn draw_now(&mut self, at: Vec2, size: f32, rgba: [f32; 4]) {
        self.now.push(([at.x, at.y], size, rgba));
    }

    /// `n` sparks of an emitter at `at`, heading `dir` (± its spread),
    /// moving with `carry` besides (a trail keeps some of its spell's speed).
    pub fn emit(&mut self, e: &Emitter, n: usize, at: Vec2, dir: Vec2, carry: Vec2) {
        self.emit_on(e, n, at, dir, carry, false);
    }

    /// `emit`, drawn behind the creatures (a campfire's fire: you walk in
    /// front of it).
    pub fn emit_behind(&mut self, e: &Emitter, n: usize, at: Vec2, dir: Vec2, carry: Vec2) {
        self.emit_on(e, n, at, dir, carry, true);
    }

    fn emit_on(&mut self, e: &Emitter, n: usize, at: Vec2, dir: Vec2, carry: Vec2, behind: bool) {
        let colors: Vec<[f32; 3]> = e.colors.iter().map(|&(r, g, b)| [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]).collect();
        if colors.is_empty() {
            return;
        }
        let rng = &mut self.rng;
        let unit = |rng: &mut Rng| rng.next_u32() as f32 / u32::MAX as f32;
        for _ in 0..n {
            let a = (unit(rng) * 2.0 - 1.0) * e.spread;
            let speed = e.speed * (0.3 + 0.7 * unit(rng));
            let jiggle = Vec2::new(unit(rng) - 0.5, unit(rng) - 0.5);
            self.live.push(Spark {
                pos: at + jiggle,
                vel: Vec2::from_angle(a).rotate(dir.normalize_or(Vec2::Y)) * speed + carry,
                age: 0.0,
                life: e.life.0 + (e.life.1 - e.life.0) * unit(rng),
                colors: colors.clone(),
                gravity: e.gravity,
                drag: e.drag,
                size: e.size,
                jitter: e.jitter,
                glow: e.glow,
                behind,
            });
        }
        if self.live.len() > MAX_SPARKS {
            let excess = self.live.len() - MAX_SPARKS;
            self.live.drain(..excess);
        }
    }

    /// A trail's sparks for `cells` flown: `count` a cell, the fraction by
    /// chance.
    pub fn trail(&mut self, e: &Emitter, cells: f32, at: Vec2, back: Vec2, carry: Vec2) {
        let want = e.count * cells;
        let whole = want.floor();
        let extra = (self.rng.next_u32() as f32 / u32::MAX as f32) < want - whole;
        self.emit(e, whole as usize + extra as usize, at, back, carry);
    }
}

/// The soft round glow spells (and anything else) can wear: white, fading
/// to nothing at the edge; tint it with the sprite's colour.
#[derive(Resource)]
pub struct Halo(pub Handle<Image>);

#[derive(Resource, Default)]
struct SparkMeshes {
    meshes: Vec<Handle<Mesh>>,
    behind: Vec<Handle<Mesh>>,
    material: Option<Handle<ColorMaterial>>,
    /// Quads each mesh held when last filled (empty twice: not touched, so
    /// nothing's uploaded for it).
    held: [Vec<usize>; 2],
}

impl Plugin for VfxPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Sparks>()
            .init_resource::<SparkMeshes>()
            .add_systems(Startup, make_halo)
            .add_systems(Update, (step_sparks, air_puffs, dash_puffs, sprint_dust, falling_leaves, stroke_bubbles))
            .add_systems(PostUpdate, draw_sparks);
    }
}

fn make_halo(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    const N: u32 = 32;
    let mut data = Vec::with_capacity((N * N * 4) as usize);
    for y in 0..N {
        for x in 0..N {
            let d = Vec2::new(x as f32 + 0.5 - N as f32 / 2.0, y as f32 + 0.5 - N as f32 / 2.0).length() / (N as f32 / 2.0);
            let a = (1.0 - d).clamp(0.0, 1.0).powf(1.8);
            data.extend([255, 255, 255, (a * 255.0) as u8]);
        }
    }
    let image = Image::new(
        Extent3d { width: N, height: N, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    commands.insert_resource(Halo(images.add(image)));
}

fn step_sparks(time: Res<Time>, sim: Res<crate::world::SimWorld>, mut sparks: ResMut<Sparks>) {
    let dt = time.delta_secs().min(0.05);
    let sparks = &mut *sparks;
    let rng = &mut sparks.rng;
    sparks.live.retain_mut(|s| {
        s.age += dt;
        if s.age >= s.life {
            return false;
        }
        s.vel.y -= s.gravity * sim.world.gravity(s.pos.y) * dt;
        s.vel *= (1.0 - s.drag * dt).max(0.0);
        if s.jitter > 0.0 {
            let j = Vec2::new(rng.next_u32() as f32 / u32::MAX as f32 - 0.5, rng.next_u32() as f32 / u32::MAX as f32 - 0.5);
            s.pos += j * s.jitter * dt;
        }
        s.pos += s.vel * dt;
        true
    });
}

/// Its colour now: along its colours over its life, fading out over the
/// last third.
fn color_of(s: &Spark) -> [f32; 4] {
    let f = (s.age / s.life).clamp(0.0, 1.0);
    let n = s.colors.len();
    let rgb = if n == 1 {
        s.colors[0]
    } else {
        let x = f * (n - 1) as f32;
        let i = (x.floor() as usize).min(n - 2);
        let k = x - i as f32;
        let (a, b) = (s.colors[i], s.colors[i + 1]);
        [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k]
    };
    let alpha = ((1.0 - f) * 3.0).min(1.0);
    [rgb[0], rgb[1], rgb[2], alpha]
}

fn draw_sparks(mut commands: Commands, mut sparks: ResMut<Sparks>, mut set: ResMut<SparkMeshes>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<ColorMaterial>>) {
    // A glowing spark is two quads (its halo, then it); this frame's own
    // squares go first.
    let mut quads: Vec<([f32; 2], f32, [f32; 4])> = std::mem::take(&mut sparks.now);
    let mut behind: Vec<([f32; 2], f32, [f32; 4])> = Vec::new();
    quads.reserve(sparks.live.len() * 2);
    for s in &sparks.live {
        let c = color_of(s);
        let to = if s.behind { &mut behind } else { &mut quads };
        if s.glow {
            to.push(([s.pos.x, s.pos.y], s.size * HALO, [c[0], c[1], c[2], c[3] * HALO_ALPHA]));
        }
        to.push(([s.pos.x, s.pos.y], s.size, c));
    }
    let set = &mut *set;
    let material = set.material.get_or_insert_with(|| materials.add(ColorMaterial { alpha_mode: AlphaMode2d::Blend, ..default() })).clone();
    let [held_front, held_behind] = &mut set.held;
    for (list, quads, z, held) in [(&mut set.meshes, &quads, Z_SPARKS, held_front), (&mut set.behind, &behind, Z_SPARKS_BEHIND, held_behind)] {
        let batches = quads.len().div_ceil(PER_MESH).max(1);
        while list.len() < batches {
            let handle = meshes.add(empty_mesh());
            commands.spawn((Name::new("Sparks"), Mesh2d(handle.clone()), MeshMaterial2d(material.clone()), Transform::from_xyz(0.0, 0.0, z), NoFrustumCulling));
            list.push(handle);
        }
        held.resize(list.len(), usize::MAX);
        for (b, handle) in list.iter().enumerate() {
            let lo = (b * PER_MESH).min(quads.len());
            let hi = ((b + 1) * PER_MESH).min(quads.len());
            if hi == lo && held[b] == 0 {
                continue;
            }
            let Some(mut mesh) = meshes.get_mut(handle) else { continue };
            fill(&mut mesh, &quads[lo..hi]);
            held[b] = hi - lo;
        }
    }
}

fn empty_mesh() -> Mesh {
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 4]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0f32; 4]; 4]);
    mesh.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    mesh
}

fn fill(mesh: &mut Mesh, quads: &[([f32; 2], f32, [f32; 4])]) {
    let mut pos = Vec::with_capacity(quads.len() * 4 + 4);
    let mut col = Vec::with_capacity(quads.len() * 4 + 4);
    let mut idx = Vec::with_capacity(quads.len() * 6 + 6);
    for (i, &([x, y], size, c)) in quads.iter().enumerate() {
        let h = size / 2.0;
        let c = Color::srgba(c[0], c[1], c[2], c[3]).to_linear().to_f32_array();
        let base = (i * 4) as u32;
        pos.extend([[x - h, y - h, 0.0], [x + h, y - h, 0.0], [x + h, y + h, 0.0], [x - h, y + h, 0.0]]);
        col.extend([c; 4]);
        idx.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    if pos.is_empty() {
        // (An empty mesh is mishandled; one invisible quad instead.)
        pos.extend([[0.0, 0.0, 0.0]; 4]);
        col.extend([[0.0; 4]; 4]);
        idx.extend([0, 1, 2, 0, 2, 3]);
    }
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
    mesh.insert_indices(Indices::U32(idx));
}

/// A double jump's cloud: a soft puff spreading out and down under the
/// feet, and a ring of glowing motes (it lights the dark a moment, `light`).
/// In storm boots a thundercloud: dark, slate and violet, a ring of
/// electric motes; its bolts leap out of it (`gear::storm`).
fn air_puffs(mut jumps: MessageReader<crate::creatures::AirJumped>, mut sparks: ResMut<Sparks>, items: Option<Res<crate::hands::items::Items>>, worn: Query<&crate::gear::Equipment>) {
    for j in jumps.read() {
        let storm = items.as_ref().is_some_and(|items| worn.get(j.who).is_ok_and(|eq| crate::gear::storm::storm_of(eq, items).is_some()));
        let (puff, ring) = if storm { (&*STORM_PUFF, &*STORM_RING) } else { (&*PUFF, &*PUFF_RING) };
        sparks.emit(puff, puff.count as usize, j.at, Vec2::NEG_Y, Vec2::ZERO);
        sparks.emit(ring, ring.count as usize, j.at, Vec2::X, Vec2::ZERO);
        sparks.emit(ring, ring.count as usize, j.at, Vec2::NEG_X, Vec2::ZERO);
    }
}

/// A dash kicks up a cloud: dust thrown back the way you came, low.
fn dash_puffs(mut dashes: MessageReader<crate::combat::Dashed>, bodies: Query<&crate::creatures::Kinematics>, mut sparks: ResMut<Sparks>) {
    for crate::combat::Dashed(e) in dashes.read() {
        let Ok(k) = bodies.get(*e) else { continue };
        let way = if k.body.vel.x.abs() > 1.0 { k.body.vel.x.signum() } else { k.loco.facing };
        let feet = k.body.pos - Vec2::new(way * k.body.half.x, k.body.half.y - 1.5);
        sparks.emit(&DASH_DUST, DASH_DUST.count as usize, feet, Vec2::new(-way, 0.12), Vec2::ZERO);
        sparks.emit(&DASH_DUST, (DASH_DUST.count * 0.5) as usize, feet + Vec2::Y * 3.0, Vec2::new(-way, 0.4), Vec2::ZERO);
    }
}

/// Sprinting on the ground: a little dust kicked back off the heels, step
/// by step.
fn sprint_dust(time: Res<Time>, bodies: Query<&crate::creatures::Kinematics>, mut sparks: ResMut<Sparks>, mut wait: Local<f32>) {
    *wait -= time.delta_secs();
    if *wait > 0.0 {
        return;
    }
    *wait = SPRINT_STEP;
    for k in &bodies {
        if !k.loco.sprinting || !k.loco.grounded() {
            continue;
        }
        let way = k.loco.facing;
        let heels = k.body.pos - Vec2::new(way * k.body.half.x * 0.5, k.body.half.y - 1.0);
        sparks.emit(&DASH_DUST, 5, heels, Vec2::new(-way, 0.35), Vec2::ZERO);
    }
}

/// A swimmer's stroke: a few bubbles off its hands, rising.
fn stroke_bubbles(bodies: Query<(Entity, &crate::creatures::Kinematics)>, mut sparks: ResMut<Sparks>, mut last: Local<std::collections::HashMap<Entity, f32>>) {
    last.retain(|e, _| bodies.contains(*e));
    for (e, k) in &bodies {
        let now = k.loco.since_stroke();
        let before = last.insert(e, now).unwrap_or(now);
        if now < before && k.loco.contacts.submerged > 0.5 {
            let back = -k.body.vel.normalize_or(Vec2::Y);
            sparks.emit(&BUBBLES, 6, k.body.pos + back * 4.0, back, k.body.vel * 0.15);
        }
    }
}

static BUBBLES: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter {
    count: 6.0,
    life: (0.5, 1.2),
    colors: vec![(230, 244, 255), (176, 214, 246), (140, 190, 236)],
    speed: 46.0,
    spread: 1.3,
    gravity: -55.0,
    drag: 2.4,
    size: 1.2,
    jitter: 7.0,
    glow: false,
});

/// Leaves coming down off the trees in view, one now and then, more in a
/// wind: each from a leaf of a crown, its colour, fluttering down and
/// along the wind to the ground under it (behind the creatures, as the
/// trees are). Looks only: no leaf leaves its tree.
fn falling_leaves(
    time: Res<Time>,
    sim: Res<crate::world::SimWorld>,
    camera: Query<&Transform, With<crate::camera::MainCamera>>,
    mut sparks: ResMut<Sparks>,
    mut wait: Local<f32>,
) {
    *wait -= time.delta_secs();
    if *wait > 0.0 {
        return;
    }
    *wait = LEAF_EVERY;
    let Ok(cam) = camera.single() else { return };
    let (mats, wind) = (sim.materials().clone(), sim.world.wind());
    let unit = |rng: &mut Rng| rng.next_u32() as f32 / u32::MAX as f32;
    for _ in 0..(LEAF_TRIES + wind.abs() * 10.0) as usize {
        let at = cam.translation.truncate() + Vec2::new((unit(&mut sparks.rng) - 0.5) * 2.0 * LEAF_VIEW.x, (unit(&mut sparks.rng) - 0.5) * 2.0 * LEAF_VIEW.y);
        let p = platypus_sim::CellPos::from_world(at.x, at.y);
        let Some(leaf) = sim.world.get_bg(p).filter(|c| !c.is_air() && mats.def(c.material).name.ends_with("leaves")) else { continue };
        // (As far as the ground under it, no further.)
        let open = |q: platypus_sim::CellPos| sim.world.get(q).is_some_and(|c| c.is_air() || mats.phys(c.material).kind == platypus_sim::Kind::Plant);
        let fall = (0..LEAF_FALL as i32).take_while(|d| open(p.offset(0, -d))).count() as f32;
        if fall < 6.0 {
            continue;
        }
        let [r, g, b, _] = mats.color(leaf);
        let life = fall / (LEAF.gravity / LEAF.drag);
        let e = Emitter { colors: vec![(r, g, b)], life: (life * 0.85, life), ..LEAF.clone() };
        sparks.emit_behind(&e, 1, at, Vec2::NEG_Y, Vec2::new(wind * LEAF_WIND, 0.0));
    }
}

/// Seconds between looks for leaves to drop, how many spots are tried each
/// time (a spot in a crown drops one), and how far from the camera (cells).
const LEAF_EVERY: f32 = 0.2;
const LEAF_TRIES: f32 = 5.0;
const LEAF_VIEW: Vec2 = Vec2::new(480.0, 280.0);
/// The furthest a leaf falls (cells), and how fast the wind carries it
/// (cells/s at a wind of 1).
const LEAF_FALL: f32 = 110.0;
const LEAF_WIND: f32 = 26.0;

static LEAF: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter {
    count: 1.0,
    life: (4.0, 6.0),
    colors: Vec::new(),
    speed: 3.0,
    spread: 1.2,
    gravity: 13.0,
    drag: 1.1,
    size: 1.4,
    jitter: 9.0,
    glow: false,
});

/// Seconds between a sprint's puffs of dust (about a footfall).
const SPRINT_STEP: f32 = 0.17;

static DASH_DUST: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter {
    count: 36.0,
    life: (0.3, 0.75),
    colors: vec![(236, 236, 240), (206, 210, 222), (170, 176, 192)],
    speed: 230.0,
    spread: 0.4,
    gravity: 30.0,
    drag: 4.5,
    size: 1.7,
    jitter: 4.0,
    glow: false,
});

static STORM_PUFF: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter {
    count: 64.0,
    life: (0.45, 1.05),
    colors: vec![(150, 148, 186), (118, 116, 158), (178, 172, 216), (96, 94, 136)],
    speed: 120.0,
    spread: 1.5,
    gravity: -18.0,
    drag: 5.0,
    size: 2.0,
    jitter: 8.0,
    glow: false,
});

static STORM_RING: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter {
    count: 14.0,
    life: (0.3, 0.6),
    colors: vec![(240, 236, 255), (190, 170, 255), (140, 120, 255)],
    speed: 165.0,
    spread: 0.35,
    gravity: -10.0,
    drag: 6.0,
    size: 1.4,
    jitter: 0.0,
    glow: true,
});

static PUFF: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter {
    count: 44.0,
    life: (0.35, 0.85),
    colors: vec![(255, 255, 255), (220, 232, 255), (160, 180, 225)],
    speed: 115.0,
    spread: 1.45,
    gravity: -30.0,
    drag: 5.0,
    size: 1.5,
    jitter: 8.0,
    glow: false,
});

static PUFF_RING: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter {
    count: 14.0,
    life: (0.3, 0.65),
    colors: vec![(245, 250, 255), (170, 205, 255), (120, 170, 255)],
    speed: 165.0,
    spread: 0.35,
    gravity: -10.0,
    drag: 6.0,
    size: 1.4,
    jitter: 0.0,
    glow: true,
});
