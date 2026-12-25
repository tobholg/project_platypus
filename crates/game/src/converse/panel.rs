//! The conversation's column: down the right of the screen, what's been
//! said running up it, the newest at its foot, and under that what you can
//! say, numbered. The speaker's painting stands at its left, over the
//! world; the world's eased over to the left of that, so you see who
//! you're talking to.
//!
//! What's said comes in a letter at a time, faster than it's read, and what
//! you can say after it.
//!
//! Space, Enter or a click: the rest of it at once; then, on. A number, or a click on it: that. Up and
//! down and Enter do too. The wheel looks back up it.

use bevy::input::InputSystems;
use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::prelude::*;
use bevy::ui::UiSystems;
use bevy::window::PrimaryWindow;

use super::{Converse, Entry, Known, Press, Waits};
use crate::creatures::player::LocalPlayer;
use crate::dev::KeyboardTaken;
use crate::progress::Progress;

pub(super) fn install(app: &mut App) {
    app.init_resource::<Panel>()
        .add_systems(PreUpdate, capture.after(InputSystems).before(crate::pause::key))
        // (What else has the keyboard says so afresh each frame.)
        .add_systems(PreUpdate, hold.after(crate::editor::capture).after(crate::pause::key).before(crate::creatures::player::sample_keys))
        .add_systems(PreUpdate, clicks.after(UiSystems::Focus).before(crate::hands::sample_input))
        .add_systems(PostUpdate, hush.before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate))
        .add_systems(Update, (raise, write, look, aside).chain().after(super::unhurt));
}

/// How wide the column is (of the screen, and at least this many pixels),
/// and its painting (of the screen's height; two wide to three high).
const COLUMN: (f32, f32) = (0.335, 400.0);
const PAINTING: f32 = 0.84;
/// How far the painting reaches over the column (of its own width).
const LAPS: f32 = 0.1;
/// Coming up, going (s).
const COMES: f32 = 0.7;
const GOES: f32 = 0.45;
/// Letters a second (it's read at some 25), how long each takes to come up
/// (s), and the breath after a comma and after a sentence (s).
const LETTERS: f32 = 77.0;
const LETTER_UP: f32 = 0.105;
const BREATHS: (f32, f32) = (0.038, 0.098);

/// When each letter of `says` begins to come in, and when the last is in (s).
fn letters(says: &str) -> (Vec<f32>, f32) {
    let mut t = 0.0;
    let mut out = Vec::with_capacity(says.len());
    let mut it = says.chars().peekable();
    while let Some(c) = it.next() {
        out.push(t);
        t += 1.0 / LETTERS;
        // (Not inside a word, nor after the last.)
        if it.peek().is_some_and(|n| n.is_whitespace()) {
            t += match c {
                '.' | '?' | '!' => BREATHS.1,
                ',' | ';' | ':' => BREATHS.0,
                _ => 0.0,
            };
        }
    }
    (out, t)
}

const INK: Color = Color::srgb(0.028, 0.024, 0.036);
const PAPER: Color = Color::srgb(0.86, 0.83, 0.77);
/// What's told, and by nobody: in italics, set in, and quieter.
const TOLD: Color = Color::srgb(0.64, 0.66, 0.70);
const YOU: Color = Color::srgb(0.93, 0.89, 0.80);
const ASK: Color = Color::srgb(0.86, 0.40, 0.25);
const ASK_ON: Color = Color::srgb(1.0, 0.74, 0.50);
const EDGE: Color = Color::srgb(0.55, 0.45, 0.29);
const GAINED: Color = Color::srgb(0.86, 0.74, 0.42);

#[derive(Resource, Default)]
pub(crate) struct Panel {
    /// How far up it is (0..1).
    up: f32,
    /// Which of what you can say is picked out (the keys').
    on: usize,
    /// How far back up it you've looked (pixels).
    back: f32,
    /// How long since the last was set down (s); when it's all in.
    age: f32,
    typed: f32,
    /// What's drawn: how many lines, whose painting.
    drawn: Option<(usize, Waits)>,
    face: Option<String>,
    /// How far that painting's come in (0..1).
    seen: f32,
    asks: usize,
}

