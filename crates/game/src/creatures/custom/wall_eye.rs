//! Wall eyes: an elder watcher's, set in the rock about you (`watcher.rs`:
//! `eyes`). Each looks after you, and what it sees the elder sees: hide from
//! the big one and it knows where you are all the same. As it bursts into
//! its jet, or has you behind rock, those that have you swell and spit
//! shorter ones of their own, one after another (`bloodjet.rs`). Put them out (a blow or two, an arrow), dig
//! the rock from behind one, or lay a block over it; one lost, the elder
//! flinches; the last of them, it reels.
//!
//! The elder shut (blinded), they're shut; dead, they burst.

use bevy::prelude::*;
use serde::Deserialize;

use super::watcher::{Watcher, clear, solid};
use super::{CustomCreature, CustomSet};
use crate::camera::MainCamera;
use crate::canvas::{Canvas, CanvasSprites};
use crate::creatures::body::animation::Animator;
use crate::creatures::{Health, Kinematics, Team};
use crate::world::{ChunkLoader, SimWorld};

#[derive(Component, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct WallEye {
    /// Whose it is.
    #[serde(skip)]
    pub of: Option<Entity>,
    /// Where it's set, and the way out of the rock there.
    #[serde(skip)]
    pub home: Vec2,
    #[serde(skip)]
    pub out: Vec2,
    /// The way it looks; what it sees, if anything.
    #[serde(skip)]
    pub look: Vec2,
    #[serde(skip)]
    pub sees: Option<Vec2>,
    /// Which of its elder's it is; its elder's jets counted so far; how far
    /// it is through its own (s; none: not at it), and which that is.
    #[serde(skip)]
    nth: usize,
    #[serde(skip)]
    cross: u32,
    #[serde(skip)]
    spits: Option<f32>,
    #[serde(skip)]
    jet: u32,
    #[serde(skip)]
    age: f32,
    #[serde(skip)]
    shut: bool,
}

impl WallEye {
    /// One of `of`'s (its `nth`), set at `home`, the rock's way out there
    /// `out`, its elder's jets so far `cross`.
    pub fn new(of: Entity, home: Vec2, out: Vec2, nth: usize, cross: u32) -> Self {
        WallEye { of: Some(of), home, out, look: out, nth, cross, ..default() }
    }

    /// How swollen it is (0..1), to spit.
    fn full(&self) -> f32 {
        self.spits.map_or(0.0, |t| if t < 0.0 { 0.0 } else if t < SWELLS { t / SWELLS } else { 1.0 - (t - SWELLS) / SPITS })
    }
}

const DT: f32 = (1.0 / crate::world::TICK_HZ) as f32;
/// It opens this long after it's set; sees this far; turns this fast after
/// you (rad/s).
const OPENS: f32 = 0.6;
const SEES: f32 = 170.0;
const TURNS: f32 = 3.0;
/// Its jet: each waits this long after the one before it; swells this long
/// (its look set for the last of it), spits this long, this fast (cells/s),
/// this thick; its look then only follows you this fast.
const APART: f32 = 0.5;
const SWELLS: f32 = 0.75;
const SET: f32 = 0.25;
const SPITS: f32 = 0.6;
const PACE: f32 = 290.0;
const WIDE: f32 = 1.7;
const DRAGS: f32 = 0.35;
/// Its middle this far out of the rock.
pub const OUT: f32 = 4.0;

impl CustomCreature for WallEye {
    const NAME: &'static str = "wall_eye";

    fn build(app: &mut App) {
        app.init_resource::<WallEyeCanvas>().add_systems(FixedUpdate, look.in_set(CustomSet::Think).before(super::watcher::think)).add_systems(Update, draw);
    }
}

