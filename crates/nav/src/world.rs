//! The cell world as bodies see it (`Grid`: the game's collisions go
//! through this too) and as the planner does (`NavWorld`). Unloaded chunks
//! are solid.

use glam::Vec2;
use platypus_physics::{Grid, Occupancy};
use platypus_sim::{CellPos, Kind, World};

use crate::NavWorld;

/// The cell world, as bodies and the planner see it.
pub struct WorldGrid<'a>(pub &'a World);

/// The cell world as one who opens doors sees it (`opens`: the door's
/// material): a shut one's no wall to them, unless a player built it.
pub struct ByDoors<'a> {
    pub grid: WorldGrid<'a>,
    pub opens: Option<platypus_sim::MaterialId>,
}

impl<'a> ByDoors<'a> {
    pub fn new(world: &'a World, opens: bool) -> ByDoors<'a> {
        ByDoors { grid: WorldGrid(world), opens: opens.then(|| world.materials().id("door")).flatten() }
    }

    #[inline]
    fn door(&self, x: i32, y: i32) -> bool {
        self.opens.is_some_and(|m| self.grid.0.get(CellPos::new(x, y)).is_some_and(|c| c.material == m && c.marks & platypus_sim::cell::marks::PLAYER_BUILT == 0))
    }
}

impl Grid for ByDoors<'_> {
    #[inline]
    fn grip(&self, x: i32, y: i32) -> f32 {
        self.grid.grip(x, y)
    }

    #[inline]
    fn occupancy(&self, x: i32, y: i32) -> Occupancy {
        match self.grid.occupancy(x, y) {
            Occupancy::Solid if self.door(x, y) => Occupancy::Empty,
            o => o,
        }
    }
}

impl NavWorld for ByDoors<'_> {
    fn backed(&self, x: i32, y: i32) -> bool {
        self.grid.backed(x, y)
    }

    fn webbed(&self, x: i32, y: i32) -> bool {
        self.grid.webbed(x, y)
    }

    fn solid_cell(&self, x: i32, y: i32) -> Option<(u8, bool)> {
        self.grid.solid_cell(x, y).filter(|_| !self.door(x, y))
    }

    fn harm(&self, x: i32, y: i32) -> u8 {
        self.grid.harm(x, y)
    }

    fn harms(&self, x: i32, y0: i32, out: &mut [u8]) -> bool {
        self.grid.harms(x, y0, out)
    }

    fn solid_column(&self, x: i32, y0: i32, out: &mut [Option<(u8, bool)>]) {
        self.grid.solid_column(x, y0, out);
        if self.opens.is_some() {
            for (i, o) in out.iter_mut().enumerate() {
                *o = o.filter(|_| !self.door(x, y0 + i as i32));
            }
        }
    }

    fn column(&self, x: i32, y0: i32, out: &mut [Occupancy]) {
        self.grid.column(x, y0, out);
        if self.opens.is_some() {
            for (i, o) in out.iter_mut().enumerate() {
                if *o == Occupancy::Solid && self.door(x, y0 + i as i32) {
                    *o = Occupancy::Empty;
                }
            }
        }
    }
}

/// A wall behind this point (the background layer: a cave's wall, a built
/// one, a trunk) to climb on.
pub fn backed(world: &World, at: Vec2) -> bool {
    world.get_bg(CellPos::from_world(at.x, at.y)).is_some_and(|c| world.materials().phys(c.material).kind != Kind::Empty)
}

/// Grip a body gets on something slippery (ice): it slides.
const SLIPPERY_GRIP: f32 = 0.1;

impl Grid for WorldGrid<'_> {
    #[inline]
    fn grip(&self, x: i32, y: i32) -> f32 {
        match self.0.get(CellPos::new(x, y)) {
            Some(c) if self.0.materials().phys(c.material).slippery => SLIPPERY_GRIP,
            _ => 1.0,
        }
    }

    #[inline]
    fn occupancy(&self, x: i32, y: i32) -> Occupancy {
        match self.0.get(CellPos::new(x, y)) {
            None => Occupancy::Solid,
            Some(c) => self.cell_occupancy(x, y, c),
        }
    }
}

