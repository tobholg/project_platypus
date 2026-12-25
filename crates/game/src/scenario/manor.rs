//! `manor` (`PLATYPUS_SITE=haunted_mansion`): put about the haunted manor
//! and made to do things there. `PLATYPUS_STEPS="0:go 1500 1024;3:hurt
//! guest_lady;5:walk a"`: at each time (s), in turn, one of these (places
//! are the manor's own, as in `worldgen/src/sites/manor.rs`):
//!
//! - `go X Y`: there, feet on it (held there till the world's come in);
//!   `to NAME [DX]`: to a named place.
//! - `walk a`, `walk d`, `walk -`; `jump`; `down` (held till the next walk).
//! - `use X Y`: a right click there. `at X Y`: pointed at. `strike`: a click.
//! - `guard`, `lower`: hold and release the right button.
//! - `say N`: that answer; whatever's only read is read through.
//! - `equip ITEM`: put in the first hotbar slot. `attack`, `stop`: hold and release.
//! - `note FLAG`, `kill KIND` (as if it had been); `give ITEM N`.
//! - `hurt KIND N`: the nearest of them struck, for that much.
//! - `count MATERIAL X Y W H`: how many cells of it are there.
//! - `shows WHAT NAME`: the cursor's to show that (`use`, `take`, `talk`,
//!   `read`, with `-far` out of reach; `none`).
//! - `cook ANSWER`: his charge is met so, each time: jump, dash, parry; or not.
//! - `torch`: lit. `tally`: who's about, and what they're at.
//! - `stamp MATERIAL X Y W H`, `boom X Y R`, `acid X Y R`: done to the world.
//!
//! They're mended all along; what's taken off them is counted (`tally`).

use super::*;
use crate::combat::Hit;
use crate::creatures::body::animation::Animator;
use crate::creatures::{Creature, Disguised, Harm, Health};
use crate::hands::items::{Inventory, Items, Stack};
use crate::manor::Manor;
use crate::progress::Progress;

#[derive(Default)]
pub(super) struct Run {
    next: usize,
    held: Option<(Vec2, f32)>,
    walk: Option<KeyCode>,
    down: bool,
    let_go: Vec<KeyCode>,
    clicked: Option<MouseButton>,
    say: Option<usize>,
    wait: f32,
    lost: f32,
    /// What the cook's charge is met with (`cook`); it's been, this one.
    answer: String,
    answered: bool,
    held_keys: Vec<(KeyCode, f32)>,
    took: f32,
    began: Option<f32>,
}

