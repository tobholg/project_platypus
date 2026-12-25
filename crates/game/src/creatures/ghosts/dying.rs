//! How a ghost dies: it seizes up where it is, shaking, going white, and
//! all the light round it rushes in to it and goes out; then it's torn up
//! out of itself, from the hem, in one scream, and the lights come back.
//!
//! What's particular to one happens as it tears (`Torn`): the hanged one's
//! chains fall, the drowned one's in pieces, the bride leaves her heart.

use std::f32::consts::TAU;
use std::sync::{Arc, LazyLock};

use bevy::prelude::*;

use super::DT;
use crate::camera::MainCamera;
use crate::canvas::{Canvas, CanvasSprites, Pixels};
use crate::creatures::Died;
use crate::creatures::custom::souls::{self, noise, roll};
use crate::light::LightSource;
use crate::magic::runes::Emitter;
use crate::sound::PlaySound;
use crate::vfx::Sparks;
use crate::world::{ChunkLoader, TickSet};

/// Seized this long, torn up this long (s); the bride, longer.
pub const SEIZED: f32 = 0.42;
const TORN: f32 = 0.95;
const HERS: f32 = 1.9;
/// How far off its light's drawn from; how far up it's torn (cells).
const FROM: f32 = 74.0;
const UP: f32 = 96.0;
/// The lights are put out this far round it.
const REACH: f32 = 260.0;

/// The light rushing in; the cold that's let go of.
static RUSH: LazyLock<Emitter> = LazyLock::new(|| Emitter { count: 1.0, life: (0.2, 0.26), colors: vec![(70, 104, 160), (170, 214, 244), (255, 255, 255)], speed: 300.0, spread: 0.04, gravity: 0.0, drag: 0.0, size: 1.2, jitter: 0.0, glow: true });
pub(super) static BREATH: LazyLock<Emitter> = LazyLock::new(|| Emitter { count: 1.0, life: (0.35, 0.9), colors: vec![(236, 248, 255), (160, 206, 236), (80, 112, 160)], speed: 46.0, spread: 3.14, gravity: -26.0, drag: 2.0, size: 1.2, jitter: 9.0, glow: true });
static WISPS: LazyLock<Emitter> = LazyLock::new(|| Emitter { count: 1.0, life: (0.5, 1.2), colors: vec![(240, 252, 255), (150, 204, 236), (66, 100, 156), (26, 38, 78)], speed: 120.0, spread: 0.5, gravity: -40.0, drag: 1.3, size: 1.2, jitter: 9.0, glow: true });

/// It's come apart: whose, where.
#[derive(Message, Clone, Debug)]
pub struct Torn {
    pub kind: String,
    pub at: Vec2,
}

/// One dying: its picture, a cell at a time, from its middle.
pub struct Dying {
    kind: String,
    at: Vec2,
    cells: Arc<Vec<(IVec2, [u8; 3], f32)>>,
    /// Its picture's lowest and highest cell; the way it faced.
    low: f32,
    high: f32,
    way: f32,
    t: f32,
    slow: f32,
    seed: u64,
    light: Entity,
}

impl Dying {
    /// How far it's seized up; how far it's torn (0..1 each).
    fn how(&self) -> (f32, f32) {
        let t = self.t / self.slow;
        ((t / SEIZED).min(1.0), ((t - SEIZED) / TORN).clamp(0.0, 1.0))
    }
}

/// Those dying just now.
#[derive(Resource, Default)]
pub struct Deaths(Vec<Dying>);

impl Deaths {
    /// What they do to the lights round them: where, how far round, how far
    /// out (0..1).
    pub fn put_out(&self) -> impl Iterator<Item = (Vec2, f32, f32)> + '_ {
        self.0.iter().map(|d| {
            let (seized, torn) = d.how();
            (d.at, REACH * (1.0 - torn), if torn > 0.0 { (1.0 - torn * 1.6).max(0.0) } else { seized })
        })
    }
}

#[derive(Resource)]
struct DeathCanvas(Canvas);

pub(super) fn build(app: &mut App) {
    app.init_resource::<Deaths>()
        .insert_resource(DeathCanvas(Canvas::new("Ghosts dying", 11.4)))
        .add_message::<Torn>()
        .add_systems(FixedUpdate, (begin, go).chain().after(crate::creatures::deaths).in_set(TickSet::Bodies))
        .add_systems(Update, draw.after(crate::creatures::body::animation::animate));
}

