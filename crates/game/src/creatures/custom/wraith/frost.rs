//! The drowned one's own: how it comes (up through ice, if there's ice;
//! else through the wall, frost first), its breath, the rime that leaves,
//! and how it goes to pieces. Its breath is its own: it needs no water by
//! it, nor ice; nothing it leaves is slippery, and it's gone in seconds.
//!
//! The breath: a long one in (its head goes the way it'll start: bowed, it
//! sweeps from the floor up; thrown back, from the roof down), then a cone
//! that goes slowly over the room. Jump it, duck it, get behind it, take it
//! on a shield; or strike it hard as it breathes in, or burn it, and it
//! chokes. Where it's gone along the floor there's a ridge of rime: low
//! teeth of it, and a wall at the end; in your way, or in its breath's.
//!
//! The spear: its chain freezes straight, cuff to hook, and it's put
//! through you. Parry it and it shatters; it's a while growing back.

use super::*;

pub(super) fn build(app: &mut App) {
    app.init_resource::<Ridges>().add_systems(FixedUpdate, thaw.in_set(CustomSet::Think)).add_systems(FixedUpdate, shatter.in_set(crate::world::TickSet::Bodies));
}

pub(super) const INHALE: f32 = 0.95;
pub(super) const BREATHE: f32 = 1.15;
pub(super) const CHOKE: f32 = 1.3;
/// A cast of the breath every so many ticks.
pub(super) const EVERY: u32 = 4;
/// Where its sweep starts and ends (degrees off level).
const SWEEP: (f32, f32) = (-58.0, 38.0);
pub(super) const AIM: f32 = 0.66;
/// How far the spear reaches; its blow; a chain's this long growing back.
pub(super) const SPEAR: f32 = 126.0;
pub(super) const THRUST: f32 = 22.0;
pub(super) const GROWS: f32 = 9.0;
/// Coming through a wall, the first time: frost over it, this long.
pub(super) const ENTRY: f32 = 1.15;
/// A blow while it's breathing in that chokes it: this share of its health.
const CHOKES: f32 = 0.045;
/// The rime: its teeth, and the wall at the end of them (cells); how far
/// the breath raises it; it stands so long (s), then goes, a cell at a time.
const TEETH: (i32, i32) = (2, 5);
const WALL: i32 = 18;
const RAISES: f32 = 112.0;
const STANDS: f32 = 5.5;
const GOES: f32 = 0.05;

/// What's the drowned one's own to keep.
#[derive(Clone, Debug, Default)]
pub(super) struct Ice {
    pub melt: f32,
    pub aura: f32,
    /// Where it'll come from (looked for so often); it's just coming.
    pub look: f32,
    pub shelf: Option<f32>,
    pub lair: Option<(Vec2, Vec2)>,
    pub entering: bool,
    /// Where this breath last went along the floor, and whether it's built
    /// the wall yet.
    at: Option<Vec2>,
    walled: bool,
}

impl Ice {
    pub fn begin(&mut self) {
        self.at = None;
        self.walled = false;
    }
}

pub(super) static RIME: LazyLock<Emitter> = LazyLock::new(|| Emitter { count: 5.0, life: (0.4, 1.0), colors: vec![(235, 245, 255), (190, 225, 255), (150, 200, 240)], speed: 30.0, spread: 3.1, gravity: 30.0, drag: 2.0, size: 1.0, jitter: 10.0, glow: true });
pub(super) static MIST: LazyLock<Emitter> = LazyLock::new(|| Emitter { count: 1.0, life: (0.24, 0.52), colors: vec![(132, 173, 189), (67, 97, 117), (35, 56, 78)], speed: 16.0, spread: 0.7, gravity: -11.0, drag: 1.0, size: 1.5, jitter: 3.0, glow: false });
pub(super) static SHARDS: LazyLock<Emitter> = LazyLock::new(|| Emitter { count: 20.0, life: (0.38, 0.85), colors: vec![(228, 249, 255), (117, 194, 222), (55, 93, 139)], speed: 98.0, spread: 1.95, gravity: 300.0, drag: 0.7, size: 2.0, jitter: 0.0, glow: true });