/// The manor's own corner, from its front door's place.
const DOOR: Vec2 = Vec2::new(548.0, 1024.0);

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) fn manor_script(
    s: Res<Scenario>,
    (manor, talk, panel, pointed): (Res<Manor>, Res<crate::converse::Converse>, Res<crate::converse::panel::Panel>, Res<crate::usable::Pointed>),
    mut sim: ResMut<SimWorld>,
    mut player: Query<(Entity, &mut Kinematics, &mut Health, &mut Inventory, &mut Progress), With<LocalPlayer>>,
    others: Query<(Entity, &Creature, &Kinematics, &Health, &Animator, Has<Disguised>), Without<LocalPlayer>>,
    (flails, wraiths, cooks, mut took): (Query<&crate::creatures::custom::dread::Dread>, Query<(&crate::creatures::custom::wraith::Wraith, &Kinematics), Without<LocalPlayer>>, Query<(&crate::creatures::custom::household::cook::Cook, &Kinematics), Without<LocalPlayer>>, MessageReader<crate::creatures::Took>),
    items: Option<Res<Items>>,
    mut hits: MessageWriter<Hit>,
    (mut keys, mut mouse): (ResMut<ButtonInput<KeyCode>>, ResMut<ButtonInput<MouseButton>>),
    mut cursor: ResMut<CursorOverride>,
    mut menu: ResMut<crate::devmenu::DevMenu>,
    mut toggles: ResMut<crate::light::LightToggles>,
    mut run: Local<Run>,
) {
    // The interactive Strake preview only uses the script to place and
    // equip the player. Hand over input, damage and dialogue immediately.
    let castle = matches!(s.name.as_str(), "crown" | "crown_test");
    let preview = matches!(s.name.as_str(), "strake" | "crown" | "frost");
    if preview && run.began.is_some() && run.held.is_none() {
        return;
    }
    if !preview && !castle && s.name != "manor" {
        return;
    }
    menu.open = false;
    let run = &mut *run;
    let Ok((me, mut k, mut h, mut inv, mut progress)) = player.single_mut() else { return };
    run.lost += (h.max - h.hp).max(0.0);
    h.hp = h.max;
    let origin = if castle {
        // The same aligned origin used by build_ruined_citadel.
        let Some((p,_))=sim.generator.landmarks().into_iter().filter(|(_,kind)|kind=="ruined_citadel")
            .min_by_key(|(p,_)|(p.x as f32-k.body.pos.x).abs() as i32) else {return};
        Vec2::new(((p.x-1920)/8*8) as f32, ((p.y-1024)/8*8) as f32)
    } else {
        let Some(at)=manor.place(&sim, "door:front") else {return};
        at-DOOR
    };
    let t = s.elapsed - *run.began.get_or_insert(s.elapsed);
    for key in run.let_go.drain(..) {
        keys.release(key);
    }
    if let Some(b) = run.clicked.take() {
        mouse.release(b);
    }
    // Held where it was put till there's ground there to stand on.
    if let Some((at, till)) = run.held {
        let ground = sim.world.get(CellPos::from_world(at.x, at.y - 2.0)).is_some();
        if t < till || !ground {
            k.body.pos = at + Vec2::Y * k.body.half.y;
            k.prev_pos = k.body.pos;
            k.body.vel = Vec2::ZERO;
        } else {
            run.held = None;
        }
    }
    let steps = std::env::var("PLATYPUS_STEPS").unwrap_or_default();
    let steps: Vec<(f32, Vec<&str>)> = steps.split(';').filter_map(|s| s.trim().split_once(':')).filter_map(|(t, w)| Some((t.trim().parse().ok()?, w.split_whitespace().collect()))).collect();
    let num = |w: &[&str], i: usize| w.get(i).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
    while let Some((at, w)) = steps.get(run.next).filter(|(at, _)| *at <= t) {
        run.next += 1;
        info!("manor: t {at:.1} {}", w.join(" "));
        let here = origin + Vec2::new(num(w, 1), num(w, 2));
        match w[0] {
            "go" => run.held = Some((here, t + 0.8)),
            "to" => match manor.place(&sim, w[1]) {
                Some(p) => run.held = Some((p + Vec2::X * num(w, 2), t + 0.8)),
                None => warn!("manor: no place {}", w[1]),
            },
            "walk" => {
                for key in [KeyCode::KeyA, KeyCode::KeyD, KeyCode::KeyS] {
                    keys.release(key);
                }
                run.down = false;
                run.walk = match w[1] {
                    "a" => Some(KeyCode::KeyA),
                    "d" => Some(KeyCode::KeyD),
                    _ => None,
                };
            }
            "down" => run.down = true,
            "jump" => {
                keys.press(KeyCode::Space);
                run.let_go.push(KeyCode::Space);
            }
            "at" => cursor.0 = Some(here),
            "shows" => {
                let is = match &pointed.0 {
                    None => "none".into(),
                    Some(u) => format!("{:?}{}", u.does, if u.near { "" } else { "-far" }).to_lowercase(),
                };
                let what = w.get(2).copied().unwrap_or("it");
                if is == w[1] { info!("cursor: {what}: {is}, well") } else { warn!("cursor: {what}: {is}, not {}", w[1]) }
            }
            "use" => {
                cursor.0 = Some(here);
                mouse.press(MouseButton::Right);
                run.clicked = Some(MouseButton::Right);
            }
            "guard" => mouse.press(MouseButton::Right),
            "lower" => mouse.release(MouseButton::Right),
            "attack" => mouse.press(MouseButton::Left),
            "stop" => mouse.release(MouseButton::Left),
            "equip" => {
                if let Some((items, id)) = items.as_ref().and_then(|i| Some((i, i.id(w[1])?))) {
                    if let Some(old) = inv.slots[0].replace(Stack::new(id, 1)) {
                        inv.add(items, old);
                    }
                }
            }
            "strike" => {
                mouse.press(MouseButton::Left);
                run.clicked = Some(MouseButton::Left);
            }
            "say" => run.say = Some(num(w, 1) as usize),
            "note" => drop(progress.done.insert(w[1].into())),
            "kill" => *progress.kills.entry(w[1].into()).or_default() += 1,
            "give" => {
                if let Some((items, id)) = items.as_ref().and_then(|i| Some((i, i.id(w[1])?))) {
                    inv.add(items, Stack::new(id, num(w, 2).max(1.0) as u32));
                }
            }
            "hurt" => {
                let near = others.iter().filter(|o| o.1.kind == w[1]).min_by(|a, b| a.2.body.pos.distance(k.body.pos).total_cmp(&b.2.body.pos.distance(k.body.pos)));
                if let Some((e, _, ok, ..)) = near {
                    hits.write(Hit { by: Some(me), target: e, damage: num(w, 2).max(1.0), harm: Harm::Slash, knock: Vec2::ZERO, stun: 0.0, at: ok.body.pos, dir: Vec2::X, weight: 0.5, crit: false });
                }
            }
            "cook" => run.answer = w[1].into(),
            "torch" => toggles.carry = crate::light::Carry::Torch,
            "stamp" => {
                if let Some(material) = sim.world.materials().id(w[1]) {
                    let at = origin + Vec2::new(num(w, 2), num(w, 3));
                    sim.world.apply_edit(&WorldEdit::Stamp { corner: CellPos::from_world(at.x, at.y), w: num(w, 4) as i32, h: num(w, 5) as i32, material });
                }
            }
            "count" => {
                let m = sim.world.materials().id(w[1]);
                let (at, wide, tall) = (origin + Vec2::new(num(w, 2), num(w, 3)), num(w, 4) as i32, num(w, 5) as i32);
                let from = CellPos::from_world(at.x, at.y);
                let n = (0..wide).flat_map(|x| (0..tall).map(move |y| from.offset(x, y))).filter(|p| sim.world.get(*p).is_some_and(|c| Some(c.material) == m)).count();
                info!("manor: {n} of {} are {}", wide * tall, w[1]);
            }
            "acid" => {
                if let Some(material) = sim.world.materials().id("acid") {
                    sim.world.apply_edit(&WorldEdit::Paint { center: CellPos::from_world(here.x, here.y), radius: num(w, 3) as i32, material, overwrite: false });
                }
            }
            "boom" => drop(sim.world.apply_edit(&WorldEdit::Explode { center: CellPos::from_world(here.x, here.y), radius: num(w, 3) as i32, power: 255 })),
            "tally" => {
                let at = k.body.pos - origin;
                info!("manor: they're at ({:.0}, {:.0}), {:.0} lost; noted {:?}", at.x, at.y - k.body.half.y, run.lost, progress.done.iter().filter(|d| !d.starts_with("read:")).collect::<Vec<_>>());
                for (w, wk) in &wraiths {
                    let after = match w.victim() {
                        Some(v) if v == me => "them",
                        Some(v) => others.get(v).map_or("?", |o| o.1.kind.as_str()),
                        None => "no one",
                    };
                    let p = wk.body.pos - origin;
                    info!("manor: a wraith at ({:.0}, {:.0}), after {after}, {}", p.x, p.y, w.doing());
                }
                for (entity, who, ok, oh, a, still) in others.iter().filter(|o| o.2.body.pos.distance(k.body.pos) < 420.0) {
                    let p = ok.body.pos - origin;
                    if castle && let Ok(knight) = flails.get(entity) {
                        let head = knight.ball() - origin;
                        info!("manor: flail {} x={:.0} y={:.0}", knight.doing(), head.x, head.y);
                    }
                    info!("manor:   {} ({:.0}, {:.0}) {:.0}hp {}{}", who.kind, p.x, p.y - ok.body.half.y, oh.hp, a.force.as_deref().unwrap_or("-"), if still { " still" } else { "" });
                }
            }
            other => warn!("manor: no step `{other}`"),
        }
    }
    for hit in took.read().filter(|m| m.target == me && m.dealt > 0.0) {
        run.took += hit.dealt;
        info!("manor: struck for {:.0} ({:?}), {:.0} in all", hit.dealt, hit.harm, run.took);
    }
    if let Some((cook, ck)) = cooks.iter().next().filter(|_| !run.answer.is_empty()) {
        use crate::creatures::custom::household::cook::Act;
        let off = k.body.pos.x - ck.body.pos.x;
        // (Turned to him, the button up till it's time.)
        cursor.0 = Some(ck.body.pos);
        let near = match run.answer.as_str() {
            "jump" => 92.0,
            "dash" => 66.0,
            _ => 48.0,
        };
        if cook.act != Act::Run {
            run.answered = false;
            mouse.release(MouseButton::Right);
            // (Till he comes, put well off him, on the side there's more room.)
            if matches!(cook.act, Act::No | Act::Bellow) && let Some(mid) = manor.place(&sim, "kitchen") {
                let side = if cook.act == Act::Bellow { off.signum() } else if ck.body.pos.x > mid.x { -1.0 } else { 1.0 };
                k.body.pos.x = ck.body.pos.x + side * 130.0;
                k.body.vel.x = 0.0;
            }
        } else if !run.answered && off.abs() < near && ck.body.vel.x * off > 0.0 {
            run.answered = true;
            let press = match run.answer.as_str() {
                "jump" => vec![KeyCode::Space],
                "dash" => vec![if off > 0.0 { KeyCode::KeyA } else { KeyCode::KeyD }, KeyCode::ShiftLeft],
                "parry" => {
                    mouse.press(MouseButton::Right);
                    Vec::new()
                }
                _ => Vec::new(),
            };
            for key in press {
                keys.press(key);
                run.held_keys.push((key, t + 0.3));
            }
        }
    }
    run.held_keys.retain(|(key, till)| {
        if t >= *till {
            keys.release(*key);
        }
        t < *till
    });
    if let Some(key) = run.walk {
        keys.press(key);
    }
    if run.down {
        keys.press(KeyCode::KeyS);
    }
    if preview { return; }
    // What's said is read through; answers wait for `say` (or the last).
    if let Some(waits) = talk.waits() {
        if panel.typing() {
            run.wait = t + 0.6;
        } else if t > run.wait {
            run.wait = t + 0.6;
            let key = if waits == crate::converse::Waits::You {
                let Some(n) = run.say.take() else { return };
                match n {
                    1 => KeyCode::Digit1,
                    2 => KeyCode::Digit2,
                    3 => KeyCode::Digit3,
                    4 => KeyCode::Digit4,
                    5 => KeyCode::Digit5,
                    6 => KeyCode::Digit6,
                    _ => KeyCode::Escape,
                }
            } else {
                KeyCode::Space
            };
            keys.press(key);
            run.let_go.push(key);
        }
    }
}
