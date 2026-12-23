//! Lairs: cave chambers something has made its home (a spider nest). What
//! lairs there are is data (the game's `assets/data/lairs.ron`), given to
//! the generator with `TerrainGen::with_lairs`; which chambers they take is
//! decided from the seed with the rest of the plan, so every peer agrees.
//!
//! A lair lines its chamber: `lining` (cobweb) on the walls, `density` of
//! the wall's cells; threads of it hang from the roof; `litter` (guano)
//! lies heaped on its floor, `litter_density` of it. Its `keepers` stand
//! across its middle (they fall to its floor), reported by the chunk the
//! chamber's middle is in; a big one's (`spread`, and every great hollow's)
//! each on the floor or a ledge right across it, by the chunk they're in.
//! `webs` are slung wall to wall across its upper corners.

use platypus_sim::rng::hash;
use platypus_sim::{MaterialId, MaterialTable};
use serde::Deserialize;

use crate::caves::{Caves, Zone};
use crate::plan::WorldPlan;

/// One kind of lair, as written.
#[derive(Clone, Debug, Deserialize)]
pub struct LairDef {
    pub name: String,
    /// How deep under the surface its chamber is (cells, from..to).
    pub depth: (f32, f32),
    /// Underground biomes it's found in (`fungal`, `crystal`, `toxic`,
    /// `none` for plain rock); empty: any.
    #[serde(default)]
    pub zones: Vec<String>,
    /// Depth bands it's found in (`underground`, `caverns`, `deep`...: as
    /// deep as each is in this world's size); empty: any.
    #[serde(default)]
    pub bands: Vec<String>,
    /// Share of the chambers it could take that it does.
    pub chance: f32,
    /// What lines its walls, and how thickly (0..1).
    #[serde(default = "cobweb")]
    pub lining: String,
    #[serde(default = "half")]
    pub density: f32,
    /// What lies heaped on its floor (guano, under a roost), and how much
    /// of the floor (0..1).
    #[serde(default)]
    pub litter: Option<String>,
    #[serde(default)]
    pub litter_density: f32,
    /// Who lives there: (creature, how many).
    pub keepers: Vec<(String, u32)>,
    /// Only chambers at least this wide (half width, cells).
    #[serde(default = "roomy")]
    pub min_size: f32,
    /// And narrower than this (so a chasm's not given a burrow's keepers);
    /// and at least this tall (half height).
    #[serde(default = "any")]
    pub max_size: f32,
    #[serde(default)]
    pub min_tall: f32,
    /// Its keepers each on the floor or a ledge, right across it (a big
    /// room's), not in a row at its middle. Only where its floor's dry.
    #[serde(default)]
    pub spread: bool,
    /// Webs slung across its upper corners, wall to wall, this many (of its
    /// lining).
    #[serde(default)]
    pub webs: u32,
    /// One of the start valley's caverns' (and only those): on either side,
    /// the dark wood's, or the light forest's.
    #[serde(default)]
    pub start: Option<Side>,
    /// One of the underground's great hollows' (and only those:
    /// `hollows.rs`).
    #[serde(default)]
    pub great: bool,
    /// A chest on its floor.
    #[serde(default)]
    pub chest: bool,
}

/// Which side of the start valley a start lair is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Side {
    Any,
    Dark,
    Light,
}

fn cobweb() -> String {
    "cobweb".into()
}

fn half() -> f32 {
    0.5
}

fn roomy() -> f32 {
    21.0
}

fn any() -> f32 {
    f32::INFINITY
}

/// Lairs as written (`assets/data/lairs.ron`; `Some` may be left out).
pub fn parse(text: &str) -> Result<Vec<LairDef>, String> {
    ron::Options::default().with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME).from_str(text).map_err(|e| e.to_string())
}

/// A lair ready to lay out: its lining's material, its keepers by name
/// (for `Spawn`, which names creatures for good).
pub struct Lair {
    pub name: String,
    pub lining: MaterialId,
    /// What its slung webs are of.
    pub silk: MaterialId,
    pub density: f32,
    pub litter: Option<(MaterialId, f32)>,
    pub keepers: Vec<&'static str>,
    pub chest: bool,
    pub spread: bool,
    pub webs: u32,
}

/// A thread of a slung web: from here to there, sagging this much at its
/// middle, this thick (cells).
#[derive(Clone, Copy, Debug)]
pub struct Thread {
    pub a: (f32, f32),
    pub b: (f32, f32),
    pub sag: f32,
    pub thick: i32,
}

