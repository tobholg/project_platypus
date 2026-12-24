//! The people of the haunted manor (`crate::manor`): all still where they
//! were when the doors were barred, all still at what they were at.
//!
//! - **Guests** dance to the harpsichord (`manor/music.rs`), or sit at
//!   supper, and take no notice of you. Lay a hand on one (or stop the
//!   music) and they all stop; they all turn; and then they come.
//! - **Footmen** stand to attention in the dark of the servants' passages.
//!   Go by one, and he comes after you, and every light he passes goes out;
//!   he shuts doors.
//! - **The cook**, half done with, kicks his fat pot over and lights it.
//! - **Lord Carrow** (`Father`) writes, his back to the hook the vault's
//!   key's on, and stops now and then for ink, and looks round.
//! - **Lady Honoria** (`Sitter`) sits. She's there to be talked to.
//! - The bride, **glimpsed**: `Glimpse`, seen to by `manor/glimpse.rs`.

use bevy::prelude::*;
use platypus_sim::{CellPos, WorldEdit};
use serde::Deserialize;

use super::{CustomCreature, CustomSet};
use crate::boss::Boss;
use crate::combat::{Hit, Invulnerable};
use crate::converse::{Begin, Converse};
use crate::creatures::body::animation::Animator;
use crate::creatures::haunt::Haunting;
use crate::creatures::player::LocalPlayer;
use crate::creatures::{Controls, Creature, Died, Disguised, Harm, Health, Kinematics};
use crate::manor::locks::Taken;
use crate::manor::music::{BAR, Ball};
use crate::manor::{Hands, Wronged, struck, KEY, Manor, RUNG, TOLD, WOKEN};
use crate::progress::Progress;
use crate::sound::PlaySound;
use crate::world::{SimWorld, TickSet};

const DT: f32 = 1.0 / crate::world::TICK_HZ as f32;

type Me<'w, 's, D> = Query<'w, 's, D, (With<LocalPlayer>, Without<Creatureish>)>;
/// (Nobody's the player and one of these.)
#[derive(Component)]
pub struct Creatureish;

fn toward(from: f32, to: f32) -> f32 {
    if to < from { -1.0 } else { 1.0 }
}

/// Nothing solid between two places.
fn clear(sim: &SimWorld, a: Vec2, b: Vec2) -> bool {
    crate::creatures::moves::unwalled(sim, a, b)
}

/// Its clip, forced (`play`'d once, not begun again each tick).
fn hold(anim: &mut Animator, clip: &str) {
    if anim.force.as_deref() != Some(clip) {
        anim.play(clip);
    }
}

// ---------------------------------------------------------------- guests

/// Where the couples dance, from the musicians' gallery (`worldgen`: they
/// come into the world there, a cell or few either side).
const COUPLES: [f32; 4] = [-264.0, -192.0, -124.0, -8.0];
/// How far below the gallery the floor is.
const BELOW: f32 = 96.0;
/// Turned round to look at you this long before they come (s), each a
/// little later than the last.
const STARE: f32 = 1.0;

#[derive(Component, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Guest {
    /// Which couple's (none: at supper), and how it's got on so far.
    #[serde(skip)]
    couple: Option<usize>,
    #[serde(skip)]
    settled: bool,
    #[serde(skip)]
    stare: Option<f32>,
}

impl CustomCreature for Guest {
    const NAME: &'static str = "guest";
    fn build(app: &mut App) {
        app.add_observer(|add: On<Add, Guest>, mut c: Commands| {
            c.entity(add.entity).insert((Disguised, Creatureish));
        })
        .add_systems(FixedUpdate, guests.in_set(CustomSet::Think));
    }
}

