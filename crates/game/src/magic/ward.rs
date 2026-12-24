//! What turns magic back. While a creature has a `Warded` up (its own code
//! puts it there, a tick at a time), whatever's cast at it and comes to
//! the edge of that goes back at whoever cast it, and is the creature's
//! now: bolts and orbs the way they came, a ray along its own line, a
//! stream and a stroke of lightning likewise. A gun's shot isn't magic,
//! nor is an arrow or a blade.
//!
//! What was met, and where, is told (`Wards::met`), for it to show.

use std::sync::Arc;

use bevy::prelude::*;

use super::runes::{Cast, Payload};
use crate::creatures::Team;

/// Round whom, where, how far out.
#[derive(Clone, Copy, Debug)]
pub struct Warded {
    pub who: Entity,
    pub at: Vec2,
    pub r: f32,
}

/// Something turned back: whose ward, where on it, what colour.
#[derive(Clone, Copy, Debug)]
pub struct Met {
    pub who: Entity,
    pub at: Vec2,
    pub color: (u8, u8, u8),
    /// It goes on (a ray, a stream): shown once in a while, not each tick.
    pub steady: bool,
}

#[derive(Resource, Default)]
pub struct Wards {
    pub up: Vec<Warded>,
    pub met: Vec<Met>,
    /// What a ray or a stream turned back has come to on whoever's holding
    /// it, not yet dealt: hearts go by blows, and a tick of it's none.
    owed: f32,
    /// Where spells have just gone off (and when): those blasts are magic,
    /// a bomb's isn't.
    blasts: Vec<(Vec2, u64)>,
}

/// So much of what goes on lands at once.
const LUMP: f32 = 12.0;

impl Wards {
    /// Where a way from `a` to `b` first comes into somebody's ward, if
    /// they aren't the caster, nor on their side: whose it is.
    pub fn crossed(&self, a: Vec2, b: Vec2, caster: Entity, side: Option<Team>, teams: &Query<&Team>) -> Option<(Entity, Vec2)> {
        self.up
            .iter()
            .filter(|w| w.who != caster && !teams.get(w.who).ok().zip(side).is_some_and(|(t, me)| t.allied(me)))
            .filter_map(|w| Some((w.who, enters(a, b, w.at, w.r)?)))
            .min_by(|x, y| x.1.distance(a).total_cmp(&y.1.distance(a)))
    }

    pub(super) fn went_off(&mut self, at: Vec2, tick: u64) {
        self.blasts.push((at, tick));
    }

    /// Whether a blast here was a spell's.
    pub fn cast(&self, at: Vec2) -> bool {
        self.blasts.iter().any(|(p, _)| p.distance(at) < 6.0)
    }

    pub fn forget(&mut self, tick: u64) {
        self.blasts.retain(|(_, t)| tick.saturating_sub(*t) < 12);
    }

    pub fn has(&self, who: Entity) -> bool {
        self.up.iter().any(|w| w.who == who)
    }

    /// So much more of a ray or a stream, turned back onto its own caster:
    /// what of it lands now.
    pub(super) fn owe(&mut self, more: f32) -> f32 {
        self.owed += more;
        if self.owed >= LUMP { std::mem::take(&mut self.owed) } else { 0.0 }
    }
}

/// Where a way from `a` to `b` comes into a circle (at once, if it starts
/// in it).
fn enters(a: Vec2, b: Vec2, c: Vec2, r: f32) -> Option<Vec2> {
    let (d, f) = (b - a, a - c);
    if f.length_squared() <= r * r {
        return Some(a);
    }
    let (qa, qb, qc) = (d.length_squared(), 2.0 * f.dot(d), f.length_squared() - r * r);
    let disc = qb * qb - 4.0 * qa * qc;
    if qa < 1e-6 || disc < 0.0 {
        return None;
    }
    let t = (-qb - disc.sqrt()) / (2.0 * qa);
    (0.0..=1.0).contains(&t).then(|| a + d * t)
}

/// Which way a bolt goes back: the way it came; one that doesn't fall, a
/// little toward where its caster is by now. (Keep moving, and it misses.)
pub(super) fn back(vel: Vec2, falls: bool, at: Vec2, caster: Option<Vec2>) -> Vec2 {
    let way = -vel;
    let Some(to) = caster.filter(|_| !falls) else { return way };
    let toward = (to - at).normalize_or(way.normalize_or(Vec2::X));
    (way.normalize_or(toward) * 0.65 + toward * 0.35).normalize_or(toward) * vel.length()
}

/// A cast as it comes back: it eats no walls on the way.
pub(super) fn turned(cast: &Cast) -> Arc<Cast> {
    let mut c = cast.clone();
    c.payloads.retain(|p| !matches!(p, Payload::Vaporise { .. } | Payload::Shatter { .. }));
    Arc::new(c)
}

/// Whether it does something to whoever cast it (a blink, a change of
/// places): it stays theirs, turned back or not.
pub(super) fn personal(cast: &Cast) -> bool {
    cast.payloads.iter().any(|p| matches!(p, Payload::Blink | Payload::Swap))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_meets_a_ward_at_its_near_edge() {
        let c = Vec2::new(100.0, 0.0);
        assert_eq!(enters(Vec2::ZERO, Vec2::new(200.0, 0.0), c, 30.0), Some(Vec2::new(70.0, 0.0)));
        assert_eq!(enters(Vec2::ZERO, Vec2::new(60.0, 0.0), c, 30.0), None, "short of it");
        assert_eq!(enters(Vec2::new(0.0, 40.0), Vec2::new(200.0, 40.0), c, 30.0), None, "over it");
        assert_eq!(enters(Vec2::new(90.0, 0.0), Vec2::new(200.0, 0.0), c, 30.0), Some(Vec2::new(90.0, 0.0)), "from in it: at once");
        assert_eq!(enters(Vec2::new(200.0, 0.0), Vec2::new(300.0, 0.0), c, 30.0), None, "going away");
    }

    #[test]
    fn a_bolt_goes_back_the_way_it_came_and_a_step_aside_is_out_of_it() {
        let v = Vec2::new(400.0, 0.0);
        let still = back(v, false, Vec2::new(200.0, 0.0), Some(Vec2::ZERO));
        assert!((still - Vec2::new(-400.0, 0.0)).length() < 1.0, "{still}");
        // Jumped 60 up since: it passes well under.
        let moved = back(v, false, Vec2::new(200.0, 0.0), Some(Vec2::new(0.0, 60.0)));
        let at = moved * (200.0 / -moved.x);
        assert!((at.y - 60.0).abs() > 29.0, "at them it's {:.0} up", at.y);
        assert_eq!(back(Vec2::new(300.0, -90.0), true, Vec2::ZERO, Some(Vec2::Y)), Vec2::new(-300.0, 90.0), "an orb: back along its own arc");
    }

    #[test]
    fn what_goes_on_lands_in_lumps() {
        let mut w = Wards::default();
        let blows = (0..120).filter(|_| w.owe(0.35) > 0.0).count();
        assert_eq!(blows, 3, "two seconds of a fire ray");
    }
}
