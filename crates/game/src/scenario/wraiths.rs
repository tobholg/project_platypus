//! `wraith` (`PLATYPUS_WORLD=arena PLATYPUS_ARENA=flat PLATYPUS_HOUR=22`):
//! a `PLATYPUS_KIND` (the chain wraith) and the player in a stone hall with
//! a roof (`tools/wraith.sh`). They can't die, unless they're played. `PLATYPUS_DO`: only that attack of its (raise,
//! whirl, reach, drive, haul, tug; inhale, aim), else as it likes.
//! `PLATYPUS_YOU`: play (it's all yours); stand (nothing); walk (to and fro); parry (their guard
//! up as each blow comes); cut (a blade swung at what chain's out); dash
//! (out of a drag); crowd (at it, all the time); strike (it's
//! struck, over and over, as it winds up: nothing should stop it);
//! through (to and fro, through it: its cold, and their fright); dive (the
//! same, but dashed); kill (it's struck dead at 3 s).
//! `PLATYPUS_LEFT=1`: it's on their left. `PLATYPUS_OPEN=1`: no hall, bare ground and sky; `PLATYPUS_WATER=1`: a
//! pool between them; `PLATYPUS_CHAINS=0`: it's lost them already.
//! `PLATYPUS_HP`: its health when it begins. Logs what it does and where,
//! what each attack took off the player, and its chains.

use super::*;
use crate::creatures::Health;
use crate::creatures::custom::wraith::Wraith;

const ROOM: (i32, i32, i32) = (850, 1190, 112);

