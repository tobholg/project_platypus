//! The player's HUD, top right (as Terraria's): life as hearts (20 a heart,
//! ten to a row) with the numbers over them, mana as blue stars and
//! stamina as green bolts (20 each), each icon filling from the left as
//! it comes back; and under them a round timer for each status (burning,
//! chilled, the current coating), filled by how much of it is left, and
//! while rocket boots are worn, always, their charge (the rightmost). Under
//! the vitals, a nugget and the player's gold (`gold.rs`).

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::creatures::body::elements::{Burning, CHILL_SECS, Chilled, Coated, Coatings};
use crate::creatures::player::LocalPlayer;
use crate::creatures::PlayerDeaths;

pub struct HudPlugin;

const SLOTS: usize = 10;
/// Status icon size, and a status's width with its label under it
/// (pixels; even, so the icon sits on whole pixels).
const ICON: u32 = 38;
const SLOT_WIDTH: f32 = 80.0;
/// Life, mana or stamina an icon stands for.
const PER: f32 = 20.0;
/// Most icons of a kind shown (and hearts to a row).
const MOST: usize = 20;
const ROW: usize = 10;
/// Steps an icon fills in, its crisp texel bake scale (`5` = exact 2× HiDPI
/// pixels for `DISPLAY_SCALE = 2.5`), and logical display pixels per art cell.
const LEVELS: usize = 8;
const TEX_SCALE: u32 = 5;
const DISPLAY_SCALE: f32 = 2.5;

/// The icons, as text art: a heart, a star, a bolt ('o' the outline, 'W' a
/// highlight, anything else the fill).
const HEART: [&str; 10] = [
    "..ooo.ooo..",
    ".orrrorrro.",
    "orrWrrrrrro",
    "orWrrrrrrro",
    "orrrrrrrrro",
    ".orrrrrrro.",
    "..orrrrro..",
    "...orrro...",
    "....oro....",
    ".....o.....",
];
const STAR: [&str; 11] = [
    ".....o.....",
    "....obo....",
    "....obo....",
    "oooobbboooo",
    "obbbbWbbbbo",
    ".obbbbbbbo.",
    "..obbbbbo..",
    "..obbobbo..",
    ".obbo.obbo.",
    ".obo...obo.",
    ".oo.....oo.",
];
const BOLT: [&str; 11] = [
    "......ooo..",
    ".....oWgo..",
    "....oWgo...",
    "...oggo....",
    "..oggoooo..",
    ".oggggggo..",
    "..oooogo...",
    "....oggo...",
    "...oggo....",
    "..ogo......",
    "..oo.......",
];

/// A kind of vital: its art, its colours full (fill, highlight) and spent.
struct Vital {
    art: &'static [&'static str],
    fill: [u8; 3],
    shine: [u8; 3],
    spent: [u8; 3],
}

const VITALS: [Vital; 3] = [
    Vital { art: &HEART, fill: [228, 44, 58], shine: [255, 196, 206], spent: [64, 28, 34] },
    Vital { art: &STAR, fill: [70, 140, 255], shine: [220, 238, 255], spent: [30, 38, 70] },
    Vital { art: &BOLT, fill: [130, 222, 70], shine: [220, 255, 170], spent: [36, 58, 30] },
];

/// Forged Steel Heart vital style (armour hearts drawn right beside Red Hearts).
const STEEL_HEART: Vital = Vital {
    art: &HEART,
    fill: [164, 176, 198],
    shine: [242, 248, 255],
    spent: [52, 56, 68],
};

#[derive(Component)]
struct LifeText;
#[derive(Component)]
struct GoldText;
/// One icon: which vital, and which of them.
#[derive(Component)]
struct Pip(usize, usize);

#[derive(Component)]
struct StatusSlot(usize);
#[derive(Component)]
struct StatusLabel(usize);

#[derive(Resource)]
struct Icons([Handle<Image>; SLOTS]);

