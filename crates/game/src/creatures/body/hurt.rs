//! Being hurt, shown (DESIGN §14.3: no health bars). A hit is one of three
//! (`reaction`): hurt (a red flash and blood, both as much as the share of
//! its health it took: a big hit on a small thing is a big reaction, the
//! same on a colossus small), resisted (it took half or less of what was
//! meant: dull sparks and a clang, no flash, no blood) or absorbed (it
//! healed from it: a glow of the hurt's colour, a draught, its dripping
//! stops). Hurt badly, a creature shows it: under half its health it drips
//! (its blood, or dust), under a quarter it falters (slower).
//!
//! What goes on hurting it (heat, venom, acid: anything but blows and
//! falls) pulses that hurt's colour instead of flashing red, for as long as
//! it goes on.
//!
//! The damage floats up off it as a number, coloured by what did it (hits
//! close together add up on one number for a moment, so a flame stream
//! doesn't spray digits); a critical hit's its own, bigger, gold, with a
//! "!" (and a sharper sound).
//! Anything that lowers `hp` shows, whatever did it: spells, blasts, fire,
//! falls (what isn't a hit flashes and bleeds by how much it took).

use bevy::prelude::*;
use platypus_sim::MaterialId;

use crate::combat::Felt;
use crate::creatures::player::LocalPlayer;
use crate::creatures::{Harm, Health, Kinematics};
use crate::magic::runes::Emitter;
use crate::vfx::Sparks;
use crate::world::SimWorld;

/// How a hit landed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reaction {
    Hurt,
    /// It took no more than `RESISTED` of what was meant.
    Resisted,
    /// It healed from it.
    Absorbed,
}

/// A hit doing this share of what it meant or less is resisted.
const RESISTED: f32 = 0.5;

/// How a hit meant to do `meant` that did `dealt` landed.
pub fn reaction(meant: f32, dealt: f32) -> Reaction {
    if dealt < 0.0 {
        Reaction::Absorbed
    } else if dealt <= meant * RESISTED {
        Reaction::Resisted
    } else {
        Reaction::Hurt
    }
}

/// A hit, shown: what it was to its target (for logs and, later, the
/// player's bestiary: what they saw it shrug off).
#[derive(Message, Clone, Copy, Debug)]
pub struct Reacted {
    pub target: Entity,
    pub reaction: Reaction,
    pub harm: Harm,
    pub share: f32,
}

/// What a creature bleeds (from its RON `blood`), and how much of it
/// (`bleeds`: 1 as anything).
/// Dead, it bursts into this gas, this far round (cells).
#[derive(Component, Clone, Copy, Debug)]
pub struct DeathGas(pub platypus_sim::MaterialId, pub i32);

#[derive(Component, Clone, Copy)]
pub struct Bleeds(pub MaterialId, pub f32);

/// How much of its blood a creature sheds (hit, cut, dead, blown apart),
/// of what its `bleeds` says: a good third. All of it where the blood's a
/// danger of its own (what corrodes or burns: a spider's acid), a part of
/// fighting it.
pub const BLOOD_SHARE: f32 = 0.35;

/// How much a creature whose blood is `m` sheds, its `bleeds` being `much`.
pub fn sheds(mats: &platypus_sim::material::MaterialTable, m: MaterialId, much: f32) -> f32 {
    let ph = mats.phys(m);
    if ph.corrosive > 0 || ph.hot { much } else { much * BLOOD_SHARE }
}

/// Cells of blood a hit sprays for each share of its health it takes (a
/// tenth: 30; a bit much: it's more fun, and blood boils, freezes, conducts
/// and washes off like the rest), at most this many a hit...
const BLEED_PER_SHARE: f32 = 300.0;
const BLEED_MOST: f32 = 158.0;
/// ... and what a death bursts out.
pub const DEATH_BLOOD: usize = 248;

