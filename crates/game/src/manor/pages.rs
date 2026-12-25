//! What's to be read in the manor: letters, menus, a diary, what's scratched
//! in a wall. Each lies where it was left (`page:` marks), and is written in
//! `assets/data/pages.ron`. Right click on one, or Q by it, and it's held up
//! to be read; walk off, or press anything, and it's put down.
//!
//! Having read one's noted (`read:<id>`): it's what can be said to people
//! about it afterwards (`talk/`).

use std::collections::{BTreeMap, HashMap};

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;
use serde::Deserialize;

use super::{Hands, Manor, seen};
use crate::creatures::player::LocalPlayer;
use crate::data::{Watched, data_path, load_ron};
use crate::progress::Progress;
use crate::sound::PlaySound;
use crate::world::SimWorld;

/// What it's on: how it lies there, and how it looks held up.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Hash)]
pub enum On {
    /// A sheet, folded.
    #[default]
    Paper,
    /// A stiff card, printed.
    Card,
    /// A book, open.
    Book,
    /// Cut or scratched into what's there.
    Wall,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PageDef {
    #[serde(default)]
    pub on: On,
    /// Printed or cut upright; else in somebody's hand.
    #[serde(default)]
    pub upright: bool,
    /// A paragraph each.
    pub text: Vec<String>,
    /// Once this is noted of the player, that page lies there instead.
    #[serde(default)]
    pub turns: Option<(String, String)>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct PagesFile {
    pub pages: BTreeMap<String, PageDef>,
}

#[derive(Resource)]
struct Pages {
    file: PagesFile,
    watch: Watched,
}

/// What's being read.
#[derive(Resource, Default)]
pub struct Reading {
    pub open: Option<String>,
    up: f32,
    from: Vec2,
}

/// A page, lying in the world (which mark's).
#[derive(Component)]
struct Lying {
    mark: usize,
    at: Vec2,
    on: On,
}

#[derive(Component)]
struct Sheet;
#[derive(Component)]
struct Ink;

/// Pages this near the player are there to be seen (cells); used from this
/// near.
const NEAR: f32 = 700.0;
const REACH: f32 = 22.0;
/// Held up over this long (s), put down in this.
const UP: f32 = 0.28;
const DOWN: f32 = 0.16;
/// Moved this far (cells) from where it was picked up: put down.
const WALKED: f32 = 14.0;

pub(super) fn install(app: &mut App) {
    let path = data_path("pages.ron");
    let file = load_ron::<PagesFile>(&path).unwrap_or_else(|e| {
        error!("pages: {e}");
        PagesFile::default()
    });
    app.insert_resource(Pages { file, watch: Watched::new(path) })
        .init_resource::<Reading>()
        .add_systems(PreUpdate, put_down.after(InputSystems).before(crate::pause::key))
        .add_systems(Update, (reload, lie, take_up, show).chain());
}

fn reload(mut p: ResMut<Pages>) {
    if p.watch.changed() {
        match load_ron::<PagesFile>(&data_path("pages.ron")) {
            Ok(f) => p.file = f,
            Err(e) => error!("pages: {e}"),
        }
    }
}

impl Pages {
    /// What lies at a mark, as things are.
    fn at(&self, id: &str, progress: &Progress) -> Option<(String, &PageDef)> {
        let d = self.file.pages.get(id)?;
        if let Some((when, then)) = &d.turns
            && progress.done.contains(when)
        {
            return self.file.pages.get(then).map(|d| (then.clone(), d));
        }
        Some((id.into(), d))
    }
}

/// How each lies there, seen from the side: a few cells of it.
fn picture(on: On) -> (&'static [&'static str], &'static [(char, [u8; 3])]) {
    const INK: &[(char, [u8; 3])] = &[('o', [30, 26, 34]), ('p', [212, 202, 176]), ('P', [240, 232, 208]), ('s', [150, 138, 118]), ('i', [96, 84, 84]), ('r', [128, 34, 42]), ('b', [92, 52, 42]), ('w', [186, 190, 200]), ('W', [232, 236, 240])];
    let rows: &[&str] = match on {
        On::Paper => &["..oooooo...", ".oPPPPpoo..", ".oPiiPpspo.", "oPPPPppsppo", "oPiiiPpspoo", "oPPPppspoo.", "ooooooooo.."],
        On::Card => &[".oooooooo.", ".oPPPPPpo.", ".oPiiiPpo.", ".oPPPPPpo.", ".oPiiPPpo.", ".oPPrPPpo.", ".oppppppo.", ".oooooooo."],
        On::Book => &[".oooo.oooo..", "oPPPPoPPPPo.", "oPiiPoPiiPo.", "oPPPPspPPPo.", "obbbbbbbbbbo", ".oooooooooo."],
        On::Wall => &["w..w...w..w.", ".w.w..w..w..", ".W..w.W.w...", "..w.W.w.W..w", "..w..w..w.w.", "...w.w...w.."],
    };
    (rows, INK)
}

fn image(rows: &[&str], pal: &[(char, [u8; 3])]) -> Image {
    let (w, h) = (rows[0].len(), rows.len());
    let px = rows.iter().flat_map(|r| r.chars()).flat_map(|c| pal.iter().find(|(p, _)| *p == c).map_or([0; 4], |(_, [r, g, b])| [*r, *g, *b, 255])).collect();
    let mut i = Image::new(Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 }, TextureDimension::D2, px, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    i.sampler = ImageSampler::nearest();
    i
}

/// Those near are there; those far aren't. One that's not been read
/// catches the light, now and then.
#[allow(clippy::too_many_arguments)]
fn lie(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<SimWorld>,
    manor: Res<Manor>,
    pages: Res<Pages>,
    mut images: ResMut<Assets<Image>>,
    mut art: Local<HashMap<On, Handle<Image>>>,
    player: Query<(&crate::creatures::Kinematics, &Progress), With<LocalPlayer>>,
    mut lying: Query<(Entity, &Lying, &mut Sprite)>,
) {
    let Ok((k, progress)) = player.single() else { return };
    let me = k.body.pos;
    let mut there = vec![false; manor.pages.len()];
    for (e, l, mut sprite) in &mut lying {
        let now = manor.pages.get(l.mark).filter(|_| l.at.distance(me) < NEAR + 60.0).and_then(|(id, at)| Some((pages.at(id, progress)?, seen(&sim, *at))));
        match now {
            Some(((id, d), at)) if d.on == l.on && at == l.at => {
                there[l.mark] = true;
                let read = progress.done.contains(&format!("read:{id}"));
                let near = (1.0 - (l.at.distance(me) - 30.0) / 90.0).clamp(0.0, 1.0);
                let glint = if read { 0.0 } else { near * (0.5 + 0.5 * (time.elapsed_secs() * 2.6 + l.at.x).sin()).powi(3) };
                let base = if read { 0.72 } else { 0.92 };
                let v = base + 0.55 * glint;
                sprite.color = Color::srgba(v, v, v, if l.on == On::Wall { 0.75 } else { 1.0 });
            }
            _ => commands.entity(e).despawn(),
        }
    }
    for (mark, (id, at)) in manor.pages.iter().enumerate() {
        let at = seen(&sim, *at);
        if there[mark] || at.distance(me) > NEAR {
            continue;
        }
        let Some((_, d)) = pages.at(id, progress) else { continue };
        let (rows, pal) = picture(d.on);
        let handle = art.entry(d.on).or_insert_with(|| images.add(image(rows, pal))).clone();
        commands.spawn((
            Name::new(format!("page {id}")),
            Lying { mark, at, on: d.on },
            Sprite::from_image(handle),
            Transform::from_xyz(at.x.floor() + (rows[0].len() % 2) as f32 * 0.5, at.y + rows.len() as f32 * 0.5, 10.4),
        ));
    }
}

/// A page's half size, to be pointed at.
pub const HALF: Vec2 = Vec2::new(6.0, 5.0);

/// Where they lie; how near is near enough to each, for `me`.
fn lying<'a>(me: Vec2, manor: &'a Manor, sim: &'a SimWorld) -> impl Iterator<Item = (&'a String, Vec2, f32)> {
    manor.pages.iter().map(move |(id, at)| {
        let at = seen(sim, *at) + Vec2::Y * 4.0;
        (id, at, REACH + if at.y > me.y { 14.0 } else { 6.0 })
    })
}

