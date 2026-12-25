//! `bride` (`PLATYPUS_WORLD=arena PLATYPUS_ARENA=chapel`): the ghost bride
//! fought in her chapel. `PLATYPUS_BRIDE`:
//!
//! - `stand` (the default): they go up to her and stand there.
//! - `fight`: they fight as someone who's learnt her does: dash through her
//!   nails, get behind a column from her scream (or strike her out of it),
//!   jump her train, run from her arms, cut her lances down; strike when
//!   she's open.
//! - `hide`: as `fight`, but from every scream they go behind a column.
//! - `strike`: they only ever strike.
//! - `cast`: they stand off and use what's in hand on her (a wand:
//!   `PLATYPUS_BLADE`) without a stop, from before they've gone up to her
//!   till `PLATYPUS_AFTER` (s; then they go up, and on with it).
//! What's said before it is read through.
//! - `held`: as `stand`, but fight her hold.
//! - `away`: as `stand`, but they turn their back on her look.
//! - `mortal`: as `stand`, two hearts left and not mended: they die of it, and she's to be
//!   whole again and waiting (with `PLATYPUS_RESPAWN=1`: else they're
//!   healed where they stand).
//! - `grave`: they go to her tomb instead, have the slab off, burn what's in
//!   it, and talk with her: `PLATYPUS_SAY` is what they say each time
//!   there's something to (`1,3,2`; after that, the first).
//!   (`0`: they walk out of it.) `PLATYPUS_LIGHT=tools`: a pickaxe has the
//!   slab off, and a fire wand lights it.
//!   `PLATYPUS_AFTER=8`: only after they've fought her that long (s).
//!
//! `PLATYPUS_ACT`: only that of hers, over and over (nails, wail, flowers,
//! train, arms, vanish, party, look). `PLATYPUS_VERSE=2|3`: begun there.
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
    clicked: f32,
    leapt: f32,
    begun: bool,
    over: bool,
    lost: f32,
    stuck: f32,
    hp: f32,
    frozen: bool,
    /// `grave`: when it was last pressed; how often something's been said.
    pressed: f32,
    said: usize,
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) fn bride_script(
    s: Res<Scenario>,
    (talk, panel, crafting, mut toggles): (Res<crate::converse::Converse>, Res<crate::converse::panel::Panel>, Res<crate::craft::Crafting>, ResMut<crate::light::LightToggles>),
    stations: Query<(&crate::craft::Station, &Kinematics), Without<LocalPlayer>>,
    mut player: Query<(Entity, &Kinematics, &mut Health, &mut Inventory, Option<&crate::creatures::ghosts::Terrified>), With<LocalPlayer>>,
    items: Option<Res<Items>>,
    mut her: Query<(Entity, &mut Bride, &Kinematics, &mut Health, &Creature), Without<LocalPlayer>>,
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
    let Ok((me, k, mut h, mut inv, terror)) = player.single_mut() else { return };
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
    let after = std::env::var("PLATYPUS_AFTER").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
    if mode == "grave" && t > 1.0 + after {
        for key in [KeyCode::Escape, KeyCode::KeyA, KeyCode::KeyD, KeyCode::Space, KeyCode::ShiftLeft, KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4, KeyCode::Digit5, KeyCode::Digit6] {
            keys.release(key);
        }
        for button in [MouseButton::Left, MouseButton::Right] {
            mouse.release(button);
        }
        if let Some(waits) = talk.waits() {
            // (Each let come in, and a moment to be seen.)
            if panel.typing() {
                run.pressed = t + 0.5;
            } else if t > run.pressed {
                run.pressed = t + 0.5;
                if waits == crate::converse::Waits::You {
                    let says = std::env::var("PLATYPUS_SAY").unwrap_or_default();
                    let n = says.split(',').filter_map(|n| n.trim().parse::<usize>().ok()).nth(run.said).unwrap_or(1);
                    run.said += 1;
                    keys.press(if n == 0 { KeyCode::Escape } else { [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4, KeyCode::Digit5, KeyCode::Digit6][(n - 1).min(5)] });
                } else {
                    keys.press(KeyCode::Space);
                }
            }
            return;
        }
        let tomb = stations.iter().find_map(|(s, sk)| crafting.stations.get(s.kind).filter(|d| d.id.starts_with("bride_tomb")).map(|d| (d.id.as_str(), sk.body.pos)));
        if let Some((state, at)) = tomb.filter(|(state, _)| *state != "bride_tomb_ash") {
            cursor.0 = Some(at);
            let off = at.x - k.body.pos.x;
            if off.abs() > 46.0 {
                keys.press(if off > 0.0 { KeyCode::KeyD } else { KeyCode::KeyA });
                // (Something in the way: over it.)
                run.stuck = if (k.body.pos.x - k.prev_pos.x).abs() < 0.2 { run.stuck + 1.0 } else { 0.0 };
                if run.stuck > 5.0 || (!k.loco.grounded() && k.body.vel.y > 0.0) {
                    keys.press(KeyCode::Space);
                }
            } else if std::env::var("PLATYPUS_LIGHT").is_ok_and(|l| l == "tools") {
                // (Which slot, then the button held down.)
                let slot = if state == "bride_tomb" { KeyCode::Digit1 } else { KeyCode::Digit4 };
                if t > run.pressed {
                    run.pressed = t + 0.8;
                    keys.press(slot);
                } else if t < run.pressed - 0.2 {
                    mouse.press(MouseButton::Left);
                }
            } else if t > run.pressed {
                run.pressed = t + 1.6;
                // (With no flame, first: it says so.)
                run.said += usize::from(state == "bride_tomb_open");
                if run.said > 1 {
                    toggles.carry = crate::light::Carry::Torch;
                }
                mouse.press(MouseButton::Right);
                info!("bride: t {t:.2} at her tomb ({state}), {:?} in hand", toggles.carry);
            }
            if state == "bride_tomb_open" && her.iter().any(|h| h.1.freed()) {
                run.said = 0;
            }
        }
        return;
    }
    // (What she says first: read, and the last of the answers given.)
    if let Some(waits) = talk.waits().filter(|_| mode != "grave") {
        for key in [KeyCode::KeyA, KeyCode::KeyD, KeyCode::Space, KeyCode::ShiftLeft, KeyCode::Digit1] {
            keys.release(key);
        }
        mouse.release(MouseButton::Left);
        if panel.typing() {
            run.pressed = t + 0.3;
        } else if t > run.pressed {
            run.pressed = t + 0.3;
            keys.press(if waits == crate::converse::Waits::You { KeyCode::Digit1 } else { KeyCode::Space });
        }
        return;
    }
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
                crate::creatures::Harm::Pierce => "lance",
                crate::creatures::Harm::Frost if (f.meant - crate::creatures::ghosts::COLD).abs() < 0.5 => "her cold",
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
    let frozen = terror.is_some_and(|t| t.held());
    if frozen != run.frozen {
        run.frozen = frozen;
        info!("bride: t {t:.2} {}", if frozen { "TERRIFIED" } else { "over it" });
    }
    if doing != run.doing {
        info!("bride: t {t:.2} {doing} ({:.2} s of {}), {:.0} off, she's at {:.0}", t - run.since, run.doing, (bk.body.pos.x - k.body.pos.x).abs(), bh.hp);
        run.doing = doing;
        run.since = t;
    }
    if b.verse() != run.verse {
        run.verse = b.verse();
        info!("bride: t {t:.2} verse {}, {:.0} dealt so far; struck them: {}", run.verse, run.dealt, tally(run));
    }
    let (px, bx) = (k.body.pos.x, bk.body.pos.x);
    let (off, side) = ((bx - px).abs(), (bx - px).signum());
    let now = t - run.since;
    let mut go = 0.0f32;
    let (mut jump, mut dash, mut strike) = (false, false, false);
    let mut aim = bk.body.pos;
    if (0.8..0.9).contains(&t) { keys.press(KeyCode::Digit2) } else { keys.release(KeyCode::Digit2) }
    match mode.as_str() {
        "fight" | "hide" | "strike" | "grave" if doing != "wait" => {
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
                    "look" => {
                        go = 0.0;
                        strike = false;
                        aim = k.body.pos - Vec2::X * side * 60.0;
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
                if let Some(f) = b.lance_near(k.body.pos).filter(|f| f.distance(k.body.pos) < 62.0) {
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
        "cast" => {
            strike = true;
            go = if doing == "wait" && t > after && off > 60.0 {
                side
            } else if doing != "wait" && off < 120.0 {
                -side
            } else {
                0.0
            };
        }
        "away" if doing == "look" => aim = k.body.pos - Vec2::X * side * 60.0,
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
