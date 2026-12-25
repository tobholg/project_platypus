//! Strake stays on his own floor. His appointment at the chapel, unlike
//! ordinary Dread behaviour, can end in conversation, mercy or a kill.
use super::*;
use crate::{
    boss::Boss,
    combat::Hit,
    converse::{Begin, Converse},
    creatures::{Disguised, Harm, Health, body::animation::Animator, player::LocalPlayer},
    manor::{self, Manor, Wronged},
    progress::Progress,
    sound::PlaySound,
};
const PASS: &str = "strake:pass";
const CHALLENGE: &str = "strake:challenge";
const GIFT: &str = "strake:gift";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Act {
    #[default]
    Sit,
    Watch,
    Rise,
    Guard,
    Wind,
    HighWind,
    Low,
    High,
    Lift,
    Fall,
    Reach,
    Cast,
    Reel,
    Brace,
    Rush,
    Skid,
    MillWind,
    Mill,
    Fist,
    Buried,
    Stumble,
    Crack,
    Yield,
    Released,
}
use Act::*;

#[derive(Component, Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Captain {
    #[serde(skip)]
    act: Act,
    #[serde(skip)]
    t: f32,
    #[serde(skip)]
    home: Option<Vec2>,
    #[serde(skip)]
    bare: bool,
    #[serde(skip)]
    sequence: usize,
    #[serde(skip)]
    cooldown: [f32; 7],
    #[serde(skip)]
    last_attack: Act,
    #[serde(skip)]
    combo: u8,
    #[serde(skip)]
    provoked: bool,
    #[serde(skip)]
    pause: f32,
    #[serde(skip)]
    facing: f32,
    #[serde(skip)]
    from: Vec2,
    #[serde(skip)]
    to: Vec2,
    #[serde(skip)]
    lane: f32,
    #[serde(skip)]
    away: f32,
    #[serde(skip)]
    talked: bool,
}
impl Captain {
    fn enter(&mut self, next: Act) {
        self.act = next;
        self.t = 0.;
        debug!("Strake: {next:?}");
    }
    pub(crate) fn rushing(&self) -> bool {
        self.act == Rush
    }

    fn waiting(&self) -> bool {
        matches!(self.act, Sit | Watch | Rise)
    }
    // Physical blows on the braced arm glance off. Leave a last breath
    // for the choice of mercy, then allow a deliberate finishing blow.
    pub(crate) fn damage(
        &self,
        raw: f32,
        h: &Health,
        front: bool,
        hit: &Hit,
        k: &Kinematics,
        by_player: bool,
    ) -> f32 {
        if self.act == Released || self.act == Yield && (self.t < 0.65 || !by_player) {
            return 0.;
        }
        // The cap is in actual health, after resistances, including weaknesses.
        let taken = h.ward.through(hit.harm) * h.nature.of(hit.harm);
        if taken <= 0. {
            return raw;
        }
        if self.act == Yield {
            return raw.max((h.hp + 1.) / taken);
        }
        let guarded = matches!(self.act, Guard | Brace)
            && front
            && hit.at.y > k.body.pos.y - 8.
            && matches!(hit.harm, Harm::Slash | Harm::Blunt | Harm::Pierce);
        let mult = if guarded {
            0.35
        } else if self.bare {
            1.35
        } else {
            1.
        };
        (raw * mult).min((h.hp - 1.).max(0.) / taken)
    }
    pub(super) fn finished(&self) -> bool {
        matches!(self.act, Yield | Released)
    }
    pub(super) fn winding(&self) -> bool {
        matches!(self.act, Wind | HighWind | MillWind | Reach | Lift)
    }
    pub(super) fn provoke(&mut self) {
        if self.waiting() {
            self.provoked = true;
        }
    }
    pub(super) fn stagger(&mut self) {
        if !self.waiting() && !self.finished() {
            self.combo = 0;
            self.enter(Stumble);
        }
    }
    fn choose(&mut self, x: f32) -> Act {
        // Distance changes the draw, never the direction of a committed rush.
        let roll =
            platypus_sim::rng::hash(&[self.sequence as u64, x.round() as u64, self.bare as u64]);
        let available = [
            (
                Brace,
                if x > 54. {
                    if x > 91. { 9 } else { 5 }
                } else {
                    0
                },
                5.4,
            ),
            (Reach, if x > 88. { 7 } else { 0 }, 4.1),
            (Lift, if x < 118. { 5 } else { 0 }, 3.9),
            (Wind, if x < 84. { 6 } else { 0 }, 2.8),
            (HighWind, if x < 86. { 6 } else { 0 }, 2.8),
            (Fist, if x < 35. { 8 } else { 0 }, 2.6),
            (
                MillWind,
                if (30.0..139.).contains(&x) {
                    if self.bare { 8 } else { 4 }
                } else {
                    0
                },
                6.8,
            ),
        ];
        let weights: Vec<_> = available
            .iter()
            .enumerate()
            .map(|(i, &(act, w, _))| {
                if self.cooldown[i] > 0. || self.last_attack == act {
                    0u64
                } else {
                    w
                }
            })
            .collect();
        let total = weights.iter().sum::<u64>();
        if total == 0 {
            return Guard;
        }
        let mut ticket = roll % total;
        let slot = if self.sequence == 0 && x > 54. {
            0
        } else {
            weights
                .iter()
                .position(|&w| {
                    if ticket < w {
                        true
                    } else {
                        ticket -= w;
                        false
                    }
                })
                .unwrap()
        };
        let (act, _, delay) = available[slot];
        self.sequence += 1;
        self.last_attack = act;
        self.cooldown[slot] = delay;
        self.pause = if roll % 4 == 0 { 0.38 } else { 0. };
        self.combo = match act {
            Lift if self.bare => 2,
            Brace if self.bare && roll % 3 != 0 => 1,
            _ => 0,
        };
        act
    }
}

