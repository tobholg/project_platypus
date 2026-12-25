//! The haunted manor: a wedding house, its doors barred from within on the
//! wedding night by the bride's father, who'd have nobody leave; then it
//! snowed. Everyone who was in it is in it still.
//!
//! One canvas, 2816 × 1536, its ground at 1024; every floor and wall on the
//! grid of blocks (8 cells), so that its doors work. From the west:
//!
//! ```text
//!  forecourt   tower   family wing    long gallery | library   | father's study
//!  mausoleum   (barred gifts, parlour  hall | ballroom | banquet | scullery, THE KITCHEN | conservatory
//!  well, coal   door)  - - servants' passages, in the walls and under the floors - -
//!  |  vault            coal, laundry         ...          wine, beer, roots, larder
//!  |                   cells, gaoler, guards, oubliette, armoury, records, cold store
//!  well ------------------ catacombs --------------- ossuary, tombs, pump room
//!  |                   drowned corridor     frozen cistern        aqueduct
//!  the groom | passage, robing room | (barred) THE CHAPEL | captain of the guard
//!                      old mine, and the caves
//! ```
//!
//! - Ways in: the broken conservatory (east), the coal hatch by the front
//!   steps, the well (which has a breach at the catacombs). The front door
//!   and the chapel's west door are barred on their east side.
//! - Her tomb: in the vault under the graveyard, all of stone nothing
//!   breaks; its key's the father's.
//! - The passages: from false walls (walk through them).
//!
//! What's to be read, and where she's glimpsed, are marks (`Page`, `Place`):
//! the game's `manor/` finds them there.
use super::{Canvas, HangingKind, Site, SiteKind, SiteMarkerKind, SiteMat as M, Spawn, Weather};

/// The ground, the servants' crawl over the ground floor's low rooms, the
/// floor above, the attics.
const GROUND: i32 = 1024;
const CRAWL: i32 = 1120;
const UPPER: i32 = 1176;
const ATTIC: i32 = 1280;
/// The passage under the hall and the ballroom.
const UNDER: i32 = 960;
/// Down from there: cellars, cells, the catacombs' two floors, the cistern,
/// the chapel, the mine.
const CELLAR: i32 = 912;
const CELLS: i32 = 808;
const BONES: i32 = 704;
const OSSUARY: i32 = 600;
const CISTERN: i32 = 456;
const CHAPEL: i32 = 256;
const MINE: i32 = 48;

/// The well's middle, and the vault (inside).
const WELL: i32 = 296;
const VAULT: (i32, i32) = (32, 144);

impl Canvas {
    /// A room, measured inside: its walls, floor and roof a block thick
    /// (shared with the room next door).
    fn chamber(&mut self, x0: i32, x1: i32, floor: i32, top: i32, paper: M) {
        self.shell(x0, x1, floor, top, M::CryptStone);
        self.rect(x0, floor, x1, top, M::Air, paper);
    }

    /// Its walls, where nothing's been hollowed out yet.
    fn shell(&mut self, x0: i32, x1: i32, floor: i32, top: i32, stone: M) {
        for y in floor - 8..top + 8 {
            for x in x0 - 8..x1 + 8 {
                if matches!(self.get_fg(x, y), M::Keep) {
                    self.set(x, y, stone, if stone == M::VaultStone { stone } else { M::StoneWall });
                }
            }
        }
    }

    /// The same underground, its roof's corners rounded in.
    fn cellar(&mut self, x0: i32, x1: i32, floor: i32, top: i32, drop: i32, wall: M) {
        self.chamber(x0, x1, floor, top, wall);
        for dy in 0..drop {
            let t = 1.0 - dy as f32 / drop as f32;
            let inset = (drop as f32 * (1.0 - (1.0 - t * t).sqrt())).round() as i32;
            for k in 0..inset {
                for x in [x0 + k, x1 - 1 - k] {
                    self.set(x, top - 1 - dy, M::CryptStone, wall);
                }
            }
        }
    }

    /// A wall you can walk through, and nobody'd know (a passage's end).
    fn false_wall(&mut self, x: i32, floor: i32) {
        self.rect_fg(x, floor, x + 8, floor + 48, M::FalseWall);
    }

    /// A stair, from its foot up to its head (walked up; passed under).
    fn flight(&mut self, foot: (i32, i32), head: (i32, i32)) {
        let steps = (head.1 - foot.1) / 4;
        let at = |s: i32| foot.0 + (head.0 - foot.0) * s / steps;
        for s in 0..steps {
            let (a, b) = (at(s).min(at(s + 1)), at(s).max(at(s + 1)));
            let y = foot.1 + 4 * s;
            for x in a..b {
                for v in y + 4..y + 56 {
                    if self.get_fg(x, v).is_solid() {
                        self.set_fg(x, v, M::Air);
                    }
                }
            }
            self.platform(a, b + 1, y);
        }
    }

    fn put(&mut self, x: i32, y: i32, what: &'static str) {
        self.spawn(x, y, Spawn::Station(what));
    }

    fn foe(&mut self, x: i32, y: i32, who: &'static str) {
        self.spawn(x, y, Spawn::Creature(who));
    }

    fn page(&mut self, x: i32, y: i32, id: &'static str) {
        self.marker(x, y, SiteMarkerKind::Page(id));
    }

    fn place(&mut self, x: i32, y: i32, name: &'static str) {
        self.marker(x, y, SiteMarkerKind::Place(name));
    }

    /// A door barred on its east side.
    fn barred(&mut self, x: i32, floor: i32, paper: M) {
        self.wooden_door(x, floor, paper);
        self.rect_fg(x, floor, x + 8, floor + 48, M::BarredDoor);
    }

    /// Snow lying on what's open to the sky.
    fn snowed(&mut self, x0: i32, x1: i32, y0: i32) {
        for x in x0..x1 {
            let Some(top) = (y0..self.h - 8).rev().find(|&y| self.get_fg(x, y) != M::Air && self.get_fg(x, y) != M::Keep) else { continue };
            if self.get_fg(x, top).is_solid() && self.get_fg(x, top) != M::BarredDoor {
                let deep = 2 + (super::hash(&[0x5F0, (x / 5) as u64]) % 3) as i32;
                self.rect_fg(x, top + 1, x + 1, top + 1 + deep, M::Snow);
            }
        }
    }
}

pub(super) fn build(seed: u64, cx: i32, surface: &dyn Fn(i32) -> i32) -> Site {
    let (w, h) = (2816, 1536);
    let ground = surface(cx);
    // (More of it east of its middle than west: the kitchen.)
    let x0 = ((cx - 1280) / 8) * 8;
    let y0 = ((ground - GROUND) / 8) * 8;
    let mut c = Canvas::new(x0, y0, w, h);

    forecourt(&mut c, seed, surface);
    ground_floor(&mut c);
    upstairs(&mut c, seed);
    roofs(&mut c);
    cellars(&mut c);
    dungeon(&mut c);
    catacombs(&mut c, seed);
    waters(&mut c, seed);
    chapel(&mut c, seed);
    mine(&mut c, seed);
    crypt(&mut c);
    passages(&mut c);

    c.weather(seed, Weather { collapse: 0.12, collapse_y0: 1400, wear: 0.36, erode: 0.32, moss: 0.10, vines: 0.03, glow_vines: false, webs: 0.34, charred: false });
    c.snowed(0, w, GROUND);
    c.finish(SiteKind::HauntedMansion, (cx, ground), 0.16, 0.30)
}

