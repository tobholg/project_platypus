//! Per-kind update rules. Integer-only; all randomness from `Hood::rng`.
//!
//! A cell that cannot do anything writes nothing, so its region goes to sleep.

use crate::cell::{Cell, flags};
use crate::material::{Kind, MatPhys, MaterialId};
use crate::particles::{Landing, Particle};
use crate::step::{Hood, RowScan};

/// Fall-speed cap; a falling cell moves `fall_cells(vy)` cells per tick
/// (`1 + 3·vy / 8`: 0.375 cells/tick² as particles' `GRAVITY`, at most 12).
/// Must stay well under `MAX_REACH`.
pub(crate) const MAX_FALL: i8 = 30;

/// Cells a falling cell moves this tick at fall speed `vy` (0..=MAX_FALL).
pub(crate) fn fall_cells(vy: i32) -> i32 {
    1 + vy * 3 / 8
}

/// The fall speed (`vy`) of something moving `cells` a tick down: what a
/// landing particle keeps falling at (`fall_cells`' inverse).
pub(crate) fn fall_speed_of(cells: f32) -> i8 {
    ((cells - 1.0).max(0.0) * 8.0 / 3.0).clamp(0.0, MAX_FALL as f32) as i8
}

const NEIGHBOURS: [(i32, i32); 4] = [(0, 1), (0, -1), (-1, 0), (1, 0)];
/// -1 or 1, leaning downwind (`wind` in -1..1).
#[inline]
fn downwind_sign(h: &mut Hood) -> i32 {
    if (h.rng.next_u8() as f32) < 128.0 + h.wind * 110.0 { 1 } else { -1 }
}

const NEIGHBOURS8: [(i32, i32); 8] = [(0, 1), (0, -1), (-1, 0), (1, 0), (-1, 1), (1, 1), (-1, -1), (1, -1)];

/// Heat moves this fraction (/1024) of a temperature difference per tick,
/// scaled by the lower conductivity of the pair (0..255).
const CONDUCTION_DIV: i32 = 1024;
/// Cooling toward ambient per tick, /1024 of the excess: a cell open to the
/// air (or one that burns). Within `RELAX_FLOOR` of ambient it sheds at
/// least 1 °C a tick, so a region's last warmth goes and it sleeps.
const RELAX: i32 = 6;
const RELAX_FLOOR: i32 = 24;
/// Solids and molten matter (that don't burn) are reckoned finer, /`FINE`
/// of a degree. Buried in solid (rock in rock, magma under its crust) they
/// cool this much (/`FINE` of its excess a tick: rock deep in rock
/// barely loses its heat, but to the rock round it, so heat held on rock
/// soaks on out through it, and the glow spreads, as long as it's held).
const FINE: i32 = 8192;
const RELAX_BURIED: i32 = 2;
/// A cell held warm by a neighbour stops updating once it changes slower
/// than this (/`FINE` of a degree a tick: 15 °C a second): a hot cell beside
/// lava settles and sleeps; a front creeping out keeps going.
const SETTLED: i32 = 2048;
/// (What burns: its old band, in whole degrees a tick.)
const EQUILIBRIUM_BAND_BURNS: i32 = 2;
/// Beyond this, heat is clamped.
const HEAT_MIN: i16 = -300;
const HEAT_MAX: i16 = 4000;

pub(crate) fn update_cell(h: &mut Hood, x: i32, y: i32, mut c: Cell) {
    let p = *h.mats.phys(c.material);
    if (c.heat != 0 || p.climate_sensitive) && transition(h, x, y, c, &p) {
        return;
    }
    // (At ambient but past its point there, as water in a freezing land is:
    // it still gives up its latent heat to the cold, held at its point.)
    if c.heat != 0 || p.heat_source || p.climate_sensitive && effective(c.heat, &p, h.ambient(x, y)) != 0 {
        conduct(h, x, y, &mut c, &p);
    }
    // (No air in the void: what was burning goes out.)
    if c.flags & flags::BURNING != 0 && h.airless(y) {
        c.flags &= !flags::BURNING;
        h.set(x, y, c);
    }
    if c.flags & flags::BURNING != 0 && burn(h, x, y, &mut c, &p) {
        return;
    }
    if p.interacts && interact(h, x, y, c, &p) {
        return;
    }
    if let Some((liquid, chance)) = p.springs {
        spring(h, x, y, liquid, chance);
    }
    // (Held by something living: it stays where it's put. Its `life` is
    // how many ticks more it's held unless it's put back: what held it
    // gone, it's let go, and runs.)
    if c.flags & flags::HELD != 0 {
        if c.life == 0 {
            c.flags &= !flags::HELD;
            // Seed loose decay lifetime once released from a living slime so
            // spilled goo evaporates cleanly over 10–18 seconds!
            if p.life_max > 0 {
                let span = (p.life_max - p.life_min) as u32;
                c.life = p.life_min + if span > 0 { (h.rng.next_u32() % (span + 1)) as u8 } else { 0 };
            }
        } else {
            c.life -= 1;
        }
        c.clock = h.clock;
        h.set(x, y, c);
        return;
    }
    let kind = if p.kind == Kind::Static && c.flags & flags::LOOSE != 0 { Kind::Powder } else { p.kind };
    match kind {
        Kind::Powder => {
            let _ = floating(h, x, y, c, true) || fall(h, x, y, c, &p) || slide(h, x, y, c, &p) || settle(h, x, y, c);
        }
        Kind::Liquid => {
            // (A liquid that doesn't last ages as a gas does, still or
            // running, and stays awake while it does: blight goes to mist.)
            if p.life_max != 0 {
                let was = c.life;
                if !age(h, x, y, &mut c, &p) {
                    return;
                }
                if c.life != was {
                    h.set(x, y, c);
                }
                h.wake(x, y);
            }
            let _ = floating(h, x, y, c, false) || fall(h, x, y, c, &p) || slide(h, x, y, c, &p) || flow(h, x, y, c, &p) || settle(h, x, y, c);
        }
        Kind::Gas => gas(h, x, y, c, &p),
        Kind::Fire => fire(h, x, y, c, &p),
        Kind::Plant => plant(h, x, y),
        Kind::Empty | Kind::Static => {}
    }
}

/// Weightless (`Climate::gravity`), a cell that would fall doesn't: it
/// hangs where it is, a liquid as it was put (a blob), a speck of powder
/// on its own drifting a cell now and then (dust in the void; clumped, it
/// keeps still). Where gravity's fading, over open air it falls only now
/// and then (as often as there's gravity), hanging between. True: it's
/// done this tick.
fn floating(h: &mut Hood, x: i32, y: i32, mut c: Cell, drifts: bool) -> bool {
    let g = h.gravity(y);
    if g >= 256 {
        return false;
    }
    let open = |h: &Hood, dx: i32, dy: i32| h.get(x + dx, y + dy).is_some_and(|t| t.is_air());
    if g >= crate::climate::WEIGHTLESS {
        if !open(h, 0, -1) || h.rng.next_u32() % 256 < g {
            return false;
        }
        h.wake(x, y);
        return true;
    }
    if drifts && open(h, 0, -1) && open(h, 0, 1) && open(h, -1, 0) && open(h, 1, 0) {
        let roll = h.rng.next_u32();
        let (dx, dy) = NEIGHBOURS8[(roll >> 8) as usize % 8];
        if roll % DRIFT == 0 && h.get(x + dx, y + dy).is_some_and(|t| t.is_air()) {
            c.vy = 0;
            swap_to(h, x, y, x + dx, y + dy, c);
            return true;
        }
        h.wake(x, y);
    }
    if c.vy != 0 {
        c.vy = 0;
        h.set(x, y, c);
    }
    true
}