impl Wraith {
    /// The drowned one's been hurt (that much of its health): what that does
    /// to it. Whether it choked. (Burning, it's hurt out of what it's doing
    /// the once: fire's no way to hold it there.)
    pub(super) fn felt(&mut self, harm: Harm, share: f32) -> bool {
        let burnt = harm == Harm::Fire;
        let fresh = burnt && self.ice.melt <= 0.0;
        if burnt {
            self.ice.melt = 1.25;
        }
        match self.act {
            Act::Inhale(_) if burnt || share >= CHOKES => {
                self.enter(Act::Choke);
                true
            }
            Act::Stalk | Act::Aim | Act::Breathe(_) | Act::Reach if fresh => {
                self.enter(Act::Hurt);
                false
            }
            _ => false,
        }
    }
}

/// Its breath goes off in its own face.
pub(super) fn choked(p: Vec2, sparks: &mut Sparks, sounds: &mut MessageWriter<PlaySound>, flares: &mut MessageWriter<Flare>) {
    let at = p + Vec2::Y * 15.0;
    sounds.write(PlaySound::at("frost_set", at).pitch(0.7).volume(1.4));
    sounds.write(PlaySound::at("gasp", at).pitch(0.55).volume(1.4));
    sparks.emit(&SHARDS, 22, at, Vec2::Y, Vec2::ZERO);
    sparks.emit(&RIME, 26, at, Vec2::Y, Vec2::ZERO);
    flares.write(Flare { at, color: [0.6, 1.1, 1.5], life: 0.22 });
}

/// The first ice under it, with water under that: it comes up through it. A
/// floor between: no.
pub(super) fn shelf(sim: &SimWorld, p: Vec2) -> Option<f32> {
    let ice = sim.world.materials().id("ice")?;
    let water = sim.world.materials().id("water")?;
    let mut top = None;
    for i in 0..84 {
        let y = p.y.floor() - i as f32;
        let cell = sim.world.get(CellPos::from_world(p.x, y))?;
        if cell.material == ice {
            top.get_or_insert(y + 1.0);
        } else if cell.material == water {
            return top;
        } else if solid_at(sim, Vec2::new(p.x, y)) {
            return None;
        }
    }
    None
}

/// Rock over somebody's head, near enough to pull down on them, and not so
/// near it's no fall.
pub(super) fn roof(sim: &SimWorld, tp: Vec2) -> Option<Vec2> {
    ray(sim, tp, Vec2::Y, 150.0).filter(|at| at.y - tp.y > 44.0)
}

/// Frost out over the rock from where it'll come through (`u`: 0..1).
pub(super) fn spread(sim: &mut SimWorld, sparks: &mut Sparks, (at, way): (Vec2, Vec2), u: f32, n: u32) {
    if !n.is_multiple_of(4) {
        return;
    }
    for side in [-1.0, 1.0] {
        let p = at - way * 2.0 + way.perp() * side * 34.0 * u;
        sim.queue(WorldEdit::Heat { center: CellPos::from_world(p.x, p.y), radius: 3, amount: -60 });
        sparks.emit(&RIME, 1, p + way * 3.0, way, Vec2::ZERO);
    }
    sparks.emit(&MIST, 2, at, way, way * 18.0);
}

/// A breath in: the air drawn to its mouth, the light in it.
pub(super) fn draw_in(mouth: Vec2, p: Vec2, t: f32, clock: f32, sparks: &mut Sparks, flares: &mut MessageWriter<Flare>) {
    for i in 0..2 {
        let v = Vec2::from_angle(clock * 23.0 + i as f32 * 2.4);
        sparks.emit(&MIST, 1, mouth + v * (15.0 + 9.0 * i as f32), -v, -v * 46.0);
    }
    let k = t / INHALE;
    flares.write(Flare { at: p + Vec2::Y * 9.0, color: [0.22 * k, 0.65 * k, 1.15 * k], life: 0.055 });
}