/// Where one of a couple is in the dance at a time: how far along the floor
/// (from the couple's place), and which way they face.
pub fn waltz(t: f32, couple: usize, lady: bool) -> (f32, f32) {
    let turn = std::f32::consts::TAU * t / (BAR * 2.0) + couple as f32 * 1.7;
    let drift = 20.0 * (std::f32::consts::TAU * t / (BAR * 8.0) + couple as f32 * 0.35).sin();
    let side = if lady { 1.0 } else { -1.0 };
    let apart = 8.0 * turn.cos() * side;
    (drift + apart, if apart > 0.0 { -1.0 } else { 1.0 })
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn guests(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<SimWorld>,
    manor: Res<Manor>,
    mut ball: ResMut<Ball>,
    player: Me<(&Kinematics, &Progress)>,
    mut q: Query<(Entity, &mut Guest, &Creature, &mut Kinematics, &mut Controls, &mut Animator, &mut Health, Has<Disguised>, Has<Wronged>), With<Creatureish>>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let now = time.elapsed_secs();
    let Ok((pk, progress)) = player.single() else { return };
    let (woken, rung) = (progress.done.contains(WOKEN), progress.done.contains(RUNG));
    let music = manor.place(&sim, "music");
    for (e, mut g, who, mut k, mut c, mut anim, mut health, shut, wronged) in &mut q {
        if !shut {
            continue;
        }
        let lady = who.kind == "guest_lady";
        if !g.settled {
            g.settled = true;
            g.couple = music.filter(|m| (k.body.pos.y - k.body.half.y - (m.y - BELOW)).abs() < 40.0).and_then(|m| {
                let (i, d) = COUPLES.iter().enumerate().map(|(i, x)| (i, (m.x + x - k.body.pos.x).abs())).min_by(|a, b| a.1.total_cmp(&b.1))?;
                (d < 40.0).then_some(i)
            });
        }
        c.0 = default();
        let hurt = struck(&mut health, wronged, pk.body.pos.distance(k.body.pos));
        let near = (pk.body.pos - k.body.pos).abs() - pk.body.half - k.body.half;
        let touched = near.max_element() < -2.0;
        // (The bridegroom's here: they've all stood up for him, and nobody
        // minds who goes by. Struck, they'd still mind that.)
        if hurt || touched && !(rung && !woken) {
            if g.stare.is_none() {
                sounds.write(PlaySound::at("wraith_wail", k.body.pos).pitch(1.3).volume(0.6));
            }
            if g.couple.is_some() || hurt {
                ball.break_off();
            }
            g.stare = g.stare.or(Some(now));
        }
        let hall = music.is_some_and(|m| m.distance(k.body.pos) < 560.0);
        if woken && hall && g.stare.is_none() {
            // (Each when it comes to them: they don't all start at once.)
            let late = platypus_sim::rng::hash(&[e.to_bits(), 5]) % 100;
            g.stare = Some(ball.broke.unwrap_or(now) + late as f32 * 0.006);
        }
        if let Some(since) = g.stare {
            // Stopped; and turned round.
            hold(&mut anim, "idle");
            if now - since > 0.35 {
                k.loco.facing = toward(k.body.pos.x, pk.body.pos.x);
            }
            if now - since > STARE + 0.5 * (e.to_bits() % 7) as f32 / 7.0 {
                anim.force = None;
                commands.entity(e).remove::<Disguised>();
            }
            continue;
        }
        match (g.couple, music) {
            (Some(i), Some(m)) if !rung => {
                let (x, face) = waltz(now, i, lady);
                let to = m.x + COUPLES[i] + x;
                c.0.move_x = ((to - k.body.pos.x) / 3.0).clamp(-0.6, 0.6);
                k.loco.facing = face;
                hold(&mut anim, "waltz");
            }
            (Some(_), Some(m)) => {
                // Turned to the doors he'll come in by, standing up straight.
                hold(&mut anim, "idle");
                k.loco.facing = toward(k.body.pos.x, m.x - 700.0);
            }
            _ => {
                // At supper: their heads come round after you.
                hold(&mut anim, "idle");
                if (pk.body.pos.x - k.body.pos.x).abs() < 120.0 {
                    k.loco.facing = toward(k.body.pos.x, pk.body.pos.x);
                }
            }
        }
    }
}

// --------------------------------------------------------------- footmen

#[derive(Component, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Footman {
    /// He knows you're there from this near, stood still (cells).
    pub near: f32,
    #[serde(skip)]
    settled: bool,
    /// Which side of him you came from, and how long you've been about.
    #[serde(skip)]
    side: f32,
    #[serde(skip)]
    lingered: f32,
    /// How far out the lights round him are, and going back up.
    #[serde(skip)]
    dark: f32,
    #[serde(skip)]
    tick: u32,
    #[serde(skip)]
    doors: f32,
}

impl Default for Footman {
    fn default() -> Self {
        Footman { near: 96.0, settled: false, side: 0.0, lingered: 0.0, dark: 0.0, tick: 0, doors: 0.0 }
    }
}

