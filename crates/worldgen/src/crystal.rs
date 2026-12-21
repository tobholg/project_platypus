//! Organic faceted crystal prisms and radiating mineral bouquets.
//!
//! Used by both overworld erupted quartz outcrops (`plan.rs`) and underground
//! crystal cave geodes (`caves.rs`). Real quartz/amethyst formations grow as
//! parallel-sided hexagonal prisms terminating in asymmetric chiseled points
//! (never plain carrots/triangles), sprouting in radiating clusters from a dark
//! fractured mineral collar with recessed background depth prisms behind them.

use platypus_sim::rng::Rng;

/// What a foreground crystal cluster places at a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClusterHit {
    /// Faceted crystal cell with structural 3D shade (`0..=255`).
    Crystal(u8),
    /// Dark fractured mineral root collar anchoring the cluster into rock/ground.
    Collar,
}

/// A single natural hexagonal crystal prism.
#[derive(Clone, Copy, Debug)]
pub struct Prism {
    /// Root center (world cells, sunk slightly into host rock/ground).
    pub root: (f32, f32),
    /// Unit growth axis `(dx, dy)`.
    pub dir: (f32, f32),
    /// Total length from root to apex (cells).
    pub len: f32,
    /// Half-width of the hexagonal shaft (cells).
    pub half: f32,
    /// Normalized position along `len` where the parallel shaft meets the
    /// beveled termination crown (`0.66..0.84`).
    pub shoulder: f32,
    /// Asymmetric tip offset as a fraction of `half` (`-0.36..0.36`): one
    /// bevel facet is steeper than the other, like real quartz terminations.
    pub asym: f32,
    /// Normalized position of the central 3D hexagonal prism ridge (`-0.28..0.28`).
    pub ridge: f32,
    /// Subtle shaft taper from root to shoulder (`-0.12..0.12`).
    pub taper: f32,
    /// Optional oblique natural fracture cutting the tip off: `(t_cut, slope)`.
    pub snap: Option<(f32, f32)>,
    /// True if recessed into the background layer for 3D geode depth.
    pub back: bool,
    /// Per-prism seed salt for subtle geological growth striations.
    pub salt: u32,
}