/// Which way it's breathing, `u` through it.
pub(super) fn sweep(up: bool, u: f32, facing: f32) -> Vec2 {
    let k = crate::creatures::custom::wraith::ease(u);
    let k = if up { k } else { 1.0 - k };
    Vec2::from_angle((SWEEP.0 + (SWEEP.1 - SWEEP.0) * k).to_radians()) * Vec2::new(facing, 1.0)
}

/// A column of rime: where it stands, how high still, how long yet.
#[derive(Clone, Copy, Debug)]
struct Column {
    x: i32,
    y: i32,
    h: i32,
    left: f32,
}

/// What their breath's left standing.
#[derive(Resource, Default)]
pub(super) struct Ridges(Vec<Column>);

impl Ridges {
    /// This breath, that way: rime where it meets a floor.
    #[allow(clippy::too_many_arguments)]
    pub fn raise(&mut self, sim: &mut SimWorld, ice: &mut Ice, mouth: Vec2, way: Vec2, up: bool, you: (Vec2, Vec2), sounds: &mut MessageWriter<PlaySound>, sparks: &mut Sparks) {
        // (Its own rime's no floor: under it.)
        let rime = sim.world.materials().id("rime");
        let rock = |p: Vec2| solid_at(sim, p) && sim.world.get(CellPos::from_world(p.x, p.y)).is_none_or(|c| Some(c.material) != rime);
        let floor = (1..RAISES as usize).map(|i| mouth + way * i as f32).find(|&p| rock(p)).map(|p| p - way).filter(|at| rock(*at - Vec2::Y * 2.0) && !rock(*at + Vec2::Y * 3.0));
        let Some(at) = floor else {
            // Off the end of the floor, going up: that's where the wall is.
            if up && let Some(last) = ice.at.filter(|_| !ice.walled) {
                ice.walled = true;
                self.wall(sim, last, way.x, you, sounds, sparks);
            }
            return;
        };
        let from = ice.at.replace(at).filter(|b| b.distance(at) < 40.0).unwrap_or(at);
        let (a, b) = (from.x.min(at.x) as i32, from.x.max(at.x) as i32);
        // (Under it, it's only just begun.)
        for x in (a..=b).filter(|x| (*x as f32 - mouth.x).abs() > 12.0) {
            let r = platypus_sim::rng::hash(&[x as u64, 0x21AE]) % 100;
            self.column(sim, x, at.y, TEETH.0 + (r as i32 * (TEETH.1 - TEETH.0)) / 100, you);
        }
        // Coming down, the wall's where it stops: right before it.
        if !up && !ice.walled && way.y < -0.76 {
            ice.walled = true;
            self.wall(sim, at, way.x, you, sounds, sparks);
        }
    }

    /// The wall of it, there; where they stand in its way, at their back.
    fn wall(&mut self, sim: &mut SimWorld, mut at: Vec2, way: f32, you: (Vec2, Vec2), sounds: &mut MessageWriter<PlaySound>, sparks: &mut Sparks) {
        if (at.x - you.0.x).abs() < you.1.x + 12.0 {
            at.x = you.0.x + way.signum() * (you.1.x + 12.0);
        }
        sounds.write(PlaySound::at("frost_set", at).pitch(0.6).volume(1.5));
        sparks.emit(&SHARDS, 10, at, Vec2::Y, Vec2::ZERO);
        for dx in -7i32..=7 {
            let x = at.x as i32 + dx;
            let r = platypus_sim::rng::hash(&[x as u64, 0x21AF]) % 100;
            let h = (WALL as f32 * (1.0 - (dx.abs() as f32 / 8.0).powf(1.4))) as i32 - (r as i32 * 5) / 100;
            self.column(sim, x, at.y, h, you);
        }
    }

