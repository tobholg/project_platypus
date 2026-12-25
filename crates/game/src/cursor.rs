//! The game's own cursor, in place of the system's: one picture that says
//! what a click does where it is, and a little of what's there.
//!
//! - An arrow by default (and over the pack, the panels, the dev tools).
//! - A crosshair with a weapon, a bow, a focus or something to throw; a
//!   ring round it fills as a bow draws or a focus's spell comes back, red
//!   while there isn't the mana for it.
//! - Brackets with a mining tool; a word under it for what's there, and in
//!   red what it would take when it's too hard ("needs a gold pickaxe"; the
//!   block is lit red: `hands::mark`).
//! - Over what a right-click uses (`usable.rs`): a hand pointing (a door, a
//!   chest, a body, a bed, a tomb), a hand open (what can be taken), a word
//!   (who'll talk), a book (what can be read). Bobbing a little, in reach;
//!   dimmed and still, out of it. Not while you strike, draw or guard.
//! - Something to throw, readied (the left button held): where it will fly,
//!   dotted (bright, edged dark: they show on snow and in caves), and a
//!   mark where it lands.
//! - An eye beside it, out of the light: how plain you are to see and hear
//!   (shut: dark and quiet; half; open: lit or loud). Never anything about
//!   creatures: that waits for the bestiary.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::{CursorOptions, PrimaryWindow};
use platypus_physics::Body;
use platypus_sim::{BLOCK, CellPos};

use crate::camera::CursorWorld;
use crate::creatures::Kinematics;
use crate::creatures::brain::senses::Exposure;
use crate::creatures::player::LocalPlayer;
use crate::hands::items::{Inventory, Items, Use};
use crate::hands::{DevTools, Hand, InventoryOpen};
use crate::usable::{Does, Pointed};
use crate::world::{SimWorld, TICK_HZ};

/// Screen pixels to a picture's pixel.
const SCALE: f32 = 2.0;
const RING_STEPS: usize = 24;
const RING_SIZE: usize = 21;
const FONT: f32 = 12.0;
/// Where the words sit from the cursor's point (screen pixels).
const LABEL_AT: Vec2 = Vec2::new(16.0, 14.0);
/// Where the eye sits from the cursor's point.
const EYE_AT: Vec2 = Vec2::new(-26.0, 10.0);
/// The eye shows below this much light, or crouched.
const EYE_UNDER: f32 = 0.85;
/// The throw's flight, followed this long at most (seconds).
const ARC_SECS: f32 = 2.0;
/// Its dots: one every `DOT_GAP` seconds of the flight, drifting out along
/// it at `DOT_FLOW` of its pace; fading in over the first `FADE_IN` gaps
/// from the hand, out over the last `FADE_OUT` before it lands.
const DOT_GAP: f32 = 0.05;
const DOT_FLOW: f32 = 0.25;
const FADE_IN: f32 = 2.0;
const FADE_OUT: f32 = 5.0;
const DOTS: usize = (ARC_SECS / DOT_GAP) as usize + 1;
/// A dot's size (cells); where it lands, a warm mark this big.
const DOT: f32 = 2.0;
const LANDING: f32 = 3.0;

/// Where the throw lands.
#[derive(Component)]
struct ArcLanding;
/// Over the dark, the mining mark and eyes.
const Z_ARC: f32 = 16.3;
const DT: f32 = (1.0 / TICK_HZ) as f32;

const OUTLINE: [u8; 4] = [16, 16, 20, 255];
const WHITE: [u8; 4] = [240, 240, 232, 255];
const PUPIL: [u8; 4] = [40, 40, 52, 255];
const SHADE: [u8; 4] = [188, 182, 172, 255];
const LEATHER: [u8; 4] = [164, 108, 58, 255];
/// What can be used: up and down by this (screen pixels), so often (s);
/// pressed, down by this; out of reach, this dim.
const BOBS: (f32, f32) = (1.5, 1.1);
const PRESSED: f32 = 3.0;
const DIMMED: Color = Color::srgba(0.72, 0.74, 0.8, 0.6);