/// Weightless powder drifts a cell one tick in this many.
const DRIFT: u32 = 24;

/// Can a cell with physics `mover` move into `target`?
#[inline(always)]
fn passable(h: &Hood, mover: &MatPhys, target: Option<Cell>) -> bool {
    match target {
        None => false,
        Some(t) if t.is_air() => true,
        // (Held by something living: nothing pushes it aside.)
        Some(t) if t.flags & flags::HELD != 0 => false,
        Some(t) => {
            let tp = h.mats.phys(t.material);
            // Plants are crushed by whatever falls or flows into them (but
            // water plants by water).
            tp.kind == Kind::Plant && !(tp.aquatic && mover.kind == Kind::Liquid) || matches!(tp.kind, Kind::Liquid | Kind::Gas | Kind::Fire) && tp.density < mover.density
        }
    }
}

/// Move `c` from (x,y) to (tx,ty); whatever was there takes its place.
/// Something flammable moving into flames catches fire instead of pushing them away.
#[inline(always)]
fn swap_to(h: &mut Hood, x: i32, y: i32, tx: i32, ty: i32, mut c: Cell) {
    let mut displaced = h.get(tx, ty).expect("caller checked the target is loaded");
    if !displaced.is_air() && h.mats.phys(displaced.material).kind == Kind::Plant {
        displaced = Cell::AIR; // crushed
    }
    if !displaced.is_air() && h.mats.phys(displaced.material).kind == Kind::Fire {
        let p = *h.mats.phys(c.material);
        if p.flammability > 0 {
            ignite(h, x, y, &p);
            return;
        }
    }
    c.clock = h.clock;
    displaced.clock = h.clock;
    h.set(tx, ty, c);
    h.set(x, y, displaced);
}

#[inline(always)]
fn spawn(h: &mut Hood, id: MaterialId) -> Cell {
    let mut c = h.mats.spawn(id, &mut h.rng);
    c.clock = h.clock;
    c
}

/// Melt, boil, freeze or catch fire at the material's temperatures.
/// Returns true if the cell became something else.
fn transition(h: &mut Hood, x: i32, y: i32, c: Cell, p: &MatPhys) -> bool {
    let t = h.ambient(x, y) + c.heat as i32;
    let catch = h.ignites_at(x, p);
    if t >= catch && c.flags & flags::BURNING == 0 {
        // Warm enough to catch: a chance per tick set by flammability, certain
        // only well above the ignition point. (Certain ignition at the
        // threshold made heat carry every fire across every meadow.)
        // The chance grows with how far above it is: warm wood beside a
        // fire rarely catches from heat alone; wood in a furnace does.
        let excess = (t - catch) as u32;
        let chance = ((p.flammability.max(1) as u32 * 16 * excess.min(HEAT_RAMP) / HEAT_RAMP) as f32 * h.catch_share(x, p)).max(1.0) as u32;
        if t >= catch + SURE_IGNITION_MARGIN || h.rng.chance4096(chance) {
            ignite(h, x, y, p);
            return true;
        }
        h.wake(x, y);
    }
    let (into, past, latent, up) = if t >= p.above_at as i32 {
        (p.above_into, t - p.above_at as i32, p.latent as i32, true)
    } else if t <= p.below_at as i32 {
        (p.below_into, p.below_at as i32 - t, p.latent_below as i32, false)
    } else {
        return false;
    };
    // Latent heat: held at the point (`effective`), it takes in (or gives
    // up) that much heat before it changes; till then it waits, awake.
    if past < latent {
        h.wake(x, y);
        return false;
    }
    let mut n = spawn(h, into);
    // Keep the heat (molten stone is hot), less what the change took (or
    // plus what it gave), unless the new material pins its own.
    if !h.mats.phys(into).heat_source {
        let spent = if up { -latent } else { latent };
        n.heat = (c.heat as i32 + spent).clamp(HEAT_MIN as i32, HEAT_MAX as i32) as i16;
    }
    h.set(x, y, n);
    note_if_solid_lost(h, x, y, p, into);
    true
}

/// A solid turned into something that isn't: whatever it held up may now hang
/// free. Or something turned solid (a drop of magma crusting to basalt in
/// the air, molten gold setting): it's looked at the same way, so what set
/// with nothing under it falls.
#[inline]
fn note_if_solid_lost(h: &mut Hood, x: i32, y: i32, was: &MatPhys, now: MaterialId) {
    if (was.kind == Kind::Static) != (h.mats.phys(now).kind == Kind::Static) {
        h.note_broken(x, y);
    }
}

/// Over this many °C above its ignition point the chance to catch from heat
/// ramps up to the full rate (flammability /256 per tick).
const HEAT_RAMP: u32 = 60;
/// Above its ignition point by this much (°C), a material always catches.
const SURE_IGNITION_MARGIN: i32 = 250;
/// Flaming neighbours a flame needs to keep going for sure.
const COMPANY: u32 = 2;
/// Flaming neighbours a burning cell needs before it throws embers.
const BLAZE: u32 = 4;
/// Chance /256 per tick that a burning cell with air above throws an ember.
const EMBER_CHANCE: u8 = 3;
/// Heat a burning cell holds (it glows, and heats its neighbours).
const BURN_HEAT: i16 = 650;

/// An isolated wisp burns but cannot excavate rock. Check only when a
/// gas wins its detonation roll, before that cell turns to flame. A
/// four-connected sample keeps gas on opposite sides of a wall separate.
pub(crate) fn dense_gas(mut same: impl FnMut(i32, i32) -> bool) -> bool {
    const NEED: usize = 24;
    let mut queue = [(0i32, 0i32); NEED];
    let mut seen = [false; 81];
    seen[40] = true;
    let (mut head, mut tail) = (0, 1);
    while head < tail {
        let (x, y) = queue[head];
        head += 1;
        for (dx, dy) in NEIGHBOURS {
            let (a, b) = (x + dx, y + dy);
            if a.abs() > 4 || b.abs() > 4 {
                continue;
            }
            let i = ((b + 4) * 9 + a + 4) as usize;
            if !std::mem::replace(&mut seen[i], true) && same(a, b) {
                queue[tail] = (a, b);
                tail += 1;
                if tail == NEED {
                    return true;
                }
            }
        }
    }
    false
}

/// Set a cell on fire. Gases flash into flame; everything else starts burning
/// in place (`flags::BURNING`). Explosive materials sometimes blow up too.
pub(crate) fn ignite(h: &mut Hood, x: i32, y: i32, p: &MatPhys) {
    let Some(mut c) = h.get(x, y) else { return };
    if let Some(ex) = p.explodes
        && h.rng.chance(ex.chance)
        && (p.kind != Kind::Gas || dense_gas(|dx, dy| {
            // Stay inside the job's owned read area even at the end of a spread.
            let allowed = |i| (-crate::coords::MAX_REACH..crate::coords::CHUNK + crate::coords::MAX_REACH).contains(&i);
            allowed(x + dx) && allowed(y + dy) && h.get(x + dx, y + dy).is_some_and(|n| n.material == c.material)
        }))
    {
        h.request_explosion(x, y, ex);
    }
    if matches!(p.kind, Kind::Gas | Kind::Fire) {
        if p.kind == Kind::Gas {
            h.flashes.push((h.origin.offset(x, y), c.material));
        }
        let flame = spawn(h, h.mats.flame_for(p));
        h.set(x, y, flame);
        return;
    }
    if c.flags & flags::BURNING != 0 {
        return;
    }
    c.flags |= flags::BURNING;
    c.life = p.burn_time;
    c.heat = c.heat.max(BURN_HEAT);
    h.set(x, y, c);
}