/// The page under the cursor, and its reach.
pub fn under(cursor: Vec2, me: Vec2, manor: &Manor, sim: &SimWorld) -> Option<(Vec2, f32)> {
    lying(me, manor, sim).filter(|(_, at, _)| crate::manor::on(cursor, *at, HALF, crate::manor::PAD)).min_by(|a, b| a.1.distance(me).total_cmp(&b.1.distance(me))).map(|(_, at, reach)| (at, reach))
}

fn take_up(hands: Hands, manor: Res<Manor>, sim: Res<SimWorld>, pages: Res<Pages>, mut r: ResMut<Reading>, mut player: Query<&mut Progress, With<LocalPlayer>>, mut sounds: MessageWriter<PlaySound>) {
    if r.open.is_some() || r.up > 0.0 || !hands.asking() {
        return;
    }
    let (Some(me), Ok(mut progress)) = (hands.me(), player.single_mut()) else { return };
    // (The nearest of those it might be.)
    let found = lying(me, &manor, &sim).filter(|(_, at, reach)| hands.using(*at, HALF, *reach)).min_by(|a, b| a.1.distance(me).total_cmp(&b.1.distance(me)));
    let Some((id, at, _)) = found else { return };
    let Some((id, _)) = pages.at(id, &progress) else {
        warn!("pages: nothing written for `{id}`");
        return;
    };
    info!("manor: reading {id}");
    progress.done.insert(format!("read:{id}"));
    sounds.write(PlaySound::at("page_turn", at));
    r.open = Some(id);
    r.from = me;
}