impl CustomCreature for Footman {
    const NAME: &'static str = "footman";
    fn build(app: &mut App) {
        app.add_observer(|add: On<Add, Footman>, mut c: Commands| {
            c.entity(add.entity).insert((Haunting::default(), Disguised, Creatureish));
        })
        .add_systems(FixedUpdate, footmen.in_set(CustomSet::Think))
        .add_systems(FixedUpdate, snuffed.in_set(TickSet::Bodies));
    }
}

/// You've gone by him: from the one side of him to this far past the other.
const PAST: f32 = 16.0;
/// Stood in front of him this long (s), he's had enough of it.
const PATIENCE: f32 = 7.0;

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn footmen(
    mut commands: Commands,
    sim: Res<SimWorld>,
    player: Me<&Kinematics>,
    bosses: Query<(&Boss, &Creature), Without<Footman>>,
    mut q: Query<(Entity, &mut Footman, &mut Kinematics, &mut Controls, &mut Animator, &mut Haunting, &mut Health, Has<Disguised>, Has<Wronged>), With<Creatureish>>,
    candles: Query<(Entity, &Creature, &Kinematics), Without<Creatureish>>,
    mut hits: MessageWriter<Hit>,
    mut shut_doors: MessageWriter<crate::hands::ShutDoor>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let Ok(pk) = player.single() else { return };
    for (e, mut f, mut k, mut c, mut anim, mut haunting, mut health, waits, wronged) in &mut q {
        let at = k.body.pos;
        let d = pk.body.pos - at;
        f.tick = f.tick.wrapping_add(1);
        if waits {
            // (Rung for, he comes at once: he's not been stood there.)
            let rung_for = !f.settled && bosses.iter().any(|(b, who)| b.fighting && who.kind == "manor_father");
            f.settled = true;
            c.0 = default();
            hold(&mut anim, "idle");
            let level = d.y.abs() < 40.0;
            let by = d.x.abs() < f.near && level;
            if by && f.side == 0.0 {
                f.side = toward(at.x, pk.body.pos.x);
            } else if d.length() > f.near * 2.4 {
                (f.side, f.lingered) = (0.0, 0.0);
            }
            f.lingered += if by { DT } else { 0.0 };
            let past = f.side != 0.0 && level && d.x * f.side < -PAST;
            if past || f.lingered > PATIENCE || rung_for || struck(&mut health, wronged, d.length()) {
                info!("manor: a footman steps out");
                commands.entity(e).remove::<Disguised>();
                anim.force = None;
                k.loco.facing = toward(at.x, pk.body.pos.x);
                f.dark = 1.0;
                sounds.write(PlaySound::at("wood_creak", at).pitch(1.2).volume(1.5));
            }
            continue;
        }
        // The lights: out as he comes, a while coming back.
        f.dark = (f.dark - DT / 2.6).max(0.0);
        haunting.out = f.dark.min(1.0);
        if f.tick.is_multiple_of(15) {
            for (ce, who, ck) in &candles {
                if who.kind == "candle" && ck.body.pos.distance(at) < 58.0 && clear(&sim, at, ck.body.pos) {
                    hits.write(Hit { by: Some(e), target: ce, damage: 9.0, harm: Harm::Blunt, knock: Vec2::ZERO, stun: 0.0, at: ck.body.pos, dir: Vec2::Y, weight: 0.0, crit: false });
                    sounds.write(PlaySound::at("cast_frost", ck.body.pos).pitch(1.8).volume(0.25));
                }
            }
        }
        f.doors -= DT;
        if f.doors <= 0.0 && d.length() < 220.0 {
            f.doors = 2.5;
            shut_doors.write(crate::hands::ShutDoor(at));
        }
    }
}

/// His snuffer, landed: whatever light you've about you's out, a while.
fn snuffed(mut hits: MessageReader<Hit>, mut q: Query<&mut Footman>, players: Query<(), With<LocalPlayer>>) {
    for h in hits.read() {
        if players.contains(h.target)
            && let Some(mut f) = h.by.and_then(|b| q.get_mut(b).ok())
        {
            f.dark = 1.6;
        }
    }
}

// -------------------------------------------------------------- the cook

#[derive(Component, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Cook {
    /// Since he kicked the pot over (s).
    #[serde(skip)]
    tipped: Option<f32>,
}

impl CustomCreature for Cook {
    const NAME: &'static str = "cook";
    fn build(app: &mut App) {
        app.add_systems(FixedUpdate, cooks.in_set(CustomSet::Think));
    }
}

