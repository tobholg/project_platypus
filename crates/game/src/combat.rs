//! Melee (SPEC 6.2): weapons held in the hand, swung by moves written as
//! data (`assets/data/weapons.ron`), hitting pixel against pixel.
//!
//! - A weapon is a sprite (`assets/art`, pointing right, a `grip` anchor),
//!   turned ahead of time to 64 angles RotSprite-style
//!   (`platypus_art::rotate`). Those pictures are drawn at the hand, and are
//!   what hits.
//! - Anything with a brain asks for a swing with a `MeleeRequest` (the
//!   player's hands on the left button; enemies' AI later); what it holds
//!   is its `Wielding`. A swing winds up, sweeps and recovers; pressing
//!   during it queues the next move of the combo.
//! - While it sweeps, the blade is stepped from last tick's angle to this
//!   one a turn at a time (no tunnelling), and every blade pixel is tested
//!   against every body near it: against the pixel of its frame there (a
//!   rigged creature), or its box. Each is hit once a swing: damage,
//!   knockback and stun, a moment of hit-stop, a shake, sparks; struck
//!   downward in the air (a swipe under it that drives it down faster),
//!   the swinger bounces off, by the way it came in (a pogo). The blade cuts
//!   grass it passes through and rings off stone.
//! - Stamina pays for swings and the dodge (the dash), which makes you
//!   untouchable for a moment.

use std::collections::{BTreeMap, HashMap};

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use platypus_art::Pixels;
use platypus_sim::{CellPos, Kind};
use serde::Deserialize;

use crate::creatures::body::animation::{Aiming, Animator, HandPos, pixel_at};
use crate::creatures::{Health, Kinematics, Shut, Team};
use crate::data::{Watched, assets_dir, data_path, load_ron};
use crate::magic::runes::Emitter;
use crate::vfx::Sparks;
use crate::world::{SimWorld, TICK_HZ, TickSet};

pub struct CombatPlugin;

impl Plugin for CombatPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<MeleeRequest>()
            .add_message::<Hit>()
            .add_message::<Felt>()
            .add_message::<Recoil>()
            .add_message::<Dashed>()
            .init_resource::<HitStop>()
            .init_resource::<LiveBlades>()
            .add_systems(Startup, load)
            .add_systems(PreUpdate, hit_stop)
            .add_systems(FixedUpdate, (start_swings, dodge, stamina, windows).chain().after(TickSet::Intent).before(TickSet::Bodies))
            .add_systems(FixedUpdate, (touch, swing, crate::creatures::custom::dread::flail::contacts, crate::creatures::custom::household::cook::sweep, end_dashes, apply_hits).chain().in_set(Hits).after(TickSet::Bodies).before(TickSet::Cells))
            .add_systems(Update, blink)
            .add_systems(Update, down_pose.before(crate::creatures::body::animation::animate))
            .add_systems(Update, (reload, draw).chain().after(crate::creatures::body::animation::animate));
    }
}

const DT: f32 = 1.0 / TICK_HZ as f32;
/// Angles each weapon is drawn at, all the way round.
pub(crate) const TURNS: usize = 64;
const STEP: f32 = 360.0 / TURNS as f32;
/// A dodge's cost and how long it keeps you untouchable (s).
pub const DODGE_COST: f32 = 18.0;
/// Stamina a second of sprinting costs (`Locomotion::sprinting`).
pub const SPRINT_DRAIN: f32 = 14.0;
const DODGE_SAFE: f32 = 0.25;
/// Hit-stop: seconds the world all but stops on a hit (heavier: longer).
pub(crate) const STOP: f32 = 0.055;
const STOP_SPEED: f32 = 0.03;

// ---- data ----

#[derive(Clone, Debug, Deserialize)]
struct WeaponsFile {
    combo_gap: f32,
    pogo: f32,
    /// A down-strike's swipe drives its swinger down: this much faster a
    /// second (cells/s², a move's `drop` times it), up to this fast.
    drop: (f32, f32),
    hit: Emitter,
    clang: Emitter,
    trail: Emitter,
    /// Spray off a liquid a blade goes into (its colours mixed with the
    /// liquid's).
    #[serde(default)]
    spray: Option<Emitter>,
    weapons: Vec<WeaponDef>,
    #[serde(default)]
    tiers: Vec<TierDef>,
    #[serde(default)]
    bows: Vec<BowDef>,
    #[serde(default)]
    arrow: Option<ArrowDef>,
    #[serde(default)]
    held: BTreeMap<String, HeldDef>,
}

impl WeaponsFile {
    /// Every weapon: as written, then each tier made from the one it's like.
    fn all(&self) -> Result<Vec<WeaponDef>, String> {
        let mut all = self.weapons.clone();
        for t in &self.tiers {
            let base = self.weapons.iter().find(|w| w.id == t.like).ok_or(format!("tier `{}`: no weapon `{}` it's like", t.id, t.like))?;
            all.push(WeaponDef { id: t.id.clone(), art: t.art.clone(), damage: t.damage, crit: t.crit.unwrap_or(base.crit), ..base.clone() });
        }
        Ok(all)
    }
}

/// How an item of an icon shape is held (`held` in weapons.ron): `rest`
/// degrees idle, in its icon's colours with `recolor`, burning with `burns`,
/// swung like a blade whenever it's used with `swing`.
#[derive(Clone, Debug, Deserialize)]
pub struct HeldDef {
    pub rest: f32,
    #[serde(default)]
    pub recolor: bool,
    #[serde(default)]
    pub burns: bool,
    #[serde(default)]
    pub swing: Option<SwingDef>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SwingDef {
    pub damage: f32,
    /// Its kind of hurt (an axe slashes, a pickaxe pierces).
    #[serde(default = "slash")]
    pub harm: crate::creatures::Harm,
    pub knock: f32,
    pub stun: f32,
    pub moves: Vec<MoveDef>,
}

/// A bow: drawn fully in `draw` s; loosed, the arrow goes from the first
/// to the second of `speed`, `damage` and `knock` by how far it was drawn.
/// (It shows only while drawn: slung, it would hide the one holding it.)
#[derive(Clone, Debug, Deserialize)]
pub struct BowDef {
    pub id: String,
    pub art: String,
    /// Crit chance (percent), and this much more drawn all the way.
    #[serde(default)]
    pub crit: (f32, f32),
    pub draw: f32,
    pub speed: (f32, f32),
    pub damage: (f32, f32),
    pub knock: (f32, f32),
    pub stun: f32,
    #[allow(dead_code)]
    pub stamina: f32,
}

/// Arrows: their sprite (a `grip` in the middle, a `tip`), how fast they
/// fall (cells/s²), how long one stays stuck, how near you pick it up, how
/// long a burning one burns.
#[derive(Clone, Debug, Deserialize)]
pub struct ArrowDef {
    pub art: String,
    pub gravity: f32,
    pub stuck: f32,
    pub pickup: f32,
    pub burn: f32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct WeaponDef {
    pub id: String,
    pub art: String,
    pub damage: f32,
    /// What kind of hurt its moves do (a move may say otherwise: a thrust
    /// pierces).
    #[serde(default = "slash")]
    pub harm: crate::creatures::Harm,
    pub knock: f32,
    pub stun: f32,
    pub rest: f32,
    pub moves: Vec<MoveDef>,
    /// The down-strike in the air (S and attack, or aimed well below): its
    /// angles from straight down. None: the first move, turned down.
    #[serde(default)]
    pub down: Option<MoveDef>,
    /// The dash attack: struck during a dash or just after (`DASH_AFTER`),
    /// once a dash; it ends the dash's slipping blows as its blade comes
    /// out. None: a dash strikes as anything does.
    #[serde(default)]
    pub dash: Option<MoveDef>,
    /// Its chance of a critical hit (percent), on top of what its wielder
    /// wears: the player's only (an enemy's blows never crit).
    #[serde(default)]
    pub crit: f32,
}

/// A weapon of another's make (`tiers` in weapons.ron): `like`'s moves and
/// all, its own id, picture, damage and crit.
#[derive(Clone, Debug, Deserialize)]
struct TierDef {
    id: String,
    like: String,
    art: String,
    damage: f32,
    #[serde(default)]
    crit: Option<f32>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MoveDef {
    pub name: String,
    /// Its kind of hurt, if not its weapon's.
    #[serde(default)]
    pub harm: Option<crate::creatures::Harm>,
    pub from: f32,
    pub to: f32,
    #[serde(default)]
    pub thrust: f32,
    pub windup: f32,
    pub active: f32,
    pub recovery: f32,
    #[allow(dead_code)]
    pub stamina: f32,
    #[serde(default)]
    pub lunge: f32,
    #[serde(default = "one")]
    pub damage: f32,
    #[serde(default = "one")]
    pub knock: f32,
    /// A down-strike: this share of the file's `drop`.
    #[serde(default = "one")]
    pub drop: f32,
    /// A dash attack coming down slams the ground (a leaping smash): what's
    /// within this many cells is struck (the move's damage and knock,
    /// halved).
    #[serde(default)]
    pub slam: f32,
    /// A dash attack's hop as its sweep starts (cells/s up: a rising
    /// slash, a leaping smash).
    #[serde(default)]
    pub hop: f32,
    /// This much more crit chance (percent) than its weapon's: a thrust
    /// finds the gaps.
    #[serde(default)]
    pub crit: f32,
    /// What it hits is thrown up this much more (a rising slash pops the
    /// light up into the air).
    #[serde(default)]
    pub launch: f32,
}

impl WeaponDef {
    /// The move a swing is making: its combo move, its down-strike, or its
    /// dash attack.
    fn move_of(&self, mv: usize, down: bool, dash: bool) -> Option<&MoveDef> {
        if dash {
            self.dash.as_ref()
        } else if down {
            self.down.as_ref().or(self.moves.first())
        } else {
            self.moves.get(mv)
        }
    }
}

fn one() -> f32 {
    1.0
}

/// Enemy melee telegraph tuning: ensures every non-player weapon strike has a
/// readable raise + poised apex (~380 ms opening, ~300 ms combo follow-up)
/// with a steel glint right before release so parrying & dodging feel skill-based.
const ENEMY_WINDUP_SCALE: f32 = 1.45;
const ENEMY_WINDUP_MIN_FIRST: f32 = 0.38;
const ENEMY_WINDUP_MIN_COMBO: f32 = 0.30;

impl MoveDef {
    fn length(&self) -> f32 {
        self.windup + self.active + self.recovery
    }

    /// The blade's angle from the aim (degrees) and how far it's thrust,
    /// `t` seconds in, starting from `start` (where it was held). `snap`: a
    /// down-strike's sweep, quickest at its start: under you at once,
    /// however fast you fall.
    fn pose(&self, t: f32, start: f32, snap: bool) -> (f32, f32) {
        let ease = |x: f32| if snap { 1.0 - (1.0 - x) * (1.0 - x) } else { x * x * (3.0 - 2.0 * x) };
        if t < self.windup {
            let k = ease(t / self.windup.max(1e-3));
            (start + (self.from - start) * k, 0.0)
        } else if t < self.windup + self.active {
            let k = (t - self.windup) / self.active.max(1e-3);
            (self.from + (self.to - self.from) * ease(k), self.thrust * (k * std::f32::consts::PI).sin())
        } else {
            (self.to, 0.0)
        }
    }

    /// Enemy melee anticipation curve: raises briskly past `from` into an
    /// over-cocked poise (first 62% of windup), holds poised with a subtle
    /// tension quiver (final 38% — parry/dodge tell), then snaps through `active`.
    fn pose_enemy(&self, t: f32, start: f32) -> (f32, f32) {
        let ease = |x: f32| x * x * (3.0 - 2.0 * x);
        let dir_sign = if (self.from - self.to).abs() > 2.0 { (self.from - self.to).signum() } else { 0.0 };
        let cock = self.from + dir_sign * 18.0;
        if t < self.windup {
            let u = (t / self.windup.max(1e-3)).clamp(0.0, 1.0);
            if u < 0.62 {
                let k = ease(u / 0.62);
                (start + (cock - start) * k, -2.8 * k)
            } else {
                let hold = (u - 0.62) / 0.38;
                let quiver = (t * 54.0).sin() * 1.4;
                (cock + quiver, -2.8 - 0.7 * hold)
            }
        } else if t < self.windup + self.active {
            let k = (t - self.windup) / self.active.max(1e-3);
            (cock + (self.to - cock) * ease(k), self.thrust * (k * std::f32::consts::PI).sin())
        } else {
            (self.to, 0.0)
        }
    }

    fn active_at(&self, t: f32) -> bool {
        t >= self.windup && t < self.windup + self.active
    }
}

/// Crisp steel-edge glint flashed on an enemy's cocked weapon right before strike.
static MELEE_GLINT: std::sync::LazyLock<crate::magic::runes::Emitter> = std::sync::LazyLock::new(|| crate::magic::runes::Emitter {
    count: 6.0,
    life: (0.10, 0.22),
    colors: vec![(255, 250, 224), (255, 220, 140)],
    speed: 48.0,
    spread: 3.14,
    gravity: 0.0,
    drag: 4.5,
    size: 1.15,
    jitter: 0.0,
    glow: true,
});

/// A weapon's picture at every angle (squares with the grip in the middle
/// pixel), and the atlas they're drawn from.
#[derive(Clone)]
pub(crate) struct Turned {
    frames: std::sync::Arc<Vec<Pixels>>,
    side: u32,
    image: Handle<Image>,
    layout: Handle<TextureAtlasLayout>,
}

impl Turned {
    /// Its atlas: the picture, and how it's cut.
    pub(crate) fn atlas(&self) -> (Handle<Image>, Handle<TextureAtlasLayout>) {
        (self.image.clone(), self.layout.clone())
    }

    pub(crate) fn index(angle: f32) -> usize {
        (((angle + 180.0) / STEP).round() as i64).rem_euclid(TURNS as i64) as usize
    }

    /// The angle a frame shows (`index`'s other way).
    pub(crate) fn angle_of(index: usize) -> f32 {
        index as f32 * STEP - 180.0
    }

    /// Is its picture there in frame `index` (mirrored if `flip`), `d` cells
    /// from its grip (y up)?
    pub(crate) fn opaque_at(&self, index: usize, flip: bool, d: Vec2) -> bool {
        let half = (self.side / 2) as i32;
        // (As `cells`: the grip's the middle pixel.)
        let x = (if flip { -d.x } else { d.x }).round() as i32 + half;
        let y = half - d.y.round() as i32;
        self.frames.get(index).is_some_and(|f| f.opaque(x, y))
    }