impl Prism {
    /// Test whether `(x, y)` lies inside this hexagonal prism and return its
    /// structural 3D facet shade (`0..=255`).
    #[inline]
    pub fn sample(&self, x: f32, y: f32) -> Option<u8> {
        let rx = x - self.root.0;
        let ry = y - self.root.1;
        let along = rx * self.dir.0 + ry * self.dir.1;
        if along < 0.0 || along > self.len {
            return None;
        }
        let across = -rx * self.dir.1 + ry * self.dir.0;
        let max_w = self.half * (1.0 + self.taper.max(0.0)) + 0.5;
        if across.abs() > max_w {
            return None;
        }

        let u = along / self.len.max(1.0);
        let mut snap_edge = false;
        if let Some((cut, slope)) = self.snap {
            let max_u = cut + (across / self.half.max(1.0)) * slope;
            if u > max_u {
                return None;
            }
            if (max_u - u) * self.len < 1.6 {
                snap_edge = true;
            }
        }

        let (left_x, right_x) = if u <= self.shoulder {
            let w = self.half * (1.0 + self.taper * (u / self.shoulder.max(0.01)));
            (-w, w)
        } else {
            let t = ((u - self.shoulder) / (1.0 - self.shoulder).max(0.01)).clamp(0.0, 1.0);
            let w_sh = self.half * (1.0 + self.taper);
            let tip_x = self.asym * w_sh;
            let lx = -w_sh + (tip_x + w_sh) * t;
            let rx = w_sh + (tip_x - w_sh) * t;
            (lx, rx)
        };

        if across < left_x || across > right_x {
            return None;
        }

        let span = (right_x - left_x).max(0.5);
        // Normalized cross-section: -1.0 (left edge) .. +1.0 (right edge).
        let v = 2.0 * (across - left_x) / span - 1.0;

        // Light arrives generally from upper-left (-dir_perp or upper side), so
        // orient facet brightness consistently in world space (`light_side` flips
        // when the prism points downward so upper-left faces always catch light!).
        let perp_x = -self.dir.1;
        let perp_y = self.dir.0;
        let light_dot = perp_x * -0.75 + perp_y * 0.66;
        let lit_sign = if light_dot >= 0.0 { 1.0 } else { -1.0 };
        let lv = v * lit_sign; // +1 = lit side, -1 = shadow side

        // Internal hexagonal prism ridge sweeps cleanly from shaft into tip apex.
        let ridge_lv = if u <= self.shoulder {
            self.ridge * lit_sign
        } else {
            let t = ((u - self.shoulder) / (1.0 - self.shoulder).max(0.01)).clamp(0.0, 1.0);
            self.ridge * lit_sign * (1.0 - t)
        };

        // Four distinct hexagonal crystal planes (grazing bright bevel, main lit
        // face, cool translucent shadow face, deep mineral edge).
        let mut shade: f32 = if lv > 0.62 {
            210.0 + (lv - 0.62) * 32.0
        } else if lv >= ridge_lv {
            154.0 + ((lv - ridge_lv) / (0.62 - ridge_lv).max(0.1)) * 40.0
        } else if lv > -0.60 {
            94.0 + ((lv + 0.60) / (ridge_lv + 0.60).max(0.1)) * 32.0
        } else {
            46.0 + (lv + 1.0) * 30.0
        };

        // Crisp 1–2px internal specular ridge line running up to the chiseled tip.
        let ridge_px = (lv - ridge_lv).abs() * span * 0.5;
        if ridge_px < 1.25 {
            let k = 1.0 - ridge_px / 1.25;
            shade = shade + (248.0 - shade) * (k * 0.85);
        }

        // Outer lit rim catchlight (1px razor sheen on the lit edge).
        let lit_edge_px = if lit_sign > 0.0 { right_x - across } else { across - left_x };
        if lit_edge_px < 1.15 {
            shade += 24.0 * (1.0 - lit_edge_px / 1.15);
        }

        // Chiseled termination crown bevel & shoulder crease.
        if u > self.shoulder {
            if lv >= ridge_lv {
                shade += 32.0;
            } else {
                shade -= 12.0;
            }
            if u > 0.88 {
                shade += 24.0 * ((u - 0.88) / 0.12);
            }
        }
        if (u - self.shoulder).abs() * self.len < 1.2 && lv >= ridge_lv - 0.15 {
            shade += 22.0;
        }
        if snap_edge {
            shade += 38.0;
        }

        // Smoky dark mineral root fading into clearer, more luminous crystal tip.
        if u < 0.30 {
            let r = 1.0 - u / 0.30;
            shade -= 62.0 * r * r;
        } else {
            shade += 18.0 * ((u - 0.30) / 0.70);
        }

        // Subtle organic quartz growth striations & diagonal internal cleavage.
        let stria = (along * 0.70 + across * 0.24 + self.salt as f32).sin() * 6.5
            + (along * 0.26 - across * 0.42 + self.salt as f32 * 0.37).sin() * 4.5;
        shade += stria;

        // Recessed background prisms sit moodily darker behind the foreground cluster.
        if self.back {
            shade = shade * 0.70 - 12.0;
        }

        Some(shade.clamp(12.0, 255.0) as u8)
    }

    /// World-space AABB enclosing this prism `(min_x, min_y, max_x, max_y)`.
    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        let w = self.half * (1.0 + self.taper.max(0.0)) + 1.0;
        let tip = (self.root.0 + self.dir.0 * self.len, self.root.1 + self.dir.1 * self.len);
        let px = -self.dir.1 * w;
        let py = self.dir.0 * w;
        let corners = [
            (self.root.0 - px, self.root.1 - py),
            (self.root.0 + px, self.root.1 + py),
            (tip.0 - px, tip.1 - py),
            (tip.0 + px, tip.1 + py),
        ];
        let mut lo_x = f32::MAX;
        let mut lo_y = f32::MAX;
        let mut hi_x = f32::MIN;
        let mut hi_y = f32::MIN;
        for (cx, cy) in corners {
            lo_x = lo_x.min(cx);
            lo_y = lo_y.min(cy);
            hi_x = hi_x.max(cx);
            hi_y = hi_y.max(cy);
        }
        (lo_x, lo_y, hi_x, hi_y)
    }
}