impl CustomCreature for Captain {
    const NAME: &'static str = "captain";
    fn build(app: &mut App) {
        app.add_observer(|add: On<Add, Captain>, mut commands: Commands| {
            let mut drapes = Drapes::default();
            drapes.own(
                Arc::new(ClothDef {
                    color: (119, 33, 44),
                    lining: (53, 18, 27),
                    cols: 9,
                    rows: 21,
                    gap: 2.8,
                    pin: (-14., -3., 16.),
                    torn: 0.25,
                    weight: 1.35,
                    front: false,
                    behind: 165.,
                    arc: (-16., 140.),
                }),
                add.entity.to_bits(),
            );
            commands
                .entity(add.entity)
                .insert((Disguised, Dread::default(), drapes));
        })
        .add_systems(FixedUpdate, think.in_set(CustomSet::Think))
        .add_systems(Update, settle);
    }
}

pub(super) fn play(a: &mut Animator, clip: &str, bare: bool) {
    let current = a.force.as_deref().unwrap_or("");
    if bare {
        if current.strip_prefix("bare_") != Some(clip) {
            a.play(&format!("bare_{clip}"));
        }
    } else if current != clip {
        a.play(clip);
    }
}
fn floor(k: &Kinematics) -> Vec2 {
    k.body.pos - Vec2::Y * k.body.half.y
}
fn sweep_height(high: bool) -> f32 {
    if high { 35. } else { 11. }
}
pub(super) fn sweep_hits(a: Vec2, b: Vec2, k: &Kinematics, r: f32) -> bool {
    let delta = b - a;
    let p = a + delta
        * ((k.body.pos - a).dot(delta) / delta.length_squared().max(0.0001)).clamp(0., 1.);
    ((p - k.body.pos).abs() - k.body.half)
        .max(Vec2::ZERO)
        .length_squared()
        <= r * r
}