    /// How far its square reaches from its grip (cells).
    pub(crate) fn reach(&self) -> f32 {
        self.side as f32 / 2.0
    }

    /// The blade's pixels at `angle` (from level, facing right), as offsets
    /// from the grip in cells (y up; mirrored facing left).
    pub(crate) fn cells(&self, angle: f32, facing: f32) -> impl Iterator<Item = Vec2> + '_ {
        let f = &self.frames[Self::index(angle)];
        let half = (self.side / 2) as i32;
        (0..self.side as i32).flat_map(move |y| (0..self.side as i32).map(move |x| (x, y))).filter(|&(x, y)| f.opaque(x, y)).map(move |(x, y)| Vec2::new((x - half) as f32 * facing, -(y - half) as f32))
    }
}

/// A frame of a sprite (by name; the first if `None`) turned to every
/// angle about its `grip` anchor.
fn turn_art(art: &str, frame: Option<&str>) -> Result<Vec<Pixels>, String> {
    turn_compiled(&compile_art(art, None)?, art, frame)
}

/// A sprite compiled, its colours for these letters swapped for others (an
/// item's icon colours: one pickaxe drawing, every tier).
fn compile_art(art: &str, colors: Option<&HashMap<char, (u8, u8, u8)>>) -> Result<platypus_art::Art, String> {
    let path = assets_dir().join("art").join(format!("{art}.ron"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    // (A recolour of another sprite, `base`: read that too.)
    let dir = path.parent().expect("assets/art").to_path_buf();
    let read = |base: &str| std::fs::read_to_string(dir.join(format!("{base}.ron"))).map_err(|e| format!("{base}.ron: {e}"));
    let mut file = platypus_art::parse_based(&text, &read)?;
    platypus_art::clay::prepare(art, &mut file);
    for (c, &(r, g, b)) in colors.into_iter().flatten() {
        if let Some(slot) = file.palette.get_mut(c) {
            *slot = platypus_art::Color::Rgb(r, g, b);
        }
    }
    platypus_art::compile(&file)
}

fn turn_compiled(compiled: &platypus_art::Art, art: &str, frame: Option<&str>) -> Result<Vec<Pixels>, String> {
    let i = match frame {
        Some(name) => compiled.index(name).ok_or(format!("{art}: no frame `{name}`"))?,
        None => 0,
    };
    // (A frame without its own `grip`: the first frame's.)
    let grips = compiled.anchors.get("grip");
    let grip = grips.and_then(|m| m.get(&i).or_else(|| m.get(&0))).copied().ok_or(format!("{art}: no `grip` anchor"))?;
    Ok((0..TURNS).map(|k| platypus_art::rotate::rotsprite(&compiled.frames[i], grip, -180.0 + k as f32 * STEP)).collect())
}

/// What icons.ron says of an item: its shape and colours.
#[derive(Clone, Debug, Deserialize)]
struct IconLook {
    shape: String,
    palette: HashMap<char, (u8, u8, u8)>,
}

#[derive(Clone, Debug, Deserialize)]
struct IconsLook {
    icons: HashMap<String, IconLook>,
}

/// Held things that aren't blades or bows: pointed where they're used,
/// resting otherwise; a torch burns in the hand.
pub(crate) struct Pointer {
    pub id: String,
    pub rest: f32,
    pub burns: bool,
    /// The flame's place from the grip (cells, y up, pointing right).
    pub flame: Option<Vec2>,
    /// Its tip's (a wand's gem: where its aura glows).
    pub tip: Option<Vec2>,
}

/// Any sprite's first frame turned to every angle about its `grip` (a
/// spider's body seen from above); with `only`, just its pixels of that
/// colour (its eyes, to draw over the dark).
pub(crate) fn turned_art(art: &str, only: Option<[u8; 3]>, images: &mut Assets<Image>, layouts: &mut Assets<TextureAtlasLayout>) -> Result<Turned, String> {
    let mut compiled = compile_art(art, None)?;
    if let Some(c) = only {
        for f in &mut compiled.frames {
            for px in f.rgba.chunks_mut(4) {
                if px[..3] != c {
                    px.copy_from_slice(&[0, 0, 0, 0]);
                }
            }
        }
    }
    Ok(Turned::build(turn_compiled(&compiled, art, None)?, images, layouts))
}

/// Every frame of a sprite turned to every angle about its `grip`, by
/// name (a legged creature's body: a move's pose shows one, a jaw open);
/// with `only`, just its pixels of that colour.
pub(crate) fn turned_frames(art: &str, only: Option<[u8; 3]>, images: &mut Assets<Image>, layouts: &mut Assets<TextureAtlasLayout>) -> Result<Vec<(String, Turned)>, String> {
    let mut compiled = compile_art(art, None)?;
    if let Some(c) = only {
        for f in &mut compiled.frames {
            for px in f.rgba.chunks_mut(4) {
                if px[..3] != c {
                    px.copy_from_slice(&[0, 0, 0, 0]);
                }
            }
        }
    }
    compiled.names.clone().into_iter().map(|name| Ok((name.clone(), Turned::build(turn_compiled(&compiled, art, Some(&name))?, images, layouts)))).collect()
}

/// A weapon's picture for its icon: a blade pointing up and to the right, a
/// bow as it's drawn.
pub fn icon(id: &str) -> Option<Pixels> {
    let file: WeaponsFile = load_ron(&data_path("weapons.ron")).ok()?;
    if let Some(def) = file.all().ok()?.iter().find(|w| w.id == id) {
        return turn_art(&def.art, None).ok().map(|f| f[Turned::index(45.0)].clone());
    }
    let bow = file.bows.iter().find(|b| b.id == id)?;
    turn_art(&bow.art, Some("rest")).ok().map(|f| f[Turned::index(0.0)].clone())
}

impl Turned {
    fn build(frames: Vec<Pixels>, images: &mut Assets<Image>, layouts: &mut Assets<TextureAtlasLayout>) -> Turned {
        let side = frames[0].w;
        let cols = 8u32;
        let rows = (TURNS as u32).div_ceil(cols);
        let mut atlas = Pixels::new(side * cols, side * rows);
        for (k, f) in frames.iter().enumerate() {
            let (ox, oy) = ((k as u32 % cols) * side, (k as u32 / cols) * side);
            for y in 0..side {
                for x in 0..side {
                    atlas.set((ox + x) as i32, (oy + y) as i32, f.get(x as i32, y as i32));
                }
            }
        }
        let image = images.add(Image::new(
            Extent3d { width: atlas.w, height: atlas.h, depth_or_array_layers: 1 },
            TextureDimension::D2,
            atlas.rgba,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        ));
        let layout = layouts.add(TextureAtlasLayout::from_grid(UVec2::splat(side), cols, rows, None, None));
        Turned { frames: std::sync::Arc::new(frames), side, image, layout }
    }

    /// The sprite (atlas frame) pointing at `angle`.
    pub(crate) fn sprite(&self, angle: f32) -> Sprite {
        Sprite::from_atlas_image(self.image.clone(), TextureAtlas { layout: self.layout.clone(), index: Self::index(angle) })
    }
}

/// Every weapon's pictures: blades; bows at rest and drawn; the arrow.
struct Built {
    blades: Vec<WeaponDef>,
    pointers: Vec<(Pointer, Turned)>,
    turned: Vec<Turned>,
    bows: Vec<[Turned; 2]>,
    arrow: Option<Turned>,
    /// One in a body: shallow, deep, snapped off.
    arrow_in: Vec<Turned>,
}

#[derive(Resource)]
pub struct Weapons {
    file: WeaponsFile,
    /// Blades: weapons.ron's own, then every tool that swings (by item id).
    blades: Vec<WeaponDef>,
    pub(crate) pointers: Vec<(Pointer, Turned)>,
    turned: Vec<Turned>,
    pub(crate) bows: Vec<[Turned; 2]>,
    pub(crate) arrow: Option<Turned>,
    /// An arrow in a body: its head out of sight (`arrow.ron`'s `stuck`).
    pub(crate) arrow_in: Vec<Turned>,
    watch: Watched,
    art_watch: Watched,
}

impl Weapons {
    pub fn index(&self, id: &str) -> Option<usize> {
        self.blades.iter().position(|w| w.id == id)
    }

    pub fn def(&self, i: usize) -> &WeaponDef {
        &self.blades[i]
    }

    pub fn pointer_index(&self, id: &str) -> Option<usize> {
        self.pointers.iter().position(|p| p.0.id == id)
    }

    /// Where a held pointer's tip (a staff's gem) is, held in a hand at
    /// `hand` and pointed at `toward` (as it's drawn: `hold_weapons`).
    pub fn pointer_tip(&self, id: &str, hand: Vec2, toward: Vec2, facing: f32) -> Option<Vec2> {
        let tip = self.pointers[self.pointer_index(id)?].0.tip?;
        let d = toward - hand;
        let r = Vec2::from_angle(d.y.atan2(d.x.abs())).rotate(tip);
        Some(hand + Vec2::new(r.x * facing, r.y))
    }

    /// Anything held by this id (a blade, a bow, a tool, a wand...).
    pub fn knows(&self, id: &str) -> bool {
        self.index(id).is_some() || self.bow_index(id).is_some() || self.pointer_index(id).is_some()
    }

    pub fn bow_index(&self, id: &str) -> Option<usize> {
        self.file.bows.iter().position(|b| b.id == id)
    }

    pub fn bow(&self, i: usize) -> &BowDef {
        &self.file.bows[i]
    }

    pub fn arrow_def(&self) -> Option<&ArrowDef> {
        self.file.arrow.as_ref()
    }

    fn build(file: &WeaponsFile, images: &mut Assets<Image>, layouts: &mut Assets<TextureAtlasLayout>) -> Result<Built, String> {
        let mut turned = Vec::new();
        let mut blades = file.all()?;
        for w in blades.clone().iter() {
            turned.push(Turned::build(turn_art(&w.art, None).map_err(|e| format!("weapon `{}`: {e}", w.id))?, images, layouts));
        }
        // Every item whose icon's shape is held: drawn from the sprite of
        // that name (in its colours), a blade if it swings.
        let icons: IconsLook = load_ron(&data_path("icons.ron"))?;
        let mut pointers = Vec::new();
        let mut items: Vec<(&String, &IconLook)> = icons.icons.iter().collect();
        items.sort_by_key(|(id, _)| id.as_str());
        for (id, look) in items {
            let Some(h) = file.held.get(&look.shape) else { continue };
            let art = compile_art(&look.shape, h.recolor.then_some(&look.palette)).map_err(|e| format!("held `{id}`: {e}"))?;
            let frames = turn_compiled(&art, &look.shape, None)?;
            match &h.swing {
                Some(sw) => {
                    blades.push(WeaponDef { id: id.clone(), art: look.shape.clone(), damage: sw.damage, harm: sw.harm, knock: sw.knock, stun: sw.stun, rest: h.rest, moves: sw.moves.clone(), down: None, dash: None, crit: 0.0 });
                    turned.push(Turned::build(frames, images, layouts));
                }
                None => {
                    let at = |name: &str| art.anchors.get(name).and_then(|m| m.get(&0)).copied();
                    let from_grip = |name: &str| at(name).zip(at("grip")).map(|((fx, fy), (gx, gy))| Vec2::new((fx - gx) as f32, (gy - fy) as f32));
                    let (flame, tip) = (from_grip("flame"), from_grip("tip"));
                    pointers.push((Pointer { id: id.clone(), rest: h.rest, burns: h.burns, flame, tip }, Turned::build(frames, images, layouts)));
                }
            }
        }
        let mut bows = Vec::new();
        for b in &file.bows {
            let pose = |f| turn_art(&b.art, Some(f)).map_err(|e| format!("bow `{}`: {e}", b.id));
            bows.push([Turned::build(pose("rest")?, images, layouts), Turned::build(pose("drawn")?, images, layouts)]);
        }
        let arrow = match &file.arrow {
            Some(a) => Some(Turned::build(turn_art(&a.art, Some("arrow"))?, images, layouts)),
            None => None,
        };
        let mut arrow_in = Vec::new();
        for (a, frame) in file.arrow.iter().flat_map(|a| ["stuck", "deep", "stub"].map(|f| (a, f))) {
            arrow_in.push(Turned::build(turn_art(&a.art, Some(frame))?, images, layouts));
        }
        Ok(Built { blades, pointers, turned, bows, arrow, arrow_in })
    }
}

fn load(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut layouts: ResMut<Assets<TextureAtlasLayout>>) {
    let path = data_path("weapons.ron");
    let file: WeaponsFile = load_ron(&path).unwrap_or_else(|e| panic!("{e}"));
    let b = Weapons::build(&file, &mut images, &mut layouts).unwrap_or_else(|e| panic!("{e}"));
    commands.insert_resource(Weapons {
        file,
        blades: b.blades,
        pointers: b.pointers,
        turned: b.turned,
        bows: b.bows,
        arrow: b.arrow,
        arrow_in: b.arrow_in,
        watch: Watched::new(path),
        art_watch: Watched::new(assets_dir().join("art")),
    });
}

/// Editing weapons.ron or a weapon's sprite takes effect at once.
fn reload(weapons: Option<ResMut<Weapons>>, mut images: ResMut<Assets<Image>>, mut layouts: ResMut<Assets<TextureAtlasLayout>>) {
    let Some(mut w) = weapons else { return };
    let polled = w.bypass_change_detection();
    let (a, b) = (polled.watch.changed(), polled.art_watch.changed());
    if !a && !b {
        return;
    }
    let file = match load_ron::<WeaponsFile>(w.watch.path()) {
        Ok(f) => f,
        Err(e) => return warn!("weapons not reloaded: {e}"),
    };
    match Weapons::build(&file, &mut images, &mut layouts) {
        Ok(b) => {
            w.file = file;
            w.blades = b.blades;
            w.pointers = b.pointers;
            w.turned = b.turned;
            w.bows = b.bows;
            w.arrow = b.arrow;
            w.arrow_in = b.arrow_in;
            info!("weapons reloaded");
        }
        Err(e) => warn!("weapons not reloaded: {e}"),
    }
}

// ---- state ----

/// What a creature holds in its hand (a weapon id), if anything.
#[derive(Component, Default, Clone, Debug, PartialEq)]
pub struct Wielding(pub Option<String>);

/// Swing at `at` (a world point) with what's wielded; during a swing, the
/// next move of the combo is queued.
#[derive(Message, Clone, Copy, Debug)]
pub struct MeleeRequest {
    pub attacker: Entity,
    pub at: Vec2,
    /// A fresh press, not the button held: only that starts (or queues) a
    /// down-strike, so holding it doesn't pogo on and on by itself.
    pub fresh: bool,
}

/// When hits land (touch, swings, then `apply_hits`): after it, `Felt`
/// says how each did.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Hits;

/// Something was struck: every hit is one of these, and one system
/// (`apply_hits`) does what hits do, whatever struck.
#[derive(Message, Clone, Copy, Debug)]
pub struct Hit {
    /// Who struck it, if anyone's known (for what killed the player: none,
    /// the nearest foe to where it landed).
    pub by: Option<Entity>,
    pub target: Entity,
    pub damage: f32,
    /// What kind of hurt it is (a blade's slash, a point's pierce, a blow).
    pub harm: crate::creatures::Harm,
    /// The knockback (cells/s) and how long it takes control away.
    pub knock: Vec2,
    pub stun: f32,
    /// Where it struck, and which way the blow was going.
    pub at: Vec2,
    pub dir: Vec2,
    /// How hard it lands, for the hit-stop (1: a shortsword's slash).
    pub weight: f32,
    /// A critical hit (the stats' crit chance): more sparks, a longer stop.
    pub crit: bool,
}

/// A hit as it landed: what it meant to do and what it did (its kind's
/// multiplier and armour between), as a share of the target's health
/// (negative: it healed). How it's shown (`hurt::react`) and heard comes
/// from this.
#[derive(Message, Clone, Copy, Debug)]
pub struct Felt {
    pub target: Entity,
    pub meant: f32,
    pub dealt: f32,
    pub share: f32,
    pub harm: crate::creatures::Harm,
    pub at: Vec2,
    pub dir: Vec2,
    pub weight: f32,
    pub crit: bool,
}

/// What a swing does to the swinger: a lunge forward, a pogo off what it
/// struck (which gives back its air jumps and dash).
#[derive(Message, Clone, Copy, Debug)]
pub struct Recoil {
    pub who: Entity,
    pub add: Vec2,
    pub pogo: Option<Pogo>,
    /// A down-strike under way: driven down this much faster (cells/s), up
    /// to this fast, what it has sideways kept (0, 0: only that).
    pub dive: Option<(f32, f32)>,
}

/// A bounce off what a down-strike struck.
#[derive(Clone, Copy, Debug)]
pub struct Pogo {
    /// Up to this share of its own jump's height (`pogo` in weapons.ron).
    pub share: f32,
    /// How far past its edge the swinger was (-1 … 1, its side; 0: over it).
    pub aside: f32,
}

/// How a bounce leaves: the way in, mirrored, so much of its slant kept (a
/// steep strike goes up, a shallow one skims off low and far), up to so
/// much (degrees); never slower sideways than it came, to so many times its
/// run speed; what it has sideways then lasts this long (s) unless it
/// steers against it. Off the side of what it struck, tipped away from it
/// by up to `POGO_GLANCE` degrees (never against the way it's going).
const POGO_LEAN: f32 = 0.6;
const POGO_LEAN_MOST: f32 = 30.0;
const POGO_ACROSS: f32 = 2.0;
const POGO_GLANCE: f32 = 12.0;
const POGO_COAST: f32 = 0.55;

/// Its velocity off what it struck, come in at `v`; `up` the bounce's speed.
fn bounce_off(v: Vec2, up: f32, run: f32, aside: f32) -> Vec2 {
    let lean = (v.x.abs().atan2(v.y.abs().max(1.0)) * POGO_LEAN).min(POGO_LEAN_MOST.to_radians());
    let across = (up * lean.sin()).max(v.x.abs()).min(run * POGO_ACROSS) * if v.x == 0.0 { 0.0 } else { v.x.signum() };
    let glance = if across.abs() < 15.0 || across * aside > 0.0 { up * POGO_GLANCE.to_radians().sin() * aside } else { 0.0 };
    Vec2::new((across + glance).clamp(-run * POGO_ACROSS, run * POGO_ACROSS), up * lean.cos())
}

/// Contact damage: what it touches of another side (anyone can touch the
/// neutral) is hit, then it rests `every` s. Every foe has it (`of`: by
/// its health and heft, unless its file says otherwise or `touchless`),
/// as in Hollow Knight: a brush with one hurts a little and knocks you
/// clear; then you're untouchable a moment (`after_hit`).
#[derive(Component, Clone, Copy, Debug, Deserialize)]
pub struct Touch {
    pub damage: f32,
    /// What kind of hurt: a bite pierces (the default), a slime's touch
    /// is a blow, an acid slime's burns.
    #[serde(default = "pierce")]
    pub harm: crate::creatures::Harm,
    #[serde(default)]
    pub knock: f32,
    #[serde(default)]
    pub stun: f32,
    #[serde(default = "touch_every")]
    pub every: f32,
    /// A coating it leaves on what it touches (coatings.ron: a plague
    /// rat's bite, venom).
    #[serde(default)]
    pub coat: Option<LastingName>,
    /// It sets what it touches alight (an ember bat).
    #[serde(default)]
    pub ignites: bool,
    #[serde(skip)]
    rest: f32,
}

/// A name read once and kept for good (a handful: coatings'), so what
/// holds it can be copied.
#[derive(Clone, Copy, Debug)]
pub struct LastingName(pub &'static str);

impl<'de> Deserialize<'de> for LastingName {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let name = String::deserialize(d)?;
        Ok(LastingName(Box::leak(name.into_boxed_str())))
    }
}

fn slash() -> crate::creatures::Harm {
    crate::creatures::Harm::Slash
}

fn pierce() -> crate::creatures::Harm {
    crate::creatures::Harm::Pierce
}

fn touch_every() -> f32 {
    0.6
}

/// A foe's touch by its build: a share of its health (`TOUCH_SHARE`, from
/// `TOUCH_LEAST` to `TOUCH_MOST`), a blow, knocking clear harder the
/// heavier it is.
const TOUCH_SHARE: f32 = 0.04;
const TOUCH_LEAST: f32 = 2.0;
const TOUCH_MOST: f32 = 12.0;
const TOUCH_KNOCK: f32 = 150.0;
const TOUCH_KNOCK_HEFT: f32 = 40.0;

impl Touch {
    /// Not for so long (s): at something it can be got through.
    pub fn hold(&mut self, secs: f32) {
        self.rest = self.rest.max(secs);
    }

    pub fn of(health: f32, heft: f32) -> Touch {
        Touch {
            damage: (health * TOUCH_SHARE).clamp(TOUCH_LEAST, TOUCH_MOST).round(),
            harm: crate::creatures::Harm::Blunt,
            knock: TOUCH_KNOCK + TOUCH_KNOCK_HEFT * heft.min(4.0),
            stun: 0.12,
            every: 1.0,
            coat: None,
            ignites: false,
            rest: 0.0,
        }
    }
}

type Toucher<'a> = (Entity, &'a mut Touch, &'a Kinematics, Option<&'a Team>, &'a Health, Option<&'a crate::creatures::body::goo::Goo>);
type Touched<'a> = (Entity, &'a Kinematics, Option<&'a Team>, Option<&'a mut Invulnerable>, &'a Health, Option<&'a crate::creatures::body::elements::Coated>);

/// Things that hurt by touch hit what they touch, mid-move or not (the
/// grace after a hit keeps a move's blow and its touch from both landing):
/// not while it's stunned or dying; not asleep or still coming up
/// (dormant). A dash slips blows, not bodies: a touch breaks it.
#[allow(clippy::too_many_arguments)]
fn touch(
    mut commands: Commands,
    coatings: Res<crate::creatures::body::elements::Coatings>,
    mut hits: MessageWriter<Hit>,
    mut recoil: MessageWriter<Recoil>,
    mut touchers: Query<Toucher, (Without<crate::creatures::Dormant>, Without<crate::creatures::Disguised>)>,
    mut bodies: Query<Touched, (With<Health>, Without<Untouched>)>,
    factions: Query<&crate::creatures::factions::Faction>,
    pogo: (Query<&Swing>, Query<(), With<PogoGrace>>),
    sim: Res<crate::world::SimWorld>,
) {
    let (swings, graced) = pogo;
    for (me, mut t, k, team, health, goo) in &mut touchers {
        t.rest -= DT;
        let stunned = k.loco.state == platypus_physics::MoveState::Stunned;
        if t.rest > 0.0 || stunned || health.hp <= 0.0 {
            continue;
        }
        for (e, tk, tteam, mut inv, th, tcoat) in &mut bodies {
            if e == me || inv.as_ref().is_some_and(|i| i.left > 0.0 && !i.dodge) {
                continue;
            }
            // (Its blade wins over a body: a down-strike live over what it
            // strikes, or just bounced off something, and touch doesn't hurt.)
            if graced.contains(e) || swings.get(e).is_ok_and(|sw| sw.down && sw.live && k.body.pos.y < tk.body.pos.y) {
                continue;
            }
            // (Not its own side, unless their factions are at war; and a
            // critter can't hurt a critter.)
            let war = crate::creatures::factions::hostile(factions.get(me).ok(), factions.get(e).ok());
            match (team, tteam) {
                (Some(a), Some(b)) if (a == b || a.allied(*b)) && !war => continue,
                (Some(Team::Neutral), _) => continue,
                _ => {}
            }
            let d = tk.body.pos - k.body.pos;
            // (Its body, and a slime's goo too: what's in its goo it touches.)
            let (lo, hi) = (k.body.pos - k.body.half, k.body.pos + k.body.half);
            let (lo, hi) = goo.and_then(|g| g.extent()).map_or((lo, hi), |(a, b)| (lo.min(a), hi.max(b)));
            let (tlo, thi) = (tk.body.pos - tk.body.half, tk.body.pos + tk.body.half);
            if tlo.x > hi.x + 0.75 || thi.x < lo.x - 0.75 || tlo.y > hi.y + 0.75 || thi.y < lo.y - 0.75 {
                continue;
            }
            // (Nor through a wall they're each against a side of.)
            if !crate::creatures::moves::unwalled(&sim, k.body.pos, tk.body.pos) {
                continue;
            }
            let push = (Vec2::new(d.x, 0.0).normalize_or(Vec2::X * k.loco.facing) + Vec2::new(0.0, 0.4)).normalize() * t.knock;
            if let Some(i) = inv.as_mut().filter(|i| i.dodge) {
                i.left = 0.0;
            }
            hits.write(Hit { by: Some(me), target: e, damage: t.damage, harm: t.harm, knock: push, stun: t.stun, at: k.body.pos + d * 0.5, dir: d.normalize_or(Vec2::X), weight: t.damage / 12.0, crit: false });
            // Crisp nip/bump recoil on the toucher so rats and slimes bounce
            // cleanly back a step after biting instead of gluing onto your boots!
            let back_x = if d.x.abs() > 0.1 { -d.x.signum() } else { -k.loco.facing };
            recoil.write(Recoil { who: me, add: Vec2::new(back_x * 85.0, 40.0), pogo: None, dive: None });
            if let Some(LastingName(name)) = t.coat.filter(|n| coatings.by_name.contains_key(n.0)) {
                crate::creatures::body::elements::stain(&mut commands, e, name, 0.5, &coatings);
            }
            if t.ignites {
                crate::creatures::body::elements::catch_fire(&mut commands, e, &th, tcoat, &coatings, 0.35);
            }
            t.rest = t.every;
            break;
        }
    }
}

/// Just hit, untouchable a while (`after_hit`: the player's grace): it
/// blinks till it's over.
#[derive(Component)]
pub struct Graced(f32);

/// How fast the grace blinks (seconds a blink).
const BLINK: f32 = 0.09;

fn blink(mut commands: Commands, time: Res<Time>, mut q: Query<(Entity, &mut Graced, &mut Visibility, Option<&crate::creatures::ghosts::Terrified>)>) {
    for (e, mut g, mut vis, terror) in &mut q {
        g.0 -= time.delta_secs();
        if g.0 <= 0.0 {
            *vis = Visibility::Inherited;
            commands.entity(e).remove::<Graced>();
            continue;
        }
        // (Frozen with fright, it's seen to be.)
        *vis = if (g.0 / BLINK) as i32 % 2 == 0 || terror.is_some_and(|t| t.held()) { Visibility::Inherited } else { Visibility::Hidden };
    }
}

/// A body started a dash (a dodge).
#[derive(Message, Clone, Copy, Debug)]
pub struct Dashed(pub Entity);

/// A blade sweeping (a swing's live part), this tick: its cells in the
/// world, how hard it pushes (knockback), whose. For what a blade can meet
/// that isn't a body: a dread knight's flail (parried, batted along).
pub struct LiveBlade {
    pub who: Entity,
    pub cells: Vec<Vec2>,
    pub knock: f32,
    /// What it does (no crit), and which way it points.
    pub damage: f32,
    pub dir: Vec2,
}

#[derive(Resource, Default)]
pub struct LiveBlades(pub Vec<LiveBlade>);

impl LiveBlades {
    /// Where a blade (not `me`'s) meets the line from `a` to `b` (a toad's
    /// tongue, a spider's silk), if one does.
    pub fn across(&self, a: Vec2, b: Vec2, me: Entity) -> Option<Vec2> {
        self.meets(a, b, me).map(|(_, at)| at)
    }

