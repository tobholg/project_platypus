//! Interior bays are drawn in local cells. Windows and trim belong to the
//! destructible back wall. The only walkable parts here are the galleries.
use super::{Canvas, SiteMat as M, Spawn, hash};

impl Canvas {
    /// A dado with a projecting rail. Interrupt it at the door recesses by
    /// passing the inside edges of each room rather than a whole storey.
    pub(super) fn wainscot(&mut self, left: i32, right: i32, floor: i32) {
        self.rect_bg(left, floor, right, floor + 24, M::OakPanel);
        self.rect_bg(left, floor + 24, right, floor + 27, M::Timber);
    }

    /// A repeatable shaft in the same fluted wall a mason can craft.
    pub(super) fn reeded_column(&mut self, x: i32, y: i32, height: i32, radius: i32) {
        self.rect_bg(x - radius, y, x + radius + 1, y + height, M::FlutedWall);
        for base in [y, y + height - 8] {
            for i in 0..8 {
                let step = if base == y { i } else { 7 - i };
                let r = radius + [5, 5, 4, 3, 2, 1, 1, 0][step as usize];
                let mat = if step == 2 || step == 6 { M::SculptedStone } else { M::CarvedStone };
                self.rect_bg(x - r, base + i, x + r + 1, base + i + 1, mat);
            }
        }
    }

    /// Eight lobes. Fold the coordinates into one octant and round the
    /// ends of each pair of spokes with an arc tangent to both spokes.
    pub(super) fn rosette(&mut self, cx: i32, cy: i32, r: i32) {
        let half = std::f32::consts::FRAC_PI_8;
        let (sin, cos) = half.sin_cos();
        let tip = r as f32 - 2.0;
        let centre = tip / (1.0 + sin);
        let radius = centre * sin;
        let lead = if r >= 32 { 0.92 } else { 0.62 };
        for y in -r - 4..=r + 4 {
            for x in -r - 4..=r + 4 {
                let d = ((x * x + y * y) as f32).sqrt();
                if d > r as f32 + 3.5 {
                    continue;
                }
                let (a, b) = (x.abs().max(y.abs()) as f32, x.abs().min(y.abs()) as f32);
                let (u, v) = (a * cos + b * sin, (b * cos - a * sin).abs());
                let edge = if u < centre * cos * cos {
                    u * sin - v * cos
                } else {
                    radius - ((u - centre).powi(2) + v * v).sqrt()
                };
                let material = if d >= r as f32 {
                    M::CarvedStone
                } else if edge.abs() < lead || d < 2.0 {
                    M::SculptedStone
                } else {
                    M::MoonGlass
                };
                self.set_bg(cx + x, cy + y, material);
            }
        }
    }

    /// Stone archivolt and springing blocks. The span can straddle a
    /// platform without creating invisible collision on the arch itself.
    pub(super) fn arcade(&mut self, left: i32, right: i32, spring: i32, rise: i32) {
        let half = (right - left) / 2;
        for dx in -half..=half {
            // Two arcs with near-vertical shoulders and a pointed crown.
            let u = dx.abs() as f32 / half as f32;
            let top = (rise as f32 * ((1.0 - u) * (1.0 + 0.36 * u)).sqrt()).round() as i32;
            let x = left + half + dx;
            self.rect_bg(x, spring + top, x + 1, spring + top + 6, M::CarvedStone);
            self.set_bg(x, spring + top - 1, M::SculptedStone);
            if dx.abs() <= 3 {
                self.rect_bg(x, spring + top - 3, x + 1, spring + top + 7, M::FlutedWall);
            }
        }
        for x in [left, right] {
            self.rect_bg(x - 12, spring - 3, x + 13, spring + 2, M::CarvedStone);
        }
    }

    // The damaged portrait belongs on the side with the spilled goblet.
    pub(super) fn supper_room(&mut self, seed: u64, floor: i32) {
        let side = if hash(&[seed, 0xD11]) & 1 == 0 { 1 } else { -1 };
        let wide = hash(&[seed, 0xD12]) & 1 == 0;
        self.wainscot(1452, 1780, floor);
        for px in [1518, 1616, 1714] {
            self.reeded_column(px, floor, 156, 6);
        }
        for sign in [-1, 1] {
            let centre = 1616 + sign * 50;
            self.arcade(centre - 49, centre + 49, floor + 103, 36);
            self.lancet_window(centre, floor + 34, 8, 82, M::CarvedStone, M::DiamondPane);
            let portrait = if sign == side { "slashed_portrait" } else { "lady_portrait" };
            self.spawn(1616 + sign * 83, floor + 32, Spawn::Station(portrait));
            let table = if sign == side { "silver_supper" } else { "vigil_table" };
            self.spawn(1616 + sign * 116, floor, Spawn::Station(table));
            self.spawn(1616 + sign * 143, floor, Spawn::Station("velvet_chair"));
            if wide {
                self.spawn(1616 + sign * 55, floor, Spawn::Station("oak_table"));
                self.spawn(1616 + sign * 81, floor, Spawn::Station("velvet_chair"));
            } else {
                self.spawn(1616 + sign * 30, floor, Spawn::Station("velvet_chair"));
            }
            // A low step into the fighting gallery, then a jump to the
            // central landing. No 68-cell standing jump from the floor.
            let step = 1616 + sign * 141;
            self.platform(step - 16, step + 16, floor + 33);
            let wing = 1616 + sign * 97;
            let reach = if sign == side { 42 } else { 54 };
            self.platform(wing - reach, wing + reach, floor + 71);
        }
        self.spawn(1616, floor + 28, Spawn::Station("moth_banner"));
        self.platform(1560, 1672, floor + 110);
    }

