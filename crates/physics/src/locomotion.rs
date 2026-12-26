//! How creatures move. A brain (keyboard or AI) writes an `Intent`; this turns
//! intent + `MovementStats` into velocity. The same code drives the player and
//! every enemy, so dash, coyote time, knockback and wall jumps work for all.
//!
//! Tuned for a Hollow Knight feel: snappy acceleration, heavier fall than
//! rise, variable jump height, forgiving timing windows.

use glam::Vec2;
use serde::Deserialize;

use crate::body::{Body, Contacts};

/// What a creature wants this tick. Buttons are *held* state; presses are
/// detected here, so an AI simply sets `jump = true` for a tick to jump.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Intent {
    /// -1..=1
    pub move_x: f32,
    pub jump: bool,
    pub dash: bool,
    /// Holding down: drop through platforms.
    pub down: bool,
    /// -1..=1: up (+) or down (−), for swimming.
    pub move_y: f32,
    /// The world point the creature is aiming at (attacks, spells; the
    /// player's cursor); it faces it. Zero: not aiming (faces the way it
    /// moves).
    pub aim: Vec2,
    /// Its grappling hook's button (held): a press throws it, holding reels
    /// in.
    pub hook: bool,
    /// Crouching (the player's Ctrl): on the ground it creeps, at
    /// `CROUCH_PACE` of its run; in the air it steers as ever (a jump from
    /// a crouch still clears a gap).
    pub crouch: bool,
}

/// A breaststroke (`swim_hold`): seconds a stroke; the shares of it that
/// are the arms' pull and the legs' kick, and how hard each pushes at its
/// height (cells/s², for a `swim_stroke` of 225); no push past this speed
/// the way it's going (cells/s).
const STROKE: f32 = 1.25;
const PULL: (f32, f32) = (0.06, 0.36);
const KICK: (f32, f32) = (0.56, 0.74);
const PULL_PUSH: f32 = 330.0;
const KICK_PUSH: f32 = 1500.0;
const STROKE_TOP: f32 = 240.0;
/// A kick asked for with jump: this much harder, and no sooner after the
/// last than this (seconds).
const KICK_HARD: f32 = 1.25;
const KICK_AGAIN: f32 = 0.55;
/// A stroke's glide: the share of its speed the water leaves it a second,
/// for this long after a kick (seconds; after, `swim_drag`).
const GLIDE_DRAG: f32 = 0.16;
const GLIDES: f32 = 1.6;

/// A crouch's pace on the ground, of the run.
pub const CROUCH_PACE: f32 = 0.25;

/// How hard a climber presses into what it holds on to (cells/s).
const CLING_PRESS: f32 = 45.0;
/// How long a climber gone off the end of a wall or ceiling keeps going
/// round its edge, looking for the face there (seconds).
const WRAP_TIME: f32 = 0.3;
/// How far off rock a climber that hugs it reaches for it (cells;
/// `Locomotion::reach`), and how fast it closes with it (cells/s).
pub const HUG_REACH: i32 = 6;
const HUG_SPEED: f32 = 130.0;

/// Weightless (`Locomotion::float`): crawling along what it holds at this
/// share of its run speed; pushing off it at this share; how long after a
/// push off it doesn't catch hold again (s); the rocket boots' thrust and
/// top speed at these shares (nothing to fight).
const CRAWL: f32 = 0.6;
const PUSH_OFF: f32 = 1.3;
const PUSHED_OFF: f32 = 0.2;
const ROCKET_FLOAT: (f32, f32) = (0.12, 1.0);
/// Weightless and bouncing (`MovementStats::bounces`): what's left of its
/// speed into what it hits (thrown back off it), and along it; slower into
/// it than this (cells/s), it comes to rest against it.
const REBOUND: f32 = 0.45;
const SKID: f32 = 0.85;
const REST: f32 = 30.0;
/// Stabilised (a thruster pack), letting go: this share of its speed lost
/// a second, and under this (cells/s) it stops.
const STABILISE: f32 = 1.4;
const STABILISE_STOP: f32 = 4.0;

/// On a rope, steering pushes at this share of gravity (a pendulum's own
/// scale, whatever the air control), while it's going slower than this
/// many times run speed that way.
const SWING_PUMP: f32 = 0.33;
const SWING_PUMP_MAX: f32 = 3.0;
/// Left alone on a rope, the swing dies down: this share of its sideways
/// speed lost a second while it swings wide (a big swing carries: a few
/// passes), and `SWING_SETTLE` more as it slows under `SWING_SLOW`
/// cells/s: the last small dangling is over in a second or two, not a
/// minute of ticking to and fro.
const SWING_DAMP: f32 = 0.62;
const SWING_SETTLE: f32 = 2.1;
const SWING_SLOW: f32 = 150.0;
/// Swung into a wall on a rope, it comes back off it (feet first, as a
/// climber takes a wall) with this share of the speed it hit at; slower
/// into it than `SWING_BUMP` (cells/s), it only comes to rest against it.
const SWING_REBOUND: f32 = 0.45;
const SWING_BUMP: f32 = 45.0;
/// A rope hauled shorter (reeled in, climbed) takes the swing with it: the
/// speed round the rope's end falls with the cube of how much shorter it
/// got (half the rope: an eighth of the swing). Left to itself a shorter
/// pendulum would whip faster and wider.
const REEL_DAMP: i32 = 3;

/// Fastest a rope lets a body go (cells/s).
const TETHER_MAX: f32 = 1350.0;

/// A rope from `at`, `len` long, holding a body at its other end: it goes
/// round `at` or toward it, never further. Speed outward is taken away (the
/// swing kept); where it would end up past the rope's end it's pulled back
/// onto it (a shortening rope, reeling in, pulls it). Returns whether the
/// rope is taut. Call after `steer`, before `move_and_collide`.
pub fn tether(body: &mut Body, at: Vec2, len: f32, dt: f32) -> bool {
    let r = body.pos - at;
    let d = r.length();
    let next = body.pos + body.vel * dt - at;
    if d < len && next.length() <= len {
        return false;
    }
    let n = if d > 1e-4 { r / d } else { Vec2::NEG_Y };
    // (Hauled in: the rope's shorter than it's out. The swing goes with
    // the rope taken in.)
    if d > len && len > 1e-3 {
        let t = n.perp();
        let round = body.vel.dot(t);
        body.vel -= t * round * (1.0 - (len / d).powi(REEL_DAMP));
    }
    let out = body.vel.dot(n);
    if out > 0.0 {
        body.vel -= n * out;
    }
    let next = body.pos + body.vel * dt - at;
    let nd = next.length();
    if nd > len && nd > 1e-4 {
        let onto = at + next / nd * len;
        body.vel = (onto - body.pos) / dt;
    }
    body.vel = body.vel.clamp_length_max(TETHER_MAX);
    true
}

/// On a rope, after `move_and_collide`: what a wall stopped dead comes back
/// off it (`SWING_REBOUND`). `before`: its velocity going into the move.
/// Returns the speed it hit at, if it bounced.
pub fn swing_rebound(body: &mut Body, before: Vec2, contacts: &Contacts) -> Option<f32> {
    let into = if contacts.wall_left && before.x < 0.0 || contacts.wall_right && before.x > 0.0 { before.x } else { 0.0 };
    if contacts.ground || into.abs() < SWING_BUMP || body.vel.x != 0.0 {
        return None;
    }
    body.vel.x = -into * SWING_REBOUND;
    Some(into.abs())
}

/// Rocket boots under water: shares of their thrust and top speed.
const ROCKET_WATER: (f32, f32) = (0.75, 0.72);

/// Rocket boots steer sideways this many times as hard as air control.
const ROCKET_STEER: f32 = 1.5;
/// Coasting (`coast`), what it has sideways past where it steers slows by
/// this share of its air control.
const COAST_SLOWS: f32 = 0.04;
/// Extra braking thrust multiplier while rocket boots fire during a fall
/// (`vel.y < 0`), giving weighty yet responsive fall-arrest and crisp hover
/// precision without raising top climb speed.
const ROCKET_BRAKE: f32 = 1.55;
/// Seconds after rocket boots stop firing before they start to refill.
const ROCKET_RECHARGE_DELAY: f32 = 0.25;
/// On the ground they refill this many times as fast as in the air.
const ROCKET_GROUND_REFILL: f32 = 2.0;

/// Below this share of its body under water (its head out), a jump leaves
/// the water as a jump does, at this share of a jump's speed.
const BREACH: f32 = 0.85;
const BREACH_SPEED: f32 = 1.0;
/// A breaststroker's (`swim_hold`): a jump with no more water than this over
/// its head (of its own height; its feet on the bottom or not) is a leap
/// out, its feet this high over the water (likewise), however deep it began;
/// the water doesn't hold it back, this long at most (s). Jump held as it
/// comes up does it too.
const LEAPS_FROM: f32 = 0.45;
const LEAPS_TO: f32 = 1.15;
const LEAPS_FOR: f32 = 0.6;

/// A creature turned round keeps facing so this long (s) by default
/// (`MovementStats::turn_hold`); aiming, it turns only for what's this far
/// to one side (cells); going this share of its run speed the other way, it
/// turns at once.
const TURN_HOLD: f32 = 0.25;
const AIM_DEAD: f32 = 4.0;
const TURN_RUSH: f32 = 0.5;

/// Per-creature movement tuning, loaded from creature RON files.
/// Units: cells and seconds.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct MovementStats {
    pub run_speed: f32,
    pub ground_accel: f32,
    pub ground_decel: f32,
    /// Turning round on the ground (steering against how it's moving): a
    /// skid (0: as `ground_accel`).
    pub turn_accel: f32,
    pub air_accel: f32,
    pub gravity: f32,
    /// Gravity multiplier while falling (heavier fall = snappier jumps).
    pub fall_gravity: f32,
    pub max_fall: f32,
    /// Apex height of a full jump, in cells.
    pub jump_height: f32,
    /// Upward speed is multiplied by this when jump is released early.
    pub jump_cut: f32,
    /// Terraria's jump: for up to this many seconds while jump is held it
    /// rises at its take-off speed, no gravity, then arcs over (0: a plain
    /// arc). `jump_height` is still a full jump's apex.
    pub jump_hold: f32,
    pub coyote_time: f32,
    pub jump_buffer: f32,
    pub air_jumps: u8,
    pub dash_speed: f32,
    pub dash_time: f32,
    pub dash_cooldown: f32,
    /// The air dash comes back this long after it's used, even in the air
    /// (0: once an airtime, back on landing, a wall, a pogo).
    pub air_dash_recharge: f32,
    /// Sprinting: dash still held as a dash ends, it runs on at this many
    /// times its run speed (in the air too: a sprinting jump carries)
    /// till it lets go, stops, turns back or crouches. 0 or 1: it can't.
    pub sprint: f32,
    pub wall_jump: bool,
    pub wall_slide_speed: f32,
    /// Sideways speed given by a wall jump.
    pub wall_jump_push: f32,
    pub step_height: i32,
    /// Fraction of gravity felt when fully submerged.
    pub swim_gravity: f32,
    /// Velocity kept per second in liquid (drag). Water is thick: falling
    /// in at full speed, you stop within a body length or two.
    pub swim_drag: f32,
    /// Fastest sinking speed when fully submerged (cells/s).
    pub swim_max_fall: f32,
    /// Speed of one swim stroke (jump while submerged), toward where it
    /// steers (up if nowhere); held, another every `swim_stroke_every`
    /// seconds. Every press
    /// is a stroke.
    pub swim_stroke: f32,
    /// Seconds between strokes while jump is held in water.
    pub swim_stroke_every: f32,
    /// It swims a breaststroke: under water and off the bottom, holding a
    /// way (or jump: up) swims it in strokes `STROKE` seconds long, each a
    /// pull, then a kick that drives it on, then a glide the water slows
    /// gently (`GLIDE_DRAG`); nothing else moves it there. A press of jump
    /// kicks at once, harder. The player's.
    #[serde(default)]
    pub swim_hold: bool,
    /// Flyers (birds, bats): 0 = can't fly. A flyer in the air (or steering
    /// up off the ground) flies: its velocity steers toward (move_x,
    /// move_y) × this, at `fly_accel`, sinking slowly when it isn't steering
    /// up or down (a glide).
    pub fly_speed: f32,
    pub fly_accel: f32,
    /// A climber (a spider): touching a wall or a ceiling it holds on and
    /// goes along it where it steers, at run speed; a jump lets go.
    pub cling: bool,
    /// A climber that would rather have rock under its hands than the wall
    /// behind: it keeps its hold over gaps and bumps, reaches for rock
    /// close by, and takes to the wall behind only when it means to (over 0:
    /// also how much further, a share of the way, it goes round for rock).
    pub hugs_rock: f32,
    /// A wall climber (a rat): up and down the rock beside it and over its
    /// top, at run speed, but not along a ceiling or over the wall behind.
    pub climb_walls: bool,
    /// A swimmer (a fish): under water it goes where it steers (move_x,
    /// move_y) × this, at `swim_accel`, weightless; 0: it swims as bodies do.
    pub swim_speed: f32,
    pub swim_accel: f32,
    /// A stroking swimmer (an eel: its strokes its own, `swim.rs`): under
    /// water weightless, only this drag on it (a share of its speed a
    /// second), not `swim_drag`; 0: not one.
    pub stroke_drag: f32,
    /// Rocket boots (0: none): holding jump in the air, once the jump's rise
    /// has slowed (and any air jumps are spent), thrust up for up to this
    /// many seconds, refilled on landing (Terraria's).
    pub rocket_time: f32,
    /// Upward acceleration while it fires (cells/s², against gravity), up to
    /// `rocket_speed` rising.
    pub rocket_thrust: f32,
    pub rocket_speed: f32,
    /// Sideways while it fires: up to this fast (0: run speed), steered
    /// `ROCKET_STEER` times as hard; the speed's kept after, till it lands
    /// or turns.
    pub rocket_run: f32,
    /// Turned round, it keeps facing that way at least this long (s), unless
    /// it's moving fast the other way: a creature steering back and forth
    /// in a tight cave flipped round every tick. 0: it turns at once (the
    /// player).
    pub turn_hold: f32,
    /// Its body is this many times the size these numbers were set for
    /// (the humanoids grown 1.2 times, canon42): every length in them (its
    /// speeds, accelerations, gravity, jump, its boots') is this many times
    /// as long, so it moves as it did in its own body heights, its timing
    /// the same. Its `step_height` is the world's (a block and a cell).
    /// `at_scale` applies it.
    pub scale: f32,
    /// Weightless (set each tick where gravity's all but gone, not from a
    /// creature's file): it floats (`Locomotion::float`).
    #[serde(skip)]
    pub weightless: bool,
    /// Weightless, it bounces off what it hits and never takes hold (the
    /// player: its grappling hook holds it); set each tick, not from a file.
    #[serde(skip)]
    pub bounces: bool,
    /// Weightless, steering nowhere and not thrusting, it slows to a stop
    /// (a thruster pack: `STABILISE`); set from what's worn.
    #[serde(skip)]
    pub stabilise: bool,
}