    /// The blade that does, and where.
    pub fn meets(&self, a: Vec2, b: Vec2, me: Entity) -> Option<(&LiveBlade, Vec2)> {
        let ab = b - a;
        let near = |p: Vec2| {
            let k = if ab.length_squared() > 1e-6 { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
            p.distance(a + ab * k)
        };
        self.0.iter().filter(|bl| bl.who != me).find_map(|bl| bl.cells.iter().find(|c| near(**c) <= 2.5).map(|&at| (bl, at)))
    }
}

/// A swing under way.
#[derive(Component, Debug)]
pub struct Swing {
    weapon: usize,
    mv: usize,
    t: f32,
    /// Where it's aimed, degrees from level (facing right), and the facing.
    pub aim: f32,
    facing: f32,
    /// The blade's angle from where it was held when the swing began.
    start: f32,
    /// The blade's angle last tick (world-relative to facing), and now.
    prev: Option<f32>,
    pub angle: f32,
    pub thrust: f32,
    hit: Vec<Entity>,
    /// The next swing asked for during this one: its aim, facing, and
    /// whether it's a down-strike.
    queued: Option<(f32, f32, bool)>,
    clanged: bool,
    /// Into a liquid already (its first going in bursts up).
    splashed: bool,
    lunged: bool,
    /// Its whoosh heard (as the blade starts to move).
    whooshed: bool,
    /// Enemy telegraph glint fired at the poised apex of windup.
    glinted: bool,
    /// 0..1 progress through windup (1.0 once active/recovery).
    windup_frac: f32,
    /// A down-strike (struck downward in the air): what it hits (a
    /// creature, a hostile spell, a hazard: lava, fire, acid, web) bounces
    /// the swinger off it, once a strike.
    down: bool,
    /// An up strike (aimed steeply up: `UP_AIM`): the move swung round
    /// straight up, held up over the head.
    up: bool,
    bounced: bool,
    /// A dash attack; off the ground since it began (a leaping smash slams
    /// where it comes down), and whether it has.
    dash: bool,
    aloft: bool,
    slammed: bool,
    /// Its blade live this tick (a down-strike live over what it strikes:
    /// that can't hurt you by touch, `touch`).
    pub(crate) live: bool,
    /// Earned from a timed deflect/parry: critical 1.75× counter-strike.
    riposte: bool,
}

impl Swing {
    /// A down-strike (a pogo) under way.
    pub fn downward(&self) -> bool {
        self.down
    }