/// Chance /4096 per tick that a burning cell lights a neighbour of material
/// `p` at vertical offset `dy`. Heat rises: fire catches upward much more
/// readily than sideways or down.
#[inline]
fn spread_chance(p: &MatPhys, dy: i32) -> u32 {
    let s = p.spread as u32;
    match dy {
        1.. => s * 2,
        0 => s,
        _ => s / 2,
    }
}

/// Flaming neighbours of a burning cell (8 around, same layer; smouldering,
/// charred ones don't count). How big the fire is right here: below
/// `COMPANY` a flame is on its own and may fizzle (`MatPhys::fizzles`);
/// from `BLAZE` it throws embers.
fn flaming_around(h: &Hood, x: i32, y: i32, back: bool) -> u32 {
    NEIGHBOURS8
        .iter()
        .filter(|&&(dx, dy)| {
            let n = if back { h.get_bg(x + dx, y + dy) } else { h.get(x + dx, y + dy) };
            n.is_some_and(|n| n.flags & flags::BURNING != 0 && !h.mats.is_charred(n))
        })
        .count() as u32
}

/// Fire in the playfield heats the background behind and beside it.
fn ignite_background_near(h: &mut Hood, x: i32, y: i32) {
    for (dx, dy) in [(0, 0), (0, 1), (-1, 0), (1, 0)] {
        heat_bg(h, x + dx, y + dy, FLAME_HEAT);
    }
}

/// Background fire is heat-driven (SPEC §3.8). Background cells hold heat
/// (relative to ambient) but don't conduct it; fire moves by radiating it.
/// A hot cell cools back toward ambient, 1/`BG_COOL` of its heat a tick.
const BG_COOL: i32 = 32;
/// A burning cell keeps itself this hot a tick (combustion); alone, it
/// settles at ~`SELF_HEAT` × `BG_COOL` (144 °C over ambient): below
/// `SUSTAIN`, so a lone flame may go out.
const SELF_HEAT: i32 = 3;
/// Below this (°C over ambient) a flame may go out (`MatPhys::fizzles`).
const SUSTAIN: i32 = 250;
/// Above this, it's a blaze: embers.
const BLAZE_HEAT: i32 = 420;
/// Heat flames in the playfield give the background behind and beside them.
const FLAME_HEAT: i16 = 5;
const BG_MAX_HEAT: i32 = 1200;
/// Above this a background fire burns through its fuel twice as fast.
const FIERCE_HEAT: i32 = 1100;
const RAD_BASE: i32 = 1;
const RAD_DIV: i32 = 3;

/// Heat a burning cell of `p` radiates to a neighbour `dy` above (per tick):
/// hotter-burning materials more, twice upward, half downward.
#[inline]
fn radiated(p: &MatPhys, charred: bool, dy: i32) -> i32 {
    let base = RAD_BASE + p.flammability as i32 / RAD_DIV; // wood 3, leaves 7
    let base = if charred { base / 2 } else { base };
    match dy {
        1.. => base * 2,
        0 => base,
        _ => base / 2,
    }
}

/// Add heat to a background cell (fire in front, a heat gun, an ember).
pub(crate) fn heat_bg(h: &mut Hood, x: i32, y: i32, amount: i16) {
    let Some(mut b) = h.get_bg(x, y) else { return };
    if b.is_air() {
        return;
    }
    b.heat = (b.heat as i32 + amount as i32).clamp(-300, BG_MAX_HEAT) as i16;
    h.set_bg(x, y, b);
}

/// One tick of a hot or burning background cell.
pub(crate) fn background(h: &mut Hood, x: i32, y: i32, mut b: Cell) {
    let bp = *h.mats.phys(b.material);
    let front = h.get(x, y);
    let burning = b.flags & flags::BURNING != 0;
    // Water in front puts it out and cools it.
    if let Some(f) = front
        && !f.is_air()
    {
        let fp = *h.mats.phys(f.material);
        if fp.kind == Kind::Liquid && fp.flammability == 0 && !fp.hot {
            // Water in front puts it out and quenches it to ambient. (Only
            // written when that changes something, or a wall behind a pond
            // would be rewritten every tick and its region never sleep.)
            let cooled = Cell { flags: b.flags & !flags::BURNING, heat: 0, ..b };
            if cooled != b {
                h.set_bg(x, y, cooled);
            }
            return;
        }
        if burning && fp.flammability > 0 && f.flags & flags::BURNING == 0 && h.rng.chance(fp.flammability) {
            ignite(h, x, y, &fp);
        }
    }
    // Cooling toward ambient.
    let mut heat = b.heat as i32;
    heat -= if heat > 0 { (heat / BG_COOL).max(1) } else if heat < 0 { (heat / BG_COOL).min(-1) } else { 0 };
    if !burning {
        b.heat = heat as i16;
        let t = h.ambient(x, y) + heat;
        let catch = h.ignites_at(x, &bp);
        if bp.flammability > 0 && t >= catch {
            let excess = (t - catch) as u32;
            let chance = ((bp.flammability.max(1) as u32 * 16 * excess.min(HEAT_RAMP) / HEAT_RAMP) as f32 * h.catch_share(x, &bp)).max(1.0) as u32;
            if t >= catch + SURE_IGNITION_MARGIN || h.rng.chance4096(chance) {
                b.flags |= flags::BURNING;
                b.life = bp.burn_time;
            }
        }
        h.set_bg(x, y, b);
        return;
    }
    let charred = h.mats.is_charred(b);
    // Only what carries load (wood, not leaves) can bring anything down when
    // it chars or burns away: leaves would ask for a support check twice
    // each as a canopy burns.
    let carries = bp.kind != Kind::Plant;
    heat = (heat + SELF_HEAT).min(BG_MAX_HEAT);
    // A flame that isn't kept hot may go out (smouldering wood glows on).
    if !charred && heat < SUSTAIN && bp.fizzles > 0 && h.rng.chance4096(bp.fizzles as u32) {
        b.flags &= !flags::BURNING;
        b.heat = heat as i16;
        h.set_bg(x, y, b);
        // It carries weight again: check what's around.
        if carries {
            h.note_broken_bg(x, y);
        }
        return;
    }
    // Radiate into the neighbours.
    for (dx, dy) in NEIGHBOURS8 {
        let Some(n) = h.get_bg(x + dx, y + dy) else { continue };
        if n.is_air() {
            continue;
        }
        heat_bg(h, x + dx, y + dy, radiated(&bp, charred, dy) as i16);
    }
    b.heat = heat as i16;
    // Flames into the air in front, more the hotter it is here.
    if !charred && front.is_some_and(|f| f.is_air()) && h.rng.chance((heat / 12).clamp(4, 60) as u8) {
        let flame = spawn(h, h.mats.fire());
        h.set(x, y, flame);
    }
    // Only a blaze throws embers.
    if !charred && heat > BLAZE_HEAT && h.rng.chance(EMBER_CHANCE / 2 + 1) && h.get(x, y + 1).is_some_and(|a| a.is_air()) {
        let vx = (h.rng.next_u8() as f32 / 255.0 - 0.5) * 1.35 + h.wind * 0.45;
        let vy = 0.52 + h.rng.next_u8() as f32 / 255.0 * 0.75;
        let life = 40 + h.rng.next_u8() as u16 / 2;
        let ember = Particle { gravity: 0.06, ..Particle::new(h.centre(x, y + 1), [vx, vy], b, life, Landing::Ember) };
        h.emit(ember);
    }
    // The hotter it burns the faster it eats itself: at full heat (the heart
    // of a blaze, a lightning-struck trunk) twice as fast.
    if h.tick.is_multiple_of(if heat >= FIERCE_HEAT { 2 } else { 4 }) {
        if b.life == 0 {
            h.set_bg(x, y, Cell::AIR);
            h.note_gone_bg(x, y, b);
            if carries {
                h.note_broken_bg(x, y);
            } else {
                h.note_scorched_bg(x, y);
            }
            crumble_scraps(h, x, y);
            // Some of what's left (charcoal from wood) drops out in front, a
            // third as often as in the playfield: a burnt forest leaves some,
            // not a carpet.
            if bp.burns_into != MaterialId::AIR
                && h.rng.chance(bp.burns_into_chance / 3)
                && h.get(x, y).is_some_and(|f| f.is_air())
            {
                let mut left = spawn(h, bp.burns_into);
                left.heat = (heat / 2) as i16;
                h.set(x, y, left);
            }
            return;
        }
        b.life -= 1;
        // Charred through: it stops holding things up, so check what it held.
        if carries && b.life + 1 == bp.charred_life {
            h.note_broken_bg(x, y);
        }
    }
    h.set_bg(x, y, b);
}

