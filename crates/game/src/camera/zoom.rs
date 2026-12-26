//! How close the view is. The default goes by the window: its height
//! (`auto`), so a big one's a step closer and still sees more. The keys
//! that type `+` and `-` step through `LEVELS` from there, and how many
//! steps off the default is kept (`Settings::zoom`): a step closer stays a
//! step closer in any window. Each press shows the levels a moment
//! (`gauge`): the furthest out to the closest in, the one it's at, a dot
//! under the default.

use bevy::input::keyboard::Key;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::{MainCamera, Zoom};
use crate::settings::Settings;
use crate::world::ChunkLoader;

/// Screen pixels per cell, furthest out to closest in. (On a screen with
/// two pixels to the window's one, the halves are whole; on one without, a
/// cell's one or the other of two sizes, always the same one: what moves
/// is drawn on whole pixels, `creatures::interpolate`.)
pub const LEVELS: [f32; 10] = [1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 5.0, 6.0, 8.0];
/// A window this high (a 14-inch laptop's) is at `AT` pixels a cell; one
/// four times as high at twice that: half of what it has more goes to
/// size, half to seeing further.
const HEIGHT: f32 = 917.0;
const AT: f32 = 2.0;
/// From one level to the next (seconds).
const GLIDE: f32 = 0.12;

/// The default level for a window this high.
pub fn auto(height: f32) -> usize {
    let want = AT * (height / HEIGHT).max(0.01).sqrt();
    let off = |i: &usize| (LEVELS[*i] - want).abs();
    (0..LEVELS.len()).min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(2)
}

/// The level this many steps off the default.
fn stepped(height: f32, steps: i8) -> usize {
    (auto(height) as i32 + steps as i32).clamp(0, LEVELS.len() as i32 - 1) as usize
}

/// The level it's at (`LEVELS`), the default; and which one was asked for
/// (the settings' row).
#[derive(Resource)]
pub struct Level {
    pub at: usize,
    pub default: usize,
    /// `PLATYPUS_ZOOM=6`: from there, whatever the window and the settings
    /// say (screenshots, detail work).
    fixed: Option<usize>,
    /// On its way from this scale, this far (0..1).
    from: Option<(f32, f32)>,
}

impl Default for Level {
    fn default() -> Self {
        let fixed = std::env::var("PLATYPUS_ZOOM").ok().and_then(|z| z.parse::<f32>().ok()).and_then(|z| LEVELS.iter().position(|l| *l == z));
        let at = fixed.unwrap_or(2);
        Level { at, default: at, fixed, from: None }
    }
}

impl Level {
    pub fn start(&self) -> f32 {
        LEVELS[self.at]
    }
}

/// Go to a level, or back to the default (`None`).
#[derive(Message, Clone, Copy, Debug)]
pub struct ZoomTo(pub Option<usize>);

/// + or − pressed (even at the end of the scale: `by` 0 levels then).
#[derive(Message, Clone, Copy, Debug)]
struct Pressed {
    way: i32,
    moved: bool,
}

pub fn install(app: &mut App) {
    let level = Level::default();
    app.insert_resource(Zoom(level.start()))
        .insert_resource(level)
        .add_message::<ZoomTo>()
        .add_message::<Pressed>()
        .add_systems(Startup, gauge)
        .add_systems(Update, ((keys, to).chain().before(super::fly), show));
}

/// The view's height (the window's; with none, the picture's).
fn height(window: &Window) -> f32 {
    if super::offscreen() { HEIGHT } else { window.height() }
}

fn keys(
    chars: Res<ButtonInput<Key>>,
    keys: Res<ButtonInput<KeyCode>>,
    taken: Res<crate::dev::KeyboardTaken>,
    title: Res<crate::title::Title>,
    level: Res<Level>,
    mut go: MessageWriter<ZoomTo>,
    mut pressed: MessageWriter<Pressed>,
) {
    if title.up || taken.0 {
        return;
    }
    // What the key types, not where it is: + is Shift+= on a US keyboard and
    // beside 0 on a Norwegian one.
    let typed = |c: &str| chars.just_pressed(Key::Character(c.into()));
    let way = (typed("+") || typed("=") || keys.just_pressed(KeyCode::NumpadAdd)) as i32 - (typed("-") || keys.just_pressed(KeyCode::NumpadSubtract)) as i32;
    if way == 0 {
        return;
    }
    let next = level.at as i32 + way;
    let moved = (0..LEVELS.len() as i32).contains(&next);
    if moved {
        go.write(ZoomTo(Some(next as usize)));
    }
    pressed.write(Pressed { way, moved });
}