impl Panel {
    /// It hears a press: not till it's up (whoever was fighting may be
    /// pressing still), nor twice for one.
    fn ready(&self) -> bool {
        self.up > 0.95 && self.age > 0.12
    }

    /// Still coming in (or up)?
    pub(crate) fn typing(&self) -> bool {
        !self.ready() || self.age < self.typed
    }

    /// A press while it's still coming in: the rest of it, at once.
    fn hurry(&mut self) -> bool {
        let still = self.age < self.typed;
        self.age = self.age.max(self.typed);
        still
    }
}

#[derive(Component)]
struct Root;
#[derive(Component)]
struct Column;
#[derive(Component)]
struct Log;
#[derive(Component)]
struct Painting;
/// Set down this turn: it comes in, this long after the first of them.
#[derive(Component)]
struct Fresh(f32);
/// A letter, and when it comes in.
#[derive(Component)]
struct Letter(f32);
/// Something to press; which it is, of what can be said.
#[derive(Component, Clone, Copy)]
struct Button(Press, usize);

/// While you talk the keyboard's for that.
pub(crate) fn capture(c: Res<Converse>, mut p: ResMut<Panel>, mut keys: ResMut<ButtonInput<KeyCode>>, mut scroll: ResMut<AccumulatedMouseScroll>, mut press: MessageWriter<Press>) {
    use KeyCode::*;
    let Some(o) = &c.open else { return };
    const NUMBERS: [[KeyCode; 2]; 9] = [[Digit1, Numpad1], [Digit2, Numpad2], [Digit3, Numpad3], [Digit4, Numpad4], [Digit5, Numpad5], [Digit6, Numpad6], [Digit7, Numpad7], [Digit8, Numpad8], [Digit9, Numpad9]];
    let go = keys.any_just_pressed([Space, Enter, NumpadEnter, KeyE]);
    if p.ready() {
        let any = go || NUMBERS.iter().any(|k| keys.any_just_pressed(*k));
        if any && p.hurry() {
            // (That's all this press does.)
        } else if o.waits == Waits::You {
            let n = p.asks.max(1);
            if keys.any_just_pressed([ArrowDown, KeyS]) {
                p.on = (p.on + 1) % n;
            }
            if keys.any_just_pressed([ArrowUp, KeyW]) {
                p.on = (p.on + n - 1) % n;
            }
            if let Some(i) = NUMBERS.iter().position(|k| keys.any_just_pressed(*k)).filter(|i| *i < p.asks) {
                press.write(Press::Say(i));
            } else if keys.any_just_pressed([Enter, NumpadEnter, KeyE]) {
                press.write(Press::Say(p.on));
            }
        } else if go {
            press.write(Press::On);
        }
        if keys.just_pressed(Escape) {
            press.write(Press::Leave);
        }
    }
    p.back = (p.back
        + match scroll.unit {
            bevy::input::mouse::MouseScrollUnit::Line => scroll.delta.y * 28.0,
            bevy::input::mouse::MouseScrollUnit::Pixel => scroll.delta.y,
        })
    .max(0.0);
    scroll.delta = Vec2::ZERO;
    keys.reset_all();
}

fn hold(c: Res<Converse>, mut taken: ResMut<KeyboardTaken>) {
    taken.0 |= c.talking();
}

/// A click: on what's under it; anywhere, with nothing to say: on.
fn clicks(c: Res<Converse>, mut p: ResMut<Panel>, mut mouse: ResMut<ButtonInput<MouseButton>>, buttons: Query<(&Interaction, &Button)>, mut press: MessageWriter<Press>) {
    let Some(o) = &c.open else { return };
    if mouse.just_pressed(MouseButton::Left) && p.ready() {
        if p.hurry() {
            // (That's all this click does.)
        } else if let Some((_, b)) = buttons.iter().find(|(i, _)| **i != Interaction::None) {
            press.write(b.0);
        } else if o.waits != Waits::You {
            press.write(Press::On);
        }
    }
    mouse.reset_all();
}