/// Anything pressed, or walked off: it's put down. (Escape's for that, not
/// for the pause.)
pub fn put_down(mut r: ResMut<Reading>, mut keys: ResMut<ButtonInput<KeyCode>>, mut mouse: ResMut<ButtonInput<MouseButton>>, player: Query<&crate::creatures::Kinematics, With<LocalPlayer>>, dying: Res<crate::death::Dying>) {
    if r.open.is_none() {
        return;
    }
    let walked = player.single().map_or(true, |k| k.body.pos.distance(r.from) > WALKED) || dying.0.is_some();
    let any = r.up > 0.6 && (keys.any_just_pressed([KeyCode::Escape, KeyCode::Space, KeyCode::Enter, KeyCode::KeyE, crate::hands::chests::INTERACT]) || mouse.get_just_pressed().next().is_some());
    if !(walked || any) {
        return;
    }
    r.open = None;
    if any {
        for k in [KeyCode::Escape, KeyCode::Space, KeyCode::Enter, KeyCode::KeyE, crate::hands::chests::INTERACT] {
            keys.reset(k);
        }
        mouse.reset_all();
    }
}

/// The stuff it's written on, as big as this many pixels: rag paper, its
/// fibres and stains, worn at the edges; card; or stone.
fn stuff(on: On, w: u32, h: u32, seed: u64) -> Image {
    let roll = |x: i64, y: i64, s: u64| (platypus_sim::rng::hash(&[x as u64, y as u64, seed, s]) % 1000) as f32 / 1000.0;
    // (Smooth noise, `cell` pixels to a bump.)
    let cloud = |x: u32, y: u32, cell: f32, s: u64| {
        let (u, v) = (x as f32 / cell, y as f32 / cell);
        let (iu, iv) = (u.floor(), v.floor());
        let ease = |t: f32| t * t * (3.0 - 2.0 * t);
        let (fu, fv) = (ease(u - iu), ease(v - iv));
        let at = |a: f32, b: f32| roll((iu + a) as i64, (iv + b) as i64, s);
        let (top, foot) = (at(0.0, 0.0) + (at(1.0, 0.0) - at(0.0, 0.0)) * fu, at(0.0, 1.0) + (at(1.0, 1.0) - at(0.0, 1.0)) * fu);
        top + (foot - top) * fv
    };
    let (light, dark): ([f32; 3], [f32; 3]) = match on {
        On::Paper => ([222.0, 208.0, 176.0], [148.0, 120.0, 84.0]),
        On::Card => ([232.0, 224.0, 204.0], [170.0, 152.0, 124.0]),
        On::Book => ([214.0, 200.0, 168.0], [136.0, 110.0, 78.0]),
        On::Wall => ([52.0, 50.0, 58.0], [22.0, 21.0, 28.0]),
    };
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let edge = (x.min(w - 1 - x)).min(y.min(h - 1 - y)) as f32;
            // (Its edge uneven, darker as it nears.)
            let ragged = if on == On::Card { 1.0 } else { 1.0 + 5.0 * cloud(x, y, 9.0, 1) + 2.0 * cloud(x, y, 3.0, 2) };
            let mut k = 0.16 * cloud(x, y, 46.0, 3) + 0.13 * cloud(x, y, 13.0, 4) + 0.10 * roll(x as i64, y as i64, 5) * if on == On::Wall { 1.8 } else { 0.7 };
            k += 0.62 * (1.0 - (edge - ragged) / 34.0).clamp(0.0, 1.0).powi(2);
            let stain = cloud(x, y, 70.0, 6);
            if on != On::Card && on != On::Wall && stain > 0.72 {
                k += (0.16 * ((stain - 0.72) / 0.05).min(1.0) - 0.05) * 0.8;
            }
            // (A book's middle; a letter's folds.)
            if on == On::Book {
                k += 0.45 * (1.0 - ((x as f32 - w as f32 * 0.5).abs() / 26.0)).clamp(0.0, 1.0).powi(2);
            }
            if on == On::Paper {
                for f in [h / 3, 2 * h / 3] {
                    k += match y as i64 - f as i64 { 0 => 0.16, 1 => -0.07, _ => 0.0 };
                }
            }
            if on == On::Card && (6..8).contains(&(edge as u32)) {
                k += 0.4;
            }
            let k = k.clamp(0.0, 1.0);
            let a = if edge < ragged - 1.0 { 0 } else { 255 };
            px.extend([0, 1, 2].map(|i| (light[i] + (dark[i] - light[i]) * k) as u8));
            px.push(a);
        }
    }
    Image::new(Extent3d { width: w, height: h, depth_or_array_layers: 1 }, TextureDimension::D2, px, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD)
}