    /// Its blade on its way, not live yet.
    pub fn coming(&self) -> bool {
        !self.whooshed
    }
}

/// A blade through grass flings the clippings this fast (cells/tick), the
/// way it swept.
const BLADE_FLING: f32 = 1.2;
/// A blade through a liquid throws up to this many of its cells a tick, at
/// up to this speed (cells/tick: ~10 cells high); where it first goes in, a
/// burst: this many, this much faster, spread this much wider (radians).
const SPLASH_CELLS: usize = 14;
const SPLASH_SPEED: f32 = 2.7;
const SPLASH_BURST: usize = 80;
const SPLASH_BURST_SPEED: f32 = 1.8;
const SPLASH_BURST_SPREAD: f32 = 0.95;

/// Aimed at least this far below level (the sine), a swing in the air is a
/// down-strike (S held: always).
const DOWN_AIM: f32 = 0.34;
/// A down-strike is live no longer than this (s), after a
/// windup no longer than `DOWN_WINDUP`, back in no longer than `DOWN_BACK`;
/// its blade reaches this much further down, and it strikes whatever's
/// within this of a body's box, not only its picture (a pogo's to be timed,
/// not threaded).
const DOWN_LIVE: f32 = 0.15;
const DOWN_REACH: f32 = 5.0;
const DOWN_GRACE: f32 = 5.0;
/// A pogo's bounce: this long after it, what it bounced off (anything)
/// can't hurt you by touch (`PogoGrace`).
const POGO_GRACE: f32 = 0.2;
/// Struck this long after a dash ends (or during it): its dash attack.
const DASH_AFTER: f32 = 0.12;
/// A dash attack pulls up this far (cells) short of what it's aimed at.
const DASH_SHORT: f32 = 6.0;
const DOWN_WINDUP: f32 = 0.04;
const DOWN_BACK: f32 = 0.07;
/// While it strikes, what it has sideways lasts this much longer (s).
const DIVE_COAST: f32 = 0.05;

/// Just bounced off something with a down-strike: no touch hurts it for a
/// moment (`POGO_GRACE`).
#[derive(Component)]
pub struct PogoGrace(f32);

/// Its dash cut short by its dash attack (`end_dashes`).
#[derive(Component)]
struct EndDash;

/// Dashes cut short by their dash attacks.
fn end_dashes(mut commands: Commands, mut q: Query<(Entity, &mut Kinematics), With<EndDash>>) {
    for (e, mut k) in &mut q {
        k.loco.end_dash();
        commands.entity(e).remove::<EndDash>();
    }
}

/// Dashed just now: a strike now is its weapon's dash attack (`DASH_AFTER`
/// past the dash's end).
#[derive(Component)]
pub struct DashWindow(f32);

/// Between swings: which move of the combo comes next, and how long since
/// the last ended.
#[derive(Component, Default)]
pub struct Combo {
    next: usize,
    idle: f32,
}

/// What swings and dodges cost; it comes back after a pause.
#[derive(Component, Clone, Copy, Debug)]
pub struct Stamina {
    pub cur: f32,
    pub max: f32,
    /// A second, once it's been `wait` s since the last spend.
    pub regen: f32,
    pub wait: f32,
    since: f32,
}

impl Stamina {
    pub fn new(max: f32) -> Self {
        Stamina { cur: max, max, regen: 45.0, wait: 0.5, since: 1.0 }
    }

    pub(crate) fn spend(&mut self, n: f32) {
        self.cur = (self.cur - n).max(0.0);
        self.since = 0.0;
    }
}

/// How a creature takes hits: `poise` damage shrugged off (no stun, a
/// quarter of the knockback) before one staggers it (full knockback, stun,
/// its own swing broken off), coming back after a pause; knockback divided
/// by `heft`; `after_hit` s untouchable after being hit.
#[derive(Component, Clone, Copy, Debug)]
pub struct Sturdy {
    pub poise: f32,
    left: f32,
    pub heft: f32,
    pub after_hit: f32,
    since: f32,
}

impl Sturdy {
    /// Nothing worn off it: at an attack it's to finish.
    pub fn brace(&mut self) {
        self.left = self.poise;
    }