#[derive(Default)]
pub(super) struct Run {
    began: bool,
    doing: &'static str,
    since: f32,
    acted: bool,
    /// What each attack took, and how many of them there were.
    took: std::collections::BTreeMap<&'static str, (u32, f32)>,
    attack: &'static str,
    lost: f32,
    said: bool,
    /// What's hurt it, by kind.
    drained: std::collections::BTreeMap<String, f32>,
    way: f32,
    /// Since when they've been frozen with fright, and where; how often.
    froze: Option<(f32, Vec2)>,
    frights: u32,
    killed: bool,
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) fn wraith_script(
    mut commands: Commands,
    s: Res<Scenario>,
    mut sim: ResMut<SimWorld>,
    mut player: Query<(Entity, &mut Kinematics, &mut Health, &mut crate::hands::items::Inventory), With<LocalPlayer>>,
    mut them: Query<(Entity, &crate::creatures::Creature, &Kinematics, &mut Health, Option<&mut Wraith>), Without<LocalPlayer>>,
    items: Option<Res<crate::hands::items::Items>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut cursor: ResMut<crate::camera::CursorOverride>,
    mut hits: MessageWriter<crate::combat::Hit>,
    mut took: MessageReader<crate::creatures::Took>,
    (terror, mut torn, lying): (Query<&crate::creatures::ghosts::Terrified, With<LocalPlayer>>, MessageReader<crate::creatures::ghosts::dying::Torn>, Res<crate::creatures::haunt::Haunts>),
    mut run: Local<Run>,
) {
    if s.name != "wraith" {
        return;
    }
    let (t, fl) = (s.elapsed, platypus_worldgen::arena::FLOOR);
    let Ok((me, mut k, mut h, mut inv)) = player.single_mut() else { return };
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    let kind = std::env::var("PLATYPUS_KIND").unwrap_or_else(|_| "chain_wraith".into());
    let you = var("PLATYPUS_YOU");
    if t < 0.6 {
        return;
    }
    if !run.began {
        run.began = true;
        run.way = 1.0;
        for (e, ..) in &them {
            commands.entity(e).despawn();
        }
        let mats = sim.materials().clone();
        let (stone, brick) = (mats.expect_id("stone"), mats.expect_id("water"));
        if var("PLATYPUS_OPEN").is_empty() {
            for x in ROOM.0 - 90..ROOM.1 + 90 {
                for y in 0..ROOM.2 + 60 {
                    let wall = x < ROOM.0 || x >= ROOM.1 || y >= ROOM.2;
                    sim.world.set(CellPos::new(x, fl + y), if wall { platypus_sim::Cell::new(stone, (x * y % 200) as u8) } else { platypus_sim::Cell::AIR });
                }
            }
        }
        if !var("PLATYPUS_WATER").is_empty() {
            for (x, y) in (970..1050).flat_map(|x| (-14..0).map(move |y| (x, y))) {
                sim.world.set(CellPos::new(x, fl + y), platypus_sim::Cell::new(brick, 0));
            }
        }
        if let Some((items, id)) = items.as_ref().and_then(|i| Some((i, i.id("iron_longsword").or_else(|| i.id("gold_longsword"))?)))
            && let Some(old) = inv.slots[0].replace(crate::hands::items::Stack::new(id, 1))
        {
            inv.add(items, old);
        }
        if let Some((items, id)) = items.as_ref().and_then(|i| Some((i, i.id("iron_shield")?))) {
            inv.add(items, crate::hands::items::Stack::new(id, 1));
        }
        k.body.pos = Vec2::new(940.0, fl as f32 + k.body.half.y);
        (k.prev_pos, k.body.vel) = (k.body.pos, Vec2::ZERO);
        crate::creatures::def::spawn_creature(&mut commands, &kind, Vec2::new(if var("PLATYPUS_LEFT").is_empty() { 1100.0 } else { 862.0 }, fl as f32 + 30.0), |_| {});
        return;
    }
    if you == "play" {
        return;
    }
    // (What was dealt: steel hearts take it before their health does.)
    let all: Vec<_> = took.read().copied().collect();
    let left: f32 = all.iter().filter(|t| t.target == me).map(|t| t.dealt).sum();
    h.hp = h.max;
    run.lost += left;
    let frozen = terror.iter().any(|t| t.held());
    if frozen && run.froze.is_none() {
        info!("wraith: t {t:.2} terrified, at {:.0}", k.body.pos.x);
        (run.froze, run.frights) = (Some((t, k.body.pos)), run.frights + 1);
    } else if let (false, Some((since, _))) = (frozen, run.froze) {
        info!("wraith: t {t:.2} over it, after {:.2} s", t - since);
        run.froze = None;
    }
    if left > 0.0 && run.froze.is_some_and(|f| t - f.0 > 0.05) {
        info!("wraith: t {t:.2} struck while they were frozen ({left:.0})");
    }
    for d in torn.read() {
        info!("wraith: t {t:.2} {} torn apart; lights out {:?}", d.kind, lying.out.iter().map(|o| o.2).collect::<Vec<_>>());
    }
    if you == "kill" && run.killed {
        if t > s.duration - 0.3 && !run.said {
            run.said = true;
            info!("wraith: gone; lights out {:?}", lying.out.iter().map(|o| o.2).collect::<Vec<_>>());
        }
        return;
    }
    let attack = run.attack;
    run.took.entry(attack).or_default().1 += left;
    for button in [KeyCode::KeyA, KeyCode::KeyD, KeyCode::ShiftLeft] {
        keys.release(button);
    }
    // (Any other ghost: only to see it die.)
    if you == "kill" && t > 3.0 && let Some(x) = them.iter().find(|x| x.1.kind == kind && x.4.is_none()) {
        run.killed = true;
        hits.write(crate::combat::Hit { by: Some(me), target: x.0, damage: 9999.0, harm: crate::creatures::Harm::Slash, knock: Vec2::ZERO, stun: 0.0, at: x.2.body.pos, dir: Vec2::X, weight: 1.0, crit: false });
    }
    let Some((e, _, wk, mut wh, Some(mut w))) = them.iter_mut().find(|x| x.1.kind == kind) else { return };
    if run.doing.is_empty() {
        w.drill(&var("PLATYPUS_DO"), var("PLATYPUS_CHAINS") == "0");
        if let Ok(hp) = var("PLATYPUS_HP").parse::<f32>() {
            wh.hp = hp;
        }
    }
    let doing = w.doing();
    for took in all.iter().filter(|t| t.target == e) {
        *run.drained.entry(format!("{:?}", took.harm)).or_default() += took.dealt;
    }
    let off = wk.body.pos - k.body.pos;
    if doing != run.doing {
        info!("wraith: t {t:.2} {doing} at ({:.0}, {:.0}), {:.0} hp, chains {:?}; the player at ({:.0}, {:.0}), lost {:.0}", wk.body.pos.x, wk.body.pos.y - fl as f32, wh.hp, w.irons_left(), k.body.pos.x, k.body.pos.y - k.body.half.y - fl as f32, run.lost);
        (run.doing, run.since, run.acted) = (doing, t, false);
        if ["raise", "whirl", "reach", "drive", "cast", "inhale", "aim", "crouch"].contains(&doing) {
            run.attack = doing;
            run.took.entry(doing).or_default().0 += 1;
        }
    }
    let since = t - run.since;
    if doing == "drag" {
        debug!("wraith: dragged {:?} at {:?}, dash {}", k.body.vel, k.body.pos, k.loco.is_dashing());
    }
    if !frozen {
        k.loco.facing = if off.x < 0.0 { -1.0 } else { 1.0 };
    }
    cursor.0 = Some(wk.body.pos);
    match you.as_str() {
        "walk" => {
            if k.body.pos.x > 1120.0 || k.body.pos.x < 910.0 {
                run.way = if k.body.pos.x > 1000.0 { -1.0 } else { 1.0 };
            }
            keys.press(if run.way > 0.0 { KeyCode::KeyD } else { KeyCode::KeyA });
        }
        "parry" => {
            let now = match doing {
                "lash" | "sweep" | "thrust" => true,
                "aim" => since > 0.58,
                "burst" => since > 0.03,
                "reach" => since > 0.36,
                "haul" | "pounce" => off.length() < 90.0,
                _ => false,
            };
            if now && !run.acted {
                run.acted = true;
                mouse.press(MouseButton::Right);
            } else if !now || since > 0.9 {
                mouse.release(MouseButton::Right);
            }
        }
        "cut" => {
            let out = ["drag", "bite", "tug", "aim", "sweep"].contains(&doing);
            if out && (since * 8.0) as u32 % 2 == 0 {
                mouse.press(MouseButton::Left);
            } else {
                mouse.release(MouseButton::Left);
            }
        }
        "crowd" => {
            if off.x.abs() > 16.0 {
                keys.press(if off.x > 0.0 { KeyCode::KeyD } else { KeyCode::KeyA });
            }
        }
        "through" | "dive" => {
            // (Out past it, a way, and back.)
            if off.x.abs() > 46.0 {
                run.way = off.x.signum();
            }
            keys.press(if run.way > 0.0 { KeyCode::KeyD } else { KeyCode::KeyA });
            if you == "dive" && off.x * run.way > 0.0 && off.x.abs() < 30.0 {
                keys.press(KeyCode::ShiftLeft);
            }
        }
        "kill" if t > 3.0 && !run.killed => {
            run.killed = true;
            hits.write(crate::combat::Hit { by: Some(me), target: e, damage: 9999.0, harm: crate::creatures::Harm::Slash, knock: Vec2::ZERO, stun: 0.0, at: wk.body.pos, dir: Vec2::X, weight: 1.0, crit: false });
        }
        "dash" if doing == "drag" && since > 0.06 => keys.press(KeyCode::ShiftLeft),
        "strike" if ["inhale", "aim", "raise", "whirl", "drive", "cast"].contains(&doing) && (t * 6.0).fract() < 0.1 => {
            hits.write(crate::combat::Hit { by: Some(me), target: e, damage: 6.0, harm: crate::creatures::Harm::Slash, knock: Vec2::ZERO, stun: 0.0, at: wk.body.pos, dir: Vec2::X, weight: 1.0, crit: false });
        }
        _ => {}
    }
    if t > s.duration - 0.3 && !run.said {
        run.said = true;
        for (what, (n, lost)) in run.took.iter().filter(|(w, _)| !w.is_empty()) {
            info!("wraith: {what}: {n} times, {lost:.0} lost, {:.1} each", lost / (*n).max(1) as f32);
        }
        info!("wraith: terrified {} times", run.frights);
        info!("wraith: {:.0} lost in all; it has {:.0} left, chains {:?}; hurt by {:?}", run.lost, wh.hp, w.irons_left(), run.drained);
    }
}