/// A background scrap with at most this many neighbours comes apart when
/// the fire beside it burns out; looked for this far from where it did.
const SCRAP_MOST: usize = 1;
const SCRAP_REACH: i32 = 6;

/// A background cell burnt away: a flammable scrap beside it left with at
/// most `SCRAP_MOST` neighbours comes apart, and a scrap beside that, and
/// so on. Fire spreads from cell to cell and can leave the last few of a
/// wall unlit, and a built wall (planks) never falls: a burnt house left
/// specks hanging in the air.
fn crumble_scraps(h: &mut Hood, x: i32, y: i32) {
    let mut todo = vec![(x, y)];
    while let Some((cx, cy)) = todo.pop() {
        for (dx, dy) in NEIGHBOURS8 {
            let (nx, ny) = (cx + dx, cy + dy);
            if (nx - x).abs() > SCRAP_REACH || (ny - y).abs() > SCRAP_REACH {
                continue;
            }
            let Some(n) = h.get_bg(nx, ny) else { continue };
            if n.is_air() || h.mats.phys(n.material).flammability == 0 {
                continue;
            }
            // (Unloaded counts as held.)
            let held = NEIGHBOURS8.iter().filter(|(ex, ey)| h.get_bg(nx + ex, ny + ey).is_none_or(|m| !m.is_air())).count();
            if held <= SCRAP_MOST {
                h.set_bg(nx, ny, Cell::AIR);
                h.note_gone_bg(nx, ny, n);
                todo.push((nx, ny));
            }
        }
    }
}

/// One tick of a burning cell. Returns true if it burned out (replaced).
fn burn(h: &mut Hood, x: i32, y: i32, c: &mut Cell, p: &MatPhys) -> bool {
    // Doused: a non-flammable, non-hot liquid touching it (water, not oil or
    // lava). Not from below if it's a liquid itself: burning oil floats on
    // the water it burns on.
    for (dx, dy) in NEIGHBOURS {
        if dy < 0 && p.kind == Kind::Liquid {
            continue;
        }
        if let Some(n) = h.get(x + dx, y + dy)
            && !n.is_air()
        {
            let np = h.mats.phys(n.material);
            if np.kind == Kind::Liquid && np.flammability == 0 && !np.hot {
                // Put out after charring: what's left is charcoal.
                if h.mats.is_charred(*c) && p.chars_into != MaterialId::AIR {
                    let mut coal = spawn(h, p.chars_into);
                    coal.heat = c.heat.min(120);
                    h.set(x, y, coal);
                    return true;
                }
                c.flags &= !flags::BURNING;
                c.heat = c.heat.min(120);
                h.set(x, y, *c);
                return false;
            }
        }
    }
    // A lone flame on a log may just go out (charred wood left as charcoal).
    if p.fizzles > 0 && h.rng.chance4096(p.fizzles as u32) && flaming_around(h, x, y, false) < COMPANY {
        if h.mats.is_charred(*c) && p.chars_into != MaterialId::AIR {
            let mut coal = spawn(h, p.chars_into);
            coal.heat = c.heat.min(150);
            h.set(x, y, coal);
            h.note_broken(x, y);
            return true;
        }
        c.flags &= !flags::BURNING;
        c.heat = c.heat.min(150);
        h.set(x, y, *c);
        h.note_broken(x, y);
        return false;
    }
    // Charred, it smoulders: no more flames, no more spreading.
    let flaming = !h.mats.is_charred(*c);
    // Spread, diagonals included (flames lick around corners), mostly upward.
    for (dx, dy) in NEIGHBOURS8 {
        if !flaming {
            break;
        }
        let Some(n) = h.get(x + dx, y + dy) else { continue };
        if n.is_air() || n.flags & flags::BURNING != 0 {
            continue;
        }
        let np = *h.mats.phys(n.material);
        if np.flammability > 0 && h.rng.chance4096((spread_chance(&np, dy) as f32 * h.spread_share(x + dx, &np)) as u32) {
            ignite(h, x + dx, y + dy, &np);
        }
    }
    if flaming {
        ignite_background_near(h, x, y);
    }
    // Flames and smoke into the air around it, mostly upward.
    let (dx, dy) = [(0, 1), (0, 1), (-1, 0), (1, 0)][(h.rng.next_u32() % 4) as usize];
    if flaming && h.get(x + dx, y + dy).is_some_and(|a| a.is_air()) {
        let roll = h.rng.next_u8();
        let puff = if roll < 70 { Some(h.mats.fire()) } else if roll < 82 { h.mats.id("smoke") } else { None };
        if let Some(m) = puff.filter(|m| *m != MaterialId::AIR) {
            let cell = spawn(h, m);
            h.set(x + dx, y + dy, cell);
        }
    }
    // Embers: burning specks thrown up that can start fires where they land.
    // Only a blaze throws embers, not a lone flame.
    if flaming && h.rng.chance(EMBER_CHANCE) && h.get(x, y + 1).is_some_and(|a| a.is_air()) && flaming_around(h, x, y, false) >= BLAZE {
        let vx = (h.rng.next_u8() as f32 / 255.0 - 0.5) * 1.35;
        let vy = 0.52 + h.rng.next_u8() as f32 / 255.0 * 0.75;
        let life = 40 + h.rng.next_u8() as u16 / 2;
        let ember = Particle { gravity: 0.06, ..Particle::new(h.centre(x, y + 1), [vx, vy], *c, life, Landing::Ember) };
        h.emit(ember);
    }
    // Burn down.
    if h.tick.is_multiple_of(4) {
        if c.life == 0 {
            let into = if h.rng.chance(p.burns_into_chance) { p.burns_into } else { MaterialId::AIR };
            let mut left = spawn(h, into);
            left.heat = c.heat / 2;
            h.set(x, y, left);
            note_if_solid_lost(h, x, y, p, into);
            return true;
        }
        c.life -= 1;
        // Charred through: it stops holding things up, so check what it held.
        if c.life + 1 == p.charred_life && p.kind == Kind::Static {
            h.note_broken(x, y);
        }
    }
    c.heat = c.heat.max(BURN_HEAT);
    h.set(x, y, *c);
    false
}