const ARROW: &[&str] = &[
    "o........", "oo.......", "owo......", "owwo.....", "owwwo....", "owwwwo...", "owwwwwo..", "owwwwwwo.", "owwwwoooo", "owoowo...", "oo..owo..", ".....oo..",
];
const CROSS: &[&str] = &[
    ".....ooo.....", ".....owo.....", ".....owo.....", ".....ooo.....", ".............", "oooo..o..oooo", "owwo.owo.owwo", "oooo..o..oooo", ".............", ".....ooo.....", ".....owo.....", ".....owo.....", ".....ooo.....",
];
const BRACKETS: &[&str] = &[
    "oooo...oooo", "owwo...owwo", "owoo...oowo", "oo.......oo", "...........", ".....o.....", "...........", "oo.......oo", "owoo...oowo", "owwo...owwo", "oooo...oooo",
];
const HAND: &[&str] = &[
    "....ooo.......",
    "...owwso......",
    "...owwso......",
    "...owwso......",
    "...owwsooo....",
    "...owwsowsoo..",
    "...owwsowsowso",
    ".oowwwsowsowso",
    "owwowwwwwwwwso",
    "owwwwwwwwwwwso",
    ".owwwwwwwwwwso",
    "..owwwwwwwwso.",
    "...owwwwwwwso.",
    "...osssssssso.",
    "...occcccccco.",
    "...occcccccco.",
    "....oooooooo..",
];
const TAKE: &[&str] = &[
    "........oo........",
    ".......owwooo.....",
    ".....ooowsowwo....",
    "....owwowsowso....",
    "....owsowsowsooo..",
    "....owsowsowsowwo.",
    ".oo.owsowsowsowso.",
    "owwoowsowsowsowso.",
    "owwwowsowsowsowso.",
    ".owwwwwwwwwwwwwso.",
    "..owwwwwwwwwwwwso.",
    "...owwwwwwwwwwwso.",
    "....owwwwwwwwwwso.",
    "....owwwwwwwwwwso.",
    ".....ossssssssso..",
    ".....occccccccco..",
    ".....occccccccco..",
    "......ooooooooo...",
];
const WORD: &[&str] = &[
    "..ooooooooooooooo..",
    ".owwwwwwwwwwwwwwwo.",
    "owwwwwwwwwwwwwwwwso",
    "owwwwwwwwwwwwwwwwso",
    "owwwwwwwwwwwwwwwwso",
    "owwwwppwwppwwppwwso",
    "owwwwppwwppwwppwwso",
    "owwwwwwwwwwwwwwwwso",
    "owwwwwwwwwwwwwwwwso",
    "owwwwwwwwwwwwwwwwso",
    ".ossssssssssssssso.",
    "..oowwwoooooooooo..",
    "...owwo............",
    "...owo.............",
    "....o..............",
    "...................",
];
const BOOK: &[&str] = &[
    "..ooooo...ooooo..",
    ".owwwwwoooswwwwo.",
    "owwwwwwwowwwwwwwo",
    "owppppwsoswppppwo",
    "owwwwwwsoswwwwwwo",
    "owppppwsoswppppwo",
    "owwwwwwsoswwwwwwo",
    "owppppwsoswppwwwo",
    "owwwwwwsoswwwwwwo",
    "owppwwwsoswwwwwwo",
    "owwwwwwsoswwwwwwo",
    "ocoooooswsoooooco",
    ".occccccocccccco.",
    "..ooooooooooooo..",
];
const EYE_SHUT: &[&str] = &[".........", ".........", "ooooooooo", ".o.o.o.o.", "........."];
const EYE_HALF: &[&str] = &[".........", ".ooooooo.", "owwwpwwwo", ".oowwwoo.", "...ooo..."];
const EYE_OPEN: &[&str] = &["...ooo...", ".oowwwoo.", "owwwpwwwo", ".oowwwoo.", "...ooo..."];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Shape {
    Arrow,
    Cross,
    Brackets,
    Hand,
    Take,
    Word,
    Book,
}

