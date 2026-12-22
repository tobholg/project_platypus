//! A direct hit reads immediately across the entire silhouette. Glancing
//! damage gets a softer flash, blocks only shed sparks, absorption glows.
//! Streaming magic pulses after first contact, as does lingering damage.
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
    flash: Flash,
    streams: [u64; Harm::ALL.len()],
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

#[derive(Default)]
struct Flash {
    left: f32,
    span: f32,
    strength: f32,
}

impl Flash {
    fn strike(&mut self, share: f32, resisted: bool, accent: bool) {
        if share <= 0.0 { return; }
        let power = (share * 2.5 + if accent { 0.5 } else { 0.0 }).min(1.0);
        let strength = (0.78 + 0.48 * power) * if resisted { 0.68 } else { 1.0 };
        if self.left > 0.0 && strength < self.strength { return; }
        self.strength = strength;
        self.span = 0.05 + 0.04 * power;
        self.left = self.span;
    }

    /// Sample before advancing so even a slow frame shows the contact.
    /// Sprite tint multiplies the albedo. Linear values above one lift dark iron.
    fn color(&mut self, dt: f32) -> Option<Color> {
        if self.left <= 0.0 { return None; }
        let t = 1.0 - self.left / self.span;
        self.left = (self.left - dt).max(0.0);
        let warm = (1.0 - t * 3.8).max(0.0);
        let a = self.strength * ((1.0 - t) * 2.3).min(1.0);
        Some(Color::linear_rgb(1.0 + a * (1.55 + warm * 1.8), 1.0 + a * (warm * 2.9 - 0.74), 1.0 + a * (warm * 2.2 - 0.76)))
    }
}

