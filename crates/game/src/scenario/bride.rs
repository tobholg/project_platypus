//! `bride` (`PLATYPUS_WORLD=arena PLATYPUS_ARENA=chapel`): the ghost bride
//! fought in her chapel. `PLATYPUS_BRIDE`:
//!
//! - `stand` (the default): they go up to her and stand there.
//! - `fight`: they fight as someone who's learnt her does: dash through her
//!   nails, get behind a column from her scream (or strike her out of it),
//!   jump her train, run from her arms, cut her flowers down; strike when
//!   she's open.
//! - `hide`: as `fight`, but from every scream they go behind a column.
//! - `strike`: they only ever strike.
//! - `burn`: as `stand`, her portraits set alight, one every 6 s.
//! - `held`: as `stand`, but fight her hold.
//! - `mortal`: as `stand`, two hearts left and not mended: they die of it, and she's to be
//!   whole again and waiting (with `PLATYPUS_RESPAWN=1`: else they're
//!   healed where they stand).
//!
//! `PLATYPUS_ACT`: only that of hers, over and over (nails, wail, flowers,
//! train, arms, vanish, party). `PLATYPUS_VERSE=2|3`: begun there.
//! `PLATYPUS_BLADE`: with that in hand (an item: `longsword`). They're
//! mended all along: what strikes them is counted, by what she was at; so
//! is what's done to her, her verses, how long she took.

use super::*;
use crate::combat::Felt;
use crate::creatures::custom::bride::{Act, Bride};
use crate::creatures::{Creature, Health};
use crate::hands::items::{Inventory, Items, Stack};

