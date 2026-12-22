//! Interior bays are drawn in local cells. Windows and trim belong to the
//! destructible back wall. Stairs and galleries use foreground platforms.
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

    /// Fold the tracery into one octant. The spokes bend back toward
    /// each petal's axis near the tip, like a pointed lancet.
    pub(super) fn rosette(&mut self, cx: i32, cy: i32, r: i32) {
        let slope = std::f32::consts::FRAC_PI_8.tan();
        let tip = r as f32 - 2.0;
        let lead = if r >= 32 { 0.94 } else { 0.65 };
        for y in -r - 4..=r + 4 {
            for x in -r - 4..=r + 4 {
                let d = ((x * x + y * y) as f32).sqrt();
                if d > r as f32 + 3.5 {
                    continue;
                }
                let (a, b) = (x.abs().max(y.abs()) as f32, x.abs().min(y.abs()) as f32);
                let (u, v) = if b <= a * slope { (a, b) } else {
                    ((a + b) * std::f32::consts::FRAC_1_SQRT_2, (a - b) * std::f32::consts::FRAC_1_SQRT_2)
                };
                let bend = ((u / tip - 0.49) / 0.51).max(0.0);
                let edge = (u - tip * bend * bend) * slope - v;
                let material = if (d - r as f32).abs() < 0.9 {
                    M::SculptedStone
                } else if d >= r as f32 {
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

    /// The front hall is one volume across both storeys. The landing
    /// wraps a tall window, with the return stair opposite the back stair.
    pub(super) fn stair_hall(&mut self, floor: i32, west_study: bool) {
        let centre = 1188;
        self.rect(1086, floor, 1284, floor + 276, M::Air, M::KeepWall);
        self.wainscot(1086, 1284, floor);
        for x in [1100, 1276] {
            self.reeded_column(x, floor, 211, 7);
        }
        self.arcade(1100, 1276, floor + 206, 58);
        self.rosette(centre, floor + 211, 39);
        for sign in [-1, 1] {
            let x = centre + sign * 24;
            self.lancet_window(x, floor + 36, 10, 100, M::CarvedStone, M::DiamondPane);
            self.spawn(centre + sign * 49, floor + 54, Spawn::Station("moth_banner"));
            self.spawn(centre + sign * 80, floor + 196, Spawn::Station(
                if sign < 0 { "lady_portrait" } else { "slashed_portrait" }));
        }
        self.spawn(1132, floor, Spawn::Station("vigil_table"));
        self.spawn(1244, floor, Spawn::Station("stone_urn"));
        // The outside landings are connected by a drop-through bridge.
        self.platform(1084, 1286, floor + 164);
        for (i, rise) in [32, 66, 100, 134].into_iter().enumerate() {
            let out = if i % 2 == 0 { 76 } else { 58 };
            let x = centre + if west_study { out } else { -out };
            self.platform(x - 20, x + 20, floor + rise);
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

    /// A two-storey council hall with a west portrait aisle, or a
    /// two-storey apothecary with a bench under the east clerestory.
    pub(super) fn keep_gallery(&mut self, floor: i32, council: bool) {
        let top = floor + 144;
        let (left, right) = if council { (2268, 2392) } else { (2498, 2628) };
        let centre = (left + right) / 2;
        let partitions: &[i32] = if council { &[2392, 2632] } else { &[2208, 2392, 2632] };
        for &x in partitions {
            self.rect(x, floor, x + 10, top - 10, M::Ashlar, M::KeepWall);
            self.citadel_door(x, floor, M::KeepWall);
        }
        let (west, east) = if council { (2058, 2392) } else { (2402, 2632) };
        self.rect_bg(west, floor, east, top - 10, M::KeepWall);
        self.wainscot(west, east, floor);
        self.rect(left, top - 10, right, top, M::Air, M::KeepWall);
        self.rect_bg(left, top, right, top + 134, M::KeepWall);
        self.platform(left, right, top - 4);
        self.rosette(centre, top + 53, 35);
        self.arcade(left + 4, right - 4, top + 78, 40);
        for x in [left + 5, right - 5] {
            self.reeded_column(x, floor, 228, 5);
        }
        for x in [2128, 2258, 2350, 2560] {
            self.lancet_window(x, floor + 32, 8, 74, M::CarvedStone, M::DiamondPane);
        }
        self.spawn(2184, floor + 34, Spawn::Station("slashed_portrait"));
        self.spawn(2154, floor + 36, Spawn::Station("royal_standard"));
        self.spawn(2136, floor, Spawn::Station("stone_urn"));
        let table = if council { 2330 } else { 2282 };
        let book = if council { 2368 } else { 2244 };
        self.spawn(table, floor, Spawn::Station("war_table"));
        self.spawn(book, floor, Spawn::Station("choir_book"));
        self.spawn(2304, floor + 34, Spawn::Station("royal_standard"));
        self.marker(book, floor + 8, super::SiteMarkerKind::Lore("citadel_chronicle"));
        self.spawn(centre, top + 130, Spawn::Hanging(super::HangingKind::Chandelier, 168));
        self.spawn(2444, floor + 36, Spawn::Station("shackles"));
        self.spawn(2448, top - 12, Spawn::Hanging(super::HangingKind::Chain, 52));
        self.spawn(2540, floor, Spawn::Station("alembic_desk"));
        self.spawn(2596, floor, Spawn::Station("folio_case"));
        // Broken return stair on the open side. The book and its landing
        // stay free for reading. The alternate way up is in the east library.
        for (i, rise) in [32, 68, 104].into_iter().enumerate() {
            let x = if i % 2 == 0 { left + 3 } else { left + 34 };
            self.platform(x, x + 42, floor + rise);
        }
        self.spawn(2568, floor, Spawn::Creature(if council { "skeleton" } else { "zombie_warlock" }));
    }

    /// The two side chapels share a silhouette but not a floor plan.
    /// One holds a high singers' loft, the other a lower landing.
    pub(super) fn choir(&mut self, seed: u64, floor: i32) {
        let hand = if hash(&[seed, 0xC401]) & 1 == 0 { 1 } else { -1 };
        self.rosette(1704, floor + 74, 51);
        self.arcade(1580, 1828, floor + 94, 66);
        for sign in [-1, 1] {
            let at = |d| 1704 + sign * d;
            // A stone foot where the fluting meets the timber walk.
            for (h, half) in [(0, 14), (2, 12), (5, 11)] {
                self.rect_bg(at(124) - half, floor + h, at(124) + half + 1, floor + h + 2, M::CarvedStone);
            }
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
            self.spawn(at(300), floor + 16, Spawn::Station("royal_standard"));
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
        assert_eq!(c.get_bg(88, 66), M::MoonGlass);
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