impl Hurt {
    pub(super) fn flash_color(&mut self, dt: f32) -> Option<Color> {
        self.flash.color(dt)
    }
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
            flash: Flash::default(),
            streams: [0; Harm::ALL.len()],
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
        if lingers && unshown > 0.001 {
            h.pulse = PULSE;
            h.pulse_color = kind.map_or((255, 255, 255), color_of);
        }
        // ... a real loss otherwise flashes and bleeds.
        if unshown >= FLASH_AT && !lingers {
            let share = unshown / health.max.max(1.0);
            h.flash.strike(share, false, false);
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

/// Spells already applied their damage. Keep them out of the weapon hit
/// queue (which would apply damage again and cut limbs on every beam tick).
#[derive(Message)]
pub struct SpellImpact {
    pub(super) hit: Felt,
    pub(super) continuous: bool,
}

pub fn spell(commands: &mut Commands, target: Entity, health: &Health, meant: f32, dealt: f32, harm: Harm, at: Vec2, dir: Vec2, continuous: bool) {
    if meant <= 0.0 || health.hearts.is_some() { return; }
    commands.write_message(SpellImpact { hit: Felt {
        target, meant, dealt, share: dealt / health.max.max(1.0), harm, at, dir,
        weight: (meant / 12.0).clamp(0.3, 2.0), crit: false,
    }, continuous });
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct Impacts<'w, 's> {
    sim: ResMut<'w, SimWorld>,
    sparks: ResMut<'w, Sparks>,
    reacted: MessageWriter<'w, Reacted>,
    sounds: MessageWriter<'w, crate::sound::PlaySound>,
    flares: MessageWriter<'w, crate::fx::Flare>,
    stop: ResMut<'w, crate::combat::HitStop>,
    trauma: ResMut<'w, crate::fx::Trauma>,
    q: Query<'w, 's, (&'static Kinematics, &'static mut Hurt, Option<&'static Bleeds>, Has<LocalPlayer>, &'static Health, Option<&'static super::animation::Animator>)>,
}

pub fn spells(mut events: MessageReader<SpellImpact>, mut fx: Impacts) {
    for event in events.read() {
        fx.show(&event.hit, event.continuous);
    }
}

pub fn react(mut events: MessageReader<Felt>, mut fx: Impacts) {
    for f in events.read() {
        fx.show(f, false);
    }
}

fn sustained(until: &mut [u64; Harm::ALL.len()], kind: Harm, tick: u64) -> bool {
    let expiry = &mut until[kind as usize];
    let ongoing = *expiry != 0 && tick <= *expiry;
    *expiry = tick.saturating_add(10);
    ongoing
}

impl Impacts<'_, '_> {
    fn show(&mut self, f: &Felt, continuous: bool) {
        use crate::sound::PlaySound;
        let Ok((k, mut h, bleeds, player, health, anim)) = self.q.get_mut(f.target) else { return };
        let reaction = reaction(f.meant, f.dealt);
        h.shown += f.dealt.max(0.0);
        let dir = f.dir.normalize_or(Vec2::X);
        if continuous {
            let tick = self.sim.world.tick();
            let ongoing = sustained(&mut h.streams, f.harm, tick);
            if f.dealt > 0.0 {
                h.pulse = PULSE;
                h.pulse_color = color_of(f.harm);
            } else if f.dealt < 0.0 {
                h.glow = GLOW;
                h.glow_color = color_of(f.harm);
                h.dry = DRY;
            }
            if ongoing {
                if tick.is_multiple_of(8) && f.dealt > 0.0 && !physical(f.harm) {
                    elemental(&mut self.sparks, f, dir, 2);
                }
                return;
            }
        }
        self.reacted.write(Reacted { target: f.target, reaction, harm: f.harm, share: f.share });
        if reaction == Reaction::Absorbed {
            h.glow = GLOW;
            h.glow_color = color_of(f.harm);
            h.dry = DRY;
            let mut e = DRANK.clone();
            e.colors = vec![(255, 255, 255), color_of(f.harm)];
            self.sparks.emit(&e, e.count as usize, k.body.pos, Vec2::Y, Vec2::ZERO);
            self.sounds.write(PlaySound::at("drink", f.at).volume(0.7).pitch(0.8));
            return;
        }

        let resisted = reaction == Reaction::Resisted;
        let weakness = f.meant > 0.0 && f.dealt >= f.meant * 1.25;
        let metal = health.ward.armor >= crate::creatures::ARMOR_HALF * 0.5;
        let kind = anim.and_then(|a| a.def.kind.as_deref());
        let count = 4 + (f.share.clamp(0.0, 0.6) * 12.0) as usize;
        // Dark iron needs a little incident light for the tint to catch.
        // A normal flare respects occlusion and never opens the vision mask.
        if !player && f.dealt > 0.0 {
            let color = if !physical(f.harm) {
                let (r, g, b) = color_of(f.harm);
                [r, g, b].map(|v| v as f32 / 510.0)
            } else if metal || kind == Some("construct") {
                [0.55, 0.48, 0.40]
            } else {
                [0.34, 0.22, 0.17]
            };
            self.flares.write(crate::fx::Flare { at: f.at, color, life: 0.085 });
        }
        let sound = if f.dealt <= 0.0 {
            self.sparks.emit(&DULL, 6, f.at, -dir, Vec2::ZERO);
            "resist_tink"
        } else if !physical(f.harm) {
            elemental(&mut self.sparks, f, dir, count + 2);
            match f.harm {
                Harm::Fire | Harm::Acid => "sizzle",
                Harm::Storm => "zap",
                Harm::Frost => "frost_set",
                _ => "wisp_fire",
            }
        } else {
            if metal || kind == Some("construct") {
                self.sparks.emit(&DULL, count + 2, f.at, -dir, Vec2::Y * 25.0);
            } else if kind == Some("undead") {
                self.sparks.emit(&CHIPS, count, f.at, dir, Vec2::Y * 28.0);
            } else if kind == Some("spirit") {
                self.sparks.emit(&DRANK, count, f.at, Vec2::Y, dir * 30.0);
            }
            if player {
                match (metal, resisted) {
                    (true, true) => "resist_tink",
                    (true, false) => "armor_clang",
                    _ => "hit",
                }
            } else {
                let material = crate::sound::synth::Strike::for_body(anim.map(|a| a.def.as_ref()), metal);
                crate::sound::hooks::hit_name(material)
            }
        };
        let (loud, pitch) = if !player && f.dealt > 0.0 && physical(f.harm) {
            strike_mix(f, resisted, continuous)
        } else {
            let loud = (0.6 + f.weight * 0.3).min(1.3) * if resisted || continuous { 0.66 } else { 1.0 };
            let pitch = (1.12 - f.share * 0.9).clamp(0.72, 1.12) * if f.crit { 0.9 } else { 1.0 };
            (loud, pitch)
        };
        self.sounds.write(PlaySound::at(sound, f.at).volume(loud).pitch(pitch));
        if f.dealt <= 0.0 { return; }
        h.flash.strike(f.share, resisted, f.crit || weakness);
        h.crit |= f.crit;
        if physical(f.harm) && let Some(&Bleeds(blood, much)) = bleeds {
            let cut = match f.harm { Harm::Slash => 1.35, Harm::Pierce => 0.68, _ => 0.82 };
            let mult = if resisted { 0.32 } else if weakness || f.crit { 1.45 } else { 1.0 };
            spray(&mut self.sim, f.at, dir, blood, (f.share * cut * mult).min(1.0), much);
        }
        if !player && !continuous && (f.crit || weakness) {
            if f.crit {
                self.sparks.emit(&CRIT_FLASH, 7, f.at, dir, Vec2::ZERO);
                self.sparks.emit(&CRIT_FLASH, 4, f.at, dir.perp(), Vec2::ZERO);
                self.sparks.emit(&CRIT_FLASH, 4, f.at, -dir.perp(), Vec2::ZERO);
            } else {
                self.sparks.emit(&WEAK_BURST, 7, f.at, dir, Vec2::ZERO);
            }
            self.sounds.write(PlaySound::at(if f.crit { "crit" } else { "weak_crunch" }, f.at));
            self.stop.hit(if f.crit { 0.055 } else { 0.042 });
            self.trauma.0 = (self.trauma.0 + 0.10).min(1.0);
        }
    }
}

/// Let the weapon set the weight. Basing pitch on the fraction of HP lost
/// made a light tap on a bat sound heavier than cleaving a boss.
fn strike_mix(f: &Felt, resisted: bool, continuous: bool) -> (f32, f32) {
    let weight = f.weight.clamp(0.0, 2.5);
    let loud = (0.78 + 0.18 * weight).min(1.12) * if continuous { 0.66 } else if resisted { 0.82 } else { 1.0 };
    let attack = match f.harm {
        Harm::Pierce => 1.10,
        Harm::Blunt => 0.88,
        _ => 1.0,
    };
    let pitch = attack * (1.08 - 0.08 * weight) * if f.crit { 0.93 } else { 1.0 };
    (loud, pitch)
}

fn elemental(sparks: &mut Sparks, f: &Felt, dir: Vec2, n: usize) {
    let mut e = DULL.clone();
    e.colors = vec![color_of(f.harm), (240, 244, 255), color_of(f.harm)];
    let axis = match f.harm {
        Harm::Fire => { e.gravity = -160.0; e.speed = 72.0; Vec2::Y }
        Harm::Frost => { e.gravity = 260.0; e.size = 1.7; dir }
        Harm::Storm => { e.speed = 230.0; e.life = (0.04, 0.13); e.spread = std::f32::consts::PI; dir }
        _ => { e.gravity = -35.0; -dir }
    };
    sparks.emit(&e, n, f.at, axis, Vec2::ZERO);
}

static CHIPS: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter {
    colors: vec![(230, 218, 182), (147, 137, 118), (191, 180, 146)],
    life: (0.15, 0.36), size: 1.5, speed: 95.0, gravity: 440.0, glow: false,
    ..DULL.clone()
});

/// A death is a single, larger gesture. The corpse and its inventory
/// still belong to lay_out, and goo releases its own simulated liquid.
pub fn finish(
    mut deaths: MessageReader<crate::creatures::Died>,
    mut sparks: ResMut<Sparks>,
    mut flares: MessageWriter<crate::fx::Flare>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
) {
    use crate::sound::PlaySound;
    for d in deaths.read() {
        if d.empty { continue; }
        let at = d.body.pos;
        let carry = d.body.vel.clamp_length_max(140.0) * 0.36;
        let kind = d.def.kind.as_deref();
        if kind == Some("spirit") {
            // Pull a ragged halo through the centre of the vanished body.
            let mist = Emitter {
                colors: vec![(211, 239, 255), (129, 165, 214), (87, 84, 136)],
                life: (0.19, 0.36), gravity: 0.0, speed: 0.0, drag: 0.0,
                size: 1.6, jitter: 0.0, ..DULL.clone()
            };
            for i in 0..24 {
                let offset = Vec2::from_angle(i as f32 * 2.4) * (d.body.half + Vec2::splat(9.0));
                sparks.emit(&mist, 2, at + offset, Vec2::Y, -offset * 4.6);
            }
            sparks.emit(&DRANK, 9, at, Vec2::Y, Vec2::ZERO);
            flares.write(crate::fx::Flare { at, color: [0.33, 0.54, 0.85], life: 0.25 });
        } else if d.fatal == Some(Harm::Frost) {
            let ice = Emitter {
                colors: vec![(218, 248, 255), (129, 200, 241), (74, 133, 194)],
                size: 1.7, speed: 165.0, spread: 1.45, glow: false, ..CHIPS.clone()
            };
            for i in 0..8 {
                let axis = Vec2::from_angle(i as f32 * std::f32::consts::FRAC_PI_4);
                sparks.emit(&ice, 4, at + axis * d.body.half * 0.72, axis, carry + Vec2::Y * 45.0);
            }
            flares.write(crate::fx::Flare { at, color: [0.4, 0.78, 1.0], life: 0.24 });
            sounds.write(PlaySound::at("frost_set", at).pitch(0.6));
            sounds.write(PlaySound::at("break", at).pitch(1.45).volume(0.7));
        } else if d.charred {
            let embers = Emitter {
                colors: vec![(255, 188, 91), (208, 80, 33), (84, 54, 47)],
                speed: 95.0, spread: 1.6, jitter: 7.0, ..DRANK.clone()
            };
            for i in -2..=2 {
                sparks.emit(&embers, 5, at + Vec2::Y * (i as f32 * d.body.half.y * 0.41), Vec2::Y, carry);
            }
            flares.write(crate::fx::Flare { at, color: [0.96, 0.48, 0.14], life: 0.34 });
            sounds.write(PlaySound::at("sizzle", at).pitch(0.7));
        } else if kind == Some("undead") && (d.rising.is_some() || d.def.rises.is_none()) {
            sparks.emit(&CHIPS, 17, at, Vec2::Y, carry);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weapon_weight_and_attack_shape_the_impact_even_on_a_boss() {
        let mut hit = Felt {
            target: Entity::PLACEHOLDER, meant: 12.0, dealt: 9.0, share: 0.2,
            harm: Harm::Slash, at: Vec2::ZERO, dir: Vec2::X, weight: 1.0, crit: false,
        };
        let (volume, pitch) = strike_mix(&hit, false, false);
        hit.share = 0.005;
        assert_eq!(strike_mix(&hit, false, false), (volume, pitch));
        hit.harm = Harm::Pierce;
        let (glance, point) = strike_mix(&hit, true, false);
        assert!(glance > 0.0 && glance < volume && point > pitch);
        hit.harm = Harm::Blunt;
        hit.weight = 2.0;
        let (heavy, hammer) = strike_mix(&hit, false, false);
        assert!(heavy > volume && hammer < pitch);
    }

    #[test]
    fn resisted_damage_still_flashes_with_a_short_warm_then_red_decay() {
        let mut flash = Flash::default();
        flash.strike(0.0, true, false);
        assert!(flash.color(0.01).is_none());
        let mut armor = Health::new(100.0);
        armor.ward.armor = 44.0;
        let got = armor.harm(10.0, Harm::Slash);
        assert_eq!(reaction(10.0, got), Reaction::Resisted);
        flash.strike(got / armor.max, true, false);
        let warm = flash.color(0.02).unwrap().to_linear();
        let red = flash.color(0.08).unwrap().to_linear();
        assert!(warm.green > 1.0 && warm.blue > 1.0);
        assert!(red.red > 1.0 && red.green < 1.0);
        assert!(flash.color(0.0).is_none());
        flash.strike(0.5, false, true);
        assert!(flash.span <= 0.091);
        assert!(flash.color(0.12).unwrap().to_linear().red > warm.red);
        assert!(flash.color(0.0).is_none());
    }

    #[test]
    fn a_stream_has_one_onset_and_rearms_after_a_gap() {
        let mut stream = [0; Harm::ALL.len()];
        assert!(!sustained(&mut stream, Harm::Fire, 0));
        for tick in 1..90 {
            assert!(sustained(&mut stream, Harm::Fire, tick));
        }
        assert!(!sustained(&mut stream, Harm::Fire, 115));
        assert!(!sustained(&mut stream, Harm::Frost, 116));
        assert!(sustained(&mut stream, Harm::Fire, 117));
    }

    #[test]
    fn finishing_element_survives_late_damage() {
        let mut h = Health::new(10.0);
        h.harm(3.0, Harm::Slash);
        assert_eq!(h.fatal, None);
        h.harm(7.0, Harm::Frost);
        h.harm(1.0, Harm::Fire);
        assert_eq!(h.fatal, Some(Harm::Frost));
    }
}