/// Seconds a creature flashes after a hit: this much, and this much more
/// for each share of its health the hit took (at most `FLASH_MOST`).
const FLASH: f32 = 0.08;
const FLASH_PER_SHARE: f32 = 0.6;
const FLASH_MOST: f32 = 0.3;
/// Seconds a creature glows that drank a hit, and won't drip after.
pub(crate) const GLOW: f32 = 0.35;
const DRY: f32 = 3.0;
/// Under this share of its health it drips (more often the less it has
/// left: up to `DRIPS` a second); under the other it falters, this slow.
const DRIPPING: f32 = 0.5;
const DRIPS: f32 = 5.0;
const FALTERING: f32 = 0.25;
pub const FALTER_SPEED: f32 = 0.75;
/// Losing at least this in a tick flashes.
const FLASH_AT: f32 = 2.0;
/// Seconds a pulse beats on after the last of what hurt it.
pub(crate) const PULSE: f32 = 0.6;
/// ... fading over its last this many.
pub(crate) const PULSE_FADE: f32 = 0.3;
/// Hits within this long of a number add to it.
const MERGE: f32 = 0.35;
/// How long a number floats, and how fast (cells/s).
const NUMBER_LIFE: f32 = 0.9;
const NUMBER_RISE: f32 = 27.0;
/// Height of the digits, in cells (a critical hit's this many times).
const NUMBER_SIZE: f32 = 10.5;
const CRIT_SIZE: f32 = 1.45;

/// What `Health` was last tick, how long it still flashes (or glows, or
/// pulses, and in what colour), the number it's showing (to add the next hit to), what
/// of its loss hits have already shown, and its dripping.
#[derive(Component)]
pub struct Hurt {
    last: f32,
    pub flash: f32,
    pub glow: f32,
    pub glow_color: (u8, u8, u8),
    pub pulse: f32,
    pub pulse_color: (u8, u8, u8),
    /// A critical hit landed since its number was last shown.
    crit: bool,
    number: Option<Entity>,
    shown: f32,
    dry: f32,
    drip: f32,
    /// One-shot diegetic wound-threshold flags (`< 50%` bloodied, `< 25%` faltering).
    crossed_half: bool,
    crossed_quarter: bool,
}

/// Hurt badly (under a quarter of its health): slower (`FALTER_SPEED`).
#[derive(Component)]
pub struct Faltering;

#[derive(Component)]
pub struct DamageNumber {
    amount: f32,
    age: f32,
    crit: bool,
}

/// New bodies with health are watched.
pub fn watch(mut commands: Commands, new: Query<(Entity, &Health), Without<Hurt>>) {
    for (e, h) in &new {
        commands.entity(e).insert(Hurt {
            last: h.hp,
            flash: 0.0,
            glow: 0.0,
            glow_color: (255, 255, 255),
            pulse: 0.0,
            pulse_color: (255, 255, 255),
            crit: false,
            number: None,
            shown: 0.0,
            dry: 0.0,
            drip: 0.0,
            crossed_half: false,
            crossed_quarter: false,
        });
    }
}

type Wounded<'a> = (&'a Health, &'a Kinematics, &'a mut Hurt, Has<LocalPlayer>, Option<&'a Bleeds>);