/// A radiating bouquet of faceted crystal prisms rooted in a dark mineral collar.
#[derive(Clone, Debug)]
pub struct Cluster {
    /// Rock cell this cluster is rooted in (checked by `TerrainGen::rooted` in caves).
    pub root: (i32, i32),
    /// Mineral collar ellipse `(cx, cy, rx, ry)` anchoring the prisms into rock/ground.
    pub collar: (f32, f32, f32, f32),
    /// All prisms (foreground prisms first in visual priority order, then recessed
    /// background depth prisms).
    pub prisms: Vec<Prism>,
    /// Precomputed world-space bounding box `(min_x, min_y, max_x, max_y)` for O(1) reject.
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
    /// Seed salt for organic collar edge roughness.
    pub salt: u32,
}

impl Cluster {
    /// Build a radiating crystal bouquet sprouting from `anchor` along `axis`
    /// (unit growth direction) with `main_len` and `main_half`.
    #[allow(clippy::too_many_arguments)]
    pub fn build_bouquet(
        rng: &mut Rng,
        anchor: (f32, f32),
        root_cell: (i32, i32),
        axis: (f32, f32),
        main_len: f32,
        main_half: f32,
        collar_rx: f32,
        collar_ry: f32,
        secondary_count: usize,
        back_count: usize,
        overworld: bool,
    ) -> Self {
        fn u01(rng: &mut Rng) -> f32 {
            (rng.next_u32() % 10_000) as f32 / 10_000.0
        }
        let base_ang = axis.1.atan2(axis.0);
        let perp = (-axis.1, axis.0);
        let salt = rng.next_u32();

        let mut prisms = Vec::with_capacity(1 + secondary_count + back_count + 3);

        // 1. Dominant central hexagonal prism (sunk slightly into collar/rock).
        let main_ang = base_ang + (u01(rng) - 0.5) * 0.22;
        let main_dir = (main_ang.cos(), main_ang.sin());
        prisms.push(Prism {
            root: (anchor.0 - main_dir.0 * 3.0, anchor.1 - main_dir.1 * 3.0),
            dir: main_dir,
            len: main_len,
            half: main_half,
            shoulder: 0.70 + u01(rng) * 0.12,
            asym: (u01(rng) - 0.5) * 0.56,
            ridge: (u01(rng) - 0.5) * 0.36,
            taper: (u01(rng) - 0.5) * 0.14,
            snap: None,
            back: false,
            salt: rng.next_u32(),
        });

        // 2. Splayed flanking secondary prisms radiating left & right in alternating
        //    arcs so every cluster reads as a natural quartz bouquet.
        for k in 0..secondary_count {
            let side = if k % 2 == 0 { 1.0 } else { -1.0 };
            let spread = (0.24 + (k as f32 * 0.14) + u01(rng) * 0.22).min(0.92);
            let ang = base_ang + side * spread;
            let dir = (ang.cos(), ang.sin());
            let frac = if overworld { 0.36 + u01(rng) * 0.42 } else { 0.40 + u01(rng) * 0.38 };
            let off_lat = side * (main_half * (0.45 + u01(rng) * 0.85));
            let off_in = -2.5 - u01(rng) * 3.0;
            let snap = if u01(rng) < 0.22 {
                Some((0.58 + u01(rng) * 0.24, (u01(rng) - 0.5) * 0.32))
            } else {
                None
            };
            prisms.push(Prism {
                root: (
                    anchor.0 + perp.0 * off_lat + axis.0 * off_in,
                    anchor.1 + perp.1 * off_lat + axis.1 * off_in,
                ),
                dir,
                len: (main_len * frac).max(8.0),
                half: (main_half * (0.50 + u01(rng) * 0.32)).max(2.4),
                shoulder: 0.66 + u01(rng) * 0.16,
                asym: (u01(rng) - 0.5) * 0.62,
                ridge: (u01(rng) - 0.5) * 0.42,
                taper: (u01(rng) - 0.5) * 0.16,
                snap,
                back: false,
                salt: rng.next_u32(),
            });
        }

        // 3. Small sharp druzy crystal buds clustered tightly around the collar base.
        let buds = if overworld { 2 + (rng.next_u32() % 3) as usize } else { 1 + (rng.next_u32() % 2) as usize };
        for k in 0..buds {
            let side = if k % 2 == 0 { -1.0 } else { 1.0 };
            let ang = base_ang + side * (0.45 + u01(rng) * 0.55);
            let dir = (ang.cos(), ang.sin());
            let off_lat = side * (collar_rx * (0.35 + u01(rng) * 0.48));
            prisms.push(Prism {
                root: (
                    anchor.0 + perp.0 * off_lat - axis.0 * 1.5,
                    anchor.1 + perp.1 * off_lat - axis.1 * 1.5,
                ),
                dir,
                len: 6.5 + u01(rng) * (main_len * 0.20).min(14.0),
                half: 1.8 + u01(rng) * 1.6,
                shoulder: 0.62 + u01(rng) * 0.16,
                asym: (u01(rng) - 0.5) * 0.5,
                ridge: (u01(rng) - 0.5) * 0.3,
                taper: -0.05,
                snap: None,
                back: false,
                salt: rng.next_u32(),
            });
        }

        // 4. Recessed background depth prisms rising behind the foreground bouquet
        //    so crystal geodes & outcrops feel monumental and 3D without blocking movement!
        for k in 0..back_count {
            let side = if k % 2 == 0 { 1.0 } else { -1.0 };
            let spread = (0.12 + (k as f32 * 0.16) + u01(rng) * 0.26).min(0.85);
            let ang = base_ang + side * spread;
            let dir = (ang.cos(), ang.sin());
            let frac = 0.52 + u01(rng) * 0.44;
            let off_lat = side * (main_half * (0.55 + u01(rng) * 1.15));
            let snap = if u01(rng) < 0.28 {
                Some((0.60 + u01(rng) * 0.22, (u01(rng) - 0.5) * 0.30))
            } else {
                None
            };
            prisms.push(Prism {
                root: (
                    anchor.0 + perp.0 * off_lat - axis.0 * 3.0,
                    anchor.1 + perp.1 * off_lat - axis.1 * 3.0,
                ),
                dir,
                len: (main_len * frac).max(11.0),
                half: (main_half * (0.65 + u01(rng) * 0.38)).max(3.0),
                shoulder: 0.68 + u01(rng) * 0.14,
                asym: (u01(rng) - 0.5) * 0.58,
                ridge: (u01(rng) - 0.5) * 0.36,
                taper: (u01(rng) - 0.5) * 0.12,
                snap,
                back: true,
                salt: rng.next_u32(),
            });
        }

        let mut lo_x = anchor.0 - collar_rx - 2.0;
        let mut lo_y = anchor.1 - collar_ry - 2.0;
        let mut hi_x = anchor.0 + collar_rx + 2.0;
        let mut hi_y = anchor.1 + collar_ry + 2.0;
        for p in &prisms {
            let (px0, py0, px1, py1) = p.bounds();
            lo_x = lo_x.min(px0);
            lo_y = lo_y.min(py0);
            hi_x = hi_x.max(px1);
            hi_y = hi_y.max(py1);
        }

        Cluster {
            root: root_cell,
            collar: (anchor.0, anchor.1, collar_rx, collar_ry),
            prisms,
            min_x: lo_x,
            min_y: lo_y,
            max_x: hi_x,
            max_y: hi_y,
            salt,
        }
    }