/// The dead garden: the gate, the mausoleum over the family's crypt, the
/// well, the coal hatch by the front door; and the terrace, east.
fn forecourt(c: &mut Canvas, seed: u64, surface: &dyn Fn(i32) -> i32) {
    let (w, h, y0) = (c.w, c.h, c.y0);
    c.foundation(40, 2712, GROUND, M::CryptStone, surface);
    c.rect(0, GROUND, 544, GROUND + 240, M::Air, M::Air);
    c.rect(2680, GROUND, w, GROUND + 220, M::Air, M::Air);
    c.rect(40, GROUND - 8, 552, GROUND, M::Cobblestone, M::CryptStone);
    // Out to the hills on both sides, whichever way they go.
    for (side, edge) in [(-1i32, 40), (1, 2648)] {
        let here = (surface(c.x0 + edge) - y0).clamp(GROUND - 96, GROUND + 96);
        let down = here < GROUND - 4;
        if (here - GROUND).abs() <= 4 {
            continue;
        }
        for step in 0..((here - GROUND).abs() * 2).min(180) {
            let x = edge + side * step;
            let y = GROUND + if down { -step / 2 } else { step / 2 };
            if down {
                c.rect_fg(x, (y - 10).max(8), x + 1, y, M::Cobblestone);
            }
            c.rect(x, y, x + 1, (y + 120).min(h), M::Air, M::Air);
        }
    }
    c.courtyard_fence(300, 544, GROUND, seed ^ 0x10);
    c.dead_tree(262, GROUND, 104, 1, seed ^ 0x14);
    c.dead_tree(420, GROUND, 118, -1, seed ^ 0x15);
    c.courtyard_gate(60, GROUND);
    c.eerie_statue(376, GROUND, 0, seed ^ 0x11);
    c.eerie_statue(476, GROUND, 2, seed ^ 0x13);
    for (x, high, tilt) in [(240, 22, -2), (340, 26, 3), (404, 20, -3), (440, 24, 2)] {
        c.gravestone(x, GROUND, high, tilt);
    }
    c.foe(400, GROUND, "skeleton");

    // The mausoleum: open to both sides, the path goes through it; down its
    // stair, the vault's door.
    let (a, b) = (112, 224);
    c.rect_bg(a, GROUND, b, GROUND + 76, M::StoneWall);
    for x in [a, b - 12] {
        c.rect(x, GROUND + 52, x + 12, GROUND + 76, M::CryptStone, M::CryptStone);
        c.rect_bg(x, GROUND, x + 12, GROUND + 52, M::FlutedWall);
    }
    c.rect(a - 6, GROUND + 76, b + 6, GROUND + 84, M::CarvedStone, M::CarvedStone);
    for dy in 0..26 {
        let half = (56 - dy * 2).max(2);
        c.rect((a + b) / 2 - half, GROUND + 84 + dy, (a + b) / 2 + half, GROUND + 85 + dy, M::Slate, M::Slate);
    }
    c.bg_niche(168, GROUND + 10, 14, 50, M::SculptedStone, M::Basalt);

    // The well.
    c.rect(WELL - 24, CHAPEL - 8, WELL + 24, GROUND, M::CryptStone, M::StoneWall);
    c.stair_shaft_with_headroom(WELL - 16, WELL + 16, CHAPEL, GROUND, 0, M::StoneWall);
    c.platform(WELL - 16, WELL + 16, GROUND - 4);
    c.rect_bg(WELL - 20, GROUND, WELL + 20, GROUND + 12, M::CryptStone);
    c.rect_bg(WELL - 22, GROUND + 12, WELL + 22, GROUND + 15, M::SculptedStone);
    for x in [WELL - 16, WELL + 13] {
        c.rect_bg(x, GROUND + 15, x + 3, GROUND + 44, M::Timber);
    }
    for dy in 0..11 {
        c.rect_bg(WELL - 23 + dy * 2, GROUND + 42 + dy, WELL + 24 - dy * 2, GROUND + 43 + dy, M::Slate);
    }

    // The coal hatch: a slope down into the coal cellar, under the wall.
    for x in 480..568 {
        let y = GROUND - 8 - (x - 480).max(0) * 104 / 88;
        c.rect(x, y.max(CELLAR), x + 1, (y + 64).min(GROUND), M::Air, M::StoneWall);
    }
    c.platform(480, 536, GROUND - 4);
    c.rect_fg(536, GROUND - 8, 568, GROUND, M::Cobblestone);
    c.put(462, GROUND, "crate");
}

