//! The harpsichord, up in the musicians' gallery, playing by itself; and
//! the guests under it, dancing (`household::Guest`), for as long as it
//! does. Its music's in the world: heard from where it stands, louder as
//! you come. Its tune's written down here, a bar at a time.
//!
//! It stops when it's meddled with, or when somebody lays a hand on one of
//! the dancers. Then nobody in the ballroom's dancing any more.

use bevy::prelude::*;

use super::{FREED, Hands, Manor, RUNG, WOKEN};
use crate::craft::{Crafting, Station};
use crate::creatures::Kinematics;
use crate::creatures::player::LocalPlayer;
use crate::progress::Progress;
use crate::sound::PlaySound;
use crate::world::SimWorld;

/// A bar (s): the guests turn once to it (their `waltz` clip's as long).
pub const BAR: f32 = 1.8;
/// Heard this far off (cells), and no further.
const HEARD: f32 = 640.0;

/// The harpsichord's stopped from this near (cells).
pub const KEYS_REACH: f32 = 26.0;

/// The dance, as it stands.
#[derive(Resource, Default)]
pub struct Ball {
    /// The music's playing.
    pub playing: bool,
    /// When it was broken off (`Time::elapsed_secs`).
    pub broke: Option<f32>,
    /// Someone's broken it: seen to next frame.
    pub breaking: bool,
    beat: f32,
}

impl Ball {
    pub fn break_off(&mut self) {
        self.breaking = true;
    }
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Ball>().add_systems(Update, play);
}

/// The waltz, in eighths: (which eighth of the bar, semitones over the
/// tonic, an octave up) for the right hand; the left's a bass and a chord
/// (semitones). A minor, sixteen bars, round and round.
type Bar = (&'static [(u8, i8)], i8, [i8; 3]);
const TUNE: [Bar; 16] = [
    (&[(0, 12), (4, 11), (5, 12)], 0, [12, 15, 19]),
    (&[(0, 16), (4, 15)], 0, [12, 15, 19]),
    (&[(0, 14), (2, 12), (4, 11)], -5, [11, 14, 17]),
    (&[(0, 12)], 0, [12, 15, 19]),
    (&[(0, 17), (4, 15), (5, 17)], 5, [12, 17, 20]),
    (&[(0, 20), (4, 19)], 5, [12, 17, 20]),
    (&[(0, 19), (2, 17), (4, 15)], 0, [12, 15, 19]),
    (&[(0, 14)], -5, [11, 14, 17]),
    (&[(0, 15), (2, 19), (4, 24)], 3, [10, 15, 19]),
    (&[(0, 22), (4, 20)], -2, [10, 14, 17]),
    (&[(0, 20), (2, 19), (4, 17)], -4, [12, 15, 20]),
    (&[(0, 19)], 3, [10, 15, 19]),
    (&[(0, 17), (2, 15), (4, 14)], 5, [12, 17, 20]),
    (&[(0, 15), (2, 14), (4, 12)], 0, [12, 15, 19]),
    (&[(0, 11), (2, 14), (4, 17)], -5, [11, 14, 17]),
    (&[(0, 12)], 0, [12, 15, 19]),
];

/// The notes that fall in this eighth (which, from the start): the voice's
/// sample, how much higher than it, how loud.
fn notes(eighth: u32) -> Vec<(&'static str, f32, f32)> {
    let (bar, at) = (TUNE[(eighth / 6) as usize % TUNE.len()], (eighth % 6) as u8);
    let up = |semis: i8| 2f32.powf(semis as f32 / 12.0);
    let mut out: Vec<(&'static str, f32, f32)> = bar.0.iter().filter(|(e, _)| *e == at).map(|(_, s)| ("harpsichord", up(s - 12) * 2.0, 1.0)).collect();
    // (440's the middle one; the left hand's below it, off a lower string.)
    match at {
        0 => out.push(("harpsichord_low", up(bar.1) * 220.0 / 146.83 * 0.5, 0.9)),
        2 | 4 => out.extend(bar.2.iter().map(|&s| ("harpsichord", up(s - 12), 0.34))),
        _ => {}
    }
    out
}

fn play(
    time: Res<Time>,
    hands: Hands,
    sim: Res<SimWorld>,
    manor: Res<Manor>,
    crafting: Option<Res<Crafting>>,
    mut ball: ResMut<Ball>,
    mut stations: Query<(&mut Station, &Kinematics), Without<LocalPlayer>>,
    mut player: Query<&mut Progress, With<LocalPlayer>>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let (Some(at), Some(me), Ok(mut progress)) = (manor.place(&sim, "music"), hands.me(), player.single_mut()) else {
        *ball = Ball::default();
        return;
    };
    let at = at + Vec2::Y * 22.0;
    let over = [WOKEN, RUNG, FREED].iter().any(|d| progress.done.contains(*d));
    let mut stop = std::mem::take(&mut ball.breaking);
    let kind = crafting.and_then(|c| c.station("harpsichord"));
    for (mut s, k) in &mut stations {
        if Some(s.kind) == kind {
            stop |= std::mem::take(&mut s.bypass_change_detection().struck) || hands.using(k.body.pos, k.body.half, KEYS_REACH);
        }
    }
    if stop && !progress.done.contains(WOKEN) && !progress.done.contains(FREED) {
        info!("manor: the music stops");
        progress.done.insert(WOKEN.into());
        ball.broke = Some(time.elapsed_secs());
        sounds.write(PlaySound::at("strings_break", at));
        for s in [0i8, 1, 6, 7, 13] {
            sounds.write(PlaySound::at("harpsichord_low", at).pitch(2f32.powf(s as f32 / 12.0)).volume(0.8));
        }
    }
    ball.playing = !over && !stop && me.distance(at) < HEARD;
    if !ball.playing {
        return;
    }
    let eighth = BAR / 6.0;
    let was = (ball.beat / eighth) as u32;
    ball.beat += time.delta_secs().min(0.1);
    let now = (ball.beat / eighth) as u32;
    if now == was {
        return;
    }
    // (Out of tune, a little, and not twice the same; now and then a note's
    // not there: a quill gone.)
    let roll = |n: u64| platypus_sim::rng::hash(&[now as u64, n, 0x3A1]) % 1000;
    // (Ear and distance: `PlaySound::at` fades it; through the floors, more.)
    let near = (1.0 - me.distance(at) / HEARD).clamp(0.0, 1.0);
    for (i, (name, pitch, loud)) in notes(now).into_iter().enumerate() {
        if roll(i as u64) < 45 {
            continue;
        }
        let sour = 1.0 + (roll(40 + i as u64) as f32 / 1000.0 - 0.5) * 0.012;
        sounds.write(PlaySound::at(name, at).pitch(pitch * sour).volume(loud * (0.35 + 0.65 * near)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every bar has its tune, its bass and its two chords, and all of it's
    /// where a harpsichord has keys.
    #[test]
    fn the_waltz_is_a_waltz() {
        for bar in 0..TUNE.len() as u32 {
            assert!(notes(bar * 6).len() >= 2, "bar {bar}: nothing on the first beat");
            assert!(notes(bar * 6 + 2).len() >= 3 && notes(bar * 6 + 4).len() >= 3, "bar {bar}: no after-beats");
            for e in 0..6 {
                for (name, pitch, _) in notes(bar * 6 + e) {
                    let hz = pitch * if name == "harpsichord" { 440.0 } else { 146.83 };
                    assert!((60.0..1800.0).contains(&hz), "bar {bar}: {hz} Hz");
                }
            }
        }
    }
}