    /// Two reading balconies around a light well. The chest changes sides
    /// with the access stair. Keep the central attic stair clear of shelves.
    pub(super) fn reading_room(&mut self, seed: u64, floor: i32) {
        let hand = if hash(&[seed, 0xB00C]) & 1 == 0 { 1 } else { -1 };
        self.wainscot(1452, 1780, floor);
        for sign in [-1, 1] {
            let at = |d| 1616 + d * sign;
            self.spawn(at(74), floor, Spawn::Station("folio_case"));
            if sign == hand {
                self.spawn(at(110), floor, Spawn::Station("folio_case"));
                self.spawn(at(141), floor, Spawn::Station("crate"));
            } else {
                self.spawn(at(112), floor, Spawn::Station("vigil_table"));
                self.spawn(at(145), floor, Spawn::Station("velvet_chair"));
                self.spawn(at(146), floor + 30, Spawn::Station("lady_portrait"));
            }
            let x = at(90);
            self.platform(x - 56, x + 56, floor + 66);
            self.lancet_window(at(100), floor + 78, 9, 50, M::CarvedStone, M::DiamondPane);
            self.spawn(at(59), floor + 70, Spawn::Station(if sign == hand { "folio_case" } else { "stone_urn" }));
            if sign == hand {
                self.spawn(at(122), floor + 70, Spawn::Chest);
                let foot = at(43);
                self.platform(foot - 16, foot + 16, floor + 34);
            } else {
                self.spawn(at(128), floor + 70, Spawn::Station("folio_case"));
            }
        }
        self.rosette(1616, floor + 62, 24);
        self.spawn(1616, floor, Spawn::Station("choir_book"));
        self.spawn(1616 - hand * 29, floor, Spawn::Station("velvet_chair"));
    }

    /// The two side chapels share a silhouette but not a floor plan.
    /// One holds a high singers' loft, the other a lower landing.
    pub(super) fn choir(&mut self, seed: u64, floor: i32) {
        let hand = if hash(&[seed, 0xC401]) & 1 == 0 { 1 } else { -1 };
        self.rosette(1704, floor + 74, 51);
        self.arcade(1580, 1828, floor + 94, 66);
        for sign in [-1, 1] {
            let at = |d| 1704 + sign * d;
            let niche = at(180);
            self.arcade(niche - 56, niche + 56, floor + 89, 46);
            let x = at(237);
            let high = sign == hand;
            let y = floor + if high { 78 } else { 52 };
            self.platform(x - 31, x + 31, y);
            if high && sign > 0 {
                let step = at(278);
                self.platform(step - 19, step + 19, floor + 34);
            }
            self.lancet_window(at(283), floor + 64, 7, 60, M::CarvedStone, M::DiamondPane);
            self.spawn(at(216), floor, Spawn::Station("folio_case"));
            if sign > 0 {
                self.spawn(at(257), floor, Spawn::Station(if high { "brazier" } else { "stone_urn" }));
            }
            self.spawn(at(124), floor + 14, Spawn::Station("royal_standard"));
        }
        self.spawn(1784, floor, Spawn::Station("choir_book"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracery_is_symmetric_and_only_in_the_back_wall() {
        let mut c = Canvas::new(0, 0, 120, 120);
        c.rect(0, 0, 120, 120, M::Air, M::KeepWall);
        c.platform(0, 120, 55);
        let before = c.fg.clone();
        c.rosette(60, 60, 51);
        assert_eq!(c.fg, before);
        assert_eq!(c.get_bg(60, 60), M::SculptedStone);
        assert_eq!(c.get_bg(88, 70), M::MoonGlass);
        assert_eq!(c.get_bg(115, 60), M::KeepWall);
        for x in -54..=54 {
            for y in -54..=54 {
                assert_eq!(c.get_bg(60 + x, 60 + y), c.get_bg(60 - y, 60 + x));
            }
        }
    }

    #[test]
    fn seeded_reading_balconies_have_access_on_the_treasure_side() {
        let mut sides = std::collections::HashSet::new();
        for seed in 0..16 {
            let mut c = Canvas::new(80, 32, 1800, 160);
            c.reading_room(seed, 0);
            let &(x, y, _) = c.spawns.iter().find(|s| s.2 == Spawn::Chest).unwrap();
            let sign = (x - c.x0 - 1616).signum();
            assert_eq!(c.get_fg(x - c.x0, y - c.y0 - 1), M::Platform);
            assert_eq!(c.get_fg(1616 + 43 * sign, 34), M::Platform);
            assert_eq!(c.get_fg(1616 - 43 * sign, 34), M::Keep);
            sides.insert(sign);
        }
        assert_eq!(sides.len(), 2);
    }
}