/// Heat flow. Each warm cell *pulls* toward its neighbours' temperatures and
/// cools toward ambient, writing only itself, so a region at equilibrium stops
/// writing and sleeps. A neighbour still at ambient is seeded once so it
/// starts taking part. Each pair moves the same heat both ways (each by its
/// own `capacity`), so what one cell gives the other takes: water on molten
/// metal soaks its heat up, held at 100 °C while it boils (`effective`), and
/// carries it off as steam.
fn conduct(h: &mut Hood, x: i32, y: i32, c: &mut Cell, p: &MatPhys) {
    let before = c.heat;
    if p.heat_source {
        c.heat = p.heat;
    }
    let amb = h.ambient(x, y);
    let mut delta = 0i32;
    // (Heat holds and moves as energy in what doesn't burn: rock, sand, ore,
    // metal, magma, water. What burns, flames and gases keep heat's old
    // rules: each neighbour's share rounded down, cooling at least a degree
    // a tick; wood barely carries heat, and fire's balance (a lone flame
    // fizzles, a blaze takes) rests on it.)
    let burns = p.flammability > 0 || matches!(p.kind, Kind::Fire | Kind::Gas) || c.flags & flags::BURNING != 0;
    // (Solids and molten matter buried in solid barely lose heat but to what
    // they touch.)
    let soaks = matches!(p.kind, Kind::Static | Kind::Powder) || p.kind == Kind::Liquid && p.hot;
    let me = effective(c.heat, p, amb);
    let mut shares = 0i32;
    let mut inflow = false;
    let mut open = false;
    for (dx, dy) in NEIGHBOURS {
        let (nx, ny) = (x + dx, y + dy);
        let Some(mut n) = h.get(nx, ny) else { continue };
        if n.is_air() {
            open = true;
            continue; // air holds no heat; hot gases and fire carry it instead
        }
        let np = h.mats.phys(n.material);
        let k = p.conductivity.min(np.conductivity) as i32;
        if k == 0 {
            continue;
        }
        if n.heat == 0 && !np.heat_source {
            // Seed only if the neighbour will then keep pulling enough to stay
            // warm; a seed of 1 would cool straight back to 0 and be re-seeded forever.
            let seed = (me * k / CONDUCTION_DIV) as i16;
            if seed.abs() >= 2 {
                n.heat = seed;
                h.set(nx, ny, n);
            }
            continue;
        }
        // A source always reads as its fixed temperature, whatever it stores.
        let nh = if np.heat_source { np.heat as i32 } else { effective(n.heat, np, amb) };
        let d = (nh - me) * k;
        inflow |= d > 0 && me >= 0 || d < 0 && me < 0;
        delta += d;
        shares += d / CONDUCTION_DIV;
    }
    if p.heat_source {
        if c.heat != before {
            h.set(x, y, *c); // store the pinned heat once
        }
        return;
    }
    // (Summed, then divided by how much heat a degree of it holds, the
    // remainder rounded at random: a small difference still moves heat now
    // and then, where rounding each neighbour's share down stalled the front
    // a few cells out. Its change unrounded, in /`FINE` of a degree, for
    // whether it's settled.)
    let cap = p.capacity as i32;
    let mut fine = delta * (FINE / CONDUCTION_DIV) * 16 / cap;
    delta = if burns { shares } else { round_div(h, delta * 16, CONDUCTION_DIV * cap) };
    // (Cooling toward ambient goes by its temperature; what it loses comes
    // out of its heat, so a cell holding latent heat at its point gives it
    // up there, freezing, or takes it in, melting in a warm room.)
    let excess = me;
    let storing = me != c.heat as i32;
    let rate = if open || burns || !soaks { RELAX * (FINE / CONDUCTION_DIV) } else { RELAX_BURIED };
    fine -= excess.signum() * excess.abs() * rate * 16 / cap;
    let mut relax = if burns { (excess.abs() * RELAX) >> 10 } else { round_div(h, excess.abs() * rate * 16, FINE * cap) };
    if burns || excess.abs() < RELAX_FLOOR && !storing {
        relax = relax.max(1);
    }
    let relax = relax.min(excess.abs());
    delta -= excess.signum() * relax;
    // Held up by a neighbour and barely moving: call it equilibrium. (Cells
    // update one after another, so near balance they wobble by a degree or two.)
    // (Near ambient, a trickle in smaller than the degree a tick it sheds
    // there is balance too: or it would warm, cool to nothing, be warmed
    // again by its neighbour, round and round, and never sleep.)
    let settled = if excess.abs() < RELAX_FLOOR { FINE } else { SETTLED };
    let held = inflow && if burns { delta.abs() <= EQUILIBRIUM_BAND_BURNS } else { fine.abs() <= settled };
    if held {
        delta = 0;
    }
    let mut heat = (c.heat as i32 + delta).clamp(HEAT_MIN as i32, HEAT_MAX as i32);
    if !storing && heat.signum() != excess.signum() && relax > 0 && !inflow {
        heat = 0; // don't overshoot ambient
    }
    c.heat = heat as i16;
    if c.heat != before {
        h.set(x, y, *c);
    } else if c.heat != 0 && !held && !burns {
        // (Still warm, its change rounded away this tick: it isn't settled,
        // so its region stays awake, or its heat would be stranded there.)
        h.wake(x, y);
    }
}

/// A cell's temperature (over ambient `amb`) as it touches others: held at
/// its melting or boiling point (or freezing point) while it takes in (or
/// gives up) its latent heat; the heat it stores past the point waits to
/// change it (`transition`).
#[inline]
fn effective(heat: i16, p: &MatPhys, amb: i32) -> i32 {
    let mut t = heat as i32;
    if p.latent > 0 && p.above_at != i16::MAX {
        t = t.min(p.above_at as i32 - amb);
    }
    if p.latent_below > 0 && p.below_at != i16::MIN {
        t = t.max(p.below_at as i32 - amb);
    }
    t
}

/// `v / d`, its remainder rounded up with the chance it's of `d` (d > 0).
#[inline]
fn round_div(h: &mut Hood, v: i32, d: i32) -> i32 {
    v.div_euclid(d) + ((h.rng.next_u32() % d as u32) < v.rem_euclid(d) as u32) as i32
}