impl MovementStats {
    /// Sluggish (cold, mud, a slow spell): speeds, acceleration and jump
    /// scaled by `f` (0..1). Timing (coyote, buffers) is untouched.
    pub fn slowed(&self, f: f32) -> MovementStats {
        let f = f.clamp(0.05, 1.0);
        MovementStats {
            run_speed: self.run_speed * f,
            ground_accel: self.ground_accel * f,
            air_accel: self.air_accel * f,
            jump_height: self.jump_height * (0.5 + 0.5 * f),
            dash_speed: self.dash_speed * f,
            ..self.clone()
        }
    }
}

impl Default for MovementStats {
    fn default() -> Self {
        MovementStats {
            turn_hold: TURN_HOLD,
            run_speed: 142.0,
            ground_accel: 2100.0,
            ground_decel: 2700.0,
            turn_accel: 0.0,
            air_accel: 1350.0,
            gravity: 1650.0,
            fall_gravity: 1.6,
            max_fall: 630.0,
            jump_height: 60.0,
            jump_cut: 0.45,
            jump_hold: 0.0,
            coyote_time: 0.09,
            jump_buffer: 0.12,
            air_jumps: 0,
            dash_speed: 0.0,
            dash_time: 0.14,
            dash_cooldown: 0.45,
            air_dash_recharge: 0.0,
            sprint: 0.0,
            wall_jump: false,
            wall_slide_speed: 90.0,
            wall_jump_push: 180.0,
            step_height: 5,
            fly_speed: 0.0,
            fly_accel: 900.0,
            cling: false,
            hugs_rock: 0.0,
            climb_walls: false,
            swim_speed: 0.0,
            stroke_drag: 0.0,
            swim_accel: 600.0,
            swim_gravity: 0.35,
            swim_drag: 0.0005,
            swim_max_fall: 142.0,
            swim_stroke: 225.0,
            swim_stroke_every: 0.35,
            swim_hold: false,
            rocket_time: 0.0,
            rocket_thrust: 3900.0,
            rocket_speed: 345.0,
            rocket_run: 0.0,
            scale: 1.0,
            weightless: false,
            bounces: false,
            stabilise: false,
        }
    }
}

impl MovementStats {
    /// Take-off speed that reaches `jump_height` under `gravity` (held for
    /// `jump_hold` first: v·hold + v²/2g = height).
    pub fn jump_speed(&self) -> f32 {
        let (g, h) = (self.gravity.max(1.0), self.jump_hold.max(0.0));
        if h > 0.0 { g * (-h + (h * h + 2.0 * self.jump_height / g).sqrt()) } else { (2.0 * g * self.jump_height).sqrt() }
    }

    /// Its lengths at its `scale` (then at 1: applying it again changes
    /// nothing).
    pub fn at_scale(&self) -> MovementStats {
        let k = self.scale;
        if (k - 1.0).abs() < 1e-4 {
            return self.clone();
        }
        let mut m = self.clone();
        for v in [
            &mut m.run_speed, &mut m.ground_accel, &mut m.ground_decel, &mut m.turn_accel, &mut m.air_accel, &mut m.gravity, &mut m.max_fall,
            &mut m.jump_height, &mut m.dash_speed, &mut m.wall_slide_speed, &mut m.wall_jump_push, &mut m.swim_max_fall, &mut m.swim_stroke,
            &mut m.fly_speed, &mut m.fly_accel, &mut m.swim_speed, &mut m.swim_accel, &mut m.rocket_thrust, &mut m.rocket_speed, &mut m.rocket_run,
        ] {
            *v *= k;
        }
        m.scale = 1.0;
        m
    }

    /// How long it's off the ground, up at `speed` and down to where it was.
    pub fn air_time(&self, speed: f32) -> f32 {
        speed / self.gravity.max(1.0) * (1.0 + 1.0 / self.fall_gravity.max(0.1).sqrt())
    }

    /// Straight up to a full jump's height with no hold (a bounce: the
    /// pogo).
    pub fn bounce_speed(&self) -> f32 {
        (2.0 * self.gravity * self.jump_height).sqrt()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MoveState {
    #[default]
    Ground,
    Air,
    Dash,
    WallSlide,
    /// Knocked back; no control until the timer ends.
    Stunned,
}

/// Per-creature movement state. Timers count down in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Locomotion {
    pub state: MoveState,
    /// +1 right, -1 left.
    pub facing: f32,
    /// Seconds before it may turn round again (`turn_hold`).
    turn_wait: f32,
    coyote: f32,
    buffer: f32,
    air_jumps_left: u8,
    dash_left: f32,
    dash_cooldown: f32,
    dash_dir: f32,
    air_dash_used: bool,
    /// Till the air dash is back (`air_dash_recharge`).
    air_dash_wait: f32,
    rising_from_jump: bool,
    /// Seconds left of a jump's held rise (`jump_hold`).
    hold_left: f32,
    wall_lock: f32,
    stun: f32,
    prev_jump: bool,
    prev_dash: bool,
    /// Holding on to a wall or ceiling: which way its feet point (a climber;
    /// zero: on the wall behind).
    cling: Option<Vec2>,
    /// Last tick's hold on a wall or ceiling (which way its feet pointed,
    /// how it was going), and, gone off the end of one, going round its
    /// edge: the way it held, the way its feet point now (onto the face
    /// round the corner), seconds left to find it.
    held: Option<(Vec2, Vec2)>,
    wrap: Option<(Vec2, Vec2, f32)>,
    /// Leapt off a wall (seconds left): it doesn't take hold again till
    /// it's away from it.
    leap: f32,
    /// A climber in a jump's arc: it flies past the wall behind, and takes
    /// hold of it only when it reaches for it (steers up or down).
    leaping: bool,
    /// Seconds to the next swim stroke, while jump is held in water.
    stroke_left: f32,
    /// Seconds since its last swim stroke.
    since_stroke: f32,
    /// Leaping out of the water (seconds left at most); it's been right
    /// under since it was last out of it, or leapt.
    leaving: f32,
    dived: bool,
    /// Where it is in its breaststroke (0 to 1; `swim_hold`), how hard
    /// this one's kick is, and whether it's stroking now.
    stroke_phase: f32,
    kick_boost: f32,
    stroking: bool,
    /// Rocket boots' fuel left (seconds).
    pub rocket_left: f32,
    /// Seconds since the rocket boots last fired (or were held on empty).
    rocket_rest: f32,
    /// This hold of jump may fire the rocket boots: it was pressed in the
    /// air, and the press wasn't a jump (off a wall, or an air jump).
    rocket_hold: bool,
    /// The rocket fired last tick; its sideways speed's still carried (till
    /// it lands or turns).
    rocketing: bool,
    rocket_carry: bool,
    /// Weightless and floating last tick (`float`), and the way its boots
    /// last pushed.
    floating: bool,
    thrust: Vec2,
    /// Its speed as it went into last tick's move (what it hit, it hit at
    /// this: `float_free`'s bounce).
    pre_vel: Vec2,
    /// On a rope (set before each `steer`): in the air it keeps its swing
    /// (air control pumps it, never brakes it).
    pub swinging: bool,
    /// A wall behind it (the background: a cave's, a built wall, a trunk;
    /// set before each `steer`): a climber can hold on to it anywhere and
    /// crawl over it every way, as up a wall.
    pub backed: bool,
    /// Weightless, or hugging the rock (`MovementStats::hugs_rock`),
    /// what's in its reach (set before each `steer`: under
    /// it, left, right, over it): it can take hold of that as of what it
    /// touches.
    pub reach: [bool; 4],
    /// A down-strike (set for the next `steer`, then spent): it may fall
    /// this fast, past `max_fall`.
    pub dive: f32,
    /// `coast`: this long yet.
    coasting: f32,
    /// Last tick's contacts, so brains and animation can read them.
    pub contacts: Contacts,
    /// Crouched on the ground this tick (animation, and what sees it).
    pub crouching: bool,
    /// Sprinting (`MovementStats::sprint`): on from a dash held past its
    /// end, the way it dashed.
    pub sprinting: bool,
}

impl Default for Locomotion {
    fn default() -> Self {
        Locomotion {
            state: MoveState::Air,
            facing: 1.0,
            turn_wait: 0.0,
            coyote: 0.0,
            buffer: 0.0,
            air_jumps_left: 0,
            dash_left: 0.0,
            dash_cooldown: 0.0,
            dash_dir: 1.0,
            air_dash_used: false,
            air_dash_wait: 0.0,
            rising_from_jump: false,
            hold_left: 0.0,
            wall_lock: 0.0,
            stun: 0.0,
            prev_jump: false,
            prev_dash: false,
            stroke_left: 0.0,
            since_stroke: 60.0,
            leaving: 0.0,
            dived: false,
            stroke_phase: 0.0,
            kick_boost: 1.0,
            stroking: false,
            rocket_left: 0.0,
            rocket_rest: 0.0,
            rocket_hold: false,
            rocketing: false,
            rocket_carry: false,
            floating: false,
            thrust: Vec2::Y,
            pre_vel: Vec2::ZERO,
            swinging: false,
            backed: false,
            reach: [false; 4],
            dive: 0.0,
            coasting: 0.0,
            sprinting: false,
            cling: None,
            held: None,
            wrap: None,
            leap: 0.0,
            leaping: false,
            contacts: Contacts::default(),
            crouching: false,
        }
    }
}

/// Events worth reacting to (sound, particles, animation).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveEvents {
    pub jumped: bool,
    pub air_jumped: bool,
    pub wall_jumped: bool,
    pub dashed: bool,
    /// Rocket boots fired this tick, and the way they pushed (a unit
    /// vector: up off the ground; where it steers weightless or swimming).
    pub rocketed: bool,
    pub rocket_dir: Vec2,
    /// Landing speed, if landed this tick.
    pub landed: Option<f32>,
}

impl Locomotion {
    pub fn grounded(&self) -> bool {
        self.contacts.ground
    }

    /// Its rocket boots fired last tick.
    pub fn rocketing(&self) -> bool {
        self.rocketing
    }

    /// The way its boots last pushed (a unit vector).
    pub fn thrust(&self) -> Vec2 {
        self.thrust
    }

    /// Weightless, floating (not flying, not swimming) last tick.
    pub fn floating(&self) -> bool {
        self.floating
    }

    /// Where it is in its breaststroke (0 to 1), while it's stroking: the
    /// pull to `PULL.1`, gathered till `KICK.0`, the kick to `KICK.1`,
    /// then the glide.
    pub fn stroke_phase(&self) -> Option<f32> {
        self.stroking.then_some(self.stroke_phase)
    }

    /// Seconds since its last swim stroke (long, if it never has).
    pub fn since_stroke(&self) -> f32 {
        self.since_stroke
    }

    /// Its rocket boots' fuel left, a share of all of it (1 without any).
    pub fn fuel(&self, s: &MovementStats) -> f32 {
        if s.rocket_time > 0.0 { (self.rocket_left / s.rocket_time).clamp(0.0, 1.0) } else { 1.0 }
    }

    /// Knockback: set velocity and take control away for `secs`.
    pub fn knock(&mut self, body: &mut Body, velocity: Vec2, secs: f32) {
        body.vel = velocity;
        self.stun = self.stun.max(secs);
        self.state = MoveState::Stunned;
        self.dash_left = 0.0;
        self.sprinting = false;
        self.rising_from_jump = false;
        self.hold_left = 0.0;
        // (Off whatever it held on to: its feet went on holding it.)
        (self.cling, self.held, self.wrap) = (None, None, None);
    }

    /// For this long yet (s) in the air, what it has sideways lasts unless
    /// it steers against it (a down-strike, the bounce off one).
    pub fn coast(&mut self, secs: f32) {
        self.coasting = self.coasting.max(secs);
    }

    /// Air jumps and the air dash back, as if it had landed (a pogo off
    /// something struck below).
    pub fn refresh_air(&mut self, s: &MovementStats) {
        self.air_jumps_left = s.air_jumps;
        self.air_dash_used = false;
    }

    /// Which way its feet point while it holds on to a wall or ceiling
    /// (`(0, 1)`: the ceiling; `(±1, 0)`: a wall), if it does.
    pub fn clinging(&self) -> Option<Vec2> {
        self.cling
    }

    pub fn is_dashing(&self) -> bool {
        self.state == MoveState::Dash
    }

    /// The dash cut short (a dash attack: its own move takes over, keeping
    /// the speed it had).
    pub fn end_dash(&mut self) {
        if self.state == MoveState::Dash {
            self.dash_left = 0.0;
            self.state = MoveState::Air;
        }
    }

    /// Is jump pressed this tick (held now, not last tick)?
    pub fn jump_pressed(&self, intent: &Intent) -> bool {
        intent.jump && !self.prev_jump
    }

    /// A real jump off something that isn't the ground (letting go of a
    /// rope): a jump's speed, held as a ground jump is (held, its full
    /// height; let go early, a hop), plus `carry` of whatever it was rising
    /// at (a swing's momentum on top). The press is spent.
    pub fn jump_off(&mut self, s: &MovementStats, intent: &Intent, body: &mut Body, carry: f32) {
        body.vel.y = s.jump_speed() + body.vel.y.max(0.0) * carry;
        self.prev_jump = intent.jump;
        self.buffer = 0.0;
        self.coyote = 0.0;
        self.rising_from_jump = true;
        self.hold_left = s.jump_hold;
        self.state = MoveState::Air;
    }