/// Health that fell since last tick: flash, and a number (or more on the
/// last one). Runs just before deaths, so a killing blow shows too.
pub fn notice(
    mut commands: Commands,
    mut sim: ResMut<SimWorld>,
    mut hurt: Query<Wounded>,
    mut numbers: Query<(&mut DamageNumber, &mut Text2d)>,
    mut shown: Local<u32>,
    display: Res<crate::display::Display>,
) {
    for (health, k, mut h, player, bleeds) in &mut hurt {
        let lost = h.last - health.hp;
        h.last = health.hp;
        // (What hits took is shown already: `react`.)
        let unshown = lost - h.shown;
        h.shown = 0.0;
        if lost < 0.01 {
            continue;
        }
        // What took most of it (`took`: `tally` clears it after this).
        let kind = most(&health.took);
        let lingers = kind.is_some_and(|k| !physical(k));
        // What goes on hurting pulses its colour while it does...
        if lingers && unshown > 0.0 {
            h.pulse = PULSE;
            h.pulse_color = kind.map_or((255, 255, 255), color_of);
        }
        // ... a real loss otherwise flashes and bleeds.
        if unshown >= FLASH_AT && !lingers {
            let share = unshown / health.max.max(1.0);
            h.flash = h.flash.max((FLASH + share * FLASH_PER_SHARE).min(FLASH_MOST));
            if let Some(&Bleeds(blood, much)) = bleeds {
                bleed(&mut sim, k, blood, share, much);
            }
        }
        // (Numbers only with the option on, and never over a HeartPool player:
        // player hits use Hollow Knight-style hitstop, crack bursts, audio & HUD heart flashes.)
        let crit = std::mem::take(&mut h.crit);
        if !display.damage_numbers || health.hearts.is_some() {
            continue;
        }
        if !crit
            && let Some(e) = h.number
            && let Ok((mut n, mut text)) = numbers.get_mut(e)
            && n.age < MERGE
            && !n.crit
        {
            n.amount += lost;
            text.0 = digits(n.amount);
            continue;
        }
        // (Blows red on the player, pale on the rest; anything else its
        // own colour.)
        let color = match kind {
            _ if crit => Color::srgb(1.0, 0.82, 0.2),
            Some(k) if !physical(k) => {
                let (r, g, b) = color_of(k);
                Color::srgb_u8(r, g, b)
            }
            _ if player => Color::srgb(1.0, 0.35, 0.3),
            _ => Color::srgb(1.0, 0.92, 0.7),
        };
        // (Side by side, a little, so hits in a row don't print over each other.)
        *shown = shown.wrapping_add(1);
        let at = k.body.pos + Vec2::new((*shown % 5) as f32 * 3.0 - 6.0, k.body.half.y + 6.0);
        h.number = Some(spawn_number(&mut commands, at, lost, color, crit));
    }
}

/// A damage number, new, floating up from `at`.
fn spawn_number(commands: &mut Commands, at: Vec2, amount: f32, color: Color, crit: bool) -> Entity {
    commands
        .spawn((
            Name::new("Damage"),
            DamageNumber { amount, age: 0.0, crit },
            Text2d::new(if crit { format!("{}!", digits(amount)) } else { digits(amount) }),
            TextFont { font_size: FontSize::Px(if crit { NUMBER_SIZE * CRIT_SIZE } else { NUMBER_SIZE }), ..default() },
            TextColor(color),
            Transform::from_translation(at.extend(20.0)),
        ))
        .id()
}

/// A number off what has no `Health` of its own (a murk): added to `last`
/// while that's young (a stream of shots, one number), else a new one. A
/// critical one (its heart) always its own.
pub fn float_number(commands: &mut Commands, numbers: &mut Query<(&mut DamageNumber, &mut Text2d)>, last: &mut Option<Entity>, at: Vec2, amount: f32, color: Color, crit: bool) {
    if !crit
        && let Some(e) = *last
        && let Ok((mut n, mut text)) = numbers.get_mut(e)
        && n.age < MERGE
        && !n.crit
    {
        n.amount += amount;
        text.0 = digits(n.amount);
        return;
    }
    let e = spawn_number(commands, at, amount, color, crit);
    if !crit {
        *last = Some(e);
    }
}

/// A spray of its blood for a hit of `share` of its health.
fn bleed(sim: &mut SimWorld, k: &Kinematics, blood: platypus_sim::MaterialId, share: f32, much: f32) {
    let n = ((share * BLEED_PER_SHARE).min(BLEED_MOST) * much) as usize;
    if n > 0 {
        sim.world.splash([k.body.pos.x, k.body.pos.y + k.body.half.y * 0.3], blood, n, 1.8 + (share * 6.0).min(1.8));
    }
}

/// A blow's blood: out of the wound at `at`, sprayed along `dir` (the way
/// the blow went), more and faster for a harder one.
fn spray(sim: &mut SimWorld, at: Vec2, dir: Vec2, blood: platypus_sim::MaterialId, share: f32, much: f32) {
    let n = ((share * BLEED_PER_SHARE).min(BLEED_MOST) * much) as usize;
    if n > 0 {
        let d = dir.normalize_or(Vec2::X);
        sim.world.spray([at.x, at.y], [d.x, d.y], blood, n, 2.0 + (share * 6.0).min(2.0), 0.55);
    }
}