/// Along the ground: the tower's foot, two parlours, the hall, the
/// ballroom, the banquet, the kitchen, the conservatory.
fn ground_floor(c: &mut Canvas) {
    let g = GROUND;
    let (window, deep) = (M::DiamondPane, M::CarvedStone);
    // All of it stone, then hollowed out.
    c.rect(544, g - 16, 2088, ATTIC, M::CryptStone, M::StoneWall);
    c.rect(544, ATTIC, 664, 1448, M::CryptStone, M::StoneWall);
    c.rect(1480, ATTIC, 1856, 1376, M::CryptStone, M::StoneWall);

    // The tower's foot: its great door barred, and what was done to the
    // inside of it (nails).
    c.chamber(560, 656, g, 1112, M::KeepWall);
    c.barred(544, g, M::Keep);
    c.place(548, g, "door:front");
    for (n, x) in (560..590).step_by(5).enumerate() {
        c.rect_bg(x, g + 14 + (n as i32 * 7) % 11, x + 1, g + 30 + (n as i32 * 5) % 9, M::Basalt);
    }
    c.put(612, g + 28, "moth_banner");
    c.put(604, g, "crate");
    c.put(630, g, "crate");
    c.page(584, g, "front_door");

    // Where the wedding's gifts are laid out, none unwrapped.
    c.chamber(664, 808, g, 1112, M::DuskPlaster);
    c.wainscot(664, 808, g);
    c.lancet_window(736, g + 34, 7, 44, M::Timber, window);
    c.put(690, g, "oak_table");
    c.put(728, g, "oak_table");
    c.put(764, g, "vigil_table");
    c.put(704, g + 48, "painting");
    c.put(774, g + 44, "lady_portrait");
    c.page(728, g + 18, "gift_list");
    c.foe(792, g, "mimic");

    // The morning parlour: one of them sits here and it's still the first
    // night.
    c.chamber(816, 976, g, 1112, M::OakPanel);
    c.wainscot(816, 976, g);
    c.lancet_window(860, g + 34, 7, 44, M::Timber, window);
    c.lancet_window(932, g + 34, 7, 44, M::Timber, window);
    c.put(840, g, "folio_case");
    c.put(872, g, "velvet_chair");
    c.put(914, g, "hearth");
    c.put(896, g + 48, "lady_portrait");
    c.put(950, g, "velvet_chair");
    c.page(840, g + 30, "invitation");
    c.place(884, g, "speaker");
    c.foe(884, g, "guest_dowager");

    // The hall, two floors high; its stair.
    c.chamber(1024, 1264, g, ATTIC - 8, M::KeepWall);
    c.wainscot(1024, 1264, g);
    for x in [1036, 1252] {
        c.reeded_column(x, g, 236, 7);
    }
    c.arcade(1036, 1252, g + 204, 40);
    c.rosette(1144, g + 212, 34);
    for x in [1096, 1192] {
        c.lancet_window(x, g + 44, 10, 92, deep, window);
    }
    c.put(1144, g + 60, "tapestry_gold");
    c.put(1068, g + 158, "lady_portrait");
    c.put(1222, g + 158, "slashed_portrait");
    c.put(1064, g, "stone_urn");
    c.put(1230, g, "stone_urn");
    c.put(1144, g, "vigil_table");
    c.platform(1024, 1264, UPPER - 4);
    c.flight((1044, g), (1226, UPPER));
    c.spawn(1144, ATTIC - 10, Spawn::Hanging(HangingKind::Chandelier, 30));
    c.page(1144, g + 40, "house_rules");

    // The ballroom: they've not stopped. The band's gallery, at its east
    // end, is where the servants came in.
    c.chamber(1272, 1672, g, 1168, M::DuskPlaster);
    c.wainscot(1272, 1672, g);
    for x in [1286, 1382, 1478, 1574, 1658] {
        c.reeded_column(x, g, 142, 6);
    }
    for (a, b) in [(1286, 1382), (1382, 1478), (1478, 1574)] {
        c.arcade(a, b, g + 100, 32);
        c.lancet_window((a + b) / 2, g + 34, 11, 72, deep, M::MoonGlass);
        c.spawn((a + b) / 2, 1166, Spawn::Hanging(HangingKind::Chandelier, 34));
    }
    c.put(1310, g, "candelabra");
    c.put(1646, g, "candelabra");
    c.platform(1560, 1672, CRAWL - 4);
    c.platform(1532, 1568, g + 62);
    c.platform(1504, 1536, g + 30);
    c.put(1608, CRAWL, "harpsichord");
    c.put(1656, CRAWL, "velvet_chair");
    c.place(1608, CRAWL, "music");
    c.page(1348, g + 30, "dance_card");
    for (x, who) in [(1340, "guest_lady"), (1348, "guest_lord"), (1412, "guest_lord"), (1420, "guest_lady"), (1480, "guest_lady"), (1488, "guest_lord"), (1596, "guest_lord"), (1604, "guest_lady")] {
        c.foe(x, g, who);
    }

    // The banquet: laid, and eaten, and then the candles eaten.
    c.chamber(1720, 1888, g, 1112, M::OakPanel);
    c.wainscot(1720, 1888, g);
    for x in [1762, 1846] {
        c.lancet_window(x, g + 34, 8, 46, deep, window);
    }
    c.put(1738, g, "velvet_chair");
    c.put(1766, g, "silver_supper");
    c.put(1804, g, "oak_table");
    c.put(1842, g, "silver_supper");
    c.put(1870, g, "velvet_chair");
    c.put(1804, g + 42, "slashed_portrait");
    c.page(1804, g + 18, "menu_1");
    c.foe(1786, g, "guest_lady");
    c.foe(1824, g, "guest_lord");

    // The scullery, low under the study: the old oven, the sinks.
    c.chamber(1896, 2080, g, 1112, M::Brick);
    c.put(1980, g, "hearth");
    c.put(2030, g, "oak_table");
    c.put(1924, g + 40, "wall_shelf");
    c.put(2026, g + 48, "wall_shelf");
    c.put(2062, g, "barrel");
    c.page(1924, g + 24, "menu_2");
    c.foe(2010, g, "plague_rat");
    c.spawn(1950, 1110, Spawn::Hanging(HangingKind::Lantern, 22));

    // The kitchen: a house's worth of cooking, for a wedding; built out from
    // the back of the house, two floors high. Room to get away from him;
    // up on the shelves at either end, if need be.
    let (a, b, top) = (2088, 2472, 1200);
    let mid = (a + b) / 2;
    c.rect(2080, g - 16, 2480, top + 8, M::CryptStone, M::StoneWall);
    c.chamber(a, b, g, top, M::Brick);
    c.rect(2080, g, a, g + 72, M::Air, M::Brick);
    // The breast of its chimney, over the range.
    for y in g + 58..top {
        let half = if y < g + 70 { 64 } else { (64 - (y - g - 70) * 2 / 3).max(26) };
        c.rect_bg(mid - half, y, mid + half, y + 1, if y < g + 70 { M::CarvedStone } else { M::StoneWall });
    }
    for x in [2152, 2408] {
        c.lancet_window(x, g + 84, 13, 74, deep, window);
    }
    for x in [2100, 2204, 2356, 2460] {
        c.reeded_column(x, g, 150, 6);
    }
    for (x0, x1) in [(2100, 2204), (2356, 2460)] {
        c.arcade(x0, x1, g + 130, 28);
    }
    for y in [g + 164] {
        c.rect_bg(a, y, b, y + 6, M::Timber);
    }
    c.put(mid, g, "kitchen_range");
    c.put(2186, g, "butcher_block");
    c.put(2376, g, "oak_table");
    c.put(2186, g + 40, "pan_rack");
    c.put(2376, g + 40, "pan_rack");
    c.put(2106, g, "barrel");
    c.put(2430, g, "crate");
    c.put(2456, g, "barrel");
    c.platform(2088, 2152, g + 62);
    c.platform(2408, 2472, g + 62);
    c.put(2104, g + 66, "crate");
    c.spawn(2448, g + 66, Spawn::Chest);
    c.rect_fg(mid + 56, g - 4, mid + 60, g, M::Oil);
    for x in [2152, 2408] {
        c.spawn(x, top - 2, Spawn::Hanging(HangingKind::Lantern, 64));
    }
    c.page(2376, g + 18, "menu_3");
    c.place(mid, g, "kitchen");
    c.foe(mid + 24, g, "manor_cook");

    // The conservatory, its glass down and its east end open.
    c.rect(2480, g - 16, 2680, 1160, M::CarvedStone, M::KeepWall);
    c.rect(2480, g, 2672, 1152, M::Air, M::KeepWall);
    for x in [2512, 2552, 2592, 2632] {
        c.lancet_window(x, g + 20, 12, 84, deep, if x == 2552 { M::MoonGlass } else { window });
    }
    for x in 2504i32..2648 {
        let d = (x - 2576).abs() as f32 / 72.0;
        let drop = (40.0 * (1.0 - d * d)) as i32;
        c.rect(x, 1152 - drop, x + 1, 1168, M::Air, M::Keep);
    }
    c.rect(2672, g, 2680, g + 64, M::Air, M::Keep);
    for (x, high) in [(2654, 7), (2662, 12), (2670, 9)] {
        c.rect_fg(x, g, x + 6, g + high / 2, M::Gravel);
    }
    c.put(2504, g, "potted_plant");
    c.put(2538, g, "potted_plant");
    c.put(2628, g, "potted_plant");
    c.page(2580, g, "gardener");
    c.foe(2602, g, "zombie_crimson");

    for x in [656, 808] {
        c.wooden_door(x, g, M::DuskPlaster);
    }
    // (Over the shafts in the walls: a lobby either side.)
    for (a, b) in [(976, 1024), (1672, 1720)] {
        c.rect(a, g, b, 1112, M::Air, M::WoodWall);
        c.rect_fg(a, 1088, b, 1112, M::CryptStone);
        c.rect_fg(a, g + 48, a + 8, 1112, M::CryptStone);
        c.rect_fg(b - 8, g + 48, b, 1112, M::CryptStone);
    }
    c.wooden_door(976, g, M::OakPanel);
    c.wooden_door(1264, g, M::KeepWall);
    c.wooden_door(1712, g, M::DuskPlaster);
    c.wooden_door(1888, g, M::OakPanel);
    c.wooden_door(2472, g, M::Brick);
}

/// Up the hall's stair: the family's rooms west, the long gallery, the
/// library and the father's study east; the tower, all the way up.
fn upstairs(c: &mut Canvas, seed: u64) {
    let u = UPPER;
    // Hers.
    c.chamber(664, 808, u, ATTIC - 8, M::DuskPlaster);
    c.wainscot(664, 808, u);
    c.lancet_window(706, u + 32, 8, 54, M::Timber, M::MoonGlass);
    c.put(702, u, "bed");
    c.put(742, u, "velvet_chair");
    c.put(780, u, "vigil_table");
    c.put(756, u + 44, "lady_portrait");
    c.page(726, u + 6, "diary");
    c.place(712, u, "glimpse:bedroom");
    // Her mother's.
    c.chamber(816, 976, u, ATTIC - 8, M::OakPanel);
    c.wainscot(816, 976, u);
    c.lancet_window(912, u + 32, 7, 54, M::Timber, M::DiamondPane);
    c.put(948, u, "bed");
    c.put(904, u, "folio_case");
    c.put(842, u, "velvet_chair");
    c.put(864, u + 46, "slashed_portrait");
    c.put(868, u, "crate");
    c.page(948, u + 14, "mother");
    c.foe(888, u, "poltergeist");
    // (The way through to the hall, past the top of the shaft.)
    c.rect(984, u, 1016, u + 56, M::Air, M::WoodWall);

    // The long gallery: beds dragged in, a fire of chairs.
    c.chamber(1272, 1480, u, ATTIC - 8, M::DuskPlaster);
    c.wainscot(1272, 1480, u);
    for x in [1326, 1426] {
        c.lancet_window(x, u + 32, 8, 54, M::Timber, M::DiamondPane);
    }
    c.put(1300, u, "bed");
    c.put(1348, u, "bed");
    c.put(1390, u, "campfire");
    c.put(1432, u, "bed");
    c.put(1376, u + 44, "slashed_portrait");
    c.put(1462, u + 40, "moth_banner");
    c.page(1412, u, "gallery");
    c.foe(1374, u, "chain_wraith");

    // The library, two floors of it.
    let top = 1368;
    c.chamber(1488, 1848, u, top, M::WoodWall);
    c.reading_room(seed, u, 1668);
    c.spawn(1668, top - 2, Spawn::Hanging(HangingKind::Chandelier, 40));
    c.page(1668, u + 20, "register");
    c.foe(1770, u, "chaplain");
    c.foe(1560, u + 72, "skeleton_mage");

    // The father's study: at the end of everything, and the one lamp lit.
    c.chamber(1856, 2080, u, ATTIC - 8, M::OakPanel);
    c.wainscot(1856, 2080, u);
    c.lancet_window(1916, u + 32, 9, 54, M::CarvedStone, M::DiamondPane);
    c.lancet_window(2026, u + 32, 9, 54, M::CarvedStone, M::DiamondPane);
    c.put(1876, u, "folio_case");
    c.put(1906, u, "folio_case");
    c.put(1958, u, "oak_table");
    c.put(1960, u + 46, "lady_portrait");
    c.put(1930, u, "candelabra");
    c.put(2006, u + 24, "key_hook");
    c.put(1986, u + 52, "gift_clock");
    c.foe(1983, u, "manor_father");
    c.put(2066, u, "folio_case");
    c.page(1950, u + 18, "letters");
    c.place(1983, u, "father");

    c.wooden_door(808, u, M::DuskPlaster);
    c.wooden_door(976, u, M::OakPanel);
    c.wooden_door(1016, u, M::KeepWall);
    c.wooden_door(1264, u, M::KeepWall);
    c.wooden_door(1480, u, M::DuskPlaster);
    c.wooden_door(1848, u, M::WoodWall);

    // The tower: from her floor up to the bells.
    c.chamber(560, 656, CRAWL, 1440, M::StoneWall);
    c.wooden_door(656, u, M::DuskPlaster);
    c.platform(560, 656, u - 4);
    for (n, y) in (u + 36..1400).step_by(38).enumerate() {
        let (a, b) = if n % 2 == 0 { (564, 624) } else { (592, 652) };
        c.platform(a, b, y);
    }
    c.platform(560, 656, 1394);
    for (y, high, glass) in [(u + 20, 46, M::LeadedGlass), (1290, 48, M::LeadedGlass), (1398, 34, M::MoonGlass)] {
        c.lancet_window(608, y, 7, high, M::CarvedStone, glass);
    }
    c.place(612, 1398, "bell");
    c.put(612, 1398, "tower_bell");
    c.page(580, 1398, "ringer");
    c.spawn(640, 1398, Spawn::Chest);
    c.foe(584, 1212 + 4, "skeleton_archer");
    c.foe(628, 1326 + 4, "skeleton_archer");
    c.foe(590, 1398, "armored_skeleton");
    for y in [1276, 1384] {
        c.foe(608, y, "vampire_bat");
    }
}

