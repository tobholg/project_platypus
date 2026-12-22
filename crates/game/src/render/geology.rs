//! Natural wall finishes. Coordinates are absolute cells, including for
//! newly exposed rock. Only the small highlights and cut lips need relighting.
use super::relief::grain;
use platypus_backdrop::{depths::fracture, noise1, noise2};

#[derive(Clone, Copy)]
struct Finish {
    tint: [f32; 3],
    value: f32,
    gloss: f32,
}

impl Finish {
    fn blend(self, other: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self {
            tint: [0, 1, 2].map(|i| mix(self.tint[i], other.tint[i])),
            value: mix(self.value, other.value),
            gloss: mix(self.gloss, other.gloss),
        }
    }
}

// Break long beds with cross joints. The bedding changes slope across a
// formation, but never follows the player or a chunk boundary.
fn beds(x: f32, y: f32, s: u64, slate: bool) -> Finish {
    let dip = if slate { 0.49 } else { 0.095 };
    // A slipped joint can interrupt several beds, while a lens only
    // swells one. Avoid equally spaced courses that read as masonry.
    let slip = noise2((x - y * 0.48) / 54.0, y / 164.0, s ^ 85);
    let lens = noise2(x / 45.0, y / 22.0, s ^ 37);
    let v = y
        + x * dip
        + 19.0 * noise2(x / 106.0, y / 80.0, s)
        + 8.0 * lens
        + if slip > 0.57 { 6.0 } else { 0.0 };
    let chip = noise2(x / 7.0, y / 4.0, s ^ 24);
    let lamina = v + (chip - 0.5) * 1.8;
    let bed = noise1(lamina / if slate { 4.8 } else { 9.7 }, s ^ 13);
    let plane = fracture(
        x as i32,
        (lamina * if slate { 2.85 } else { 1.7 } + x * 0.28) as i32,
        34.0,
        s ^ 51,
    );
    let value = if (slip - 0.57).abs() < 0.011 {
        0.41 + chip * 0.18
    } else if bed < 0.24 {
        plane * 0.74
    } else if bed < 0.32 && chip > 0.32 {
        plane * 1.2
    } else {
        plane * (0.88 + 0.24 * bed)
    };
    Finish {
        tint: if slate {
            [0.94, 1.05, 1.18]
        } else {
            [1.13, 0.96, 0.78]
        },
        value,
        gloss: if slate && value > 1.0 { 21.0 } else { 0.0 },
    }
}

fn columns(x: f32, y: f32, s: u64) -> Finish {
    // Tapered basalt prisms with offset breaks and narrow sunken joints.
    let chip = noise2(x / 6.0, y / 10.0, s ^ 61);
    let u = x
        + y * 0.085
        + 18.0 * noise2(x / 53.0, y / 103.0, s)
        + 1.6 * chip
        + 4.0 * noise2(x / 30.0, y / 41.0, s ^ 29);
    let id = (u / 18.0).floor();
    let shift = noise1(id, s ^ 21);
    let side = u.rem_euclid(18.0);
    let joint = (y + x * 0.26 + shift * 110.0 + 3.0 * chip).rem_euclid(48.0 + 27.0 * shift);
    let value = if side < 1.4 || joint < 1.2 {
        0.43
    } else if side < 3.0 || joint < 2.2 {
        1.35
    } else if side > 10.0 + shift * 4.0 {
        0.64 + chip * 0.18
    } else {
        1.0 + 0.27 * shift
    };
    Finish {
        tint: [1.05, 1.04, 1.18],
        value,
        gloss: if value > 1.3 { 18.0 } else { 0.0 },
    }
}