    /// Up from the floor, never through anybody.
    fn column(&mut self, sim: &mut SimWorld, x: i32, near: f32, h: i32, (tp, half): (Vec2, Vec2)) {
        let Some(rime) = sim.world.materials().id("rime") else { return };
        let old = self.0.iter().position(|c| c.x == x && (c.y as f32 - near).abs() < 12.0 && c.h > 0);
        let y = match old {
            Some(i) => self.0[i].y,
            None => {
                let Some(y) = skin(sim, Vec2::new(x as f32 + 0.5, near + 1.5), false) else { return };
                if (y - near).abs() > 12.0 {
                    return;
                }
                CellPos::from_world(x as f32 + 0.5, y).y
            }
        };
        let clear_of = (x as f32 + 0.5 - tp.x).abs() > half.x + 3.0;
        let mut top = 0;
        for i in 0..h {
            let at = CellPos::new(x, y + i);
            let free = sim.world.get(at).is_some_and(|c| c.is_air() || c.material == rime);
            if !free || !clear_of && ((y + i) as f32) > tp.y - half.y - 1.0 && ((y + i) as f32) < tp.y + half.y + 2.0 {
                break;
            }
            sim.queue(WorldEdit::Paint { center: at, radius: 0, material: rime, overwrite: false });
            top = i + 1;
        }
        match old {
            Some(i) => {
                self.0[i].h = self.0[i].h.max(top);
                self.0[i].left = STANDS;
            }
            None if top > 0 => self.0.push(Column { x, y, h: top, left: STANDS }),
            None => {}
        }
    }
}

/// The rime goes, from the top; at a blade, all at once.
fn thaw(mut ridges: ResMut<Ridges>, mut sim: ResMut<SimWorld>, blades: Res<LiveBlades>, mut sparks: ResMut<Sparks>, mut sounds: MessageWriter<PlaySound>) {
    if ridges.0.is_empty() {
        return;
    }
    let Some(rime) = sim.world.materials().id("rime") else { return };
    let mut rang = false;
    for c in &mut ridges.0 {
        c.left -= DT;
        let smashed = blades.0.iter().any(|b| b.cells.iter().any(|p| (p.x - c.x as f32).abs() <= 3.0 && p.y >= c.y as f32 - 1.0 && p.y <= (c.y + c.h) as f32 + 1.0));
        let gone = if smashed { c.h } else if c.left <= 0.0 { 1 } else { continue };
        sim.queue(WorldEdit::Remove { min: CellPos::new(c.x, c.y + c.h - gone), max: CellPos::new(c.x, c.y + c.h), material: rime });
        if smashed {
            sparks.emit(&SHARDS, 1 + c.h as usize / 6, Vec2::new(c.x as f32, (c.y + c.h / 2) as f32), Vec2::Y, Vec2::ZERO);
            if !rang {
                sounds.write(PlaySound::at("wound_crack", Vec2::new(c.x as f32, c.y as f32)).pitch(1.4));
                rang = true;
            }
        }
        c.h -= gone;
        c.left = GOES;
    }
    ridges.0.retain(|c| c.h > 0);
}

/// Dead: frozen through, a moment; and in pieces.
#[derive(Component)]
struct Frozen(Vec2, f32);

fn shatter(mut commands: Commands, mut died: MessageReader<Died>, mut frozen: Query<(Entity, &mut Frozen)>, mut sparks: ResMut<Sparks>, mut sounds: MessageWriter<PlaySound>) {
    for d in died.read().filter(|d| d.kind == "frost_wraith") {
        let p = d.body.pos;
        sounds.write(PlaySound::at("frost_set", p).pitch(0.67));
        let mut body = commands.spawn(Frozen(p, 0.16));
        if let Some((sprite, offset)) = &d.sprite {
            let mut s = sprite.clone();
            s.color = Color::srgb(0.7, 1.3, 1.8);
            body.insert((s, Transform::from_translation(p.extend(d.def.z) + offset.with_z(0.0))));
        }
    }
    for (e, mut f) in &mut frozen {
        f.1 -= DT;
        if f.1 <= 0.0 {
            for y in [-9.0, 3.0, 16.0] {
                sparks.emit(&SHARDS, 11, f.0 + Vec2::Y * y, Vec2::Y, Vec2::ZERO);
            }
            sparks.emit(&RIME, 22, f.0, Vec2::Y, Vec2::ZERO);
            sounds.write(PlaySound::at("wound_crack", f.0).pitch(1.3));
            commands.entity(e).despawn();
        }
    }
}