/// The roofs, and what's under them: a nursery, a lumber room, where the
/// servants slept, the library's loft.
fn roofs(c: &mut Canvas) {
    let eave = ATTIC + 4;
    c.rect(664, ATTIC, 1480, eave, M::CryptStone, M::StoneWall);
    c.rect(1856, ATTIC, 2088, eave, M::CryptStone, M::StoneWall);
    c.rect(1488, 1376, 1848, 1380, M::CryptStone, M::StoneWall);
    // (Inside a roof, from here to there, down to its floor.)
    let hollow = |c: &mut Canvas, x0: i32, x1: i32, eave: i32, peak: i32, a: i32, b: i32, floor: i32| {
        for x in a..b {
            for y in floor..Canvas::roof_underside(x0, x1, eave, peak, 12, x) {
                c.set(x, y, M::Air, M::WoodWall);
            }
        }
        c.rect_fg(a, floor - 8, b, floor, M::Planks);
    };
    // The family wing's.
    c.pitched_roof(656, 1016, eave, 120, 12, M::Slate, M::WoodWall, M::Timber);
    hollow(c, 656, 1016, eave, 120, 704, 976, ATTIC);
    c.rect(888, ATTIC, 896, eave + 92, M::Timber, M::Timber);
    c.wooden_door(888, ATTIC, M::WoodWall);
    c.stair_shaft_with_headroom(832, 880, UPPER, ATTIC, 40, M::Keep);
    c.put(748, ATTIC, "bed");
    c.put(790, ATTIC, "chair");
    c.put(818, ATTIC, "crate");
    c.page(772, ATTIC, "nursery");
    c.place(806, ATTIC, "glimpse:nursery");
    c.put(924, ATTIC, "barrel");
    c.spawn(948, ATTIC, Spawn::Chest);
    c.foe(912, ATTIC + 24, "vampire_bat");
    // The hall's and the long gallery's.
    c.pitched_roof(1016, 1488, eave, 118, 12, M::Slate, M::WoodWall, M::Timber);
    hollow(c, 1016, 1488, eave, 118, 1080, 1424, ATTIC);
    c.stair_shaft_with_headroom(1304, 1352, UPPER, ATTIC, 40, M::Keep);
    for x in [1120, 1176, 1232] {
        c.put(x, ATTIC, "bed");
    }
    c.put(1276, ATTIC, "crate");
    c.put(1390, ATTIC, "barrel");
    c.page(1204, ATTIC, "servants");
    c.foe(1150, ATTIC, "footman");
    c.foe(1256, ATTIC, "footman");
    // The library's.
    c.pitched_roof(1480, 1856, 1380, 112, 12, M::Slate, M::WoodWall, M::Timber);
    hollow(c, 1480, 1856, 1380, 112, 1548, 1792, 1376);
    c.stair_shaft_with_headroom(1644, 1692, UPPER + 70, 1376, 40, M::Keep);
    c.put(1616, 1376, "crate");
    c.spawn(1756, 1376, Spawn::Chest);
    c.foe(1710, 1408, "vampire_bat");
    // The kitchen's, and its chimney.
    c.pitched_roof(2098, 2484, 1212, 84, 10, M::Slate, M::WoodWall, M::Timber);
    c.rect(2266, 1212, 2294, 1332, M::Brick, M::Brick);
    c.rect(2262, 1326, 2298, 1332, M::CarvedStone, M::CarvedStone);
    // The study's, the old oven's chimney through it.
    c.rect(1968, eave, 1986, eave + 116, M::Brick, M::Brick);
    c.pitched_roof(1848, 2096, eave, 74, 10, M::Slate, M::WoodWall, M::Timber);
    // The tower's, and its bells (hung behind).
    c.pitched_roof(542, 674, 1442, 78, 5, M::Slate, M::StoneWall, M::Timber);
    c.rect_bg(566, 1430, 650, 1434, M::Timber);
    for (x, big) in [(590, 9), (624, 7)] {
        for dy in 0..big * 2 {
            let half = (big * (big * 2 + 3 - dy) / (big * 2)).max(2);
            c.rect_bg(x - half, 1428 - big * 2 + dy, x + half, 1429 - big * 2 + dy, M::SculptedStone);
        }
    }
}

/// Under the west rooms, coal, laundry and the still room; under the east
/// ones wine, beer and roots.
fn cellars(c: &mut Canvas) {
    let y = CELLAR;
    c.cellar(568, 720, y, 1008, 12, M::StoneWall);
    c.rect_fg(560, y + 4, 568, y + 56, M::Air);
    for x in 570i32..640 {
        let high = 22 - (x - 596).abs() * 22 / 44;
        c.rect_fg(x, y, x + 1, y + high.max(0), M::Charcoal);
    }
    c.put(700, y, "crate");
    c.page(690, y, "coal");
    c.foe(664, y, "plague_rat");
    c.foe(676, y, "zombie");
    c.cellar(728, 880, y, 1008, 12, M::Brick);
    c.put(764, y, "barrel");
    c.put(792, y, "barrel");
    c.put(864, y, "table");
    c.page(864, y + 18, "laundry");
    c.foe(786, y, "footman");
    c.cellar(888, 976, y, 1008, 12, M::Plaster);
    c.put(910, y, "alembic_desk");
    c.put(958, y + 36, "wall_shelf");
    c.page(910, y + 19, "still_room");
    c.place(944, y, "glimpse:still_room");

    c.cellar(1720, 1944, y, 1008, 16, M::Brick);
    for x in [1742, 1766, 1790, 1868, 1892] {
        c.put(x, y, "barrel");
    }
    c.put(1754, y + 28, "barrel");
    c.put(1778, y + 28, "barrel");
    c.put(1924, y, "crate");
    c.spawn(1842, y, Spawn::Prop("candle"));
    c.foe(1880, y, "skeleton");
    c.foe(1910, y, "zombie");
    c.cellar(1952, 2080, y, 1008, 12, M::Brick);
    for x in [1974, 1998, 2058] {
        c.put(x, y, "barrel");
    }
    c.foe(2020, y, "plague_rat");
    c.foe(2036, y, "plague_rat");
    c.cellar(2088, 2264, y, 1008, 14, M::Cobblestone);
    c.put(2112, y, "crate");
    c.put(2160, y + 34, "wall_shelf");
    c.put(2232, y, "potted_plant");
    c.spawn(2246, y, Spawn::Chest);
    c.page(2160, y, "roots");
    c.place(2196, y, "glimpse:roots");
    for x in [720, 880] {
        c.wooden_door(x, y, M::StoneWall);
    }
    // The larder, all the way along under the kitchen: from the
    // conservatory, the way past him.
    c.cellar(2272, 2576, y, 1008, 14, M::Brick);
    for (x, what) in [(2292, "crate"), (2316, "crate"), (2404, "barrel"), (2428, "barrel"), (2486, "crate")] {
        c.put(x, y, what);
    }
    c.put(2304, y + 22, "crate");
    c.put(2360, y + 34, "wall_shelf");
    c.put(2456, y + 34, "wall_shelf");
    c.spawn(2384, y, Spawn::Prop("candle"));
    c.foe(2440, y, "zombie");
    for x in [1944, 2080, 2264] {
        c.wooden_door(x, y, M::StoneWall);
    }
    // From the scullery, and from the conservatory.
    c.stair_shaft(1904, 1944, y, GROUND, M::StoneWall);
    c.rect_fg(1900, y, 1904, GROUND - 16, M::Air);
    c.stair_shaft(2520, 2568, y, GROUND, M::StoneWall);
}