/// Each hit as it landed, shown on what it struck (`reaction`): diegetic
/// Hollow Knight-style feedback for crits, weaknesses, resisted armour clangs,
/// and absorbed elements (readable even with floating damage numbers off!).
pub fn react(
    mut felt: MessageReader<Felt>,
    mut sim: ResMut<SimWorld>,
    mut sparks: ResMut<Sparks>,
    mut reacted: MessageWriter<Reacted>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    mut stop: ResMut<crate::combat::HitStop>,
    mut trauma: ResMut<crate::fx::Trauma>,
    mut q: Query<(&Kinematics, &mut Hurt, Option<&Bleeds>, Has<LocalPlayer>)>,
) {
    for f in felt.read() {
        let Ok((k, mut h, bleeds, is_player)) = q.get_mut(f.target) else { continue };
        let reaction = reaction(f.meant, f.dealt);
        let weakness = reaction == Reaction::Hurt && f.meant > 0.0 && f.dealt >= f.meant * 1.25;

        // Critical hit: crisp golden-white cross-flash burst + extra hitstop + sharp ring!
        if f.crit && reaction == Reaction::Hurt {
            h.crit = true;
            sounds.write(crate::sound::PlaySound::at("crit", f.at));
            let dir = f.dir.normalize_or(Vec2::X);
            let perp = Vec2::new(-dir.y, dir.x);
            sparks.emit(&CRIT_FLASH, 14, f.at, dir, Vec2::ZERO);
            sparks.emit(&CRIT_FLASH, 8, f.at, perp, Vec2::ZERO);
            sparks.emit(&CRIT_FLASH, 8, f.at, -perp, Vec2::ZERO);
            if !is_player {
                stop.hit(0.055);
                trauma.0 = (trauma.0 + 0.14).min(1.0);
            }
        }

        match reaction {
            Reaction::Hurt => {
                let extra = if f.crit || weakness { 0.08 } else { 0.0 };
                h.flash = h.flash.max((FLASH + f.share * FLASH_PER_SHARE + extra).min(FLASH_MOST + extra));
                if let Some(&Bleeds(blood, much)) = bleeds {
                    // (A blow's blood: from where it struck, sprayed on the
                    // way it was going; weaknesses spray noticeably harder!)
                    let mult = if weakness { 1.45 } else { 1.0 };
                    spray(&mut sim, f.at, f.dir, blood, (f.share * mult).min(1.0), much);
                }
                if weakness && !is_player {
                    // Unmistakable weakness crunch + elemental/amber spark burst!
                    sounds.write(crate::sound::PlaySound::at("weak_crunch", f.at));
                    let mut burst = WEAK_BURST.clone();
                    burst.colors = vec![(255, 250, 224), color_of(f.harm), (255, 196, 92)];
                    sparks.emit(&burst, 16, f.at, f.dir.normalize_or(Vec2::X), Vec2::ZERO);
                    stop.hit(0.042);
                    trauma.0 = (trauma.0 + 0.10).min(1.0);
                }
            }
            Reaction::Resisted => {
                // Sharp metallic glancing tink + steel-amber deflection fan!
                sparks.emit(&DULL, 12, f.at, -f.dir.normalize_or(Vec2::X), Vec2::ZERO);
                if !is_player && f.meant >= 4.0 {
                    sounds.write(crate::sound::PlaySound::at("resist_tink", f.at));
                }
            }
            Reaction::Absorbed => {
                h.glow = GLOW;
                h.glow_color = color_of(f.harm);
                h.dry = DRY;
                let mut e = DRANK.clone();
                e.colors = vec![(255, 255, 255), color_of(f.harm)];
                sparks.emit(&e, e.count as usize, k.body.pos, Vec2::Y, Vec2::ZERO);
            }
        }
        h.shown += f.dealt.max(0.0);
        reacted.write(Reacted { target: f.target, reaction, harm: f.harm, share: f.share });
    }
}