/// Reactions and contact ignition. Returns true if this cell was transformed.
fn interact(h: &mut Hood, x: i32, y: i32, c: Cell, p: &MatPhys) -> bool {
    let mut pending = false;
    let mats = h.mats;
    let reactions = mats.reactions(c.material);
    for (dx, dy) in NEIGHBOURS {
        let Some(n) = h.get(x + dx, y + dy) else { continue };
        if n.is_air() {
            continue;
        }
        if let Some(r) = reactions.iter().find(|r| r.partner == n.material).copied() {
            let hit = if r.fine > 0 { h.rng.chance4096(r.fine as u32) } else { h.rng.chance(r.chance) };
            if hit {
                let (mut a, mut b) = (spawn(h, r.self_into), spawn(h, r.partner_into));
                // What comes out keeps the heat of what went in (unless it
                // holds its own): lava quenched by water is hot obsidian that
                // boils off the water that lands on it next.
                if !h.mats.phys(r.self_into).heat_source {
                    a.heat = a.heat.max(c.heat);
                }
                if !h.mats.phys(r.partner_into).heat_source {
                    b.heat = b.heat.max(n.heat);
                }
                h.set(x, y, a);
                h.set(x + dx, y + dy, b);
                let np = *h.mats.phys(n.material);
                note_if_solid_lost(h, x, y, p, r.self_into);
                note_if_solid_lost(h, x + dx, y + dy, &np, r.partner_into);
                return true;
            }
            pending = true;
        }
        if let Some(e) = p.eats {
            let np = *h.mats.phys(n.material);
            if matches!(np.kind, Kind::Static | Kind::Powder | Kind::Plant) && !np.inert && np.hardness <= e.hardness {
                // Softer goes faster: dirt in moments, stone slowly.
                let odds = (e.chance as u32 * (e.hardness as u32 + 1 - np.hardness as u32) / (e.hardness as u32 + 1)).max(1) as u8;
                if h.rng.chance(odds) {
                    let eaten = if h.rng.chance(40) { spawn(h, e.spent_into) } else { Cell::AIR };
                    h.set(x + dx, y + dy, eaten);
                    note_if_solid_lost(h, x + dx, y + dy, &np, eaten.material);
                    // (A liquid counts its bites in `life`; a gas's `life`
                    // is its lifetime, so it bites once.)
                    let bites = if p.kind == Kind::Liquid { c.life.saturating_add(1) } else { e.bites };
                    let me = if bites >= e.bites { spawn(h, e.spent_into) } else { Cell { life: bites, ..c } };
                    h.set(x, y, me);
                    return true;
                }
                pending = true;
            }
        }
        if (p.hot || p.ignites_gas) && n.flags & flags::BURNING == 0 {
            let np = *h.mats.phys(n.material);
            if np.flammability > 0 && (p.hot || np.kind == Kind::Gas) {
                if h.rng.chance(np.flammability) {
                    ignite(h, x + dx, y + dy, &np);
                } else {
                    pending = true;
                }
            }
        }
    }
    if pending {
        // Something may still happen here next tick; don't let the region sleep.
        h.wake(x, y);
    }
    false
}

fn fall(h: &mut Hood, x: i32, y: i32, mut c: Cell, p: &MatPhys) -> bool {
    // Thick liquids pour slowly.
    let max_fall = MAX_FALL as i32 * (256 - p.viscosity as i32) / 256;
    let speed = fall_cells((c.vy.max(0) as i32).min(max_fall));
    let mut ty = y;
    for _ in 0..speed {
        let t = h.get(x, ty - 1);
        if !passable(h, p, t) {
            break;
        }
        ty -= 1;
        if !t.is_some_and(|t| t.is_air()) {
            break; // sinking through a fluid: one cell per tick
        }
    }
    if ty == y {
        return false;
    }
    c.vy = (c.vy + 1).min(MAX_FALL);
    c.flags = flags::with_rest(c.flags, 0);
    let m = c.material;
    swap_to(h, x, y, x, ty, c);
    if p.kind == Kind::Liquid {
        fill_from_top(h, x, y, m);
    }
    true
}

/// A still column of liquid over the gap its bottom cell left at (x, y)
/// (down a drain, out sideways, under pressure): the gap's filled from the
/// column's top at once, as if it had sunk a cell, so a draining lake's
/// body sleeps; only its bottom and its surface move. (Its cells are alike.
/// A column deeper than a job may write closes from as high as it can,
/// and that gap the next tick from higher still. A falling stream isn't
/// still, and fills as ever.)
fn fill_from_top(h: &mut Hood, x: i32, y: i32, m: MaterialId) {
    if !h.get(x, y).is_some_and(|c| c.is_air()) {
        return;
    }
    let still = |t: Option<Cell>| t.is_some_and(|t| t.material == m && t.vy == 0);
    let k = (1..=Hood::room(y, 1)).take_while(|&k| still(h.get(x, y + k))).count() as i32;
    if k < 2 {
        return;
    }
    let Some(mut top) = h.get(x, y + k) else { return };
    top.clock = h.clock;
    top.flags = flags::with_rest(top.flags, 0);
    h.set(x, y, top);
    h.set(x, y + k, Cell::AIR);
}

fn slide(h: &mut Hood, x: i32, y: i32, mut c: Cell, p: &MatPhys) -> bool {
    if p.viscosity > 0 && can_slide(h, x, y, p) && h.rng.chance(p.viscosity) {
        // Thick: not this tick, but it isn't at rest either.
        h.wake(x, y);
        return true;
    }
    let d = h.rng.sign();
    for dx in [d, -d] {
        if passable(h, p, h.get(x + dx, y - 1)) {
            c.vy /= 2;
            c.flags = flags::with_rest(c.flags, 0);
            let m = c.material;
            swap_to(h, x, y, x + dx, y - 1, c);
            if p.kind == Kind::Liquid {
                fill_from_top(h, x, y, m);
            }
            return true;
        }
    }
    false
}

/// Chance /256 a tick that a dozing liquid cell moves closer to sleep (it
/// looks again every tick meanwhile; `REST_MAX - REST_LIMIT` steps).
const DOZE: u8 = 16;

/// Furthest a pressured liquid cell pushes through its own kind.
const PRESSURE_REACH: i32 = 72;

/// Distance to the first open cell (air or plant) along the row through
/// cells of `m` only, if there is one within `PRESSURE_REACH`.
///
/// Every cell of a pool's row finds the same end, so the scan is kept for the
/// next cells of the row (`Hood::pressure`; a burst through the row forgets
/// it): a pool kept awake costs a look along each row, not one per cell.
fn through_to_open(h: &mut Hood, x: i32, y: i32, dir: i32, m: MaterialId) -> Option<i32> {
    let slot = (dir > 0) as usize;
    let open = |h: &Hood, t: Cell| t.is_air() || (h.mats.phys(t.material).kind == Kind::Plant && !h.mats.phys(t.material).aquatic);
    // The row's run of this liquid, if this cell is in it (or just behind
    // its start: the run's start is still this liquid, it's the cell that
    // looked), else a new one from here.
    let mut r = match h.pressure[slot] {
        Some(r)
            if r.y == y
                && r.m == m
                && (r.end - x) * dir > 0
                && ((x - r.from) * dir >= 0 || (x == r.from - dir && h.get(r.from, y).is_some_and(|t| t.material == m))) =>
        {
            RowScan { from: if (x - r.from) * dir < 0 { x } else { r.from }, ..r }
        }
        _ => RowScan { y, m, from: x, end: x + dir, end_open: None },
    };
    // Along it until what ends it, or past reach from here.
    // (It moves the cell there: within reach only. A scan that runs out of
    // reach finds nothing: `end_open` stays unknown.)
    while r.end_open.is_none() && (r.end - x) * dir <= PRESSURE_REACH && (r.end - x) * dir <= Hood::room(x, dir) {
        let Some(t) = h.get(r.end, y) else {
            h.pressure[slot] = None;
            return None;
        };
        if open(h, t) {
            r.end_open = Some(true);
        } else if t.material != m {
            r.end_open = Some(false);
        } else {
            r.end += dir;
        }
    }
    h.pressure[slot] = Some(r);
    let d = (r.end - x) * dir;
    // (Still open: something may have fallen into it since it was seen.)
    (r.end_open == Some(true) && d > 1 && d <= PRESSURE_REACH && h.get(r.end, y).is_some_and(|t| open(h, t))).then_some(d)
}

/// Cells of `m` stacked directly above (up to `cap`, and no further than
/// the job can see: a column deeper than a chunk reads past its edge
/// otherwise): the pressure here.
fn depth_above(h: &Hood, x: i32, y: i32, m: MaterialId, cap: i32) -> i32 {
    (1..=cap.min(h.sight_up(y))).take_while(|&k| h.get(x, y + k).is_some_and(|t| t.material == m)).count() as i32
}

/// How far along the surface a liquid looks for lower ground.
const SEEK: i32 = 192;

