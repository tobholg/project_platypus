//! Runes and how a wand's runes make casts (DESIGN §7b). A rune is a
//! carrier (how a spell travels), a payload (what it does where it lands)
//! or a modifier (how it behaves). A wand holds runes in order; a cast reads
//! them left to right:
//!
//! - modifiers gather until a carrier, which they shape;
//! - the payloads after a carrier are what it carries;
//! - a `Trigger` among its modifiers makes the rest of the wand the cast it
//!   sets off where it lands; otherwise the rest is the wand's next cast.
//!
//! So `[trail fire, orb, blast, ignite]` is a fireball, and
//! `[trigger, bolt, spark, orb, blast]` a spark bolt that bursts into a
//! bouncing bomb where it hits.

use std::collections::HashMap;
use std::sync::Arc;

use serde::Deserialize;

/// How a spell travels.
#[derive(Clone, Debug, Deserialize)]
pub enum Carrier {
    /// Fast and straight (cells/s), gone after `life` seconds.
    Bolt { speed: f32, life: f32 },
    /// Slower, falling, bouncing off what it hits `bounces` times.
    Orb { speed: f32, life: f32, bounces: u8 },
    /// A spray of cells of a material from the wand (a flamethrower): `rate`
    /// a cast, at `speed`, spread `spread` radians; `burning` lights them;
    /// the flames last about `life` seconds (so reach `speed` × `life`).
    Stream {
        material: String,
        rate: u32,
        speed: f32,
        spread: f32,
        burning: bool,
        #[serde(default = "stream_life")]
        life: f32,
    },
    /// The sky's lightning, from the wand: a bolt to up to `targets`
    /// creatures within `range` of the aim (or the aim itself).
    Lightning { range: f32, targets: u8 },
    /// A gravity well at the cursor while the wand is held (`well.rs`):
    /// pulls in what's loose within `radius` and tears out solids up to
    /// `strength` hardness (`pull` tries a tick), holds what it can `lift`
    /// (a cell weighs its density against water's, a body its size in
    /// cells: creatures too) in a spinning ball with `grip` (cells/s², how
    /// hard it can swing them), costs `drain` mana a second.
    Well { radius: f32, strength: u8, lift: f32, pull: u32, grip: f32, drain: f32 },
    /// Force at the cursor while the wand is held: the left button pushes
    /// everything within `radius` away (up to `power` cells/s at the
    /// heart), the right pulls it in; tears out solids up to `strength`
    /// (`pull` tries a tick); `drain` mana a second.
    Force { radius: f32, power: f32, strength: u8, pull: u32, drain: f32 },
    /// A rift opened where it's aimed, out to `range` (short of what's in
    /// the way): the caster's way in, then their way out (`void.rs`).
    Rift { range: f32 },
    /// A beam, held: an instant line from the hand to the first thing in
    /// its way (anything but air, gas and flame; or a body), out to
    /// `range`, drawn `width` cells across. Its payloads go off at its tip
    /// every tick it's held (a spell cast every tick: its mana is a tick's).
    Beam { range: f32, width: f32 },
    /// A wall conjured where it's aimed (out to `range`): `width` × `height`
    /// cells of `material` standing on the first ground below, in the open
    /// cells only (a solid one not where a body is). With `hold` seconds it's
    /// kept filled that long (flames die and come back: a fire wall);
    /// without, it's left to the world (ice melts, stone stays).
    Wall {
        material: String,
        width: i32,
        height: i32,
        range: f32,
        #[serde(default)]
        hold: f32,
    },
    /// A cloud of a gas conjured where it's aimed (out to `range`, stopped
    /// by what's in the way): the open cells in a disc of `radius` filled.
    /// Its payloads go off at its heart.
    Cloud { material: String, radius: i32, range: f32 },
    /// A brush, held (`brush.rs`): it paints where the cursor goes (out to
    /// `range`, never through what's in the way), `radius` round: `solid`
    /// where it's held up (touching ground, or what it painted that is, as
    /// far as the mana lasts), else `loose`, falling; `per_cell` mana a
    /// cell (loose, half). `set`: off a cell as it sets; `stream`: motes
    /// running from the hand to the cursor. `through`: no line of sight
    /// needed.
    Brush {
        solid: String,
        loose: String,
        radius: f32,
        range: f32,
        per_cell: f32,
        #[serde(default)]
        set: Option<Emitter>,
        #[serde(default)]
        stream: Option<Emitter>,
        /// It paints wherever the cursor is, rock between or not (a
        /// stronger brush's).
        #[serde(default)]
        through: bool,
        /// What it sets is kept so long (s): what dies (flames) comes back
        /// till then. 0: left to the world (ice melts as it does).
        #[serde(default)]
        lasts: f32,
        /// What it sounds as cells set (now and then).
        #[serde(default)]
        sound: Option<String>,
    },
    /// A field opened where it's aimed (out to `range`, up to the rock in
    /// the way unless `through`), `lasts` s (magic/field.rs): a repulsor or
    /// a slow field (a bubble `radius` round) or an updraft (a column
    /// `radius` either side, up to the rock above); a caster keeps `most`
    /// of a kind.
    Field {
        kind: super::field::FieldKind,
        radius: f32,
        range: f32,
        lasts: f32,
        #[serde(default = "two")]
        most: usize,
        #[serde(default)]
        through: bool,
        #[serde(default)]
        sound: Option<String>,
    },
    /// Called down from above onto where it's aimed (out to `range`): its
    /// payloads ride something falling from `height` cells up at `speed`
    /// (a meteor: it lands on the first thing below); or, with
    /// `lightning`, the sky's lightning, out of a storm gathered over the
    /// spot (forced where there's none: rain comes with it). With `sky` it
    /// needs open sky above the spot (nothing solid): underground it
    /// fizzles.
    Call {
        range: f32,
        height: f32,
        #[serde(default)]
        speed: f32,
        #[serde(default)]
        sky: bool,
        #[serde(default)]
        lightning: bool,
    },
}