type Knight<'a> = (
    Entity,
    &'a mut Captain,
    &'a mut Dread,
    &'a mut Kinematics,
    &'a mut Controls,
    &'a mut Health,
    &'a mut Animator,
    &'a mut Boss,
    &'a mut Drapes,
    Has<Wronged>,
);
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn think(
    mut commands: Commands,
    mut sim: ResMut<SimWorld>,
    manor: Res<Manor>,
    mut q: Query<Knight, Without<LocalPlayer>>,
    mut player: Query<(Entity, &Kinematics, &mut Progress), (With<LocalPlayer>, Without<Captain>)>,
    other: Query<(Entity, &Kinematics, &Team), (Without<Captain>, Without<LocalPlayer>)>,
    dying: Res<crate::death::Dying>,
    talk: Res<Converse>,
    mut begin: MessageWriter<Begin>,
    blades: Res<crate::combat::LiveBlades>,
    mut hits: MessageWriter<Hit>,
    mut sounds: MessageWriter<PlaySound>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut trauma: ResMut<crate::fx::Trauma>,
) {
    let Ok((me, pk, mut progress)) = player.single_mut() else {
        return;
    };

    for (e, mut a, mut d, mut k, mut c, mut h, mut anim, mut boss, mut drapes, wrong) in &mut q {
        if h.hp <= 0. {
            continue;
        }
        let feet = floor(&k);
        let home = *a.home.get_or_insert_with(|| {
            manor
                .place(&sim, "strake")
                .filter(|p| p.distance(feet) < 380.)
                .unwrap_or(feet)
        });
        let gap = pk.body.pos - k.body.pos;
        let horizontal = gap.x.abs();
        let distance = gap.length();
        let side = if gap.x < 0. { -1. } else { 1. };
        let in_hall = (floor(pk).y - home.y).abs() < 53. && (floor(pk).x - home.x).abs() < 391.;
        let sees = in_hall && manor::within(&sim, k.body.pos, pk.body.pos);
        c.0 = default();
        d.contact = None;
        d.shoulder = None;
        d.repelled = false;
        if matches!(
            a.act,
            Wind | HighWind | Lift | Reach | Low | High | Cast | Reel | Fall
        ) {
            d.sleeping = false;
        }
        a.t += DT;
        for time in &mut a.cooldown {
            *time = (*time - DT).max(0.);
        }
        if a.facing == 0. {
            a.facing = 1.;
        }
        if a.act == Guard || (a.waiting() && sees) {
            a.facing = side;
        }
        k.loco.facing = a.facing;
        let dir = Vec2::X * a.facing;
        let hand = super::super::frame_anchor(&anim, &k, "chain", "")
            .unwrap_or(feet + dir * 14. + Vec2::Y * 22.);
        d.hand = hand;
        if !d.started && a.act != Released {
            d.ball = feet + dir * 34. + Vec2::Y * 10.;
            d.ball_prev = d.ball;
            d.started = true;
        }
        if let Some(cape) = drapes.0.first_mut() {
            let lift = match a.act {
                Sit | Watch => -13.,
                Rise => -13. * (1. - a.t / 1.85).max(0.),
                Yield | Released => -16.,
                Brace => -14. * (a.t / 0.6).min(1.),
                Rush => -15.,
                Skid => -14. * (1. - a.t / 0.56).max(0.),
                _ => 0.,
            };
            Arc::make_mut(&mut cape.def).pin = (-14., -4., 16. + lift);
        }
        if progress.done.contains(PASS) || progress.done.contains(manor::FREED) {
            if a.act != Released {
                a.enter(Released);
                commands.entity(e).insert(Disguised);
            }
            boss.laid = true;
            boss.fighting = false;
            d.started = false;
            h.hp = h.max;
            let gone = progress.done.contains(manor::FREED);
            if gone && !progress.done.contains(PASS) {
                progress.done.insert(PASS.into());
            }
            if !gone && (home.x - feet.x).abs() > 5. {
                a.facing = (home.x - feet.x).signum();
                k.loco.facing = a.facing;
            }
            if gone
                && sim.world.is_solid(CellPos::from_world(home.x, home.y - 2.))
                && feet.distance(home) > 1.
            {
                k.body.pos = home + Vec2::Y * k.body.half.y;
                k.prev_pos = k.body.pos;
                k.body.vel = Vec2::ZERO;
                a.facing = 1.;
            }
            if (home.x - feet.x).abs() > 5. && !gone {
                c.0.move_x = a.facing;
                play(&mut anim, "run", a.bare);
            } else {
                play(
                    &mut anim,
                    if gone { "empty" } else { "yield" },
                    a.bare && !gone,
                );
                if gone {
                    drapes.0.clear();
                }
            }
            continue;
        }
        if a.waiting() {
            boss.laid = true;
            // Dialogue actions run as a line begins. Don't consume the
            // challenge until the last line closes and control is returned.
            if talk.talking() {
                hang_ball(&sim, &mut d, feet.y);
                continue;
            }
            let challenged = progress.done.remove(CHALLENGE);
            let attacked =
                std::mem::take(&mut a.provoked) || manor::struck(&mut h, wrong, distance);
            if challenged || attacked {
                a.enter(Guard);
                a.t = 0.;
                boss.laid = false;
                boss.fighting = true;
                commands.entity(e).remove::<(Disguised, Wronged)>();
            } else {
                hang_ball(&sim, &mut d, feet.y);
                if !sees || distance > 185. {
                    a.talked = false;
                }
                match a.act {
                    Sit => {
                        play(&mut anim, "sit", false);
                        if sees && distance < 178. {
                            a.enter(Watch);
                        }
                    }
                    Watch => {
                        play(&mut anim, "watch", false);
                        if !sees {
                            a.enter(Sit);
                        } else if a.t > 0.67 {
                            a.enter(Rise);
                            sounds.write(PlaySound::at("clank", feet).pitch(0.48));
                        }
                    }
                    Rise => {
                        if a.t < 1.85 {
                            play(&mut anim, "rise", false);
                        }
                        if a.t >= 1.85 {
                            play(&mut anim, "idle", false);
                            if !sees || distance > 196. {
                                a.enter(Sit);
                            } else if !a.talked && distance < 137. {
                                a.talked = true;
                                begin.write(Begin {
                                    id: "strake".into(),
                                    with: Some(e),
                                    is: vec![],
                                });
                            } else if a.talked && (horizontal < 40. || gap.x < -12.) {
                                progress.done.insert(CHALLENGE.into());
                            }
                        }
                    }
                    _ => {}
                }
                continue;
            }
        }
        // Don't fight through either stairwell. Once out of hearing reset
        // the post, also on death. Respect a player who dug out the floor.
        if dying.0.is_some() || !in_hall && gap.y.abs() > 100. || distance > 270. {
            a.away += DT;
        } else {
            a.away = 0.;
        }
        if dying.0.is_some() || a.away > 3. || !boss.fighting {
            if sim.world.is_solid(CellPos::from_world(home.x, home.y - 2.)) {
                k.body.pos = home + Vec2::Y * k.body.half.y;
                k.prev_pos = k.body.pos;
                k.body.vel = Vec2::ZERO;
            }
            *a = Captain {
                home: Some(home),
                ..default()
            };
            h.hp = h.max;
            boss.fighting = false;
            boss.laid = true;
            commands.entity(e).insert(Disguised).remove::<Wronged>();
            *d = Dread::default();
            continue;
        }
        if h.hp <= h.max * 0.10 && a.act != Yield {
            a.enter(Yield);
            d.returned = None;

            d.snag = None;
            d.ball_prev = d.ball;
            sounds.write(PlaySound::at("clang", feet).pitch(0.45));
        } else if !a.bare && h.hp <= h.max * 0.55 && a.act != Yield {
            a.bare = true;
            a.combo = 0;
            a.enter(Crack);
            d.snag = None;
            d.ball_prev = d.ball;
            sparks.emit(
                &clang(),
                48,
                k.body.pos + Vec2::Y * 23.,
                dir,
                Vec2::splat(3.),
            );
            sounds.write(PlaySound::at("armor_smash", feet).pitch(0.78));
            trauma.0 = (trauma.0 + 0.3).min(1.);
        }
        let t = a.t;
        let act = a.act;
        let bare = a.bare;
        let hold = |an: &mut Animator, s: &str| play(an, s, bare);
        let mut next = None;
        let mut swing = None;
        let mut direct = None;
        let mut crash = false;
        let lane = Vec2::new(feet.x, a.lane);
        let reach = if a.bare { 105. } else { 85. };
        let mut impact = |s: &'static str, at: Vec2, p: f32| {
            sounds.write(PlaySound::at(s, at).pitch(p));
        };
        match act {
            Sit | Watch | Rise | Released => unreachable!(),
            Guard => {
                hang_ball(&sim, &mut d, feet.y);
                let advance = horizontal > 59.
                    && sees
                    && (feet.x - home.x).abs() < 305.
                    && (a.sequence > 0 || horizontal > 153.);
                if advance {
                    c.0.move_x = side;
                }
                hold(&mut anim, if advance { "guard" } else { "idle" });
                if sees && k.loco.grounded() && t > a.pause + if a.bare { 0.43 } else { 0.68 } {
                    // Commit to the floor under the target before winding up.
                    // Jumping during the tell must never lift the sweep.
                    a.lane = if pk.loco.grounded() && (floor(pk).y - feet.y).abs() <= 21. {
                        floor(pk).y
                    } else {
                        feet.y
                    };
                    let chosen = a.choose(horizontal);
                    if chosen == Guard {
                        continue;
                    }
                    next = Some(chosen);
                    a.from = d.ball;
                    d.snag = None;
                    d.struck.clear();
                    impact("clank", d.ball, 0.64);
                }
            }
            Wind | HighWind => {
                let high = act == HighWind;
                hold(&mut anim, if high { "high_wind" } else { "wind" });
                let r = (t / if high { 0.72 } else { 0.55 }).min(1.);
                d.ball = a.from.lerp(
                    lane - dir * 28. + Vec2::Y * sweep_height(high),
                    r * r * (3. - 2. * r),
                ) + Vec2::Y * (r * std::f32::consts::PI).sin() * 11.;
                d.ball_prev = d.ball;
                if r >= 1. {
                    next = Some(if high { High } else { Low });
                    impact("swing_heavy", hand, 0.65);
                }
            }
            Low | High => {
                let high = act == High;
                hold(&mut anim, if high { "high" } else { "sweep" });
                let u = (t / 0.6).min(1.);
                let x = -28. + (reach + 28.) * (0.5 - 0.5 * (u * std::f32::consts::PI).cos());
                swing = Some((lane + dir * x + Vec2::Y * sweep_height(high), 28.));
                if u >= 1. {
                    next = Some(Guard);
                }
            }
            Lift => {
                hold(&mut anim, "raise");
                let r = (t / if bare && a.combo < 2 { 0.67 } else { 0.95 }).min(1.);
                let theta = r * r * 11. - 1.;
                let ring = Vec2::new(dir.x * theta.cos(), theta.sin()) * 23.;
                d.ball = a.from.lerp(feet + Vec2::Y * 76. + ring, (r * 3.).min(1.));
                d.ball_prev = d.ball;
                if t <= DT || (t * 4.).floor() != ((t - DT) * 4.).floor() {
                    impact("swing_heavy", hand, 0.6 + t * 0.36);
                }
                if r >= 1. {
                    a.from = d.ball;
                    a.to = feet + dir * horizontal.clamp(17., 117.) + Vec2::Y * 9.;
                    next = Some(Fall);
                }
            }
            Fall => {
                hold(&mut anim, "slam");
                let u = (t / 0.36).min(1.);
                swing = Some((a.from.lerp(a.to, u) + Vec2::Y * (u * (1. - u) * 83.), 38.));
                if u >= 1. {
                    crash = true;
                }
            }
            Reach => {
                hold(&mut anim, "reach");
                let r = (t / 0.88).min(1.);
                d.ball = a.from.lerp(feet - dir * 23. + Vec2::Y * 26., r);
                d.ball_prev = d.ball;
                if r >= 1. {
                    a.from = d.ball;
                    a.to = feet + dir * (horizontal + 30.).min(212.) + Vec2::Y * 15.;
                    next = Some(Cast);
                    impact("swing_heavy", hand, 0.57);
                }
            }
            Cast => {
                hold(&mut anim, "throw");
                let u = (t / 0.50).min(1.);
                swing = Some((a.from.lerp(a.to, u) + Vec2::Y * (u * (1. - u) * 24.), 28.));
                if u >= 1. {
                    a.from = a.to;
                    next = Some(Reel);
                    impact("clank", hand, 0.7);
                }
            }
            Reel => {
                hold(&mut anim, "wind");
                let u = ((t - 0.34) / 0.45).clamp(0., 1.);
                if u > 0. {
                    swing = Some((a.from.lerp(feet + dir * 15. + Vec2::Y * 16., u), 22.));
                }
                if u >= 1. {
                    next = Some(Guard);
                }
            }
            Brace => {
                hold(&mut anim, "brace");
                hang_ball(&sim, &mut d, feet.y);
                if t <= DT {
                    impact("clank", feet, 0.58);
                }
                if t >= if bare && a.combo == 0 { 0.53 } else { 0.74 } {
                    next = Some(Rush);
                    a.from = feet;
                    a.to = feet + dir * (horizontal + 108.).clamp(162., 320.);
                    d.struck.clear();
                    d.sleeping = false;
                    impact("swing_heavy", hand, 0.5);
                    trauma.0 = (trauma.0 + 0.13).min(1.);
                }
            }
            Rush => {
                hold(&mut anim, "rush");
                hang_ball(&sim, &mut d, feet.y);
                let shoulder = feet + dir * 19. + Vec2::Y * 26.;
                let blocked =
                    !crate::creatures::moves::unwalled(&sim, k.body.pos, k.body.pos + dir * 23.)
                        || t > 0.1 && (feet.x - a.from.x).abs() < 3.;
                if blocked {
                    k.body.vel.x = 0.;
                    a.combo = 0;
                    next = Some(Stumble);
                    impact("slam", shoulder, 0.64);
                    sparks.emit(&clang(), 45, shoulder, -dir, Vec2::splat(4.));
                    trauma.0 = (trauma.0 + 0.59).min(1.);
                    sim.queue(platypus_sim::WorldEdit::Mine {
                        max_hardness: 110,
                        back: false,
                        center: CellPos::from_world(shoulder.x, shoulder.y),
                        radius: 13,
                        power: 38,
                    });
                } else if (feet.x - a.to.x) * dir.x >= 0. || feet.y < a.from.y - 22. || t > 0.56 {
                    k.body.vel.x = dir.x * 143.;
                    next = Some(Skid);
                    impact("clank", feet, 0.7);
                } else {
                    k.body.vel.x = dir.x * if bare { 710. } else { 630. };
                    c.0.move_x = dir.x;
                    d.shoulder = Some(shoulder);
                    direct = Some((shoulder, 14., 31.));
                    if (t / DT).round() as i32 % 3 == 0 {
                        sparks.emit(&clang(), 3, feet + Vec2::Y * 2., -dir, Vec2::splat(3.));
                        if d.ball.y - feet.y < 12. {
                            sparks.emit(&clang(), 4, d.ball - Vec2::Y * 7., -dir, Vec2::splat(2.));
                        }
                    }
                }
            }
            Skid => {
                hold(&mut anim, "skid");
                hang_ball(&sim, &mut d, feet.y);
                if t < 0.17 {
                    sparks.emit(&clang(), 2, feet, -dir, Vec2::splat(3.));
                }
                if t >= 0.55 {
                    if a.combo > 0 && sees && horizontal > 42. && side != a.facing {
                        a.facing = side;
                        a.combo = 0;
                        next = Some(Brace);
                    } else {
                        next = Some(Guard);
                    }
                }
            }
            MillWind => {
                hold(&mut anim, "raise");
                let r = (t / 0.8).min(1.);
                d.sleeping = false;
                d.ball = a
                    .from
                    .lerp(feet + dir * 59. + Vec2::Y * 50., r * r * (3. - 2. * r));
                d.ball_prev = d.ball;
                if r >= 1. {
                    next = Some(Mill);
                }
            }
            Mill => {
                hold(&mut anim, "mill");
                c.0.move_x = dir.x;
                let turn = t / 0.74;
                let phase = turn * std::f32::consts::TAU;
                let point =
                    feet + dir * (17. + 42. * phase.cos()) + Vec2::Y * (51. - 42. * phase.sin());
                swing = Some((point, 24.));
                if t <= DT || turn.floor() != ((t - DT) / 0.74).floor() {
                    d.struck.clear();
                    impact("swing_heavy", hand, 0.7);
                }
                if turn.fract() >= 0.25 && ((t - DT) / 0.74).fract() < 0.25 {
                    sparks.emit(&clang(), 18, point - Vec2::Y * 7., -dir, Vec2::splat(3.));
                    trauma.0 = (trauma.0 + 0.14).min(1.);
                    impact("slam", point, 0.68);
                }
                if turn >= if bare { 3. } else { 2. } {
                    next = Some(Skid);
                }
            }
            Fist => {
                hold(&mut anim, "fist");
                hang_ball(&sim, &mut d, feet.y);
                if (0.30..0.44).contains(&t) {
                    direct = Some((feet + dir * 25. + Vec2::Y * 23., 12., 22.));
                }
                if t >= 0.55 {
                    next = Some(Guard);
                }
            }
            Stumble | Crack | Buried => {
                hold(
                    &mut anim,
                    match act {
                        Stumble => "hurt",
                        Crack => "crack",
                        _ => "buried",
                    },
                );
                if act != Buried {
                    hang_ball(&sim, &mut d, feet.y);
                }
                if act == Buried
                    && a.combo > 0
                    && a.last_attack == Lift
                    && sees
                    && horizontal < 120.
                    && t > 0.31
                {
                    a.combo -= 1;
                    a.facing = side;
                    a.from = d.ball;
                    d.struck.clear();
                    d.snag = None;
                    next = Some(Lift);
                } else if t >= if act == Buried { 1.04 } else { 1.3 } {
                    next = Some(Guard);
                    d.ball_prev = d.ball;
                    d.snag = None;
                }
            }
            Yield => {
                hold(&mut anim, "yield");
                hang_ball(&sim, &mut d, feet.y);
                if t > 3.2 && !blades.0.iter().any(|b| b.who == me) && h.hp > 0. {
                    progress.done.insert(PASS.into());
                }
            }
        }
        if let Some((point, damage)) = swing {
            let old = d.ball;
            let (end, blocked) = super::flail::sweep(&sim, old, point, BALL);
            d.ball_prev = old;
            d.ball = end;
            d.contact = Some((old, end));
            let caught = if matches!(act, Cast | Reel) {
                super::flail::obstacle(&sim, hand, end)
            } else {
                None
            };
            if (blocked && act != Fall) || caught.is_some() {
                a.combo = 0;
            }
            crash |= blocked || caught.is_some();
            if crash {
                next = Some(Buried);
                d.ball_prev = end;
                d.snag = super::flail::obstacle(&sim, hand, end);
                sparks.emit(&clang(), 32, end, Vec2::Y, Vec2::splat(4.));
                sounds.write(PlaySound::at("slam", end).pitch(0.75));
                trauma.0 = (trauma.0 + 0.46).min(1.);
                sim.queue(platypus_sim::WorldEdit::Mine {
                    max_hardness: 110,
                    back: false,
                    center: CellPos::from_world(
                        end.x,
                        if act == Fall { end.y - BALL } else { end.y },
                    ),
                    radius: 11,
                    power: 32,
                });
            }
            let radius = if crash && act == Fall { 22. } else { BALL };
            for (victim, body) in std::iter::once((me, pk)).chain(
                other
                    .iter()
                    .filter(|(_, _, t)| **t == Team::Enemy)
                    .map(|(e, k, _)| (e, k)),
            ) {
                if d.struck.contains(&victim)
                    || !sweep_hits(old, end, body, radius)
                    || !crate::creatures::moves::unwalled(&sim, end, body.body.pos)
                {
                    continue;
                }
                d.struck.push(victim);
                strike(&mut hits, e, victim, end, body.body.pos, damage);
            }
            if next == Some(Reel) {
                d.struck.clear();
            }
        }
        if let Some((at, r, damage)) = direct
            && !d.struck.contains(&me)
            && sweep_hits(
                at,
                if a.rushing() {
                    at + Vec2::X * k.body.vel.x * DT
                } else {
                    at
                },
                pk,
                r,
            )
            && manor::within(&sim, at, pk.body.pos)
        {
            if a.rushing() {
                // Launch along the committed line, even if the shoulder crossed
                // the centre of the victim this tick. Leave space to overtake.
                if (a.to.x - pk.body.pos.x) * dir.x < 98. {
                    a.to.x = pk.body.pos.x + dir.x * 98.;
                }
                hits.write(Hit {
                    by: Some(e),
                    target: me,
                    harm: Harm::Blunt,
                    damage,
                    at,
                    dir,
                    knock: dir * 205. + Vec2::Y * 126.,
                    stun: 0.18,
                    weight: 2.1,
                    crit: false,
                });
            } else {
                strike(&mut hits, e, me, at, pk.body.pos, damage);
            }
            d.struck.push(me);
        }
        if let Some(n) = next {
            a.enter(n);
        }
    }
}