impl WorldGrid<'_> {
    #[inline]
    fn cell_occupancy(&self, x: i32, y: i32, c: platypus_sim::Cell) -> Occupancy {
        let occ = self.class(c);
        // Loose light debris (wood chips, broken planks) and light powders (ash,
        // charcoal, guano) floating on top of a denser liquid must never act
        // like a walkable solid bridge or prop up corpses/skeleton remains on
        // the water surface — dunk straight through into liquid!
        if occ == Occupancy::Solid && self.floating_on_liquid(x, y, c) {
            return Occupancy::Liquid;
        }
        // Shallow powder (skeleton ash, charcoal, sand) or loose debris (wood
        // splinters) resting on top of a one-way wooden platform must behave
        // as part of the platform, not turn it into an impassable solid floor
        // that blocks dropping down with S / Down Arrow or jumping up through it.
        if occ == Occupancy::Solid && self.resting_on_platform(x, y, c) {
            return Occupancy::Platform;
        }
        occ
    }

    #[inline]
    fn resting_on_platform(&self, x: i32, y: i32, c: platypus_sim::Cell) -> bool {
        let ph = self.0.materials().phys(c.material);
        let loose_or_powder = ph.kind == Kind::Powder || c.flags & platypus_sim::cell::flags::LOOSE != 0;
        if !loose_or_powder {
            return false;
        }
        for d in 1..=8 {
            let Some(b) = self.0.get(CellPos::new(x, y - d)) else {
                return false;
            };
            let bph = self.0.materials().phys(b.material);
            if bph.platform {
                return true;
            }
            if bph.kind == Kind::Powder || b.flags & platypus_sim::cell::flags::LOOSE != 0 {
                continue;
            }
            return false;
        }
        false
    }

    #[inline]
    fn floating_on_liquid(&self, x: i32, y: i32, c: platypus_sim::Cell) -> bool {
        let ph = self.0.materials().phys(c.material);
        let loose_or_powder = ph.kind == Kind::Powder || c.flags & platypus_sim::cell::flags::LOOSE != 0;
        if !loose_or_powder {
            return false;
        }
        for d in 1..=8 {
            let Some(b) = self.0.get(CellPos::new(x, y - d)) else {
                return false;
            };
            let bph = self.0.materials().phys(b.material);
            if bph.kind == Kind::Liquid && bph.density > ph.density {
                return true;
            }
            if bph.kind == Kind::Static && b.flags & platypus_sim::cell::flags::LOOSE == 0 {
                return false;
            }
            if bph.kind == Kind::Empty {
                return false;
            }
        }
        false
    }
    #[inline]
    fn class(&self, c: platypus_sim::Cell) -> Occupancy {
        // (What's held by something living, a slime's goo: bodies pass
        // through it.)
        if c.flags & platypus_sim::cell::flags::HELD != 0 {
            return Occupancy::Empty;
        }
        match self.0.materials().phys(c.material) {
            p if p.platform => Occupancy::Platform,
            p => match p.kind {
                Kind::Powder if c.vy > 0 => Occupancy::Empty,
                // (As rubble and earth come loose and still falling: the
                // sim moves them as a powder.)
                Kind::Static if c.vy > 0 && c.flags & platypus_sim::cell::flags::LOOSE != 0 => Occupancy::Empty,
                Kind::Static | Kind::Powder => Occupancy::Solid,
                Kind::Liquid => Occupancy::Liquid,
                Kind::Empty | Kind::Gas | Kind::Fire | Kind::Plant => Occupancy::Empty,
            },
        }
    }
}

/// What a cell does to a body touching it (`crate::harm`).
#[inline]
pub fn harm_of(world: &World, x: i32, y: i32, c: platypus_sim::Cell) -> u8 {
    use crate::harm::{ACID, FIRE, MOLTEN};
    if c.is_air() {
        return 0;
    }
    let p = world.materials().phys(c.material);
    // (A flash of gas alight's gone before it could be minded.)
    let hot = if p.kind == Kind::Liquid && p.hot {
        MOLTEN
    } else if (p.kind == Kind::Fire && !p.ignites_gas) || c.flags & platypus_sim::cell::flags::BURNING != 0 {
        FIRE
    } else if c.heat > 60 && world.climate().ambient(x, y) + c.heat as i32 > platypus_sim::hazard::HARMFUL_CONTACT {
        // (Rock hot enough to burn: a crust on lava, what a fire's left.)
        FIRE
    } else {
        0
    };
    hot | if p.corrosive > 0 { ACID } else { 0 }
}