/// The cells and the guard's rooms.
fn dungeon(c: &mut Canvas) {
    let y = CELLS;
    let top = y + 88;
    c.cellar(560, 760, y, top, 12, M::Cobblestone);
    for x in [608, 660, 712] {
        // (Bars, behind you.)
        for b in (x - 20..x + 20).step_by(6) {
            c.rect_bg(b, y, b + 2, y + 60, M::Basalt);
        }
        c.rect_bg(x - 24, y + 60, x + 24, y + 64, M::SculptedStone);
    }
    c.put(608, y + 34, "shackles");
    c.put(690, y, "bed");
    c.page(660, y, "cells");
    c.foe(620, y, "zombie");
    c.foe(724, y, "zombie");
    c.cellar(768, 896, y, top, 12, M::Cobblestone);
    c.put(862, y, "table");
    c.put(790, y, "chair");
    c.foe(840, y, "armored_skeleton");
    c.cellar(904, 1136, y, top, 14, M::Cobblestone);
    c.put(934, y, "bed");
    c.put(990, y, "war_table");
    c.put(1112, y, "weapon_rack");
    c.put(1028, y + 34, "banner_red");
    c.page(990, y + 17, "orders");
    c.foe(960, y, "skeleton");
    c.foe(1016, y, "skeleton_archer");
    // The oubliette: planks over the drop.
    c.cellar(1144, 1304, y, top, 14, M::StoneWall);
    c.put(1164, y + 30, "shackles");
    c.spawn(1284, y, Spawn::Chest);
    c.spawn(1224, top - 2, Spawn::Hanging(HangingKind::Cage, 26));
    c.cellar(1312, 1496, y, top, 14, M::Cobblestone);
    c.put(1340, y, "weapon_rack");
    c.put(1384, y, "armor_stand");
    c.put(1470, y, "armor_stand");
    c.put(1430, y + 34, "royal_standard");
    c.spawn(1430, y, Spawn::Chest);
    c.foe(1410, y, "armored_skeleton");
    c.cellar(1504, 1672, y, top, 14, M::WoodWall);
    c.put(1528, y, "bookcase");
    c.put(1562, y, "bookcase");
    c.put(1602, y, "table");
    c.put(1646, y, "bookcase");
    c.page(1602, y + 18, "records");
    c.place(1624, y, "glimpse:records");
    c.cellar(1680, 1888, y, top, 14, M::Cobblestone);
    c.put(1712, y, "barrel");
    c.put(1740, y, "crate");
    c.foe(1770, y, "skeleton");
    // The cold store: what was left was kept here.
    c.cellar(1896, 2080, y, top, 14, M::Slate);
    c.rect_fg(2016, y, 2072, y + 6, M::Ice);
    c.rect_fg(2036, y + 6, 2060, y + 14, M::Ice);
    c.put(1920, y, "crate");
    c.page(1944, y, "menu_4");
    c.foe(1986, y, "frost_wraith");
    for x in [760, 896, 1136, 1304, 1496, 1672, 1888] {
        c.wooden_door(x, y, M::StoneWall);
    }
    c.stair_shaft(804, 852, y, CELLAR, M::StoneWall);
    c.stair_shaft(1804, 1852, y, CELLAR, M::StoneWall);
}

/// Two floors of small burial rooms.
fn catacombs(c: &mut Canvas, seed: u64) {
    let (y, top) = (BONES, BONES + 88);
    let niches = |c: &mut Canvas, xs: &[i32], y: i32| {
        for &x in xs {
            c.bg_niche(x, y + 6, 12, 46, M::CryptStone, M::Basalt);
        }
    };
    // West, the well's breach.
    c.cellar(344, 520, y, top, 14, M::StoneWall);
    c.rect(312, y, 344, y + 48, M::Air, M::StoneWall);
    c.rect_fg(WELL + 16, y, WELL + 24, y + 56, M::Air);
    c.rect_fg(326, y, 334, y + 5, M::Gravel);
    niches(c, &[380, 430, 480], y);
    c.foe(450, y, "skeleton");
    c.cellar(528, 744, y, top, 14, M::StoneWall);
    niches(c, &[560, 610, 716], y);
    c.eerie_statue(584, y, 0, seed ^ 0x21);
    c.foe(600, y, "skeleton");
    c.foe(712, y, "skeleton_mage");
    c.cellar(752, 880, y, top, 18, M::StoneWall);
    niches(c, &[790, 842], y);
    c.put(816, y, "stone_urn");
    c.page(842, y, "reliquary");
    c.place(790, y, "glimpse:reliquary");
    // Where the chaplain prayed instead of in the chapel.
    c.cellar(888, 1136, y, top, 18, M::KeepWall);
    c.eerie_statue(1012, y, 0, seed ^ 0x22);
    c.put(940, y, "candelabra");
    c.put(972, y, "pew");
    c.put(1108, y, "lectern");
    c.page(1108, y + 30, "confession");
    c.foe(990, y, "zombie_warlock");
    c.cellar(1144, 1360, y, top, 14, M::StoneWall);
    niches(c, &[1176, 1330], y);
    c.foe(1196, y, "zombie_crimson");
    c.foe(1310, y, "zombie");
    c.cellar(1368, 1568, y, top, 14, M::KeepWall);
    c.eerie_statue(1400, y, 1, seed ^ 0x23);
    c.eerie_statue(1536, y, 1, seed ^ 0x24);
    c.put(1500, y + 32, "banner_red");
    c.foe(1390, y, "armored_skeleton");
    c.foe(1520, y, "armored_skeleton");
    c.cellar(1576, 1800, y, top, 14, M::StoneWall);
    niches(c, &[1600, 1700, 1750], y);
    c.spawn(1784, y, Spawn::Chest);
    c.foe(1740, y, "skeleton_archer");
    c.cellar(1808, 2080, y, top, 16, M::StoneWall);
    niches(c, &[1850, 1910, 2050], y);
    c.put(1880, y, "stone_urn");
    for x in [1420, 1500] {
        c.reeded_column(x, y, 88, 6);
    }
    for x in [520, 744, 880, 1136, 1360, 1568, 1800] {
        c.wooden_door(x, y, M::StoneWall);
    }
    c.stair_shaft(1048, 1088, y, CELLS, M::StoneWall);
    c.stair_shaft(1960, 2008, y, CELLS, M::StoneWall);
    // The oubliette's drop (one way: nothing to climb).
    c.rect(1204, top, 1244, CELLS, M::Air, M::StoneWall);
    c.platform(1204, 1244, CELLS - 4);

    // The ossuary's floor.
    let (y, top) = (OSSUARY, OSSUARY + 88);
    c.cellar(528, 760, y, top, 14, M::StoneWall);
    niches(c, &[700, 736], y);
    c.spawn(544, y, Spawn::Chest);
    c.foe(720, y, "zombie_crimson");
    c.cellar(768, 960, y, top, 14, M::Plaster);
    c.put(800, y, "alembic_desk");
    c.put(850, y, "table");
    c.put(930, y, "bookcase");
    c.page(850, y + 18, "embalmer");
    c.foe(890, y, "zombie_warlock");
    c.cellar(968, 1232, y, top, 18, M::KeepWall);
    c.eerie_statue(1100, y, 2, seed ^ 0x25);
    c.put(1040, y, "brazier");
    c.put(1160, y, "brazier");
    c.spawn(1130, y, Spawn::Chest);
    c.foe(1080, y, "dread_knight_lesser");
    // Frozen, from the cistern up.
    c.cellar(1240, 1480, y, top, 14, M::Slate);
    c.rect_fg(1264, y, 1400, y + 3, M::Ice);
    c.page(1350, y + 4, "frozen");
    c.place(1300, y + 4, "glimpse:frozen");
    c.cellar(1488, 1704, y, top, 14, M::Cobblestone);
    c.put(1516, y, "crate");
    c.put(1676, y, "table");
    c.page(1676, y + 18, "pumps");
    for x in [760, 960, 1232, 1480] {
        c.wooden_door(x, y, M::StoneWall);
    }
    c.stair_shaft(640, 688, y, BONES, M::StoneWall);
    c.stair_shaft(1430, 1470, y, BONES, M::StoneWall);
    c.stair_shaft(1624, 1664, y, BONES, M::StoneWall);
}

