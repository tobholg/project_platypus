//! Wrapped in web (a spider's wad of it, `moves::web`'s `wrap`): it can
//! hardly move, but it can fight: a couple of attacks (a swing, a shot, a
//! spell) tears it off, a blow it takes tears it as one of them does, each jump, dash or turn of the keys loosens it, and
//! fire burns it away. It comes apart by itself before long; after, no web
//! holds a while.

use bevy::prelude::*;

use crate::creatures::{Controls, Kinematics};

/// A wad of web has struck it: held this long at most (s).
#[derive(Message, Clone, Copy, Debug)]
pub struct Wrapped {
    pub who: Entity,
    pub secs: f32,
}

#[derive(Component, Debug)]
pub struct Webbed {
    /// Held this long yet, and at first (s).
    pub left: f32,
    pub whole: f32,
    /// Attacks it took so far; since the last of them (s).
    pub torn: u32,
    since: f32,
    /// No web takes hold for this long (s).
    safe: f32,
    last: (bool, bool, f32),
    /// Its blade live last tick (each stroke counts once).
    swinging: bool,
}

impl Webbed {
    pub fn held(&self) -> bool {
        self.left > 0.0
    }

    /// How much of it's still on (0..1).
    pub fn share(&self) -> f32 {
        (self.left / self.whole.max(0.01)).min(1.0 - self.torn as f32 / ATTACKS as f32 * 0.7).clamp(0.0, 1.0)
    }

    /// How fast it still goes.
    pub fn speed(&self) -> f32 {
        if self.held() { WADES } else { 1.0 }
    }
}

const DT: f32 = (1.0 / crate::world::TICK_HZ) as f32;
/// Held, it goes at this share of its speed.
const WADES: f32 = 0.1;
/// This many attacks tear it off; two aren't told apart nearer than this
/// (s); a press loosens it this much (s).
pub const ATTACKS: u32 = 2;
const APART: f32 = 0.25;
const LOOSENS: f32 = 0.15;
/// Torn off, no web holds this long (s).
const SAFE: f32 = 5.0;

fn shreds(count: f32) -> crate::magic::runes::Emitter {
    crate::magic::runes::Emitter {
        count,
        life: (0.4, 1.0),
        colors: vec![(236, 234, 226), (196, 198, 206), (168, 170, 178)],
        speed: 70.0,
        spread: 3.1,
        gravity: 90.0,
        drag: 2.6,
        size: 1.2,
        jitter: 7.0,
        glow: false,
    }
}

#[allow(clippy::type_complexity)]
pub(crate) fn wrap(
    mut commands: Commands,
    mut wrapped: MessageReader<Wrapped>,
    mut hits: MessageReader<crate::combat::Hit>,
    mut casts: MessageReader<crate::magic::SpellCastFired>,
    arrows: Query<&crate::archery::Arrow, Added<crate::archery::Arrow>>,
    mut q: Query<(Entity, &mut Webbed, &Kinematics, &Controls, Has<crate::creatures::body::elements::Burning>, Option<&crate::combat::Swing>)>,
    there: Query<(), (With<Kinematics>, Without<crate::death::SleepingHealth>)>,
    (mut sounds, mut sparks): (MessageWriter<crate::sound::PlaySound>, ResMut<crate::vfx::Sparks>),
) {
    for w in wrapped.read() {
        if let Ok((_, mut on, k, ..)) = q.get_mut(w.who) {
            if on.held() || on.safe > 0.0 {
                continue;
            }
            (on.left, on.whole, on.torn, on.since) = (w.secs, w.secs, 0, 9.0);
            sounds.write(crate::sound::PlaySound::at("silk", k.body.pos).pitch(0.7));
        } else if there.contains(w.who) {
            commands.entity(w.who).insert(Webbed { left: w.secs, whole: w.secs, torn: 0, since: 9.0, safe: 0.0, last: (true, true, 0.0), swinging: true });
        }
    }
    // (What was done, not asked for: a held button asks every tick.)
    let mut fights: Vec<Entity> = casts.read().map(|c| c.by).collect();
    // (And a blow on them, not what burns or poisons them.)
    fights.extend(hits.read().filter(|h| h.damage > 0.0 && h.by.is_some_and(|b| b != h.target)).map(|h| h.target));
    fights.extend(arrows.iter().map(|a| a.shooter()));
    for (e, mut w, k, c, burning, swing) in &mut q {
        let at = k.body.pos;
        let live = swing.is_some_and(|s| s.live);
        let swung = live && !w.swinging;
        w.swinging = live;
        let x = if c.0.move_x.abs() > 0.3 { c.0.move_x.signum() } else { w.last.2 };
        let pressed = (c.0.jump && !w.last.0) as u8 + (c.0.dash && !w.last.1) as u8 + (x != w.last.2) as u8;
        w.last = (c.0.jump, c.0.dash, x);
        if !w.held() {
            w.safe -= DT;
            if w.safe <= 0.0 {
                commands.entity(e).remove::<Webbed>();
            }
            continue;
        }
        w.since += DT;
        if (swung || fights.contains(&e)) && w.since > APART {
            w.since = 0.0;
            w.torn += 1;
            sounds.write(crate::sound::PlaySound::at("silk", at).pitch(1.4));
            sparks.emit(&shreds(10.0), 10, at, Vec2::Y, Vec2::ZERO);
        }
        if pressed > 0 {
            w.left -= LOOSENS * pressed as f32;
            sparks.emit(&shreds(3.0), 3, at, Vec2::Y, Vec2::ZERO);
        }
        w.left -= DT;
        if w.left <= 0.0 || w.torn >= ATTACKS || burning {
            (w.left, w.safe) = (0.0, SAFE);
            sounds.write(crate::sound::PlaySound::at("snap", at).pitch(1.8).volume(0.7));
            sparks.emit(&shreds(22.0), 22, at, Vec2::Y, Vec2::ZERO);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Held never frustratingly long: two attacks and it's off, well before
    /// it comes apart by itself; and then nothing holds for longer than it
    /// did.
    #[test]
    fn two_attacks_tear_it_off() {
        let w = Webbed { left: 2.2, whole: 2.2, torn: 0, since: 0.0, safe: 0.0, last: (false, false, 0.0), swinging: false };
        assert!(w.held() && w.speed() < 0.2 && w.share() == 1.0);
        assert!(ATTACKS == 2 && ATTACKS as f32 * APART < 0.6 && SAFE > 2.0 * w.whole);
    }
}