/// The fat runs this far either way (cells), and catches this long after (s).
const SPILL: i32 = 84;
const CATCHES: f32 = 1.5;

fn cooks(mut sim: ResMut<SimWorld>, mut q: Query<(&mut Cook, &Kinematics, &Health)>, mut sounds: MessageWriter<PlaySound>, mut trauma: ResMut<crate::fx::Trauma>) {
    for (mut cook, k, health) in &mut q {
        let feet = CellPos::from_world(k.body.pos.x, k.body.pos.y - k.body.half.y + 3.0);
        let face = k.loco.facing as i32;
        match cook.tipped {
            None if health.hp < health.max * 0.5 && health.hp > 0.0 && k.loco.contacts.ground => {
                info!("manor: the cook tips the pot");
                cook.tipped = Some(0.0);
                sounds.write(PlaySound::at("strings_break", k.body.pos).pitch(0.6));
                sounds.write(PlaySound::at("groan", k.body.pos).pitch(0.7).volume(1.6));
                trauma.0 = (trauma.0 + 0.3).min(1.0);
            }
            Some(t) if t < CATCHES + 0.1 => {
                let was = t;
                cook.tipped = Some(t + DT);
                // It runs out ahead of him first, then behind.
                let step = |t: f32| (t / 0.05) as i32;
                if step(t + DT) != step(was) && was < 0.95 {
                    let out = (step(t + DT) * SPILL / 19).min(SPILL);
                    if let Some(oil) = sim.world.materials().id("oil") {
                        for (dx, r) in [(out * face, 3), (-out / 2 * face, 2)] {
                            sim.world.apply_edit(&WorldEdit::Paint { center: feet.offset(dx, 1), radius: r, material: oil, overwrite: false });
                        }
                    }
                }
                if was < CATCHES && t + DT >= CATCHES {
                    for dx in [SPILL - 8, SPILL / 2, -SPILL / 3] {
                        sim.world.apply_edit(&WorldEdit::Ignite { center: feet.offset(dx * face, 0), radius: 5 });
                    }
                    sounds.write(PlaySound::at("ignite", k.body.pos));
                    sounds.write(PlaySound::at("cast_fire", k.body.pos).pitch(0.6).volume(1.4));
                }
            }
            _ => {}
        }
    }
}

// ------------------------------------------------------------ the father

/// What he's at, at his desk (how long, s).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Desk {
    #[default]
    New,
    Writing(f32),
    /// Out of ink: the pen's stopped. (Get back behind the panelling.)
    Stopped(f32),
    /// Turned round.
    Looking(f32),
    /// He's said it. The pen's down.
    Done,
    /// He's up, and after you.
    Up,
}

/// He writes this long, stops this long, looks round this long (s).
const WRITES: f32 = 5.5;
const STOPS: f32 = 0.9;
const LOOKS: f32 = 1.7;
/// Come in by the door and this near, he speaks to you (cells); he sees
/// this far, turned round.
const SPEAKS: f32 = 62.0;
const SEES: f32 = 110.0;

#[derive(Component, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Father {
    #[serde(skip)]
    pub at: Desk,
    /// He's spoken to you already, this time you're in his study.
    #[serde(skip)]
    spoken: bool,
}