/// The flooded floor: the cistern, frozen over, and what broke through.
fn waters(c: &mut Canvas, seed: u64) {
    let (y, top) = (CISTERN, CISTERN + 128);
    c.cellar(560, 888, y, top, 18, M::StoneWall);
    c.stair_shaft(568, 616, y, OSSUARY, M::StoneWall);
    c.foe(700, y, "drowned");
    c.cellar(912, 1696, y, top, 26, M::StoneWall);
    c.rect_fg(896, y - 10, 1712, y, M::Stone);
    // (A sill either end, above the water.)
    for (a, b) in [(888, 912), (1696, 1720)] {
        c.rect(a, y, b, y + 48, M::Stone, M::StoneWall);
        c.rect_fg(a, y - 8, b, y, M::Stone);
        c.rect(a, y + 104, b, top, M::CryptStone, M::StoneWall);
    }
    c.stair_run(820, y, 888, y + 48, M::CryptStone);
    c.rect_fg(880, y + 40, 888, y + 48, M::CryptStone);
    for x in [990, 1110, 1230, 1350, 1470, 1590] {
        c.classical_column(x, y, 122, 7, None, true, seed ^ x as u64);
    }
    let ice = y + 40;
    c.rect_fg(912, y, 1696, ice, M::Water);
    c.rect_fg(912, ice, 1696, ice + 8, M::Ice);
    // Holes in it: somebody's come up here before.
    for (x, wide) in [(1140, 34), (1420, 40)] {
        c.rect_fg(x, ice, x + wide, ice + 8, M::Air);
    }
    c.platform(1060, 1130, ice + 42);
    c.platform(1490, 1560, ice + 42);
    c.foe(1080, y + 1, "drowned");
    c.foe(1300, y + 1, "drowned");
    c.foe(1560, y + 1, "drowned");
    c.foe(1240, ice + 40, "frost_wraith");
    c.spawn(1270, y, Spawn::Chest);
    c.wooden_door(896, y + 48, M::StoneWall);
    c.wooden_door(1704, y + 48, M::StoneWall);
    c.stair_shaft(1624, 1664, ice + 8, OSSUARY, M::StoneWall);
    c.cellar(1720, 2272, y, top, 18, M::StoneWall);
    c.rect(1720, y, 1736, y + 48, M::CryptStone, M::StoneWall);
    c.stair_run(1732, y + 48, 1804, y, M::CryptStone);
    c.cave_intrusion(seed ^ 0xA1, 1870, top - 6, 46, 20, M::Stone);
    c.spawn(2040, y, Spawn::Chest);
}

/// The chapel, laid for the wedding; the captain of the guard at its east
/// door; and west, past the bar, the way back up.
fn chapel(c: &mut Canvas, seed: u64) {
    let (y, top) = (CHAPEL, CHAPEL + 176);
    // Both approaches land beyond the sentry. Keep the centre clear for
    // the chain. Low broken plinths can stop it, or be mined away.
    c.cellar(1848, 2296, y, y + 168, 28, M::KeepWall);
    c.stair_shaft(2200, 2248, y, CISTERN, M::StoneWall);
    for x in [1880, 1976, 2072, 2168, 2264] {
        c.classical_column(x, y, 148, 8, None, true, seed ^ x as u64);
    }
    c.arcade(1880, 2072, y + 120, 30);
    c.arcade(2072, 2264, y + 120, 30);
    for x in [1928, 2024, 2120] {
        c.put(x, y + 60, if x == 1928 { "royal_standard" } else { "banner_red" });
    }
    for x in [1880, 2168] {
        c.classical_column(x, y, 132, 5, Some(16), false, seed ^ x as u64);
    }
    for x in [1976, 2136] {
        c.spawn(x, y + 166, Spawn::Hanging(HangingKind::Chandelier, 68));
    }
    for (x,what) in [(1900,"brazier"),(1914,"pew"),(2048,"crate"),(2072,"brazier"),(2260,"weapon_rack")] {
        c.put(x,y,what);
    }
    c.page(2190, y, "captain");
    c.place(1844, y + 16, "door:chapel");
    c.place(1920, y, "strake");
    c.foe(1920, y, "guard_captain");

    // (`mid`: where she stands, before the altar.)
    let (west, mid) = (712, 1272);
    c.cellar(west, 1832, y, top, 36, M::KeepWall);
    c.rect(1832, y - 8, 1848, y + 104, M::CryptStone, M::StoneWall);
    c.wooden_door(1840, y, M::StoneWall);
    c.rect_fg(1824, y, 1840, y + 56, M::Air);
    for x in [-500, -308, 308, 500] {
        c.classical_column(mid + x, y, 156, 9, None, true, seed ^ x as u64);
    }
    // (Two stand in front: something to be behind when she screams.)
    for x in [-162, 162] {
        c.classical_column(mid + x, y, 44, 7, None, false, seed ^ x as u64);
    }
    for (a, b) in [(-548, -438), (-330, -240), (240, 330), (438, 548)] {
        c.platform(mid + a, mid + b, y + 62);
    }
    c.rosette(mid, y + 104, 44);
    for x in [-404, -228, -108, 108, 228, 404] {
        c.lancet_window(mid + x, y + 40, 10, 84, M::CarvedStone, M::MoonGlass);
    }
    for (a, b) in [(-500, -308), (-308, 0), (0, 308), (308, 500)] {
        c.arcade(mid + a, mid + b, y + 128, 34);
    }
    c.rect_bg(mid - 68, y, mid + 68, y + 4, M::CarvedStone);
    for (x, what) in [(-48, "candelabra"), (0, "vigil_table"), (48, "candelabra")] {
        c.put(mid + x, y, what);
    }
    for x in [-452, -404, -356, -264, -216, -110, 110, 216, 264, 356, 404, 452] {
        c.put(mid + x, y, "pew");
    }
    for x in [-524, 524] {
        c.put(mid + x, y, "brazier");
    }
    for x in [-498, -285, 285, 498] {
        c.put(mid + x, y + 66, "candelabra");
    }
    for x in [-228, 228] {
        c.spawn(mid + x, top - 2, Spawn::Hanging(HangingKind::Chandelier, 36));
    }
    c.page(mid, y + 40, "service");
    c.place(mid, y, "bride");
    c.foe(mid, y + 50, "ghost_bride");

    // The robing room, the passage, the bottom of the well.
    c.cellar(528, 704, y, y + 88, 14, M::DuskPlaster);
    c.barred(704, y, M::StoneWall);
    c.put(564, y, "velvet_chair");
    c.put(608, y, "vigil_table");
    c.put(648, y + 38, "lady_portrait");
    c.put(676, y, "bed");
    c.page(608, y + 40, "robing");
    c.cellar(344, 520, y, y + 72, 14, M::StoneWall);
    for x in [384, 432, 480] {
        c.bg_niche(x, y + 4, 11, 44, M::CryptStone, M::Basalt);
    }
    c.foe(440, y, "skeleton");
    c.wooden_door(520, y, M::StoneWall);
    c.rect(WELL + 16, y, 344, y + 48, M::Air, M::StoneWall);
    c.rect_fg(WELL - 16, y, 336, y + 2, M::Ice);
    c.page(WELL + 4, y + 2, "groom");
    c.place(WELL + 4, y + 2, "groom");
    c.put(WELL + 24, y, "groom");
}