    pub fn new(poise: f32, heft: f32, after_hit: f32) -> Self {
        Sturdy { poise, left: poise, heft: heft.max(0.1), after_hit, since: 0.0 }
    }
}

/// Seconds without a hit before poise is whole again.
const POISE_BACK: f32 = 1.5;

/// Nothing hurts it for `left` s (a dodge, a grace): what it loses is
/// given back. A dodge (`dodge`: a dash) slips blows, not bodies: a touch
/// breaks it (`left` 0: over, nothing given back).
#[derive(Component, Clone, Copy, Debug)]
pub struct Invulnerable {
    pub left: f32,
    pub(crate) hp: f32,
    pub(crate) dodge: bool,
}

/// The world all but stops for a moment on a hit.
#[derive(Resource, Default)]
pub(crate) struct HitStop {
    left: f32,
    /// The speed to go back to (while stopped).
    saved: Option<f32>,
}

impl HitStop {
    pub(crate) fn hit(&mut self, secs: f32) {
        self.left = self.left.max(secs);
    }
}

fn hit_stop(real: Res<Time<Real>>, mut stop: ResMut<HitStop>, mut virt: ResMut<Time<Virtual>>) {
    if stop.left > 0.0 {
        if stop.saved.is_none() {
            stop.saved = Some(virt.relative_speed());
            virt.set_relative_speed(STOP_SPEED);
        }
        stop.left -= real.delta_secs();
    } else if let Some(s) = stop.saved.take() {
        virt.set_relative_speed(s);
    }
}

// ---- systems ----

/// A dragged blade's sparks off stone: how many a second, what.
const SCRAPES: f32 = 9.0;
static SCRAPE: std::sync::LazyLock<crate::magic::runes::Emitter> = std::sync::LazyLock::new(|| crate::magic::runes::Emitter {
    count: 1.0,
    life: (0.12, 0.3),
    colors: vec![(255, 220, 150), (240, 150, 70)],
    speed: 38.0,
    spread: 0.8,
    gravity: 220.0,
    drag: 1.0,
    size: 0.8,
    jitter: 0.0,
    glow: true,
});

type Fighter<'a> = (&'a Kinematics, &'a Wielding, Option<&'a mut Swing>, Option<&'a mut Combo>, Option<&'a mut Stamina>, Option<&'a crate::creatures::Controls>, Option<&'a DashWindow>, Option<&'a crate::gear::hook::Rope>, Option<&'a mut crate::gear::shield::Guard>);
type Holder<'a> = (Entity, &'a Wielding, &'a Kinematics, Option<&'a HandPos>, Option<&'a Swing>, Option<&'a crate::archery::Nocked>, Option<&'a Aiming>, Option<&'a Children>, Option<&'a crate::gear::shield::Guard>, Has<crate::creatures::player::LocalPlayer>, Option<&'a crate::creatures::stalk::Stalk>, Option<&'a Animator>);

/// Swings begin (or queue the next) when asked for.
fn start_swings(
    mut commands: Commands,
    mut asks: MessageReader<MeleeRequest>,
    weapons: Option<Res<Weapons>>,
    mut q: Query<Fighter>,
) {
    let Some(weapons) = weapons else { return };
    for ask in asks.read() {
        let Ok((k, wielding, swing, combo, stamina, controls, dash_window, rope, mut guard)) = q.get_mut(ask.attacker) else { continue };
        let Some(w) = wielding.0.as_deref().and_then(|id| weapons.index(id)) else { continue };
        // In the air, S held or aimed well below: a down-strike (never
        // hanging on a rope: no pogo off a grapple).
        let d = ask.at - k.body.pos;
        let held_down = controls.is_some_and(|c| c.0.move_y < 0.0 || c.0.down);
        let roped = rope.is_some_and(|r| r.roped());
        let down = !k.loco.grounded() && !roped && (held_down || d.normalize_or_zero().y < -DOWN_AIM);
        let facing = if d.x.abs() > 0.5 { d.x.signum() } else { k.loco.facing };
        let aim = if down { -90.0 } else { d.y.atan2(d.x.abs()).to_degrees() };
        let (aim, up) = upward(aim, down);
        if down && !ask.fresh {
            continue;
        }
        if let Some(mut s) = swing {
            // During a swing, the next is queued.
            s.queued = Some((aim, facing, down));
            continue;
        }
        let def = weapons.def(w);
        // Dashing (or just dashed): its dash attack, once a dash.
        let dash = !down && dash_window.is_some() && def.dash.is_some();
        if dash {
            commands.entity(ask.attacker).remove::<DashWindow>();
        }
        let mv_i = combo.as_ref().map_or(0, |c| if c.idle <= weapons.file.combo_gap { c.next % def.moves.len().max(1) } else { 0 });
        let Some(_mv) = def.move_of(mv_i, down, dash) else { continue };
        let _ = stamina;
        let riposte = guard.as_mut().is_some_and(|g| {
            if g.riposte > 0.0 {
                g.riposte = 0.0;
                true
            } else {
                false
            }
        });
        commands.entity(ask.attacker).insert(Swing {
            weapon: w,
            mv: mv_i,
            t: 0.0,
            aim,
            facing,
            start: def.rest - aim,
            prev: None,
            angle: def.rest,
            thrust: 0.0,
            hit: Vec::new(),
            queued: None,
            clanged: false,
            splashed: false,
            lunged: false,
            whooshed: false,
            glinted: false,
            windup_frac: 0.0,
            down,
            up,
            bounced: false,
            slammed: false,
            dash,
            aloft: false,
            live: false,
            riposte,
        });
    }
}

/// Aimed this steeply up (degrees), a swing's an up strike: swung round
/// straight up, its blade raised this far (cells) to clear the head, its
/// arc this much of the move's.
const UP_AIM: f32 = 60.0;
const UP_RAISE: f32 = 8.4;
const UP_FOCUS: f32 = 0.65;
/// A swing's arc drawn in round its middle to this share (where you point
/// matters), and kept off the head and the legs: never further round than
/// these (degrees from level).
const ARC_FOCUS: f32 = 0.8;
const HEAD_LIMIT: f32 = 115.0;
const LEG_LIMIT: f32 = -115.0;
/// A blow's knock lifted this much (a share of it, besides the move's
/// launch); a lunge aimed up lifts this share of it; an up strike in the
/// air lifts you to this speed (cells/s).
const KNOCK_LIFT: f32 = 0.3;
const LUNGE_LIFT: f32 = 0.5;
const UP_LIFT: f32 = 140.0;

/// An aim, steeply up: an up strike, straight up.
fn upward(aim: f32, down: bool) -> (f32, bool) {
    if !down && aim > UP_AIM { (90.0, true) } else { (aim, false) }
}

/// A move's blade angle from the aim, as swung: its arc drawn in round its
/// middle, and (aimed freely) kept off the head and the legs. A down-strike
/// and a dash attack are as their moves say.
fn shaped(mv: &MoveDef, rel: f32, aim: f32, up: bool, as_written: bool) -> f32 {
    if as_written || mv.from == mv.to {
        return rel;
    }
    let mid = (mv.from + mv.to) / 2.0;
    let rel = mid + (rel - mid) * if up { UP_FOCUS } else { ARC_FOCUS };
    if up {
        return rel;
    }
    (aim + rel).clamp(LEG_LIMIT, HEAD_LIMIT) - aim
}

/// A dash is a dodge: it costs stamina and nothing hurts you for a moment.
fn dodge(mut commands: Commands, mut dashed: MessageReader<Dashed>, mut q: Query<(&Health, Option<&mut Stamina>, Option<&Invulnerable>)>) {
    for &Dashed(e) in dashed.read() {
        let Ok((h, stamina, now)) = q.get_mut(e) else { continue };
        if let Some(mut s) = stamina {
            s.spend(DODGE_COST);
        }
        commands.entity(e).insert(DashWindow(DODGE_SAFE.max(0.14) + DASH_AFTER));
        // (Not over a grace that's longer.)
        if now.is_some_and(|i| !i.dodge && i.left >= DODGE_SAFE) {
            continue;
        }
        commands.entity(e).insert(Invulnerable { left: DODGE_SAFE, hp: h.hp, dodge: true });
    }
}

/// Dash windows and pogo graces run out.
fn windows(mut commands: Commands, mut dashes: Query<(Entity, &mut DashWindow)>, mut graces: Query<(Entity, &mut PogoGrace)>) {
    for (e, mut w) in &mut dashes {
        w.0 -= DT;
        if w.0 <= 0.0 {
            commands.entity(e).remove::<DashWindow>();
        }
    }
    for (e, mut g) in &mut graces {
        g.0 -= DT;
        if g.0 <= 0.0 {
            commands.entity(e).remove::<PogoGrace>();
        }
    }
}

fn stamina(mut q: Query<(&mut Stamina, Option<&Kinematics>)>, mut combos: Query<&mut Combo, Without<Swing>>, mut sturdy: Query<&mut Sturdy>) {
    for mut s in &mut sturdy {
        s.since += DT;
        if s.since >= POISE_BACK {
            s.left = s.poise;
        }
    }
    for (mut s, k) in &mut q {
        // (A sprint tires you: out of breath, it ends.)
        if k.is_some_and(|k| k.loco.sprinting) {
            s.spend(SPRINT_DRAIN * DT);
        }
        s.since += DT;
        if s.since >= s.wait {
            s.cur = (s.cur + s.regen * DT).min(s.max);
        }
    }
    for mut c in &mut combos {
        c.idle += DT;
    }
}

/// Not there to be struck: blades, arrows and spells go through it, and
/// nothing burns it, throws it or holds it (a ghost that isn't yet, or
/// isn't only, here). What it's on hasn't got a `Hit` coming to it at all,
/// where `Invulnerable` takes one and gives back what it cost.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Untouched;

/// Just before damage is noticed: what the untouchable lost comes back.
pub fn guard(mut commands: Commands, mut q: Query<(Entity, &mut Invulnerable, &mut Health)>) {
    for (e, mut inv, mut h) in &mut q {
        // (A dodge broken by a touch gives nothing back.)
        if inv.left > 0.0 {
            h.hp = h.hp.max(inv.hp);
        }
        inv.hp = h.hp;
        inv.left -= DT;
        if inv.left <= 0.0 {
            commands.entity(e).remove::<Invulnerable>();
        }
    }
}

type Swinger<'a> = (Entity, &'a mut Swing, &'a Kinematics, Option<&'a HandPos>, Option<&'a Team>, Option<&'a crate::gear::Stats>, Option<&'a crate::gear::Equipment>, Option<&'a Invulnerable>, (Option<&'a crate::gear::hook::Rope>, Option<&'a crate::magic::field::Slowed>, Option<&'a crate::creatures::MoveStats>, Has<crate::creatures::player::LocalPlayer>));
type Target<'a> = (
    Entity,
    &'a Kinematics,
    Option<&'a Team>,
    Option<&'a Animator>,
    Has<Invulnerable>,
    Option<&'a crate::creatures::body::parts::Parts>,
    Option<&'a crate::creatures::body::goo::Goo>,
);

/// Swings move on a tick; while they sweep, they hit.
#[allow(clippy::too_many_arguments)]
fn swing(
    mut commands: Commands,
    weapons: Option<Res<Weapons>>,
    mut sim: ResMut<SimWorld>,
    mut sparks: ResMut<Sparks>,
    mut hits: MessageWriter<Hit>,
    mut recoil: MessageWriter<Recoil>,
    mut swingers: Query<Swinger>,
    targets: Query<Target, (With<Health>, Without<Untouched>)>,
    items: Option<Res<crate::hands::items::Items>>,
    coatings: Res<crate::creatures::body::elements::Coatings>,
    spells: Query<(Entity, &crate::magic::Spell)>,
    (mut stop, mut trauma, mut sounds, ids, tempo): (ResMut<HitStop>, ResMut<crate::fx::Trauma>, MessageWriter<crate::sound::PlaySound>, Query<&crate::creatures::Stable>, Res<crate::tempo::Tempo>),
    factions: Query<&crate::creatures::factions::Faction>,
    mut blades: ResMut<LiveBlades>,
    mut lifted: Local<std::collections::HashSet<Entity>>,
) {
    blades.0.clear();
    let Some(weapons) = weapons else { return };
    let none = crate::gear::Stats::default();
    for (me, mut s, k, hand, team, stats, eq, inv, (rope, slowed, moves, player)) in &mut swingers {
        // (Grappled mid-swing: a down-strike doesn't bounce.)
        let roped = rope.is_some_and(|r| r.roped());
        if roped && s.down {
            s.bounced = true;
        }
        let dodging = inv.is_some_and(|i| i.dodge);
        let stats = stats.unwrap_or(&none);
        // What the weapon leaves on what it hits (venom).
        let coat = eq.and_then(|eq| eq.held).and_then(|h| items.as_ref()?.def(h.item).gear.as_ref()?.on_hit.as_ref()).filter(|n| coatings.by_name.contains_key(*n)).cloned();
        let def = weapons.def(s.weapon).clone();
        let Some(mut mv) = def.move_of(s.mv, s.down, s.dash).cloned() else {
            commands.entity(me).remove::<Swing>();
            continue;
        };
        // (A down-strike's live only a moment, however long its swing: a
        // pogo's to be timed, as Hollow Knight's. Its sweep is that moment,
        // and it's quickly back: what you see is when it strikes.)
        if s.down {
            mv.windup = mv.windup.min(DOWN_WINDUP);
            mv.active = mv.active.min(DOWN_LIVE);
            mv.recovery = mv.recovery.min(DOWN_BACK);
            mv.thrust += DOWN_REACH;
        }
        let is_enemy = team != Some(&Team::Player);
        if is_enemy {
            let floor = if s.mv == 0 { ENEMY_WINDUP_MIN_FIRST } else { ENEMY_WINDUP_MIN_COMBO };
            mv.windup = (mv.windup * ENEMY_WINDUP_SCALE).max(floor);
        }
        s.t += DT * stats.mult(crate::gear::Stat::AttackSpeed) * crate::magic::field::share(slowed);
        let grounded = k.loco.grounded();
        // A down-strike's swipe drives it down faster (the lighter it falls,
        // the less), and what it has sideways is kept all through.
        if s.down && !s.bounced && !grounded && !roped {
            let weight = crate::zerog::gravity_at(&sim, k.body.pos.y);
            if weight >= crate::zerog::WEIGHTLESS {
                let (more, most) = weapons.file.drop;
                let more = if mv.active_at(s.t) { more * mv.drop * weight.min(1.0) * DT } else { 0.0 };
                recoil.write(Recoil { who: me, add: Vec2::ZERO, pogo: None, dive: Some((more, most)) });
            }
        }
        // Done: the next swing if it was asked for (melee swings are stamina-free,
        // Hollow Knight style; stamina is reserved for dash, sprint & guard).
        if s.t >= mv.length() {
            let next = if s.dash { 0 } else if s.down { s.mv } else { (s.mv + 1) % def.moves.len() };
            let _ = stamina;
            if let Some((aim, facing, down)) = s.queued.take() {
                let down = down && !grounded && !roped;
                let Some(_m) = def.move_of(next, down, false) else { continue };
                s.mv = next;
                s.down = down;
                (s.aim, s.up) = upward(if down { -90.0 } else { aim }, down);
                s.facing = facing;
                s.t = 0.0;
                s.start = s.angle - s.aim;
                s.prev = None;
                s.hit.clear();
                s.clanged = false;
                s.lunged = false;
                s.whooshed = false;
                s.glinted = false;
                s.windup_frac = 0.0;
                s.bounced = false;
                s.slammed = false;
                s.dash = false;
                s.aloft = false;
                continue;
            }
            commands.entity(me).remove::<Swing>().insert(Combo { next, idle: 0.0 });
            continue;
        }
        // A dash attack's smash: up off the ground, then slamming where it
        // comes down (or where it is, if it never left it).
        if s.dash && mv.slam > 0.0 && !s.slammed && s.t >= mv.windup {
            s.aloft |= !grounded;
            if grounded && (s.aloft || s.t >= mv.windup + mv.active) {
                s.slammed = true;
                slam(me, k, team, &def, &mv, stats, &targets, &mut hits, &mut sparks, &mut trauma, &weapons.file.clang);
                sounds.write(crate::sound::PlaySound::at("slam", k.body.pos - Vec2::Y * k.body.half.y));
            }
        }
        let (rel, thrust) = if is_enemy { mv.pose_enemy(s.t, s.start) } else { mv.pose(s.t, s.start, s.down) };
        s.windup_frac = if mv.windup > 1e-4 { (s.t / mv.windup).clamp(0.0, 1.0) } else { 1.0 };
        // (An up strike's blade raised clear over the head.)
        let thrust = thrust + if s.up { UP_RAISE } else { 0.0 };
        let angle = s.aim + shaped(&mv, rel, s.aim, s.up, s.down || s.dash);
        s.angle = angle;
        s.thrust = thrust;
        let facing = s.facing;
        let dir = |a: f32| Vec2::new(a.to_radians().cos() * facing, a.to_radians().sin());
        // The arm follows the blade.
        let hand_at = hand.and_then(|h| h.at).unwrap_or(k.body.pos);
        commands.entity(me).insert(Aiming { at: hand_at + dir(angle) * 45.0, left: 0.1 });
        // Enemy melee poise glint right as the weapon reaches its raised apex (~145 ms before strike).
        if is_enemy && !s.glinted && s.windup_frac >= 0.62 && s.t < mv.windup {
            s.glinted = true;
            let glint_at = hand_at + dir(angle) * 14.0;
            sparks.emit(&MELEE_GLINT, MELEE_GLINT.count as usize, glint_at, dir(angle), Vec2::ZERO);
            let is_blade = matches!(mv.harm.unwrap_or(def.harm), crate::creatures::Harm::Slash | crate::creatures::Harm::Pierce)
                && !def.id.contains("claw")
                && !def.id.contains("bite");
            if is_blade {
                sounds.write(crate::sound::PlaySound::at("glance", glint_at).pitch(1.42).volume(0.24));
            }
        }
        // A dash attack doesn't run on past what it's aimed at while it winds
        // up. A leaping smash leaves the ground as it begins, to come down
        // on it (nothing there: as far as it was going); a thrust, which
        // only meets what's ahead, is up to it as the blade comes out.
        let leaps = s.dash && mv.slam > 0.0 && !s.lunged;
        if s.dash && s.t < mv.windup && (leaps || mv.from == mv.to) {
            let going = if k.body.vel.x.abs() > 1.0 { k.body.vel.x.signum() } else { facing };
            let secs = if leaps { moves.map_or(0.35, |m| tempo.apply(&m.0, player).air_time(mv.hop)) } else { (mv.windup - s.t).max(DT) };
            let ahead = targets
                .iter()
                .filter(|(te, _, tteam, ..)| *te != me && !team.zip(*tteam).is_some_and(|(a, b)| a.allied(*b)))
                .filter(|(_, tk, ..)| (tk.body.pos.y - k.body.pos.y).abs() < k.body.half.y + tk.body.half.y + 16.0)
                .map(|(_, tk, ..)| ((tk.body.pos.x - k.body.pos.x) * going, k.body.half.x + tk.body.half.x))
                .filter(|(dx, near)| *dx > -near)
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let brake = ahead.map(|(dx, near)| ((dx - near - DASH_SHORT) / secs).max(0.0)).filter(|v| *v < k.body.vel.x.abs());
            if leaps || brake.is_some() {
                s.lunged |= leaps;
                let across = brake.map_or(0.0, |v| v * going - k.body.vel.x);
                let up = if leaps { (mv.hop - k.body.vel.y).max(0.0) } else { 0.0 };
                recoil.write(Recoil { who: me, add: Vec2::new(across, up), pogo: None, dive: None });
                commands.entity(me).insert(EndDash);
            }
        }
        // (Leapt: as fast across till it's down.)
        if s.dash && mv.slam > 0.0 && s.lunged && !s.slammed && !grounded {
            recoil.write(Recoil { who: me, add: Vec2::ZERO, pogo: None, dive: Some((0.0, 0.0)) });
        }
        if !mv.active_at(s.t) {
            s.prev = None;
            s.live = false;
            continue;
        }
        s.live = true;
        // (Live: where it is, for what else a blade can meet: `LiveBlades`.)
        blades.0.push(LiveBlade {
            who: me,
            cells: weapons.turned[s.weapon].cells(angle, facing).map(|c| hand_at + dir(angle) * thrust + c).collect(),
            knock: def.knock * mv.knock,
            damage: stats.strike(def.damage * mv.damage, 0.0, 1.0, 0.0).0,
            dir: dir(angle),
        });
        // (The blade moving: a whoosh, deeper for a heavy blade.)
        if !s.whooshed {
            s.whooshed = true;
            let heavy = def.damage >= 20.0;
            sounds.write(crate::sound::PlaySound::at(if heavy { "swing_heavy" } else { "swing" }, hand_at).pitch(if s.down { 0.9 } else { 1.0 }));
        }
        if !s.lunged && (k.loco.grounded() || s.dash) && (mv.lunge > 0.0 || mv.hop > 0.0) {
            s.lunged = true;
            let up = (mv.hop - k.body.vel.y).max(0.0) * (mv.hop > 0.0) as u8 as f32;
            // (Forward as much as it's aimed level; aimed up, a little lift.)
            let a = s.aim.to_radians();
            let swing_dir = dir(s.aim).x.signum();
            // Taper forward weapon lunge to 0 for BOTH player and enemies when
            // already at blade-clash clearance of a hostile target so combos
            // never launch combatants onto each other's chests!
            let mut lunge_scale = 1.0f32;
            if let Some(my_team) = team
                && mv.lunge > 0.0
                && !s.dash
            {
                for (te, tk, tteam, ..) in &targets {
                    if te == me || tteam.is_some_and(|tt| my_team.allied(*tt)) {
                        continue;
                    }
                    let dx = (tk.body.pos.x - k.body.pos.x) * swing_dir;
                    let dy = (tk.body.pos.y - k.body.pos.y).abs();
                    if dx > -4.0 && dy < k.body.half.y + tk.body.half.y + 16.0 {
                        let min_gap = k.body.half.x + tk.body.half.x + 16.0;
                        lunge_scale = lunge_scale.min(((dx - min_gap) / 14.0).clamp(0.0, 1.0));
                    }
                }
            }
            let (forward, lift) = (mv.lunge * lunge_scale * a.cos().max(0.3), mv.lunge * lunge_scale * a.sin().max(0.0) * LUNGE_LIFT);
            if forward > 0.5 || up + lift > 0.5 {
                recoil.write(Recoil { who: me, add: Vec2::new(swing_dir * forward, up + lift), pogo: None, dive: None });
            }
        }
        // An up strike in the air lifts you a little: once till you land
        // (strike after strike would hold you up).
        if k.loco.grounded() {
            lifted.remove(&me);
        }
        if !s.lunged && s.up && !k.loco.grounded() && lifted.insert(me) {
            s.lunged = true;
            recoil.write(Recoil { who: me, add: Vec2::new(0.0, (UP_LIFT - k.body.vel.y).max(0.0)), pogo: None, dive: None });
        }
        // (A dash attack's blade out: the dash slips blows no more, and it's
        // over: the move's hop and lunge take it on.)
        if s.dash && dodging {
            commands.entity(me).remove::<Invulnerable>();
        }
        // (A down-strike's out of a dash too: on down from it, as fast.)
        if (s.dash || s.down) && k.loco.is_dashing() {
            commands.entity(me).insert(EndDash);
        }
        // From last tick's angle to this one, a turn at a time.
        let from = s.prev.unwrap_or(angle);
        s.prev = Some(angle);
        let steps = ((angle - from).abs() / STEP).ceil().max(1.0) as usize;
        let turned = &weapons.turned[s.weapon];
        let feet = k.body.pos.y - k.body.half.y;
        // (Which way the blade's sweeping: what it cuts and splashes goes
        // that way.)
        let sweep = (dir(angle) - dir(from)).normalize_or(dir(angle));
        let (mut wet, mut mown) = (None, None);
        for i in 0..=steps {
            let a = from + (angle - from) * i as f32 / steps as f32;
            let reach = dir(a) * thrust;
            let cells: Vec<Vec2> = turned.cells(a, facing).map(|c| hand_at + reach + c).collect();
            // The smear: along the outer part of the blade.
            let far = cells.iter().map(|c| c.distance(hand_at)).fold(0.0, f32::max);
            let trail = &weapons.file.trail;
            for &c in cells.iter().filter(|c| c.distance(hand_at) > far * 0.6).step_by(4) {
                sparks.emit(trail, trail.count as usize, c, Vec2::ZERO, Vec2::ZERO);
            }
            // Grass and the like are cut; stone rings.
            for &c in &cells {
                let p = CellPos::from_world(c.x, c.y);
                let Some(cell) = sim.world.get(p) else { continue };
                let ph = *sim.world.materials().phys(cell.material);
                if s.down && !s.bounced && c.y < feet + 1.5 && springy(&ph) {
                    // A down-strike bounces off a hazard (lava, fire, acid,
                    // web) without touching it.
                    s.bounced = true;
                    recoil.write(Recoil { who: me, add: Vec2::ZERO, pogo: Some(Pogo { share: weapons.file.pogo, aside: 0.0 }), dive: None });
                    sparks.emit(&weapons.file.clang, weapons.file.clang.count as usize, c, Vec2::Y, Vec2::ZERO);
                    stop.hit(STOP * 0.6);
                }
                if ph.kind == Kind::Plant && ph.hardness <= 2 {
                    // (A herb the player cuts is picked, all of it; anything
                    // else sliced: the stalk above the blade flies off.)
                    let picked = match (team == Some(&Team::Player), items.as_deref()) {
                        (true, Some(items)) => crate::hands::harvest(&mut commands, &mut sim, items, p),
                        _ => 0,
                    };
                    if picked > 0 || sim.world.cut_plant(p, [sweep.x * BLADE_FLING, sweep.y * BLADE_FLING], 2) > 0 {
                        mown.get_or_insert(c);
                    }
                } else if ph.kind == Kind::Liquid {
                    wet.get_or_insert((c, sim.world.materials().color(cell)));
                } else if ph.kind == Kind::Static && ph.hardness >= 20 && c.y > feet + 1.5 && !s.clanged {
                    s.clanged = true;
                    sparks.emit(&weapons.file.clang, weapons.file.clang.count as usize, c, -dir(a), Vec2::ZERO);
                    sounds.write(crate::sound::PlaySound::at("clang", c));
                }
            }
            let (lo, hi) = cells.iter().fold((Vec2::MAX, Vec2::MIN), |(lo, hi), c| (lo.min(*c), hi.max(*c)));
            for (e, tk, tteam, anim, safe, parts, goo) in &targets {
                if e == me || safe || s.hit.contains(&e) {
                    continue;
                }
                // (No hitting your own side, unless your factions are at
                // war; anyone can hit the neutral.)
                if let (Some(a), Some(b)) = (team, tteam)
                    && a.allied(*b)
                    && !crate::creatures::factions::hostile(factions.get(me).ok(), factions.get(e).ok())
                {
                    continue;
                }
                // (Round its body, or round all its parts: a centipede's
                // tail, a spider's legs.)
                let (mut bmin, mut bmax) = (tk.body.pos - tk.body.half - 4.5, tk.body.pos + tk.body.half + 4.5);
                if let Some(p) = parts.filter(|p| !p.list.is_empty()) {
                    (bmin, bmax) = (bmin.min(p.lo - 1.0), bmax.max(p.hi + 1.0));
                }
                // (And round its picture: a head drawn above its box; and
                // round a slime's goo.)
                if let Some(a) = anim {
                    let (lo, hi) = crate::creatures::body::animation::picture_bounds(a, tk);
                    (bmin, bmax) = (bmin.min(lo), bmax.max(hi));
                }
                let goo_extent = goo.and_then(|g| g.extent());
                if let Some((lo, hi)) = goo_extent {
                    (bmin, bmax) = (bmin.min(lo), bmax.max(hi));
                }
                // (A slime's held goo is its body: a blade through it strikes it.)
                let in_goo = |c: Vec2| {
                    goo_extent.is_some_and(|(lo, hi)| c.cmpge(lo).all() && c.cmple(hi + 1.0).all())
                        && sim.world.get(CellPos::from_world(c.x, c.y)).is_some_and(|cell| cell.flags & platypus_sim::cell::flags::HELD != 0)
                };
                if hi.x < bmin.x || lo.x > bmax.x || hi.y < bmin.y || lo.y > bmax.y {
                    continue;
                }
                let touched = cells.iter().find(|&&c| {
                    (s.down && (c - tk.body.pos).abs().cmple(tk.body.half + Vec2::splat(DOWN_GRACE)).all())
                        || parts.is_some_and(|p| p.touch(c, 0.0).is_some())
                        || in_goo(c)
                        || match anim.and_then(|a| a.def.rig.as_ref().map(|r| (a, r))) {
                            Some((a, rig)) => {
                                let (px, py) = pixel_at(&a.def, tk, c);
                                rig.frames.get(a.shown).is_some_and(|f| f.opaque(px, py))
                            }
                            None => (c - tk.body.pos).abs().cmple(tk.body.half).all(),
                        }
                });
                // (Up against you, inside where the blade starts (a rat at
                // your feet): the swing's near part takes it, the side it
                // sweeps.)
                let hugging = ((tk.body.pos - k.body.pos).abs() - (tk.body.half + k.body.half)).max_element() < 2.0 && (tk.body.pos - hand_at).normalize_or_zero().dot(dir(a)) > 0.2;
                let touched = touched.copied().or_else(|| hugging.then_some(tk.body.pos));
                let Some(at) = touched else { continue };
                // (A wall stops a blade: nothing solid between the two
                // bodies, from the middle of this one to the nearest of
                // that one to where the blade met it. Their bodies, not
                // their pictures: an arm or a snout drawn through a wall
                // is no way through it. One of its parts met (a tail, a
                // leg), to there.)
                let met = if parts.is_some_and(|p| p.touch(at, 0.0).is_some()) { at } else { at.clamp(tk.body.pos - tk.body.half, tk.body.pos + tk.body.half) };
                if !crate::creatures::moves::unwalled(&sim, k.body.pos, met) {
                    continue;
                }
                s.hit.push(e);
                let away = (tk.body.pos - k.body.pos).normalize_or(Vec2::X * facing);
                let roll = (platypus_sim::rng::hash(&[sim.world.tick(), crate::creatures::stable(&ids, me), crate::creatures::stable(&ids, e)]) % 10_000) as f32 / 10_000.0;
                // (The player's blade's own crit chance: an enemy's never crits.)
                let keen = if team == Some(&Team::Player) {
                    if s.riposte { 100.0 } else { def.crit + mv.crit }
                } else {
                    0.0
                };
                let dmg_mult = if s.riposte { 1.75 } else { 1.0 };
                let knock_mult = if s.riposte { 1.35 } else { 1.0 };
                let (damage, knock, crit) = stats.strike(def.damage * mv.damage * dmg_mult, def.knock * mv.knock * knock_mult, roll, keen);
                // (Thrown the way the blow went: aimed up, launched; aimed
                // down, slammed down; level, back along the ground.)
                let along = dir(s.aim);
                let along = if along.x * away.x < 0.0 { Vec2::new(-along.x, along.y) } else { along };
                let push = (along + Vec2::new(0.0, KNOCK_LIFT + mv.launch)).normalize() * knock;
                // (A down-strike's blow is downward, wherever its swipe is.)
                let blow = if s.down { (dir(a) + dir(s.aim)).normalize_or(dir(s.aim)) } else { dir(a) };
                hits.write(Hit { by: Some(me), target: e, damage, harm: mv.harm.unwrap_or(def.harm), knock: push, stun: def.stun, at, dir: blow, weight: damage / 12.0, crit });
                if let Some(name) = &coat {
                    crate::creatures::body::elements::stain(&mut commands, e, name, 1.0, &coatings);
                }
                if s.down && !s.bounced {
                    s.bounced = true;
                    // (Past its edge by its own half width: right off its side.)
                    let off = k.body.pos.x - tk.body.pos.x;
                    let aside = off.signum() * ((off.abs() - tk.body.half.x) / k.body.half.x.max(1.0)).clamp(0.0, 1.0);
                    recoil.write(Recoil { who: me, add: Vec2::ZERO, pogo: Some(Pogo { share: weapons.file.pogo, aside }), dive: None });
                    commands.entity(me).insert(PogoGrace(POGO_GRACE));
                } else if !s.down && s.hit.len() == 1 {
                    // Crisp Hollow-Knight-style counter-recoil on melee contact
                    // so every landed sword blow creates clean kinetic separation!
                    let kick_back = if team == Some(&Team::Player) { 78.0 } else { 52.0 };
                    let back_dir = if away.x.abs() > 0.1 { -away.x.signum() } else { -facing };
                    recoil.write(Recoil { who: me, add: Vec2::new(back_dir * kick_back, 0.0), pogo: None, dive: None });
                }
            }
            // A down-strike cuts a hostile spell out of the air (a spit, a
            // bolt) and bounces off it.
            if s.down && !s.bounced {
                // (Its way this tick, as seen from the swinger, against the
                // blade: the two close fast.)
                let (now, was) = (k.body.pos, k.prev_pos);
                let cut = spells.iter().find(|(_, sp)| {
                    let (a, b) = (sp.was() - was, sp.at() - now);
                    sp.caster() != me && cells.iter().any(|c| near_segment(*c - now, a, b) < 3.75)
                });
                if let Some((e, sp)) = cut {
                    s.bounced = true;
                    recoil.write(Recoil { who: me, add: Vec2::ZERO, pogo: Some(Pogo { share: weapons.file.pogo, aside: 0.0 }), dive: None });
                    sparks.emit(&weapons.file.hit, weapons.file.hit.count as usize, sp.at(), Vec2::Y, Vec2::ZERO);
                    stop.hit(STOP * 0.6);
                    commands.entity(e).despawn();
                }
            }
        }
        if let Some(c) = mown {
            sounds.write(crate::sound::PlaySound::at("grass_cut", c));
        }
        // Through a liquid (water, lava, a slime's goo): a splash of it,
        // up and the way the blade swept, harder for a heavier blade; where
        // it first goes in, a burst.
        if let Some((c, tint)) = wet {
            let up = Vec2::new(sweep.x, sweep.y.abs() * 0.4 + 0.9).normalize();
            let speed = SPLASH_SPEED * (1.0 + def.damage / 40.0).min(1.6);
            let first = !std::mem::replace(&mut s.splashed, true);
            let (most, speed, spread) = if first { (SPLASH_BURST, speed * SPLASH_BURST_SPEED, SPLASH_BURST_SPREAD) } else { (SPLASH_CELLS, speed, 0.6) };
            if sim.world.slosh([c.x, c.y], [up.x, up.y], most, speed, spread) > 0 {
                sounds.write(crate::sound::PlaySound::at("splash", c).volume(if first { 1.0 } else { 0.6 }));
                // (And spray: droplets, pale, the liquid's colour in them.)
                if let Some(spray) = &weapons.file.spray {
                    let mix = |(r, g, b): (u8, u8, u8)| {
                        let m = |a: u8, t: u8| ((a as f32 + t as f32) / 2.0) as u8;
                        (m(r, tint[0]), m(g, tint[1]), m(b, tint[2]))
                    };
                    let tinted = Emitter { colors: spray.colors.iter().copied().map(mix).collect(), ..spray.clone() };
                    let n = if first { spray.count * 2.0 } else { spray.count * 0.4 };
                    sparks.emit(&tinted, n as usize, c, up, Vec2::ZERO);
                }
            }
        }
    }
}

/// A down-strike shows in the body: tucked over the blade (the clip
/// `strike_down`, where the art has it).
fn down_pose(mut q: Query<(Option<&Swing>, &mut Animator)>) {
    const CLIP: &str = "strike_down";
    for (swing, mut anim) in &mut q {
        let shown = anim.force.as_deref() == Some(CLIP);
        match swing.is_some_and(|s| s.down) {
            true if !shown && anim.def.animations.contains_key(CLIP) => anim.play(CLIP),
            false if shown => anim.force = None,
            _ => {}
        }
    }
}

/// How far `p` is from the segment `a`–`b`.
fn near_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let k = if ab.length_squared() > 1e-6 { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + ab * k)
}

/// What a down-strike bounces off (besides creatures and spells): hazards
/// you'd rather not land in.
fn springy(ph: &platypus_sim::material::MatPhys) -> bool {
    ph.kind == Kind::Fire || (ph.hot && ph.kind == Kind::Liquid) || (ph.corrosive > 0 && ph.kind == Kind::Liquid) || ph.sticky
}

/// A leaping smash lands: everything of another side near where it came down is
/// struck up and away (half the move's damage and knock), dust flies, the
/// ground shakes.
#[allow(clippy::too_many_arguments)]
fn slam(
    me: Entity,
    k: &Kinematics,
    team: Option<&Team>,
    def: &WeaponDef,
    mv: &MoveDef,
    stats: &crate::gear::Stats,
    targets: &Query<Target, (With<Health>, Without<Untouched>)>,
    hits: &mut MessageWriter<Hit>,
    sparks: &mut Sparks,
    trauma: &mut crate::fx::Trauma,
    dust: &Emitter,
) {
    let feet = k.body.pos - Vec2::Y * k.body.half.y;
    for side in [-1.0, 1.0] {
        sparks.emit(dust, dust.count as usize, feet + Vec2::X * side * 3.0, Vec2::new(side, 0.4), Vec2::ZERO);
    }
    trauma.0 = (trauma.0 + 0.25).min(1.0);
    for (e, tk, tteam, _, safe, _, _) in targets {
        // (Along the ground: its nearest side within `slam`, its feet near
        // where the smash came down.)
        let near = (tk.body.pos.x - feet.x).abs() - tk.body.half.x <= mv.slam;
        let level = (tk.body.pos.y - tk.body.half.y - feet.y).abs() <= 9.0;
        if e == me || safe || !near || !level {
            continue;
        }
        if let (Some(a), Some(b)) = (team, tteam)
            && a.allied(*b)
        {
            continue;
        }
        let away = (tk.body.pos.x - feet.x).signum();
        let (damage, knock, crit) = stats.strike(def.damage * mv.damage * 0.5, def.knock * mv.knock * 0.5, 0.5, 0.0);
        let push = Vec2::new(away, 0.8).normalize() * knock;
        hits.write(Hit { by: Some(me), target: e, damage, harm: mv.harm.unwrap_or(def.harm), knock: push, stun: def.stun, at: tk.body.pos, dir: Vec2::new(away, 0.0), weight: damage / 12.0, crit });
    }
}

/// A killing blow's knock, times the blow's own (over the body's heft,
/// poise or not), and the lift it adds (cells/s, a share of the knock's
/// besides; over heft too). Tuned down: dead trolls sailed off.
/// The share of a blow's knockback a creature (not the player) takes, and
/// the most it takes (cells/s): a longsword's 375 throws a skeleton about
/// 21 cells (it was 78), an orc 13 (55), a raptor 37 (130). Killing blows
/// throw from that too.
pub(crate) const KNOCK_TAKEN: f32 = 0.55;
/// A pogo, weightless: up off what it struck at least this fast (cells/s).
const POGO_FLOAT: f32 = 120.0;
pub(crate) const KNOCK_MOST: f32 = 240.0;
const DEATH_KNOCK: f32 = 1.25;
const DEATH_LIFT: f32 = 45.0;

type Struck<'a> = (&'a mut Kinematics, &'a mut Health, Option<&'a mut Sturdy>, &'a crate::creatures::MoveStats, Option<&'a Invulnerable>, Has<crate::creatures::player::LocalPlayer>);