pub(super) fn strike(
    hits: &mut MessageWriter<Hit>,
    by: Entity,
    target: Entity,
    at: Vec2,
    to: Vec2,
    damage: f32,
) {
    let dir = (to - at).normalize_or(Vec2::Y);
    hits.write(Hit {
        by: Some(by),
        target,
        damage,
        harm: Harm::Blunt,
        knock: dir * 315. + Vec2::Y * 109.,
        stun: 0.24,
        at,
        dir,
        weight: 2.1,
        crit: false,
    });
}

fn settle(
    mut commands: Commands,
    mut sim: ResMut<SimWorld>,
    manor: Res<Manor>,
    mut player: Query<(&Kinematics, &mut Progress), With<LocalPlayer>>,
    items: Option<Res<crate::hands::items::Items>>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let Ok((k, mut p)) = player.single_mut() else {
        return;
    };
    if !(p.done.contains(PASS) || p.kills.contains_key("guard_captain")) || p.done.contains(GIFT) {
        return;
    }
    let Some(door) = manor.place(&sim, "door:chapel") else {
        return;
    };
    if k.body.pos.distance(door) > 450. {
        return;
    }
    let cell = CellPos::from_world(door.x, door.y);
    if sim.world.get(cell).is_none() {
        return;
    }
    let Some(items) = items else {
        return;
    };
    let ids = [
        "strake_flail",
        "captain_mantle",
        "strake_helm",
        "last_order",
    ];
    let Some(rewards) = ids
        .map(|id| items.id(id))
        .into_iter()
        .collect::<Option<Vec<_>>>()
    else {
        return;
    };
    for item in rewards {
        crate::hands::spawn_drop(
            &mut commands,
            &items,
            k.body.pos,
            crate::hands::items::Stack::new(item, 1),
        );
    }
    info!("Strake relinquished {ids:?}");
    if sim.world.door_at(cell).is_some_and(|(_, shut)| shut) {
        sim.world
            .apply_edit(&platypus_sim::WorldEdit::ToggleDoor { cell });
        sounds.write(PlaySound::at("bar_lift", door));
    }
    p.done.insert(GIFT.into());
}