/// The old mine, under all of it: where the family's money came from, and
/// the way to the caves.
fn mine(c: &mut Canvas, seed: u64) {
    let hi = MINE + 92;
    c.vaulted_chamber(384, MINE - 8, 1000, hi - 4, 8, 16, M::Stone, M::Basalt);
    c.vaulted_chamber(384, hi - 8, 824, 240, 8, 14, M::Stone, M::Basalt);
    c.stair_shaft(704, 768, MINE, hi, M::WoodWall);
    c.shoring(&[424, 520, 618, 716, 810, 944], MINE, hi - 12);
    c.shoring(&[422, 510, 620, 706, 784], hi, 232);
    c.spawn(508, hi - 14, Spawn::Hanging(HangingKind::Lantern, 25));
    c.cave_intrusion(seed ^ 0xD1, 460, hi - 10, 38, 16, M::Stone);
    c.cave_intrusion(seed ^ 0xD2, 870, hi - 10, 42, 18, M::Basalt);
    c.spawn(436, MINE, Spawn::Chest);
    c.put(474, MINE, "ore_cart");
    c.put(608, MINE, "crate");
    c.foe(840, MINE, "zombie_crimson");

    c.vaulted_chamber(992, MINE - 8, 1696, 240, 10, 26, M::Stone, M::Basalt);
    c.wooden_door(992, MINE, M::WoodWall);
    // A flooded shaft across the loading floor, staging over it, a hoist up
    // to the strongbox.
    let floor = MINE + 2;
    c.rect(1232, 18, 1376, floor, M::Stone, M::Basalt);
    c.rect(1240, 26, 1368, floor, M::Water, M::Basalt);
    c.rect_fg(1240, floor - 3, 1368, floor, M::Air);
    c.rock_cut(seed ^ 0xA17, 1304, 139, 184, 92);
    c.shoring(&[1032, 1120, 1224], floor, 114);
    c.shoring(&[1384, 1504, 1624], floor, 114);
    c.shoring(&[1120, 1224, 1384, 1504], 114, 172);
    c.shoring(&[1032, 1120, 1224, 1384, 1504, 1624], 172, 230);
    for x in [1032, 1624] {
        c.rect_bg(x - 4, 114, x + 4, 172, M::Timber);
    }
    for (a, b, y) in [(1024, 1248, 114), (1360, 1632, 114), (1112, 1512, 172), (1056, 1104, 80), (1544, 1592, 80), (1136, 1184, 144), (1432, 1480, 144), (1280, 1328, 64)] {
        c.platform(a, b, y);
    }
    c.cave_intrusion(seed ^ 0xD3, 1144, 232, 54, 22, M::Stone);
    c.cave_intrusion(seed ^ 0xD4, 1510, 236, 48, 20, M::Basalt);
    c.put(1050, floor, "barrel");
    c.put(1110, floor, "crate");
    c.put(1190, floor, "ore_cart");
    c.spawn(1170, 112, Spawn::Hanging(HangingKind::Lantern, 23));
    c.spawn(1304, 170, Spawn::Hanging(HangingKind::ClimbChain, 96));
    c.spawn(1352, 170, Spawn::Hanging(HangingKind::Lantern, 79));
    c.put(1468, 118, "crate");
    c.spawn(1250, 176, Spawn::Chest);
    // (One sentry, in the far bay.)
    c.foe(1596, floor, "armored_skeleton");

    c.vaulted_chamber(1688, MINE - 8, 2160, 240, 10, 22, M::Stone, M::Basalt);
    c.wooden_door(1688, MINE, M::WoodWall);
    // Up into the captain's room.
    c.stair_shaft(2096, 2144, MINE, CHAPEL, M::WoodWall);
    c.rock_cut(seed ^ 0xA18, 2016, 132, 115, 92);
    c.shoring(&[1740, 1832, 1936, 2088], floor, 230);
    c.spawn(1960, 221, Spawn::Hanging(HangingKind::Lantern, 122));
    c.spawn(2016, 221, Spawn::Hanging(HangingKind::ClimbChain, 181));
    c.put(1780, floor, "ore_cart");
    c.rect(1984, 0, 2048, MINE + 4, M::Air, M::Keep);
    c.platform(1980, 2052, MINE - 2);
    c.put(2108, floor, "barrel");
    c.spawn(2080, MINE, Spawn::Chest);
}

/// The family's crypt, under the mausoleum: a stair down to the vault's
/// door, and behind it hers. All its stone holds.
fn crypt(c: &mut Canvas) {
    let y = CELLAR + 24;
    let (a, b) = VAULT;
    c.rect(a - 16, y - 16, b + 16, y + 80, M::VaultStone, M::VaultStone);
    c.rect_fg(a, y, b, y + 64, M::Air);
    c.rect_bg(a, y, b, y + 64, M::StoneWall);
    c.bg_niche(88, y + 8, 22, 50, M::SculptedStone, M::Basalt);
    c.put(88, y, "bride_tomb");
    c.place(88, y, "tomb");
    c.place(b + 4, y, "door:vault");
    c.chamber(b + 16, 264, y, GROUND - 16, M::StoneWall);
    // (The vault's wall is a wall of this room's too.)
    c.rect(b, y - 16, b + 16, y + 80, M::VaultStone, M::VaultStone);
    c.rect(b, y, b + 16, y + 48, M::Air, M::VaultStone);
    c.rect_fg(b, y, b + 8, y + 48, M::VaultDoor);
    for x in [186, 238] {
        c.bg_niche(x, y + 6, 11, 46, M::CryptStone, M::Basalt);
    }
    c.put(212, y, "stone_urn");
    c.page(170, y, "vault");
    c.foe(240, y, "armored_skeleton");
    // The stair, from the mausoleum's floor.
    c.rect(168, GROUND - 16, 216, GROUND, M::Air, M::StoneWall);
    c.stair_shaft_with_headroom(172, 212, y, GROUND, 0, M::StoneWall);
    c.platform(168, 216, GROUND - 4);
}