/// Held up, in the middle of the screen.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn show(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<AssetServer>,
    pages: Res<Pages>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut images: ResMut<Assets<Image>>,
    mut r: ResMut<Reading>,
    mut held: Local<Option<String>>,
    mut sheet: Query<(Entity, &mut Node, &mut ImageNode), With<Sheet>>,
    mut ink: Query<&mut TextColor, With<Ink>>,
) {
    let dt = time.delta_secs().min(0.05);
    r.up = if r.open.is_some() { (r.up + dt / UP).min(1.0) } else { (r.up - dt / DOWN).max(0.0) };
    if r.up == 0.0 {
        if held.take().is_some() {
            for (e, ..) in &sheet {
                commands.entity(e).despawn();
            }
        }
        return;
    }
    let scale = (window.height() / 720.0).clamp(0.85, 1.9);
    if r.open.is_some() && *held != r.open {
        for (e, ..) in &sheet {
            commands.entity(e).despawn();
        }
        *held = r.open.clone();
        let Some(d) = r.open.as_ref().and_then(|id| pages.file.pages.get(id)) else { return };
        let letters: usize = d.text.iter().map(|t| t.len() + 24).sum();
        let wide = if letters > 620 { 560.0 } else if d.on == On::Card { 400.0 } else { 440.0 } * scale;
        let size = (if letters > 900 { 17.0 } else { 19.0 }) * scale;
        // (About how tall it'll be: the paper's made to fit.)
        let line = (wide * 0.80 / (size * 0.41)).max(1.0);
        let lines: f32 = d.text.iter().map(|t| t.split('\n').map(|l| (l.len() as f32 / line).ceil().max(1.0)).sum::<f32>()).sum();
        let tall = (lines * size * 1.32 + d.text.len() as f32 * 9.0 * scale + 92.0 * scale).max(wide * 0.5);
        let seed = r.open.as_ref().unwrap().bytes().fold(7u64, |h, b| h.wrapping_mul(131).wrapping_add(b as u64));
        let paper = images.add(stuff(d.on, wide as u32 / 2, tall as u32 / 2, seed));
        let font = assets.load::<Font>(if d.upright { "fonts/EBGaramond.ttf" } else { "fonts/EBGaramond-Italic.ttf" });
        let color = if d.on == On::Wall { Color::srgb(0.74, 0.74, 0.78) } else { Color::srgb(0.17, 0.12, 0.12) };
        commands
            .spawn((
                Sheet,
                Name::new("A page, held up"),
                GlobalZIndex(38),
                ImageNode { image: paper, color: Color::NONE, ..default() },
                Node {
                    position_type: PositionType::Absolute,
                    width: px(wide),
                    height: px(tall),
                    left: px((window.width() - wide) * 0.5),
                    top: px((window.height() - tall) * 0.5),
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::Center,
                    align_items: if d.on == On::Card || d.on == On::Wall { AlignItems::Center } else { AlignItems::Start },
                    row_gap: px(9.0 * scale),
                    padding: UiRect::vertical(px(30.0 * scale)),
                    ..default()
                },
            ))
            .with_children(|s| {
                for t in &d.text {
                    s.spawn((
                        Ink,
                        Node { max_width: px(wide * 0.80), margin: UiRect::horizontal(px(wide * 0.10)), ..default() },
                        Text::new(t.clone()),
                        TextFont { font: font.clone().into(), font_size: FontSize::Px(size), ..default() },
                        TextColor(color.with_alpha(0.0)),
                        TextLayout::justify(if d.on == On::Card || d.on == On::Wall { Justify::Center } else { Justify::Left }),
                    ));
                }
            });
        return;
    }
    let k = r.up * r.up * (3.0 - 2.0 * r.up);
    for (_, mut n, mut i) in &mut sheet {
        i.color = Color::srgba(0.96, 0.95, 0.93, k);
        if let Val::Px(tall) = n.height {
            n.top = px((window.height() - tall) * 0.5 + 26.0 * (1.0 - k));
        }
    }
    for mut c in &mut ink {
        c.0.set_alpha(k);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> PagesFile {
        load_ron(&data_path("pages.ron")).unwrap()
    }

    /// Every page left in the manor has something on it, and everything
    /// written is somewhere to be found; what's said to people of what's
    /// been read is of a page there is.
    #[test]
    fn every_page_in_the_manor_is_written_and_can_be_found() {
        use platypus_worldgen::{Preset, WorldPlan};
        let f = file();
        let plan = WorldPlan::new(1, Preset::Medium);
        let lying: Vec<String> = plan.sites.marks().into_iter().filter_map(|(_, m)| m.strip_prefix("page:").map(String::from)).collect();
        assert!(lying.len() > 30, "only {} pages", lying.len());
        for id in &lying {
            assert!(f.pages.contains_key(id), "nothing's written on `{id}`");
        }
        let turned: Vec<&String> = f.pages.values().filter_map(|p| p.turns.as_ref()).map(|t| &t.1).collect();
        for id in f.pages.keys() {
            assert!(lying.contains(id) || turned.contains(&id), "`{id}` is nowhere to be found");
        }
        for t in &turned {
            assert!(f.pages.contains_key(*t), "`{t}` isn't written");
        }
        for talk in ["father", "dowager", "ghost_bride"] {
            let s = std::fs::read_to_string(data_path(&format!("talk/{talk}.ron"))).unwrap();
            for id in s.split("Done(\"read:").skip(1).map(|r| r.split('"').next().unwrap()) {
                assert!(f.pages.contains_key(id), "{talk}: no page `{id}`");
            }
        }
    }

    /// None's too long to be held up on a small screen, and every picture of
    /// one's rows are of a length.
    #[test]
    fn pages_fit_a_screen() {
        for (id, d) in &file().pages {
            let letters: usize = d.text.iter().map(|t| t.len()).sum();
            assert!(letters <= 1150, "{id}: {letters} letters");
            assert!(!d.text.is_empty());
        }
        for on in [On::Paper, On::Card, On::Book, On::Wall] {
            let (rows, _) = picture(on);
            assert!(rows.iter().all(|r| r.len() == rows[0].len()), "{on:?}");
        }
    }
}