impl Shape {
    /// Where its point is, in its pixels.
    fn hotspot(self) -> Vec2 {
        match self {
            Shape::Arrow => Vec2::ZERO,
            Shape::Cross => Vec2::new(6.5, 6.5),
            Shape::Brackets => Vec2::new(5.5, 5.5),
            Shape::Hand => Vec2::new(5.0, 0.5),
            Shape::Take => Vec2::new(9.5, 8.0),
            // (Its tail at the point.)
            Shape::Word => Vec2::new(4.5, 14.0),
            Shape::Book => Vec2::new(8.5, 7.0),
        }
    }
}

#[derive(Resource)]
struct Art {
    shapes: [(Handle<Image>, Vec2); 7],
    rings: Vec<Handle<Image>>,
    eyes: [(Handle<Image>, Vec2); 3],
    dot: Handle<Image>,
}

#[derive(Component)]
struct Pointer;
#[derive(Component)]
struct Ring;
#[derive(Component)]
struct Label;
#[derive(Component)]
struct Eye;
#[derive(Component)]
pub(crate) struct ArcDot(usize);

pub struct CursorPlugin;

impl Plugin for CursorPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, (make_art, spawn).chain()).add_systems(Update, (hide_system_cursor, point.after(crate::usable::Looked), throw_arc));
    }
}

/// A picture from text rows: 'o' outline, 'w' white, 'p' a pupil,
/// 's' in shade, 'c' leather.
fn draw(rows: &[&str], images: &mut Assets<Image>) -> (Handle<Image>, Vec2) {
    let (w, h) = (rows[0].len(), rows.len());
    let data = rows
        .iter()
        .flat_map(|r| r.chars())
        .flat_map(|c| match c {
            'o' => OUTLINE,
            'w' => WHITE,
            'p' => PUPIL,
            's' => SHADE,
            'c' => LEATHER,
            _ => [0; 4],
        })
        .collect();
    (images.add(image(w, h, data)), Vec2::new(w as f32, h as f32))
}

fn image(w: usize, h: usize, data: Vec<u8>) -> Image {
    let mut image = Image::new(Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    image.sampler = bevy::image::ImageSampler::nearest();
    image
}

/// A ring `done` of the way round (clockwise from the top): white, with a
/// dark outline, over a faint whole ring.
fn ring(done: f32) -> Image {
    let n = RING_SIZE;
    let c = (n as f32 - 1.0) / 2.0;
    let r = c - 1.5;
    let mut data = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let d = Vec2::new(x as f32 - c, c - y as f32);
            let off = (d.length() - r).abs();
            // (Clockwise from the top, 0..1.)
            let turn = (d.x.atan2(d.y) / std::f32::consts::TAU).rem_euclid(1.0);
            let lit = turn <= done || done >= 1.0;
            let px = if off < 0.75 {
                if lit { WHITE } else { [255, 255, 255, 60] }
            } else if off < 1.6 && lit {
                OUTLINE
            } else {
                [0; 4]
            };
            data[(y * n + x) * 4..(y * n + x) * 4 + 4].copy_from_slice(&px);
        }
    }
    image(n, n, data)
}

fn make_art(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let shapes = [draw(ARROW, &mut images), draw(CROSS, &mut images), draw(BRACKETS, &mut images), draw(HAND, &mut images), draw(TAKE, &mut images), draw(WORD, &mut images), draw(BOOK, &mut images)];
    let rings = (0..=RING_STEPS).map(|i| images.add(ring(i as f32 / RING_STEPS as f32))).collect();
    let eyes = [draw(EYE_SHUT, &mut images), draw(EYE_HALF, &mut images), draw(EYE_OPEN, &mut images)];
    // (The throw arc's own white: on the shared default image the dots
    // went undrawn with a spiderling in view.)
    let dot = images.add(image(1, 1, vec![255; 4]));
    commands.insert_resource(Art { shapes, rings, eyes, dot });
}