/// What a hit does: damage, knockback and stun, sparks where it struck, a
/// moment of hit-stop (longer, harder hits), a shake.
#[allow(clippy::too_many_arguments)]
fn apply_hits(
    mut commands: Commands,
    mut recoils: MessageReader<Recoil>,
    mut hits: MessageReader<Hit>,
    weapons: Option<Res<Weapons>>,
    mut sparks: ResMut<Sparks>,
    mut stop: ResMut<HitStop>,
    mut trauma: ResMut<crate::fx::Trauma>,
    mut q: Query<Struck>,
    mut knights: Query<(&mut crate::creatures::custom::dread::Dread, Option<&mut crate::creatures::custom::dread::captain::Captain>)>,
    tempo: Res<crate::tempo::Tempo>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    mut felt: MessageWriter<Felt>,
    parts: Query<&crate::creatures::body::parts::Parts>,
    mut tumbles: Query<&mut crate::creatures::body::tumble::Tumble>,
    (bodies, mut masks, who): (Query<&Animator>, ResMut<crate::creatures::body::wounds::LayerMasks>, crate::death::Who),
    (mut guards, items, sim): (Query<(&mut crate::gear::shield::Guard, &mut Stamina, &crate::gear::Equipment)>, Option<Res<crate::hands::items::Items>>, Res<crate::world::SimWorld>),
) {
    let Some(weapons) = weapons else { return };
    for r in recoils.read() {
        let Ok((mut k, _, _, stats, _, player)) = q.get_mut(r.who) else { continue };
        k.body.vel += r.add;
        if let Some(Pogo { share, aside }) = r.pogo {
            // (Up to that share of its own jump's height, at the tempo, by
            // the way it came in; weightless, nothing to climb against: it
            // bounces back off what it struck, as fast as it came down at,
            // or `POGO_FLOAT`.)
            if crate::zerog::gravity_at(&sim, k.body.pos.y) < crate::zerog::WEIGHTLESS {
                k.body.vel.y = k.body.vel.y.abs().max(POGO_FLOAT) * share.sqrt();
            } else {
                let m = tempo.apply(&stats.0, player);
                k.body.vel = bounce_off(k.body.vel, m.bounce_speed() * share.sqrt(), m.run_speed, aside);
                k.loco.coast(POGO_COAST);
            }
            k.loco.refresh_air(&stats.0);
            sounds.write(crate::sound::PlaySound::at("bounce", k.body.pos - Vec2::Y * k.body.half.y));
        }
        if let Some((more, most)) = r.dive {
            k.body.vel.y = k.body.vel.y.min((k.body.vel.y - more).max(-most));
            k.loco.dive = most;
            k.loco.coast(DIVE_COAST);
        }
    }
    // (Given its grace this tick: the rest of this tick's hits miss too, or
    // a swarm's bites all land at once.)
    let mut graced = std::collections::HashSet::new();
    for h in hits.read() {
        let attacker_x = h.by.and_then(|a| (a != h.target).then(|| q.get(a).ok().map(|(ak, ..)| ak.body.pos.x)).flatten());
        let Ok((mut k, mut health, sturdy, _, inv, player)) = q.get_mut(h.target) else { continue };
        if health.hp <= 0.0 || inv.is_some_and(|i| i.left > 0.0) || graced.contains(&h.target) {
            continue;
        }
        // (Scaled by what it struck: a leg takes less, a weak spot more; on
        // a humanoid, where it landed: its head, its body, an arm.)
        let part = parts.get(h.target).ok().and_then(|p| p.touch(h.at, 1.0)).map(|p| p.mult);
        let zone = || {
            let a = bodies.get(h.target).ok()?;
            let z = a.def.zones;
            a.def.rig.as_ref()?;
            Some(match crate::creatures::body::wounds::rig_limb(a, &k, h.at, &mut masks) {
                Some(crate::creatures::body::parts::Limb::Head) => z.head,
                Some(crate::creatures::body::parts::Limb::Arm(_)) => z.arms,
                _ => z.body,
            })
        };
        let mult = part.or_else(zone).unwrap_or(1.0);
        let mut damage = h.damage * mult;
        if h.harm == crate::creatures::Harm::Blunt && h.by.is_some_and(|by| knights.get(by).is_ok_and(|(d, _)| d.repelled)) {
            continue;
        }
        if let Ok((_, Some(captain))) = knights.get(h.target) {
            let front = attacker_x.is_some_and(|x| (x - k.body.pos.x) * k.loco.facing > 0.0);
            damage = captain.damage(damage, &health, front, h, &k, h.by.is_some_and(|by| guards.contains(by)));
            if damage <= 0.0 { continue; }
        }
        // A shield or sword guard raised against it, from the side it faces:
        // - Inside the fresh `parry` window: PERFECT DEFLECT! Zero damage, +12
        //   stamina, earns a critical Riposte window, and staggers the attacker!
        // - Held past the parry window: caught (a little chips through, stamina
        //   paid), or guard broken if stamina runs dry.
        let mut guarded: Option<bool> = None;
        let mut parried_by: Option<(Entity, Vec2)> = None;
        // The returning head can come from behind its owner’s target.
        let flail = h.by.and_then(|by| knights.get(by).ok()).is_some_and(|(d,_)| d.contact.is_some());
        let from_front = if flail {
            (h.at.x - k.body.pos.x) * k.loco.facing >= -1.0
        } else if let Some(ax) = attacker_x {
            (ax - k.body.pos.x) * k.loco.facing >= -1.0 && h.dir.x * k.loco.facing <= 0.25
        } else {
            (h.at.x - k.body.pos.x) * k.loco.facing >= 0.0 && h.dir.x * k.loco.facing <= 0.15
        };
        if let (Ok((mut g, mut st, eq)), Some(items)) = (guards.get_mut(h.target), items.as_deref())
            && g.raised
            && let Some(shield) = crate::gear::shield::active_def(items, eq, &g)
            && from_front
        {
            let at = k.body.pos + Vec2::new(k.loco.facing * k.body.half.x, 0.0);
            if g.parry > 0.0 {
                // PERFECT DEFLECT!
                g.parry = 0.0;
                g.riposte = crate::gear::shield::RIPOSTE_WINDOW;
                st.cur = (st.cur + 12.0).min(st.max);
                damage = 0.0;
                guarded = Some(false);
                sounds.write(crate::sound::PlaySound::at("parry", at).pitch(1.25));
                sparks.emit(&weapons.file.clang, (weapons.file.clang.count as usize * 3).max(16), at, -h.dir, Vec2::ZERO);
                stop.hit(STOP * 1.45);
                trauma.0 = (trauma.0 + 0.18).min(1.0);
                if let Some(attacker) = h.by
                    && attacker != h.target
                {
                    parried_by = Some((attacker, -h.dir));
                }
            } else {
                let (through, cost, broke) = crate::gear::shield::catch(shield, st.cur, damage);
                st.spend(cost);
                damage = through;
                if broke {
                    crate::gear::shield::break_guard(&mut g);
                }
                guarded = Some(broke);
                sounds.write(crate::sound::PlaySound::at(if broke { "parry" } else { "clang" }, at));
                sparks.emit(&weapons.file.hit, weapons.file.hit.count as usize, at, -h.dir, Vec2::ZERO);
            }
        }
        if let Some((attacker, push_dir)) = parried_by {
            commands.entity(attacker).remove::<Swing>();
            if let Ok((mut ak, _, mut ast, _, _, _)) = q.get_mut(attacker) {
                if let Some(ref mut s) = ast {
                    s.left = s.poise;
                }
                if let Ok((mut d, mut a)) = knights.get_mut(attacker) {
                    crate::creatures::custom::dread::flail::guard(&mut d, a.as_deref_mut(), h.target, ak.body.pos);
                }
                let ak = &mut *ak;
                ak.loco.knock(&mut ak.body, (push_dir.normalize_or(Vec2::X) + Vec2::new(0.0, 0.25)).normalize() * 145.0, 0.72);
            }
            continue;
        }
        // (Closed to magic: not to a blow, whatever's burning on it.)
        let shut = health.shut;
        if shut == Shut::Magic {
            health.shut = Shut::Open;
        }
        let dealt = health.harm_by(damage, h.harm, || crate::death::blamed(&who, h.by, h.at, h.harm));
        health.shut = shut;
        let reaction = crate::creatures::body::hurt::reaction(damage, dealt);
        felt.write(Felt { target: h.target, meant: damage, dealt, share: dealt / health.max.max(1.0), harm: h.harm, at: h.at, dir: h.dir, weight: h.weight, crit: h.crit });
        if !player && dealt <= 0.0 && guarded.is_none() {
            continue;
        }
        let resisted = reaction == crate::creatures::body::hurt::Reaction::Resisted;
        // (A creature takes a share of a blow's push, and no more than so
        // much: a longsword's cleave shoves a skeleton back a few steps, not
        // across the cave. The player takes it all.)
        let (mut knock, mut stun) = (if player { h.knock } else { (h.knock * KNOCK_TAKEN).clamp_length_max(KNOCK_MOST) }, h.stun);
        if player && k.loco.grounded() && k.body.vel.x.abs() < 1.0
            && let (Ok((_, _, eq)), Some(items)) = (guards.get(h.target), items.as_deref())
            && eq.worn.iter().flatten().any(|s| items.def(s.item).id == "last_order")
        {
            knock *= 0.35;
            stun *= 0.5;
        }
        // (A killing blow throws the body: no shrugging it off, harder, a
        // little up; it dies next tick, flying.)
        let lethal = health.hp <= 0.0 && !player;
        let heft = sturdy.as_ref().map_or(1.0, |s| s.heft);
        if let Some(mut s) = sturdy.filter(|_| !lethal) {
            knock /= s.heft;
            s.since = 0.0;
            // (Worn down by the blow; one to a weak spot or the head
            // staggers sooner.)
            // (Caught on a shield, only what got through.)
            s.left -= if guarded.is_some() { damage } else { h.damage * mult.max(1.0) };
            if s.left > 0.0 {
                // Shrugged off: still step back crisply on solid impact so
                // fighting feels weighty and keeps clear blade separation.
                knock *= 0.55;
                stun = 0.0;
            } else {
                s.left = s.poise;
                commands.entity(h.target).remove::<Swing>();
            }
            if s.after_hit > 0.0 {
                commands.entity(h.target).insert((Invulnerable { left: s.after_hit, hp: health.hp, dodge: false }, Graced(s.after_hit)));
                graced.insert(h.target);
            }
        }
        if resisted && !player && !lethal {
            knock *= 0.65;
        }
        if lethal {
            knock = (knock * DEATH_KNOCK + Vec2::Y * (DEATH_LIFT + knock.length() * 0.12)) / heft.max(1.0);
            stun = stun.max(0.5);
        }
        // (Caught on a shield: a shove, no stun; the guard broken: a stagger.)
        match guarded {
            Some(false) => {
                knock *= 0.3;
                stun = 0.0;
            }
            Some(true) => stun = stun.max(crate::gear::shield::BROKEN_STAGGER),
            None => {}
        }
        // Enforce a crisp minimum horizontal pushback on unblocked hits so
        // slashing sturdy enemies (zombies, armored skeletons) always creates
        // palpable fighting separation instead of zero-pixel statue hits!
        if !player && !lethal && guarded.is_none() && h.knock.length_squared() > 1.0 {
            let min_push = (if resisted { 60.0 } else { 96.0 }) / heft.sqrt().max(1.0);
            if knock.x.abs() < min_push {
                let dir_x = if h.knock.x.abs() > 0.1 { h.knock.x.signum() } else { h.dir.x.signum() };
                knock.x = dir_x * min_push;
            }
        }
        let k = &mut *k;
        if stun > 0.0 {
            k.loco.knock(&mut k.body, knock, stun);
            // Knocked off its feet: it spins (`tumble`; not the player).
            if !player {
                let spin = crate::creatures::body::tumble::spin_of(knock, heft) * if lethal { 1.2 } else { 1.0 };
                match tumbles.get_mut(h.target) {
                    Ok(mut t) => t.omega = (t.omega + spin).clamp(-30.0, 30.0),
                    Err(_) => {
                        commands.entity(h.target).insert(crate::creatures::body::tumble::Tumble { angle: 0.0, omega: spin });
                    }
                }
            }
        } else {
            k.body.vel += knock;
        }
        // Material response and sound are emitted once by hurt::react.
        let stop_by = if resisted { 0.5 } else { 1.0 };
        let finisher = lethal && h.weight >= 1.0 && matches!(h.harm, crate::creatures::Harm::Slash | crate::creatures::Harm::Blunt);
        let heavier = if h.crit { 1.6 } else if finisher { 1.38 } else { 1.0 };
        stop.hit(STOP * (0.7 + 0.3 * h.weight).min(2.0) * heavier * stop_by);
        trauma.0 = (trauma.0 + 0.12 * stop_by).min(1.0);
    }
}

