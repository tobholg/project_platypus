//! `swipe` (`PLATYPUS_WORLD=arena PLATYPUS_ARENA=flat`; `PLATYPUS_CLOCK=60`
//! for the same run each time): the down-strike, against the arena's middle
//! dummy, for each of `PLATYPUS_WEAPON` (comma between; the shortsword and
//! the longsword):
//!
//! - ways in: straight down, running over it with the key held, let go as
//!   it strikes, the other way, and out of a dash: how it was moving as it
//!   struck and as it bounced, how high and how far the bounce took it.
//! - nothing there: a strike at the air on the move, the key let go: what
//!   sideways speed is left after, how fast it fell.
//! - how forgiving: struck from every height and offset of a grid, falling
//!   at 250: a map of what bounced (`#`) and what didn't.

use super::*;
use crate::creatures::custom::dummy::Dummy;

/// The grid: struck with its feet this far over the dummy's top; this many
/// columns to either side of its middle, this far apart.
const OVER: [f32; 7] = [2.0, 10.0, 18.0, 26.0, 34.0, 42.0, 50.0];
const ASIDE: i32 = 8;
const APART: f32 = 5.0;
const WAYS: [&str; 6] = ["straight down", "running, held", "running, let go", "running left, held", "out of a dash", "at nothing, let go"];
const FALL: f32 = 250.0;

#[derive(Default)]
pub(super) struct Go {
    weapon: usize,
    n: usize,
    /// When this one began (none: not yet), and when it struck.
    at: Option<f32>,
    struck: Option<f32>,
    was: Vec2,
    from: Vec2,
    /// As it bounced: how it came in, how it left, from where; the highest
    /// since; back down level with it, how far off.
    bounce: Option<(Vec2, Vec2, Vec2)>,
    top: f32,
    fell: f32,
    map: Vec<String>,
}

