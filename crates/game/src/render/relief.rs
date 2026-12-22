//! Small bevels on the building materials. Keep the silhouette on the
//! cell grid even when a single lighting texel covers several cells.
//! Shade the chunk itself so a player standing in front occludes the rim.
use super::{CellPos, N, px};
use crate::light::SurfaceLight;
use platypus_sim::{Chunk, Kind, World};

enum Profile {
    Board,
    Timber,
    Rock { ore: bool },
    Wall { lip: bool, gloss: u8 },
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
    pub fn wall(x: usize, y: usize, lip: bool, gloss: u8) -> Self {
        Self { x: x as u8, y: y as u8, profile: Profile::Wall { lip, gloss } }
    }

    pub fn new(x: usize, y: usize, back: bool, material: &str, exposed: impl Fn() -> bool) -> Option<Self> {
        let profile = match (back, material) {
            (false, "platform" | "planks") => Profile::Board,
            (true, "timber") => Profile::Timber,
            (false, "stone" | "slate" | "basalt" | "sandstone") if exposed() => Profile::Rock { ore: false },
            (false, m) if m.ends_with("_ore") && exposed() => Profile::Rock { ore: true },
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
        let mut scatter = 0.0_f32;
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
            Profile::Timber => {
                // A squared beam with a worn arris. Read the silhouette so
                // a diagonal brace catches the same light as an upright.
                let here = back(0, 0);
                let mut edge = 0.0_f32;
                for (dx, dy) in [(0, 1), (-1, 0), (1, 0), (0, -1)] {
                    if back(dx, dy) != here {
                        edge = edge.max(sample(dx * 13, dy * 13) * if dy < 0 { 0.38 } else { 1.0 });
                    }
                }
                let wear = grain(p.x, p.y) as f32 / 255.0;
                (1.18, edge * (47.0 + 44.0 * wear))
            }
            Profile::Wall { lip, gloss } => {
                let mut diffuse = 1.0;
                let mut catch = 0.0_f32;
                if lip {
                    let mut bevel = false;
                    for (dx, dy) in [(0, 1), (-1, 0), (1, 0), (0, -1)] {
                        if back(dx, dy) == Some(platypus_sim::MaterialId::AIR) {
                            diffuse = 0.55;
                            scatter = scatter.max(if dy < 0 { 0.045 } else { 0.13 });
                            catch = catch.max(sample(dx * 10, dy * 10) * if dy < 0 { 0.25 } else { 0.7 });
                        } else if back(dx * 2, dy * 2) == Some(platypus_sim::MaterialId::AIR) {
                            bevel = true;
                        }
                    }
                    if bevel && diffuse == 1.0 {
                        diffuse = 1.12;
                        scatter = 0.036;
                        catch = sample(0, 6) * 0.40;
                    }
                }
                let glint = if gloss == 0 { 0.0 } else {
                    let side = if grain(p.x / 3, p.y / 9) < 130 { 1 } else { -1 };
                    (sample(side * 12, 7) - 0.38 * sample(-side * 12, -7)).max(0.0) * gloss as f32
                };
                (diffuse, catch * (22.0 + grain(p.x, p.y) as f32 * 0.086) + glint)
            }
            Profile::Rock { ore } => {
                let mut catch = 0.0_f32;
                let mut wet = false;
                for (dx, dy) in [(0, 1), (-1, 0), (1, 0), (0, -1)] {
                    let neighbour = match local(dx, dy) {
                        Some(j) => chunk.cells()[j],
                        None => match world.get(p.offset(dx, dy)) {
                            Some(c) => c,
                            None => continue,
                        },
                    };
                    if !neighbour.is_air() {
                        let mats = world.materials();
                        match mats.phys(neighbour.material).kind {
                            Kind::Gas | Kind::Plant | Kind::Fire => (),
                            Kind::Liquid if mats.def(neighbour.material).coats.as_deref() == Some("wet") => wet = true,
                            _ => continue,
                        }
                    }
                    catch = catch.max(sample(dx * 8, dy * 8));
                }
                if catch == 0.0 {
                    return;
                }
                let facet = grain(p.x.div_euclid(3), p.y.div_euclid(2)) as f32 / 255.0;
                let polish = if wet { 155.0 } else if ore { 118.0 } else { 57.0 };
                (if wet { 0.74 } else { 1.0 }, polish * catch * (0.14 + facet * facet))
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
        // Mix in a trace of the actual scenery on the outer two pixels
        // only. The player, foreground and every other wall stay opaque.
        if scatter > 0.0 {
            pixels[i + 3] = (pixels[i + 3] as f32 * (1.0 - scatter * light.cave_rim(p.x, p.y))).round() as u8;
        }
        for c in &mut pixels[i..i + 3] {
            *c = (*c as f32 * diffuse + specular) as u8;
        }
    }
}

/// Short, horizontal glints in the top few cells of a pool.
pub(super) fn ripple(x: i32, depth: i32, t: f32, light: f32) -> u8 {
    let u = x as f32 * 0.24 + depth as f32 * 4.7;
    let wave = 0.5 + 0.25 * (u + t * 1.7).sin() + 0.25 * (u * 1.67 - t * 1.13).sin();
    let crest = if depth == 0 { 40.0 } else { 0.0 };
    (light * (crest + 176.0 * wave.powi(4) / (1.0 + 0.75 * depth as f32))) as u8
}

pub(super) fn grain(x: i32, y: i32) -> u8 {
    let h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77);
    ((h ^ (h >> 16)).wrapping_mul(0xc2b2_ae35) >> 24) as u8
}

/// A cool, recessed wall behind the playable terrain. Sample in world
/// coordinates so exposing more wall never changes the joints.
pub(super) fn rock_wall(rgb: &mut [u8; 4], x: i32, y: i32) {
    let face = platypus_backdrop::depths::fracture(x, -y, 32.0, 0x37ac);
    for (c, tint) in rgb[..3].iter_mut().zip([0.87, 0.98, 1.12]) {
        *c = (*c as f32 * face * tint) as u8;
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
    fn ripples_need_light_and_fade_below_the_crest() {
        for x in -64..64 {
            assert_eq!(ripple(x, 0, 1.0, 0.0), 0);
        }
        let sum = |k| (-64..64).map(|x| ripple(x, k, 1.0, 0.9) as u32).sum::<u32>();
        assert!(sum(0) > sum(1) && sum(1) > sum(4));
    }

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
