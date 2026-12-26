//! A small throwaway world for the title. The usual chunk renderer, daylight,
//! parallax sky, animated stations and light solver run in it. No save slot.
use crate::camera::{MainCamera, Zoom};
use crate::light::{Daylight, LightSettings};
use crate::world::ChunkLoader;
use bevy::prelude::*;
use platypus_sim::{CHUNK, Cell, CellPos, Chunk, ChunkPos, MaterialTable};
use platypus_worldgen::ChunkGenerator;

const CX: i32 = 960;
const CY: i32 = 512;
const FLOOR: i32 = -38;
const W: i32 = 1280;
const H: i32 = 640;
const FIRE: i32 = 67;
const TRAVELLER: i32 = 31;

pub(crate) struct Glade {
    front: Vec<Cell>,
    back: Vec<Cell>,
}
fn index(x: i32, y: i32) -> Option<usize> {
    let (x, y) = (x + W / 2, y + H / 2);
    ((0..W).contains(&x) && (0..H).contains(&y)).then_some((y * W + x) as usize)
}
impl ChunkGenerator for Glade {
    fn bounds(&self) -> (ChunkPos, ChunkPos) {
        (ChunkPos::new(0, 0), ChunkPos::new(29, 15))
    }
    fn spawn_point(&self) -> CellPos {
        CellPos::new(CX, CY + FLOOR)
    }
    fn wild(&self) -> bool {
        false
    }
    fn surface_hint(&self, x: i32) -> Option<i32> {
        Some(CY + ground(x - CX))
    }
    fn biome_hint(&self, _: i32) -> Option<&'static str> {
        Some("glade")
    }
    fn generate(&self, pos: ChunkPos) -> Chunk {
        let o = pos.origin();
        let mut chunk = Chunk::new(pos, vec![Cell::AIR; (CHUNK * CHUNK) as usize]);
        for y in 0..CHUNK {
            for x in 0..CHUNK {
                if let Some(i) = index(o.x + x - CX, o.y + y - CY) {
                    chunk.set(x as usize, y as usize, self.front[i]);
                    chunk.set_bg(x as usize, y as usize, self.back[i]);
                }
            }
        }
        chunk
    }
}

fn hash(x: i32, y: i32) -> i32 {
    (platypus_sim::rng::hash(&[x as u64, y as u64, 1947]) & 255) as i32
}
fn wave(x: i32, scale: f32, height: f32) -> i32 {
    ((x as f32 / scale).sin() * height) as i32
}
// Rendering also consults this for the start of underground back walls.
fn ground(x: i32) -> i32 {
    let d = if x < 0 { -x } else { (x - 127).max(0) };
    if d == 0 {
        FLOOR
    } else {
        FLOOR + wave(d, 14., 4.) + wave(d, 5., 2.) + (d / 7).min(47)
    }
}