/// What a spell does where it lands (or what it hits).
#[derive(Clone, Debug, Deserialize)]
pub enum Payload {
    /// Hurt what it hits (hit points).
    Damage(f32),
    /// Blow up (the sim's blast: cells, bodies, fire).
    Blast { radius: i32, power: u8 },
    /// Heat (°C, − to freeze) in a radius.
    Heat { radius: i32, amount: i16 },
    /// Set what burns alight.
    Ignite { radius: i32 },
    /// Splash cells of a material.
    Matter { material: String, cells: u32 },
    /// Throw what it hits (cells/s, along its flight and a little up).
    Knock(f32),
    /// Break what it lands on, no harder than `hardness`, within `radius`:
    /// the bits fly off (dirt, sand, stone at 60; not slate).
    Shatter { radius: i32, hardness: u8 },
    /// Eat what it lands on: every solid within `radius` no harder than
    /// `hardness` takes `power` (less toward the rim) and goes (to smoke)
    /// once that adds up to its hardness: dirt at once, stone in a moment,
    /// bedrock never.
    Vaporise { radius: i32, power: u8, hardness: u8 },
    /// A burst that hurts and throws what's near (as a blast of `power`
    /// out to `radius`: flash, shake), leaving the cells be.
    Nova { radius: f32, power: f32 },
    /// A spark of lightning where it lands: it arcs into what's there,
    /// through water and whatever's wet or metal in it.
    Arc,
    /// The caster is where it lands (beside what it hit), moving as they
    /// were (`void.rs`).
    Blink,
    /// The caster and the body it hit change places (`void.rs`).
    Swap,
    /// A stasis bubble of `radius` where it lands, for `secs`: what's in it
    /// is held, and goes on as it was when it bursts (`void.rs`).
    Stasis { radius: f32, secs: f32 },
}

fn stream_life() -> f32 {
    0.25
}