impl NavWorld for WorldGrid<'_> {
    #[inline]
    fn harm(&self, x: i32, y: i32) -> u8 {
        self.0.get(CellPos::new(x, y)).map_or(0, |c| harm_of(self.0, x, y, c))
    }

    fn harms(&self, x: i32, y0: i32, out: &mut [u8]) -> bool {
        let chunk = platypus_sim::CHUNK;
        let (mut i, mut any) = (0, 0);
        while i < out.len() {
            let y = y0 + i as i32;
            let p = CellPos::new(x, y);
            let run = ((chunk - y.rem_euclid(chunk)) as usize).min(out.len() - i);
            match self.0.chunk(p.chunk()) {
                None => out[i..i + run].fill(0),
                Some(c) => {
                    let (lx, ly) = p.local();
                    for k in 0..run {
                        out[i + k] = harm_of(self.0, x, y + k as i32, c.get(lx, ly + k));
                        any |= out[i + k];
                    }
                }
            }
            i += run;
        }
        any != 0
    }

    fn solid_column(&self, x: i32, y0: i32, out: &mut [Option<(u8, bool)>]) {
        let chunk = platypus_sim::CHUNK;
        let mut i = 0;
        while i < out.len() {
            let y = y0 + i as i32;
            let p = CellPos::new(x, y);
            let run = ((chunk - y.rem_euclid(chunk)) as usize).min(out.len() - i);
            match self.0.chunk(p.chunk()) {
                None => out[i..i + run].fill(Some((255, true))),
                Some(c) => {
                    let (lx, ly) = p.local();
                    for k in 0..run {
                        let cell = c.get(lx, ly + k);
                        out[i + k] = (self.cell_occupancy(x, y + k as i32, cell) == Occupancy::Solid).then(|| {
                            let ph = self.0.materials().phys(cell.material);
                            (ph.dig_hardness(), ph.inert)
                        });
                    }
                }
            }
            i += run;
        }
    }

    fn solid_cell(&self, x: i32, y: i32) -> Option<(u8, bool)> {
        match self.0.get(CellPos::new(x, y)) {
            None => Some((255, true)),
            Some(c) if self.cell_occupancy(x, y, c) == Occupancy::Solid => {
                let p = self.0.materials().phys(c.material);
                Some((p.dig_hardness(), p.inert))
            }
            Some(_) => None,
        }
    }

    fn column(&self, x: i32, y0: i32, out: &mut [Occupancy]) {
        let chunk = platypus_sim::CHUNK;
        let mut i = 0;
        while i < out.len() {
            let y = y0 + i as i32;
            let p = CellPos::new(x, y);
            let run = ((chunk - y.rem_euclid(chunk)) as usize).min(out.len() - i);
            match self.0.chunk(p.chunk()) {
                None => out[i..i + run].fill(Occupancy::Solid),
                Some(c) => {
                    let (lx, ly) = p.local();
                    for k in 0..run {
                        out[i + k] = self.cell_occupancy(x, y + k as i32, c.get(lx, ly + k));
                    }
                }
            }
            i += run;
        }
    }

    #[inline]
    fn backed(&self, x: i32, y: i32) -> bool {
        self.0.get_bg(CellPos::new(x, y)).is_some_and(|c| self.0.materials().phys(c.material).kind != Kind::Empty)
    }

    #[inline]
    fn webbed(&self, x: i32, y: i32) -> bool {
        self.0.get(CellPos::new(x, y)).is_some_and(|c| !c.is_air() && self.0.materials().phys(c.material).strung)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use platypus_sim::cell::flags;
    use platypus_sim::{Cell, Chunk, ChunkPos, MaterialTable};

    /// What's falling in a stream is walked through, whatever it's of:
    /// sand, or rock and earth come loose. Come to rest, it's ground.
    #[test]
    fn what_is_still_falling_is_walked_through() {
        let mats = MaterialTable::from_ron(include_str!("../../../assets/data/materials.ron")).unwrap();
        let (sand, stone) = (mats.expect_id("sand"), mats.expect_id("stone"));
        let mut w = World::new(1, std::sync::Arc::new(mats));
        w.insert_chunk(Chunk::filled(ChunkPos::new(0, 0), Cell::AIR));
        let mut put = |x: i32, material, vy: u8, loose: bool| {
            let mut c = Cell::new(material, 128);
            c.vy = vy as _;
            if loose {
                c.flags |= flags::LOOSE;
            }
            w.set(CellPos::new(x, 5), c);
        };
        put(1, sand, 3, false);
        put(2, sand, 0, false);
        put(3, stone, 3, true);
        put(4, stone, 0, true);
        put(5, stone, 0, false);
        let g = WorldGrid(&w);
        let at = |x: i32| g.occupancy(x, 5);
        assert_eq!(at(1), Occupancy::Empty, "sand falling");
        assert_eq!(at(2), Occupancy::Solid, "sand at rest");
        assert_eq!(at(3), Occupancy::Empty, "loose rock falling");
        assert_eq!(at(4), Occupancy::Solid, "loose rock at rest");
        assert_eq!(at(5), Occupancy::Solid, "rock");
    }

    #[test]
    fn floating_powder_and_debris_on_water_are_liquid_not_walkable() {
        let mats = MaterialTable::from_ron(include_str!("../../../assets/data/materials.ron")).unwrap();
        let water = mats.expect_id("water");
        let ash = mats.expect_id("ash");
        let charcoal = mats.expect_id("charcoal");
        let guano = mats.expect_id("guano");
        let wood = mats.expect_id("wood");
        let ice = mats.expect_id("ice");
        let stone = mats.expect_id("stone");
        let sand = mats.expect_id("sand");
        let mut w = World::new(1, std::sync::Arc::new(mats));
        w.insert_chunk(Chunk::filled(ChunkPos::new(0, 0), Cell::AIR));
        // Pool of water in y = 1..=6.
        for x in 1..=8 {
            for y in 1..=6 {
                w.set(CellPos::new(x, y), Cell::new(water, 128));
            }
        }
        // Floating light powders & loose wood on top of water.
        w.set(CellPos::new(1, 7), Cell::new(ash, 128));
        w.set(CellPos::new(1, 8), Cell::new(ash, 128));
        w.set(CellPos::new(2, 7), Cell::new(charcoal, 128));
        w.set(CellPos::new(3, 7), Cell::new(guano, 128));
        let mut chip = Cell::new(wood, 128);
        chip.flags |= flags::LOOSE;
        w.set(CellPos::new(4, 7), chip);
        // Solid anchored ice & planks over water stay walkable!
        w.set(CellPos::new(5, 7), Cell::new(ice, 128));
        w.set(CellPos::new(6, 7), Cell::new(wood, 128));
        // Ash on stone floor stays solid!
        w.set(CellPos::new(7, 6), Cell::new(stone, 128));
        w.set(CellPos::new(7, 7), Cell::new(ash, 128));
        // Sand at the bottom of water (heavier than water) stays solid!
        w.set(CellPos::new(8, 1), Cell::new(sand, 128));

        let g = WorldGrid(&w);
        assert_eq!(g.occupancy(1, 7), Occupancy::Liquid, "ash on water sinks through");
        assert_eq!(g.occupancy(1, 8), Occupancy::Liquid, "stacked ash on water sinks through");
        assert_eq!(g.occupancy(2, 7), Occupancy::Liquid, "charcoal on water sinks through");
        assert_eq!(g.occupancy(3, 7), Occupancy::Liquid, "guano on water sinks through");
        assert_eq!(g.occupancy(4, 7), Occupancy::Liquid, "loose wood chip on water sinks through");
        assert_eq!(g.occupancy(5, 7), Occupancy::Solid, "frozen ice over water stays walkable");
        assert_eq!(g.occupancy(6, 7), Occupancy::Solid, "anchored wood bridge stays walkable");
        assert_eq!(g.occupancy(7, 7), Occupancy::Solid, "ash on solid stone stays solid");
        assert_eq!(g.occupancy(8, 1), Occupancy::Solid, "sand under water stays solid");
    }

    #[test]
    fn powder_and_loose_debris_on_platform_still_allow_dropping_through() {
        let mats = MaterialTable::from_ron(include_str!("../../../assets/data/materials.ron")).unwrap();
        let platform = mats.expect_id("platform");
        let ash = mats.expect_id("ash");
        let wood = mats.expect_id("wood");
        let stone = mats.expect_id("stone");
        let mut w = World::new(1, std::sync::Arc::new(mats));
        w.insert_chunk(Chunk::filled(ChunkPos::new(0, 0), Cell::AIR));
        for x in 2..=14 {
            w.set(CellPos::new(x, 10), Cell::new(platform, 128));
            w.set(CellPos::new(x, 11), Cell::new(ash, 128));
            w.set(CellPos::new(x, 12), Cell::new(ash, 128));
        }
        let mut chip = Cell::new(wood, 128);
        chip.flags |= flags::LOOSE;
        w.set(CellPos::new(6, 13), chip);
        // Real anchored stone block placed on a platform stays Solid!
        w.set(CellPos::new(14, 11), Cell::new(stone, 128));

        let g = WorldGrid(&w);
        assert_eq!(g.occupancy(6, 11), Occupancy::Platform, "ash on platform stays passable platform");
        assert_eq!(g.occupancy(6, 12), Occupancy::Platform, "stacked ash on platform stays passable platform");
        assert_eq!(g.occupancy(6, 13), Occupancy::Platform, "loose wood chip on ash/platform stays passable");
        assert_eq!(g.occupancy(14, 11), Occupancy::Solid, "anchored solid block on platform remains solid");

        // Standing normally holds the body on top; holding down drops cleanly through ash + platform!
        let mut body = platypus_physics::Body::new(Vec2::new(7.0, 17.0), Vec2::new(4.0, 8.0));
        body.vel.y = -40.0;
        let c = platypus_physics::move_and_collide(&g, &mut body, 0.1);
        assert!(c.ground, "standing on ash-covered platform catches from above");
        assert!(body.pos.y - body.half.y >= 12.9, "feet rest cleanly on top of ash layer");

        body.drop = true;
        for _ in 0..8 {
            body.vel.y = -60.0;
            platypus_physics::move_and_collide(&g, &mut body, 0.05);
        }
        assert!(body.pos.y - body.half.y < 10.0, "holding down drops cleanly through ash and platform (bottom={})", body.pos.y - body.half.y);
    }

    /// A shut door's a wall, but to one who opens doors; one a player built
    /// is a wall to them too. A cell at a time or a column, the same.
    #[test]
    fn a_shut_door_is_no_wall_to_one_who_opens_doors() {
        let mats = MaterialTable::from_ron(include_str!("../../../assets/data/materials.ron")).unwrap();
        let (door, stone) = (mats.expect_id("door"), mats.expect_id("stone"));
        let mut w = World::new(1, std::sync::Arc::new(mats));
        w.insert_chunk(Chunk::filled(ChunkPos::new(0, 0), Cell::AIR));
        let mut built = Cell::new(door, 0);
        built.marks |= platypus_sim::cell::marks::PLAYER_BUILT;
        for y in 0..8 {
            w.set(CellPos::new(5, y), Cell::new(door, 0));
            w.set(CellPos::new(6, y), built);
            w.set(CellPos::new(7, y), Cell::new(stone, 0));
        }
        for (opens, solid) in [(false, [true, true, true]), (true, [false, true, true])] {
            let g = ByDoors::new(&w, opens);
            for (x, solid) in (5..8).zip(solid) {
                let of = if solid { Occupancy::Solid } else { Occupancy::Empty };
                let (mut col, mut dug) = ([Occupancy::Liquid; 8], [None; 8]);
                g.column(x, 0, &mut col);
                g.solid_column(x, 0, &mut dug);
                assert!(col.iter().all(|o| *o == of) && dug.iter().all(|d| d.is_some() == solid), "{x}, opens {opens}");
                assert!((0..8).all(|y| g.occupancy(x, y) == of && g.solid_cell(x, y).is_some() == solid), "{x}, opens {opens}");
            }
        }
    }
}