/// Could it slide down a diagonal? (A thick liquid that waits a tick still
/// counts as moving, so it doesn't flow sideways instead.)
fn can_slide(h: &Hood, x: i32, y: i32, p: &MatPhys) -> bool {
    passable(h, p, h.get(x - 1, y - 1)) || passable(h, p, h.get(x + 1, y - 1))
}

fn flow(h: &mut Hood, x: i32, y: i32, mut c: Cell, p: &MatPhys) -> bool {
    let open_side = |dx: i32| h.get(x + dx, y).is_some_and(|t| t.is_air() || (h.mats.phys(t.material).kind == Kind::Plant && !h.mats.phys(t.material).aquatic));
    if p.viscosity > 0 && (open_side(-1) || open_side(1)) && flags::rest(c.flags) < p.rest_limit && h.rng.chance(p.viscosity) {
        // Thick: not this tick, but it isn't at rest either.
        h.wake(x, y);
        return true;
    }
    let first = if c.flags & flags::FLOW_LEFT != 0 { -1 } else { 1 };
    let reach = p.dispersion.max(1) as i32;
    // Under a column of liquid: pressure pushes it sideways, no budget needed.
    let pressured = h.get(x, y + 1).is_some_and(|a| h.mats.phys(a.material).kind == Kind::Liquid);
    let rest = if pressured { 0 } else { flags::rest(c.flags) };
    for dir in [first, -first] {
        let mut best = 0;
        let mut purposeful = false;
        // Look along the surface for a drop: up to `reach` it goes there;
        // further (up to `SEEK`) it heads that way. Either is purposeful and
        // costs no budget: water that knows where lower ground is doesn't
        // slosh, so it levels fast.
        for i in 1..=SEEK.max(reach).min(h.sight(x, dir)) {
            // Sideways only into air (or plants, which get washed away).
            // Layering (oil over water) happens by sinking; sideways swaps at
            // an interface would never end.
            if !h.get(x + dir * i, y).is_some_and(|t| t.is_air() || (h.mats.phys(t.material).kind == Kind::Plant && !h.mats.phys(t.material).aquatic)) {
                break;
            }
            if i <= reach {
                best = i;
            }
            if passable(h, p, h.get(x + dir * i, y - 1)) {
                // Found a drop: go there (or toward it), fall when there.
                purposeful = true;
                break;
            }
        }
        // Under pressure it pushes through its own kind to open space further
        // along the row (a dam break): the deeper, the further. The gap it
        // leaves is filled from above, so the whole top sinks, not one face.
        if best == 0 && pressured
            && let Some(d) = through_to_open(h, x, y, dir, c.material)
            // Thick liquids hardly feel it: lava slumps, it doesn't burst.
            && d <= (p.dispersion as i32 + depth_above(h, x, y, c.material, PRESSURE_REACH)) * (256 - p.viscosity as i32) / 256
        {
            c.vy = 0;
            let m = c.material;
            swap_to(h, x, y, x + dir * d, y, c);
            fill_from_top(h, x, y, m);
            // (The row isn't what it was.)
            h.pressure = [None; 2];
            return true;
        }
        if best > 0 && (purposeful || rest < p.rest_limit) {
            if dir < 0 { c.flags |= flags::FLOW_LEFT } else { c.flags &= !flags::FLOW_LEFT }
            // Spreading one way is free; only reversing (sloshing) spends the budget.
            let spent = if purposeful || pressured { 0 } else if dir == first { rest } else { rest + 1 };
            c.flags = flags::with_rest(c.flags, spent);
            c.vy = 0;
            swap_to(h, x, y, x + dir * best, y, c);
            return true;
        }
    }
    // Multi-liquid interface realism (budgeted via `rest` so pools still sleep!):
    // 1. Immiscible buoyant slicks (e.g. oil over water): a lighter liquid pinned
    //    beside a heavier liquid slides sideways across the heavier pool's surface
    //    to flatten into a realistic top film.
    // 2. Miscible gentle swirling (similar-density liquids like blood/acid in water):
    //    freshly disturbed cells swirl laterally before settling by density.
    if rest < p.rest_limit && p.viscosity < 140 {
        for dir in [first, -first] {
            let Some(nb) = h.get(x + dir, y) else { continue };
            if nb.is_air() || nb.material == c.material || nb.flags & flags::HELD != 0 {
                continue;
            }
            let np = *h.mats.phys(nb.material);
            if np.kind != Kind::Liquid || np.viscosity >= 160 {
                continue;
            }
            let ddiff = (p.density as i32) - (np.density as i32);
            let spread_on_top = ddiff < -60
                && h.get(x, y - 1).is_some_and(|b| !b.is_air() && h.mats.phys(b.material).kind == Kind::Liquid && h.mats.phys(b.material).density > p.density)
                && h.get(x + dir, y + 1).is_some_and(|a| a.is_air() || h.mats.phys(a.material).density < np.density);
            let reacts = h.mats.reactions(c.material).iter().any(|r| r.partner == nb.material)
                || h.mats.reactions(nb.material).iter().any(|r| r.partner == c.material);
            let swirl_mix = !reacts && ddiff.abs() <= 140 && rest < 4 && h.rng.chance(48);
            if spread_on_top || swirl_mix {
                if dir < 0 { c.flags |= flags::FLOW_LEFT } else { c.flags &= !flags::FLOW_LEFT }
                c.flags = flags::with_rest(c.flags, (rest + 2).min(flags::REST_MAX));
                c.vy = 0;
                swap_to(h, x, y, x + dir, y, c);
                return true;
            }
        }
    }
    // Out of sloshes at a step's edge: doze a while before sleeping, looking
    // again now and then. Water further along may drain (far from here,
    // without waking this cell) and open a drop within reach.
    let open_side = |dx: i32| h.get(x + dx, y).is_some_and(|t| t.is_air());
    if !pressured && p.viscosity < 128 && rest >= p.rest_limit && rest < flags::REST_MAX && (open_side(-1) || open_side(1)) {
        if h.rng.chance(DOZE) {
            c.flags = flags::with_rest(c.flags, rest + 1);
            c.clock = h.clock;
            h.set(x, y, c);
        } else {
            h.wake(x, y);
        }
    }
    false
}

/// A plant needs something under it: ground, or more plant. Otherwise it
/// withers (and the one above it will notice next tick).
/// How far out of a spring its liquid spouts (cells, at most).
const SPOUT: i32 = 6;

/// A spring's liquid comes out falling this fast (`Cell::vy`): gushing,
/// it clears the spout for more.
const GUSH: i8 = 12;

/// A spring pours `rate` cells of its liquid a tick out into what's open
/// beside and under it (air, or a gas it pushes through: its own mist): a
/// spout, up to `SPOUT` cells out, so it falls as a sheet, not a thread.
/// It never sleeps.
fn spring(h: &mut Hood, x: i32, y: i32, liquid: MaterialId, rate: u8) {
    let open = |h: &Hood, x: i32, y: i32| h.get(x, y).is_some_and(|n| n.is_air() || h.mats.phys(n.material).kind == Kind::Gas);
    for _ in 0..rate {
        let (dx, dy) = [(-1, 0), (1, 0), (0, -1)][(h.rng.next_u32() % 3) as usize];
        let out = 1 + (h.rng.next_u32() % SPOUT as u32) as i32;
        // (Out through what it's poured already, to the first open cell.)
        let path = (1..=out).take_while(|&k| open(h, x + dx * k, y + dy * k) || h.get(x + dx * k, y + dy * k).is_some_and(|n| n.material == liquid));
        let far = path.filter(|&k| open(h, x + dx * k, y + dy * k)).last();
        if let Some(k) = far {
            let mut c = spawn(h, liquid);
            c.vy = GUSH;
            h.set(x + dx * k, y + dy * k, c);
        }
    }
    h.wake(x, y);
}