/// A creature's picture as it's seen, cell by cell from its middle: where,
/// what colour, how solid.
fn cells(d: &Died) -> Vec<(IVec2, [u8; 3], f32)> {
    let (Some((sprite, _)), Some(atlas)) = (&d.sprite, &d.def.atlas) else { return Vec::new() };
    let Some(index) = sprite.texture_atlas.as_ref().map(|a| a.index as i32) else { return Vec::new() };
    let (fw, fh) = (d.def.sprite.frame.0 as i32, d.def.sprite.frame.1 as i32);
    let columns = d.def.animations.values().next().map_or(8, |a| a.columns as i32).max(1);
    let (ox, oy) = (index % columns * fw, index / columns * fh);
    let s = d.def.scale.max(0.01);
    let (w, h) = ((fw as f32 * s / 2.0).ceil() as i32, (fh as f32 * s / 2.0).ceil() as i32);
    let mut out = Vec::new();
    for y in -h..h {
        for x in -w..w {
            let sx = ((x as f32 + 0.5) * if d.facing < 0.0 { -1.0 } else { 1.0 } / s + fw as f32 / 2.0).floor() as i32;
            let sy = (fh as f32 / 2.0 - (y as f32 + 0.5) / s).floor() as i32;
            if (0..fw).contains(&sx) && (0..fh).contains(&sy) {
                let c = atlas.get(ox + sx, oy + sy);
                if c[3] > 0 {
                    out.push((IVec2::new(x, y), [c[0], c[1], c[2]], c[3] as f32 / 255.0));
                }
            }
        }
    }
    out
}

fn begin(mut commands: Commands, mut died: MessageReader<Died>, mut deaths: ResMut<Deaths>, mut sounds: MessageWriter<PlaySound>) {
    for d in died.read().filter(|d| d.def.kind.as_deref() == Some("spirit")) {
        let cells = cells(d);
        let offset = d.sprite.as_ref().map_or(Vec2::ZERO, |(_, o)| o.truncate());
        let at = d.body.pos + offset;
        let slow = if d.kind == "ghost_bride" { HERS } else { 1.0 };
        let (low, high) = cells.iter().fold((0.0f32, 1.0f32), |(l, h), c| (l.min(c.0.y as f32), h.max(c.0.y as f32)));
        sounds.write(PlaySound::at("ghost_seize", at).pitch(1.0 / slow.sqrt()));
        let light = commands.spawn((Name::new("Ghost dying"), LightSource { color: [0.0; 3], flicker: 0.0 }, crate::light::Haze(0.3), Transform::from_translation(at.extend(0.0)))).id();
        deaths.0.push(Dying { kind: d.kind.clone(), at, cells: Arc::new(cells), low, high, way: if d.facing < 0.0 { -1.0 } else { 1.0 }, t: 0.0, slow, seed: d.lineage ^ at.x.to_bits() as u64, light });
    }
}

fn go(
    mut commands: Commands,
    mut deaths: ResMut<Deaths>,
    mut lights: Query<(&mut LightSource, &mut Transform)>,
    mut torn: MessageWriter<Torn>,
    mut flares: MessageWriter<crate::fx::Flare>,
    mut sounds: MessageWriter<PlaySound>,
    mut sparks: ResMut<Sparks>,
    mut trauma: ResMut<crate::fx::Trauma>,
) {
    deaths.0.retain_mut(|d| {
        let before = d.how();
        d.t += DT;
        let (seized, up) = d.how();
        let tick = (d.t / DT) as u64;
        if seized < 1.0 {
            // (From all round, in to it; it's there as it tears.)
            for i in 0..5 {
                let way = Vec2::from_angle(TAU * roll(d.seed ^ tick, i));
                let off = FROM * (0.55 + 0.45 * roll(d.seed ^ tick, i + 40));
                sparks.emit(&RUSH, 1, d.at + way * off, -way, Vec2::ZERO);
            }
        } else if before.0 < 1.0 {
            torn.write(Torn { kind: d.kind.clone(), at: d.at });
            flares.write(crate::fx::Flare { at: d.at, color: [0.8, 1.15, 1.6], life: 0.4 });
            sounds.write(PlaySound::at("ghost_death", d.at).pitch(if d.kind == "poltergeist" { 1.3 } else { 1.0 }));
            trauma.0 = (trauma.0 + 0.32).min(1.0);
            sparks.emit(&BREATH, 46, d.at, Vec2::Y, Vec2::ZERO);
        }
        if up > 0.0 && up < 0.6 {
            sparks.emit(&WISPS, 3, d.at + Vec2::Y * (d.low * (1.0 - up) + UP * up * 0.6), Vec2::Y, Vec2::ZERO);
        }
        if let Ok((mut l, mut tf)) = lights.get_mut(d.light) {
            let k = if up > 0.0 { 2.4 * (1.0 - up).powi(2) } else { 0.25 + 1.5 * seized * seized };
            l.color = [0.34 * k, 0.6 * k, 0.95 * k];
            tf.translation.y = d.at.y + UP * up;
        }
        let on = up < 1.0;
        if !on {
            commands.entity(d.light).despawn();
        }
        on
    });
}