impl Thread {
    /// Where it is, this share of the way along.
    pub fn at(&self, t: f32) -> (f32, f32) {
        (self.a.0 + (self.b.0 - self.a.0) * t, self.a.1 + (self.b.1 - self.a.1) * t - self.sag * 4.0 * t * (1.0 - t))
    }
}

/// A spire of rock standing in a den in the open, for its webs to hang
/// from: its foot, how tall, how far its tip leans, how wide its foot is
/// (cells); ledges up it, one side then the other.
#[derive(Clone, Copy, Debug)]
pub struct Spire {
    pub foot: (f32, f32),
    pub tall: f32,
    pub lean: f32,
    pub wide: f32,
    pub seed: u64,
}

impl Spire {
    /// Whether it's rock there.
    pub fn at(&self, x: i32, y: i32) -> bool {
        let up = y as f32 - self.foot.1;
        if !(-30.0..self.tall).contains(&up) {
            return false;
        }
        let u = (up / self.tall).max(0.0);
        let rough = |k: i32, side: u64| (hash(&[self.seed, side, k as u64]) % 100) as f32 / 100.0;
        let off = x as f32 + 0.5 - (self.foot.0 + self.lean * u * u);
        let side = (off > 0.0) as u64;
        // (Its edge: rough, eased from one bump to the next.)
        let (k, f) = (y.div_euclid(7), y.rem_euclid(7) as f32 / 7.0);
        let bump = rough(k, side) * (1.0 - f) + rough(k + 1, side) * f;
        let mut half = self.wide * (1.0 - u).powf(0.75) + 2.2 + bump * 4.0;
        // A ledge: flat on top, tapering in under it.
        let (n, down) = ((up / 38.0).ceil(), (up / 38.0).ceil() * 38.0 - up);
        if up > 20.0 && n * 38.0 < self.tall - 18.0 && (n as i32 % 2 == 1) == (side == 1) && down < 9.0 {
            half += 15.0 - down * 1.5;
        }
        off.abs() < half
    }
}

/// How far a web's threads reach for rock from its middle, and how big its
/// wheel is at most (cells); how far off each other two webs' middles are.
const REACH: f32 = 190.0;
const WHEEL: f32 = 92.0;
const APART: f32 = 105.0;

