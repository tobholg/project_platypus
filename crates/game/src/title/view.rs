//! The view is a projection of the navigation stack. Rebuild only on a
//! screen/value/size change. Focus moves independently, without relayout.
use super::*;
use bevy::asset::RenderAssetUsages;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use flow::{PAGE, Screen};

#[derive(Component)]
pub(super) struct Hit(pub Choice, pub i32);
#[derive(Component)]
pub(super) struct Ink(usize);
#[derive(Component)]
pub(super) struct Marker(usize);

const PAPER: Color = Color::srgb(0.95, 0.90, 0.78);
const ASH: Color = Color::srgb(0.78, 0.78, 0.78);
const GOLD: Color = Color::srgb(1., 0.81, 0.50);
const DIM: Color = Color::srgb(0.63, 0.65, 0.71);

// A tiny brass compass flanked by tapering rules, drawn on the same
// coarse grid as the terrain. Mirrored about its central pin.
fn ornament(marker: bool) -> Image {
    let r: i32 = if marker { 10 } else { 124 };
    let mut data = Vec::new();
    for j in -10i32..=10 {
        for i in -r..=r {
            let (x, y) = (i.abs(), j.abs());
            let opacity = match (x, y) {
                (0, 0..=3) | (0, 8..=10) | (1, 1) | (1..=3, 0) => 255,
                (10, 0) | (18, 0) | (19, 1) | (20, 0) | (118, 0) => 219,
                _ if 2 * x + y == 8 || x + 2 * y == 8 => 201,
                (12..=15, 0) | (23..=115, 0) => (229 - x) as u8,
                (23..=43, 2) => (240 - 5 * x) as u8,
                _ => 0,
            };
            data.extend([235, 187, 113, opacity]);
        }
    }
    Image::new(
        Extent3d {
            width: (2 * r + 1) as u32,
            height: 21,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

struct Type {
    font: Handle<Font>,
    scale: f32,
}
impl Type {
    fn text(&self, s: impl Into<String>, size: f32, color: Color) -> impl Bundle {
        (
            Text::new(s),
            TextFont {
                font: self.font.clone().into(),
                font_size: FontSize::Px(size * self.scale),
                ..default()
            },
            TextColor(color),
            TextShadow {
                offset: Vec2::new(1.5, 2.),
                color: Color::srgba(0., 0., 0., 0.85),
            },
        )
    }
}

fn pair(c: Choice, menu: &Menu, settings: &crate::settings::Settings) -> (&'static str, String) {
    use Choice::*;
    let text = match c {
        Continue => "Continue",
        NewGame => "New World",
        Worlds => "Worlds",
        Settings => "Settings",
        Dev => "Dev World",
        Arena => "Arena",
        Quit => "Quit",
        Back => "Back",
        Create => "Create World",
        Next(-1) => "Previous page",
        Next(_) => "Next page",
        Size => {
            return (
                "World size",
                match menu.draft.kind.as_str() {
                    "small" => "Small",
                    "medium" => "Medium",
                    _ => "Large",
                }
                .into(),
            );
        }
        Difficulty => {
            return (
                "Difficulty",
                menu.draft.difficulty.unwrap_or_default().name().into(),
            );
        }
        Reroll => return ("Reroll seed", menu.draft.seed.to_string()),
        Volume => return ("Volume", format!("{}%", settings.volume.min(10) * 10)),
        Motion => {
            return (
                "Camera drift",
                if settings.title_motion { "On" } else { "Off" }.into(),
            );
        }
        Developer | Slot(_) => "",
    };
    (text, String::new())
}
pub(super) fn draw(
    mut commands: Commands,
    mut menu: ResMut<Menu>,
    info: Res<GameInfo>,
    settings: Res<crate::settings::Settings>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    old: Query<Entity, With<Root>>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut pin: Local<Option<Handle<Image>>>,
    mut decor: Local<Option<Handle<Image>>>,
    mut last: Local<Vec2>,
) {
    let size = if crate::camera::offscreen() {
        Vec2::new(1512., 917.)
    } else {
        Vec2::new(window.width(), window.height())
    };
    if !menu.dirty && *last == size {
        return;
    }
    menu.dirty = false;
    *last = size;
    for e in &old {
        commands.entity(e).despawn();
    }
    let scale = (size.x / 1512.).min(size.y / 840.);
    let p = |x: f32| px(x * scale);
    let ty = Type {
        font: assets.load("fonts/EBGaramond.ttf"),
        scale,
    };
    let screen = menu.screen();
    let home = screen == Screen::Home;
    let name = match screen {
        Screen::Home => info.title.to_uppercase(),
        Screen::Create => "New World".into(),
        Screen::Worlds(_) => "Worlds".into(),
        Screen::Settings => "Settings".into(),
        Screen::Developer => "Developer".into(),
    };
    let shade = |a| Color::srgba(0.012, 0.017, 0.044, a);
    let root = commands
        .spawn((
            Root,
            GlobalZIndex(600),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            BackgroundGradient::from(LinearGradient::to_right(vec![
                ColorStop::auto(shade(0.99)),
                ColorStop::percent(shade(0.96), 30.),
                ColorStop::percent(shade(0.90), 41.),
                ColorStop::percent(shade(0.), 58.),
            ])),
        ))
        .id();
    let panel = commands
        .spawn((
            ChildOf(root),
            Node {
                position_type: PositionType::Absolute,
                left: px(size.x * 0.245 - 285. * scale),
                top: percent(if home { 24. } else { 12. }),
                width: p(570.),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(panel),
        ty.text(name, if home { 83. } else { 69. }, PAPER),
    ));
    commands.spawn((
        ChildOf(panel),
        ImageNode::new(
            decor
                .get_or_insert_with(|| images.add(ornament(false)))
                .clone(),
        ),
        Node {
            width: p(498.),
            height: p(42.),
            margin: UiRect {
                top: p(-5.),
                bottom: p(25.),
                ..default()
            },
            ..default()
        },
    ));
    if let Screen::Worlds(page) = screen {
        let msg = if menu.slots.is_empty() {
            "No worlds saved yet".into()
        } else {
            format!(
                "Most recent first     ·     {} / {}",
                page + 1,
                menu.slots.len().div_ceil(PAGE)
            )
        };
        commands.spawn((
            ChildOf(panel),
            ty.text(msg, 22., DIM),
            Node {
                margin: UiRect::bottom(p(14.)),
                ..default()
            },
        ));
    }
    for (i, c) in menu.choices().into_iter().enumerate() {
        let (label, value) = pair(c, &menu, &settings);
        let is_slot = matches!(c, Choice::Slot(_));
        let editable = matches!(
            c,
            Choice::Size | Choice::Difficulty | Choice::Volume | Choice::Motion
        );
        let wide = is_slot || !value.is_empty();
        let row = commands
            .spawn((
                ChildOf(panel),
                Node {
                    width: p(if wide { 530. } else { 290. }),
                    height: p(if is_slot { 79. } else { 57. }),
                    align_items: AlignItems::Center,
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(row),
            Marker(i),
            ImageNode::new(
                pin.get_or_insert_with(|| images.add(ornament(true)))
                    .clone(),
            ),
            Node {
                width: p(30.),
                height: p(30.),
                margin: UiRect::right(p(10.)),
                ..default()
            },
        ));
        let button = |w: f32| Node {
            width: p(w),
            height: percent(100),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        };
        if editable {
            let b = commands
                .spawn((ChildOf(row), Button, Hit(c, -1), button(46.)))
                .id();
            commands.spawn((ChildOf(b), ty.text("‹", 40., ASH), Ink(i)));
        }
        let b = commands
            .spawn((
                ChildOf(row),
                Button,
                Hit(c, 1),
                Node {
                    margin: if c == Choice::Reroll {
                        UiRect {
                            left: p(46.),
                            right: p(6.),
                            ..default()
                        }
                    } else {
                        default()
                    },
                    flex_grow: 1.,
                    height: percent(100),
                    align_items: if is_slot {
                        AlignItems::Start
                    } else {
                        AlignItems::Center
                    },
                    flex_direction: if is_slot {
                        FlexDirection::Column
                    } else {
                        FlexDirection::Row
                    },
                    justify_content: if wide && !is_slot {
                        JustifyContent::SpaceBetween
                    } else {
                        JustifyContent::Center
                    },
                    ..default()
                },
            ))
            .id();
        if let Choice::Slot(idx) = c {
            let slot = &menu.slots[idx];
            let dev = if slot.mode == Mode::Dev {
                "   ·   Dev"
            } else {
                ""
            };
            let desc = format!(
                "{}   ·   {}   ·   {}{}",
                slot.kind,
                slot.difficulty.name(),
                ago(slot.saved),
                dev
            );
            commands.spawn((
                ChildOf(b),
                ty.text(slot.name.chars().take(27).collect::<String>(), 32., ASH),
                Ink(i),
            ));
            commands.spawn((ChildOf(b), ty.text(desc, 22., DIM)));
        } else {
            commands.spawn((
                ChildOf(b),
                ty.text(label, if home { 39. } else { 34. }, ASH),
                Ink(i),
            ));
            if wide {
                commands.spawn((ChildOf(b), ty.text(value, 32., ASH), Ink(i)));
            }
        }
        if editable {
            let b = commands
                .spawn((ChildOf(row), Button, Hit(c, 1), button(46.)))
                .id();
            commands.spawn((ChildOf(b), ty.text("›", 40., ASH), Ink(i)));
        } else {
            commands.spawn((
                ChildOf(row),
                Node {
                    width: p(40.),
                    ..default()
                },
            ));
        }
        if c == Choice::Reroll {
            commands.spawn((
                ChildOf(panel),
                ty.text(menu.draft.difficulty.unwrap_or_default().about(), 23., DIM),
                Node {
                    margin: UiRect::vertical(p(21.)),
                    ..default()
                },
            ));
        }
        if c == Choice::Continue {
            let s = menu.recent().unwrap();
            commands.spawn((
                ChildOf(panel),
                ty.text(format!("{}   ·   {}", s.name, ago(s.saved)), 20., DIM),
                Node {
                    margin: UiRect {
                        top: p(-6.),
                        bottom: p(9.),
                        ..default()
                    },
                    ..default()
                },
            ));
        }
    }
    let hint = if home {
        "F2    Developer"
    } else {
        "Esc    Back"
    };
    commands.spawn((
        ChildOf(root),
        ty.text(hint, 20., DIM),
        Node {
            position_type: PositionType::Absolute,
            left: percent(4.),
            bottom: percent(4.),
            ..default()
        },
    ));
}

pub(super) fn look(
    menu: Res<Menu>,
    mut text: Query<(&Ink, &mut TextColor)>,
    mut pins: Query<(&Marker, &mut Visibility)>,
) {
    for (Ink(i), mut color) in &mut text {
        let c = if *i == menu.focus() { GOLD } else { ASH };
        if color.0 != c {
            color.0 = c;
        }
    }
    for (Marker(i), mut v) in &mut pins {
        let target = if *i == menu.focus() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *v != target {
            *v = target;
        }
    }
}