/// Where it should be, and on its way there.
fn to(
    time: Res<Time<Real>>,
    window: Single<&Window, With<PrimaryWindow>>,
    title: Res<crate::title::Title>,
    mut asked: MessageReader<ZoomTo>,
    mut level: ResMut<Level>,
    mut settings: ResMut<Settings>,
    mut zoom: ResMut<Zoom>,
) {
    let default = auto(height(&window));
    let was = level.drawn();
    let mut glide = false;
    for ZoomTo(want) in asked.read() {
        glide = true;
        if level.fixed.is_some() {
            level.fixed = Some(want.unwrap_or(default));
        } else {
            let steps = want.map_or(0, |w| w as i32 - default as i32) as i8;
            if settings.zoom != steps {
                settings.zoom = steps;
            }
        }
    }
    // (The title's own, while it's up.)
    if title.up {
        return;
    }
    let at = level.fixed.unwrap_or_else(|| stepped(height(&window), settings.zoom));
    if (level.at, level.default) != (at, default) {
        // (The window resized, or the game just started: straight there.)
        level.from = (glide && level.at != at).then_some((was, 0.0));
        (level.at, level.default) = (at, default);
    }
    if let Some((from, done)) = level.from {
        let done = done + time.delta_secs() / GLIDE;
        level.from = (done < 1.0).then_some((from, done));
    }
    // (On the way, what's loaded, lit and drawn on is the wider of the two:
    // set once, not every frame of it.)
    let to = LEVELS[at];
    let want = level.from.map_or(to, |(from, _)| if from < to { LEVELS.iter().copied().filter(|l| *l <= from + 1e-3).fold(LEVELS[0], f32::max) } else { to });
    if zoom.0 != want {
        zoom.0 = want;
    }
}

impl Level {
    /// The scale it's drawn at this frame.
    fn drawn(&self) -> f32 {
        let to = LEVELS[self.at];
        self.from.map_or(to, |(from, k)| from * (to / from).powf(k * k * (3.0 - 2.0 * k)))
    }
}

pub(crate) fn apply_zoom(
    zoom: Res<Zoom>,
    level: Res<Level>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut cam: Single<(&mut Projection, &mut ChunkLoader), With<MainCamera>>,
) {
    let (projection, loader) = &mut *cam;
    if let Projection::Orthographic(o) = &mut **projection {
        o.scale = 1.0 / if level.from.is_some() { level.drawn() } else { zoom.0 };
    }
    loader.half_extent = Vec2::new(window.width(), window.height()) / (2.0 * zoom.0);
}

/// Shown this long after a press, then gone over `FADE` (seconds).
const STAY: f32 = 1.1;
const FADE: f32 = 0.35;
/// Pressed past the end, it gives this much that way (pixels).
const GIVE: f32 = 7.0;

const GOLD: Color = Color::srgb(0.98, 0.86, 0.55);
const PALE: Color = Color::srgb(0.93, 0.91, 0.86);

#[derive(Component)]
struct Gauge;

#[derive(Component, Clone, Copy)]
enum Mark {
    Back,
    End,
    Notch(usize),
    Default(usize),
}

