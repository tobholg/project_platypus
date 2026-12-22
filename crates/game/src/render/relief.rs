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
                // Estimate the curve from the actual width of the shaft.
                // Stop at 12 cells on each side so a wide panel flattens out.
                let extent = |dx| (1..=12).take_while(|d| back(dx * d, 0) == here).count() as f32;
                let l = extent(-1);
                let r = extent(1);
                let normal = (l - r) / (l + r + 1.0);
                // A distant window can fill the shoulder, but a light right
                // beside the stone should dominate its reflected colour.
                let incoming = |side| 0.75 * sample(18 * side, 7) + 0.25 * sample(46 * side, 14);
                column(normal, p.x, incoming(-1), incoming(1))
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

/// A rounded shaft with shallow grooves. Roll the reflection off before
/// the silhouette so the last pixel never turns into a bright outline.
fn column(normal: f32, x: i32, left: f32, right: f32) -> (f32, f32) {
    let face = (1.0 - normal * normal).max(0.0).sqrt();
    let flute = [-0.13, -0.24, 0.20, 0.13][x.rem_euclid(4) as usize];
    let side = normal + flute * face;
    let catch = |direction: f32| (0.58 * face + 0.72 * direction).clamp(0.0, 1.0);
    let incident = left * catch(-side) + right * catch(side);
    let polish = [0.55, 1.0, 0.86, 0.65][x.rem_euclid(4) as usize];
    (0.76 + 0.16 * face, 75.0 * incident * polish * (0.48 + 0.52 * face))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflection_follows_the_source_and_rolls_off_at_the_edge() {
        for x in 0..4 {
            let shine = |n, l, r| column(n, x, l, r).1;
            assert_eq!(shine(0.0, 0.0, 0.0), 0.0);
            assert!(shine(-0.6, 0.9, 0.1) > shine(0.6, 0.9, 0.1));
            assert!(shine(0.6, 0.1, 0.9) > shine(-0.6, 0.1, 0.9));
            assert!(shine(0.95, 0.1, 0.9) < shine(0.6, 0.1, 0.9));
            assert!(shine(-0.95, 0.9, 0.1) < shine(-0.6, 0.9, 0.1));
        }
    }
}