    /// Apply one tick of intent to `body.vel`. Call before `move_and_collide`,
    /// then `after_move` with the contacts it returned.
    pub fn steer(&mut self, s: &MovementStats, intent: &Intent, body: &mut Body, dt: f32) -> MoveEvents {
        let mut ev = MoveEvents::default();
        body.drop = intent.down;
        let jump_pressed = intent.jump && !self.prev_jump;
        let dash_pressed = intent.dash && !self.prev_dash;
        self.prev_jump = intent.jump;
        self.prev_dash = intent.dash;

        let grounded = self.contacts.ground;
        self.crouching = intent.crouch && grounded && self.state != MoveState::Dash;
        // (A climber on a wall, or the wall behind, jumps off it as off the
        // ground: a leap. Off a ceiling, a jump only lets go.)
        let on_wall = (s.cling || s.climb_walls) && self.cling.is_some_and(|d| d.y == 0.0);
        let wall_held = self.cling.map_or(0.0, |d| d.x);
        self.leap = (self.leap - dt).max(0.0);
        self.leaping &= !grounded;
        self.coyote = if grounded || on_wall { s.coyote_time } else { (self.coyote - dt).max(0.0) };
        self.buffer = if jump_pressed { s.jump_buffer } else { (self.buffer - dt).max(0.0) };
        self.dash_cooldown = (self.dash_cooldown - dt).max(0.0);
        self.wall_lock = (self.wall_lock - dt).max(0.0);
        self.coasting = if grounded { 0.0 } else { (self.coasting - dt).max(0.0) };
        // (Recharging in the air.)
        if self.air_dash_used && s.air_dash_recharge > 0.0 {
            self.air_dash_wait -= dt;
            if self.air_dash_wait <= 0.0 {
                self.air_dash_used = false;
            }
        }
        if grounded {
            self.air_jumps_left = s.air_jumps;
            self.air_dash_used = false;
        }

        // (Leaping out of it, the water's nothing to it.)
        self.leaving -= dt;
        if self.contacts.submerged <= 0.0 || body.vel.y <= 0.0 || self.contacts.ceiling {
            self.leaving = 0.0;
        }
        let leaving = self.leaving > 0.0;
        self.dived = self.contacts.submerged >= 1.0 || self.dived && self.contacts.submerged > 0.0;
        let wet = if leaving { 0.0 } else { self.contacts.submerged };
        // Swimming (jump held in water) you tread water: no sinking.
        // (Or, one that swims a breaststroke, a way held, off the bottom.)
        let swum = s.swim_hold && !grounded && (intent.move_x != 0.0 || intent.move_y > 0.0);
        let treading = (intent.jump || swum) && wet > 0.3;
        // (In the water and off the bottom, its strokes are all that move
        // it, and it glides on a while after one.)
        let breast = s.swim_hold && wet > 0.6 && !grounded;
        let gliding = breast && (self.stroking || self.since_stroke < GLIDES);
        // (Swimming a breaststroke under water, it neither sinks nor rises.)
        let level = s.swim_hold && swum && wet > 0.6;
        let gravity_scale = if level { 0.0 } else if treading { 1.0 - wet } else { 1.0 - wet * (1.0 - s.swim_gravity) };

        // Knocked back: physics only.
        if self.stun > 0.0 {
            self.stun -= dt;
            body.vel.y = (body.vel.y - s.gravity * s.fall_gravity * gravity_scale * dt).max(-s.max_fall);
            if grounded {
                body.vel.x = approach(body.vel.x, 0.0, s.ground_decel * self.contacts.grip * dt);
            }
            if self.stun <= 0.0 {
                self.state = if grounded { MoveState::Ground } else { MoveState::Air };
            }
            return ev;
        }

        // Which way it would face: where it steers, or what it aims at (the
        // player at the cursor) whichever way it moves; a creature only
        // once it's well to one side (one passing over or under it doesn't
        // flip it). Turned, it holds a while (`turn_hold`), unless it's
        // going fast the other way already.
        let mut want = (intent.move_x != 0.0).then(|| intent.move_x.signum());
        if intent.aim != Vec2::ZERO {
            let d = intent.aim.x - body.pos.x;
            let dead = if s.turn_hold > 0.0 { AIM_DEAD } else { 0.75 };
            if d.abs() > dead {
                want = Some(d.signum());
            }
        }
        self.turn_wait = (self.turn_wait - dt).max(0.0);
        if let Some(w) = want
            && w != self.facing
            && (self.turn_wait <= 0.0 || body.vel.x * w > s.run_speed * TURN_RUSH)
        {
            self.facing = w;
            self.turn_wait = s.turn_hold;
        }

        // Weightless (out of the water; a flyer flies on): floating.
        self.floating = s.weightless && s.fly_speed <= 0.0 && self.contacts.submerged < 0.3;
        if self.floating {
            self.float(s, intent, body, dt, jump_pressed, &mut ev);
            if ev.rocketed {
                self.thrust = ev.rocket_dir;
            }
            return ev;
        }

        // Dash: fixed speed, no gravity, can't be steered.
        if dash_pressed && s.dash_speed > 0.0 && self.dash_cooldown <= 0.0 && (grounded || !self.air_dash_used) {
            self.state = MoveState::Dash;
            self.dash_left = s.dash_time;
            self.dash_dir = if intent.move_x != 0.0 { intent.move_x.signum() } else { self.facing };
            self.dash_cooldown = s.dash_cooldown;
            self.air_dash_used |= !grounded;
            self.air_dash_wait = s.air_dash_recharge;
            self.rising_from_jump = false;
            ev.dashed = true;
        }
        if self.state == MoveState::Dash {
            self.dash_left -= dt;
            body.vel = Vec2::new(self.dash_dir * s.dash_speed, 0.0);
            if self.dash_left > 0.0 {
                return ev;
            }
            // (Dash still held, going on the way it dashed: a sprint.)
            self.sprinting = s.sprint > 1.0 && intent.dash && intent.move_x * self.dash_dir > 0.0;
            body.vel.x = self.dash_dir * s.run_speed * if self.sprinting { s.sprint } else { 1.0 };
            self.state = if grounded { MoveState::Ground } else { MoveState::Air };
        }
        // A sprint lasts while dash is held and it steers on the way it
        // dashed, upright, out of the water.
        if self.sprinting && !(intent.dash && intent.move_x * self.dash_dir > 0.0 && !self.crouching && self.contacts.submerged < 0.3) {
            self.sprinting = false;
        }

        // A climber on a wall or ceiling: it holds on (pressing into it, so
        // it stays touching) and goes along it; a jump lets go (a leap).
        let was = self.cling.take();
        let held = self.held.take();
        if (s.cling || s.climb_walls) && !jump_pressed && self.leap <= 0.0 && self.contacts.submerged < 0.5 {
            let c = self.contacts;
            let wall = if c.wall_left { -1.0 } else if c.wall_right { 1.0 } else { 0.0 };
            let (mx, my) = (intent.move_x.clamp(-1.0, 1.0), intent.move_y.clamp(-1.0, 1.0));
            // (On the ground, touching a ceiling too (a tunnel its own
            // height), it walks on unless it wants up.)
            // (With a wall beside it, or behind it, to go down by, it comes
            // down off the ceiling: pressed up to it, it never could.)
            let on_ceiling = s.cling && c.ceiling && !((wall != 0.0 || self.backed) && my < 0.0) && (!grounded || my > 0.0);
            // (On the ground, walking into a wall, it only climbs if it wants up.)
            // (A wall climber steered away from its wall lets go of it; so
            // does any climber with the wall behind to hold instead.)
            let on_wall = wall != 0.0 && (!grounded || my > 0.0) && !((!s.cling || self.backed) && mx * wall < 0.0);
            // (Hugging the rock, off the end of what it held and on round
            // the corner: round it, not over the wall behind.)
            let turns = s.hugs_rock > 0.0 && (self.wrap.is_some() || held.is_some_and(|(prev, _)| Vec2::new(mx, my).dot(prev) > 0.3));
            if on_ceiling {
                body.vel = Vec2::new(mx * s.run_speed, CLING_PRESS);
                self.cling = Some(Vec2::Y);
                self.held = Some((Vec2::Y, body.vel));
                self.wrap = None;
            } else if on_wall {
                body.vel = Vec2::new(wall * CLING_PRESS, my * s.run_speed);
                self.cling = Some(Vec2::new(wall, 0.0));
                self.held = Some((Vec2::new(wall, 0.0), body.vel));
                self.wrap = None;
            } else if let Some(dir) = self.hugs(s, was, Vec2::new(mx, my)).filter(|_| !grounded || my > 0.0) {
                // Rock close by, not touching: it keeps its hold (or takes
                // it), closing with it.
                body.vel = if dir.x != 0.0 { Vec2::new(dir.x * HUG_SPEED, my * s.run_speed) } else { Vec2::new(mx * s.run_speed, HUG_SPEED) };
                self.cling = Some(dir);
                self.held = Some((dir, body.vel));
                self.wrap = None;
            } else if s.hugs_rock > 0.0 && self.reach[0] && my <= 0.0 && !grounded {
                // (The ground just under it: down onto it.)
                self.wrap = None;
            } else if s.cling && self.backed && !turns && (!grounded || my > 0.0) && !(self.leaping && my == 0.0) && (s.hugs_rock <= 0.0 || was == Some(Vec2::ZERO) || my != 0.0) {
                // On the wall behind: every way it steers (its feet point
                // into the picture: no side).
                body.vel = Vec2::new(mx, my).clamp_length_max(1.0) * s.run_speed;
                self.cling = Some(Vec2::ZERO);
                self.wrap = None;
            } else if !grounded {
                // Gone off the end of what it held (along a ceiling past
                // its edge, up a wall past its top): round the edge, a
                // moment, onto the face there: its feet pressed onto it
                // (back the way it was going), going on the way the surface
                // it left was (up round a ceiling's edge, over a wall's top),
                // while it still steers on.
                if let Some((prev, vel)) = held {
                    let along = vel - prev * vel.dot(prev);
                    if along.length() > 5.0 {
                        self.wrap = Some((prev, -along.normalize(), WRAP_TIME));
                    }
                }
                if let Some((prev, feet, left)) = self.wrap {
                    let steer = Vec2::new(mx, my);
                    if left > 0.0 && (steer.dot(prev) > 0.0 || steer.dot(-feet) > 0.0) {
                        body.vel = feet * CLING_PRESS + prev * s.run_speed;
                        self.wrap = Some((prev, feet, left - dt));
                        self.cling = Some(feet);
                    } else {
                        self.wrap = None;
                    }
                }
            } else {
                self.wrap = None;
            }
            if self.cling.is_some() {
                self.leaping = false;
                self.state = MoveState::Ground;
                self.air_jumps_left = s.air_jumps;
                self.rising_from_jump = false;
                return ev;
            }
        }

        // A stroking swimmer under water: weightless, gliding (its strokes
        // are its own).
        if s.stroke_drag > 0.0 && self.contacts.submerged > 0.5 {
            body.vel *= (-s.stroke_drag * dt).exp();
            self.state = MoveState::Air;
            self.rising_from_jump = false;
            return ev;
        }

        // A swimmer under water: steered, weightless.
        if s.swim_speed > 0.0 && self.contacts.submerged > 0.5 {
            let steer = Vec2::new(intent.move_x.clamp(-1.0, 1.0), intent.move_y.clamp(-1.0, 1.0));
            let dv = steer * s.swim_speed - body.vel;
            body.vel += dv.clamp_length_max(s.swim_accel * dt);
            self.state = MoveState::Air;
            self.rising_from_jump = false;
            return ev;
        }

        // Fly: in the air (or taking off), steered by move_x/move_y.
        if s.fly_speed > 0.0 && (!grounded || intent.move_y > 0.0) && self.contacts.submerged < 0.5 {
            let steer = Vec2::new(intent.move_x.clamp(-1.0, 1.0), intent.move_y.clamp(-1.0, 1.0));
            let mut want = steer * s.fly_speed;
            if steer.y == 0.0 {
                want.y = -s.fly_speed * 0.15;
            }
            let dv = want - body.vel;
            body.vel += dv.clamp_length_max(s.fly_accel * dt);
            self.state = MoveState::Air;
            self.rising_from_jump = false;
            return ev;
        }

        // Run (on rocket boots, faster: `rocket_run`).
        if grounded {
            self.rocket_carry = false;
        }
        let rocket_run = (self.rocketing || self.rocket_carry) && s.rocket_run > s.run_speed;
        let top = if rocket_run {
            s.rocket_run
        } else if self.sprinting {
            s.run_speed * s.sprint
        } else {
            s.run_speed
        };
        let target = intent.move_x.clamp(-1.0, 1.0) * top * if self.crouching { CROUCH_PACE } else { 1.0 };
        if rocket_run && !self.rocketing && target * body.vel.x <= 0.0 {
            self.rocket_carry = false;
        }
        // (On ice there's little grip to start, stop or turn with.)
        let turning = target * body.vel.x < 0.0 && s.turn_accel > 0.0;
        let accel = if grounded {
            (if turning { s.turn_accel } else if target != 0.0 { s.ground_accel } else { s.ground_decel }) * self.contacts.grip
        } else if self.wall_lock > 0.0 {
            s.air_accel * 0.25
        } else if self.rocketing && rocket_run {
            s.air_accel * ROCKET_STEER
        } else if self.coasting > 0.0 && target * body.vel.x >= 0.0 && body.vel.x.abs() > target.abs() {
            s.air_accel * COAST_SLOWS
        } else {
            s.air_accel
        };
        if self.swinging && !grounded {
            // On a rope: steering pumps the swing (up to a few times run
            // speed); left alone, it dies down to hanging still.
            let push = intent.move_x.clamp(-1.0, 1.0);
            if push != 0.0 && body.vel.x * push < s.run_speed * SWING_PUMP_MAX {
                body.vel.x += push * s.gravity * SWING_PUMP * dt;
            } else if push == 0.0 {
                let slow = 1.0 - (body.vel.x.abs() / SWING_SLOW).min(1.0);
                body.vel.x *= 1.0 - ((SWING_DAMP + SWING_SETTLE * slow) * dt).min(1.0);
            }
        } else {
            // (Carried on from rocketing: not slowed while it steers on.)
            let carried = self.rocket_carry && !self.rocketing && target * body.vel.x > 0.0 && body.vel.x.abs() > target.abs();
            if !carried && !breast {
                body.vel.x = approach(body.vel.x, target, accel * dt);
            }
        }

        // Wall slide.
        let wall_dir = if self.contacts.wall_left { -1.0 } else if self.contacts.wall_right { 1.0 } else { 0.0 };
        let pushing_wall = wall_dir != 0.0 && intent.move_x.signum() == wall_dir;
        self.state = if grounded {
            MoveState::Ground
        } else if s.wall_jump && pushing_wall && body.vel.y <= 0.0 {
            MoveState::WallSlide
        } else {
            MoveState::Air
        };
        if self.state == MoveState::WallSlide {
            self.air_jumps_left = s.air_jumps;
            self.air_dash_used = false;
        }

        // Swim: in water jump is a stroke toward where it steers (up if
        // nowhere): one on the press, then another every so often while
        // it's held. Between strokes the water's drag slows you: a glide.
        let swimming = self.contacts.submerged > 0.3 && !leaving;
        // (Rocket boots with fuel: held jump under water fires them, not
        // strokes.)
        let rocket_ready = s.rocket_time > 0.0 && self.rocket_left > 0.0;
        self.stroke_left -= dt;
        self.since_stroke += dt;
        let steer = Vec2::new(intent.move_x, intent.move_y);
        // A breaststroke (`swim_hold`): on the bottom it walks, till a way
        // up is held. (Held jump with rocket boots fuelled is theirs.)
        let boots = rocket_ready && intent.jump && !jump_pressed;
        let strokes = s.swim_hold && !leaving && self.contacts.submerged > 0.6 && (!grounded || intent.move_y > 0.3 || intent.jump) && !boots && (steer.length_squared() > 0.09 || intent.jump);
        let tall = body.half.y * 2.0;
        let leap = s.swim_hold
            && swimming
            && self.contacts.over.is_some_and(|over| {
                let out = over == 0 && self.dived && !grounded && intent.jump && !rocket_ready;
                out || jump_pressed && over as f32 <= tall * LEAPS_FROM
            });
        let breach = leap || !s.swim_hold && swimming && jump_pressed && self.contacts.submerged < BREACH;
        if strokes && !breach {
            let dir = if steer.length_squared() > 0.01 { steer.normalize() } else { Vec2::Y };
            if !self.stroking {
                // (Its first: straight into the pull; off the bottom, the
                // kick, pushing off.)
                self.stroke_phase = if grounded { KICK.0 } else { PULL.0 };
                self.kick_boost = 1.0;
                if grounded {
                    self.since_stroke = 0.0;
                }
            }
            self.stroking = true;
            let before = self.stroke_phase;
            // (A press of jump: the kick now, and harder; not again till
            // this one's done.)
            if jump_pressed && !(KICK.0..KICK.1).contains(&before) && self.since_stroke > KICK_AGAIN {
                self.stroke_phase = KICK.0;
                self.kick_boost = KICK_HARD;
                self.since_stroke = 0.0;
                ev.jumped = true;
            } else {
                self.stroke_phase += dt / STROKE;
                if before < KICK.0 && self.stroke_phase >= KICK.0 {
                    self.since_stroke = 0.0;
                    ev.jumped = true;
                }
                if self.stroke_phase >= 1.0 {
                    self.stroke_phase -= 1.0;
                    self.kick_boost = 1.0;
                }
            }
            let ph = self.stroke_phase;
            // (Each a swell: rising, then falling away.)
            let swell = |(a, b): (f32, f32)| if (a..b).contains(&ph) { (std::f32::consts::PI * (ph - a) / (b - a)).sin() } else { 0.0 };
            let push = (PULL_PUSH * swell(PULL) + KICK_PUSH * self.kick_boost * swell(KICK)) * s.swim_stroke / 225.0;
            if body.vel.dot(dir) < STROKE_TOP * s.swim_stroke / 225.0 {
                body.vel += dir * push * dt;
            }
            self.thrust = dir;
            self.buffer = 0.0;
        } else if !strokes {
            self.stroking = false;
        }
        // At the surface (its head out), a jump is a real jump: out of the
        // water, onto the bank.
        if leap {
            let deep = self.contacts.over.unwrap_or(0) as f32 + self.contacts.submerged * tall;
            body.vel.y = body.vel.y.max((2.0 * s.gravity * (deep + tall * LEAPS_TO)).sqrt());
            self.leaving = LEAPS_FOR;
            self.dived = false;
            self.stroking = false;
            self.stroke_left = s.swim_stroke_every;
            self.since_stroke = 0.0;
            self.buffer = 0.0;
            ev.jumped = true;
        } else if breach {
            body.vel.y = s.jump_speed() * BREACH_SPEED;
            self.stroke_left = s.swim_stroke_every;
            self.since_stroke = 0.0;
            self.buffer = 0.0;
            self.rising_from_jump = true;
            ev.jumped = true;
        } else if !s.swim_hold && swimming && intent.jump && (jump_pressed || (self.stroke_left <= 0.0 && !rocket_ready)) {
            let dir = if steer.length_squared() > 0.01 { steer.normalize() } else { Vec2::Y };
            body.vel = body.vel * 0.35 + dir * s.swim_stroke;
            self.stroke_left = s.swim_stroke_every;
            self.since_stroke = 0.0;
            self.buffer = 0.0;
            ev.jumped = true;
        }

        // Jump (buffered, with coyote time).
        if self.buffer > 0.0 {
            let v = s.jump_speed();
            if grounded || self.coyote > 0.0 {
                body.vel.y = v;
                ev.jumped = true;
                // (Off a wall: pushed away from it if it steers away, and
                // not holding on again a moment.)
                if wall_held != 0.0 && !grounded {
                    if intent.move_x * wall_held < 0.0 {
                        body.vel.x = -wall_held * s.run_speed;
                    }
                    self.leap = 0.15;
                }
            } else if s.wall_jump && wall_dir != 0.0 {
                body.vel = Vec2::new(-wall_dir * s.wall_jump_push, v);
                self.facing = -wall_dir;
                self.wall_lock = 0.18;
                ev.wall_jumped = true;
            } else if self.air_jumps_left > 0 {
                self.air_jumps_left -= 1;
                body.vel.y = v * 0.9;
                ev.air_jumped = true;
            }
            if ev.jumped || ev.wall_jumped || ev.air_jumped {
                self.buffer = 0.0;
                self.coyote = 0.0;
                self.rising_from_jump = true;
                self.leaping = s.cling;
                self.hold_left = s.jump_hold;
                self.state = MoveState::Air;
            }
        }

        // (A press in the air that wasn't a jump may fire the boots, as long
        // as it's held; a jump's own press never does: jump, then press
        // again and hold.)
        if jump_pressed && !grounded && !(ev.jumped || ev.wall_jumped || ev.air_jumped) {
            self.rocket_hold = true;
        }
        if !intent.jump {
            self.rocket_hold = false;
        }

        // Releasing jump early cuts the rise: short hops.
        if self.rising_from_jump && !intent.jump && body.vel.y > 0.0 {
            body.vel.y *= s.jump_cut;
            self.rising_from_jump = false;
        }
        if body.vel.y <= 0.0 {
            self.rising_from_jump = false;
        }

        // Rocket boots: jump pressed again in the air and held (not the
        // jump's own press: they never fire off the ground; any air jumps
        // are spent first, a press uses those); under water too, held after
        // a stroke, pushing through the water at about half the thrust and
        // speed. In the air, fire immediately on the press tick and boost
        // retro-braking while falling so catching a fall / hovering is crisp.
        self.rocket_left = self.rocket_left.min(s.rocket_time);
        let (thrust, top) = if swimming { (s.rocket_thrust * ROCKET_WATER.0, s.rocket_speed * ROCKET_WATER.1) } else { (s.rocket_thrust, s.rocket_speed) };
        // (Under water they push the way it steers, as weightless: up if
        // nowhere, off the bottom too (not into it); the water's drag slows
        // it when they stop.)
        let steer = Vec2::new(intent.move_x.clamp(-1.0, 1.0), intent.move_y.clamp(-1.0, 1.0));
        let dir = if swimming && steer != Vec2::ZERO { steer.normalize() } else { Vec2::Y };
        let air_fire = !swimming && !grounded && self.state == MoveState::Air && self.rocket_hold && (self.air_jumps_left == 0 || self.rocketing) && body.vel.y < top;
        let water_fire = swimming && !jump_pressed && (!grounded || dir.y > -0.5);
        if s.rocket_time > 0.0 && self.rocket_left > 0.0 && intent.jump && (air_fire || water_fire) {
            self.rocket_left -= dt;
            self.rocket_rest = 0.0;
            self.rocketing = true;
            // Keep firing seamlessly as you rocket up out of water into the air!
            self.rocket_hold = true;
            self.rocket_carry = s.rocket_run > s.run_speed && !swimming;
            if swimming {
                // (Against the water's own pull down too: it sinks less.)
                if body.vel.dot(dir) < top {
                    body.vel += dir * thrust * dt;
                }
            } else if body.vel.y < 0.0 {
                // Strong retro-braking while arresting a fall, smoothly clamping
                // at hover zero so feathering never slingshots upward.
                let brake = thrust * ROCKET_BRAKE;
                let to_zero = -body.vel.y / brake.max(1.0);
                if to_zero >= dt {
                    body.vel.y += brake * dt;
                } else {
                    body.vel.y = (thrust * (dt - to_zero)).min(top);
                }
            } else {
                body.vel.y = (body.vel.y + thrust * dt).min(top);
            }
            ev.rocket_dir = dir;
            self.thrust = dir;
            // (The rocket, not the jump, now: letting go doesn't cut it.)
            self.rising_from_jump = false;
            ev.rocketed = true;
        } else if s.rocket_time > 0.0 {
            self.rocketing = false;
            // Not firing (anywhere: the ground, the air, water) they fill
            // back up, a second's charge a second (two on the ground), a
            // moment after they stop; not while jump is held on empty in the
            // air (it'd sputter on for ever).
            let holding_empty = intent.jump && !grounded && self.rocket_left <= 0.0;
            self.rocket_rest = if holding_empty { 0.0 } else { self.rocket_rest + dt };
            if self.rocket_rest > ROCKET_RECHARGE_DELAY {
                let rate = if grounded { ROCKET_GROUND_REFILL } else { 1.0 };
                self.rocket_left = (self.rocket_left + dt * rate).min(s.rocket_time);
            }
        }

        // Gravity (none while a jump's rise is held).
        let holding = self.hold_left > 0.0 && intent.jump && body.vel.y > 0.0 && self.rising_from_jump;
        self.hold_left = if holding { self.hold_left - dt } else { 0.0 };
        // (On a rope or while rocket boots are firing: 1.0× gravity so fall
        // arrest and hover feathering stay smooth and predictable.)
        let g = s.gravity * if body.vel.y < 0.0 && !self.swinging && !self.rocketing { s.fall_gravity } else { 1.0 } * gravity_scale;
        if !holding {
            body.vel.y -= g * dt;
        }
        let max_fall = if self.state == MoveState::WallSlide { s.wall_slide_speed } else { s.max_fall.max(self.dive) };
        body.vel.y = body.vel.y.max(-max_fall);
        if wet > 0.0 {
            // (A breaststroke's glide: the water lets it run on.)
            body.vel *= if gliding { GLIDE_DRAG } else { s.swim_drag }.powf(dt * wet);
            // Sink slowly, not at falling speed (unless swimming down).
            if !treading {
                let max_sink = max_fall + (s.swim_max_fall - max_fall) * wet;
                body.vel.y = body.vel.y.max(-max_sink);
            }
        }
        ev
    }