/// The column, up while you talk.
#[allow(clippy::type_complexity)]
fn raise(
    mut commands: Commands,
    time: Res<Time>,
    c: Res<Converse>,
    assets: Res<AssetServer>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut p: ResMut<Panel>,
    root: Query<Entity, With<Root>>,
    mut column: Query<(&mut Node, &mut BackgroundColor, &mut BorderColor), (With<Column>, Without<Painting>)>,
    mut painting: Query<(&mut Node, &mut ImageNode), With<Painting>>,
) {
    let dt = time.delta_secs().min(0.05);
    let was = p.up;
    p.up = if c.talking() { (p.up + dt / COMES).min(1.0) } else { (p.up - dt / GOES).max(0.0) };
    // (Nothing's said till it's nearly up.)
    if p.up > 0.7 || !c.talking() {
        p.age += dt;
    }
    if p.up == 0.0 {
        if was > 0.0 {
            for e in &root {
                commands.entity(e).despawn();
            }
            *p = Panel::default();
        }
        return;
    }
    let (w, h) = (window.width(), window.height());
    let wide = (w * COLUMN.0).max(COLUMN.1);
    let tall = h * PAINTING;
    if root.is_empty() {
        p.age = 0.0;
        commands.spawn((Root, Name::new("Conversation"), GlobalZIndex(40), Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), overflow: Overflow::clip(), ..default() })).with_children(|r| {
            r.spawn((
                Column,
                Interaction::None,
                Node { position_type: PositionType::Absolute, top: px(0), bottom: px(0), width: px(wide), right: px(-wide), border: UiRect::left(px(1.5)), overflow: Overflow::clip(), ..default() },
                BackgroundColor(INK.with_alpha(0.0)),
                BorderColor::all(Color::NONE),
            ))
            .with_child((Log, Node { position_type: PositionType::Absolute, left: px(0), right: px(0), bottom: px(0), flex_direction: FlexDirection::Column, row_gap: px(11), padding: UiRect { left: px(wide * 0.1), right: px(wide * 0.085), top: px(h * 0.2), bottom: px(h * 0.07) }, ..default() }));
            r.spawn((Painting, ImageNode { color: Color::NONE, ..default() }, Node { position_type: PositionType::Absolute, bottom: px(0), height: px(tall), width: px(tall * 2.0 / 3.0), ..default() }));
        });
        return;
    }
    let k = p.up * p.up * (3.0 - 2.0 * p.up);
    for (mut n, mut bg, mut edge) in &mut column {
        n.width = px(wide);
        n.right = px(-wide * 0.35 * (1.0 - k));
        bg.0 = INK.with_alpha(0.97 * k);
        *edge = BorderColor::all(EDGE.with_alpha(0.55 * k));
    }
    let face = c.open.as_ref().and_then(|o| o.face.clone());
    let new = face.is_some() && face != p.face;
    if new {
        p.face = face;
        p.seen = 0.0;
    }
    p.seen = (p.seen + dt / COMES).min(1.0);
    for (mut n, mut image) in &mut painting {
        if new && let Some(f) = &p.face {
            image.image = assets.load(format!("portraits/{f}.png"));
        }
        // (It comes in after the column does, from under it; and breathes:
        // a candle's light on it.)
        let k = ((p.up - 0.3) / 0.7).clamp(0.0, 1.0).min(p.seen);
        let k = k * k * (3.0 - 2.0 * k);
        let t = time.elapsed_secs();
        let lit = 0.94 + 0.035 * (t * 1.1).sin() + 0.025 * (t * 2.7 + 1.0).sin() * (t * 0.7).sin();
        image.color = Color::srgba(lit, lit * 0.99, lit * 0.98, if p.face.is_some() { k } else { 0.0 });
        n.height = px(tall);
        n.width = px(tall * 2.0 / 3.0);
        n.right = px(wide - tall * 2.0 / 3.0 * LAPS - 60.0 * (1.0 - k));
        n.bottom = px(-6.0 + 3.0 * (t * 0.45).sin());
    }
}

/// How it was, before it was put out of the way.
#[derive(Component)]
struct Hushed(Visibility);

