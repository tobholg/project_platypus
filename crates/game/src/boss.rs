//! Bosses: a creature whose file names it one (`boss:` in
//! assets/data/creatures/) gets a long bar with its name at the foot of
//! the screen while it's fought.
//!
//! It's met when you're near and it can see you, or you strike it
//! (`Boss::fighting`: its own code may wait for that to wake). Its bar
//! fills as it comes up; a blow takes the red off at once, and a pale
//! stretch behind it shows what the last few took, then drains. Get away
//! from it for a while, or die, and it's as it was: whole, waiting. Kill
//! it, and it says so.

use bevy::prelude::*;
use serde::Deserialize;

use crate::creatures::body::animation::Animator;
use crate::creatures::player::LocalPlayer;
use crate::creatures::{Died, Health, Kinematics};
use crate::world::{SimWorld, TICK_HZ, TickSet};

/// What a creature's file says of it as a boss.
#[derive(Clone, Debug, Deserialize)]
pub struct BossDef {
    /// Its name, over its bar.
    pub title: String,
    /// What's said when it's dead.
    pub felled: String,
    /// It's met this near (cells), if nothing's between.
    #[serde(default = "met_at")]
    pub reach: f32,
}

fn met_at() -> f32 {
    230.0
}

/// A boss, as it stands with you.
#[derive(Component, Default, Debug)]
pub struct Boss {
    pub fighting: bool,
    /// It's done with fighting (set free): not met again.
    pub laid: bool,
    /// How long you've been away from it.
    away: f32,
}

pub struct BossPlugin;

impl Plugin for BossPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Banner>().add_systems(FixedUpdate, (crown, meet).chain().in_set(TickSet::Intent).before(crate::creatures::custom::CustomSet::Think))
            .add_systems(Update, (bars, felled, fade));
    }
}

const DT: f32 = (1.0 / TICK_HZ) as f32;
/// Further than its reach by this much (times), for this long (s): it's let
/// you go.
const LEFT: (f32, f32) = (2.6, 6.0);

fn crown(mut commands: Commands, new: Query<(Entity, &Animator), Added<Animator>>) {
    for (e, anim) in &new {
        if anim.def.boss.is_some() {
            commands.entity(e).insert(Boss::default());
        }
    }
}

/// Whether it's met, by how far off you are (and whether it sees you),
/// whether it's hurt, how long you've been away.
fn still_on(fighting: bool, dist: f32, reach: f32, seen: bool, hurt: bool, away: f32) -> bool {
    if fighting { away < LEFT.1 } else { (dist < reach && seen) || (hurt && dist < reach * LEFT.0) }
}

fn meet(sim: Res<SimWorld>, dying: Res<crate::death::Dying>, player: Query<&Kinematics, With<LocalPlayer>>, mut bosses: Query<(&mut Boss, &Animator, &Kinematics, &mut Health)>) {
    let me = player.single().ok().map(|k| k.body.pos).filter(|_| dying.0.is_none());
    for (mut b, anim, k, mut h) in &mut bosses {
        let Some(def) = anim.def.boss.as_ref() else { continue };
        if b.laid {
            b.fighting = false;
            continue;
        }
        let dist = me.map_or(f32::INFINITY, |p| p.distance(k.body.pos));
        b.away = if dist > def.reach * LEFT.0 { b.away + DT } else { 0.0 };
        if me.is_none() {
            b.away = LEFT.1;
        }
        let seen = !b.fighting && dist < def.reach && me.is_some_and(|p| crate::creatures::moves::unwalled(&sim, k.body.pos, p));
        let on = me.is_some() && still_on(b.fighting, dist, def.reach, seen, h.hp < h.max, b.away);
        if b.fighting && !on {
            h.hp = h.max;
        }
        if b.fighting != on {
            b.fighting = on;
        }
    }
}

/// A boss's bar: whose, how full it's shown, what's draining behind it,
/// how long since the last blow, how far it's come up.
#[derive(Component)]
struct Bar {
    of: Entity,
    shown: f32,
    trail: f32,
    since: f32,
    up: f32,
    took: f32,
}

#[derive(Component)]
struct Red;
#[derive(Component)]
struct Trail;
#[derive(Component)]
struct Took;
/// Goes with its bar's coming and going: its own opacity.
#[derive(Component)]
struct Fades(f32);

/// Its bar comes up in this long (s), filling; what a blow took waits this
/// long, then drains this much of the bar a second.
const COMES: f32 = 0.9;
const WAITS: f32 = 0.75;
const DRAINS: f32 = 0.55;