/// The webs slung in a chamber (`(x, y, rx, ry)`), as orb weavers do it:
/// from a middle out in the open, threads to the rock round it, wherever
/// there's any in reach; a frame between those; spokes to the frame; and a
/// spiral on the spokes, wider spaced further out, torn here and there.
/// Only where the rock's on enough sides to hold one taut: a corner, a
/// cleft, under a roof, across a dip or from ledge to wall. `solid` is the
/// world as it's made. The threads, and how many webs they are.
pub fn orbs(seed: u64, chamber: usize, many: u32, (cx, cy, rx, ry): (f32, f32, f32, f32), solid: impl Fn(i32, i32) -> bool) -> (Vec<Thread>, u32) {
    use std::f32::consts::{PI, TAU};
    let roll = |w: u32, salt: u64| (hash(&[seed, 0x3EB5, chamber as u64, w as u64, salt]) % 10_000) as f32 / 10_000.0;
    const RAYS: usize = 14;
    // Middles tried, all round the chamber: each with the rock round it
    // (the way, how far).
    let mut found: Vec<(f32, (f32, f32), Vec<(f32, f32)>)> = Vec::new();
    for w in 0..many * 6 {
        let (a, r) = (TAU * (w as f32 * 0.618 + 0.3 * roll(w, 0)), 0.45 + 0.65 * roll(w, 1));
        let (x, y) = (cx + a.cos() * rx * r, cy + a.sin() * ry * r);
        let rock = |a: f32, d: f32| solid((x + a.cos() * d).floor() as i32, (y + a.sin() * d).floor() as i32);
        if rock(0.0, 0.0) || rock(0.0, 14.0) || rock(PI, 14.0) || rock(PI * 0.5, 14.0) || rock(-PI * 0.5, 14.0) {
            continue;
        }
        let turn = roll(w, 2) * TAU / RAYS as f32;
        let held: Vec<(f32, f32)> = (0..RAYS)
            .filter_map(|k| {
                let a = turn + (k as f32 + 0.5 * (roll(w, 20 + k as u64) - 0.5)) * TAU / RAYS as f32;
                let mut d = (3..).map(|n| n as f32 * 7.0).take_while(|d| *d < REACH).find(|d| rock(a, *d))?;
                while d > 8.0 && rock(a, d - 1.0) {
                    d -= 1.0;
                }
                Some((a, d + 1.0))
            })
            .collect();
        if held.len() < 4 {
            continue;
        }
        // (Its middle within them, or it'd be pulled off.)
        let gap = (0..held.len()).map(|k| (held[(k + 1) % held.len()].0 - held[k].0).rem_euclid(TAU)).fold(0.0, f32::max);
        let near = held.iter().map(|h| h.1).fold(f32::MAX, f32::min);
        if gap > PI * 0.92 || near < 20.0 {
            continue;
        }
        let mean = held.iter().map(|h| h.1).sum::<f32>() / held.len() as f32;
        // (Big ones, well held, first.)
        found.push((mean.min(120.0) + 6.0 * held.len() as f32 - 12.0 * gap, (x, y), held));
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out = Vec::new();
    let mut hung: Vec<(f32, f32)> = Vec::new();
    for (n, (_, mid, held)) in found.into_iter().enumerate() {
        if hung.len() >= many as usize {
            break;
        }
        if hung.iter().any(|m| (m.0 - mid.0).hypot(m.1 - mid.1) < APART) {
            continue;
        }
        hung.push(mid);
        orb(mid, &held, &|salt| roll(n as u32, 1000 + salt), &mut out);
    }
    (out, hung.len() as u32)
}

/// One web, from its middle, held by those (the way, how far), in order
/// round it.
fn orb(mid: (f32, f32), held: &[(f32, f32)], roll: &dyn Fn(u64) -> f32, out: &mut Vec<Thread>) {
    use std::f32::consts::TAU;
    let at = |a: f32, d: f32| (mid.0 + a.cos() * d, mid.1 + a.sin() * d);
    // The frame: a point on each holding thread, a line from each to the
    // next.
    let mean = held.iter().map(|h| h.1).sum::<f32>() / held.len() as f32;
    let frame: Vec<(f32, f32)> = held.iter().map(|&(a, d)| (a, (d * 0.86).min(mean * 1.15).min(WHEEL))).collect();
    let n = frame.len();
    for (&(a, d), &(_, f)) in held.iter().zip(&frame) {
        // (Its own spoke, on to the rock: a cable past the frame.)
        out.push(Thread { a: mid, b: at(a, f), sag: 0.0, thick: 1 });
        out.push(Thread { a: at(a, f), b: at(a, d), sag: (d - f) * 0.03, thick: 2 });
    }
    // How far out the frame is that way.
    let edge = |a: f32| -> f32 {
        let k = (0..n).find(|&k| (a - frame[k].0).rem_euclid(TAU) <= (frame[(k + 1) % n].0 - frame[k].0).rem_euclid(TAU)).unwrap_or(0);
        let ((a0, d0), (a1, d1)) = (frame[k], frame[(k + 1) % n]);
        let (wide, on) = ((a1 - a0).rem_euclid(TAU), (a - a0).rem_euclid(TAU));
        // (Where the line from one to the other crosses it.)
        d0 * d1 * wide.sin() / (d0 * on.sin() + d1 * (wide - on).sin()).max(0.01)
    };
    let mut spokes: Vec<(f32, f32)> = Vec::new();
    for k in 0..n {
        let ((a0, d0), (a1, _)) = (frame[k], frame[(k + 1) % n]);
        let wide = (a1 - a0).rem_euclid(TAU);
        out.push(Thread { a: at(a0, d0), b: at(a1, frame[(k + 1) % n].1), sag: 0.0, thick: 2 });
        spokes.push((a0, d0));
        let more = (wide / 0.33).round().max(1.0) as i32;
        for s in 1..more {
            let a = a0 + wide * (s as f32 + 0.3 * (roll(100 + (k * 16) as u64 + s as u64) - 0.5)) / more as f32;
            let d = edge(a);
            out.push(Thread { a: mid, b: at(a, d), sag: 0.0, thick: 1 });
            spokes.push((a, d));
        }
    }
    // The spiral: from spoke to spoke, a little further out each time
    // round. A wedge of it torn out, and a strand here and there.
    let torn = (roll(1) * TAU, 0.25 + 0.4 * roll(2));
    let mut salt = 5_000;
    for k in 0..spokes.len() {
        let ((a0, d0), (a1, d1)) = (spokes[k], spokes[(k + 1) % spokes.len()]);
        let (from, to) = (k as f32 / spokes.len() as f32, (k + 1) as f32 / spokes.len() as f32);
        let wide = (a1 - a0).rem_euclid(TAU);
        if wide > 1.2 {
            continue;
        }
        let (mut r, mut gap) = (7.0, 5.5);
        while r + gap < d0.min(d1) {
            salt += 1;
            let holed = (a0 - torn.0).rem_euclid(TAU) < torn.1 && r > 24.0;
            if !holed && roll(salt) > 0.06 {
                out.push(Thread { a: at(a0, r + gap * from), b: at(a1, r + gap * to), sag: 0.0, thick: 1 });
            }
            r += gap;
            gap = (gap * 1.07).min(10.0);
        }
    }
}

/// Which chamber each lair takes: `(chamber, lair)`, from the seed. The
/// start valley's caverns each take a start lair of their side (in turn
/// along it, so they differ); the rest, the others, by chance.
pub fn place(plan: &WorldPlan, caves: &Caves, defs: &[LairDef]) -> Vec<Option<u16>> {
    let starts: Vec<usize> = (0..defs.len()).filter(|&k| defs[k].start.is_some()).collect();
    let mid = plan.width / 2;
    let mut turn = [0usize; 2];
    caves
        .chambers
        .iter()
        .enumerate()
        .map(|(i, c)| {
            if c.start {
                let dark = ((c.x as i32 - mid).signum()) == plan.start.dark_side();
                let side = if dark { Side::Dark } else { Side::Light };
                let fits: Vec<usize> = starts.iter().copied().filter(|&k| matches!(defs[k].start, Some(Side::Any)) || defs[k].start == Some(side)).collect();
                if fits.is_empty() {
                    return None;
                }
                let t = &mut turn[dark as usize];
                let k = fits[(*t + (hash(&[plan.seed, 0x5A1E, dark as u64]) as usize % fits.len())) % fits.len()];
                *t += 1;
                return Some(k as u16);
            }
            // (Not in a pool's chamber, nor one the caverns' water floods to
            // its middle: no nest or roost under water.)
            // (Nor in one a ruin's built through: its halls, its cistern.)
            let built = [-0.5, 0.0, 0.5].iter().any(|f| {
                let (x, y) = ((c.x + c.rx * f) as i32, c.y as i32);
                plan.structures.glyph_at(x, y).is_some() || plan.sites.cell_at(x, y).is_some()
            });
            if c.pool.is_some() || built || plan.flooded(c.x as i32, c.y as i32) {
                return None;
            }
            let depth = plan.surface_at(c.x as i32) as f32 - c.y;
            let zone = match c.zone {
                None => "none",
                Some(Zone::Fungal) => "fungal",
                Some(Zone::Crystal) => "crystal",
                Some(Zone::Toxic) => "toxic",
            };
            defs.iter()
                .enumerate()
                .find(|(k, d)| {
                    if d.start.is_some() || d.great != c.great {
                        return false;
                    }
                    let roll = (hash(&[plan.seed, 0x1A12, i as u64, *k as u64]) % 10_000) as f32 / 10_000.0;
                    // (Its keepers on its floor: a dry one.)
                    let dry = !d.spread || !plan.flooded(c.x as i32, (c.y - c.ry) as i32);
                    (d.depth.0..d.depth.1).contains(&depth)
                        && dry
                        && (d.zones.is_empty() || d.zones.iter().any(|z| z == zone))
                        && (d.bands.is_empty() || d.bands.iter().any(|b| b == plan.band_at(c.y as i32).name()))
                        && (d.min_size..d.max_size).contains(&c.rx)
                        && c.ry >= d.min_tall
                        && roll < d.chance
                })
                .map(|(k, _)| k as u16)
        })
        .collect()
}

/// A lair's materials and names, ready (names made to last: a handful).
pub fn ready(defs: &[LairDef], mats: &MaterialTable) -> Vec<Lair> {
    defs.iter()
        .map(|d| Lair {
            name: d.name.clone(),
            lining: mats.id(&d.lining).unwrap_or_else(|| mats.expect_id("cobweb")),
            silk: mats.expect_id("web_silk"),
            density: d.density,
            litter: d.litter.as_deref().and_then(|m| mats.id(m)).map(|m| (m, d.litter_density)),
            chest: d.chest,
            spread: d.spread,
            webs: d.webs,
            keepers: d
                .keepers
                .iter()
                .flat_map(|(k, n)| {
                    let name: &'static str = Box::leak(k.clone().into_boxed_str());
                    std::iter::repeat_n(name, *n as usize)
                })
                .collect(),
        })
        .collect()
}