fn spawn(mut commands: Commands, art: Res<Art>) {
    let abs = |size: Vec2| Node { position_type: PositionType::Absolute, width: px(size.x * SCALE), height: px(size.y * SCALE), ..default() };
    let (arrow, size) = art.shapes[0].clone();
    commands.spawn((Name::new("Cursor"), Pointer, ImageNode::new(arrow), abs(size), GlobalZIndex(1000), Pickable::IGNORE));
    let ring = RING_SIZE as f32;
    commands.spawn((Name::new("Cursor ring"), Ring, ImageNode::new(art.rings[0].clone()), abs(Vec2::splat(ring)), GlobalZIndex(999), Visibility::Hidden, Pickable::IGNORE));
    let (eye, size) = art.eyes[0].clone();
    commands.spawn((Name::new("Cursor eye"), Eye, ImageNode::new(eye), abs(size), GlobalZIndex(999), Visibility::Hidden, Pickable::IGNORE));
    commands.spawn((
        Name::new("Cursor words"),
        Label,
        Text::new(""),
        TextFont { font_size: FontSize::Px(FONT), ..default() },
        TextColor(Color::WHITE),
        TextShadow { offset: Vec2::new(1.0, 1.0), color: Color::srgba(0.0, 0.0, 0.0, 0.85) },
        Node { position_type: PositionType::Absolute, ..default() },
        GlobalZIndex(999),
        Pickable::IGNORE,
    ));
    for i in 0..DOTS {
        commands.spawn((Name::new("Throw arc"), ArcDot(i), Sprite { image: art.dot.clone(), custom_size: Some(Vec2::splat(DOT)), ..default() }, Transform::from_xyz(0.0, 0.0, Z_ARC), Visibility::Hidden));
    }
    let landing = Sprite { image: art.dot.clone(), color: Color::srgba(1.0, 0.85, 0.4, 0.95), custom_size: Some(Vec2::splat(LANDING)), ..default() };
    commands.spawn((Name::new("Throw landing"), ArcLanding, landing, Transform::from_xyz(0.0, 0.0, Z_ARC), Visibility::Hidden));
}

/// The system's cursor goes (ours is drawn in its place).
fn hide_system_cursor(mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>) {
    for mut c in &mut cursor {
        if c.visible {
            c.visible = false;
        }
    }
}