/// The hearts, the hotbar and the rest of what's laid over the world are put
/// out of the way while you talk.
#[allow(clippy::type_complexity)]
fn hush(mut commands: Commands, p: Res<Panel>, mut ui: Query<(Entity, &mut Visibility, Option<&GlobalZIndex>, Option<&Hushed>), (With<Node>, Without<ChildOf>, Without<Root>)>) {
    for (e, mut v, z, was) in &mut ui {
        if p.up > 0.25 {
            if z.is_none_or(|z| z.0 < 30) && *v != Visibility::Hidden {
                if was.is_none() {
                    commands.entity(e).insert(Hushed(*v));
                }
                *v = Visibility::Hidden;
            }
        } else if let Some(h) = was {
            *v = h.0;
            commands.entity(e).remove::<Hushed>();
        }
    }
}

/// What's been said, and what you can say, set down afresh when it changes.
fn write(
    mut commands: Commands,
    assets: Res<AssetServer>,
    c: Res<Converse>,
    mut p: ResMut<Panel>,
    window: Single<&Window, With<PrimaryWindow>>,
    player: Query<&Progress, With<LocalPlayer>>,
    log: Query<Entity, With<Log>>,
) {
    let (Some(o), Ok(log), Ok(progress)) = (&c.open, log.single(), player.single()) else { return };
    if p.drawn == Some((o.log.len(), o.waits)) {
        return;
    }
    p.drawn = Some((o.log.len(), o.waits));
    (p.age, p.back, p.on) = (0.0, 0.0, 0);
    let size = (window.height() / 720.0).clamp(0.85, 1.9) * 18.5;
    let font = |size: f32| TextFont { font: assets.load::<Font>("fonts/EBGaramond.ttf").into(), font_size: FontSize::Px(size), ..default() };
    let known = Known { is: &o.is, done: &progress.done };
    let asks: Vec<String> = if o.waits == Waits::You { o.talk.asks(known).map(|(_, a)| a.say.clone()).collect() } else { Vec::new() };
    p.asks = asks.len();
    p.typed = 0.0;
    commands.entity(log).despawn_children().with_children(|col| {
        // (No further back than anyone looks.)
        const KEPT: usize = 60;
        let from = o.log.len().saturating_sub(KEPT);
        for (i, e) in o.log.iter().enumerate().skip(from) {
            let fresh = i + o.fresh >= o.log.len();
            let dim = if fresh { 1.0 } else { 0.56 };
            let from = p.typed;
            // (Your own words, and what you're given: at once.)
            let slow = fresh && matches!(e, Entry::Said { .. });
            let mut typed = from;
            let mut said = |name: String, color: Color, words: String, ink: Color, face: TextFont, node: Node| {
                let mut line = col.spawn((Text::new(name), face.clone(), TextColor(color.with_alpha(dim)), node));
                if fresh {
                    line.insert(Fresh(from));
                }
                if !slow {
                    line.with_child((TextSpan::new(words), face, TextColor(ink.with_alpha(dim))));
                    typed = from + if fresh { 0.16 } else { 0.0 };
                    return;
                }
                // (All laid out from the first, so nothing moves as it comes.)
                let (at, over) = letters(&words);
                line.with_children(|l| {
                    for (c, t) in words.chars().zip(at) {
                        l.spawn((Letter(from + t), TextSpan::new(c), face.clone(), TextColor(ink.with_alpha(0.0))));
                    }
                });
                typed = from + over;
            };
            match e {
                Entry::Said { who, says } if who.is_empty() => {
                    let slant = TextFont { font: assets.load::<Font>("fonts/EBGaramond-Italic.ttf").into(), ..font(size) };
                    said(String::new(), TOLD, says.clone(), TOLD, slant, Node { margin: UiRect { left: px(size * 1.2), top: px(size * 0.2), bottom: px(size * 0.2), ..default() }, ..default() });
                }
                Entry::Said { who, says } => {
                    let (name, color) = o.talk.who(who).map_or((who.clone(), PAPER), |w| (w.name.to_uppercase(), Color::srgb_u8(w.color.0, w.color.1, w.color.2)));
                    said(name, color, format!(" \u{2014} {says}"), PAPER, font(size), Node::default());
                }
                Entry::You(says) => said("YOU".into(), ASK, format!(" \u{2014} {says}"), YOU, font(size), Node::default()),
                Entry::Gained(what) => said("Given to you: ".into(), GAINED, what.clone(), GAINED, font(size), Node::default()),
            }
            p.typed = typed;
        }
        let after = p.typed + 0.1;
        let gap = Node { margin: UiRect::top(px(size * 0.55)), ..default() };
        match o.waits {
            Waits::You => {
                col.spawn(Node { flex_direction: FlexDirection::Column, row_gap: px(size * 0.32), margin: UiRect::top(px(size * 0.7)), ..default() }).with_children(|list| {
                    for (i, a) in asks.iter().enumerate() {
                        list.spawn((Button(Press::Say(i), i), Interaction::None, Fresh(after + 0.06 * i as f32), Text::new(format!("{}. {a}", i + 1)), font(size), TextColor(ASK)));
                    }
                });
            }
            w => {
                let words = if w == Waits::Next { "Continue \u{BB}" } else { "Leave \u{BB}" };
                col.spawn((gap, Button(Press::On, 0), Interaction::None, Fresh(after), Text::new(words), font(size), TextColor(ASK)));
            }
        }
    });
}