    /// The rock a climber that hugs it has hold of, or takes hold of, though
    /// it isn't touching it: what it held (`was`) first, then what's beside
    /// it, then over it; none it's steering away from.
    fn hugs(&self, s: &MovementStats, was: Option<Vec2>, steer: Vec2) -> Option<Vec2> {
        if s.hugs_rock <= 0.0 || !s.cling || self.leaping && steer.y == 0.0 {
            return None;
        }
        let r = self.reach;
        let near = [(r[1], -Vec2::X), (r[2], Vec2::X), (r[3], Vec2::Y)];
        let mut near = near.into_iter().filter(|n| n.0 && steer.dot(n.1) > -0.35).map(|n| n.1);
        near.clone().find(|d| was == Some(*d)).or_else(|| near.find(|_| was.is_some()))
    }

    /// Weightless: nothing to steer against. Touching anything, or in reach
    /// of it (the ground, a wall, a ceiling; a climber, the wall behind),
    /// it holds on
    /// and crawls along it where it steers; a jump pushes off it, toward
    /// where it steers and away from it (straight away if it steers
    /// nowhere). Off everything it drifts on as it was going; rocket boots
    /// thrust the way it steers (up if nowhere).
    fn float(&mut self, s: &MovementStats, intent: &Intent, body: &mut Body, dt: f32, jump_pressed: bool, ev: &mut MoveEvents) {
        let c = self.contacts;
        self.state = MoveState::Air;
        self.rising_from_jump = false;
        self.sprinting = false;
        self.crouching = false;
        self.cling = None;
        self.wrap = None;
        self.leap = (self.leap - dt).max(0.0);
        let steer = Vec2::new(intent.move_x.clamp(-1.0, 1.0), intent.move_y.clamp(-1.0, 1.0)).clamp_length_max(1.0);
        if s.bounces {
            self.float_free(s, intent, body, dt, jump_pressed, steer, ev);
            return;
        }
        // What it touches, the way its feet would point onto each; of
        // those, the one it can go along the way it steers.
        let r = self.reach;
        let held = [(c.ground || r[0], -Vec2::Y), (c.wall_left || r[1], -Vec2::X), (c.wall_right || r[2], Vec2::X), (c.ceiling || r[3], Vec2::Y), (s.cling && self.backed, Vec2::ZERO)];
        let along = |feet: Vec2| steer - feet * steer.dot(feet);
        let feet = held.iter().filter(|h| h.0).map(|h| h.1).max_by(|a, b| along(*a).length().total_cmp(&along(*b).length()));
        if let Some(feet) = feet.filter(|_| self.leap <= 0.0) {
            self.air_jumps_left = s.air_jumps;
            self.air_dash_used = false;
            if jump_pressed {
                let away = (along(feet) - feet).normalize_or_zero();
                let away = if away == Vec2::ZERO { steer } else { away };
                body.vel = away * s.run_speed * PUSH_OFF;
                self.leap = PUSHED_OFF;
                self.buffer = 0.0;
                ev.jumped = true;
                return;
            }
            body.vel = along(feet) * s.run_speed * CRAWL + feet * CLING_PRESS;
            self.state = MoveState::Ground;
            self.cling = (feet.y >= 0.0).then_some(feet);
            return;
        }
        // Rocket boots: held jump (pressed off the ground) thrusts.
        if !intent.jump {
            self.rocket_hold = false;
        } else if jump_pressed {
            self.rocket_hold = true;
        }
        self.rocket_left = self.rocket_left.min(s.rocket_time);
        self.float_rocket(s, intent, body, dt, steer, ev);
        // (What little gravity there's left.)
        body.vel.y -= s.gravity * dt;
    }