fn draw(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    deaths: Res<Deaths>,
    mut canvas: ResMut<DeathCanvas>,
    mut images: ResMut<Assets<Image>>,
    camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>,
    mut sprites: CanvasSprites,
) {
    let Ok((cam, loader)) = camera.single() else { return };
    let Some(mut px) = canvas.0.frame(&mut commands, &mut images, &mut sprites, cam.translation().truncate(), loader.half_extent, !deaths.0.is_empty()) else { return };
    for d in &deaths.0 {
        one(&mut px, d, d.t + time.overstep_fraction() * DT);
    }
}

/// Burning white from what's light on it, its darks last (else it's fog).
fn white(c: [u8; 3], by: f32) -> [u8; 3] {
    let (to, by) = ([226.0, 246.0, 255.0], by.clamp(0.0, 1.0));
    let lit = c.iter().map(|&c| c as f32).fold(0.0, f32::max) / 255.0;
    let by = by * (0.12 + 0.88 * (lit * 1.5 + by * by * 0.5).min(1.0));
    std::array::from_fn(|i| (c[i] as f32 + (to[i] - c[i] as f32) * by) as u8)
}

fn one(px: &mut Pixels, d: &Dying, t: f32) {
    let mid = d.at.floor().as_ivec2();
    let (seized, up) = d.how();
    let tall = (d.high - d.low).max(1.0);
    if up <= 0.0 {
        // Rigid; and shaking, harder and harder.
        let shake = 0.6 + 2.2 * seized;
        let jerk = ((t * 34.0) as i32 % 2 * 2 - 1) as f32 * shake;
        let bob = (roll(d.seed, (t * 30.0) as u64) - 0.5) * shake;
        let off = mid + IVec2::new(jerk.round() as i32, bob.round() as i32);
        for &(p, c, a) in d.cells.iter() {
            px.over(off.x + p.x, off.y + p.y, white(c, 0.15 + 0.75 * seized * seized), a * 0.96);
        }
        return;
    }
    // Torn up out of itself: its hem goes first, each thread of it at its
    // own pace, drawn out behind.
    let pull = up.powf(1.5);
    for &(p, c, a) in d.cells.iter() {
        let high = (p.y as f32 - d.low) / tall;
        let thread = noise(p.x as f32 * 0.42 + d.seed as f32 % 53.0, 3.0);
        let left = 0.2 + 0.62 * high + 0.3 * (thread - 0.5) - up * 0.95;
        if left <= 0.0 {
            continue;
        }
        let rise = pull * UP * (0.3 + 0.75 * thread + 0.35 * high);
        let waver = (noise(p.y as f32 * 0.16 + up * 9.0, d.seed as f32 % 31.0) - 0.5) * 22.0 * pull;
        let at = mid + p + IVec2::new(waver.round() as i32, rise as i32);
        let long = 1 + (pull * 15.0 * thread) as i32;
        let a = a * (left * 3.2).min(0.95) * (1.0 - 0.45 * up);
        for i in 0..long {
            px.over(at.x, at.y - i, white(c, 0.9 - 0.5 * up - 0.03 * i as f32), a * (1.0 - i as f32 / long as f32));
        }
    }
    // And its face, over it, screaming; then only that.
    let size = (0.95 + 0.75 * up) * if d.slow > 1.0 { 1.35 } else { 1.0 };
    let alpha = (up * 9.0).min(1.0) * (1.0 - up).powf(0.8);
    let at = d.at + Vec2::new((t * 19.0).sin() * 1.6, d.high * 0.55 + UP * 0.72 * pull);
    souls::face(px, at, d.way, 0.25 * (t * 11.0).sin(), size, (up * 5.0).min(1.0), d.seed, alpha);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dying(t: f32, slow: f32) -> Dying {
        Dying { kind: String::new(), at: Vec2::ZERO, cells: default(), low: 0.0, high: 1.0, way: 1.0, t, slow, seed: 1, light: Entity::PLACEHOLDER }
    }

    /// The lights go out as it seizes, all the way, and are back by the time
    /// it's gone; hers too, slower.
    #[test]
    fn the_lights_go_out_and_come_back() {
        for slow in [1.0, HERS] {
            let out = |t: f32| Deaths(vec![dying(t * slow, slow)]).put_out().next().unwrap();
            assert!(out(0.02).2 < 0.1 && out(SEIZED).2 > 0.99);
            let (_, reach, k) = out(SEIZED + TORN);
            assert!(reach < 1.0 && k == 0.0);
        }
    }
}