/// A web's silk beside flames catches with this chance a tick (of 256).
const FUSE: u8 = 70;

fn plant(h: &mut Hood, x: i32, y: i32) {
    // Held from below by ground or a plant standing on it; a hanging plant
    // also from above, by ground or the hanging plant it hangs from. (So a
    // hanging plant never holds up what it hangs over, and a web adrift in
    // the air comes apart.)
    let hangs = |c: Cell| h.mats.phys(c.material).hangs;
    let ground = |c: Cell| !c.is_air() && matches!(h.mats.phys(c.material).kind, Kind::Static | Kind::Powder);
    // Strung: pulled from two sides at least (two that aren't beside each
    // other), or in the thick of it.
    let strung = |c: Cell| !c.is_air() && h.mats.phys(c.material).strung;
    if h.get(x, y).is_some_and(strung) {
        const ROUND: [(i32, i32); 8] = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];
        // (Afire, it hangs till it's burnt; beside flames, it goes up: a
        // fuse, faster along it than it runs back.)
        let lit = |c: Cell| !c.is_air() && (c.flags & flags::BURNING != 0 || h.mats.phys(c.material).kind == Kind::Fire);
        if h.get(x, y).is_some_and(lit) {
            return;
        }
        if ROUND.iter().any(|(dx, dy)| h.get(x + dx, y + dy).is_some_and(lit)) {
            if h.rng.chance(FUSE) {
                let p = h.get(x, y).map(|c| *h.mats.phys(c.material));
                if let Some(p) = p {
                    ignite(h, x, y, &p);
                }
            } else {
                h.wake(x, y);
            }
            return;
        }
        let held = ROUND.map(|(dx, dy)| h.get(x + dx, y + dy).is_none_or(|c| ground(c) || strung(c)));
        let apart = (0..8).any(|i| held[i] && (i + 1..8).any(|j| held[j] && ((ROUND[i].0 - ROUND[j].0).abs() > 1 || (ROUND[i].1 - ROUND[j].1).abs() > 1)));
        if !apart {
            h.set(x, y, Cell::AIR);
        }
        return;
    }
    let plant = |c: Cell| !c.is_air() && h.mats.phys(c.material).kind == Kind::Plant;
    let this_hangs = h.get(x, y).is_some_and(hangs);
    let below = h.get(x, y - 1).is_none_or(|b| ground(b) || (plant(b) && !hangs(b)));
    let above = this_hangs && h.get(x, y + 1).is_none_or(|a| ground(a) || (plant(a) && hangs(a)));
    let supported = below || above;
    if !supported {
        h.set(x, y, Cell::AIR);
    }
}

/// Could not move: drop any fall speed. Writes only if something changed.
fn settle(h: &mut Hood, x: i32, y: i32, mut c: Cell) -> bool {
    if c.vy != 0 {
        c.vy = 0;
        c.clock = h.clock;
        h.set(x, y, c);
    }
    true
}

/// Advance life by one decay step. Returns false if the cell expired (already replaced).
fn age(h: &mut Hood, x: i32, y: i32, c: &mut Cell, p: &MatPhys) -> bool {
    if p.life_max == 0 || !h.tick.is_multiple_of(p.decay_every as u64) {
        return true;
    }
    if c.life == 0 {
        let id = if h.rng.chance(p.decays_into_chance) { p.decays_into } else { MaterialId::AIR };
        if id == MaterialId::AIR && p.vapour {
            // Faded, not gone: it rises to the clouds.
            h.note_vapour(x);
        }
        let into = spawn(h, id);
        h.set(x, y, into);
        return false;
    }
    c.life -= 1;
    true
}

fn gas(h: &mut Hood, x: i32, y: i32, mut c: Cell, p: &MatPhys) {
    let before = c;
    if !age(h, x, y, &mut c, p) {
        return;
    }
    let free = |h: &Hood, tx: i32, ty: i32| h.get(tx, ty).is_some_and(|t| t.is_air());
    // (A gas that drifts neither rises nor sinks: now and then a step any
    // way that's open, so a cloud spreads and thins where it was let out.
    // Awake either way: it ages. Weightless, every gas does.)
    if p.drifts || h.gravity(y) < crate::climate::WEIGHTLESS {
        let roll = h.rng.next_u32();
        let (dx, dy) = NEIGHBOURS8[(roll >> 3) as usize % 8];
        if roll & 3 == 0 && free(h, x + dx, y + dy) {
            return swap_to(h, x, y, x + dx, y + dy, c);
        }
        c.clock = h.clock;
        h.set(x, y, c);
        return;
    }
    let d = downwind_sign(h);
    // (A heavy gas does all this the other way up: it sinks.)
    let up = if p.heavy { -1 } else { 1 };
    // Rise unevenly. If every cell of a cloud moved every tick, whole rows
    // would move in lockstep and a thick cloud would show as horizontal
    // stripes. Some ticks a cell hovers or drifts sideways instead (mostly
    // downwind), so a cloud churns and billows. Only while it can still rise:
    // gas with nowhere to go writes nothing and sleeps (sealed methane pockets).
    let roll = h.rng.next_u32() & 255;
    let rising = free(h, x, y + up) || free(h, x - 1, y + up) || free(h, x + 1, y + up);
    if roll < 96 && rising {
        let dx = if roll < 72 { d } else { -d };
        if roll < 88 && free(h, x + dx, y) {
            return swap_to(h, x, y, x + dx, y, c);
        }
        // Hover, but stay awake.
        c.clock = h.clock;
        h.set(x, y, c);
        return;
    }
    // Billow: often drift up diagonally rather than rising in single file.
    let side = if h.rng.chance(170) { d } else { -d };
    if h.rng.chance(100) && free(h, x + side, y + up) {
        return swap_to(h, x, y, x + side, y + up, c);
    }
    if free(h, x, y + up) {
        return swap_to(h, x, y, x, y + up, c);
    }
    for dx in [side, -side] {
        if free(h, x + dx, y + up) {
            return swap_to(h, x, y, x + dx, y + up, c);
        }
    }
    let reach = 1 + (h.rng.next_u32() % p.dispersion.max(1) as u32) as i32;
    let mut best = 0;
    for i in 1..=reach {
        if !free(h, x + d * i, y) {
            break;
        }
        best = i;
    }
    if best > 0 {
        return swap_to(h, x, y, x + d * best, y, c);
    }
    if c != before {
        c.clock = h.clock;
        h.set(x, y, c);
    } else if p.life_max != 0 {
        // Stuck but still ageing (it only ages every `decay_every` ticks):
        // stay awake, or steam under a cave roof never condenses.
        h.wake(x, y);
    }
}

fn fire(h: &mut Hood, x: i32, y: i32, mut c: Cell, p: &MatPhys) {
    // (No air in the void: out at once.)
    if h.airless(y) {
        h.set(x, y, Cell::AIR);
        return;
    }
    if !age(h, x, y, &mut c, p) {
        return;
    }
    // Flames lick whatever is behind them.
    ignite_background_near(h, x, y);
    // Flicker upwards now and then, leaning downwind.
    if h.rng.chance(64) {
        let dx = downwind_sign(h) * (h.rng.coin() as i32);
        if h.get(x + dx, y + 1).is_some_and(|t| t.is_air()) {
            return swap_to(h, x, y, x + dx, y + 1, c);
        }
    }
    c.clock = h.clock;
    h.set(x, y, c);
}