    /// Fast AABB check before sampling prisms or collar.
    #[inline]
    pub fn contains_bbox(&self, x: f32, y: f32) -> bool {
        x >= self.min_x && x <= self.max_x && y >= self.min_y && y <= self.max_y
    }

    /// Sample foreground prisms (in priority order, dominant prism first) and
    /// the organic dark mineral root collar.
    #[inline]
    pub fn sample_fg(&self, x: f32, y: f32) -> Option<ClusterHit> {
        if !self.contains_bbox(x, y) {
            return None;
        }
        for p in &self.prisms {
            if !p.back
                && let Some(shade) = p.sample(x, y)
            {
                return Some(ClusterHit::Crystal(shade));
            }
        }
        let (cx, cy, rx, ry) = self.collar;
        if rx > 0.5 && ry > 0.5 {
            let dx = (x - cx) / rx;
            let dy = (y - cy) / ry;
            let r2 = dx * dx + dy * dy;
            if r2 <= 1.25 {
                // Organic craggy mineral collar outline.
                let ang = dy.atan2(dx);
                let rough = 0.88 + 0.18 * (ang * 3.0 + self.salt as f32).sin() + 0.10 * (ang * 7.0 - self.salt as f32 * 0.5).cos();
                if r2 <= rough * rough {
                    return Some(ClusterHit::Collar);
                }
            }
        }
        None
    }