/// The pickaxe that first takes something this hard, named ("a gold
/// pickaxe"), or none.
fn needs(items: &Items, hardness: u8) -> Option<String> {
    (0..items.len())
        .map(|i| items.def(crate::hands::items::ItemId(i as u16)))
        .filter_map(|d| match d.use_ {
            Use::Mine { back: false, tier, .. } if tier >= hardness => Some((tier, d.name.to_lowercase())),
            _ => None,
        })
        .min_by_key(|(t, _)| *t)
        .map(|(_, n)| format!("needs {} {n}", if n.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" }))
}

/// A material's name as shown ("iron_ore": "Iron ore").
pub fn shown_name(name: &str) -> String {
    let mut s = name.replace('_', " ");
    if let Some(f) = s.get_mut(0..1) {
        f.make_ascii_uppercase();
    }
    s
}

type Placed<'a> = (&'a mut Node, &'a mut ImageNode, &'a mut Visibility);
type Words<'a> = (&'a mut Node, &'a mut Text, &'a mut TextColor, &'a mut Visibility);

/// The cursor, where the mouse is, as what a click there does.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn point(
    (window, camera): (Query<&Window, With<PrimaryWindow>>, Query<(&Camera, &GlobalTransform), With<crate::camera::MainCamera>>),
    art: Res<Art>,
    cursor: Res<CursorWorld>,
    items: Option<Res<Items>>,
    hand: Res<Hand>,
    (dev, open): (Res<DevTools>, Res<InventoryOpen>),
    sim: Res<SimWorld>,
    exposure: Res<Exposure>,
    (wands, book, weapons): (Res<crate::magic::Wands>, Res<crate::magic::Spellbook>, Option<Res<crate::combat::Weapons>>),
    player: Query<(Entity, &Kinematics, &Inventory, Option<&crate::archery::Nocked>, Option<&crate::magic::Mana>), With<LocalPlayer>>,
    (pointed, mouse, time): (Res<Pointed>, Res<ButtonInput<MouseButton>>, Res<Time<Real>>),
    (mut pointer, mut ring, mut eye, mut label): (
        Query<Placed, (With<Pointer>, Without<Ring>, Without<Eye>, Without<Label>)>,
        Query<Placed, (With<Ring>, Without<Pointer>, Without<Eye>, Without<Label>)>,
        Query<Placed, (With<Eye>, Without<Pointer>, Without<Ring>, Without<Label>)>,
        Query<Words, (With<Label>, Without<Pointer>, Without<Ring>, Without<Eye>)>,
    ),
) {
    let (Ok(mut p), Ok(mut r), Ok(mut e), Ok(mut l)) = (pointer.single_mut(), ring.single_mut(), eye.single_mut(), label.single_mut()) else { return };
    // (No mouse over the window, as in a scripted run: where the cursor is
    // put in the world, shown.)
    let screen = window.single().ok().and_then(|w| w.cursor_position()).or_else(|| {
        let (cam, tf) = camera.single().ok()?;
        cam.world_to_viewport(tf, cursor.0?.extend(0.0)).ok()
    });
    let Some(screen) = screen else {
        for v in [&mut *p.2, &mut *r.2, &mut *e.2, &mut *l.3] {
            *v = Visibility::Hidden;
        }
        return;
    };
    let mut shape = Shape::Arrow;
    let mut fill: Option<(f32, Color)> = None;
    let mut words: Option<(String, Color)> = None;
    let (mut tint, mut sits) = (Color::WHITE, 0.0);
    let menus = open.0 || dev.0;
    if let (false, Some(items), Some(at), Ok((me, k, inv, nocked, mana))) = (menus, items.as_ref(), cursor.0, player.single()) {
        let held = inv.slots.get(hand.active()).copied().flatten();
        let from = crate::hands::hand_at(k);
        match held.map(|s| (s, items.def(s.item).use_.clone())) {
            Some((_, Use::Melee(_) | Use::Throw(_))) => shape = Shape::Cross,
            Some((_, Use::Bow(_))) => {
                shape = Shape::Cross;
                if let (Some(n), Some(w)) = (nocked, weapons.as_ref()) {
                    fill = Some((n.drawn(w), Color::WHITE));
                }
            }
            Some((s, Use::Focus { tier, element, ref spells, fixed })) => {
                shape = Shape::Cross;
                let held = crate::magic::spells::focus_spells(&book.spells, tier, element, spells, &(if fixed { Default::default() } else { s.roll }));
                if let Some(&spell) = held.first() {
                    let ready = wands.ready(me, spell);
                    let short = mana.is_some_and(|m| m.cur < book.describe(&book.spells[spell].runes).1);
                    if short {
                        fill = Some((1.0, Color::srgb(1.0, 0.35, 0.3)));
                    } else if ready < 1.0 {
                        fill = Some((ready, Color::WHITE));
                    }
                }
            }
            Some((_, Use::Mine { back, tier, reach, .. })) => {
                shape = Shape::Brackets;
                let block = platypus_sim::block_of(CellPos::from_world(at.x, at.y));
                let centre = Vec2::new((block.x as f32 + 0.5) * BLOCK as f32, (block.y as f32 + 0.5) * BLOCK as f32);
                if !back && centre.distance(from) <= reach * BLOCK as f32 {
                    let mats = sim.world.materials();
                    if let Some(m) = crate::hands::too_hard(&sim.world, block, tier) {
                        let hard = mats.phys(m).hardness;
                        let why = if hard == u8::MAX { "can't be mined".to_string() } else { needs(items, hard).unwrap_or_else(|| "too hard to mine".into()) };
                        words = Some((format!("{}: {why}", shown_name(&mats.def(m).name)), Color::srgb(1.0, 0.45, 0.4)));
                    } else if let Some(c) = sim.world.get(CellPos::from_world(at.x, at.y)).filter(|c| !c.is_air() && matches!(mats.phys(c.material).kind, platypus_sim::Kind::Static | platypus_sim::Kind::Powder)) {
                        words = Some((shown_name(&mats.def(c.material).name), Color::srgba(1.0, 1.0, 1.0, 0.8)));
                    }
                }
            }
            _ => {}
        }
        // What a right-click uses, over anything held.
        if let Some(u) = &pointed.0 {
            shape = match u.does {
                Does::Use => Shape::Hand,
                Does::Take => Shape::Take,
                Does::Talk => Shape::Word,
                Does::Read => Shape::Book,
            };
            fill = None;
            words = u.words.clone().map(|w| (w, Color::WHITE));
            if u.near {
                let bob = (time.elapsed_secs() * std::f32::consts::TAU / BOBS.1).sin() * BOBS.0;
                sits = if mouse.pressed(MouseButton::Right) { PRESSED } else { bob };
            } else {
                tint = DIMMED;
            }
        }
        // The eye, out of the light (or crouched).
        if exposure.light < EYE_UNDER || exposure.crouched {
            let open = exposure.light > 0.5 || exposure.noise > 0.0;
            let half = exposure.light > 0.2 || !exposure.crouched;
            let (which, tint) = if open { (2, Color::srgb(1.0, 0.82, 0.35)) } else if half { (1, Color::srgb(0.85, 0.85, 0.8)) } else { (0, Color::srgba(0.7, 0.7, 0.75, 0.8)) };
            let (img, size) = &art.eyes[which];
            e.1.image = img.clone();
            e.1.color = tint;
            e.0.width = px(size.x * SCALE);
            e.0.height = px(size.y * SCALE);
            e.0.left = px(screen.x + EYE_AT.x);
            e.0.top = px(screen.y + EYE_AT.y);
            *e.2 = Visibility::Inherited;
        } else {
            *e.2 = Visibility::Hidden;
        }
    } else {
        *e.2 = Visibility::Hidden;
    }
    // The pointer.
    let (img, size) = &art.shapes[shape as usize];
    if p.1.image != *img {
        p.1.image = img.clone();
        p.0.width = px(size.x * SCALE);
        p.0.height = px(size.y * SCALE);
    }
    p.1.color = tint;
    let top_left = screen - shape.hotspot() * SCALE + Vec2::Y * sits;
    p.0.left = px(top_left.x);
    p.0.top = px(top_left.y);
    *p.2 = Visibility::Inherited;
    // The ring, round the point.
    match fill {
        Some((done, color)) => {
            let i = ((done.clamp(0.0, 1.0) * RING_STEPS as f32).round() as usize).min(RING_STEPS);
            r.1.image = art.rings[i].clone();
            r.1.color = color;
            let half = RING_SIZE as f32 * SCALE / 2.0;
            r.0.left = px(screen.x - half);
            r.0.top = px(screen.y - half);
            *r.2 = Visibility::Inherited;
        }
        None => *r.2 = Visibility::Hidden,
    }
    // The words, under and right of it.
    match words {
        Some((w, color)) => {
            if l.1.0 != w {
                l.1.0 = w;
            }
            l.2.0 = color;
            l.0.left = px(screen.x + LABEL_AT.x);
            l.0.top = px(screen.y + LABEL_AT.y);
            *l.3 = Visibility::Inherited;
        }
        None => *l.3 = Visibility::Hidden,
    }
}