#[cfg(test)]
mod tests {
    use super::*;
    fn target(y: f32, height: f32) -> Kinematics {
        let pos = Vec2::new(0., y + height * 0.5);
        Kinematics {
            body: platypus_physics::Body::new(pos, Vec2::new(11., height)),
            prev_pos: pos,
            loco: default(),
        }
    }
    #[test]
    fn opens_with_a_rush_and_varies_the_middle_distance() {
        let mut a = Captain::default();
        assert_eq!(a.choose(79.), Brace);
        let mut seen = Vec::new();
        for _ in 0..48 {
            for cd in &mut a.cooldown {
                *cd = (*cd - 2.5).max(0.);
            }
            let last = a.last_attack;
            let next = a.choose(74.);
            assert_ne!(last, next);
            seen.push(next);
        }
        for act in [MillWind, HighWind, Wind, Lift, Brace] {
            assert!(seen.contains(&act));
        }
    }
    #[test]
    fn duck_high_jump_low() {
        let clips = |high: bool, y: f32, height: f32| {
            let h = sweep_height(high);
            sweep_hits(
                Vec2::new(-20., h),
                Vec2::new(20., h),
                &target(y, height),
                BALL,
            )
        };
        assert!(clips(true, 0., 29.));
        assert!(!clips(true, 0., 23.));
        assert!(clips(false, 0., 23.));
        assert!(clips(false, 0., 29.));
        assert!(!clips(false, 21., 29.));
    }
    #[test]
    fn guard_crack_and_mercy() {
        let mut a = Captain {
            act: Guard,
            ..default()
        };
        let mut h = Health::new(820.);
        let k = target(0., 62.);
        let hit = Hit {
            by: None,
            target: Entity::PLACEHOLDER,
            damage: 100.,
            harm: Harm::Slash,
            knock: Vec2::ZERO,
            stun: 0.,
            at: k.body.pos,
            dir: Vec2::X,
            weight: 1.,
            crit: false,
        };
        let take =
            |a: &Captain, h: &Health, n, front, player| a.damage(n, h, front, &hit, &k, player);
        assert_eq!(take(&a, &h, 100., true, true), 35.);
        assert_eq!(take(&a, &h, 100., false, true), 100.);
        a.bare = true;
        a.enter(Stumble);
        assert_eq!(take(&a, &h, 100., true, true), 135.);
        h.nature = h.nature.clone().with(Harm::Slash, 1.5);
        h.harm(take(&a, &h, 5000., false, true), Harm::Slash);
        assert!((h.hp - 1.).abs() < 0.01);
        a.enter(Yield);
        assert_eq!(take(&a, &h, 100., false, true), 0.);
        a.t = 1.;
        assert_eq!(take(&a, &h, 100., false, false), 0.);
        assert!(take(&a, &h, 100., false, true) > h.hp);
        a.enter(Released);
        assert_eq!(take(&a, &h, 100., false, true), 0.);
    }
}