/// How a carrier behaves.
#[derive(Clone, Debug, Deserialize)]
pub enum Modifier {
    /// Falls (gravity, relative to a thrown thing's).
    Gravity(f32),
    /// Leaves cells of a material behind it as it goes, burning or not.
    Trail { material: String, burning: bool },
    /// Sheds a splash of `cells` of a material (burning or not) wherever it
    /// bounces.
    Shed { material: String, cells: u32, burning: bool },
    /// Faster (a multiplier).
    Speed(f32),
    /// What's left of the wand is cast where this lands.
    Trigger,
    /// Turns toward what it's after (the nearest body not on its caster's
    /// side, ahead of it, within 320 cells) at most this many degrees a
    /// second: a missile.
    Homing(f32),
    /// Thrown as a spray: `count` of it at once, each anywhere `spread`
    /// degrees either side of the aim, at `pace` (slowest, fastest) of its
    /// speed: a cone that comes out tight and flares.
    Spray { count: u32, spread: f32, #[serde(default = "full_pace")] pace: (f32, f32) },
    /// Slows in the air: this share of its speed lost a second (a breath's
    /// shards, billowing out and dying).
    Drag(f32),
    /// At home in the water: a liquid neither slows it nor burns it out
    /// (the leviathan's bolts).
    Waterborne,
    /// Never strikes its caster, however long it flies or wherever it's
    /// turned (a creature's own, round its own great body: never a wand's).
    Spares,
    /// Steers for the cursor (where it is now, as it moves) at most this
    /// many degrees a second, till it reaches it or passes it; then on
    /// straight (a comet rocket: it never turns back).
    SeekCursor(f32),
}

fn full_pace() -> (f32, f32) {
    (1.0, 1.0)
}

/// What a rune looks like (visual only: `vfx`): sparks it trails as it
/// flies, and sparks it bursts into where it lands. A cast shows the looks
/// of all its runes (a fire trail on a bolt carrying acid: flames and
/// drips).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Look {
    pub trail: Option<Emitter>,
    pub burst: Option<Emitter>,
}

/// Sparks: `count` per cell flown (a trail) or all at once (a burst).
#[derive(Clone, Debug, Deserialize)]
pub struct Emitter {
    pub count: f32,
    /// Seconds, (shortest, longest).
    pub life: (f32, f32),
    /// Its colour over its life, first to last (it fades out at the end).
    pub colors: Vec<(u8, u8, u8)>,
    /// Cells/s, fastest (each gets 30–100 % of it).
    #[serde(default)]
    pub speed: f32,
    /// Radians either side of its direction (a trail: backwards; a burst:
    /// off the surface it hit). 3.14 = all round.
    #[serde(default = "all_round")]
    pub spread: f32,
    /// Cells/s² down (negative rises).
    #[serde(default)]
    pub gravity: f32,
    /// Share of its speed lost a second.
    #[serde(default)]
    pub drag: f32,
    /// Cells across.
    #[serde(default = "one_cell")]
    pub size: f32,
    /// Jumps sideways at random (cells/s): electric crackle.
    #[serde(default)]
    pub jitter: f32,
    /// A faint halo around it.
    #[serde(default)]
    pub glow: bool,
}

fn all_round() -> f32 {
    std::f32::consts::PI
}

fn two() -> usize {
    2
}

fn one_cell() -> f32 {
    1.0
}

#[derive(Clone, Debug, Deserialize)]
pub enum RuneKind {
    Carrier(Carrier),
    Payload(Payload),
    Modifier(Modifier),
}

#[derive(Clone, Debug, Deserialize)]
pub struct RuneDef {
    pub id: String,
    pub name: String,
    /// Mana it costs, each cast.
    pub mana: f32,
    /// What colour it glows (the projectile and its light).
    #[serde(default = "white")]
    pub color: (u8, u8, u8),
    pub kind: RuneKind,
    #[serde(default)]
    pub look: Look,
}

fn white() -> (u8, u8, u8) {
    (230, 230, 255)
}

#[derive(Clone, Debug, Deserialize)]
pub struct RunesFile {
    pub runes: Vec<RuneDef>,
}