    /// Weightless rocket boots: held jump (pressed off the ground) thrusts
    /// the way it steers (up if nowhere), to `ROCKET_FLOAT`'s share of
    /// their top speed that way (still firing past it: fuel burnt, no
    /// faster).
    fn float_rocket(&mut self, s: &MovementStats, intent: &Intent, body: &mut Body, dt: f32, steer: Vec2, ev: &mut MoveEvents) {
        self.rocket_left = self.rocket_left.min(s.rocket_time);
        let dir = if steer == Vec2::ZERO { Vec2::Y } else { steer.normalize() };
        if s.rocket_time > 0.0 && self.rocket_left > 0.0 && intent.jump && self.rocket_hold {
            self.rocket_left -= dt;
            self.rocket_rest = 0.0;
            self.rocketing = true;
            if body.vel.dot(dir) < s.rocket_speed * ROCKET_FLOAT.1 {
                body.vel += dir * s.rocket_thrust * ROCKET_FLOAT.0 * dt;
            }
            ev.rocketed = true;
            ev.rocket_dir = dir;
        } else if s.rocket_time > 0.0 {
            self.rocketing = false;
            self.rocket_rest += dt;
            if self.rocket_rest > ROCKET_RECHARGE_DELAY && !(intent.jump && self.rocket_left <= 0.0) {
                self.rocket_left = (self.rocket_left + dt).min(s.rocket_time);
            }
        }
    }

    /// Weightless, bouncing (`MovementStats::bounces`): it never takes
    /// hold. What it hit last tick throws it back off (`REBOUND` of its
    /// speed into it, `SKID` of it along); slow into it, it comes to rest
    /// against it, and a jump there pushes off it (away, and toward where
    /// it steers), the boots ready to fire if it's held on. Off everything
    /// it drifts on; rocket boots as `float_rocket`.
    #[allow(clippy::too_many_arguments)]
    fn float_free(&mut self, s: &MovementStats, intent: &Intent, body: &mut Body, dt: f32, jump_pressed: bool, steer: Vec2, ev: &mut MoveEvents) {
        let c = self.contacts;
        let was = self.pre_vel;
        // (Each side it hit, if it was going into it.)
        let mut touching = Vec2::ZERO;
        let mut bounce = |into: f32, normal: Vec2, vel: &mut Vec2| {
            touching += normal;
            if into > 0.0 {
                let back = into * REBOUND;
                let along = *vel - normal * vel.dot(normal);
                *vel = along * SKID + normal * if back < REST { 0.0 } else { back };
            }
        };
        let mut v = body.vel;
        if c.ground {
            bounce(-was.y, Vec2::Y, &mut v);
        }
        if c.ceiling {
            bounce(was.y, -Vec2::Y, &mut v);
        }
        if c.wall_left {
            bounce(-was.x, Vec2::X, &mut v);
        }
        if c.wall_right {
            bounce(was.x, -Vec2::X, &mut v);
        }
        body.vel = v;
        if !intent.jump {
            self.rocket_hold = false;
        } else if jump_pressed {
            self.rocket_hold = true;
        }
        let away = touching.normalize_or_zero();
        if away != Vec2::ZERO && jump_pressed && body.vel.length() < s.run_speed * PUSH_OFF * 0.5 {
            let push = (away + steer * 0.7).normalize_or(away);
            body.vel = push * s.run_speed * PUSH_OFF;
            self.buffer = 0.0;
            ev.jumped = true;
        } else {
            self.float_rocket(s, intent, body, dt, steer, ev);
        }
        // (A thruster pack, let go of: it brings you to a stop.)
        if s.stabilise && steer == Vec2::ZERO && !self.rocketing {
            body.vel *= (-STABILISE * dt).exp();
            if body.vel.length() < STABILISE_STOP {
                body.vel = Vec2::ZERO;
            }
        }
        body.vel.y -= s.gravity * dt;
        self.pre_vel = body.vel;
    }

    /// Record contacts from `move_and_collide`; returns landing speed if landed.
    pub fn after_move(&mut self, contacts: Contacts) -> Option<f32> {
        let landed = (contacts.ground && !self.contacts.ground).then_some(contacts.impact);
        self.contacts = contacts;
        landed
    }
}