impl CustomCreature for Father {
    const NAME: &'static str = "father";
    fn build(app: &mut App) {
        app.add_observer(|add: On<Add, Father>, mut c: Commands| {
            c.entity(add.entity).insert((Disguised, Creatureish));
        })
        .add_systems(FixedUpdate, father.in_set(CustomSet::Think))
        .add_systems(Update, speak_to_him)
        .add_systems(FixedUpdate, father_falls.in_set(TickSet::Bodies));
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn father(
    mut commands: Commands,
    sim: Res<SimWorld>,
    talk: Res<Converse>,
    player: Me<(&Kinematics, &Progress)>,
    mut taken: MessageReader<Taken>,
    mut q: Query<(Entity, &mut Father, &mut Kinematics, &mut Controls, &mut Animator, &mut Boss, &mut Health, Has<Wronged>), With<Creatureish>>,
    mut begin: MessageWriter<Begin>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let took = taken.read().last().copied();
    let Ok((pk, progress)) = player.single() else { return };
    let (told, robbed) = (progress.done.contains(TOLD), progress.done.contains(KEY));
    for (e, mut f, mut k, mut c, mut anim, mut boss, mut health, wronged) in &mut q {
        let me = k.body.pos;
        if f.at == Desk::Up {
            continue;
        }
        if f.at == Desk::New {
            f.at = if told { Desk::Done } else { Desk::Writing(0.0) };
        }
        // (Sat down, he's no boss to be met; and nobody's knocked about.)
        boss.laid = true;
        c.0 = default();
        k.body.vel.x = 0.0;
        let d = pk.body.pos - me;
        let sight = d.length() < SEES && d.y.abs() < 44.0 && clear(&sim, me + Vec2::Y * 8.0, pk.body.pos + Vec2::Y * 8.0);
        let mut angry = struck(&mut health, wronged, d.length());
        let mut turned = 1.0;
        f.at = match f.at {
            _ if told => Desk::Done,
            Desk::Writing(t) => {
                turned = -1.0;
                hold(&mut anim, "write");
                if (t / 0.31) as u32 != ((t + DT) / 0.31) as u32 && (t * 1.7) as u32 % 4 != 3 {
                    sounds.write(PlaySound::at("pen", me).volume(0.9));
                }
                // (Taken under his nose: he'd have to be deaf.)
                angry |= took.is_some() && (pk.body.vel.x.abs() > 95.0 || !pk.loco.contacts.ground);
                if t > WRITES + 2.0 * ((me.x * 0.37).sin().abs()) && !talk.talking() { Desk::Stopped(0.0) } else { Desk::Writing(t + DT) }
            }
            Desk::Stopped(t) => {
                turned = -1.0;
                hold(&mut anim, "sit");
                angry |= took.is_some();
                if t > STOPS { Desk::Looking(0.0) } else { Desk::Stopped(t + DT) }
            }
            Desk::Looking(t) => {
                hold(&mut anim, "sit");
                if sight && d.x > -6.0 && t > 0.2 && !talk.talking() {
                    if robbed {
                        angry = true;
                    } else if !f.spoken {
                        f.spoken = true;
                        begin.write(Begin { id: "father".into(), with: Some(e), is: vec!["behind".into()] });
                    }
                }
                angry |= took.is_some();
                if t > LOOKS && !talk.talking() { Desk::Writing(0.0) } else { Desk::Looking(t + DT) }
            }
            s => s,
        };
        if f.at == Desk::Done {
            hold(&mut anim, "sit");
            turned = -1.0;
        }
        k.loco.facing = turned;
        // Come in at the door, like a caller.
        if !told && !talk.talking() && sight && d.x < 0.0 && d.x > -SPEAKS {
            if robbed {
                angry = true;
            } else if !f.spoken {
                f.spoken = true;
                begin.write(Begin { id: "father".into(), with: Some(e), is: Vec::new() });
            }
        }
        if d.length() > 260.0 {
            f.spoken = false;
        }
        if angry && !talk.talking() {
            info!("manor: Lord Carrow gets up");
            f.at = Desk::Up;
            boss.laid = false;
            anim.force = None;
            k.loco.facing = toward(me.x, pk.body.pos.x);
            commands.entity(e).remove::<Disguised>();
            sounds.write(PlaySound::at("wood_creak", me).pitch(0.7).volume(2.0));
            sounds.write(PlaySound::at("groan", me).pitch(1.1).volume(1.4));
        }
    }
}

/// A word with him: right click on him, or Q.
fn speak_to_him(hands: Hands, player: Me<&Progress>, q: Query<(Entity, &Father, &Kinematics)>, mut begin: MessageWriter<Begin>) {
    if !hands.asking() {
        return;
    }
    let Ok(progress) = player.single() else { return };
    for (e, f, k) in &q {
        if f.at != Desk::Up && hands.using(k.body.pos, k.body.half, 46.0) && hands.me().is_some_and(|m| m.x < k.body.pos.x + 8.0) {
            let is = if progress.done.contains(TOLD) { vec!["told".into()] } else { vec!["again".into()] };
            begin.write(Begin { id: "father".into(), with: Some(e), is });
        }
    }
}

/// He had the key on him if it's still not been had: it's by him.
fn father_falls(mut commands: Commands, mut died: MessageReader<Died>, items: Option<Res<crate::hands::items::Items>>, mut player: Query<&mut Progress, With<LocalPlayer>>) {
    for d in died.read() {
        let Ok(mut p) = player.single_mut() else { return };
        if d.kind != "manor_father" || !p.done.insert(KEY.into()) {
            continue;
        }
        if let Some(items) = items.as_ref()
            && let Some(id) = items.id("vault_key")
        {
            crate::hands::spawn_drop(&mut commands, items, d.body.pos, crate::hands::items::Stack::new(id, 1));
        }
    }
}

// --------------------------------------------------------- Lady Honoria

/// Sat there, to be talked to; nobody fights them.
#[derive(Component, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Sitter {
    pub talk: String,
    pub clip: String,
}

impl CustomCreature for Sitter {
    const NAME: &'static str = "sitter";
    fn build(app: &mut App) {
        app.add_observer(|add: On<Add, Sitter>, mut c: Commands| {
            c.entity(add.entity).insert((Disguised, Creatureish));
        })
        .add_systems(FixedUpdate, sit.in_set(CustomSet::Think))
        .add_systems(Update, talk_to);
    }
}

#[allow(clippy::type_complexity)]
fn sit(mut commands: Commands, player: Me<&Kinematics>, mut q: Query<(Entity, &Sitter, &mut Kinematics, &mut Controls, &mut Animator, &Health, Option<&mut Invulnerable>), With<Creatureish>>) {
    for (e, s, mut k, mut c, mut anim, health, safe) in &mut q {
        c.0 = default();
        hold(&mut anim, &s.clip);
        match safe {
            Some(mut i) => i.left = 1.0,
            None => {
                commands.entity(e).insert(Invulnerable { left: 1.0, hp: health.hp, dodge: false });
            }
        }
        if let Ok(p) = player.single()
            && (p.body.pos - k.body.pos).length() < 130.0
        {
            k.loco.facing = toward(k.body.pos.x, p.body.pos.x);
        }
    }
}

fn talk_to(hands: Hands, q: Query<(Entity, &Sitter, &Kinematics)>, mut begin: MessageWriter<Begin>) {
    for (e, s, k) in &q {
        if hands.using(k.body.pos, k.body.half, 44.0) {
            begin.write(Begin { id: s.talk.clone(), with: Some(e), is: Vec::new() });
        }
    }
}

// --------------------------------------------------- the bride, glimpsed

/// Stood there with her back to you; `manor/glimpse.rs` puts her there and
/// takes her away again.
#[derive(Component, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Glimpse {
    #[serde(skip)]
    pub of: String,
    /// How much of her there is; how long she's been looked at; going.
    #[serde(skip)]
    pub alpha: f32,
    #[serde(skip)]
    pub seen: f32,
    #[serde(skip)]
    pub going: bool,
    /// Warm: she's free, and only going out.
    #[serde(skip)]
    pub free: bool,
    /// How long till she cries again.
    #[serde(skip)]
    pub cries: f32,
}