fn stone(x: f32, y: f32, depth: i32, s: u64) -> Finish {
    let broad = noise2(x / 420.0, y / 265.0, s ^ 71);
    let field = broad + (noise2(x / 72.0, y / 57.0, s ^ 9) - 0.5) * 0.15;
    let slabs = || {
        let value = fracture(x as i32, y as i32, 43.0, s);
        Finish {
            tint: [0.84, 0.97, 1.13],
            value,
            gloss: 0.0,
        }
    };
    let lime = || {
        // Rounded solution pockets, with pale calcite gathering on the lip.
        let a = noise2(x / 34.0, y / 22.0, s) + noise2(x / 11.0, y / 18.0, s ^ 3) * 0.30;
        let value = if a < 0.39 {
            0.52
        } else if a < 0.44 {
            1.19
        } else if a < 0.60 {
            0.85
        } else {
            0.97 + (a - 0.65) * 0.19
        };
        Finish {
            tint: [1.09, 1.10, 0.96],
            value,
            gloss: 0.0,
        }
    };
    let sediment = || beds(x, y, s, false);
    let mut f = if field < 0.30 {
        lime()
    } else if field < 0.39 {
        lime().blend(slabs(), (field - 0.30) / 0.09)
    } else if field < 0.57 {
        slabs()
    } else if field < 0.66 {
        slabs().blend(sediment(), (field - 0.57) / 0.09)
    } else {
        sediment()
    };
    // Packed soil near the surface, grading into the local formation.
    if depth < 180 {
        let packed = earth(x, y, s);
        f = packed.blend(f, ((depth as f32 - 58.0) / 122.0).clamp(0.0, 1.0));
    }
    // Thin crushed seams dip across several different beds.
    let split = (noise2((x + y * 0.32) / 163.0, y / 365.0, s ^ 103) - 0.47).abs();
    if split < 0.065 {
        let chips = fracture(x as i32, y as i32, 10.0, s ^ 411);
        let v = if split < 0.009 { 0.25 } else { chips * 0.82 };
        f.value += (v - f.value) * (1.0 - split / 0.065);
    }
    // Seepage stains large patches. Only a few narrow rivulets catch light.
    let damp = noise2(x / 180.0, y / 132.0, s ^ 52);
    if damp > 0.57 {
        let run = noise2(x / 5.0, y / 61.0, s ^ 5);
        let wet = ((damp - 0.57) * 3.7).min(1.0);
        f.value *= 1.0 - wet * (0.1 + run * 0.36);
        f.tint[2] += 0.11 * wet;
        if run > 0.73 {
            f.gloss = 58.0 * wet * ((run - 0.73) * 6.0).min(1.0);
        }
    }
    f
}

fn earth(x: f32, y: f32, s: u64) -> Finish {
    let v = y + 8.0 * noise2(x / 53.0, y / 29.0, s ^ 55);
    let pebble = noise2(x / 8.0, v / 5.0, s ^ 33);
    let clay = noise2(x / 48.0, v / 7.0, s ^ 63);
    let value = if pebble > 0.79 {
        1.12
    } else if pebble > 0.73 {
        0.51
    } else {
        0.69 + 0.32 * clay
    };
    Finish {
        tint: [1.13, 0.87, 0.69],
        value,
        gloss: 0.0,
    }
}

/// Apply a finish to an already shaded material. Return the strength of
/// any reflection, leaving transparency and the simulation untouched.
pub(super) fn wall(
    rgb: &mut [u8; 4],
    material: &str,
    x: i32,
    y: i32,
    depth: i32,
    seed: u64,
) -> Option<u8> {
    let s = seed ^ 0x37ac;
    let (u, v) = (x as f32, -(y as f32));
    let f = match material {
        "stone" => stone(u, v, depth, s),
        "sandstone" => beds(u, v, s, false),
        "slate" => beds(u, v, s, true),
        "basalt" => columns(u, v, s),
        "dirt" => earth(u, v, s),
        "obsidian" => {
            let face = fracture(x, -y, 23.0, s);
            Finish {
                tint: [1.14, 1.21, 1.05],
                value: 0.54 + 0.56 * face,
                gloss: if face > 1.09 { 57.0 } else { 0.0 },
            }
        }
        _ => return None,
    };
    let grit = 0.96 + grain(x, y) as f32 / 3100.0;
    for (c, tint) in rgb[..3].iter_mut().zip(f.tint) {
        *c = (*c as f32 * tint * f.value * grit) as u8;
    }
    Some(f.gloss as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geology_is_anchored_and_keeps_the_wall_mask() {
        let sample = |name, x, y, seed| {
            let mut rgba = [58, 58, 62, 191];
            let gloss = wall(&mut rgba, name, x, y, 1000, seed);
            assert_eq!(rgba[3], 191);
            (rgba, gloss)
        };
        assert_eq!(sample("ashlar", -91, 72, 1), ([58, 58, 62, 191], None));
        let strip = |m, s| {
            (-128..128)
                .map(|x| sample(m, x, 318, s))
                .collect::<Vec<_>>()
        };
        let stone = strip("stone", 1);
        for m in ["basalt", "sandstone", "obsidian", "slate", "dirt"] {
            let rock = strip(m, 1);
            assert_ne!(stone, rock);
            assert!(rock.iter().all(|(_, gloss)| gloss.is_some()));
        }
        assert_eq!(strip("stone", 1), stone);
        assert_ne!(strip("stone", 2), stone);
    }
}