/// Every rune there is.
#[derive(Clone, Debug, Default)]
pub struct Runes {
    defs: Vec<RuneDef>,
    by_id: HashMap<String, usize>,
}

impl Runes {
    pub fn new(file: RunesFile) -> Result<Runes, String> {
        let mut by_id = HashMap::new();
        for (i, d) in file.runes.iter().enumerate() {
            if by_id.insert(d.id.clone(), i).is_some() {
                return Err(format!("rune `{}` is defined twice", d.id));
            }
        }
        Ok(Runes { defs: file.runes, by_id })
    }

    pub fn get(&self, id: &str) -> Option<&RuneDef> {
        self.by_id.get(id).map(|&i| &self.defs[i])
    }
}

/// One spell, ready to go: a carrier with what shapes it and what it
/// carries, and what it sets off where it lands.
#[derive(Clone, Debug)]
pub struct Cast {
    pub carrier: Carrier,
    pub modifiers: Vec<Modifier>,
    pub payloads: Vec<Payload>,
    pub then: Option<Arc<Cast>>,
    pub mana: f32,
    pub color: (u8, u8, u8),
    /// The looks of all its runes: trails while it flies, bursts where it
    /// lands.
    pub trails: Vec<Emitter>,
    pub bursts: Vec<Emitter>,
    /// What its hurt is (its spell's element: `spells::empower`).
    pub harm: crate::creatures::Harm,
}

impl Cast {
    pub fn gravity(&self) -> f32 {
        self.modifiers.iter().map(|m| if let Modifier::Gravity(g) = m { *g } else { 0.0 }).sum()
    }

    /// How fast it turns toward what it's after (degrees a second), if it
    /// homes.
    /// Whether a liquid leaves it be (`Waterborne`).
    pub fn waterborne(&self) -> bool {
        self.modifiers.iter().any(|m| matches!(m, Modifier::Waterborne))
    }

    /// Whether it never strikes its caster (`Spares`).
    pub fn spares(&self) -> bool {
        self.modifiers.iter().any(|m| matches!(m, Modifier::Spares))
    }

    pub fn seeks_cursor(&self) -> Option<f32> {
        self.modifiers.iter().find_map(|m| if let Modifier::SeekCursor(r) = m { Some(*r) } else { None })
    }

    pub fn homing(&self) -> Option<f32> {
        self.modifiers.iter().find_map(|m| if let Modifier::Homing(r) = m { Some(*r) } else { None })
    }

    /// How it sprays, if it does: how many, how wide (degrees either
    /// side), at what share of its speed (slowest, fastest).
    pub fn spray(&self) -> Option<(u32, f32, (f32, f32))> {
        self.modifiers.iter().find_map(|m| if let Modifier::Spray { count, spread, pace } = m { Some((*count, *spread, *pace)) } else { None })
    }

    /// The share of its speed it loses a second.
    pub fn drag(&self) -> f32 {
        self.modifiers.iter().map(|m| if let Modifier::Drag(d) = m { *d } else { 0.0 }).sum()
    }

    pub fn speed_scale(&self) -> f32 {
        self.modifiers.iter().map(|m| if let Modifier::Speed(k) = m { *k } else { 1.0 }).product()
    }

    pub fn trail(&self) -> Option<(&str, bool)> {
        self.modifiers.iter().find_map(|m| if let Modifier::Trail { material, burning } = m { Some((material.as_str(), *burning)) } else { None })
    }

    /// Carries fire (sets alight, heats, trails flame): water douses it.
    pub fn fiery(&self) -> bool {
        self.payloads.iter().any(|p| matches!(p, Payload::Ignite { .. } | Payload::Heat { amount: 1.., .. })) || self.trail().is_some_and(|(m, burning)| burning || m == "fire")
    }

    /// Carries cold: it freezes water it lands on.
    pub fn frosty(&self) -> bool {
        self.payloads.iter().any(|p| matches!(p, Payload::Heat { amount: ..0, .. }))
    }