impl CustomCreature for Glimpse {
    const NAME: &'static str = "glimpse";
    fn build(app: &mut App) {
        app.add_observer(|add: On<Add, Glimpse>, mut c: Commands| {
            c.entity(add.entity).insert((Disguised, Creatureish, crate::creatures::Phasing));
            super::bride::dress(&mut c, add.entity);
        });
    }
}

/// Whether they're of the house: gone once she's free (`manor/after.rs`).
pub fn of_the_house(kind: &str) -> bool {
    ["guest_lady", "guest_lord", "guest_dowager", "footman", "manor_father", "manor_cook"].contains(&kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Between every two couples there's always room to come down in, and
    /// partners stay in each other's arms, turned to each other.
    #[test]
    fn there_is_a_way_across_the_dance() {
        let mut least = f32::INFINITY;
        for i in 0..600 {
            let t = i as f32 * 0.05;
            for (n, w) in COUPLES.windows(2).enumerate() {
                let edge = |c: usize, at: f32, way: f32| [true, false].map(|l| at + waltz(t, c, l).0 + way * 5.5).into_iter().fold(-way * 1e9, |a, b| if way > 0.0 { a.max(b) } else { a.min(b) });
                least = least.min(edge(n + 1, w[1], -1.0) - edge(n, w[0], 1.0));
            }
            for c in 0..COUPLES.len() {
                let ((a, fa), (b, fb)) = (waltz(t, c, true), waltz(t, c, false));
                assert!((a - b).abs() <= 16.1 && fa == -fb);
                assert!((a - b).abs() < 0.5 || fa == (b - a).signum(), "turned away from each other");
            }
        }
        assert!(least > 24.0, "{least} cells between couples at the least");
    }
}