struct Builder<'a> {
    mat: &'a MaterialTable,
    land: Glade,
}
impl Glade {
    pub fn new(mat: &MaterialTable) -> Self {
        let air = vec![Cell::AIR; (W * H) as usize];
        let mut b = Builder {
            mat,
            land: Glade {
                front: air.clone(),
                back: air,
            },
        };
        b.cliff();
        for (x, h) in [
            (-163, 171),
            (-113, 149),
            (-57, 105),
            (-28, 151),
            (147, 129),
            (168, 175),
            (209, 163),
        ] {
            b.fir(x, ground(x) - 4, h);
        }
        b.ruin();
        b.land
    }
}
impl Builder<'_> {
    // A negative shade denotes wall pixels. Zero and up are foreground.
    fn dot(&mut self, x: i32, y: i32, m: &str, shade: i32) {
        let Some(i) = index(x, y) else { return };
        let c = if m == "air" {
            Cell::AIR
        } else {
            Cell::new(self.mat.expect_id(m), shade.unsigned_abs().min(255) as u8)
        };
        if shade < 0 {
            self.land.back[i] = c;
        } else {
            self.land.front[i] = c;
        }
    }
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, m: &str, s: i32) {
        for dx in 0..w {
            for dy in 0..h {
                self.dot(x + dx, y + dy, m, s);
            }
        }
    }
    fn cliff(&mut self) {
        for x in -W / 2..W / 2 {
            let lip = ground(x);
            for y in -H / 2..lip {
                let grain = hash(x, y);
                let depth = lip - y;
                let seam = hash(
                    (x + wave(y, 4., 2.) + y / 5).div_euclid(14),
                    (y + wave(x, 7., 4.)).div_euclid(11),
                );
                let (id, shade) = if depth <= 2 + hash(x, 5) % 3 {
                    ("grass", grain)
                } else if depth < 9 + grain / 50 {
                    ("dirt", grain)
                } else {
                    ("slate", seam * 3 / 4 + grain / 4)
                };
                self.dot(x, y, id, shade);
            }
            if !(18..=84).contains(&x) {
                let blade = hash(x, 271) % 9;
                self.rect(x, lip, 1, blade, "moss", -hash(x, 1).max(1));
                if hash(x, 43) < 18 {
                    self.rect(x, lip + blade, 2, 2, "flower_violet", -200);
                }
            }
        }
        // Broken flagstones round the coals merge into turf at the edges.
        for x in 11i32..=99 {
            let cut = (x + 2).rem_euclid(13);
            let depth = if x < 17 || x > 94 { 2 } else { 5 };
            for j in 1..=depth {
                let s = if cut == 0 || j == depth {
                    22
                } else if j == 1 {
                    208 + hash(x, 3) % 45
                } else {
                    90 + hash(x / 13, 5) % 55 + hash(x, j) % 32
                };
                self.dot(x, FLOOR - j, "slate", s);
            }
            if hash(x, 5) % 5 == 1 && !(24..=46).contains(&x) {
                self.rect(x, FLOOR, 1, 1 + hash(x, 6) % 3, "moss", -120);
            }
        }
    }
    fn fir(&mut self, x: i32, y: i32, h: i32) {
        let w = h / 27;
        self.rect(x - w / 2, y, w, h, "timber", -40);
        for k in 4..h * 4 / 5 {
            let tier = (k + x).rem_euclid(13);
            let span = (k * (15 + tier) / 100 + hash(x, k) % 5).max(1);
            for i in -span..=span {
                if hash(x + i, k) > 19 + 55 * i.abs() / span {
                    let j = y + h - k - i.abs() / 2 - hash(x + i, 0) % 4;
                    self.rect(x + i, j, 1, 3, "leaves", -(12 + hash(x + i, j) / 5));
                }
            }
        }
    }
    fn pillar(&mut self, x: i32, h: i32) {
        for j in 0..h {
            let w = match j {
                0..=3 => 11,
                4..=6 => 9,
                7..=8 => 8,
                _ if h > 36 && h - j <= 3 => 11,
                _ if h > 36 && h - j <= 6 => 9,
                _ => 7,
            };
            for i in -w..=w {
                if h <= 36 && j >= h - 3 + hash(x + i / 3, 0) % 5 {
                    continue;
                }
                let shadow = if i.abs() == w || j % 10 == 0 {
                    48
                } else if j == 3 || j == 6 || j == 8 || j == h - 1 || j == h - 4 {
                    205
                } else {
                    143 - 5 * i + wave(i, 0.66, 30.) + hash(x + i, j) % 34
                };
                self.dot(x + i, FLOOR + j, "stone", -shadow);
            }
        }
    }
    fn ruin(&mut self) {
        self.pillar(2, 22);
        self.pillar(105, 56);
        self.pillar(157, 41);
        // Remnant of a ribbed stone arch, broken just beyond the keystone.
        for x in 94..=145 {
            let u = x - 131;
            let crown = (1369. - (u * u) as f32).max(0.).sqrt() as i32;
            for j in 0..=crown {
                let r = (((u * u + j * j) as f32).sqrt() + 0.5) as i32;
                if r < 24 || x + j / 4 > 147 + hash(x, j / 4) % 4 {
                    continue;
                }
                let a = (j as f32).atan2(u as f32);
                let edge = (a * 5.8).fract() < 0.09;
                let s = if edge || matches!(r, 24 | 27 | 35) {
                    39
                } else if matches!(r, 25 | 28 | 36) {
                    194
                } else {
                    106 + hash(x, j) % 38
                };
                self.dot(x, FLOOR + 56 + j, "stone", -s);
            }
            if hash(x, 43) < 82 {
                let length = hash(x, 65) % 24;
                for j in 0..length {
                    self.rect(
                        x + wave(j, 4., 2.),
                        FLOOR + 56 + crown + 1 - j,
                        1 + hash(x, j) % 3,
                        2,
                        "moss",
                        -99,
                    );
                }
            }
        }
        for (x, h) in [(10, 7), (89, 6), (114, 11), (129, 14), (140, 8)] {
            for i in -6i32..=6 {
                let top = h - i.abs() / 2 + hash(x + i / 3, h) % 3;
                self.rect(x + i, FLOOR, 1, top, "slate", -90 - hash(x, i) % 51);
                self.dot(x + i, FLOOR + top, "moss", -173);
            }
        }
    }
}

#[derive(Resource)]
struct Before {
    zoom: f32,
    moonlight: f32,
    minutes: f32,
}
#[derive(Component)]
struct HiddenHud(Visibility);
#[derive(Component)]
struct GladeProp;

pub(super) fn leave(world: &mut World, at: Vec2) {
    let mut q = world.query_filtered::<Entity, Or<(
        With<crate::craft::Station>,
        With<GladeProp>,
        With<super::Root>,
    )>>();
    for entity in q.iter(world).collect::<Vec<_>>() {
        world.despawn(entity);
    }
    let mut q = world.query::<(Entity, &HiddenHud)>();
    for (e, v) in q.iter(world).map(|(e, h)| (e, h.0)).collect::<Vec<_>>() {
        world.entity_mut(e).remove::<HiddenHud>().insert(v);
    }
    world.resource_mut::<crate::creatures::StableIds>().0 = 0;
    let before = world.remove_resource::<Before>().unwrap();
    world.resource_mut::<Zoom>().0 = before.zoom;
    let mut lights = world.resource_mut::<LightSettings>();
    lights.moonlight = before.moonlight;
    lights.day_minutes = before.minutes;
    world.insert_resource(Daylight::default());
    world.resource_mut::<crate::camera::FreeCamera>().0 = false;
    for (mut tf, mut global) in world
        .query_filtered::<(&mut Transform, &mut GlobalTransform), With<MainCamera>>()
        .iter_mut(world)
    {
        tf.translation = at.extend(tf.translation.z);
        *global = GlobalTransform::from(*tf);
    }
}