/// The servants' ways: over the low rooms, under the high ones, and up and
/// down between them in the walls, each end a false wall.
fn passages(c: &mut Canvas) {
    let high = 48;
    // Over the parlours, to the tower; over the banquet and the kitchen, to
    // the back of the study.
    c.chamber(664, 976, CRAWL, CRAWL + high, M::WoodWall);
    c.chamber(1720, 2080, CRAWL, CRAWL + high, M::WoodWall);
    // Under the hall and the ballroom.
    c.chamber(1016, 1680, UNDER, UNDER + high, M::WoodWall);
    // In the walls: from the cellars to the family's floor; from the wine
    // cellar to the crawl.
    c.stair_shaft_with_headroom(984, 1016, CELLAR, UPPER, 0, M::WoodWall);
    c.platform(984, 1016, UPPER - 4);
    c.platform(984, 1016, GROUND - 4);
    c.stair_shaft_with_headroom(1680, 1712, CELLAR, CRAWL + high, 0, M::WoodWall);
    c.platform(1680, 1712, GROUND - 4);
    c.platform(1680, 1712, CRAWL - 4);
    for (x, y) in [(976, CELLAR), (1712, CELLAR), (1672, CRAWL), (656, CRAWL)] {
        c.false_wall(x, y);
    }
    for (x, y) in [(1016, UNDER), (1672, UNDER), (976, CRAWL), (1712, CRAWL)] {
        c.rect_fg(x, y, x + 8, y + high, M::Air);
    }
    // The study's, behind his chair.
    c.rect_fg(2016, CRAWL + high, 2048, UPPER, M::Air);
    c.platform(2016, 2048, UPPER - 4);
    c.page(760, CRAWL, "footmen");
    c.page(1380, UNDER, "scratched");
    c.page(1900, CRAWL, "peephole");
    c.foe(840, CRAWL, "footman");
    c.foe(1240, UNDER, "footman");
    c.foe(1500, UNDER, "footman");
    c.foe(1830, CRAWL, "footman");
    c.spawn(690, CRAWL, Spawn::Prop("candle"));
    c.spawn(1348, UNDER, Spawn::Prop("candle"));
    c.spawn(1940, CRAWL, Spawn::Prop("candle"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashSet, VecDeque};

    fn manor(seed: u64) -> Site {
        build(seed, 4096, &|_| 4608)
    }

    /// Everywhere a player gets to from there (blocks of 8 cells; 16 × 40
    /// big, jumping 7 blocks), opening doors: a barred one from its east
    /// side only. Never a pick.
    fn reached(site: &Site, from: (i32, i32)) -> HashSet<(i32, i32)> {
        let cell = |x: i32, y: i32| site.cell_at(site.x0 + x, site.y0 + y).map_or(M::Stone, |c| c.0);
        let block = |x: i32, y: i32, f: &dyn Fn(M) -> bool| (0..8).any(|v| (0..8).any(|u| f(cell(x * 8 + u, y * 8 + v))));
        let shut = |m: M| m.is_solid() && !matches!(m, M::Door | M::Snow | M::Ice | M::Gravel | M::Charcoal);
        let fits = |x: i32, y: i32| (0..5).all(|v| (0..2).all(|u| !block(x + u, y + v, &shut)));
        let stands = |x: i32, y: i32| block(x, y - 1, &|m| m.is_solid() || m == M::Platform);
        let bar = |x: i32, y: i32| block(x, y + 1, &|m| m == M::BarredDoor);
        let start = (from.0 / 8, from.1 / 8);
        assert!(fits(start.0, start.1), "no room to stand at {from:?}");
        let mut seen = HashSet::from([start]);
        let mut next = VecDeque::from([start]);
        while let Some((x, y)) = next.pop_front() {
            let mut to = vec![(x - 1, y), (x + 1, y), (x - 1, y + 1), (x + 1, y + 1), (x, y - 1)];
            // (West past a bar.)
            if bar(x - 1, y) {
                to.push((x - 3, y));
            }
            if stands(x, y) {
                to.extend((1..=7).take_while(|j| fits(x, y + j)).map(|j| (x, y + j)));
            }
            for p in to {
                if p.0 >= 0 && p.1 >= 0 && fits(p.0, p.1) && seen.insert(p) {
                    next.push_back(p);
                }
            }
        }
        seen
    }

    fn near(seen: &HashSet<(i32, i32)>, x: i32, y: i32) -> bool {
        (-3..=3).any(|u| (-2..=3).any(|v| seen.contains(&(x / 8 + u, y / 8 + v))))
    }

    #[test]
    fn every_door_opens_onto_somewhere() {
        for seed in 1..=4 {
            super::super::tests::assert_every_door_is_passable_on_both_sides(&manor(seed), "the manor");
        }
    }

    /// From the gate, without a pick: every room, page, chest and creature
    /// but what's in the vault, which nobody gets into.
    #[test]
    fn all_of_it_is_reached_but_the_vault() {
        for seed in 1..=4 {
            let site = manor(seed);
            let seen = reached(&site, (20, GROUND));
            let local = |x: i32, y: i32| (x - site.x0, y - site.y0);
            let mut missed = Vec::new();
            for &(x, y, what) in &site.spawns {
                let (x, y) = local(x, y);
                let hers = (VAULT.0..VAULT.1).contains(&x) && (CELLAR..GROUND - 16).contains(&y);
                let floored = matches!(what, Spawn::Creature(_) | Spawn::Chest);
                // (What flies or hangs: whatever's under it.)
                let down = (0..160).step_by(8).any(|d| near(&seen, x, y - d));
                assert!(!(hers && near(&seen, x, y)), "in at {what:?}");
                if floored && !hers && !down {
                    missed.push(format!("{what:?} at {x},{y}"));
                }
            }
            for &(x, y, mark) in &site.markers {
                let (x, y) = local(x, y);
                let hers = mark == SiteMarkerKind::Place("tomb");
                if near(&seen, x, y - 16) || near(&seen, x, y) || near(&seen, x, y - 40) {
                    assert!(!hers, "the vault's open");
                } else if !hers {
                    missed.push(format!("{mark:?} at {x},{y}"));
                }
            }
            assert!(missed.is_empty(), "seed {seed}: not reached: {missed:#?}");
        }
    }

    /// The bars: no way in by the front door, nor into the chapel by the
    /// well, but through the house.
    #[test]
    fn its_barred_doors_open_from_the_east_only() {
        let site = manor(1);
        let bars: Vec<(i32, i32)> = [(544, GROUND), (704, CHAPEL)].into();
        for (x, y) in &bars {
            for v in 0..48 {
                assert_eq!(site.cell_at(site.x0 + x, site.y0 + y + v).unwrap().0, M::BarredDoor);
            }
        }
        // Without the ways in, the gate's side is cut off from the house.
        let mut sealed = manor(1);
        for (x0, x1, y0, y1) in [(480, 536, GROUND - 12, GROUND), (WELL - 24, WELL + 24, GROUND - 12, GROUND), (168, 216, GROUND - 8, GROUND)] {
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y * sealed.w + x) as usize;
                    sealed.fg[i] = M::CryptStone;
                }
            }
        }
        let seen = reached(&sealed, (20, GROUND));
        assert!(near(&seen, 520, GROUND) && !near(&seen, 740, GROUND) && !near(&seen, 640, CELLAR), "in by the front door");
        assert!(near(&reached(&sealed, (2760, GROUND)), 20, GROUND), "out by it");
    }

    /// The vault's whole: its stone all round, but for the door.
    #[test]
    fn nothing_but_vault_stone_is_round_the_vault() {
        for seed in 1..=4 {
            let site = manor(seed);
            let y = CELLAR + 24;
            let (a, b) = VAULT;
            for v in y - 16..y + 80 {
                for u in a - 16..b + 16 {
                    let inside = (a..b).contains(&u) && (y..y + 64).contains(&v);
                    let way = (b..b + 16).contains(&u) && (y..y + 48).contains(&v);
                    let fg = site.cell_at(site.x0 + u, site.y0 + v).unwrap().0;
                    if way {
                        assert!(u >= b + 8 || fg == M::VaultDoor, "no door at {u},{v}");
                    } else if !inside {
                        assert_eq!(fg, M::VaultStone, "at {u},{v}");
                    }
                }
            }
        }
    }

    /// Nobody's in a wall, nor two on one cell; and it's not a crowd, nor
    /// empty.
    #[test]
    fn everyone_has_room() {
        for seed in 1..=4 {
            let site = manor(seed);
            let mut at = HashSet::new();
            let mut n = 0;
            let mut walled = Vec::new();
            for &(x, y, what) in &site.spawns {
                assert!(at.insert((x, y)), "two at {},{}", x - site.x0, y - site.y0);
                if let Spawn::Creature(who) = what {
                    n += 1;
                    if (2..38).any(|v| (-6..6).any(|u| site.cell_at(x + u, y + v).unwrap().0.is_solid())) {
                        walled.push((who, x - site.x0, y - site.y0));
                    }
                }
            }
            assert!(walled.is_empty(), "seed {seed}: in a wall: {walled:?}");
            assert!((60..=80).contains(&n), "{n} of them");
        }
    }

    /// Water in the cistern and the mine stays where it is.
    #[test]
    fn its_water_is_held() {
        for seed in 1..=4 {
            let site = manor(seed);
            for y in 1..site.h - 1 {
                for x in 1..site.w - 1 {
                    let at = |u: i32, v: i32| site.fg[(v * site.w + u) as usize];
                    if at(x, y) == M::Water {
                        for (u, v) in [(x - 1, y), (x + 1, y), (x, y - 1)] {
                            assert!(at(u, v) == M::Water || at(u, v).is_solid() || at(u, v) == M::Platform, "it runs out at {u},{v} into {:?}", at(u, v));
                        }
                    }
                }
            }
        }
    }
}