    pub fn shed(&self) -> Option<(&str, u32, bool)> {
        self.modifiers.iter().find_map(|m| if let Modifier::Shed { material, cells, burning } = m { Some((material.as_str(), *cells, *burning)) } else { None })
    }

    /// Mana for this cast and what it sets off.
    pub fn total_mana(&self) -> f32 {
        self.mana + self.then.as_ref().map_or(0.0, |t| t.total_mana())
    }
}

/// A wand's runes as its casts, in order (see the module notes). Runes that
/// shape nothing (no carrier after them) are dropped.
pub fn casts(runes: &Runes, ids: &[String]) -> Result<Vec<Arc<Cast>>, String> {
    let defs: Vec<&RuneDef> = ids.iter().map(|id| runes.get(id).ok_or(format!("no rune `{id}`"))).collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    let mut rest: &[&RuneDef] = &defs;
    while let Some((cast, left)) = one(rest) {
        out.push(Arc::new(cast));
        rest = left;
    }
    Ok(out)
}

/// The first cast in `runes`, and what's left after it.
fn one<'a, 'b>(runes: &'b [&'a RuneDef]) -> Option<(Cast, &'b [&'a RuneDef])> {
    let mut modifiers = Vec::new();
    let mut mana = 0.0;
    let mut i = 0;
    let (mut trails, mut bursts) = (Vec::new(), Vec::new());
    let mut look = |r: &RuneDef| {
        trails.extend(r.look.trail.clone());
        bursts.extend(r.look.burst.clone());
    };
    let (carrier, color) = loop {
        let r = runes.get(i)?;
        i += 1;
        mana += r.mana;
        look(r);
        match &r.kind {
            RuneKind::Modifier(m) => modifiers.push(m.clone()),
            RuneKind::Carrier(c) => break (c.clone(), r.color),
            // (A payload before any carrier has nothing to ride.)
            RuneKind::Payload(_) => {}
        }
    };
    // It looks like what it carries (acid is green), or like its carrier.
    let mut color = color;
    let mut payloads = Vec::new();
    while let Some(RuneKind::Payload(p)) = runes.get(i).map(|r| &r.kind) {
        mana += runes[i].mana;
        color = runes[i].color;
        look(runes[i]);
        payloads.push(p.clone());
        i += 1;
    }
    let trigger = modifiers.iter().any(|m| matches!(m, Modifier::Trigger));
    let (then, left) = if trigger {
        match one(&runes[i..]) {
            Some((next, left)) => (Some(Arc::new(next)), left),
            None => (None, &runes[i..]),
        }
    } else {
        (None, &runes[i..])
    };
    Some((Cast { carrier, modifiers, payloads, then, mana, color, trails, bursts, harm: crate::creatures::Harm::Blunt }, left))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runes() -> Runes {
        let file: RunesFile = crate::data::parse_ron(include_str!("../../../../assets/data/runes.ron")).unwrap();
        Runes::new(file).unwrap()
    }

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_wand_reads_left_to_right() {
        let r = runes();
        // A fireball: a trail and an orb carrying a blast and fire.
        let c = casts(&r, &ids(&["trail_fire", "orb", "blast", "ignite"])).unwrap();
        assert_eq!(c.len(), 1);
        assert!(matches!(c[0].carrier, Carrier::Orb { .. }));
        assert_eq!(c[0].payloads.len(), 2);
        assert!(c[0].trail().is_some());
        // Two casts in turn.
        assert_eq!(casts(&r, &ids(&["bolt", "spark", "gravity", "bolt", "acid"])).unwrap().len(), 2);
        // A trigger: the rest is cast where it lands.
        let c = casts(&r, &ids(&["trigger", "bolt", "spark", "orb", "blast"])).unwrap();
        assert_eq!(c.len(), 1);
        let then = c[0].then.as_ref().expect("sets off an orb");
        assert!(matches!(then.carrier, Carrier::Orb { .. }));
        assert!(c[0].total_mana() > c[0].mana);
        assert!(casts(&r, &ids(&["nonsense"])).is_err());
    }
}