fn active(title: Res<super::Title>) -> bool {
    title.up
}
pub fn install(app: &mut App) {
    app.add_systems(Startup, setup)
        .add_systems(
            Update,
            // (Each asks as it's about to run. Asked for both at once, the
            // glade could be left between the asking and `frame`, which
            // then took the camera back to it, away from the world.)
            (
                frame.after(crate::camera::apply_zoom).run_if(active),
                furniture.run_if(active),
            ),
        )
        .add_systems(
            PostUpdate,
            hide_hud
                .run_if(active)
                .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
        );
}
fn setup(
    mut commands: Commands,
    zoom: Res<Zoom>,
    mut camera: ResMut<crate::camera::FreeCamera>,
    mut day: ResMut<Daylight>,
    mut light: ResMut<LightSettings>,
) {
    commands.insert_resource(Before {
        zoom: zoom.0,
        moonlight: light.moonlight,
        minutes: light.day_minutes,
    });
    camera.0 = true;
    day.skipped = 26.55 - light.start_hour;
    // Hold the full moon in place while allowing fire and clouds to animate.
    light.day_minutes = f32::INFINITY;
    light.moonlight = 1.8;
}
fn frame(
    mut camera: Single<(&mut Transform, &mut ChunkLoader, &mut Projection), With<MainCamera>>,
    mut zoom: ResMut<Zoom>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    time: Res<Time>,
    settings: Res<crate::settings::Settings>,
) {
    let size = if crate::camera::offscreen() {
        Vec2::new(1512., 917.)
    } else {
        Vec2::new(window.width(), window.height())
    };
    let scale = (size.x / 308.).min(size.y / 168.).max(0.25);
    let (tf, loader, proj) = &mut *camera;
    zoom.0 = scale;
    if let Projection::Orthographic(o) = &mut **proj {
        o.scale = 1. / scale;
    }
    loader.half_extent = size / (scale * 2.);
    tf.translation.x = CX as f32
        + if settings.title_motion {
            (time.elapsed_secs() * 0.084).sin() * 1.7
        } else {
            0.
        };
    tf.translation.y = CY as f32;
}
fn furniture(
    mut commands: Commands,
    craft: Option<Res<crate::craft::Crafting>>,
    mut ready: Local<bool>,
    sim: Res<crate::world::SimWorld>,
) {
    if *ready {
        return;
    }
    let Some(craft) = craft else { return };
    let base = Vec2::new(CX as f32, (CY + FLOOR) as f32);
    if !sim.world.is_solid(CellPos::new(CX + FIRE, CY + FLOOR - 1)) {
        return;
    }
    if let Some(kind) = craft.station("campfire") {
        craft.spawn(&mut commands, kind, base + Vec2::X * FIRE as f32, false);
    }
    // A cold grazing light on the exposed masonry above the hearth.
    commands.spawn((
        GladeProp,
        crate::light::LightSource {
            color: [0.37, 0.53, 0.82],
            flicker: 0.,
        },
        Transform::from_translation((base + Vec2::new(94., 82.)).extend(0.)),
    ));
    // A display actor with the default clothes and backpack. No player
    // controls, camera target, saving or movement simulation.
    crate::creatures::def::spawn_creature(
        &mut commands,
        "player",
        base + Vec2::X * TRAVELLER as f32,
        |e| {
            e.insert(GladeProp);
            e.remove::<crate::creatures::MoveStats>();
            e.remove::<crate::creatures::player::KeyboardBrain>();
            if let Some(mut k) = e.get_mut::<crate::creatures::Kinematics>() {
                k.loco.facing = 1.;
            }
            if let Some(mut a) = e.get_mut::<crate::creatures::body::animation::Animator>() {
                a.by_fire = Some(("fireside", 1.));
            }
        },
    );
    *ready = true;
}
fn hide_hud(
    mut commands: Commands,
    mut ui: Query<
        (
            Entity,
            &mut Visibility,
            Option<&GlobalZIndex>,
            Has<HiddenHud>,
        ),
        (
            With<Node>,
            Without<ChildOf>,
            Without<super::Root>,
            Without<super::journey::Curtain>,
        ),
    >,
) {
    for (e, mut v, z, was) in &mut ui {
        if z.is_none_or(|z| z.0 < 999) && *v != Visibility::Hidden {
            if !was {
                commands.entity(e).insert(HiddenHud(*v));
            }
            *v = Visibility::Hidden;
        }
    }
}
