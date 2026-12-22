//! The normal thrown body handles flight, bouncing and sliding. Once stopped,
//! fit the spinning picture to the cells around its last contact.

use bevy::prelude::*;
use platypus_physics::{Grid, Occupancy};

use crate::combat::Turned;

/// The centre of the 18-cell torch is three cells forward of its grip.
pub fn grip_offset(angle: f32) -> Vec2 {
    Vec2::from_angle(angle.to_radians()) * -3.0
}

#[derive(Clone, Copy)]
pub struct Landing {
    start: f32,
    turn: f32,
    /// Final grip relative to the body's feet, also valid across world wrap.
    grip: Vec2,
}

/// The small swept body can bounce while an end of the stick is already
/// touching the floor. Lift the picture just enough to keep its low end out
/// of that floor, including during the slide before the body stops.
pub fn clear_floor(grid: &impl Grid, art: &Turned, feet: Vec2, angle: f32, grip: Vec2) -> f32 {
    let mut lift = 0.0_f32;
    for cell in art.cells(angle - 90.0, 1.0) {
        let p = grip + cell;
        let mut y = (p.y + lift).floor() as i32;
        while y < feet.y.floor() as i32 {
            if matches!(grid.occupancy(p.x.floor() as i32, y), Occupancy::Solid | Occupancy::Platform) {
                lift = y as f32 + 1.5 - p.y;
            }
            y += 1;
        }
    }
    lift
}

impl Landing {
    /// Tip over, rock back a little, then stop on the exact fitted frame.
    pub fn pose(self, progress: f32, half: f32) -> (f32, Vec2) {
        let t = progress.min(1.0);
        let angle = self.start + self.turn * (1.0 - (1.0 - t).powi(2) * (t * 4.5).cos());
        let centre = self.grip - grip_offset(self.start + self.turn);
        let shift = (centre - Vec2::Y * half) * (1.0 - (1.0 - t).powi(3));
        (angle, grip_offset(angle) + shift)
    }
}

/// Find a low supported pose with minimal rotation. Use the actual pixels of
/// the turned atlas so the thicker head lifts the wick clear of flat ground.
/// A wall can force the torch to slide a few cells away from the contact.
pub fn fit(grid: &impl Grid, art: &Turned, feet: Vec2, start: f32) -> Landing {
    let mut best = f32::INFINITY;
    let mut rest = Landing { start, turn: 0.0, grip: Vec2::ZERO };
    let mut pixels = Vec::new();
    for i in 0..crate::combat::TURNS {
        let angle = Turned::angle_of(i) + 90.0;
        let dir = Vec2::from_angle(angle.to_radians());
        if dir.y.abs() > 0.94 {
            continue;
        }
        let turn = (angle - start + 180.0).rem_euclid(360.0) - 180.0;
        let penalty = turn.abs() * 0.018 + dir.y.abs();
        if penalty >= best {
            continue;
        }
        pixels.clear();
        pixels.extend(art.cells(angle - 90.0, 1.0).map(|d| d.as_ivec2()));
        for shift in [0, -2, 2, -4, 4, -6, 6, -8, 8, -10, 10] {
            let cost = penalty + (shift as f32).abs() * 0.65;
            if cost >= best {
                break;
            }
            let x = (feet.x - dir.x * 3.0).floor() as i32 + shift;
            let base = (feet.y - dir.y * 3.0).floor() as i32;
            for lift in 0..=10 {
                let score = cost + lift as f32;
                if score >= best {
                    break;
                }
                let y = base + lift;
                let blocked = |p: IVec2| match grid.occupancy(x + p.x, y + p.y) {
                    Occupancy::Solid => true,
                    Occupancy::Platform => ((y + p.y) as f32) < feet.y,
                    _ => false,
                };
                if pixels.iter().any(|&p| blocked(p)) {
                    continue;
                }
                if pixels.iter().any(|&p| blocked(p - IVec2::Y)) {
                    best = score;
                    rest = Landing { start, turn, grip: Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - feet };
                }
                break;
            }
        }
    }
    if !best.is_finite() {
        // A crevice narrower than the sprite: keep the light at the surface.
        let angle = if start.to_radians().cos() < 0.0 { 180.0 } else { 0.0 };
        rest.turn = (angle - start + 180.0).rem_euclid(360.0) - 180.0;
        rest.grip = grip_offset(angle) + Vec2::Y * 3.5;
    }
    rest
}

/// A thrown torch stays loose after settling. Cache its lower edge so a
/// mined floor or a blast can drop it without waking every torch every tick.
#[derive(Component)]
pub struct Loose {
    underside: Vec<IVec2>,
    speed: f32,
}

impl Loose {
    pub fn new(art: &Turned, dir: Vec2) -> Self {
        let mut underside: Vec<IVec2> = Vec::new();
        for cell in art.cells(dir.to_angle().to_degrees() - 90.0, 1.0) {
            let p = cell.as_ivec2();
            if let Some(bottom) = underside.iter_mut().find(|b| b.x == p.x) {
                bottom.y = bottom.y.min(p.y);
            } else {
                underside.push(p);
            }
        }
        Self { underside, speed: 0.0 }
    }