/// Of what it took this tick (`Health::took`), the kind that did most.
fn most(took: &[(f32, f32); 11]) -> Option<Harm> {
    Harm::ALL.into_iter().zip(took).filter(|(_, t)| t.1 > 0.0).max_by(|a, b| a.1.1.total_cmp(&b.1.1)).map(|(k, _)| k)
}

/// A blow or a fall (flashes red), not what goes on (pulses its colour).
fn physical(kind: Harm) -> bool {
    matches!(kind, Harm::Slash | Harm::Pierce | Harm::Blunt | Harm::Fall)
}

/// A kind of hurt's colour (an absorbed hit glows it).
pub(crate) fn color_of(harm: Harm) -> (u8, u8, u8) {
    match harm {
        Harm::Slash => (235, 235, 240),
        Harm::Pierce => (215, 195, 150),
        Harm::Blunt => (165, 150, 140),
        Harm::Fall => (120, 110, 105),
        Harm::Fire => (255, 160, 60),
        Harm::Frost => (170, 220, 255),
        Harm::Storm => (200, 220, 255),
        Harm::Acid => (150, 240, 80),
        Harm::Poison => (180, 110, 225),
        Harm::Radiant => (255, 244, 200),
        Harm::Void => (180, 130, 255),
    }
}

type Wounds<'a> = (Entity, &'a Health, &'a Kinematics, &'a mut Hurt, Option<&'a Bleeds>, Has<Faltering>);

/// Hurt badly, it shows: one-shot bloodied/faltering threshold bursts at 50%
/// and 25% HP (so you read enemy health diegetically with zero HP bars or
/// damage numbers!), plus ongoing dripping & slowing.
pub fn wounded(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut sim: ResMut<SimWorld>,
    mut sparks: ResMut<Sparks>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    mut q: Query<Wounds, Without<LocalPlayer>>,
) {
    let dt = time.delta_secs();
    for (e, health, k, mut h, bleeds, faltering) in &mut q {
        h.dry = (h.dry - dt).max(0.0);
        let left = (health.hp / health.max.max(1.0)).max(0.0);
        let falters = health.hp > 0.0 && left < FALTERING;
        if falters != faltering {
            if falters {
                commands.entity(e).insert(Faltering);
            } else {
                commands.entity(e).remove::<Faltering>();
            }
        }
        // Reset threshold flags if healed back above them.
        if left >= DRIPPING + 0.05 {
            h.crossed_half = false;
        }
        if left >= FALTERING + 0.05 {
            h.crossed_quarter = false;
        }
        // One-shot diegetic "bloodied" (50%) and "near-death" (25%) crack bursts on real foes!
        if health.hp > 0.0 && health.max >= 40.0 {
            if !h.crossed_half && left < DRIPPING {
                h.crossed_half = true;
                match bleeds {
                    Some(&Bleeds(blood, much)) => sim.world.splash([k.body.pos.x, k.body.pos.y], blood, (14.0 * much).round().max(4.0) as usize, 1.8),
                    None => sparks.emit(&BLOODIED_SPARKS, 14, k.body.pos, Vec2::Y, Vec2::ZERO),
                }
                sounds.write(crate::sound::PlaySound::at("wound_crack", k.body.pos).pitch(1.12));
            }
            if !h.crossed_quarter && left < FALTERING {
                h.crossed_quarter = true;
                match bleeds {
                    Some(&Bleeds(blood, much)) => sim.world.splash([k.body.pos.x, k.body.pos.y], blood, (24.0 * much).round().max(6.0) as usize, 2.3),
                    None => sparks.emit(&BLOODIED_SPARKS, 22, k.body.pos, Vec2::Y, Vec2::ZERO),
                }
                sounds.write(crate::sound::PlaySound::at("wound_crack", k.body.pos).pitch(0.84));
            }
        }
        if health.hp <= 0.0 || left >= DRIPPING || h.dry > 0.0 {
            continue;
        }
        let rate = if falters { DRIPS * 1.45 } else { DRIPS };
        h.drip += dt * rate * (DRIPPING - left) / DRIPPING;
        if h.drip < 1.0 {
            continue;
        }
        h.drip -= 1.0;
        // From somewhere about its middle and below.
        let x = k.body.pos.x + (((sim.world.tick() * 7919) % 100) as f32 / 100.0 - 0.5) * k.body.half.x;
        let at = Vec2::new(x, k.body.pos.y - k.body.half.y * 0.2);
        match bleeds {
            Some(&Bleeds(blood, much)) => sim.world.splash([at.x, at.y], blood, (2.0 * much).round().max(1.0) as usize, 0.3),
            None => sparks.emit(&DUST, if falters { 4 } else { DUST.count as usize }, at, Vec2::NEG_Y, Vec2::ZERO),
        }
    }
}