#[derive(Component)]
struct WeaponSprite;

/// The light at the tip of something held with an aura (its child): a
/// fire focus's is a flame (it lights firedamp: `hazards`); any other's is
/// magic's glow, and doesn't.
#[derive(Component)]
pub(crate) struct AuraGlow {
    pub flame: bool,
}

type Glowing<'a> = (&'a mut Transform, &'a mut crate::light::LightSource, &'a mut AuraGlow);

/// What's in the hand: a blade or a bow (by index).
#[derive(Clone, Copy)]
enum Held {
    Blade(usize),
    Bow(usize),
    Pointer(usize),
}

/// The weapon in the hand: at rest, or where the swing has it; a bow while
/// drawn; anything else held pointed where it's used (a wand casting), and
/// a torch alight.
#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    weapons: Option<Res<Weapons>>,
    lights: Res<crate::light::LightSettings>,
    sim: Res<SimWorld>,
    shroud: Res<crate::light::VisibilityShroud>,
    holders: Query<Holder>,
    mut sprites: Query<(&mut Sprite, &mut Transform, &mut Visibility, Option<&mut crate::light::torch::Flame>), With<WeaponSprite>>,
    items: Option<Res<crate::hands::items::Items>>,
    time: Res<Time>,
    mut sparks: ResMut<Sparks>,
    mut glows: Query<Glowing, (With<AuraGlow>, Without<WeaponSprite>)>,
    mut owed: Local<std::collections::HashMap<Entity, f32>>,
) {
    let Some(weapons) = weapons else { return };
    for (e, wielding, k, hand, swing, nocked, aiming, children, guard, is_player, stalk, animator) in &holders {
        // What it holds glows at its tip (an aura: a wand's), placed below.
        let glow = children.and_then(|c| c.iter().find(|c| glows.contains(*c)));
        let held = wielding.0.as_deref().and_then(|id| items.as_ref()?.id(id)).and_then(|i| Some(items.as_ref()?.def(i)));
        let aura = held.and_then(|d| d.aura.clone());
        let fiery = held.is_some_and(|d| matches!(d.use_, crate::hands::items::Use::Focus { element: Some(crate::magic::Element::Fire), .. }));
        let mut tip_at: Option<Vec3> = None;
        let sprite = children.and_then(|c| c.iter().find(|c| sprites.contains(*c)));
        // Stow the tool and its glow while seated. Keep the hotbar and
        // equipped stats intact so the first input still acts immediately.
        let id = wielding.0.as_deref().filter(|_| !animator.is_some_and(|a| a.by_fire.is_some()));
        let w = id.and_then(|id| {
            weapons.index(id).map(Held::Blade).or_else(|| weapons.bow_index(id).map(Held::Bow)).or_else(|| weapons.pointer_index(id).map(Held::Pointer))
        });
        let (Some(sprite), Some(w)) = (sprite, w) else {
            if let Some(g) = glow {
                commands.entity(g).despawn();
            }
            if let (None, Some(_)) = (sprite, w) {
                // (Not to one gone this frame: no child of nothing.)
                commands.entity(e).queue_silenced(|mut ew: EntityWorldMut| {
                    ew.with_child((WeaponSprite, Sprite::default(), Transform::default(), Visibility::Hidden));
                });
            }
            if let Some(c) = sprite
                && let Ok((_, _, mut v, flame)) = sprites.get_mut(c)
            {
                *v = Visibility::Hidden;
                if flame.is_some() {
                    commands.entity(c).remove::<(crate::light::torch::Flame, crate::light::LightSource)>();
                }
            }
            continue;
        };
        let Ok((mut sp, mut tf, mut vis, flame)) = sprites.get_mut(sprite) else { continue };
        let Some(local) = hand.and_then(|h| h.local) else {
            *vis = Visibility::Hidden;
            if let Some(g) = glow {
                commands.entity(g).despawn();
            }
            continue;
        };
        // Where it points when it's being used.
        let aimed = |at: Vec2| {
            let d = at - hand.and_then(|h| h.at).unwrap_or(k.body.pos);
            d.y.atan2(d.x.abs()).to_degrees()
        };
        let mut burning = None;
        let mut guard_offset = Vec3::ZERO;
        let (turned, facing, angle, thrust) = match w {
            Held::Blade(w) => {
                let (angle, thrust) = if let Some(s) = swing {
                    (s.angle, s.thrust)
                } else if guard.is_some_and(|g| g.raised && g.sword) {
                    // Protective vertical guard wall held cleanly IN FRONT of the player's torso,
                    // snapping slightly forward & steeper during the 0.20s timed deflect window!
                    let parrying = guard.is_some_and(|g| g.parry > 0.0);
                    let fwd = k.body.half.x + if parrying { 4.5 } else { 3.0 };
                    guard_offset = Vec3::new(k.loco.facing * fwd, -4.0, 0.04);
                    (if parrying { 78.0 } else { 72.0 }, 0.0)
                } else if let Some((drag, back)) = stalk.zip(animator).filter(|(s, _)| s.drags()).and_then(|(_, a)| a.def.stalk.as_ref()?.drag) {
                    // (Dragged behind it, its point on the ground: what it
                    // scrapes over sparks.)
                    if k.loco.grounded() && k.body.vel.x.abs() > 12.0 {
                        let due = owed.entry(e).or_insert(0.0);
                        *due += time.delta_secs() * SCRAPES;
                        if *due >= 1.0 {
                            *due -= 1.0;
                            let feet = k.body.pos + Vec2::new(-k.loco.facing * back, -k.body.half.y + 0.5);
                            if crate::sound::hooks::underfoot(&sim.world, CellPos::from_world(feet.x, feet.y - 1.0)) == Some("stone") {
                                sparks.emit(&SCRAPE, 1, feet, Vec2::new(-k.loco.facing, 0.7), Vec2::ZERO);
                            }
                        }
                    }
                    (drag, 0.0)
                } else {
                    (weapons.def(w).rest, 0.0)
                };
                (&weapons.turned[w], swing.map_or(k.loco.facing, |s| s.facing), angle, thrust)
            }
            Held::Bow(b) => match nocked {
                Some(n) => {
                    let d = n.drawn(&weapons);
                    let target_ang = aimed(n.at);
                    // Smooth bow-raise & draw-back anticipation:
                    // 0..0.32 smoothly lifts the bow up from lowered rest into the aim line;
                    // 0.32..1.0 pulls steadily back along the bow axis with subtle full-draw tension.
                    let (ang, pull) = if !is_player {
                        let lift = (d / 0.34).clamp(0.0, 1.0);
                        let ease = lift * lift * (3.0 - 2.0 * lift);
                        let ang = -36.0 + (target_ang + 36.0) * ease;
                        let draw_k = ((d - 0.25) / 0.75).clamp(0.0, 1.0);
                        let quiver = if d > 0.76 { (n.t * 48.0).sin() * 0.45 } else { 0.0 };
                        (ang, -3.5 * draw_k + quiver)
                    } else {
                        let draw_k = ((d - 0.2) / 0.8).clamp(0.0, 1.0);
                        (target_ang, -2.5 * draw_k)
                    };
                    let pose = if d > 0.38 { 1 } else { 0 };
                    (&weapons.bows[b][pose], k.loco.facing, ang, pull)
                }
                None => {
                    *vis = Visibility::Hidden;
                    continue;
                }
            },
            Held::Pointer(i) => {
                let (p, turned) = &weapons.pointers[i];
                let angle = aiming.filter(|a| a.left > 0.0).map_or(p.rest, |a| aimed(a.at));
                if p.burns {
                    burning = Some(p.flame.unwrap_or(Vec2::ZERO));
                }
                (turned, k.loco.facing, angle, 0.0)
            }
        };
        let dir = Vec2::new(angle.to_radians().cos() * facing, angle.to_radians().sin());
        if sp.image != turned.image {
            *sp = Sprite::from_atlas_image(turned.image.clone(), TextureAtlas { layout: turned.layout.clone(), index: 0 });
        }
        if let Some(atlas) = sp.texture_atlas.as_mut() {
            atlas.index = Turned::index(angle);
        }
        sp.flip_x = facing < 0.0;
        // Subtle bright glint during active timed parry, riposte-ready, enemy
        // archer's pre-release telegraph, or enemy melee weapon poised apex!
        if is_player && guard.is_some_and(|g| g.parry > 0.0) {
            sp.color = Color::srgb(1.45, 1.35, 1.05);
        } else if is_player && guard.is_some_and(|g| g.riposte > 0.0) {
            sp.color = Color::srgb(1.3, 1.15, 0.85);
        } else if !is_player && (nocked.is_some_and(|n| n.drawn(&weapons) >= 0.78) || swing.is_some_and(|s| !s.live && s.windup_frac >= 0.60)) {
            sp.color = Color::srgb(1.55, 1.38, 0.95);
        } else {
            sp.color = Color::WHITE;
        }
        // If an enemy's body is completely unseen inside a shrouded room and its
        // held weapon would physically pierce through a closed door or solid wall
        // into the lit side, hide the weapon sprite so swords don't clip through
        // closed doors. In open air (e.g. peeking around a cave corner), both the
        // body and weapon stay visible and are shaded smoothly per-pixel by Z_LIGHT.
        let weapon_pos = k.body.pos + local.truncate() + dir * thrust + guard_offset.truncate();
        let weapon_tip = weapon_pos + dir * 36.0;
        let hidden_weapon = !is_player
            && shroud.at(k.body.pos) < 0.08
            && shroud.at(k.body.pos + Vec2::Y * (k.body.half.y * 0.6)) < 0.08
            && !crate::creatures::moves::unwalled(&sim, k.body.pos, weapon_tip);
        tf.translation = local + (dir * thrust).extend(0.03) + guard_offset;
        *vis = if hidden_weapon { Visibility::Hidden } else { Visibility::Inherited };
        if let Held::Pointer(i) = w
            && let Some(tip) = weapons.pointers[i].0.tip
        {
            let r = Vec2::from_angle(angle.to_radians()).rotate(tip);
            tip_at = Some(local + Vec3::new(r.x * facing, r.y, 0.05));
        }
        match (&aura, tip_at, glow) {
            (Some(a), Some(at), g) => {
                let color = crate::light::rgb(a.light, a.strength);
                match g.and_then(|g| glows.get_mut(g).ok()) {
                    Some((mut gtf, mut light, mut g)) => {
                        gtf.translation = at;
                        light.color = color;
                        g.flame = fiery;
                    }
                    None => {
                        commands.entity(e).queue_silenced(move |mut ew: EntityWorldMut| {
                            ew.with_child((AuraGlow { flame: fiery }, crate::light::LightSource { color, flicker: 0.2 }, Transform::from_translation(at)));
                        });
                    }
                }
                // Its sparks, so many a second (more while it's used).
                if let Some(em) = &a.sparks {
                    let using = aiming.is_some_and(|a| a.left > 0.0);
                    let rate = em.count * if using { a.casting } else { 1.0 };
                    let due = owed.entry(e).or_insert(0.0);
                    *due += rate * time.delta_secs();
                    let n = *due as usize;
                    *due -= n as f32;
                    if n > 0 {
                        sparks.emit(em, n, k.body.pos + at.truncate(), Vec2::Y, k.body.vel * 0.5);
                    }
                }
            }
            (_, _, Some(g)) => {
                commands.entity(g).despawn();
            }
            _ => {}
        }
        // A torch in the hand burns: its flame turned with it.
        match (burning, flame) {
            (Some(off), Some(mut f)) => {
                let r = Vec2::from_angle(angle.to_radians()).rotate(off);
                f.at = Vec2::new(r.x * facing, r.y) + Vec2::Y * 1.5;
            }
            (Some(_), None) => {
                let torch = crate::light::rgb(lights.torch.color, lights.torch.strength);
                commands.entity(sprite).insert((crate::light::torch::Flame::at(Vec2::ZERO), crate::light::LightSource { color: torch, flicker: 1.0 }, crate::light::Haze(lights.torch.haze)));
            }
            (None, Some(_)) => {
                commands.entity(sprite).remove::<(crate::light::torch::Flame, crate::light::LightSource, crate::light::Haze)>();
            }
            (None, None) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (The player's, about: up at 593, running at 128.)
    fn off(vx: f32, vy: f32, aside: f32) -> Vec2 {
        bounce_off(Vec2::new(vx, vy), 593.0, 128.0, aside)
    }

    #[test]
    fn a_pogo_leaves_the_way_it_came_in() {
        assert_eq!(off(0.0, -600.0, 0.0), Vec2::new(0.0, 593.0), "straight down, straight up");
        let (steep, shallow) = (off(128.0, -600.0, 0.0), off(128.0, -150.0, 0.0));
        assert!(steep.x >= 128.0 && steep.y > 580.0, "nothing sideways lost, nearly the whole height: {steep}");
        assert!(shallow.x > steep.x * 1.5 && shallow.y < steep.y && shallow.y > 500.0, "shallower: further along, lower: {shallow}");
        assert_eq!(off(-128.0, -150.0, 0.0), shallow * Vec2::new(-1.0, 1.0), "the same either way");
        let dashed = off(530.0, -200.0, 0.0);
        assert!(dashed.x <= 256.0 && dashed.y > 500.0, "a dash's speed isn't all kept: {dashed}");
    }

    #[test]
    fn a_pogo_off_somethings_side_tips_away_from_it_but_never_turns_it_back() {
        assert!(off(0.0, -600.0, 1.0).x > 100.0 && off(0.0, -600.0, -1.0).x < -100.0);
        assert_eq!(off(128.0, -600.0, -1.0), off(128.0, -600.0, 0.0), "going right, off its left side: on right all the same");
    }
}