#[allow(clippy::type_complexity)]
pub(super) fn swipe_script(
    s: Res<Scenario>,
    mut player: Query<(&mut Kinematics, &mut crate::creatures::Health, &mut crate::hands::items::Inventory, Has<crate::combat::Swing>), With<LocalPlayer>>,
    dummies: Query<&Kinematics, (With<Dummy>, Without<LocalPlayer>)>,
    (mut hand, items): (ResMut<crate::hands::Hand>, Option<Res<crate::hands::items::Items>>),
    (mut mouse, mut cursor, mut keys): (ResMut<ButtonInput<MouseButton>>, ResMut<CursorOverride>, ResMut<ButtonInput<KeyCode>>),
    mut go: Local<Go>,
) {
    if s.name != "swipe" || s.elapsed < 0.6 {
        return;
    }
    let Ok((mut k, mut h, mut inv, swinging)) = player.single_mut() else { return };
    h.hp = h.max;
    let weapons = std::env::var("PLATYPUS_WEAPON").unwrap_or_else(|_| "shortsword,longsword".into());
    let Some(weapon) = weapons.split(',').nth(go.weapon) else { return };
    arm(&mut hand, &mut inv, items.as_deref(), weapon);
    let t = s.elapsed;
    let fl = platypus_worldgen::arena::FLOOR as f32;
    let Some(d) = dummies.iter().map(|k| (k.body.pos, k.body.half)).min_by(|a, b| (a.0.x - 1140.0).abs().total_cmp(&(b.0.x - 1140.0).abs())) else { return };
    let top = d.0.y + d.1.y;
    let hy = k.body.half.y;
    let feet = k.body.pos.y - hy - top;
    let columns = (2 * ASIDE + 1) as usize;
    let way = WAYS.get(go.n).copied();
    let cell = go.n.checked_sub(WAYS.len());
    if cell.is_some_and(|c| c >= OVER.len() * columns) {
        info!("swipe: {weapon}: what bounced, by how high over it (its feet, down the side) and how far aside ({APART} cells a column, over its middle at the middle; it's {:.0} wide, the player {:.0}):", d.1.x * 2.0, k.body.half.x * 2.0);
        let map = std::mem::take(&mut go.map);
        for (row, over) in map.iter().zip(OVER) {
            info!("swipe: {weapon}: {over:>3.0} {row}");
        }
        info!("swipe: {weapon}: {} of {} bounced", map.iter().map(|r| r.matches('#').count()).sum::<usize>(), OVER.len() * columns);
        *go = Go { weapon: go.weapon + 1, ..default() };
        return;
    }
    let mut want: Vec<KeyCode> = vec![KeyCode::KeyS];
    // (Begun once the last one's swing is over.)
    let Some(at) = go.at else {
        for key in [KeyCode::KeyA, KeyCode::KeyD, KeyCode::KeyS, KeyCode::ShiftLeft] {
            keys.release(key);
        }
        mouse.release(MouseButton::Left);
        if swinging {
            return;
        }
        let (at, vel) = match (way, cell) {
            (Some(w), _) => {
                let x = match w {
                    "straight down" => d.0.x,
                    "running left, held" => d.0.x + 48.0,
                    "at nothing, let go" => d.0.x - 420.0,
                    "out of a dash" => d.0.x - 100.0,
                    _ => d.0.x - 48.0,
                };
                (Vec2::new(x, top + hy + if w == "out of a dash" { 12.0 } else if w == "at nothing, let go" { 190.0 } else { 90.0 }), Vec2::ZERO)
            }
            (_, Some(c)) => {
                let aside = ((c % columns) as i32 - ASIDE) as f32 * APART;
                (Vec2::new(d.0.x + aside, top + hy + OVER[c / columns]), Vec2::new(0.0, -FALL))
            }
            _ => return,
        };
        (k.body.pos, k.prev_pos, k.body.vel) = (at, at, vel);
        k.loco.refresh_air(&default());
        *go = Go { weapon: go.weapon, n: go.n, at: Some(t), was: vel, from: at, top: f32::MIN, map: std::mem::take(&mut go.map), ..default() };
        return;
    };
    let dt = t - at;
    let v = k.body.vel;
    // (Straight below, so only S and the aim are what turn it down.)
    cursor.0 = Some(k.body.pos - Vec2::Y * 40.0);
    // A bounce: rising, a moment after falling (or dashing level).
    if go.bounce.is_none() && go.struck.is_some() && v.y > 150.0 && go.was.y < 100.0 {
        go.bounce = Some((go.was, v, k.body.pos));
    }
    go.fell = go.fell.min(v.y);
    go.top = go.top.max(if go.bounce.is_some() { k.body.pos.y } else { f32::MIN });
    if let Some(w) = way {
        let strike = match w {
            "out of a dash" => k.body.pos.x > d.0.x - 26.0,
            "at nothing, let go" => dt > 0.12,
            _ => v.y < 0.0 && feet < 30.0,
        };
        if strike && go.struck.is_none() {
            go.struck = Some(t);
            go.from = v;
        }
        let since = go.struck.map_or(-1.0, |x| t - x);
        let click = (0.0..0.05).contains(&since);
        let held = match w {
            "running, held" => true,
            "running, let go" | "at nothing, let go" => since < 0.0,
            _ => false,
        };
        if held {
            want.push(KeyCode::KeyD);
        }
        if w == "running left, held" {
            want.push(KeyCode::KeyA);
        }
        if w == "out of a dash" && dt < 0.1 {
            want.push(KeyCode::KeyD);
            if dt > 0.02 {
                want.push(KeyCode::ShiftLeft);
            }
        }
        let landed = go.bounce.is_some_and(|b| (v.y < 0.0 && k.body.pos.y <= b.2.y) || (v.y <= 0.0 && t > go.struck.unwrap_or(t) + 0.3 && k.loco.grounded()));
        if w == "at nothing, let go" && since > 0.2 {
            info!("swipe: {weapon}: {w}: going ({:.0}, {:.0}) as it struck; 0.2 s on ({:.0}, {:.0}), its fastest fall {:.0}", go.from.x, go.from.y, v.x, v.y, -go.fell);
        } else if landed || since > 1.6 || dt > 2.5 {
            match go.bounce {
                Some((a, b, p)) => info!(
                    "swipe: {weapon}: {w}: in at ({:.0}, {:.0}), out at ({:.0}, {:.0}): {:.0} up, {:.0} along by the time it's level again",
                    a.x,
                    a.y,
                    b.x,
                    b.y,
                    go.top - p.y,
                    k.body.pos.x - p.x
                ),
                None => info!("swipe: {weapon}: {w}: no bounce"),
            }
        } else {
            go.was = v;
            press(&mut keys, &mut mouse, &want, click);
            return;
        }
        (go.n, go.at) = (go.n + 1, None);
        return;
    }
    // The grid: struck at once.
    if go.struck.is_none() {
        go.struck = Some(t);
    }
    let click = t - go.struck.unwrap_or(t) < 0.03;
    if go.bounce.is_some() || k.body.pos.y - hy < fl + 1.0 || dt > 0.5 {
        let c = cell.unwrap_or(0);
        if c % columns == 0 {
            go.map.push(String::new());
        }
        let mark = if go.bounce.is_some() { '#' } else { '.' };
        if let Some(row) = go.map.last_mut() {
            row.push(mark);
        }
        (go.n, go.at) = (go.n + 1, None);
        return;
    }
    go.was = v;
    press(&mut keys, &mut mouse, &want, click);
}

fn press(keys: &mut ButtonInput<KeyCode>, mouse: &mut ButtonInput<MouseButton>, want: &[KeyCode], click: bool) {
    for key in [KeyCode::KeyA, KeyCode::KeyD, KeyCode::KeyS, KeyCode::ShiftLeft] {
        match (want.contains(&key), keys.pressed(key)) {
            (true, false) => keys.press(key),
            (false, true) => keys.release(key),
            _ => {}
        }
    }
    match (click, mouse.pressed(MouseButton::Left)) {
        (true, false) => mouse.press(MouseButton::Left),
        (false, true) => mouse.release(MouseButton::Left),
        _ => {}
    }
}