#[allow(clippy::type_complexity)]
fn look(sim: Res<SimWorld>, mut q: Query<(Entity, &mut WallEye, &mut Kinematics, &mut Health, &mut Animator)>, elders: Query<&Watcher>, hunted: Query<(&Kinematics, &Team), Without<WallEye>>, mut jets: ResMut<super::bloodjet::Jets>, mut sounds: MessageWriter<crate::sound::PlaySound>) {
    for (e, mut w, mut k, mut h, mut anim) in &mut q {
        // (Its elder gone, or the rock behind it: it's done.)
        let elder = w.of.and_then(|e| elders.get(e).ok());
        let held = (0..4).any(|d| solid(&sim, w.home - w.out * (OUT + d as f32)));
        let (Some(elder), true) = (elder, held) else {
            h.hp = 0.0;
            continue;
        };
        w.age += DT;
        (k.body.pos, k.body.vel) = (w.home, Vec2::ZERO);
        w.shut = elder.sightless() || w.age < OPENS;
        let at = w.home;
        let near = hunted.iter().filter(|(tk, t)| t.hunted() && tk.body.pos.distance(at) < SEES).min_by(|a, b| a.1.off(a.0.body.pos.distance(at)).total_cmp(&b.1.off(b.0.body.pos.distance(at)))).map(|(tk, _)| tk.body.pos);
        w.sees = near.filter(|p| !w.shut && clear(&sim, at + w.out * 2.0, *p));
        // Its elder's jet: its own, in its turn, if it has them.
        let (cross, hurts) = elder.crossfire();
        if cross != w.cross {
            w.cross = cross;
            w.spits = w.sees.map(|_| -0.2 - APART * w.nth as f32);
        }
        if w.shut {
            w.spits = None;
        }
        let turns = match w.spits {
            Some(t) if t > SWELLS - SET => DRAGS,
            _ => TURNS,
        };
        if let Some(p) = near.filter(|_| !w.shut) {
            let by = w.look.angle_to((p - at).normalize_or(w.look)).clamp(-turns * DT, turns * DT);
            w.look = Vec2::from_angle(by).rotate(w.look).normalize_or(w.out);
        }
        if let Some(t) = w.spits {
            if t < 0.0 && t + DT >= 0.0 {
                sounds.write(crate::sound::PlaySound::at("eye_swells", at).pitch(1.6).volume(0.8));
            }
            if t < SWELLS && t + DT >= SWELLS {
                sounds.write(crate::sound::PlaySound::at("blood_jet", at).pitch(1.4).volume(0.9));
                w.jet = jets.open();
            }
            if t >= SWELLS {
                // (Lobbed a little, for its fall.)
                let far = near.map_or(100.0, |p| p.distance(at));
                let up = super::bloodjet::drops(far / PACE) / far.max(1.0);
                let buck = (w.age * 31.0).sin() * 0.04;
                let way = Vec2::from_angle(buck).rotate((w.look + Vec2::Y * up).normalize_or(w.out));
                jets.spurt(e, w.jet, at + way * 4.0, way * PACE, hurts * DT, WIDE);
            }
            w.spits = (t + DT < SWELLS + SPITS).then_some(t + DT);
        }
        let clip = if w.shut { "shut" } else { "idle" };
        if anim.force.as_deref() != Some(clip) {
            anim.play(clip);
        }
    }
}

/// Its iris (its picture's its white and its lids), over the dark: you can
/// find them.
#[derive(Resource)]
pub struct WallEyeCanvas(Canvas);

impl Default for WallEyeCanvas {
    fn default() -> Self {
        WallEyeCanvas(Canvas::new("Wall eyes", 15.5))
    }
}

fn draw(mut commands: Commands, mut canvas: ResMut<WallEyeCanvas>, mut images: ResMut<Assets<Image>>, camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>, q: Query<&WallEye>, mut sprites: CanvasSprites) {
    let Ok((cam, loader)) = camera.single() else { return };
    let any = q.iter().any(|w| !w.shut);
    let Some(mut px) = canvas.0.frame(&mut commands, &mut images, &mut sprites, cam.translation().truncate(), loader.half_extent, any) else { return };
    for w in q.iter().filter(|w| !w.shut && w.of.is_some()) {
        // (Swollen: a red bulge of it, beating.)
        let full = w.full();
        if full > 0.0 {
            let r = 4.0 + 2.6 * full + 0.4 * (w.age * 26.0).sin();
            let n = r.ceil() as i32;
            for y in -n..=n {
                for x in -n..=n {
                    let u = Vec2::new(x as f32, y as f32).length() / r;
                    if u > 1.0 {
                        continue;
                    }
                    let p = (w.home + Vec2::new(x as f32, y as f32)).floor().as_ivec2();
                    let col = if u > 0.82 { [92, 10, 18] } else { [214, (90.0 * (1.0 - full) + 30.0) as u8, 40] };
                    px.put(p.x, p.y, [col[0], col[1], col[2], 255]);
                }
            }
        }
        let c = w.home + w.look * 1.8;
        for y in -3..=3 {
            for x in -3..=3 {
                let d = Vec2::new(x as f32, y as f32);
                let r = d.length();
                if r > 2.6 {
                    continue;
                }
                let p = (c + d).floor().as_ivec2();
                // (Bright on you, dull looking about.)
                let lit = if w.sees.is_some() { 1.0 } else { 0.6 };
                let col = if r < 1.1 { [12, 4, 8, 255] } else { [(240.0 * lit) as u8, (44.0 * lit) as u8, (62.0 * lit) as u8, 255] };
                px.put(p.x, p.y, col);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each is seen swelling before it spits, and they spit in turn.
    #[test]
    fn they_spit_one_after_another() {
        assert!(SWELLS > 0.6 && SET < SWELLS / 2.0 && APART > 0.3);
        // (Near one, its jet's outrun: a player runs about 100 cells/s.)
        assert!(DRAGS * SEES < 100.0);
        let w = |spits| WallEye { spits, ..default() }.full();
        assert!(w(None) == 0.0 && w(Some(-0.3)) == 0.0 && w(Some(SWELLS - 0.01)) > 0.9 && w(Some(SWELLS + SPITS - 0.01)) < 0.1);
    }
}