    /// Sample recessed background crystal prisms for 3D depth layering.
    #[inline]
    pub fn sample_bg(&self, x: f32, y: f32) -> Option<u8> {
        if !self.contains_bbox(x, y) {
            return None;
        }
        for p in &self.prisms {
            if p.back
                && let Some(shade) = p.sample(x, y)
            {
                return Some(shade);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prism_is_parallel_hexagonal_shaft_with_faceted_contrast_and_chiseled_tip() {
        let p = Prism {
            root: (0.0, 0.0),
            dir: (0.0, 1.0),
            len: 50.0,
            half: 8.0,
            shoulder: 0.76,
            asym: 0.22,
            ridge: 0.10,
            taper: 0.0,
            snap: None,
            back: false,
            salt: 42,
        };
        // At 70% height (below shoulder 0.76), width is still full ~8 cells
        // (unlike a plain triangle which would be only 2.4 cells wide!).
        assert!(p.sample(-7.0, 35.0).is_some(), "parallel shaft stays full width at 70% height");
        assert!(p.sample(7.0, 35.0).is_some(), "parallel shaft stays full width on both sides");
        // Above shoulder near tip (96% height), shaft has beveled sharply inward
        // toward its asymmetric apex (across = +asym*half -> x = -1.76 when dir = +Y).
        assert!(p.sample(6.0, 48.0).is_none(), "tip tapers sharply above shoulder");
        assert!(p.sample(-1.5, 48.0).is_some(), "asymmetric chiseled apex is present");
        // Faceted contrast: lit side + ridge are markedly brighter than dark shadow edge.
        let lit = p.sample(-5.0, 30.0).unwrap();
        let shadow = p.sample(6.5, 30.0).unwrap();
        assert!(lit > shadow + 40, "faceted crystal should have crisp light-to-shadow contrast ({lit} vs {shadow})");
    }

    #[test]
    fn bouquet_bounds_cover_all_prisms_and_background_layer() {
        let mut rng = Rng::seeded(&[12345]);
        let c = Cluster::build_bouquet(&mut rng, (100.0, 100.0), (100, 96), (0.0, 1.0), 42.0, 7.0, 14.0, 8.0, 4, 3, true);
        assert!(c.prisms.iter().any(|p| !p.back), "has foreground prisms");
        assert!(c.prisms.iter().any(|p| p.back), "has recessed background prisms");
        assert!(c.sample_fg(100.0, 120.0).is_some(), "samples foreground crystal shaft");
    }
}