const RED: Color = Color::srgb(0.62, 0.09, 0.10);
const PALE: Color = Color::srgb(0.88, 0.74, 0.40);
const EDGE: Color = Color::srgb(0.55, 0.45, 0.29);
const NAME: Color = Color::srgb(0.93, 0.90, 0.83);

/// The pale stretch, a moment on: held a while, then drawn down to what's
/// left (never under it).
fn drain(trail: f32, left: f32, since: f32, dt: f32) -> f32 {
    if since < WAITS { trail.max(left) } else { (trail - DRAINS * dt).max(left) }
}

#[allow(clippy::type_complexity)]
fn bars(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<AssetServer>,
    bosses: Query<(Entity, &Boss, &Animator, &Health)>,
    mut rows: Query<(Entity, &mut Bar, &Children)>,
    kids: Query<&Children>,
    mut fills: Query<&mut Node, Or<(With<Red>, With<Trail>)>>,
    which: Query<(Has<Red>, Has<Trail>)>,
    mut texts: Query<&mut Text, With<Took>>,
) {
    let dt = time.delta_secs();
    let mut n = rows.iter().count();
    for (e, b, anim, h) in &bosses {
        let Some(def) = anim.def.boss.as_ref().filter(|_| b.fighting && h.hp > 0.0) else { continue };
        if rows.iter().any(|(_, r, _)| r.of == e) {
            continue;
        }
        info!("boss: {} met", def.title);
        let text = |s: &str, size: f32, color: Color| {
            (
                Text::new(s),
                TextFont { font: assets.load::<Font>("fonts/EBGaramond.ttf").into(), font_size: FontSize::Px(size), ..default() },
                TextColor(color.with_alpha(0.0)),
                TextShadow { offset: Vec2::new(1.5, 1.5), color: Color::NONE },
                Fades(1.0),
            )
        };
        commands
            .spawn((
                Name::new("Boss bar"),
                Bar { of: e, shown: 0.0, trail: 0.0, since: 9.0, up: 0.0, took: 0.0 },
                GlobalZIndex(20),
                Node {
                    position_type: PositionType::Absolute,
                    left: percent(19),
                    right: percent(19),
                    bottom: Val::Percent(6.0 + 8.0 * n as f32),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(3),
                    ..default()
                },
            ))
            .with_children(|root| {
                root.spawn(Node { justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::FlexEnd, padding: UiRect::horizontal(px(4)), ..default() }).with_children(|line| {
                    line.spawn(text(&def.title, 25.0, NAME));
                    line.spawn((Took, text("", 20.0, NAME)));
                });
                // The bar: a thin edge, the dark, what's draining, what's left.
                root.spawn((
                    Node { height: px(13), width: percent(100), border: UiRect::all(px(1.5)), ..default() },
                    BorderColor::all(EDGE.with_alpha(0.0)),
                    BackgroundColor(Color::srgba(0.03, 0.02, 0.03, 0.0)),
                    Fades(0.82),
                ))
                .with_children(|bar| {
                    for (red, color) in [(false, PALE), (true, RED)] {
                        let mut f = bar.spawn((
                            Node { position_type: PositionType::Absolute, left: px(0), top: px(0), bottom: px(0), width: percent(0), ..default() },
                            BackgroundColor(color.with_alpha(0.0)),
                            Fades(1.0),
                        ));
                        if red { f.insert(Red) } else { f.insert(Trail) };
                    }
                });
            });
        n += 1;
    }
    for (row, mut r, children) in &mut rows {
        let live = bosses.get(r.of).ok().filter(|(_, b, ..)| b.fighting);
        // (Dead: it stays a while, empty. Left: it goes.)
        let share = live.map_or(if bosses.contains(r.of) { r.shown } else { 0.0 }, |(_, _, _, h)| (h.hp / h.max.max(1.0)).clamp(0.0, 1.0));
        r.up = if live.is_some() { (r.up + dt / COMES).min(1.0) } else { r.up - dt / 1.6 };
        if r.up <= 0.0 {
            commands.entity(row).despawn();
            continue;
        }
        if r.up < 1.0 && live.is_some() && r.since > 8.0 {
            // (Coming up, it fills.)
            r.shown = share * r.up;
            r.trail = r.shown;
        } else {
            if share < r.shown - 1e-4 {
                let max = live.map_or(0.0, |(.., h)| h.max);
                r.took = if r.since < WAITS * 1.6 { r.took } else { 0.0 } + (r.shown - share) * max;
                r.since = 0.0;
            }
            r.since = (r.since + dt).min(7.0);
            r.shown = share;
            r.trail = drain(r.trail, share, r.since, dt);
        }
        for c in children.iter() {
            for f in kids.get(c).into_iter().flat_map(|k| k.iter()) {
                if let (Ok(mut node), Ok((red, _))) = (fills.get_mut(f), which.get(f)) {
                    node.width = percent(100.0 * if red { r.shown } else { r.trail });
                }
                if let Ok(mut t) = texts.get_mut(f) {
                    let want = if r.took >= 1.0 && r.since < WAITS * 1.6 { format!("{:.0}", r.took) } else { String::new() };
                    if t.0 != want {
                        t.0 = want;
                    }
                }
            }
        }
    }
}