#[derive(Default)]
pub(super) struct Run {
    doing: &'static str,
    since: f32,
    struck: Vec<(&'static str, u32)>,
    dealt: f32,
    verse: u8,
    holds: usize,
    clicked: f32,
    leapt: f32,
    begun: bool,
    over: bool,
    lost: f32,
    stuck: f32,
    hp: f32,
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) fn bride_script(
    s: Res<Scenario>,
    mut sim: ResMut<SimWorld>,
    mut player: Query<(Entity, &Kinematics, &mut Health, &mut Inventory), With<LocalPlayer>>,
    items: Option<Res<Items>>,
    mut her: Query<(Entity, &mut Bride, &Kinematics, &mut Health, &Creature), Without<LocalPlayer>>,
    hung: Query<(&crate::craft::Station, &Kinematics), Without<LocalPlayer>>,
    crafting: Res<crate::craft::Crafting>,
    mut felt: MessageReader<Felt>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut cursor: ResMut<CursorOverride>,
    mut menu: ResMut<crate::devmenu::DevMenu>,
    mut run: Local<Run>,
) {
    if s.name != "bride" {
        return;
    }
    menu.open = false;
    let (t, run) = (s.elapsed, &mut *run);
    let mode = std::env::var("PLATYPUS_BRIDE").unwrap_or_else(|_| "stand".into());
    let Ok((me, k, mut h, mut inv)) = player.single_mut() else { return };
    if mode != "mortal" {
        run.lost += h.max - h.hp;
        h.hp = h.max;
    } else if !run.begun {
        h.hp = 40.0;
    } else if h.hp != run.hp {
        info!("bride: t {t:.2} they've {:.0} left, at ({:.0}, {:.0})", h.hp, k.body.pos.x, k.body.pos.y);
        run.hp = h.hp;
    }
    let tally = |run: &Run| run.struck.iter().map(|(w, n)| format!("{w} {n}")).collect::<Vec<_>>().join(", ");
    let Some((e, mut b, bk, mut bh, _)) = her.iter_mut().next() else {
        if run.begun && !run.over {
            run.over = true;
            info!("bride: t {t:.1} DEAD: {:.0} dealt; struck them {}: {}", run.dealt, run.struck.iter().map(|x| x.1).sum::<u32>(), tally(run));
        }
        for key in [KeyCode::KeyA, KeyCode::KeyD, KeyCode::Space, KeyCode::ShiftLeft] {
            keys.release(key);
        }
        return;
    };
    if !run.begun {
        run.begun = true;
        if let (Some(items), Ok(blade)) = (&items, std::env::var("PLATYPUS_BLADE")) {
            inv.slots[1] = items.id(&blade).map(|i| Stack::new(i, 1));
        }
        b.only = std::env::var("PLATYPUS_ACT").ok().and_then(|a| Act::parse(&a));
        let verse = std::env::var("PLATYPUS_VERSE").ok().and_then(|v| v.parse::<u8>().ok()).unwrap_or(1);
        bh.hp = bh.max * [1.0, 0.59, 0.27][(verse as usize).clamp(1, 3) - 1];
    }
    for f in felt.read() {
        if f.target == me {
            // (What's flying is told by its harm.)
            let what = match f.harm {
                crate::creatures::Harm::Pierce => "flower",
                crate::creatures::Harm::Frost if f.meant < 40.0 => "guest",
                crate::creatures::Harm::Frost => "kiss",
                crate::creatures::Harm::Slash => "nails",
                _ if (f.meant - 30.0).abs() < 0.5 => "wail",
                _ => "train",
            };
            match run.struck.iter_mut().find(|x| x.0 == what) {
                Some(x) => x.1 += 1,
                None => run.struck.push((what, 1)),
            }
            info!("bride: t {t:.2} STRUCK by {what} ({:.0})", f.meant);
        } else if f.target == e {
            run.dealt += f.dealt;
        }
    }
    let doing = b.doing();
    if doing != run.doing {
        info!("bride: t {t:.2} {doing} ({:.2} s of {}), {:.0} off, she's at {:.0}", t - run.since, run.doing, (bk.body.pos.x - k.body.pos.x).abs(), bh.hp);
        run.doing = doing;
        run.since = t;
    }
    if (b.verse(), b.holds()) != (run.verse, run.holds) {
        (run.verse, run.holds) = (b.verse(), b.holds());
        info!("bride: t {t:.2} verse {}, {} portraits hold her, {:.0} dealt so far; struck them: {}", run.verse, run.holds, run.dealt, tally(run));
    }
    if mode == "burn" && t > 6.0 && (t / 6.0) as u32 != ((t - 0.02) / 6.0) as u32 {
        let lady = crafting.station("lady_portrait");
        if let Some((_, pk)) = hung.iter().find(|(s, _)| Some(s.kind) == lady) {
            sim.queue(WorldEdit::Heat { center: CellPos::from_world(pk.body.pos.x, pk.body.pos.y), radius: 10, amount: 600 });
        }
    }
    let (px, bx) = (k.body.pos.x, bk.body.pos.x);
    let (off, side) = ((bx - px).abs(), (bx - px).signum());
    let now = t - run.since;
    let mut go = 0.0f32;
    let (mut jump, mut dash, mut strike) = (false, false, false);
    let mut aim = bk.body.pos;
    if (0.8..0.9).contains(&t) { keys.press(KeyCode::Digit2) } else { keys.release(KeyCode::Digit2) }
    match mode.as_str() {
        "fight" | "hide" | "strike" if doing != "wait" => {
            let learnt = mode != "strike";
            let open = matches!(doing, "rest" | "reel" | "stalk" | "rouse" | "toss" | "lift" | "call");
            strike = off < 52.0 && (open || !learnt);
            go = if off > 34.0 { side } else { 0.0 };
            if learnt {
                match doing {
                    "draw" => go = if off < 70.0 { -side } else { 0.0 },
                    // (Through her as she comes.)
                    "rake" => {
                        go = side;
                        dash = off < 95.0;
                    }
                    "coil" => {
                        go = -side * 0.0;
                        jump = now > 0.51 * (1.0 - 0.1 * (b.verse() as f32 - 1.0));
                    }
                    "sweep" => jump = true,
                    "open" => go = -side,
                    "lunge" => {
                        go = -side;
                        dash = true;
                    }
                    "hold" => jump = (t * 14.0) as u32 % 2 == 0,
                    "lift" | "wail" if off > 60.0 || doing == "wail" || mode == "hide" => {
                        // Behind the nearer column, from her.
                        let col = platypus_worldgen::arena::COLUMNS.iter().map(|c| *c as f32).min_by(|a, b| (a - px).abs().total_cmp(&(b - px).abs())).unwrap_or(px);
                        let to = col + (col - bx).signum() * 15.0;
                        strike = false;
                        go = if (to - px).abs() > 3.0 { (to - px).signum() } else { 0.0 };
                        jump = (col - px).abs() < 32.0 && (to - px).abs() > 20.0 && (col - px).signum() == go;
                    }
                    _ => {}
                }
                if let Some(f) = b.flower_near(k.body.pos).filter(|f| f.distance(k.body.pos) < 62.0) {
                    aim = f;
                    strike = true;
                    if go == 0.0 {
                        go = -side;
                    }
                }
                let coming = b.guests().filter(|(p, _, way)| (px - p.x) * way > -6.0 && (px - p.x).abs() < 70.0).min_by(|x, y| (x.0.x - px).abs().total_cmp(&(y.0.x - px).abs()));
                if let Some((p, low, way)) = coming {
                    // (Toward it over a crawler; still, under a drifter.)
                    jump = low && (p.x - px).abs() < 46.0;
                    go = if low { -way } else { 0.0 };
                    strike = false;
                }
            }
        }
        "held" if doing == "hold" => jump = (t * 14.0) as u32 % 2 == 0,
        _ => go = if off > 45.0 && t > 1.0 { side } else { 0.0 },
    }
    if t < 1.0 {
        (go, jump, dash, strike) = (0.0, false, false, false);
    }
    // (Something in the way: over it.)
    run.stuck = if go != 0.0 && (k.body.pos.x - k.prev_pos.x).abs() < 0.2 { run.stuck + 1.0 } else { 0.0 };
    if run.stuck > 5.0 || (run.stuck == 0.0 && !k.loco.grounded() && k.body.vel.y > 0.0 && mode != "held") {
        jump = true;
    }
    for (key, on) in [(KeyCode::KeyD, go > 0.5), (KeyCode::KeyA, go < -0.5), (KeyCode::ShiftLeft, dash)] {
        if on { keys.press(key) } else { keys.release(key) }
    }
    if jump && t > run.leapt {
        keys.press(KeyCode::Space);
    } else {
        keys.release(KeyCode::Space);
    }
    cursor.0 = Some(aim);
    if strike && t > run.clicked {
        run.clicked = t + 0.34;
        mouse.press(MouseButton::Left);
    } else if t > run.clicked - 0.22 && mouse.pressed(MouseButton::Left) {
        mouse.release(MouseButton::Left);
    }
    if t > 1.0 && (t * 0.1) as u32 != ((t - 0.017) * 0.1) as u32 {
        info!("bride: t {t:.0}: {:.0} of her left, {:.0} dealt, {:.0} lost; struck them {}: {}", bh.hp, run.dealt, run.lost, run.struck.iter().map(|x| x.1).sum::<u32>(), tally(run));
    }
}