/// What's new coming in; what's under the pointer, or picked, brighter; how
/// far back it's been looked.
#[allow(clippy::type_complexity)]
fn look(
    mut p: ResMut<Panel>,
    c: Res<Converse>,
    mut lines: Query<(&Fresh, Option<(&Interaction, &Button)>, &mut TextColor, Option<&Children>), Without<TextSpan>>,
    mut spans: Query<(&mut TextColor, Option<&Letter>), With<TextSpan>>,
    others: Query<&Interaction, With<Button>>,
    mut log: Query<(&mut Node, &ComputedNode), With<Log>>,
    column: Query<&ComputedNode, With<Column>>,
) {
    let gone = if c.talking() { 1.0 } else { p.up };
    let pointed = others.iter().any(|i| *i != Interaction::None);
    for (f, button, mut color, children) in &mut lines {
        let a = ((p.age - f.0) / 0.28).clamp(0.0, 1.0) * gone;
        if let Some((i, b)) = button {
            let on = *i != Interaction::None || (!pointed && b.1 == p.on);
            color.0 = if on { ASK_ON } else { ASK };
        }
        color.0.set_alpha(a);
        for s in children.into_iter().flat_map(|c| c.iter()) {
            if let Ok((mut c, letter)) = spans.get_mut(s) {
                let a = letter.map_or(a, |l| ((p.age - l.0) / LETTER_UP).clamp(0.0, 1.0) * gone);
                if c.0.alpha() != a {
                    c.0.set_alpha(a);
                }
            }
        }
    }
    if let (Ok((mut n, size)), Ok(col)) = (log.single_mut(), column.single()) {
        let over = (size.size().y - col.size().y).max(0.0) * size.inverse_scale_factor();
        p.back = p.back.min(over);
        let to = px(-p.back);
        if n.bottom != to {
            n.bottom = to;
        }
    }
}

/// The world, eased over to where it can be seen.
fn aside(p: Res<Panel>, zoom: Res<crate::camera::Zoom>, window: Single<&Window, With<PrimaryWindow>>, mut aside: ResMut<crate::camera::Aside>) {
    let k = p.up * p.up * (3.0 - 2.0 * p.up);
    let (w, h) = (window.width(), window.height());
    let clear = w - (w * COLUMN.0).max(COLUMN.1) - h * PAINTING * 2.0 / 3.0 * (1.0 - LAPS);
    // (Mid-way across what's left clear, and a little of the painting's
    // edge.)
    let to = Vec2::new((w * 0.5 - (clear * 0.5 + 24.0)) / zoom.0, 0.0) * k;
    if aside.0 != to {
        aside.0 = to;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whats_said_comes_in_faster_than_its_read_and_not_all_at_once() {
        let says = "I'd like to tell you it wasn't me. But it was my dress, and they were my hands.";
        let (at, over) = letters(says);
        assert_eq!(at.len(), says.chars().count());
        assert!(at.is_sorted() && over > *at.last().unwrap());
        let pace = at.len() as f32 / over;
        assert!((55.0..85.0).contains(&pace), "{pace:.0} letters a second");
        assert_eq!(letters("").1, 0.0);
    }

    #[test]
    fn a_press_while_its_coming_in_only_brings_the_rest() {
        let mut p = Panel { age: 0.5, typed: 2.0, ..default() };
        assert!(p.hurry());
        assert!(!p.hurry() && p.age == 2.0);
    }
}