/// Everything in a bar as far in as the bar is.
#[allow(clippy::type_complexity)]
fn fade(rows: Query<(Entity, &Bar)>, kids: Query<&Children>, mut q: Query<(&Fades, Option<&mut TextColor>, Option<&mut TextShadow>, Option<&mut BackgroundColor>, Option<&mut BorderColor>)>) {
    for (e, r) in &rows {
        let a = (r.up * 1.4).clamp(0.0, 1.0);
        for d in kids.iter_descendants(e) {
            let Ok((f, text, shadow, bg, edge)) = q.get_mut(d) else { continue };
            if let Some(mut c) = text {
                c.0.set_alpha(a * f.0);
            }
            if let Some(mut c) = shadow {
                c.color = Color::srgba(0.0, 0.0, 0.0, 0.9 * a);
            }
            if let Some(mut c) = bg {
                c.0.set_alpha(a * f.0);
            }
            if let Some(mut c) = edge {
                *c = BorderColor::all(EDGE.with_alpha(a));
            }
        }
    }
}

/// Something said across the screen, large, as when a boss is dead.
#[derive(Message, Clone, Debug)]
pub struct Banner(pub String);

/// What's said when one's dead, across the screen.
#[derive(Component)]
struct Felled(f32);

/// Said this long after, for this long (s).
const SAID: (f32, f32) = (0.9, 4.6);

fn felled(mut commands: Commands, time: Res<Time>, assets: Res<AssetServer>, mut died: MessageReader<Died>, mut banners: MessageReader<Banner>, mut sounds: MessageWriter<crate::sound::PlaySound>, mut said: Query<(Entity, &mut Felled, &mut TextColor, &mut TextShadow)>) {
    let dead = died.read().filter_map(|d| d.def.boss.as_ref()).map(|def| def.felled.clone());
    for says in dead.chain(banners.read().map(|b| b.0.clone())) {
        info!("boss: {says}");
        commands.spawn((
            Felled(0.0),
            GlobalZIndex(30),
            Text::new(says),
            TextFont { font: assets.load::<Font>("fonts/EBGaramond.ttf").into(), font_size: FontSize::Px(54.0), ..default() },
            TextColor(Color::NONE),
            TextShadow { offset: Vec2::new(1.0, 2.0), color: Color::NONE },
            TextLayout::justify(Justify::Center),
            Node { position_type: PositionType::Absolute, top: percent(38), width: percent(100), ..default() },
        ));
    }
    for (e, mut f, mut c, mut s) in &mut said {
        let was = f.0;
        f.0 += time.delta_secs();
        if was < SAID.0 && f.0 >= SAID.0 {
            sounds.write(crate::sound::PlaySound::here("vessel_claim").pitch(0.5).volume(0.8));
        }
        let t = f.0 - SAID.0;
        if t > SAID.1 {
            commands.entity(e).despawn();
            continue;
        }
        let a = (t / 0.9).min((SAID.1 - t) / 1.2).clamp(0.0, 1.0);
        let a = a * a * (3.0 - 2.0 * a);
        c.0 = Color::srgba(0.95, 0.80, 0.48, a);
        s.color = Color::srgba(0.0, 0.0, 0.0, 0.9 * a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_boss_is_met_near_and_let_go_only_after_a_while() {
        assert!(still_on(false, 100.0, 230.0, true, false, 0.0), "near and seen: met");
        assert!(!still_on(false, 100.0, 230.0, false, false, 0.0), "behind a wall: not yet");
        assert!(still_on(false, 400.0, 230.0, false, true, 0.0), "shot from further off: met");
        assert!(still_on(true, 900.0, 230.0, false, true, 2.0), "a short way off, still on");
        assert!(!still_on(true, 900.0, 230.0, false, true, LEFT.1), "gone a while: let go");
    }

    #[test]
    fn what_a_blow_took_waits_then_drains_to_whats_left() {
        assert_eq!(drain(0.8, 0.6, 0.1, 0.1), 0.8);
        assert!((drain(0.8, 0.6, WAITS, 0.1) - 0.745).abs() < 1e-5);
        assert_eq!(drain(0.62, 0.6, 5.0, 0.5), 0.6);
    }
}