#[inline]
fn approach(v: f32, target: f32, step: f32) -> f32 {
    if v < target { (v + step).min(target) } else { (v - step).max(target) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::move_and_collide;
    use crate::body::tests::Ascii;

    const DT: f32 = 1.0 / 60.0;

    fn room() -> Ascii {
        let wall = format!("#{}#", " ".repeat(148));
        let floor = "#".repeat(150);
        let mut rows = vec![wall.as_str(); 120];
        rows.push(&floor);
        Ascii::new(&rows)
    }

    fn tick(g: &Ascii, s: &MovementStats, l: &mut Locomotion, b: &mut Body, i: Intent) -> MoveEvents {
        let ev = l.steer(s, &i, b, DT);
        let c = move_and_collide(g, b, DT);
        l.after_move(c);
        ev
    }

    fn settle(g: &Ascii, s: &MovementStats, l: &mut Locomotion, b: &mut Body) {
        for _ in 0..60 {
            tick(g, s, l, b, Intent::default());
        }
        assert!(l.grounded());
    }

    fn player() -> (MovementStats, Locomotion, Body) {
        let s = MovementStats { dash_speed: 390.0, air_jumps: 1, wall_jump: true, ..Default::default() };
        let mut b = Body::new(Vec2::new(30.0, 15.0), Vec2::new(12.0, 24.0));
        b.step_height = s.step_height;
        (s, Locomotion::default(), b)
    }

    /// Run, let go: on ice it slides on long after; on stone it stops.
    #[test]
    fn ice_is_slippery() {
        let slide = |floor: &str| {
            let mut rows = vec!["#                                                                                                  #"; 80];
            let f = floor.repeat(100);
            rows.push(&f);
            let g = Ascii::new(&rows);
            let (s, mut l, mut b) = player();
            settle(&g, &s, &mut l, &mut b);
            for _ in 0..40 {
                tick(&g, &s, &mut l, &mut b, Intent { move_x: 1.0, ..default_intent() });
            }
            let at = b.pos.x;
            for _ in 0..60 {
                tick(&g, &s, &mut l, &mut b, Intent::default());
            }
            b.pos.x - at
        };
        let (stone, ice) = (slide("#"), slide("="));
        assert!(stone < 6.0, "stone stops it: {stone}");
        assert!(ice > stone * 3.0 + 10.0, "ice slides it on: {ice} (stone {stone})");
    }

    /// Dash held on past its end: a sprint, faster than the run, kept while
    /// it's held and steered on; let go, back to a run. A dash let go is
    /// no sprint.
    #[test]
    fn a_held_dash_runs_on_as_a_sprint() {
        let wide = "#".to_string() + &" ".repeat(600) + "#";
        let mut rows = vec![wide.as_str(); 60];
        let floor = "#".repeat(602);
        rows.push(&floor);
        let g = Ascii::new(&rows);
        let (mut s, mut l, mut b) = player();
        s.sprint = 1.5;
        settle(&g, &s, &mut l, &mut b);
        let go = |dash| Intent { move_x: 1.0, dash, ..default_intent() };
        for _ in 0..20 {
            tick(&g, &s, &mut l, &mut b, go(false));
        }
        for _ in 0..30 {
            tick(&g, &s, &mut l, &mut b, go(true));
        }
        assert!(l.sprinting, "sprinting after the dash");
        assert!((b.vel.x - s.run_speed * 1.5).abs() < 1.0, "at a sprint: {}", b.vel.x);
        for _ in 0..30 {
            tick(&g, &s, &mut l, &mut b, go(false));
        }
        assert!(!l.sprinting && (b.vel.x - s.run_speed).abs() < 1.0, "let go, a run: {}", b.vel.x);
        // (A dash tapped: no sprint after it.)
        tick(&g, &s, &mut l, &mut b, go(true));
        for _ in 0..30 {
            tick(&g, &s, &mut l, &mut b, go(false));
        }
        assert!(!l.sprinting);
    }

    /// A jump off a rope (`jump_off`), held, rises as high as one off the
    /// ground (with Terraria's held rise, `jump_hold`: before, letting go of
    /// a rope gave only the jump's first push, less than half its height);
    /// let go early, a hop.
    #[test]
    fn a_jump_off_a_rope_rises_as_a_ground_jump_does() {
        let g = room();
        let (mut s, mut l, mut b) = player();
        s.jump_hold = 0.12;
        s.jump_height = 63.0;
        s.air_jumps = 0;
        settle(&g, &s, &mut l, &mut b);
        let rise = |l: &mut Locomotion, b: &mut Body, hold: usize| {
            let from = b.bottom();
            let mut top = from;
            for i in 0..90 {
                tick(&g, &s, l, b, Intent { jump: i < hold, ..default_intent() });
                top = top.max(b.bottom());
            }
            top - from
        };
        let ground = rise(&mut l, &mut b, 40);
        // Hanging in the air, still: let go with a jump, held.
        settle(&g, &s, &mut l, &mut b);
        b.pos.y += 30.0;
        b.vel = Vec2::ZERO;
        l.jump_off(&s, &Intent { jump: true, ..default_intent() }, &mut b, 0.5);
        let from = b.bottom();
        let mut top = from;
        for _ in 0..90 {
            tick(&g, &s, &mut l, &mut b, Intent { jump: true, ..default_intent() });
            top = top.max(b.bottom());
        }
        let off_rope = top - from;
        assert!((off_rope - ground).abs() < 4.0, "off a rope {off_rope:.1}, off the ground {ground:.1}");
        // Tapped: a hop.
        settle(&g, &s, &mut l, &mut b);
        b.pos.y += 30.0;
        b.vel = Vec2::ZERO;
        l.jump_off(&s, &Intent { jump: true, ..default_intent() }, &mut b, 0.5);
        let from = b.bottom();
        let mut top = from;
        for _ in 0..90 {
            tick(&g, &s, &mut l, &mut b, Intent::default());
            top = top.max(b.bottom());
        }
        assert!(top - from < ground * 0.6, "a tap's a hop: {:.1}", top - from);
    }

    /// Rocket boots: a jump, then jump pressed again in the air and held,
    /// climbs far past a jump's height, for as long as the fuel lasts (the
    /// jump's own press, held, doesn't fire them); not firing (in the air
    /// too), it fills again over as long as it fires (not at once on
    /// landing).
    #[test]
    fn rocket_boots_climb_while_jump_is_held() {
        let mut rows = vec!["#                                                                                                  #"; 400];
        rows.push("####################################################################################################");
        let g = Ascii::new(&rows);
        let (mut s, mut l, mut b) = player();
        s.air_jumps = 0;
        // (A jump held 9 ticks, let go 2, then held again.)
        let apex = |s: &MovementStats, l: &mut Locomotion, b: &mut Body, frames: usize| {
            settle(&g, s, l, b);
            let floor = b.bottom();
            let mut top = floor;
            for i in 0..frames {
                tick(&g, s, l, b, Intent { jump: !(9..11).contains(&i), ..default_intent() });
                top = top.max(b.bottom());
            }
            top - floor
        };
        let plain = apex(&s, &mut l, &mut b, 90);
        s.rocket_time = 1.0;
        let (mut l2, mut b2) = (Locomotion::default(), Body::new(Vec2::new(20.0, 10.0), Vec2::new(8.0, 16.0)));
        let rocket = apex(&s, &mut l2, &mut b2, 80);
        assert!(rocket > plain * 2.0, "rocket {rocket} vs a jump {plain}");
        // The jump's own press held: no rocket (it never fires off the ground).
        let (mut l3, mut b3) = (Locomotion::default(), Body::new(Vec2::new(60.0, 10.0), Vec2::new(8.0, 16.0)));
        settle(&g, &s, &mut l3, &mut b3);
        l3.rocket_left = 1.0;
        for _ in 0..40 {
            tick(&g, &s, &mut l3, &mut b3, Intent { jump: true, ..default_intent() });
        }
        assert!((l3.rocket_left - 1.0).abs() < 1e-3, "held from the ground: the boots didn't fire ({} left)", l3.rocket_left);
        assert!(l2.rocket_left <= 0.0, "the fuel ran out (80 ticks in, still up)");
        // Let go, still high up: after a moment it fills as it falls, over
        // as long as it fires (not at once).
        let delay = (ROCKET_RECHARGE_DELAY * 60.0).ceil() as usize;
        for _ in 0..delay {
            tick(&g, &s, &mut l2, &mut b2, Intent::default());
        }
        assert!(l2.rocket_left < 0.02, "not during the pause: {}", l2.rocket_left);
        for _ in 0..3 {
            tick(&g, &s, &mut l2, &mut b2, Intent::default());
        }
        assert!(!l2.grounded(), "still in the air");
        assert!((l2.rocket_left - 3.0 / 60.0).abs() < 0.02, "3 ticks after the pause, in the air: filling, {}", l2.rocket_left);
        for _ in 0..57 {
            tick(&g, &s, &mut l2, &mut b2, Intent::default());
        }
        assert!((l2.rocket_left - 1.0).abs() < 1e-3, "a second after it: full, {}", l2.rocket_left);
    }

    /// A body on a rope swings down and up the other side nearly as high
    /// as it started (the rope keeps its speed), and never past the rope's
    /// length.
    #[test]
    fn a_rope_swings_and_holds() {
        let mut rows = vec!["#                                                                                                                                                                                                      #"; 200];
        rows.push("########################################################################################################################################################################################################");
        let g = Ascii::new(&rows);
        let at = Vec2::new(100.0, 150.0);
        let mut b = Body::new(at + Vec2::new(-60.0, 0.0), Vec2::new(8.0, 16.0));
        let (mut top_right, mut far) = (f32::MIN, 0.0f32);
        let mut crossed = false;
        for _ in 0..240 {
            // (Falling freely: no steering to brake it.)
            b.vel.y -= 1100.0 * DT;
            tether(&mut b, at, 60.0, DT);
            move_and_collide(&g, &mut b, DT);
            far = far.max(b.pos.distance(at));
            if b.pos.x > at.x {
                crossed = true;
                top_right = top_right.max(b.pos.y);
            }
        }
        assert!(crossed, "it swung through");
        assert!(far < 61.5, "held at the rope's length: {far}");
        assert!(top_right > at.y - 12.0, "it swung up the far side to {top_right} (from {})", at.y);
    }

    /// On a rope, left alone (a heavy fall, as the tempos have), the swing
    /// dies down: it doesn't pump itself higher.
    #[test]
    fn a_rope_swing_left_alone_dies_down() {
        let mut rows = vec!["#                                                                                                                                                                                                      #"; 200];
        rows.push("########################################################################################################################################################################################################");
        let g = Ascii::new(&rows);
        let s = MovementStats { gravity: 1450.0, fall_gravity: 1.5, ..Default::default() };
        let at = Vec2::new(100.0, 150.0);
        let mut b = Body::new(at + Vec2::new(-50.0, -30.0), Vec2::new(8.0, 16.0));
        let mut l = Locomotion { swinging: true, ..Default::default() };
        let mut reach = [0.0f32; 2];
        for n in 0..600 {
            l.steer(&s, &Intent::default(), &mut b, DT);
            tether(&mut b, at, 58.0, DT);
            let c = move_and_collide(&g, &mut b, DT);
            l.after_move(c);
            let x = (b.pos.x - at.x).abs();
            if n < 120 {
                reach[0] = reach[0].max(x);
            } else if n >= 480 {
                reach[1] = reach[1].max(x);
            }
        }
        assert!(reach[1] < reach[0] * 0.08, "it swung out {:.0} at first, {:.0} after 8 s", reach[0], reach[1]);
    }

    fn open_room() -> Vec<&'static str> {
        let mut rows = vec!["#                                                                                                                                                                                                      #"; 200];
        rows.push("########################################################################################################################################################################################################");
                rows
    }

    /// Left alone on a rope it hangs still soon: a good third of its swing
    /// gone in two seconds, all but nothing in seven.
    #[test]
    fn a_dangle_settles_in_seconds() {
        let g = Ascii::new(&open_room());
        let s = MovementStats { gravity: 1450.0, fall_gravity: 1.5, ..Default::default() };
        let at = Vec2::new(100.0, 150.0);
        let mut b = Body::new(at + Vec2::new(-50.0, -30.0), Vec2::new(8.0, 16.0));
        let mut l = Locomotion { swinging: true, ..Default::default() };
        let mut reach = [0.0f32; 3];
        for n in 0..480 {
            l.steer(&s, &Intent::default(), &mut b, DT);
            tether(&mut b, at, 58.0, DT);
            let c = move_and_collide(&g, &mut b, DT);
            l.after_move(c);
            let x = (b.pos.x - at.x).abs();
            let i = if n < 60 { 0 } else if (120..180).contains(&n) { 1 } else if n >= 420 { 2 } else { continue };
            reach[i] = reach[i].max(x);
        }
        println!("a dangle: {:.1} at first, {:.1} in the third second, {:.2} in the eighth", reach[0], reach[1], reach[2]);
        assert!(reach[1] < reach[0] * 0.65, "{:.0} at first, {:.0} in the third second", reach[0], reach[1]);
        assert!(reach[2] < 2.0, "still by seven seconds: {:.1}", reach[2]);
    }

    /// Swung into a wall on a rope it comes back off it, slower, and again
    /// less; it isn't stopped dead there, and it doesn't bounce for ever.
    #[test]
    fn a_swing_into_a_wall_comes_back_off_it() {
        let g = Ascii::new(&open_room());
        let s = MovementStats { gravity: 1450.0, fall_gravity: 1.5, ..Default::default() };
        // (Hung 40 from the left wall on 120 of rope, let go from the right:
        // the wall's in the way of the swing's far side.)
        let at = Vec2::new(49.0, 150.0);
        let mut b = Body::new(at + Vec2::new(100.0, -66.0), Vec2::new(8.0, 16.0));
        let mut l = Locomotion { swinging: true, ..Default::default() };
        let (mut hits, mut back) = (Vec::new(), 0.0f32);
        for _ in 0..600 {
            l.steer(&s, &Intent::default(), &mut b, DT);
            tether(&mut b, at, 120.0, DT);
            let before = b.vel;
            let c = move_and_collide(&g, &mut b, DT);
            if let Some(hit) = swing_rebound(&mut b, before, &c) {
                hits.push(hit);
                back = back.max(b.vel.x);
            }
            l.after_move(c);
        }
        println!("into the wall at {hits:?}, back off it at {back:.0}");
        assert!(!hits.is_empty(), "it hit the wall: {hits:?}");
        assert!(back > hits[0] * 0.3, "it came off the wall: hit at {:.0}, back at {back:.0}", hits[0]);
        assert!(hits.windows(2).all(|w| w[1] < w[0]), "each time softer: {hits:?}");
        assert!(hits.len() < 12 && b.vel.length() < 30.0, "and it comes to hang: {hits:?}, still going {:.0}", b.vel.length());
    }

    /// Hauled up a rope in mid swing, the swing dies as the rope shortens:
    /// it doesn't whip wider.
    #[test]
    fn hauling_in_a_rope_calms_the_swing() {
        let g = Ascii::new(&open_room());
        let at = Vec2::new(100.0, 150.0);
        let swing = |haul: f32| {
            let mut b = Body::new(at + Vec2::new(-50.0, -30.0), Vec2::new(8.0, 16.0));
            let (mut len, mut late) = (58.0f32, 0.0f32);
            for n in 0..120 {
                // (Falling freely: nothing but the rope slows it.)
                b.vel.y -= 1450.0 * DT;
                len = (len - haul * DT).max(24.0);
                tether(&mut b, at, len, DT);
                move_and_collide(&g, &mut b, DT);
                if n >= 90 {
                    late = late.max((b.pos.x - at.x).abs());
                }
            }
            late
        };
        let (held, hauled) = (swing(0.0), swing(30.0));
        assert!(held > 30.0, "left at its length it still swings wide: {held:.0}");
        assert!(hauled < held * 0.25, "hauled in: {hauled:.1} out, {held:.0} when not");
    }

    #[test]
    fn full_jump_reaches_the_configured_height() {
        let g = room();
        let (s, mut l, mut b) = player();
        settle(&g, &s, &mut l, &mut b);
        let floor = b.bottom();
        let mut apex = floor;
        for _ in 0..90 {
            tick(&g, &s, &mut l, &mut b, Intent { jump: true, ..default_intent() });
            apex = apex.max(b.bottom());
        }
        let h = apex - floor;
        assert!((h - s.jump_height).abs() < 4.5, "jumped {h} cells, wanted {}", s.jump_height);
    }

    /// Terraria's jump: held, it rises at a steady speed for `jump_hold`,
    /// then arcs over, to the same height, longer in the air; let go early,
    /// it stops rising under power.
    #[test]
    fn a_held_jump_rises_steadily_then_arcs_to_the_same_height() {
        let g = room();
        let (base, _, _) = player();
        let s = MovementStats { jump_hold: 0.25, gravity: 514.0, fall_gravity: 1.0, jump_height: 38.0, jump_cut: 1.0, ..base };
        let (_, mut l, mut b) = player();
        settle(&g, &s, &mut l, &mut b);
        let floor = b.bottom();
        let (mut apex, mut air) = (floor, 0);
        let mut speeds = Vec::new();
        for t in 0..120 {
            tick(&g, &s, &mut l, &mut b, Intent { jump: true, ..default_intent() });
            apex = apex.max(b.bottom());
            if b.bottom() > floor + 0.5 {
                air = t;
            }
            speeds.push(b.vel.y);
        }
        assert!((apex - floor - 38.0).abs() < 3.0, "a held jump reached {} cells", apex - floor);
        assert!((speeds[5] - speeds[10]).abs() < 1.0, "steady while held: {} then {}", speeds[5], speeds[10]);
        assert!(air > 40, "in the air {air} ticks");
        // Let go at once: a hop.
        let (_, mut l, mut b) = player();
        settle(&g, &s, &mut l, &mut b);
        let mut hop = floor;
        for t in 0..90 {
            tick(&g, &s, &mut l, &mut b, Intent { jump: t < 2, ..default_intent() });
            hop = hop.max(b.bottom());
        }
        assert!(hop - floor < 20.0, "a tapped held-jump hopped {} cells", hop - floor);
    }

    /// Steering against its run on the ground: it turns at `turn_accel`.
    #[test]
    fn turning_round_skids_at_the_turn_rate() {
        let g = room();
        let (base, _, _) = player();
        let turn = |turn_accel: f32| {
            let s = MovementStats { ground_accel: 200.0, turn_accel, ..base.clone() };
            let (_, mut l, mut b) = player();
            settle(&g, &s, &mut l, &mut b);
            b.vel.x = s.run_speed;
            tick(&g, &s, &mut l, &mut b, Intent { move_x: -1.0, ..default_intent() });
            s.run_speed - b.vel.x
        };
        let (plain, skid) = (turn(0.0), turn(1000.0));
        assert!(skid > plain * 3.0, "a skid turns faster: {skid} vs {plain} a tick");
    }

    #[test]
    fn tapping_jump_gives_a_short_hop() {
        let g = room();
        let (s, mut l, mut b) = player();
        settle(&g, &s, &mut l, &mut b);
        let floor = b.bottom();
        let mut apex = floor;
        for t in 0..90 {
            tick(&g, &s, &mut l, &mut b, Intent { jump: t < 3, ..default_intent() });
            apex = apex.max(b.bottom());
        }
        assert!(apex - floor < s.jump_height * 0.5, "short hop was {} cells", apex - floor);
    }

    #[test]
    fn jump_pressed_just_before_landing_is_buffered() {
        let g = room();
        let (s, mut l, mut b) = player();
        settle(&g, &s, &mut l, &mut b);
        b.pos.y += 6.0; // a few cells above ground, falling
        l.after_move(Default::default());
        let mut jumped = false;
        for t in 0..30 {
            // Press once while still airborne, then hold.
            let ev = tick(&g, &s, &mut l, &mut b, Intent { jump: t >= 1, ..default_intent() });
            jumped |= ev.jumped;
        }
        assert!(jumped, "buffered jump fired on landing");
    }

    /// Walking down a stair of small steps: it stays on the ground (walks
    /// down each), never a hop.
    #[test]
    fn walking_down_small_steps_stays_on_the_ground() {
        // (A cell or two lower every 15 cells to the right.)
        let g = Ascii::new(&[
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "##                                                                           #",
            "###############                                                              #",
            "###############                                                              #",
            "##############################                                               #",
            "#############################################                                #",
            "#############################################                                #",
            "############################################################                 #",
            "##############################################################################",
            "##############################################################################",
        ]);
        let (s, mut l, mut b) = player();
        b.pos = Vec2::new(8.0, 30.0);
        settle(&g, &s, &mut l, &mut b);
        let mut airborne = 0;
        for _ in 0..40 {
            tick(&g, &s, &mut l, &mut b, Intent { move_x: -1.0, ..default_intent() });
        }
        b.pos.x = 8.0;
        settle(&g, &s, &mut l, &mut b);
        for _ in 0..40 {
            tick(&g, &s, &mut l, &mut b, Intent { move_x: 1.0, ..default_intent() });
            if !l.grounded() {
                airborne += 1;
            }
        }
        assert!(b.pos.x > 60.0, "walked down the stair: {:?}", b.pos);
        assert_eq!(airborne, 0, "never off the ground");
    }

    #[test]
    fn coyote_time_allows_late_jumps_off_ledges() {
        // (A ledge taller than a step: off it, it falls; lower, it would
        // walk down onto the floor.)
        let g = Ascii::new(&[
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "##                                                            #",
            "#######################                                       #",
            "#######################                                       #",
            "#######################                                       #",
            "#######################                                       #",
            "#######################                                       #",
            "#######################                                       #",
            "#######################                                       #",
            "#######################                                       #",
            "#######################                                       #",
            "############################################################## ",
            "############################################################## ",
        ]);
        let (s, mut l, mut b) = player();
        b.pos = Vec2::new(12.0, 18.0);
        settle(&g, &s, &mut l, &mut b);
        // Run off the ledge, press jump 3 ticks after leaving it.
        let mut left_at = None;
        let mut jumped = false;
        for t in 0..60 {
            let off = left_at.is_some_and(|l0| t >= l0 + 3);
            let ev = tick(&g, &s, &mut l, &mut b, Intent { move_x: 1.0, jump: off, ..default_intent() });
            if left_at.is_none() && !l.grounded() {
                left_at = Some(t);
            }
            jumped |= ev.jumped;
        }
        assert!(jumped, "coyote jump");
    }

    #[test]
    fn dash_covers_a_fixed_distance_without_falling() {
        let g = room();
        let (s, mut l, mut b) = player();
        settle(&g, &s, &mut l, &mut b);
        b.pos.y += 20.0;
        l.after_move(Default::default());
        let (x0, y0) = (b.pos.x, b.pos.y);
        let ticks = (s.dash_time / DT).round() as usize;
        for t in 0..ticks {
            tick(&g, &s, &mut l, &mut b, Intent { dash: t == 0, ..default_intent() });
        }
        let dx = b.pos.x - x0;
        let expect = s.dash_speed * s.dash_time;
        assert!((dx - expect).abs() < s.dash_speed * DT * 1.5, "dashed {dx}, expected ~{expect}");
        assert!((b.pos.y - y0).abs() < 1.0, "no gravity during dash");
    }

    #[test]
    fn coasting_keeps_what_it_has_sideways_until_it_steers_back_or_it_runs_out() {
        let g = room();
        let after = |coast: f32, steer: f32, ticks: usize| {
            let (s, mut l, mut b) = player();
            settle(&g, &s, &mut l, &mut b);
            b.vel = Vec2::new(130.0, 400.0);
            l.contacts.ground = false;
            l.coast(coast);
            for _ in 0..ticks {
                l.steer(&s, &Intent { move_x: steer, ..default_intent() }, &mut b, 1.0 / 60.0);
            }
            b.vel.x
        };
        assert!(after(0.0, 0.0, 9) < 1.0, "no coasting: stopped at once");
        assert!(after(0.3, 0.0, 9) > 95.0, "coasting, no key held: still going");
        assert!(after(0.3, -1.0, 9) < 0.0, "steering back turns it as ever");
        assert!(after(0.1, 0.0, 18) < 1.0, "run out: it stops");
    }

    #[test]
    fn knockback_removes_control_temporarily() {
        let g = room();
        let (s, mut l, mut b) = player();
        settle(&g, &s, &mut l, &mut b);
        l.knock(&mut b, Vec2::new(-150.0, 100.0), 0.3);
        tick(&g, &s, &mut l, &mut b, Intent { move_x: 1.0, ..default_intent() });
        assert!(b.vel.x < 0.0, "input ignored while stunned");
        for _ in 0..40 {
            tick(&g, &s, &mut l, &mut b, Intent { move_x: 1.0, ..default_intent() });
        }
        assert!(b.vel.x > 0.0, "control returns");
    }

    fn default_intent() -> Intent {
        Intent::default()
    }

    #[test]
    fn a_breaststroke_surges_on_the_kick_and_glides() {
        // A pool 60 deep and 1200 across.
        let wall = format!("#{}#", " ".repeat(1200));
        let water = format!("#{}#", "~".repeat(1200));
        let floor = "#".repeat(1202);
        let mut rows = vec![wall.as_str(); 20];
        rows.extend(vec![water.as_str(); 60]);
        rows.push(floor.as_str());
        let g = Ascii::new(&rows);
        let (mut s, mut l, mut b) = player();
        s.swim_hold = true;
        b.pos = Vec2::new(30.0, 30.0);
        let (mut y0, x0) = (b.pos.y, b.pos.x);
        let (mut kicks, mut speeds, mut was) = (0, Vec::new(), 60.0);
        let n = (STROKE * 4.0 * 60.0) as usize;
        for i in 0..n {
            tick(&g, &s, &mut l, &mut b, Intent { move_x: 1.0, ..default_intent() });
            if l.since_stroke() < was {
                kicks += 1;
            }
            was = l.since_stroke();
            if i == n / 2 {
                y0 = b.pos.y;
            }
            if i >= n / 2 {
                speeds.push(b.vel.x);
            }
        }
        let (most, least) = (speeds.iter().cloned().fold(0.0, f32::max), speeds.iter().cloned().fold(f32::MAX, f32::min));
        let mean = speeds.iter().sum::<f32>() / speeds.len() as f32;
        println!("breaststroke: {kicks} kicks, {:.0} cells in {:.1} s, speed {least:.0} to {most:.0}, mean {mean:.0}", b.pos.x - x0, STROKE * 4.0);
        assert_eq!(kicks, 4, "a kick a stroke");
        assert!(most > least * 2.2 && least > 15.0, "it surges and glides, never stopping: {least} to {most}");
        assert!((b.pos.y - y0).abs() < 1.0, "held level, it keeps its depth: {} from {y0}", b.pos.y);
    }

    #[test]
    fn falling_into_deep_water_slows_you_and_strokes_swim_you_up() {
        // A pool 60 deep (rows 1..=60) under 40 of air.
        let mut rows = vec!["#                                                                                                  #"; 40];
        rows.extend(vec!["#~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~#"; 60]);
        rows.push("####################################################################################################");
        let g = Ascii::new(&rows);
        let (s, mut l, mut b) = player();
        b.pos = Vec2::new(50.0, 95.0);
        b.vel = Vec2::new(0.0, -s.max_fall);
        let surface = 61.0;
        let mut depth_at_slow = None;
        for _ in 0..120 {
            tick(&g, &s, &mut l, &mut b, Intent::default());
            if b.pos.y < surface && b.vel.y > -s.swim_max_fall - 1.0 && depth_at_slow.is_none() {
                depth_at_slow = Some(surface - b.pos.y);
            }
        }
        let depth = depth_at_slow.expect("slowed in the water");
        assert!(depth < 40.0, "down to sinking speed within {depth} cells, well above the bottom");
        assert!(b.vel.y >= -s.swim_max_fall - 0.5, "sinks slowly: {}", b.vel.y);
        // Stroke up: tap jump.
        let start = b.pos.y;
        for k in 0..120 {
            tick(&g, &s, &mut l, &mut b, Intent { jump: k % 12 < 2, ..Default::default() });
        }
        assert!(b.pos.y > start + 10.0, "swam up from {start} to {}", b.pos.y);
    }

    fn deep_pool() -> Ascii {
        let mut rows = vec!["#                                                                                                  #"; 10];
        rows.extend(vec!["#~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~#"; 90]);
        rows.push("####################################################################################################");
        Ascii::new(&rows)
    }

    /// Floating with its head out, a jump leaves the water like a jump; deep
    /// under, it's a stroke.
    #[test]
    fn a_jump_at_the_surface_clears_the_water() {
        let mut rows = vec!["#                              #"; 70];
        rows.extend(vec!["#~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~#"; 30]);
        rows.push("################################");
        let g = Ascii::new(&rows);
        let surface = 31.0;
        let rise = |bottom: f32| {
            let (s, mut l, mut b) = player();
            b.pos = Vec2::new(15.0, bottom + b.half.y);
            tick(&g, &s, &mut l, &mut b, Intent::default());
            let mut top = f32::MIN;
            for k in 0..60 {
                tick(&g, &s, &mut l, &mut b, Intent { jump: k < 20, ..Default::default() });
                top = top.max(b.bottom());
            }
            top - surface
        };
        let out = rise(surface - 12.0);
        assert!(out > 15.0, "head out, a jump clears the surface by {out} cells");
        let under = rise(surface - 25.0);
        assert!(under < out - 5.0, "deep under, a stroke gets less far: {under} vs {out}");
    }

    /// Out of a hole in the ice onto it (water 40 deep, 8 of ice), from the
    /// bottom, from under the surface and from floating: a press of jump at
    /// the surface, or jump held all the way up, a way held.
    #[test]
    fn it_leaps_out_of_the_water_onto_the_bank() {
        let mut rows = vec!["#                                                                                                  #"; 90];
        rows.extend(vec!["#                        ##########################################################################"; 8]);
        rows.extend(vec!["#~~~~~~~~~~~~~~~~~~~~~~~~##########################################################################"; 40]);
        rows.push("####################################################################################################");
        let g = Ascii::new(&rows);
        let (water, bank) = (41.0, 49.0);
        let out = |feet: f32, held: bool| {
            let (mut s, mut l, mut b) = player();
            // (As the player's: assets/data/creatures/player.ron.)
            (s.swim_hold, s.gravity, s.jump_height, s.jump_cut, s.wall_jump, s.air_jumps) = (true, 1650.0, 94.0, 0.45, false, 0);
            b.half = Vec2::new(8.0, 18.0);
            b.pos = Vec2::new(12.0, feet + b.half.y);
            for _ in 0..3 {
                tick(&g, &s, &mut l, &mut b, Intent::default());
            }
            let mut top = f32::MIN;
            for k in 0..240 {
                let press = held || l.contacts.over.is_some_and(|o| o < 12) && k % 20 < 6;
                tick(&g, &s, &mut l, &mut b, Intent { move_x: 1.0, jump: press, ..Default::default() });
                top = top.max(b.bottom());
                if l.grounded() && b.bottom() >= bank - 0.1 {
                    println!("out from {feet} (held: {held}) in {:.2} s, {:.0} over the water", k as f32 / 60.0, top - water);
                    return Some(top - water);
                }
            }
            None
        };
        for feet in [1.0, 10.0, water - 24.0, water - 14.0] {
            for held in [true, false] {
                let high = out(feet, held);
                assert!(high.is_some_and(|h| (12.0..60.0).contains(&h)), "from {feet}, held {held}: {high:?}");
            }
        }
    }

    /// Fallen in with jump held, it doesn't skip off the water like a stone.
    #[test]
    fn falling_in_it_doesnt_bounce_off_the_surface() {
        let g = deep_pool();
        let (mut s, mut l, mut b) = player();
        s.swim_hold = true;
        b.pos = Vec2::new(50.0, 98.0);
        b.vel.y = -250.0;
        for _ in 0..12 {
            tick(&g, &s, &mut l, &mut b, Intent { jump: true, ..Default::default() });
            assert!(b.vel.y < 120.0, "it bounced: {}", b.vel.y);
        }
    }

    /// A climber walks up a wall, along the ceiling, and lets go when it
    /// jumps.
    #[test]
    fn a_climber_goes_up_walls_and_along_ceilings() {
        let mut rows = vec!["#                    #"; 30];
        rows.insert(0, "######################");
        rows.push("######################");
        let g = Ascii::new(&rows);
        let s = MovementStats { cling: true, run_speed: 40.0, ..Default::default() };
        let (_, mut l, _) = player();
        let mut b = Body::new(Vec2::new(10.0, 3.0), Vec2::new(4.0, 3.0));
        // Right, into the wall, and up it.
        for _ in 0..120 {
            tick(&g, &s, &mut l, &mut b, Intent { move_x: 1.0, move_y: 1.0, ..Default::default() });
        }
        assert!(b.pos.y > 25.0, "climbed the wall to the top: {:?}", b.pos);
        assert!(l.clinging().is_some(), "holding on");
        // Left along the ceiling.
        for _ in 0..60 {
            tick(&g, &s, &mut l, &mut b, Intent { move_x: -1.0, move_y: 1.0, ..Default::default() });
        }
        assert!(b.pos.x < 15.0 && b.pos.y > 28.0, "along the ceiling: {:?}", b.pos);
        assert_eq!(l.clinging(), Some(Vec2::Y));
        // A jump lets go: it falls.
        tick(&g, &s, &mut l, &mut b, Intent { jump: true, ..Default::default() });
        for _ in 0..60 {
            tick(&g, &s, &mut l, &mut b, Intent::default());
        }
        assert!(b.pos.y < 5.0, "let go and fell: {:?}", b.pos);
    }

    /// A wall climber (a rat) goes up a wall, but not along the ceiling:
    /// at the top it lets go and drops.
    #[test]
    fn a_wall_climber_goes_up_walls_not_along_ceilings() {
        let mut rows = vec!["#                    #"; 30];
        rows.insert(0, "######################");
        rows.push("######################");
        let g = Ascii::new(&rows);
        let s = MovementStats { climb_walls: true, run_speed: 40.0, ..Default::default() };
        let (_, mut l, _) = player();
        let mut b = Body::new(Vec2::new(10.0, 3.0), Vec2::new(4.0, 3.0));
        for _ in 0..120 {
            tick(&g, &s, &mut l, &mut b, Intent { move_x: 1.0, move_y: 1.0, ..Default::default() });
        }
        assert!(b.pos.y > 25.0, "climbed the wall: {:?}", b.pos);
        assert_eq!(l.clinging(), Some(Vec2::X), "on the wall, not the ceiling");
        // Steered away, along where a ceiling is: it lets go and drops
        // (and climbs the far wall it comes to), never on the ceiling.
        for _ in 0..60 {
            tick(&g, &s, &mut l, &mut b, Intent { move_x: -1.0, move_y: 1.0, ..Default::default() });
            assert_ne!(l.clinging(), Some(Vec2::Y), "on the ceiling at {:?}", b.pos);
        }
        assert!(b.pos.y < 25.0 && b.pos.x < 10.0, "let go and dropped across: {:?}", b.pos);
    }

    /// A climber on a wall jumps off it as off the ground (the way finder
    /// plans leaps from holds): up and away, not taking hold again at once;
    /// and round the top of a wall it climbs past, onto it.
    #[test]
    fn a_climber_leaps_off_a_wall_and_goes_over_its_top() {
        let mut rows = vec!["#                    #"; 30];
        rows.insert(0, "######################");
        rows.push("######################");
        let g = Ascii::new(&rows);
        let s = MovementStats { cling: true, run_speed: 40.0, jump_height: 8.0, ..Default::default() };
        let (_, mut l, _) = player();
        let mut b = Body::new(Vec2::new(10.0, 3.0), Vec2::new(4.0, 3.0));
        for _ in 0..40 {
            tick(&g, &s, &mut l, &mut b, Intent { move_x: 1.0, move_y: 1.0, ..Default::default() });
        }
        let on = b.pos;
        assert_eq!(l.clinging(), Some(Vec2::X), "on the right wall: {on:?}");
        tick(&g, &s, &mut l, &mut b, Intent { move_x: -1.0, jump: true, ..Default::default() });
        let mut top = b.pos.y;
        for _ in 0..12 {
            tick(&g, &s, &mut l, &mut b, Intent { move_x: -1.0, jump: true, ..Default::default() });
            top = top.max(b.pos.y);
        }
        assert!(top > on.y + 3.0 && b.pos.x < on.x - 3.0, "leapt up and away: from {on:?} to {:?} (top {top})", b.pos);
        // A wall with a top: up it and over, onto it.
        // (A block, x 20.., its top at 10, in the open.)
        let open = format!("#{}#", " ".repeat(30));
        let low = format!("#{}{}", " ".repeat(19), "#".repeat(12));
        let mut rows: Vec<&str> = vec![open.as_str(); 12];
        rows.extend(vec![low.as_str(); 10]);
        let floor = "#".repeat(32);
        rows.push(floor.as_str());
        let g = Ascii::new(&rows);
        let (_, mut l, _) = player();
        let mut b = Body::new(Vec2::new(10.0, 3.0), Vec2::new(4.0, 3.0));
        let mut onto = None;
        for _ in 0..90 {
            tick(&g, &s, &mut l, &mut b, Intent { move_x: 1.0, move_y: 1.0, ..Default::default() });
            if onto.is_none() && l.contacts.ground && b.pos.x > 22.0 {
                onto = Some(b.pos);
            }
        }
        assert!(onto.is_some_and(|p| (10.0..15.0).contains(&p.y)), "over the top of the wall, onto it: {onto:?}");
    }

    /// In front of a cave's back wall a climber's jump flies as anyone's
    /// (it took hold of the wall behind the tick after, and never left the
    /// ground); reaching up or down, it takes hold.
    #[test]
    fn a_climber_leaps_past_the_wall_behind_it_and_catches_it_when_it_reaches() {
        let g = room();
        let s = MovementStats { cling: true, ..Default::default() };
        let fly = |reach: f32| {
            let mut b = Body::new(Vec2::new(40.0, 10.0), Vec2::new(24.0, 18.0));
            let mut l = Locomotion::default();
            settle(&g, &s, &mut l, &mut b);
            let y = b.pos.y;
            let mut top: f32 = 0.0;
            for i in 0..30 {
                l.backed = true;
                tick(&g, &s, &mut l, &mut b, Intent { move_x: 1.0, jump: i < 15, move_y: if i > 10 { reach } else { 0.0 }, ..Default::default() });
                top = top.max(b.pos.y - y);
            }
            (top, l.clinging())
        };
        let (top, held) = fly(0.0);
        assert!(top > s.jump_height * 0.7 && held.is_none(), "flew {top}, holding {held:?}");
        assert_eq!(fly(1.0).1, Some(Vec2::ZERO), "reaching, it takes hold");
    }

    /// Up an uneven wall with a wall behind it too, one that hugs the rock
    /// keeps its hold all the way (it was on the wall behind at every bump);
    /// let go in the air, it comes down onto its feet.
    #[test]
    fn one_that_hugs_the_rock_keeps_its_hold_over_bumps() {
        // (Leaning away from it, a cell every seven.)
        let mut rows: Vec<String> = (0..70).map(|i| format!("#{:44}", "").chars().take(45 - i / 7).chain(std::iter::repeat_n('#', i / 7)).collect()).collect();
        rows.push("#".repeat(45));
        let rows: Vec<&str> = rows.iter().map(|r| r.as_str()).collect();
        let g = Ascii::new(&rows);
        let climb = |hugs: f32| {
            let s = MovementStats { cling: true, run_speed: 60.0, hugs_rock: hugs, ..Default::default() };
            let (_, mut l, _) = player();
            let mut b = Body::new(Vec2::new(32.0, 4.0), Vec2::new(4.0, 3.0));
            let (mut behind, mut was, mut changes) = (0, None, 0);
            for _ in 0..50 {
                l.backed = true;
                l.reach = crate::within_reach(&g, &b, HUG_REACH);
                let move_x = if b.pos.y < 6.0 { 1.0 } else { 0.0 };
                tick(&g, &s, &mut l, &mut b, Intent { move_x, move_y: 1.0, ..Default::default() });
                behind += (l.clinging() == Some(Vec2::ZERO)) as u32;
                changes += (l.clinging() != was) as u32;
                was = l.clinging();
            }
            (behind, changes, b.pos.y)
        };
        let (behind, changes, y) = climb(1.0);
        assert!(behind < 6 && changes < 5 && y > 40.0, "on the wall behind {behind} ticks, {changes} changes, up to {y}");
        assert!(climb(0.0).0 > behind, "any other climber does as ever");
        let s = MovementStats { cling: true, hugs_rock: 1.0, ..Default::default() };
        let (_, mut l, _) = player();
        let mut b = Body::new(Vec2::new(20.0, 40.0), Vec2::new(4.0, 3.0));
        for _ in 0..90 {
            l.backed = true;
            l.reach = crate::within_reach(&g, &b, HUG_REACH);
            tick(&g, &s, &mut l, &mut b, Intent::default());
        }
        assert!(l.contacts.ground, "down on its feet: {:?}", b.pos);
    }

    /// A wall behind (the background): a climber crawls over it every way,
    /// out in the open, and doesn't fall; without it, it does.
    #[test]
    fn a_climber_crawls_over_the_wall_behind_it() {
        let mut rows = vec!["#                                        #"; 40];
        rows.push("##########################################");
        let g = Ascii::new(&rows);
        let s = MovementStats { cling: true, run_speed: 40.0, ..Default::default() };
        let (_, mut l, _) = player();
        let mut b = Body::new(Vec2::new(20.0, 3.0), Vec2::new(4.0, 3.0));
        for _ in 0..30 {
            l.backed = true;
            tick(&g, &s, &mut l, &mut b, Intent { move_x: 1.0, move_y: 1.0, ..Default::default() });
        }
        assert!(b.pos.y > 12.0 && b.pos.x > 30.0, "up and across the open wall: {:?}", b.pos);
        assert_eq!(l.clinging(), Some(Vec2::ZERO));
        // Still, it stays put.
        let at = b.pos;
        for _ in 0..30 {
            l.backed = true;
            tick(&g, &s, &mut l, &mut b, Intent::default());
        }
        assert!(b.pos.distance(at) < 0.5, "holds on: {:?} from {at:?}", b.pos);
        // Off the wall, it falls.
        for _ in 0..30 {
            l.backed = false;
            tick(&g, &s, &mut l, &mut b, Intent::default());
        }
        assert!(b.pos.y < at.y - 5.0, "fell off the end of it: {:?}", b.pos);
    }

    #[test]
    fn holding_jump_in_water_strokes_toward_where_you_steer() {
        let g = deep_pool();
        let (s, _, _) = player();
        let swim = |intent: Intent| {
            let (_, mut l, mut b) = player();
            // (Diving: from near the top, room under it to dive after it's
            // sunk a while settling.)
            b.pos = if intent.move_y < 0.0 { Vec2::new(50.0, 87.0) } else { Vec2::new(50.0, 45.0) };
            // Settle in the water first (a moment: it sinks fast, and a dive
            // wants room under it).
            for _ in 0..10 {
                tick(&g, &s, &mut l, &mut b, Intent::default());
            }
            let start = b.pos;
            // Held for 2 s, never let go.
            for _ in 0..120 {
                tick(&g, &s, &mut l, &mut b, intent);
            }
            b.pos - start
        };
        let up = swim(Intent { jump: true, ..Default::default() });
        assert!(up.y > 25.0, "held jump, it keeps stroking up ({:?})", up);
        let down = swim(Intent { jump: true, move_y: -1.0, ..Default::default() });
        assert!(down.y < -35.0, "down + jump dives ({:?})", down);
        let right = swim(Intent { jump: true, move_x: 1.0, ..Default::default() });
        assert!(right.x > 25.0 && right.y.abs() < 6.0, "right + jump swims right, level ({:?})", right);
    }

    fn weightless() -> (Ascii, MovementStats, Locomotion, Body) {
        let roof = "#".repeat(150);
        let wall = format!("#{}#", " ".repeat(148));
        let mut rows = vec![roof.as_str()];
        rows.extend(vec![wall.as_str(); 80]);
        rows.push(&roof);
        let s = MovementStats { gravity: 0.0, weightless: true, air_jumps: 1, ..Default::default() };
        let b = Body::new(Vec2::new(75.0, 40.0), Vec2::new(9.0, 23.0));
        (Ascii::new(&rows), s, Locomotion::default(), b)
    }

    #[test]
    fn weightless_a_body_drifts_on_and_cannot_steer() {
        let (g, s, mut l, mut b) = weightless();
        b.vel = Vec2::new(30.0, 6.0);
        for _ in 0..60 {
            tick(&g, &s, &mut l, &mut b, Intent { move_x: -1.0, move_y: -1.0, jump: true, ..Default::default() });
        }
        assert_eq!(b.vel, Vec2::new(30.0, 6.0), "nothing to push against");
        assert!((b.pos.x - 105.0).abs() < 1.0 && (b.pos.y - 46.0).abs() < 1.0, "it went on as it was going ({:?})", b.pos);
    }

    #[test]
    fn weightless_a_body_pushes_off_catches_hold_and_crawls() {
        let (g, s, mut l, mut b) = weightless();
        // Drifting down onto the floor: it catches hold there.
        b.vel = Vec2::new(0.0, -40.0);
        for _ in 0..90 {
            tick(&g, &s, &mut l, &mut b, Intent::default());
        }
        assert!(l.grounded() && b.vel.x == 0.0, "held on the floor ({:?})", b.vel);
        // Pushed off it steering right: up and to the right, away from it.
        let ev = tick(&g, &s, &mut l, &mut b, Intent { jump: true, move_x: 1.0, ..Default::default() });
        assert!(ev.jumped);
        let off = b.vel;
        assert!(off.x > 100.0 && (off.x - off.y).abs() < 1.0, "off at 45° ({:?})", off);
        // Up to the ceiling, on at the speed it pushed off at.
        let mut roofed = false;
        for _ in 0..120 {
            tick(&g, &s, &mut l, &mut b, Intent::default());
            if l.contacts.ceiling {
                roofed = true;
                break;
            }
            assert!((b.vel - off).length() < 1.0, "kept going ({:?})", b.vel);
        }
        assert!(roofed, "reached the ceiling ({:?})", b.pos);
        tick(&g, &s, &mut l, &mut b, Intent::default());
        assert_eq!(l.clinging(), Some(Vec2::Y), "holding the ceiling");
        // Along it, to the left.
        for _ in 0..20 {
            tick(&g, &s, &mut l, &mut b, Intent { move_x: -1.0, ..Default::default() });
        }
        assert!(l.contacts.ceiling && b.vel.x < -50.0, "crawling along the ceiling ({:?})", b.vel);
        // Let go of it, steering nowhere: straight down, away from it.
        tick(&g, &s, &mut l, &mut b, Intent { jump: true, ..Default::default() });
        assert!(b.vel.x.abs() < 0.01 && b.vel.y < -100.0, "pushed straight off ({:?})", b.vel);
    }

    /// The player, weightless (`bounces`): it never takes hold. Fast into
    /// the floor, it's thrown back off it; slow, it comes to rest on it.
    #[test]
    fn weightless_a_bouncer_bounces_off_fast_and_rests_slow() {
        let (g, mut s, mut l, mut b) = weightless();
        s.bounces = true;
        b.vel = Vec2::new(60.0, -200.0);
        let mut back = None;
        for _ in 0..90 {
            tick(&g, &s, &mut l, &mut b, Intent::default());
            assert!(l.clinging().is_none(), "never takes hold");
            if back.is_none() && b.vel.y > 0.0 {
                back = Some(b.vel);
            }
        }
        let back = back.expect("it bounced");
        assert!((back.y - 90.0).abs() < 5.0 && (back.x - 51.0).abs() < 2.0, "thrown back up at about half, skidding on ({back:?})");
        // Slow onto the floor: at rest on it.
        let (g, mut s, mut l, mut b) = weightless();
        s.bounces = true;
        b.vel = Vec2::new(0.0, -20.0);
        for _ in 0..120 {
            tick(&g, &s, &mut l, &mut b, Intent::default());
        }
        assert!(l.contacts.ground && b.vel.length() < 0.01, "at rest on it ({:?})", b.vel);
    }

    /// At rest against the floor, a jump pushes off it; jump held on,
    /// the boots fire straight after (they used to wait for another press).
    #[test]
    fn weightless_a_bouncer_pushes_off_and_its_boots_fire_held_on() {
        let (g, mut s, mut l, mut b) = weightless();
        s.bounces = true;
        s.rocket_time = 2.0;
        l.rocket_left = 2.0;
        b.vel = Vec2::new(0.0, -20.0);
        for _ in 0..120 {
            tick(&g, &s, &mut l, &mut b, Intent::default());
        }
        let hold = Intent { jump: true, move_x: 1.0, ..Default::default() };
        let ev = tick(&g, &s, &mut l, &mut b, hold);
        assert!(ev.jumped && b.vel.x > 50.0 && b.vel.y > 50.0, "pushed off up and right ({:?})", b.vel);
        let ev = tick(&g, &s, &mut l, &mut b, hold);
        assert!(ev.rocketed && ev.rocket_dir == Vec2::X, "firing the way it steers ({:?})", ev.rocket_dir);
    }

    /// With a thruster pack (`stabilise`), let go of, it slows you to a
    /// stop; without, you drift on.
    #[test]
    fn weightless_a_stabilised_body_stops_when_let_go() {
        for stabilise in [false, true] {
            let (g, mut s, mut l, mut b) = weightless();
            s.bounces = true;
            s.stabilise = stabilise;
            // (Slow enough not to reach the room's walls.)
            b.vel = Vec2::new(20.0, 5.0);
            for _ in 0..120 {
                tick(&g, &s, &mut l, &mut b, Intent::default());
            }
            if stabilise {
                assert_eq!(b.vel, Vec2::ZERO, "stopped in 2 s");
            } else {
                assert!(b.vel.length() > 20.0, "drifting on ({:?})", b.vel);
            }
        }
    }

    #[test]
    fn weightless_rocket_boots_thrust_the_way_you_steer() {
        let (g, mut s, mut l, mut b) = weightless();
        s.rocket_time = 1.0;
        l.rocket_left = 1.0;
        let left = Intent { jump: true, move_x: -1.0, ..Default::default() };
        for i in 0..30 {
            tick(&g, &s, &mut l, &mut b, Intent { jump: i > 0, ..left });
        }
        assert!(b.vel.x < -100.0 && b.vel.y.abs() < 0.01, "thrust to the left ({:?})", b.vel);
    }

    #[test]
    fn rocket_boots_arrest_fast_fall_crisply() {
        let g = room();
        let mut s = MovementStats::default();
        s.gravity = 1300.0;
        s.fall_gravity = 1.45;
        s.max_fall = 560.0;
        s.rocket_time = 1.6;
        s.rocket_thrust = 3900.0 * 0.88;
        s.rocket_speed = 345.0 * 0.88;
        s.air_jumps = 0;
        let mut l = Locomotion::default();
        l.rocket_left = s.rocket_time;
        let mut b = Body::new(Vec2::new(20.0, 65.0), Vec2::new(3.0, 5.0));
        b.vel.y = -560.0;
        // Mid-air press: fires immediately on tick 0 and arrests full fall within ~8 ticks (0.13 s)!
        let mut fired_first = false;
        let mut arrested_at = None;
        for i in 0..15 {
            let ev = tick(&g, &s, &mut l, &mut b, Intent { jump: true, ..Default::default() });
            if i == 0 {
                fired_first = ev.rocketed;
            }
            if b.vel.y >= 0.0 && arrested_at.is_none() {
                arrested_at = Some(i);
            }
        }
        assert!(fired_first, "rocket boots ignite on the first mid-air press tick");
        assert!(arrested_at.is_some_and(|t| (6..=11).contains(&t)), "full terminal fall arrested with weighty precision in 6..=11 ticks ({arrested_at:?}, vel={})", b.vel.y);
        assert!(b.vel.y <= s.rocket_speed + 1.0, "climb top speed remains bounded ({})", b.vel.y);
    }
}