fn gauge(mut commands: Commands) {
    commands
        .spawn((
            Name::new("Zoom gauge"),
            Gauge,
            Visibility::Hidden,
            GlobalZIndex(60),
            Node { position_type: PositionType::Absolute, bottom: percent(20), width: percent(100), justify_content: JustifyContent::Center, ..default() },
        ))
        .with_children(|p| {
            p.spawn((
                Mark::Back,
                Node { align_items: AlignItems::Center, column_gap: px(12), padding: UiRect::axes(px(16), px(7)), border_radius: BorderRadius::all(px(6)), ..default() },
                BackgroundColor(Color::NONE),
            ))
            .with_children(|p| {
                let end = |p: &mut ChildSpawnerCommands, s: &str| {
                    p.spawn((Mark::End, Text::new(s), TextFont { font_size: FontSize::Px(20.0), ..default() }, TextColor(Color::NONE)));
                };
                end(p, "-");
                p.spawn(Node { align_items: AlignItems::Center, column_gap: px(3), ..default() }).with_children(|p| {
                    for i in 0..LEVELS.len() {
                        // (Each in a box as high as the tallest: the row
                        // stays put as they grow and shrink.)
                        p.spawn(Node { width: px(11), height: px(32), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, justify_content: JustifyContent::Center, ..default() }).with_children(|p| {
                            p.spawn((Mark::Notch(i), Node { border_radius: BorderRadius::all(px(1.5)), ..default() }, BackgroundColor(Color::NONE)));
                            p.spawn((Mark::Default(i), Node { position_type: PositionType::Absolute, bottom: px(0), width: px(3), height: px(3), border_radius: BorderRadius::all(px(1.5)), ..default() }, BackgroundColor(Color::NONE)));
                        });
                    }
                });
                end(p, "+");
            });
        });
}

/// Up when + or − is pressed, then fading.
#[allow(clippy::type_complexity)]
fn show(
    time: Res<Time<Real>>,
    level: Res<Level>,
    mut pressed: MessageReader<Pressed>,
    mut root: Single<(&mut Visibility, &mut Node), With<Gauge>>,
    mut marks: Query<(&Mark, Option<&mut Node>, Option<&mut BackgroundColor>, Option<&mut TextColor>), Without<Gauge>>,
    mut left: Local<f32>,
    mut give: Local<f32>,
) {
    let dt = time.delta_secs();
    let up = *left > 0.0;
    *left -= dt;
    *give *= (-dt / 0.06).exp();
    for p in pressed.read() {
        *left = STAY + FADE;
        if !p.moved {
            *give = GIVE * p.way as f32;
        }
    }
    let (seen, node) = &mut *root;
    if *left <= 0.0 {
        if up {
            **seen = Visibility::Hidden;
        }
        return;
    }
    **seen = Visibility::Visible;
    node.left = px(*give);
    let a = (*left / FADE).clamp(0.0, 1.0);
    for (mark, node, back, text) in &mut marks {
        let c = match *mark {
            Mark::Back => Color::srgba(0.04, 0.04, 0.07, 0.62 * a),
            Mark::End => PALE.with_alpha(0.85 * a),
            Mark::Notch(i) if i == level.at => GOLD.with_alpha(a),
            Mark::Notch(i) => PALE.with_alpha(if i < level.at { 0.7 } else { 0.32 } * a),
            Mark::Default(i) => PALE.with_alpha(if i == level.default { 0.9 * a } else { 0.0 }),
        };
        if let (Mark::Notch(i), Some(mut n)) = (*mark, node) {
            let (w, h) = if i == level.at { (5.0, 20.0) } else { (3.0, 10.0) };
            (n.width, n.height) = (px(w), px(h));
        }
        // (Text has a back of its own: left clear.)
        if let Some(mut b) = back.filter(|_| !matches!(mark, Mark::End)) {
            b.0 = c;
        }
        if let Some(mut t) = text {
            t.0 = c;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bigger_window_starts_closer_and_still_sees_more() {
        let at = |h: f32| LEVELS[auto(h)];
        // A 14-inch laptop, whole or in a window; an ordinary screen; a
        // 1440-high one, less its bars or not; a big one with no scaling.
        for (h, want) in [(917.0, 2.0), (860.0, 2.0), (982.0, 2.0), (1080.0, 2.0), (1370.0, 2.5), (1440.0, 2.5), (2160.0, 3.0)] {
            assert_eq!(at(h), want, "a window {h} high");
        }
        assert!(1440.0 / at(1440.0) > 917.0 / at(917.0));
    }

    #[test]
    fn a_step_closer_stays_a_step_closer_and_ends_at_the_ends() {
        assert_eq!(LEVELS[stepped(917.0, 1)], 2.5);
        assert_eq!(LEVELS[stepped(1440.0, 1)], 3.0);
        assert_eq!(stepped(1440.0, 100), LEVELS.len() - 1);
        assert_eq!(stepped(1440.0, -100), 0);
    }
}
