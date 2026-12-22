//! Small bevels on the building materials. Keep the silhouette on the
//! cell grid even when a single lighting texel covers several cells.
//! Shade the chunk itself so a player standing in front occludes the rim.
use super::{CellPos, N, px};
use crate::light::SurfaceLight;
use platypus_sim::{Chunk, World};

enum Profile {
    Board,
    Column,
    Glass,
    Moulding,
}

pub(super) struct Face {
    x: u8,
    y: u8,
    profile: Profile,
}

impl Face {
    pub fn new(x: usize, y: usize, back: bool, material: &str) -> Option<Self> {
        let profile = match (back, material) {
            (false, "platform" | "planks") => Profile::Board,
            (true, "fluted_wall") => Profile::Column,
            (true, "moon_glass" | "diamond_pane") => Profile::Glass,
            (true, "ashlar") => Profile::Moulding,
            _ => return None,
        };
        Some(Self { x: x as u8, y: y as u8, profile })
    }

    pub fn shade(&self, pixels: &mut [u8], origin: CellPos, light: &SurfaceLight, world: &World, chunk: &Chunk) {
        let p = origin.offset(self.x as i32, self.y as i32);
        let i = px(self.x as usize, self.y as usize);
        let rgb = &mut pixels[i..i + 3];
        // Read the neighbouring cells across chunk seams too. A chipped
        // edge catches the light even if only the adjacent chunk changed.
        let local = |dx: i32, dy: i32| {
            let (u, v) = ((self.x as i32 + dx) as usize, (self.y as i32 + dy) as usize);
            (u < N && v < N).then(|| v * N + u)
        };
        let back = |dx, dy| match local(dx, dy) {
            Some(i) => Some(chunk.background()[i].material),
            None => world.get_bg(p.offset(dx, dy)).map(|c| c.material),
        };
        let sample = |dx, dy| light.value(p.x + dx, p.y + dy);
        let (diffuse, specular) = match self.profile {
            Profile::Board => {
                let open = |dy| match local(0, dy) {
                    Some(i) => chunk.cells()[i].is_air(),
                    None => world.get(p.offset(0, dy)).is_some_and(|c| c.is_air()),
                };
                if open(1) {
                    // A thin polished lip above a much darker vertical face.
                    let grain = (p.x.wrapping_mul(37) ^ (p.x >> 2)) & 15;
                    let shine = (sample(0, 7) * 0.6 + sample(0, 16) * 0.4).min(1.0);
                    (0.94, (153.0 + grain as f32 * 3.0) * shine)
                } else if open(-1) {
                    (0.46, 0.0)
                } else {
                    (0.81, 0.0)
                }
            }
            Profile::Column => {
                let here = back(0, 0);
                let left = sample(-22, 8).max(sample(-64, 18));
                let right = sample(22, 8).max(sample(64, 18));
                let facing = if back(-1, 0) != here {
                    (left, right, 1.0)
                } else if back(1, 0) != here {
                    (right, left, 1.0)
                } else if back(-2, 0) != here || back(2, 0) != here {
                    (0.0, 0.0, 0.0)
                } else {
                    // Alternate sides of a recessed vertical flute.
                    match p.x.rem_euclid(4) {
                        1 => (left, right, 0.45),
                        2 => (right, left, 0.28),
                        _ => (0.0, 0.0, 0.0),
                    }
                };
                (0.85, ridge(facing.0, facing.1) * facing.2)
            }
            Profile::Glass => {
                // Lead casts a narrow shadow into each pane. A wider soft
                // border makes even a round window out of a single material.
                let here = back(0, 0);
                let mut edge = 0;
                for d in [1, 3, 6] {
                    for (x, y) in [(d, 0), (-d, 0), (0, d), (0, -d)] {
                        if back(x, y) != here {
                            edge += 1;
                        }
                    }
                }
                (1.15 - edge as f32 * 0.071, 0.0)
            }
            Profile::Moulding => {
                let here = back(0, 0);
                let mut key = 0.0_f32;
                for (x, y) in [(0, 1), (-1, 0), (1, 0), (0, -1)] {
                    if back(x, y) != here {
                        key = key.max(sample(x * 6, y * 6) * if y < 0 { 0.47 } else { 1.0 });
                    }
                }
                (1.0, 94.0 * key)
            }
        };
        for c in rgb {
            *c = (*c as f32 * diffuse + specular) as u8;
        }
    }
}

fn ridge(facing: f32, away: f32) -> f32 {
    (facing * 140.0 + (facing - away).max(0.0) * 230.0).min(210.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_light_crossing_the_column_flips_the_highlight() {
        assert_eq!(ridge(0.0, 0.0), 0.0);
        assert!(ridge(0.68, 0.25) > 4.0 * ridge(0.25, 0.68));
    }
}