/// Sparks off a resisted glancing hit: bright steel-amber ricochet fan.
static DULL: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter {
    count: 6.0,
    life: (0.09, 0.22),
    colors: vec![(236, 240, 248), (214, 198, 166), (130, 126, 120)],
    speed: 155.0,
    spread: 1.25,
    gravity: 300.0,
    drag: 4.5,
    size: 1.2,
    jitter: 4.0,
    glow: true,
});

/// Golden-white critical-hit slash flare.
static CRIT_FLASH: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter {
    count: 10.0,
    life: (0.10, 0.24),
    colors: vec![(255, 255, 240), (255, 224, 102), (242, 162, 48)],
    speed: 195.0,
    spread: 0.45,
    gravity: 110.0,
    drag: 4.2,
    size: 1.7,
    jitter: 6.0,
    glow: true,
});

/// Heavy impact burst when striking a creature's elemental or physical weakness.
static WEAK_BURST: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter {
    count: 14.0,
    life: (0.14, 0.34),
    colors: vec![(255, 246, 210), (255, 186, 76), (220, 96, 48)],
    speed: 170.0,
    spread: 1.1,
    gravity: 220.0,
    drag: 3.5,
    size: 1.6,
    jitter: 8.0,
    glow: true,
});

/// Bloodless/armoured creature threshold crack burst (e.g., Fallen Templar at 50% / 25% HP).
static BLOODIED_SPARKS: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter {
    count: 14.0,
    life: (0.24, 0.56),
    colors: vec![(210, 234, 255), (176, 180, 194), (118, 122, 134)],
    speed: 108.0,
    spread: std::f32::consts::PI,
    gravity: 200.0,
    drag: 2.4,
    size: 1.6,
    jitter: 10.0,
    glow: true,
});

/// A drunk hit: motes of its colour rising off it.
static DRANK: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter {
    count: 14.0,
    life: (0.3, 0.7),
    colors: vec![(255, 255, 255)],
    speed: 40.0,
    spread: 1.2,
    gravity: -60.0,
    drag: 2.0,
    size: 1.0,
    jitter: 0.0,
    glow: true,
});

/// What falls off a bloodless thing hurt badly.
static DUST: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter {
    count: 2.0,
    life: (0.3, 0.6),
    colors: vec![(170, 164, 150), (110, 106, 98)],
    speed: 10.0,
    spread: 0.4,
    gravity: 120.0,
    drag: 1.0,
    size: 1.0,
    jitter: 0.0,
    glow: false,
});

/// Whole points; less than one shows as 1.
fn digits(amount: f32) -> String {
    format!("{}", amount.round().max(1.0) as i32)
}

/// Numbers float up and fade.
pub fn float(mut commands: Commands, time: Res<Time>, mut q: Query<(Entity, &mut DamageNumber, &mut Transform, &mut TextColor)>) {
    let dt = time.delta_secs();
    for (e, mut n, mut tf, mut color) in &mut q {
        n.age += dt;
        if n.age >= NUMBER_LIFE {
            commands.entity(e).despawn();
            continue;
        }
        tf.translation.y += NUMBER_RISE * dt * (1.0 - n.age / NUMBER_LIFE);
        color.0.set_alpha(((NUMBER_LIFE - n.age) / 0.3).min(1.0));
    }
}