    /// Sweep every row as the grip descends. Stop on the first contact,
    /// including a one-way platform. Keep the existing flame or snuffed state.
    fn descend(&mut self, grid: &impl Grid, grip: Vec2, gravity: f32) -> f32 {
        let x = grip.x.floor() as i32;
        let speed = (self.speed + gravity * super::DT).min(600.0);
        let dy = speed * super::DT;
        let bottom = (grip.y - dy).floor() as i32;
        let top = grip.y.floor() as i32;
        for y in (bottom.min(top - 1)..top).rev() {
            if self.underside.iter().any(|p| matches!(grid.occupancy(x + p.x, y + p.y), Occupancy::Solid | Occupancy::Platform)) {
                self.speed = 0.0;
                return (grip.y - (y as f32 + 1.5)).max(0.0);
            }
        }
        self.speed = speed;
        dy
    }
}

pub fn fall(sim: Res<crate::world::SimWorld>, mut loose: Query<(Entity, &mut Loose, &mut super::PlacedLight, &mut Transform)>) {
    let grid = crate::creatures::WorldGrid(&sim.world);
    for (e, mut torch, mut placed, mut tf) in &mut loose {
        if torch.speed == 0.0 && !(sim.world.tick().wrapping_add(e.to_bits())).is_multiple_of(6) {
            continue;
        }
        let at = placed.at;
        if !sim.world.is_loaded(platypus_sim::CellPos::from_world(at.x, at.y).chunk()) {
            continue;
        }
        let dy = torch.descend(&grid, at, crate::props::GRAVITY * sim.world.gravity(at.y));
        if dy > 0.0 {
            placed.at.y -= dy;
            tf.translation.y -= dy;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::light::{Carry, torch};
    use bevy::ecs::system::RunSystemOnce;

    struct Terrain {
        slope: i32,
        wall: i32,
        platform: bool,
    }

    impl Grid for Terrain {
        fn occupancy(&self, x: i32, y: i32) -> Occupancy {
            if x >= self.wall {
                Occupancy::Solid
            } else if self.platform {
                if y == -1 { Occupancy::Platform } else { Occupancy::Empty }
            } else if y < (x * self.slope).div_euclid(3) {
                Occupancy::Solid
            } else {
                Occupancy::Empty
            }
        }
    }

    #[test]
    fn losing_support_drops_the_torch_without_skipping_a_thin_platform() {
        let grid = Terrain { slope: 0, wall: 100, platform: true };
        let mut torch = Loose { underside: vec![IVec2::new(-4, -1), IVec2::new(5, -3)], speed: 0.0 };
        let mut grip = Vec2::new(0.5, 83.5);
        for _ in 0..60 {
            grip.y -= torch.descend(&grid, grip, crate::props::GRAVITY);
        }
        assert_eq!(grip.y.floor(), 3.0);
        assert_eq!(torch.speed, 0.0);
        assert_eq!(torch.descend(&grid, grip, crate::props::GRAVITY), 0.0);
    }

    #[test]
    fn thrown_torch_lies_on_terrain_with_a_clear_wick() {
        let mut world = World::new();
        world.init_resource::<Assets<Image>>();
        world.init_resource::<Assets<TextureAtlasLayout>>();
        world.run_system_once(torch::load_off_hand).unwrap();
        let art = world.resource::<torch::OffHandArt>();
        for (slope, wall, platform) in [(0, 100, false), (0, 100, true), (1, 100, false), (-1, 100, false), (0, 2, false)] {
            let grid = Terrain { slope, wall, platform };
            for start in [15.0, 91.0, 167.0, -76.0, -420.0] {
                let rest = fit(&grid, &art.torch, Vec2::ZERO, start);
                let (angle, offset) = rest.pose(1.0, 1.25);
                let grip = offset + Vec2::Y * 1.25;
                let (_, tip) = art.look(Carry::Torch, angle).unwrap();
                let wick = (grip + tip).floor().as_ivec2();
                assert!(!grid.solid(wick.x, wick.y));
                assert!(!grid.solid(wick.x, wick.y + 1));
                let mut supported = false;
                for pixel in art.torch.cells(angle - 90.0, 1.0) {
                    let p = (grip + pixel).floor().as_ivec2();
                    assert_eq!(grid.occupancy(p.x, p.y), Occupancy::Empty);
                    supported |= grid.occupancy(p.x, p.y - 1) != Occupancy::Empty;
                }
                assert!(supported);
                let dir = Vec2::from_angle(angle.to_radians());
                if slope == 0 {
                    assert!(dir.y.abs() < 0.35, "flat ground: {angle}");
                    assert!(wick.y >= 2);
                } else {
                    assert!(dir.x * dir.y * slope as f32 > 0.0, "slope {slope}: {angle}");
                }
            }
        }
    }
}