/// Each vital's icon at each fill (0..=LEVELS), plus intact/battered Steel
/// Heart images, a bright white break-flash image, and a dynamic Cracking Heart image.
#[derive(Resource)]
struct PipImages {
    vitals: Vec<Vec<Handle<Image>>>,
    steel_full: Handle<Image>,
    steel_broken: Handle<Image>,
    break_flash: Handle<Image>,
    cracking: Handle<Image>,
}

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_hud).add_systems(Update, (update_life, update_pips, update_statuses, update_gold));
    }
}

/// A vital's icon filled `share` from the left (the rest spent), baked at
/// `TEX_SCALE` texels per art cell with nearest sampling.
fn pip_image(v: &Vital, share: f32) -> Image {
    let (w, h) = (v.art[0].len() as u32, v.art.len() as u32);
    let mut data = vec![0u8; (w * h * TEX_SCALE * TEX_SCALE * 4) as usize];
    let lit = (share * w as f32).round() as u32;
    for (y, row) in v.art.iter().enumerate() {
        for (x, ch) in row.chars().enumerate() {
            let full = (x as u32) < lit;
            let rgba = match ch {
                '.' => continue,
                'o' => [20, 10, 14, 255],
                'W' if full => [v.shine[0], v.shine[1], v.shine[2], 255],
                _ if full => {
                    // (Darker toward the bottom.)
                    let k = 1.0 - 0.3 * y as f32 / h as f32;
                    [(v.fill[0] as f32 * k) as u8, (v.fill[1] as f32 * k) as u8, (v.fill[2] as f32 * k) as u8, 255]
                }
                _ => [v.spent[0], v.spent[1], v.spent[2], 230],
            };
            for sy in 0..TEX_SCALE {
                for sx in 0..TEX_SCALE {
                    let (px, py) = (x as u32 * TEX_SCALE + sx, y as u32 * TEX_SCALE + sy);
                    let i = ((py * w * TEX_SCALE + px) * 4) as usize;
                    data[i..i + 4].copy_from_slice(&rgba);
                }
            }
        }
    }
    let mut img = Image::new(Extent3d { width: w * TEX_SCALE, height: h * TEX_SCALE, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD);
    img.sampler = bevy::image::ImageSampler::nearest();
    img
}

/// Renders a live Cracking Heart (either Red or Steel) filling from bottom to
/// top with glowing affliction fractures as continuous DoT approaches shatter.
fn cracking_heart_image(base: &Vital, crack: f32, kind: Option<crate::creatures::Harm>, pulse: f32) -> Image {
    use crate::creatures::Harm;
    let (w, h) = (HEART[0].len() as u32, HEART.len() as u32);
    let mut data = vec![0u8; (w * h * TEX_SCALE * TEX_SCALE * 4) as usize];
    let tint: [u8; 3] = match kind {
        Some(Harm::Fire) => [255, 146, 36],
        Some(Harm::Acid) => [124, 246, 72],
        Some(Harm::Poison) => [188, 86, 244],
        Some(Harm::Frost) => [98, 200, 255],
        _ => [255, 192, 76],
    };
    let hot: [u8; 3] = [
        tint[0].saturating_add(48),
        tint[1].saturating_add(48),
        tint[2].saturating_add(48),
    ];
    let cut_y = ((1.0 - crack.clamp(0.0, 1.0)) * h as f32).floor() as u32;
    for (y, row) in HEART.iter().enumerate() {
        let yu = y as u32;
        for (x, ch) in row.chars().enumerate() {
            let xu = x as u32;
            let rgba = match ch {
                '.' => continue,
                'o' => [20, 10, 14, 255],
                _ => {
                    // Jagged lightning/fracture seam running through the heart when cracking hard!
                    let seam = crack > 0.25 && ((xu + yu) % 4 == 1 && (xu as i32 - 5).abs() <= 2);
                    let in_fill = yu >= cut_y;
                    let base_rgb = if ch == 'W' {
                        base.shine
                    } else {
                        let k = 1.0 - 0.28 * y as f32 / h as f32;
                        [(base.fill[0] as f32 * k) as u8, (base.fill[1] as f32 * k) as u8, (base.fill[2] as f32 * k) as u8]
                    };
                    if in_fill {
                        let mix = (0.72 + 0.28 * pulse).clamp(0.0, 1.0);
                        let target = if seam || yu == cut_y { hot } else { tint };
                        [
                            (base_rgb[0] as f32 * (1.0 - mix) + target[0] as f32 * mix) as u8,
                            (base_rgb[1] as f32 * (1.0 - mix) + target[1] as f32 * mix) as u8,
                            (base_rgb[2] as f32 * (1.0 - mix) + target[2] as f32 * mix) as u8,
                            255,
                        ]
                    } else if seam {
                        let mix = (crack * 0.65).clamp(0.0, 0.75);
                        [
                            (base_rgb[0] as f32 * (1.0 - mix) + hot[0] as f32 * mix) as u8,
                            (base_rgb[1] as f32 * (1.0 - mix) + hot[1] as f32 * mix) as u8,
                            (base_rgb[2] as f32 * (1.0 - mix) + hot[2] as f32 * mix) as u8,
                            255,
                        ]
                    } else {
                        [base_rgb[0], base_rgb[1], base_rgb[2], 255]
                    }
                }
            };
            for sy in 0..TEX_SCALE {
                for sx in 0..TEX_SCALE {
                    let (px, py) = (xu * TEX_SCALE + sx, yu * TEX_SCALE + sy);
                    let i = ((py * w * TEX_SCALE + px) * 4) as usize;
                    data[i..i + 4].copy_from_slice(&rgba);
                }
            }
        }
    }
    let mut img = Image::new(Extent3d { width: w * TEX_SCALE, height: h * TEX_SCALE, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD);
    img.sampler = bevy::image::ImageSampler::nearest();
    img
}

/// Bright white/crimson shatter-flash heart shown briefly on the exact HUD heart
/// slot(s) that just broke (Hollow Knight mask-break pop).
const FLASH_HEART: Vital = Vital {
    art: &HEART,
    fill: [255, 248, 242],
    shine: [255, 255, 255],
    spent: [255, 220, 210],
};

fn spawn_hud(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let icons: [Handle<Image>; SLOTS] = std::array::from_fn(|_| images.add(blank()));
    let vitals: Vec<Vec<Handle<Image>>> = VITALS.iter().map(|v| (0..=LEVELS).map(|l| images.add(pip_image(v, l as f32 / LEVELS as f32))).collect()).collect();
    let steel_full = images.add(pip_image(&STEEL_HEART, 1.0));
    let steel_broken = images.add(pip_image(&STEEL_HEART, 0.0));
    let break_flash = images.add(pip_image(&FLASH_HEART, 1.0));
    let cracking = images.add(pip_image(&VITALS[0], 1.0));
    let nugget = images.add(nugget_image());
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            top: Val::Px(12.0),
            right: Val::Px(14.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexEnd,
            row_gap: Val::Px(5.0),
            ..default()
        })
        .with_children(|root| {
            root.spawn((
                LifeText,
                Text::new(""),
                TextFont { font_size: FontSize::Px(14.5), ..default() },
                TextColor(Color::WHITE),
            ));
            for (k, v) in VITALS.iter().enumerate() {
                let (w, h) = (v.art[0].len() as f32 * DISPLAY_SCALE, v.art.len() as f32 * DISPLAY_SCALE);
                // (Hearts wrap ten to a row; the others stay one row.)
                let most = if k == 0 { MOST } else { ROW };
                root.spawn(Node {
                    flex_wrap: FlexWrap::Wrap,
                    justify_content: JustifyContent::FlexEnd,
                    max_width: Val::Px((w + 2.5) * ROW as f32),
                    column_gap: Val::Px(2.5),
                    row_gap: Val::Px(2.5),
                    ..default()
                })
                .with_children(|row| {
                    for i in 0..most {
                        row.spawn((Pip(k, i), ImageNode::new(vitals[k][LEVELS].clone()), Node { width: Val::Px(w), height: Val::Px(h), display: Display::None, ..default() }));
                    }
                });
            }
            // Gold: a nugget and the count.
            root.spawn(Node { column_gap: Val::Px(5.5), align_items: AlignItems::Center, margin: UiRect::top(Val::Px(2.5)), ..default() }).with_children(|row| {
                let (w, h) = (crate::gold::ICON[0].len() as f32 * DISPLAY_SCALE, crate::gold::ICON.len() as f32 * DISPLAY_SCALE);
                row.spawn((ImageNode::new(nugget.clone()), Node { width: Val::Px(w), height: Val::Px(h), ..default() }));
                row.spawn((GoldText, Text::new("0"), TextFont { font_size: FontSize::Px(15.5), ..default() }, TextColor(Color::srgb_u8(255, 222, 120))));
            });
            // Statuses: round timers with their name under them.
            root.spawn(Node { column_gap: Val::Px(9.0), margin: UiRect::top(Val::Px(4.0)), ..default() }).with_children(|row| {
                for (i, icon) in icons.iter().enumerate() {
                    // (A fixed width: a label changing never moves the row.)
                    row.spawn((StatusSlot(i), Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, width: Val::Px(SLOT_WIDTH), display: Display::None, ..default() }))
                        .with_children(|slot| {
                            slot.spawn((ImageNode::new(icon.clone()), Node { width: Val::Px(ICON as f32), height: Val::Px(ICON as f32), ..default() }));
                            slot.spawn((StatusLabel(i), Text::new(""), TextFont { font_size: FontSize::Px(11.5), ..default() }, TextColor(Color::WHITE)));
                        });
                }
            });
        });
    commands.insert_resource(Icons(icons));
    commands.insert_resource(PipImages { vitals, steel_full, steel_broken, break_flash, cracking });
}