/// While a throw's readied (a bomb's, or a rope hook's: E held), where
/// it'll go: white dots flowing out along its flight from the hand (fading
/// in), thinning away before it comes down (fading out), and a warm mark
/// where it lands (a rope hook's: where it takes hold).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn throw_arc(
    time: Res<Time>,
    cursor: Res<CursorWorld>,
    items: Option<Res<Items>>,
    hand: Res<Hand>,
    dev: Res<DevTools>,
    open: Res<InventoryOpen>,
    tools: Res<crate::tools::ToolsConfig>,
    sim: Res<SimWorld>,
    player: Query<(&Kinematics, &Inventory, Option<&crate::gear::hook::Rope>, &crate::gear::Equipment), With<LocalPlayer>>,
    mut dots: Query<(&ArcDot, &mut Transform, &mut Sprite, &mut Visibility)>,
    mut landing: Query<(&mut Transform, &mut Visibility), (With<ArcLanding>, Without<ArcDot>)>,
) {
    // (The flight, a point a tick from the hand on, and whether it lands.)
    let (path, landed) = (|| {
        let (items, at, (k, inv, rope, eq)) = (items.as_ref()?, cursor.0?, player.single().ok()?);
        if open.0 || dev.0 {
            return None;
        }
        // (A rope hook readied, E held: its toss, as a bomb's.)
        if let Some(toss) = rope.and_then(|r| crate::gear::hook::toss_path(r, eq, items, k, at, &sim.world)) {
            return Some(toss);
        }
        // (T held: the off hand's light readied to throw.)
        let tossed = hand.tossing && eq.worn[crate::gear::OFF_HAND].is_some_and(|s| crate::hands::lights::throwable(items.def(s.item).light).is_some());
        if !tossed {
            let held = inv.slots.get(hand.active()).copied().flatten()?;
            // (A bomb, a glow stick; or a light, `hands::lights`.)
            let def = items.def(held.item);
            if !matches!(def.use_, Use::Throw(_)) && crate::hands::lights::throwable(def.light).is_none() {
                return None;
            }
            // (Only readied: the left button held.)
            if !hand.readying {
                return None;
            }
        }
        // (As the hands throw it: `use_hands`.)
        let from = crate::hands::hand_at(k);
        let mut body = Body::new(from, Vec2::splat(4.5));
        // (A stick of dynamite's thrown less far.)
        let stick = !tossed && inv.slots.get(hand.active()).copied().flatten().is_some_and(|s| matches!(items.def(s.item).use_, Use::Throw(crate::hands::items::Throwable::Dynamite)));
        let strength = if stick { tools.dynamite.throw_speed } else { tools.bomb.throw_speed };
        body.vel = crate::hands::lob(from, at, strength) + k.body.vel * 0.5;
        let grid = crate::creatures::WorldGrid(&sim.world);
        let mut out = vec![body.pos];
        for _ in 0..(ARC_SECS / DT) as usize {
            body.vel.y -= crate::props::GRAVITY * sim.world.gravity(body.pos.y) * DT;
            let c = platypus_physics::move_and_collide(&grid, &mut body, DT);
            out.push(body.pos);
            if c.ground || c.ceiling || c.wall_left || c.wall_right {
                return Some((out, true));
            }
        }
        Some((out, false))
    })()
    .unwrap_or_default();
    let flight = path.len().saturating_sub(1) as f32 * DT;
    let at = |t: f32| {
        let i = t / DT;
        let (a, b) = (path[(i as usize).min(path.len() - 1)], path[(i as usize + 1).min(path.len() - 1)]);
        a.lerp(b, i.fract())
    };
    // (Drifting: each dot moves on a gap, and the next one comes out of the
    // hand behind it. The fades shorten on a short throw.)
    let drift = (time.elapsed_secs() * DOT_FLOW / DOT_GAP).fract();
    let (fade_in, fade_out) = ((FADE_IN * DOT_GAP).min(flight * 0.3), (FADE_OUT * DOT_GAP).min(flight * 0.5));
    let ease = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    for (d, mut tf, mut sprite, mut vis) in &mut dots {
        let t = (d.0 as f32 + drift) * DOT_GAP;
        if path.len() < 2 || t > flight {
            *vis = Visibility::Hidden;
            continue;
        }
        let p = at(t);
        tf.translation.x = p.x;
        tf.translation.y = p.y;
        let alpha = ease(t / fade_in.max(1e-3)) * ease((flight - t) / fade_out.max(1e-3));
        sprite.color = Color::srgba(1.0, 1.0, 1.0, 0.9 * alpha);
        *vis = Visibility::Visible;
    }
    for (mut tf, mut vis) in &mut landing {
        match path.last().filter(|_| landed) {
            Some(p) => {
                tf.translation.x = p.x;
                tf.translation.y = p.y;
                *vis = Visibility::Visible;
            }
            None => *vis = Visibility::Hidden,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_rectangles() {
        for rows in [ARROW, CROSS, BRACKETS, HAND, EYE_SHUT, EYE_HALF, EYE_OPEN] {
            assert!(rows.iter().all(|r| r.len() == rows[0].len()), "{rows:?}");
        }
    }

    #[test]
    fn the_point_is_inside_each_picture() {
        for (s, rows) in [(Shape::Arrow, ARROW), (Shape::Cross, CROSS), (Shape::Brackets, BRACKETS), (Shape::Hand, HAND)] {
            let h = s.hotspot();
            assert!(h.x < rows[0].len() as f32 && h.y < rows.len() as f32);
        }
    }
}