/// The HUD's nugget, drawn at the icons' scale.
fn nugget_image() -> Image {
    let art = crate::gold::ICON;
    let (w, h) = (art[0].len() as u32, art.len() as u32);
    let mut data = vec![0u8; (w * TEX_SCALE * h * TEX_SCALE * 4) as usize];
    for y in 0..h * TEX_SCALE {
        for x in 0..w * TEX_SCALE {
            let c = art[(y / TEX_SCALE) as usize].as_bytes()[(x / TEX_SCALE) as usize] as char;
            if let Some(rgba) = crate::gold::art_color(c) {
                let i = ((y * w * TEX_SCALE + x) * 4) as usize;
                data[i..i + 4].copy_from_slice(&rgba);
            }
        }
    }
    let mut img = Image::new(Extent3d { width: w * TEX_SCALE, height: h * TEX_SCALE, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD);
    img.sampler = bevy::image::ImageSampler::nearest();
    img
}

fn update_gold(player: Query<&crate::gold::Gold, (With<LocalPlayer>, Changed<crate::gold::Gold>)>, mut text: Query<&mut Text, With<GoldText>>) {
    let Ok(gold) = player.single() else { return };
    for mut t in &mut text {
        t.0 = gold.0.to_string();
    }
}

fn blank() -> Image {
    Image::new_fill(
        Extent3d { width: ICON, height: ICON, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
}

/// (Dead, till it wakes: none. Its health is kept full meanwhile, out of
/// the way of what still hits it: `creatures::die`.)
fn update_life(deaths: Res<PlayerDeaths>, dying: Res<crate::death::Dying>, player: Query<crate::death::PlayerHealth, With<LocalPlayer>>, mut text: Query<&mut Text, With<LifeText>>) {
    let Some(h) = player.single().ok().and_then(crate::death::vitals) else { return };
    let died = if deaths.0 > 0 { format!("    died {}x", deaths.0) } else { String::new() };
    let hp = if dying.0.is_some() { 0.0 } else { h.hp.max(0.0) };
    let want = if let Some(pool) = &h.hearts {
        let cur_h = (hp / PER).ceil().clamp(0.0, h.max / PER) as u32;
        let max_h = (h.max / PER).round() as u32;
        let steel = if pool.steel_max > 0 {
            format!("  ·  Steel {}/{}", pool.steel(), pool.steel_max)
        } else {
            String::new()
        };
        format!("Hearts {cur_h}/{max_h}{steel}{died}")
    } else {
        format!("Life {:.0}/{:.0}{died}", hp.ceil(), h.max)
    };
    for mut t in &mut text {
        if t.0 != want {
            t.0.clone_from(&want);
        }
    }
}

type Vitals<'a> = (crate::death::PlayerHealth<'a>, Option<&'a crate::magic::Mana>, Option<&'a crate::combat::Stamina>);

/// Tracks the exact HUD heart slots that just broke so they flash white for
/// `0.26 s` (giving crisp Hollow Knight peripheral feedback with zero `-20` text).
#[derive(Default)]
struct BreakFlash {
    prev_red: Option<usize>,
    prev_steel: Option<usize>,
    /// `(slot_index, seconds_left)` for each recently broken heart slot.
    slots: Vec<(usize, f32)>,
}

/// Each icon shows its share of what it stands for: Red Hearts followed by
/// Steel Hearts (from armour) + live Cracking Heart overlay during DoT +
/// crisp break-flash pop on hearts that just shattered; mana & stamina below.
fn update_pips(
    time: Res<Time>,
    pips: Res<PipImages>,
    mut images: ResMut<Assets<Image>>,
    dying: Res<crate::death::Dying>,
    player: Query<Vitals, With<LocalPlayer>>,
    mut icons: Query<(&Pip, &mut ImageNode, &mut Node)>,
    mut flash: Local<BreakFlash>,
) {
    let dt = time.delta_secs();
    for (_, t) in &mut flash.slots {
        *t -= dt;
    }
    flash.slots.retain(|&(_, t)| t > 0.0);

    let Ok((health, mana, stamina)) = player.single() else { return };
    let Some(h) = crate::death::vitals(health) else { return };
    let hp = if dying.0.is_some() { 0.0 } else { h.hp.max(0.0) };
    let red_count = (h.max / PER).ceil() as usize;
    let (steel_max, steel_cur, crack, crack_kind, crack_steel) = match &h.hearts {
        Some(pool) if dying.0.is_none() => {
            let s_cur = pool.steel() as usize;
            let on_steel = !pool.crack_bypasses_steel && s_cur > 0;
            (pool.steel_max as usize, s_cur, pool.crack, pool.crack_kind, on_steel)
        }
        Some(pool) => (pool.steel_max as usize, 0, 0.0, None, false),
        None => (0, 0, 0.0, None, false),
    };
    let red_intact = (hp / PER).ceil().clamp(0.0, red_count as f32) as usize;
    if let Some(prev) = flash.prev_red
        && red_intact < prev
    {
        for idx in red_intact..prev.min(red_count) {
            flash.slots.push((idx, 0.26));
        }
    }
    if let Some(prev) = flash.prev_steel
        && steel_cur < prev
    {
        for si in steel_cur..prev.min(steel_max) {
            flash.slots.push((red_count + si, 0.26));
        }
    }
    flash.prev_red = Some(red_intact);
    flash.prev_steel = Some(steel_cur);

    let crack_idx: Option<usize> = if crack > 0.02 {
        if crack_steel && steel_cur > 0 {
            Some(red_count + steel_cur - 1)
        } else if red_intact > 0 {
            Some(red_intact - 1)
        } else {
            None
        }
    } else {
        None
    };
    if crack_idx.is_some()
        && let Some(mut img) = images.get_mut(&pips.cracking)
    {
        let pulse = ((time.elapsed_secs() * (4.0 + crack * 10.0)).sin() * 0.5 + 0.5) * crack;
        let base = if crack_steel { &STEEL_HEART } else { &VITALS[0] };
        let next = cracking_heart_image(base, crack, crack_kind, pulse);
        *img = next;
    }

    let vitals = [Some((hp, h.max)), mana.map(|m| (m.cur, m.max)), stamina.map(|s| (s.cur, s.max))];
    for (&Pip(k, i), mut image, mut node) in &mut icons {
        if k == 0 {
            let total = (red_count + steel_max).min(MOST);
            let display = if i < total { Display::Flex } else { Display::None };
            if node.display != display {
                node.display = display;
            }
            if i >= total {
                continue;
            }
            let flashing = flash.slots.iter().any(|&(idx, t)| idx == i && (t * 24.0) as i32 % 2 == 0);
            if flashing {
                if image.image != pips.break_flash {
                    image.image = pips.break_flash.clone();
                }
            } else if crack_idx == Some(i) {
                if image.image != pips.cracking {
                    image.image = pips.cracking.clone();
                }
            } else if i < red_count {
                let worth = (h.max - i as f32 * PER).min(PER);
                let share = ((hp - i as f32 * PER) / worth.max(1.0)).clamp(0.0, 1.0);
                let level = (share * LEVELS as f32).round() as usize;
                if image.image != pips.vitals[0][level] {
                    image.image = pips.vitals[0][level].clone();
                }
            } else {
                let si = i - red_count;
                let want = if si < steel_cur { &pips.steel_full } else { &pips.steel_broken };
                if image.image != *want {
                    image.image = want.clone();
                }
            }
            continue;
        }
        // Mana stars & Stamina bolts.
        let count = vitals[k].map_or(0, |(_, max)| (max / PER).ceil() as usize);
        let display = if i < count { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
        let Some((cur, max)) = vitals[k] else { continue };
        let worth = (max - i as f32 * PER).min(PER);
        let share = ((cur - i as f32 * PER) / worth.max(1.0)).clamp(0.0, 1.0);
        let level = (share * LEVELS as f32).round() as usize;
        if image.image != pips.vitals[k][level] {
            image.image = pips.vitals[k][level].clone();
        }
    }
}

type PlayerStatuses<'a> = (
    Option<&'a Burning>,
    Option<&'a Chilled>,
    Option<&'a Coated>,
    &'a crate::creatures::Kinematics,
    Option<&'a crate::creatures::MoveStats>,
    Option<&'a crate::potion::PotionSickness>,
    Option<&'a crate::potion::Lasting>,
    Option<&'a crate::breath::Breath>,
    Option<&'a crate::space::Sunlit>,
    (Option<&'a crate::creatures::body::stone::Stony>, Option<&'a crate::creatures::body::webbed::Webbed>),
);

fn update_statuses(
    coatings: Res<Coatings>,
    icons: Res<Icons>,
    mut images: ResMut<Assets<Image>>,
    player: Query<PlayerStatuses, With<LocalPlayer>>,
    mut slots: Query<(&StatusSlot, &mut Node)>,
    mut labels: Query<(&StatusLabel, &mut Text)>,
    mut fuel: Local<(f32, bool)>,
) {
    let Ok((burning, chilled, coated, k, stats, sick, lasting, breath, sunlit, (stony, webbed))) = player.single() else { return };
    // (label, colour, share left)
    let mut shown: Vec<(String, [u8; 3], f32)> = Vec::new();
    // Breath held, first: while its head's under, or till it's all back.
    if let Some(b) = breath.filter(|b| b.under || b.share() < 1.0) {
        let low = b.share() < 0.25;
        shown.push((if b.left <= 0.0 { "Drowning".into() } else { "Breath".into() }, if low { [120, 170, 255] } else { [170, 220, 255] }, b.share()));
    }
    if let Some(b) = burning {
        shown.push((format!("Burning {:.0}%", b.share * 100.0), [255, 130, 30], b.share));
    }
    if let Some(c) = chilled {
        shown.push(("Chilled".into(), [150, 215, 255], c.left / CHILL_SECS));
    }
    if let Some(s) = stony.filter(|s| s.load > 0.0) {
        shown.push((if s.stone() { "Stone".into() } else { "Heavy".into() }, [176, 174, 168], s.load));
    }
    if let Some(w) = webbed.filter(|w| w.held()) {
        shown.push(("Webbed: attack!".into(), [226, 226, 222], w.share()));
    }
    // (In space: in the sun's glare, baking through.)
    if let Some(s) = sunlit.filter(|s| s.lit || s.heat > 0.0) {
        shown.push((if s.lit { "In the sun".into() } else { "Cooling".into() }, [255, 210, 110], s.heat.max(0.05)));
    }
    // What's on you, each by how much of you it covers (a trace, under 5 %,
    // not worth a slot).
    for (name, share) in coated.map_or(&[][..], |c| &c.coats[..]).iter().filter(|(_, a)| *a >= 0.05) {
        if let Some(def) = coatings.by_name.get(name) {
            let (r, g, b) = def.color;
            shown.push((format!("{} {:.0}%", def.label, share * 100.0), [r, g, b], *share));
        }
    }
    if let Some(s) = sick {
        shown.push(("Potion sick".into(), [220, 120, 160], s.left / s.total));
    }
    // What potions drunk are doing, each with what's left of it.
    for &(effect, left, total) in lasting.map_or(&[][..], |l| &l.effects[..]) {
        let (label, color) = match effect {
            crate::potion::Effect::FireWard { .. } => ("Fire ward", [255, 150, 50]),
            crate::potion::Effect::Regen { .. } => ("Regenerating", [240, 110, 170]),
            crate::potion::Effect::Cure { .. } => ("Antidote", [130, 220, 100]),
        };
        shown.push((label.into(), color, left / total.max(0.01)));
    }
    // Rocket boots worn: their charge, always, rightmost.
    if let Some(time) = stats.map(|s| s.0.rocket_time).filter(|&t| t > 0.0) {
        let left = k.loco.rocket_left;
        // (Filling or not from how it last moved: the sim ticks slower
        // than frames, so it's unchanged every other frame; judged frame by
        // frame the label flickered, and the row with it.)
        if left > fuel.0 + 1e-5 {
            fuel.1 = true;
        } else if left < fuel.0 - 1e-5 || left >= time {
            fuel.1 = false;
        }
        fuel.0 = left;
        let label = if left <= 0.0 && !fuel.1 {
            "Empty"
        } else if fuel.1 {
            "Recharging"
        } else {
            "Rockets"
        };
        shown.push((label.into(), [255, 176, 70], left / time));
    }
    // (No more than there are slots for: the rest wait.)
    shown.truncate(SLOTS);
    // (Out of the layout when unused, not just hidden: the row stays
    // against the right edge, as the hearts do.)
    for (slot, mut node) in &mut slots {
        let display = if slot.0 < shown.len() { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
    for (label, mut text) in &mut labels {
        if let Some((name, ..)) = shown.get(label.0)
            && text.0 != *name
        {
            text.0.clone_from(name);
        }
    }
    for (i, (_, color, left)) in shown.iter().enumerate() {
        if let Some(mut image) = images.get_mut(&icons.0[i])
            && let Some(data) = image.data.as_mut()
        {
            paint_timer(data, *color, left.clamp(0.0, 1.0));
        }
    }
}

/// A round timer: a dark disc, the share `left` filled clockwise from the
/// top in `color`, and a ring.
fn paint_timer(data: &mut [u8], color: [u8; 3], left: f32) {
    let c = (ICON as f32 - 1.0) / 2.0;
    let r = c - 1.0;
    for y in 0..ICON {
        for x in 0..ICON {
            let (dx, dy) = (x as f32 - c, y as f32 - c);
            let d = (dx * dx + dy * dy).sqrt();
            let i = ((y * ICON + x) * 4) as usize;
            if d > r + 0.5 {
                data[i..i + 4].copy_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            // Angle from 12 o'clock, clockwise, 0..1 (image rows go down).
            let a = (dx.atan2(-dy) / std::f32::consts::TAU).rem_euclid(1.0);
            let px = if d > r - 2.0 {
                [color[0], color[1], color[2], 255]
            } else if a <= left {
                [color[0], color[1], color[2], 230]
            } else {
                [20, 20, 24, 170]
            };
            data[i..i + 4].copy_from_slice(&px);
        }
    }
}
