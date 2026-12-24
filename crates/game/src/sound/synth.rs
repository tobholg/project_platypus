//! Sounds made from recipes (`make` in sounds.ron): every one rendered here,
//! offline, to a stereo buffer the audio engine then just plays. The kit
//! is small: seeded noise, oscillators, fundsp's state-variable filters
//! (swept per sample) and its reverb, envelopes, echo. Each recipe is a
//! function of its parameters and a seed (a variant).

use fundsp::prelude32::{AudioUnit, bandpass, highpass, lowpass, reverb_stereo};
use serde::Deserialize;
use std::f32::consts::{PI, TAU};

mod voice;

/// What gives way under a weapon. A single sample holds both the contact
/// and the material response, so a cleave costs one voice per target.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum Strike {
    Flesh,
    Bone,
    ArmoredBone,
    Steel,
    Shell,
    Ooze,
    Spirit,
    Wood,
}

/// What a sound is made of (`make:` in sounds.ron).
#[derive(Clone, Debug, Deserialize)]
pub enum Make {
    /// A body blow: a low tone falling in pitch, a burst of noise.
    Thud { pitch: f32, #[serde(default = "half")] drop: f32, #[serde(default = "half")] noise: f32, length: f32, #[serde(default = "bright")] bright: f32 },
    /// Struck metal or stone: a few inharmonic partials ringing down, a
    /// gritty burst with them (`grit`: stone's scrape rather than a bell),
    /// muffled above `muffle` Hz.
    Clang { pitch: f32, ring: f32, length: f32, #[serde(default)] grit: f32, #[serde(default = "open")] muffle: f32 },
    /// Air moved: noise through a band sweeping from `from` to `to` (Hz).
    Whoosh { from: f32, to: f32, length: f32, #[serde(default = "one")] q: f32 },
    /// A step, a scrape, a knock: a short filtered noise burst, with a thump
    /// under it (`body` Hz, 0: none) and grit (crunch: gravel, snow).
    Burst { cutoff: f32, length: f32, #[serde(default = "one")] q: f32, #[serde(default)] body: f32, #[serde(default)] grit: f32 },
    /// A water drop: a tone rising fast ("plink").
    Drip { pitch: f32, #[serde(default = "half")] rise: f32, length: f32 },
    /// A blast: a crack falling to a rumble, and a sub drop.
    Boom { length: f32, #[serde(default = "one")] sub: f32 },
    /// A blast heard as through earth: a deep thump (a sub drop, `sub`
    /// loud), a muffled body of noise closing down to a rumble that rolls
    /// on, and only `crack` (0..1) of a dull knock at its start. No hiss.
    Thump { length: f32, #[serde(default = "one")] sub: f32, #[serde(default)] crack: f32 },
    /// Electric: a buzz jumping in pitch, crackling.
    Zap { pitch: f32, length: f32 },
    /// A throat: a low buzz (`pitch` Hz, sagging by `sag` of it over its
    /// length, wavering) through two vowel bands, with a dry rattle in it
    /// (`rasp`, 0..1): the dead's groan, or (high, short) its snarl.
    Groan { pitch: f32, length: f32, #[serde(default = "half")] sag: f32, #[serde(default = "half")] rasp: f32 },
    /// A wire plucked by a quill (a harpsichord's): two strings a hair out
    /// of tune, brighter with `bright` (0..1), a click as the quill falls.
    Pluck { pitch: f32, length: f32, #[serde(default = "half")] bright: f32 },
    /// Bell-like notes (semitones above `pitch`), one after another.
    Chime { pitch: f32, notes: Vec<f32>, length: f32 },
    /// A sweep between two pitches (UI, pickups).
    Blip { pitch: f32, to: f32, length: f32 },
    /// A footstep: a soft pat, noise about `scuff` Hz over a little low
    /// weight (`heel` Hz, 0: none), a touch of crunch (`grit`), all
    /// muffled above `muffle` Hz.
    Step { #[serde(default)] heel: f32, scuff: f32, #[serde(default = "one")] q: f32, #[serde(default)] grit: f32, length: f32, #[serde(default = "muffle_step")] muffle: f32 },
    /// A swing through the air: noise through a band that rises to `high`
    /// as the swing peaks and falls back toward `low` (the blade passing),
    /// a thin whistle over it (`whistle`: a blade's edge).
    Swish { low: f32, high: f32, length: f32, #[serde(default = "q_swish")] q: f32, #[serde(default)] whistle: f32 },
    /// A blow landing, in layers: a sharp crack, a punch (`body` Hz,
    /// falling), a wet thwack (noise about `flesh` Hz, falling), a blade's
    /// slice (high hiss), and a glassy ring (being hurt).
    /// All of it muffled above `muffle` Hz.
    Impact { body: f32, #[serde(default = "half")] crack: f32, flesh: f32, #[serde(default)] slice: f32, #[serde(default)] ring: f32, length: f32, #[serde(default = "open")] muffle: f32 },
    /// A blade biting into a body, in layers a few milliseconds apart: the
    /// edge's bite (a bright tick sweeping down: `edge`), the chop (noise
    /// about `chop` Hz, falling, with a wet flutter: `wet`), the weight
    /// behind it (`weight` Hz, dropping from about three times that), and
    /// a low rumble under all; `tear`: tiny wet bursts a second, scattered
    /// through it (flesh parting); saturated a little, muffled above
    /// `muffle`. `weight` 0: no thump at all. `slice`: a longer cut over
    /// the bite (noise sweeping down from high, the blade going through);
    /// `soft`: the chop's rise (s: longer, less of a knock at the start).
    Slash { chop: f32, weight: f32, #[serde(default = "half")] edge: f32, #[serde(default = "half")] wet: f32, #[serde(default)] tear: f32, #[serde(default)] slice: f32, #[serde(default = "chop_rise")] soft: f32, length: f32, #[serde(default = "open")] muffle: f32 },
    /// A blade's cut, shaped as its swing: noise through a band sweeping
    /// up from `low` to `high` Hz as the blade arrives (`length` s), cut
    /// off sharply at the contact with a bright snap, then a short fall
    /// (the band dropping, `tail` s) with tiny wet bursts (`tear` a
    /// second); nothing under 500 Hz. `meat`: a chunk of body at the
    /// contact (noise about 900 Hz; the floor lowers towards 300 Hz);
    /// `crunch`: dense gritty bursts and a little drive; `knock`: a hint
    /// of impact at the contact (a short pulse about 200 Hz, falling, with
    /// its overtone: heard on small speakers, not a thump).
    Cut { low: f32, high: f32, length: f32, #[serde(default = "cut_tail")] tail: f32, #[serde(default)] tear: f32, #[serde(default = "half")] snap: f32, #[serde(default)] meat: f32, #[serde(default)] crunch: f32, #[serde(default)] knock: f32 },
    /// A flask popped open: a soft pop (`pop`), then a fizzing hiss
    /// (`hiss`, falling as the pressure goes, `length` s) with bubbles
    /// (`bubbles` a second, thinning), nothing harsh over 9 kHz.
    Fizz { pop: f32, hiss: f32, length: f32, #[serde(default)] bubbles: f32 },
    /// A heavy wooden dungeon door opening (`open: true`, iron latch unbolt +
    /// organic stick-slip hinge creak + soft wood settle) or closing (`open:
    /// false`, brief hinge swing + resonant oak frame thump + iron latch click).
    Door { open: bool, length: f32, #[serde(default = "half")] creak: f32, #[serde(default = "half")] latch: f32 },
    /// A breakable prop shattering (crate, barrel, or clay pot): initial wood/
    /// clay snap + hollow body boom (`hollow`) + stereo-panned cascade of
    /// splintering planks (`wood`), iron-hoop clatter (`metal`), or ceramic
    /// shard tinkles (`clay`).
    Smash { #[serde(default)] wood: f32, #[serde(default)] hollow: f32, #[serde(default)] clay: f32, #[serde(default)] metal: f32, length: f32 },
    /// Hollow Knight-style player damage stinger: crisp initial shock transient,
    /// brittle stereo mask/shell shard fracture (`shatter`), deep chest-cavity
    /// sub-bass drop (`sub`), optional hammered-steel armor dent (`steel`),
    /// and a dark vacuum breath tail that melts into the muffled world.
    HeroHit { #[serde(default = "one")] sub: f32, #[serde(default = "one")] crack: f32, #[serde(default = "one")] shatter: f32, #[serde(default)] steel: f32, length: f32 },
    /// Sekiro / Hollow Knight ringing steel parry clash: sharp blade-edge bite,
    /// shimmering twin metallic overtones, and hot spark sizzle.
    Parry { #[serde(default = "parry_pitch")] pitch: f32, length: f32 },
    /// Tactile archery foley (`stage`: "draw", "ready", "release", "arrow_wood",
    /// "arrow_dirt", "arrow_stone").
    Bow { stage: String, length: f32 },
    Strike { material: Strike },
    /// Dry hollow bone clatter (`pieces`: 1..2 for rattle, 7..12 for collapse).
    Bones { pieces: u32, length: f32 },
    /// Distinct elemental spell cast ("fire", "frost", "void", "storm", "acid", "arcane").
    SpellCast { element: String, length: f32 },
    /// Dark-fantasy combat, creature & UI foley ("dash", "jump", "pickup",
    /// "potion_no", "coins", "discovery", "slime_die", "wraith_wail", "necro_chant").
    Foley { kind: String, length: f32 },
    /// A woman's voice (`synth/voice.rs`): crying, screaming, a breath in.
    Voice { take: voice::Take, length: f32 },
    /// Magic met by a raised hand: `turns: false`, the cold drawn up into
    /// a pane, ringing as it sets; `true`, a spell struck back off it.
    Pane { turns: bool, length: f32 },
    /// Spatialized overworld, underground & structure immersion sounds
    /// ("bird", "crow", "owl", "stone_shift", "wood_creak", "hall_draft") and
    /// seamless looping beds ("crickets_bed", "gas_hiss_bed", "crystal_hum_bed").
    Nature { kind: String, #[serde(default = "one")] length: f32 },
    /// Loops (`length` s): a fire's roar, hiss and crackles (per second).
    Fire { crackle: f32, roar: f32, #[serde(default = "tenth")] hiss: f32 },
    /// A cave: a low rumble, air moving through it, a faint low hum.
    Cave { rumble: f32, wind: f32, #[serde(default)] hum: f32 },
    /// Rain: a steady hiss and drops (per second).
    Rain { drops: f32 },
    /// Wind in the open, in gusts.
    Wind { gust: f32 },
    /// Moving water: babble and bubbles (per second).
    Water { bubbles: f32 },
    /// Lava: a low churn and glops (per second).
    Lava { glops: f32 },
    /// A rocket's thrust: a roar, a hiss, fluttering (`flutter` Hz).
    Thrust { roar: f32, hiss: f32, flutter: f32 },
    /// Music: pads through a chord progression (semitones from `root` Hz),
    /// `chord` s each, a filter at `bright` Hz, and plucked notes from
    /// `scale` (the chance a beat has one).
    Pads { root: f32, chords: Vec<Vec<f32>>, chord: f32, bright: f32, #[serde(default)] plucks: f32, #[serde(default)] scale: Vec<f32> },
    /// Composed dark-fantasy acoustic/chamber piece (`mood`: "day", "night",
    /// or "cave"): felt piano, bowed cello/contrabass, gut harp, breathy
    /// wooden flute, and eerie bowed glass rendered to a seamless stereo loop.
    Score { mood: String, #[serde(default = "one")] brightness: f32 },
}

fn half() -> f32 {
    0.5
}
fn one() -> f32 {
    1.0
}
fn tenth() -> f32 {
    0.1
}
fn bright() -> f32 {
    2500.0
}
fn q_swish() -> f32 {
    1.6
}
fn muffle_step() -> f32 {
    1500.0
}
fn open() -> f32 {
    18_000.0
}
fn parry_pitch() -> f32 {
    1650.0
}

/// A stereo buffer.
#[derive(Clone, Debug, Default)]
pub struct Buf {
    pub l: Vec<f32>,
    pub r: Vec<f32>,
}

impl Buf {
    fn mono(v: Vec<f32>) -> Self {
        Buf { r: v.clone(), l: v }
    }

    fn zeros(n: usize) -> Self {
        Buf { l: vec![0.0; n], r: vec![0.0; n] }
    }

    pub fn len(&self) -> usize {
        self.l.len()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.l.is_empty()
    }

    pub fn peak(&self) -> f32 {
        self.l.iter().chain(&self.r).fold(0.0f32, |m, x| m.max(x.abs()))
    }

    pub fn rms(&self) -> f32 {
        let n = (self.l.len() * 2).max(1) as f32;
        (self.l.iter().chain(&self.r).map(|x| x * x).sum::<f32>() / n).sqrt()
    }

    fn scale(&mut self, k: f32) {
        for x in self.l.iter_mut().chain(self.r.iter_mut()) {
            *x *= k;
        }
    }

    /// Add `x` at frame `i`, panned (-1 left .. 1 right).
    fn add(&mut self, i: usize, x: f32, pan: f32) {
        if i < self.l.len() {
            let a = (pan.clamp(-1.0, 1.0) + 1.0) * PI / 4.0;
            self.l[i] += x * a.cos() * std::f32::consts::SQRT_2;
            self.r[i] += x * a.sin() * std::f32::consts::SQRT_2;
        }
    }
}

/// A seeded random stream (xorshift*): variants differ, reruns don't.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// 0..1.
    pub fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// -1..1.
    fn noise(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }

    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.unit()
    }
}

#[derive(Clone, Copy)]
enum Pass {
    Low,
    Band,
    High,
}

/// A state-variable filter whose cutoff can move every sample.
struct Filter {
    unit: Box<dyn AudioUnit>,
    q: f32,
    nyquist: f32,
}

impl Filter {
    fn new(pass: Pass, q: f32, sr: f32) -> Self {
        let mut unit: Box<dyn AudioUnit> = match pass {
            Pass::Low => Box::new(lowpass()),
            Pass::Band => Box::new(bandpass()),
            Pass::High => Box::new(highpass()),
        };
        unit.set_sample_rate(sr as f64);
        Filter { unit, q, nyquist: sr * 0.45 }
    }

    fn tick(&mut self, x: f32, hz: f32) -> f32 {
        let mut out = [0.0f32];
        self.unit.tick(&[x, hz.clamp(20.0, self.nyquist), self.q], &mut out);
        out[0]
    }
}

/// Brown(ish) noise: white, integrated and leaking back to zero, with the
/// drift under ~20 Hz taken out (no one hears it; it only ate headroom).
#[derive(Default)]
struct Brown {
    level: f32,
    last: f32,
    out: f32,
}

impl Brown {
    fn tick(&mut self, rng: &mut Rng) -> f32 {
        self.level = (self.level + rng.noise() * 0.06) * 0.997;
        self.out = self.level - self.last + 0.997 * self.out;
        self.last = self.level;
        self.out * 3.0
    }
}

/// A slow random wander in 0..1 (gusts, a fire's breathing), moving at
/// about `speed` a second.
struct Wander {
    at: f32,
    to: f32,
    speed: f32,
}

impl Wander {
    fn new(rng: &mut Rng, speed: f32) -> Self {
        Wander { at: rng.unit(), to: rng.unit(), speed }
    }

    fn tick(&mut self, rng: &mut Rng, dt: f32) -> f32 {
        let step = self.speed * dt;
        if (self.to - self.at).abs() <= step {
            self.to = rng.unit();
        }
        self.at += (self.to - self.at).signum() * step;
        // (Smoothed: eased toward, not straight lines.)
        self.at
    }
}

fn frames(secs: f32, sr: f32) -> usize {
    (secs.max(0.001) * sr) as usize
}

/// Attack then an exponential fall to about -40 dB over `decay` s.
fn env(t: f32, attack: f32, decay: f32) -> f32 {
    if t < attack { t / attack.max(1e-4) } else { (-(t - attack) * 4.6 / decay.max(1e-4)).exp() }
}

/// Render `make` at `sr` Hz: `loops` s of a seamless loop (0: a one-shot,
/// its natural length).
pub fn render(make: &Make, sr: f32, seed: u64, loops: f32) -> Buf {
    let mut rng = Rng::new(seed);
    let rng = &mut rng;
    // Loops render a little more, to fold the end over the start.
    let fold = if loops > 0.0 { 2.0 } else { 0.0 };
    let total = loops + fold;
    match make {
        Make::Thud { pitch, drop, noise, length, bright } => Buf::mono(thud(*pitch, *drop, *noise, *length, *bright, sr, rng)),
        Make::Clang { pitch, ring, length, grit, muffle } => Buf::mono(clang(*pitch, *ring, *length, *grit, *muffle, sr, rng)),
        Make::Whoosh { from, to, length, q } => Buf::mono(whoosh(*from, *to, *length, *q, sr, rng)),
        Make::Burst { cutoff, length, q, body, grit } => Buf::mono(burst(*cutoff, *length, *q, *body, *grit, sr, rng)),
        Make::Drip { pitch, rise, length } => Buf::mono(drip(*pitch, *rise, *length, sr, rng)),
        Make::Boom { length, sub } => Buf::mono(boom(*length, *sub, sr, rng)),
        Make::Thump { length, sub, crack } => Buf::mono(thump(*length, *sub, *crack, sr, rng)),
        Make::Zap { pitch, length } => Buf::mono(zap(*pitch, *length, sr, rng)),
        Make::Groan { pitch, length, sag, rasp } => Buf::mono(groan(*pitch, *length, *sag, *rasp, sr, rng)),
        Make::Chime { pitch, notes, length } => Buf::mono(chime(*pitch, notes, *length, sr, rng)),
        Make::Pluck { pitch, length, bright } => Buf::mono(pluck(*pitch, *length, *bright, sr, rng)),
        Make::Blip { pitch, to, length } => Buf::mono(blip(*pitch, *to, *length, sr)),
        Make::Step { heel, scuff, q, grit, length, muffle } => Buf::mono(step(*heel, *scuff, *q, *grit, *length, *muffle, sr, rng)),
        Make::Swish { low, high, length, q, whistle } => Buf::mono(swish(*low, *high, *length, *q, *whistle, sr, rng)),
        Make::Impact { body, crack, flesh, slice, ring, length, muffle } => Buf::mono(impact(*body, *crack, *flesh, *slice, *ring, *length, *muffle, sr, rng)),
        Make::Slash { chop, weight, edge, wet, tear, slice, soft, length, muffle } => Buf::mono(slash(&SlashParts { chop: *chop, weight: *weight, edge: *edge, wet: *wet, tear: *tear, slice: *slice, soft: *soft, length: *length, muffle: *muffle }, sr, rng)),
        Make::Fizz { pop, hiss, length, bubbles } => Buf::mono(fizz(*pop, *hiss, *length, *bubbles, sr, rng)),
        Make::Door { open, length, creak, latch } => door(*open, *length, *creak, *latch, sr, rng),
        Make::Smash { wood, hollow, clay, metal, length } => smash(*wood, *hollow, *clay, *metal, *length, sr, rng),
        Make::HeroHit { sub, crack, shatter, steel, length } => hero_hit(*sub, *crack, *shatter, *steel, *length, sr, rng),
        Make::Parry { pitch, length } => parry_clash(*pitch, *length, sr, rng),
        Make::Bow { stage, length } => bow_foley(stage, *length, sr, rng),
        Make::Strike { material } => strike(*material, sr, rng),
        Make::Bones { pieces, length } => bones(*pieces, *length, sr, rng),
        Make::SpellCast { element, length } => spell_cast(element, *length, sr, rng),
        Make::Foley { kind, length } => foley(kind, *length, sr, rng),
        Make::Voice { take, length } => voice::voice(*take, *length, sr, rng),
        Make::Pane { turns, length } => pane(*turns, *length, sr, rng),
        Make::Nature { kind, length } => {
            if loops > 0.0 {
                looped(nature_bed(kind, total, sr, rng), loops, sr)
            } else {
                nature_shot(kind, *length, sr, rng)
            }
        }
        Make::Cut { low, high, length, tail, tear, snap, meat, crunch, knock } => Buf::mono(cut(&CutParts { low: *low, high: *high, length: *length, tail: *tail, tear: *tear, snap: *snap, meat: *meat, crunch: *crunch, knock: *knock }, sr, rng)),
        Make::Fire { crackle, roar, hiss } => looped(fire(*crackle, *roar, *hiss, total, sr, rng), loops, sr),
        Make::Cave { rumble, wind, hum } => looped(cave(*rumble, *wind, *hum, total, sr, rng), loops, sr),
        Make::Rain { drops } => looped(rain(*drops, total, sr, rng), loops, sr),
        Make::Wind { gust } => looped(wind(*gust, total, sr, rng), loops, sr),
        Make::Water { bubbles } => looped(water(*bubbles, total, sr, rng), loops, sr),
        Make::Lava { glops } => looped(lava(*glops, total, sr, rng), loops, sr),
        Make::Thrust { roar, hiss, flutter } => looped(thrust(*roar, *hiss, *flutter, total, sr, rng), loops, sr),
        Make::Pads { root, chords, chord, bright, plucks, scale } => looped(pads(*root, chords, *chord, *bright, *plucks, scale, total, sr, rng), loops, sr),
        Make::Score { mood, brightness } => score(mood, *brightness, loops, sr, rng),
    }
}

/// Fold the extra at the end over the start (an equal-power crossfade),
/// so the loop has no seam; `secs` long.
fn looped(mut b: Buf, secs: f32, sr: f32) -> Buf {
    let n = frames(secs, sr).min(b.len());
    let x = (b.len() - n).min(n);
    for ch in [&mut b.l, &mut b.r] {
        for i in 0..x {
            let k = i as f32 / x as f32;
            let (fade_in, fade_out) = ((k * PI / 2.0).sin(), (k * PI / 2.0).cos());
            ch[i] = ch[i] * fade_in + ch[n + i] * fade_out;
        }
        ch.truncate(n);
    }
    b
}

/// Echoes: `delay` s apart, each `feedback` of the last (the right a
/// little later than the left: width). Loops keep their length; one-shots
/// grow a tail.
pub fn echo(b: &mut Buf, delay: f32, feedback: f32, sr: f32, tail: bool) {
    if feedback <= 0.0 || delay <= 0.0 {
        return;
    }
    let grow = if tail { frames(delay * 6.0, sr) } else { 0 };
    for (ch, d) in [(&mut b.l, delay), (&mut b.r, delay * 1.13)] {
        let d = frames(d, sr);
        ch.resize(ch.len() + grow, 0.0);
        for i in d..ch.len() {
            let back = ch[i - d];
            ch[i] += back * feedback;
        }
    }
    let n = b.l.len().min(b.r.len());
    b.l.truncate(n);
    b.r.truncate(n);
}

/// Reverb (fundsp's), `wet` of it mixed in; one-shots grow its tail.
pub fn reverb(b: &mut Buf, wet: f32, room: f32, time: f32, sr: f32, tail: bool) {
    if wet <= 0.0 {
        return;
    }
    let mut unit: Box<dyn AudioUnit> = Box::new(reverb_stereo(room.clamp(1.0, 100.0), time.max(0.1), 0.5));
    unit.set_sample_rate(sr as f64);
    let grow = if tail { frames(time, sr) } else { 0 };
    b.l.resize(b.l.len() + grow, 0.0);
    b.r.resize(b.r.len() + grow, 0.0);
    // (A loop: its end run through first, so the room's already full as
    // it starts again.)
    if !tail {
        let mut out = [0.0f32; 2];
        for i in b.len().saturating_sub(frames(time * 2.0, sr))..b.len() {
            unit.tick(&[b.l[i], b.r[i]], &mut out);
        }
    }
    let mut out = [0.0f32; 2];
    for i in 0..b.len() {
        unit.tick(&[b.l[i], b.r[i]], &mut out);
        b.l[i] = b.l[i] * (1.0 - wet * 0.5) + out[0] * wet;
        b.r[i] = b.r[i] * (1.0 - wet * 0.5) + out[1] * wet;
    }
}

/// To a peak of `peak`, or (`rms` > 0) to that loudness, its rare peaks
/// (a loud crackle, a big drop) rounded off rather than the whole turned
/// down for them.
pub fn level(b: &mut Buf, peak: f32, rms: f32) {
    if rms > 0.0 {
        b.scale(rms / b.rms().max(1e-6));
        for x in b.l.iter_mut().chain(b.r.iter_mut()) {
            *x = 0.98 * (*x / 0.98).tanh();
        }
    } else {
        b.scale(peak / b.peak().max(1e-6));
    }
}

// ---- one-shots ----

fn thud(pitch: f32, drop: f32, noise: f32, length: f32, bright: f32, sr: f32, rng: &mut Rng) -> Vec<f32> {
    let n = frames(length, sr);
    let mut f = Filter::new(Pass::Low, 0.7, sr);
    let mut ph = rng.unit();
    (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            ph += pitch * (1.0 + drop * 2.0 * (-t / 0.03).exp()) / sr;
            let body = (TAU * ph).sin() * env(t, 0.002, length);
            let click = f.tick(rng.noise(), bright) * env(t, 0.001, 0.05) * noise * 2.0;
            (1.6 * (body + click)).tanh()
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn clang(pitch: f32, ring: f32, length: f32, grit: f32, muffle: f32, sr: f32, rng: &mut Rng) -> Vec<f32> {
    let n = frames(length, sr);
    let partials = [(1.0, 1.0), (2.76, 0.6), (5.40, 0.35), (8.93, 0.22), (13.34, 0.12)];
    let pitch = pitch * rng.range(0.97, 1.03);
    let phases: Vec<f32> = partials.iter().map(|_| rng.unit()).collect();
    let (mut hp, mut scrape, mut soft) = (Filter::new(Pass::High, 0.7, sr), Filter::new(Pass::Band, 1.5, sr), Filter::new(Pass::Low, 0.6, sr));
    (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            let x = rng.noise();
            let rough = scrape.tick(x, pitch * 1.3) * env(t, 0.0008, 0.035) * grit * 3.0;
            let tone: f32 = partials
                .iter()
                .zip(&phases)
                .enumerate()
                .map(|(k, ((ratio, amp), ph))| amp * (TAU * (pitch * ratio * t + ph)).sin() * env(t, 0.0005, ring / (1.0 + k as f32 * 0.7)))
                .sum();
            let tick = hp.tick(x, 3000.0) * env(t, 0.0003, 0.02);
            soft.tick(tone * 0.6 + tick * 0.8 + rough, muffle)
        })
        .collect()
}

fn whoosh(from: f32, to: f32, length: f32, q: f32, sr: f32, rng: &mut Rng) -> Vec<f32> {
    let n = frames(length, sr);
    let mut f = Filter::new(Pass::Band, q, sr);
    (0..n)
        .map(|i| {
            let k = i as f32 / n as f32;
            let hz = from * (to / from.max(1.0)).powf(k);
            f.tick(rng.noise(), hz) * (PI * k).sin().powf(1.5) * 2.5
        })
        .collect()
}

fn burst(cutoff: f32, length: f32, q: f32, body: f32, grit: f32, sr: f32, rng: &mut Rng) -> Vec<f32> {
    let n = frames(length, sr);
    let mut f = Filter::new(Pass::Band, q, sr);
    let cutoff = cutoff * rng.range(0.85, 1.15);
    let mut ph = 0.0;
    (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            let mut x = rng.noise();
            // Grit: now and then a sharp grain.
            if grit > 0.0 && rng.unit() < grit * 0.02 {
                x += rng.noise() * 6.0;
            }
            let hiss = f.tick(x, cutoff) * env(t, 0.001, length) * 2.0;
            ph += body / sr;
            let thump = if body > 0.0 { (TAU * ph).sin() * env(t, 0.001, 0.04) * 0.8 } else { 0.0 };
            hiss + thump
        })
        .collect()
}

fn drip(pitch: f32, rise: f32, length: f32, sr: f32, rng: &mut Rng) -> Vec<f32> {
    let n = frames(length, sr);
    let pitch = pitch * rng.range(0.8, 1.25);
    let mut ph = 0.0;
    (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            ph += pitch * (1.0 + rise * (1.0 - (-t / 0.012).exp())) / sr;
            (TAU * ph).sin() * env(t, 0.0015, length)
        })
        .collect()
}

fn boom(length: f32, sub: f32, sr: f32, rng: &mut Rng) -> Vec<f32> {
    let n = frames(length, sr);
    let mut f = Filter::new(Pass::Low, 0.8, sr);
    let mut ph = 0.0;
    (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            let k = t / length;
            let crack = f.tick(rng.noise(), 6000.0 * (150.0f32 / 6000.0).powf((k / 0.6).min(1.0))) * env(t, 0.001, length * 0.8);
            ph += (32.0 + 55.0 * (-t / 0.15).exp()) / sr;
            let low = (TAU * ph).sin() * env(t, 0.004, length * 0.6) * sub;
            (1.8 * (crack * 1.5 + low)).tanh()
        })
        .collect()
}

fn thump(length: f32, sub: f32, crack: f32, sr: f32, rng: &mut Rng) -> Vec<f32> {
    let n = frames(length, sr);
    let (mut body, mut knock, mut roll) = (Filter::new(Pass::Low, 0.7, sr), Filter::new(Pass::Low, 0.7, sr), Filter::new(Pass::Low, 0.9, sr));
    let (mut ph, mut ph2) = (0.0f32, 0.0f32);
    let mut swell = Wander::new(rng, 5.0);
    (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            let x = rng.noise();
            // The thump: a sub falling from a punch to a hum, and its
            // octave under it for weight.
            let hz = 34.0 + 70.0 * (-t / 0.07).exp();
            ph += hz / sr;
            ph2 += hz * 0.5 / sr;
            let low = ((TAU * ph).sin() * env(t, 0.006, length * 0.5) + 0.5 * (TAU * ph2).sin() * env(t, 0.02, length * 0.7)) * sub;
            // Its body: noise shut down fast from a dull roar to a rumble.
            let shut = 700.0 * (90.0f32 / 700.0).powf((t / (length * 0.25)).min(1.0));
            let roar = body.tick(x, shut) * env(t, 0.004, length * 0.45);
            // The knock at its start, dull.
            let hit = knock.tick(x, 1400.0) * env(t, 0.001, 0.035) * crack;
            // And the rumble rolling on after, uneven.
            let rumble = roll.tick(x, 70.0) * env(t, 0.08, length) * (0.5 + swell.tick(rng, 1.0 / sr)) * 3.0;
            (1.6 * (low * 1.3 + roar * 1.6 + hit + rumble)).tanh()
        })
        .collect()
}

fn zap(pitch: f32, length: f32, sr: f32, rng: &mut Rng) -> Vec<f32> {
    let n = frames(length, sr);
    let mut f = Filter::new(Pass::Band, 0.8, sr);
    let (mut ph, mut hz, mut hold) = (0.0f32, pitch, 0usize);
    (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            if hold == 0 {
                hz = pitch * rng.range(0.5, 2.0);
                hold = frames(rng.range(0.006, 0.014), sr);
            }
            hold -= 1;
            ph = (ph + hz / sr).fract();
            let saw = ph * 2.0 - 1.0;
            let crackle = if rng.unit() < 0.01 { rng.noise() * 3.0 } else { 0.0 };
            f.tick(saw + crackle + rng.noise() * 0.3, 2200.0) * env(t, 0.001, length) * 2.0
        })
        .collect()
}

/// Biological undead throat groan / snarl: hoarse, breathy low-passed glottal
/// folds that intermittently crack into hollow lung-air wheeze, shaped by
/// high-Q articulating vocal-tract formants (F1/F2/F3) across 4 distinct
/// human-hollow vocal contours so zombie packs sound eerie and never buzzy.
fn groan(pitch: f32, length: f32, sag: f32, rasp: f32, sr: f32, rng: &mut Rng) -> Vec<f32> {
    let style = (rng.next() % 4) as u8;
    let dur = length * rng.range(0.74, 1.24);
    let n = frames(dur, sr);
    let (mut f1, mut f2, mut f3) = (
        Filter::new(Pass::Band, 5.2, sr),
        Filter::new(Pass::Band, 6.2, sr),
        Filter::new(Pass::Band, 7.0, sr),
    );
    let mut f_glot = Filter::new(Pass::Low, 0.7, sr);
    let mut f_chest = Filter::new(Pass::Low, 0.9, sr);
    let mut f_air = Filter::new(Pass::Band, 1.4, sr);
    let mut ph = rng.unit();
    let break_spd = rng.range(5.5, 11.0);
    let mut break_w = Wander::new(rng, break_spd);
    let jit_spd = rng.range(12.0, 24.0);
    let mut jitter = Wander::new(rng, jit_spd);
    let base_pitch = pitch * rng.range(0.84, 1.20);
    let dt = 1.0 / sr;

    // 4 distinct hollow-throat vowel arcs:
    // 0: deep exhaling "hhhuuu-aaahh", 1: guttural choked "hrrr-uuugh",
    // 2: weary falling sigh "aaahh-oooh", 3: breathless double gasp "uh-hhhaaah".
    let (v1_a, v1_b, v2_a, v2_b, f3_hz) = match style {
        0 => (320.0, 580.0, 760.0, 1120.0, 2250.0),
        1 => (440.0, 310.0, 1060.0, 720.0, 2380.0),
        2 => (610.0, 370.0, 1180.0, 810.0, 2200.0),
        _ => (380.0, 540.0, 880.0, 1140.0, 2100.0),
    };
    let v_scale = rng.range(0.90, 1.12);
    let peak_u = rng.range(0.22, 0.38);

    (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            let u = (t / dur.max(1e-3)).clamp(0.0, 1.0);
            let contour = match style {
                3 => 1.0 + 0.13 * (PI * (u * 1.9).min(1.0)).sin() - sag * 0.85 * u * u,
                _ => 1.0 + 0.09 * (PI * (u * 2.1).min(1.0)).sin() - sag * u.powf(1.15),
            };
            let jit = 1.0 + (jitter.tick(rng, dt) - 0.5) * (0.08 + 0.07 * rasp);
            let hz = (base_pitch * contour * jit).max(32.0);
            ph = (ph + hz * dt).fract();

            // Soft, hoarse vocal-fold pulse (heavily rolled-off above ~480 Hz so it
            // never sounds like a buzzy sawtooth/chainsaw!).
            let pulse = if ph < 0.55 {
                (PI * ph / 0.55).sin().powf(1.4)
            } else {
                -((PI * (ph - 0.55) / 0.45).sin()) * 0.28
            };
            let soft_voice = f_glot.tick(pulse, 360.0 + 340.0 * (1.0 - u) + 260.0 * rasp);

            // Organic voice-cracking: vocal folds catch & drop briefly into pure hoarse air.
            let catch = (break_w.tick(rng, dt) * 1.4 - 0.25).clamp(0.18, 1.0);
            let breath_air = f_air.tick(rng.noise(), (950.0 + 1150.0 * (1.0 - u)) * v_scale) * (0.58 + 0.45 * rasp);
            let src = soft_voice * catch * 1.45 + breath_air * (1.15 - 0.35 * catch);

            // Articulating vocal tract formants (F1/F2/F3) + soft chest warmth.
            let morph = (u * 1.2).clamp(0.0, 1.0);
            let hz1 = (v1_a + (v1_b - v1_a) * morph) * v_scale;
            let hz2 = (v2_a + (v2_b - v2_a) * morph) * v_scale;
            let tract = f1.tick(src, hz1) * 1.25 + f2.tick(src, hz2) * 0.68 + f3.tick(src, f3_hz * v_scale) * 0.22;
            let chest = f_chest.tick(soft_voice * catch, base_pitch * 2.0) * 0.42;

            let atk = (u / peak_u).min(1.0).powf(0.9);
            let dec = ((1.0 - u) / (1.0 - peak_u).max(0.1)).clamp(0.0, 1.0).powf(1.45);
            let dip = if style == 3 { 0.62 + 0.38 * (TAU * u * 1.35).cos() } else { 1.0 };
            ((tract + chest) * atk * dec * dip * 1.35).tanh() * 0.85
        })
        .collect()
}

fn chime(pitch: f32, notes: &[f32], length: f32, sr: f32, rng: &mut Rng) -> Vec<f32> {
    let n = frames(length + notes.len() as f32 * 0.07, sr);
    let mut out = vec![0.0; n];
    for (k, semis) in notes.iter().enumerate() {
        let start = frames(k as f32 * 0.07, sr);
        let hz = pitch * 2f32.powf(semis / 12.0) * rng.range(0.998, 1.002);
        for (i, o) in out.iter_mut().enumerate().skip(start) {
            let t = (i - start) as f32 / sr;
            let tone = (TAU * hz * t).sin() + 0.3 * (TAU * hz * 2.0 * t).sin() + 0.1 * (TAU * hz * 3.01 * t).sin();
            *o += tone * env(t, 0.003, length) * 0.5;
        }
    }
    out
}

/// Karplus and Strong's string: a burst of noise going round a delay a
/// period long, losing its brightness each time round.
fn pluck(pitch: f32, length: f32, bright: f32, sr: f32, rng: &mut Rng) -> Vec<f32> {
    let n = frames(length, sr);
    let mut out = vec![0.0; n];
    for (tune, share) in [(1.0, 0.6), (1.0028, 0.4)] {
        let hz = pitch * tune;
        let period = (sr / hz - 0.5).max(2.0);
        let len = period.ceil() as usize + 1;
        let mut line: Vec<f32> = Vec::with_capacity(len);
        let mut last = 0.0;
        for _ in 0..len {
            last += (rng.range(-1.0, 1.0) - last) * (0.25 + 0.7 * bright);
            line.push(last);
        }
        // (Plucked near its end: the even harmonics thinned.)
        let at = (len / 7).max(1);
        let line0 = line.clone();
        for i in 0..len {
            line[i] = line0[i] - 0.85 * line0[(i + len - at) % len];
        }
        // (So long in dying to a thousandth, whatever its pitch.)
        let keep = 0.001f32.powf(1.0 / (hz * length * 0.9));
        let mut held = 0.0;
        let damp = 0.5 - 0.42 * bright;
        let (mut w, mut before) = (0usize, 0.0);
        let part = period.fract();
        for o in out.iter_mut() {
            let x = line[w % len];
            let y = x * (1.0 - part) + before * part;
            before = x;
            held = y * (1.0 - damp) + held * damp;
            line[w % len] = held * keep;
            w += 1;
            *o += x * share;
        }
    }
    let quill = frames(0.004, sr);
    for (i, o) in out.iter_mut().enumerate() {
        if i < quill {
            *o += rng.range(-0.5, 0.5) * bright;
        }
        *o *= env(i as f32 / sr, 0.0008, length);
    }
    out
}

fn blip(pitch: f32, to: f32, length: f32, sr: f32) -> Vec<f32> {
    let n = frames(length, sr);
    let mut ph = 0.0;
    (0..n)
        .map(|i| {
            let k = i as f32 / n as f32;
            ph += pitch * (to / pitch.max(1.0)).powf(k) / sr;
            let x = (TAU * ph).sin() + 0.25 * (3.0 * TAU * ph).sin();
            x * env(k * length, 0.002, length) * 0.8
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn step(heel: f32, scuff: f32, q: f32, grit: f32, length: f32, muffle: f32, sr: f32, rng: &mut Rng) -> Vec<f32> {
    let n = frames(length + 0.03, sr);
    let (mut bp, mut soft) = (Filter::new(Pass::Band, q, sr), Filter::new(Pass::Low, 0.6, sr));
    let scuff = scuff * rng.range(0.85, 1.15);
    let mut ph = 0.0;
    (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            ph += heel / sr;
            let weight = if heel > 0.0 { (TAU * ph).sin() * env(t, 0.006, 0.04) * 0.15 } else { 0.0 };
            let mut x = rng.noise();
            if grit > 0.0 && rng.unit() < grit * 0.01 {
                x += rng.noise() * 3.0;
            }
            let pat = bp.tick(x, scuff) * env(t, 0.008, length) * 2.2;
            soft.tick(weight + pat, muffle)
        })
        .collect()
}

fn swish(low: f32, high: f32, length: f32, q: f32, whistle: f32, sr: f32, rng: &mut Rng) -> Vec<f32> {
    let n = frames(length, sr);
    let (mut body, mut air, mut edge) = (Filter::new(Pass::Band, q, sr), Filter::new(Pass::High, 0.7, sr), Filter::new(Pass::Band, 12.0, sr));
    let (low, high) = (low * rng.range(0.9, 1.1), high * rng.range(0.9, 1.1));
    (0..n)
        .map(|i| {
            let k = i as f32 / n as f32;
            // Up fast to the peak (a third in), then away.
            let e = if k < 0.35 { (k / 0.35).powi(2) } else { (-(k - 0.35) * 6.0).exp() };
            let hz = low + (high - low) * e;
            let x = rng.noise();
            body.tick(x, hz) * e * 2.2 + air.tick(x, 3500.0) * e * e * 0.08 + edge.tick(x, hz * 1.8) * e.powi(3) * whistle * 1.6
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn impact(body: f32, crack: f32, flesh: f32, slice: f32, ring: f32, length: f32, muffle: f32, sr: f32, rng: &mut Rng) -> Vec<f32> {
    let n = frames(length + 0.05, sr);
    let (mut snap, mut wet, mut hiss, mut soft) = (Filter::new(Pass::High, 0.7, sr), Filter::new(Pass::Band, 1.0, sr), Filter::new(Pass::High, 0.7, sr), Filter::new(Pass::Low, 0.6, sr));
    let (body, flesh) = (body * rng.range(0.9, 1.1), flesh * rng.range(0.85, 1.15));
    let mut ph = 0.0;
    (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            let x = rng.noise();
            let c = snap.tick(x, 1200.0) * env(t, 0.001, 0.012) * crack * 2.0;
            ph += body * (1.0 + 0.6 * (-t / 0.025).exp()) / sr;
            let punch = (TAU * ph).sin() * env(t, 0.003, length * 0.6) * 0.4;
            let thwack = wet.tick(x, flesh * (1.0 - 0.4 * (t / length).min(1.0))) * env(t, 0.004, length) * 3.4;
            let cut = hiss.tick(x, 4000.0) * env(t, 0.004, 0.06) * slice;
            let glass = ring * 0.2 * ((TAU * 1800.0 * t).sin() + 0.5 * (TAU * 2520.0 * t).sin()) * env(t, 0.004, 0.18);
            soft.tick((1.4 * (c + punch + thwack + cut + glass)).tanh(), muffle)
        })
        .collect()
}

fn chop_rise() -> f32 {
    0.002
}

fn cut_tail() -> f32 {
    0.06
}

fn fizz(pop: f32, hiss: f32, length: f32, bubbles: f32, sr: f32, rng: &mut Rng) -> Vec<f32> {
    let n = frames(length * 1.3 + 0.03, sr);
    // Bubbles: tiny bright ticks, thinning out.
    let mut bub = vec![0.0f32; n];
    if bubbles > 0.0 {
        let mut at = 0.01;
        while at < length {
            let (hz, len, loud) = (rng.range(2200.0, 6000.0), rng.range(0.0008, 0.0025), rng.range(0.2, 1.0) * (-at / (length * 0.45)).exp());
            let mut f = Filter::new(Pass::Band, 6.0, sr);
            let start = frames(at, sr);
            for k in 0..frames(len * 3.0, sr) {
                if let Some(b) = bub.get_mut(start + k) {
                    *b += f.tick(rng.noise(), hz) * env(k as f32 / sr, 0.0002, len) * loud * 1.2;
                }
            }
            at += -(1.0 - rng.unit()).max(1e-6).ln() / bubbles;
        }
    }
    let (mut click, mut air, mut soft) = (Filter::new(Pass::Band, 4.0, sr), Filter::new(Pass::High, 0.7, sr), Filter::new(Pass::Low, 0.7, sr));
    let mut ph = 0.0f32;
    (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            let x = rng.noise();
            // The pop: a short resonant click and a little falling blip.
            let c = click.tick(x, 1700.0) * env(t, 0.0003, 0.012) * pop * 2.0;
            ph += (500.0 + 500.0 * (-t / 0.006).exp()) / sr;
            let blip = (TAU * ph).sin() * env(t, 0.0005, 0.02) * pop * 0.35;
            // The fizz: air rushing out, its pitch falling with the
            // pressure.
            let th = (t - 0.004).max(0.0);
            let cut = 2500.0 + 3000.0 * (-th / (length * 0.4)).exp();
            let f = air.tick(x, cut) * env(th, 0.006, length * 0.7) * if t > 0.004 { hiss } else { 0.0 };
            soft.tick(c + blip + f + bub[i], 9000.0)
        })
        .collect()
}

/// `Make::Cut`'s parts.
struct CutParts {
    low: f32,
    high: f32,
    length: f32,
    tail: f32,
    tear: f32,
    snap: f32,
    meat: f32,
    crunch: f32,
    knock: f32,
}

fn cut(p: &CutParts, sr: f32, rng: &mut Rng) -> Vec<f32> {
    let CutParts { low, high, length, tail, tear, snap, meat, crunch, knock } = *p;
    let mut kph = 0.0f32;
    let n = frames(length + tail * 1.6 + 0.01, sr);
    let (low, high) = (low * rng.range(0.92, 1.08), high * rng.range(0.92, 1.08));
    let (mut band, mut edge, mut hp, mut hp2, mut top, mut body) = (Filter::new(Pass::Band, 2.0, sr), Filter::new(Pass::High, 0.7, sr), Filter::new(Pass::High, 0.7, sr), Filter::new(Pass::High, 0.7, sr), Filter::new(Pass::Low, 0.7, sr), Filter::new(Pass::Band, 1.2, sr));
    // Crunch: dense, short, lower gritty bursts through the contact.
    let mut grit = vec![0.0f32; n];
    if crunch > 0.0 {
        let mut at = length;
        while at < length + tail * 0.8 {
            let (hz, len, loud) = (rng.range(600.0, 2000.0), rng.range(0.0005, 0.002), rng.range(0.4, 1.0) * (-(at - length) / (tail * 0.4)).exp());
            let mut f = Filter::new(Pass::Band, 2.0, sr);
            let start = frames(at, sr);
            for k in 0..frames(len * 3.0, sr) {
                if let Some(g) = grit.get_mut(start + k) {
                    *g += f.tick(rng.noise(), hz) * env(k as f32 / sr, 0.0001, len) * loud * crunch * 4.0;
                }
            }
            // (Sparse enough to hear each: a crackle, not a hiss.)
            at += -(1.0 - rng.unit()).max(1e-6).ln() / 380.0;
        }
    }
    // (The floor: 500 Hz, lower with meat, never near a thump's.)
    let floor = 500.0 - 200.0 * meat.min(1.0);
    // Tiny wet bursts after the contact.
    let mut grains = vec![0.0f32; n];
    if tear > 0.0 {
        let mut at = length + 0.002;
        while at < length + tail {
            let (hz, len, loud) = (rng.range(1200.0, 3500.0), rng.range(0.001, 0.003), rng.range(0.3, 1.0) * (-(at - length) / (tail * 0.5)).exp());
            let mut f = Filter::new(Pass::Band, 3.0, sr);
            let start = frames(at, sr);
            for k in 0..frames(len * 3.0, sr) {
                if let Some(g) = grains.get_mut(start + k) {
                    *g += f.tick(rng.noise(), hz) * env(k as f32 / sr, 0.0002, len) * loud * 0.9;
                }
            }
            at += -(1.0 - rng.unit()).max(1e-6).ln() / tear;
        }
    }
    (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            let x = rng.noise();
            // In: the swing arriving, rising in pitch and loudness.
            let (hz, a) = if t < length {
                let k = t / length;
                (low + (high - low) * k * k, k.powf(2.5))
            } else {
                // Out: cut off sharply, the band falling.
                let k = (t - length) / tail.max(0.005);
                (high * (1.0 - 0.45 * k.min(1.0)), (-k * 4.0).exp() * 0.8)
            };
            let body_in = band.tick(x, hz) * a * 2.4;
            // The snap at the contact: a bright tick.
            let s = edge.tick(x, 3000.0) * env((t - length).max(0.0), 0.0003, 0.012) * if t >= length { snap * 2.2 } else { 0.0 };
            // The meat: a chunk of body at the contact.
            let m = body.tick(x, 850.0) * env((t - length).max(0.0), 0.002, tail * 0.9) * if t >= length { meat * 6.0 } else { 0.0 };
            // (A little drive with the crunch.)
            let y = body_in + s + m + grains[i] + grit[i];
            let y = if crunch > 0.0 { (y * (1.0 + 2.0 * crunch)).tanh() / (1.0 + crunch) } else { y };
            // (Nothing low: two high-passes at the floor; no hiss: nothing
            // much over 6 kHz.)
            let out = top.tick(hp2.tick(hp.tick(y, floor), floor), 6000.0);
            // The knock (after the floor: it's meant to be low-ish): a
            // pulse falling from 260 to 170 Hz, gone in ~30 ms.
            let tk = t - length;
            if knock > 0.0 && tk >= 0.0 {
                kph += (170.0 + 90.0 * (-tk / 0.008).exp()) / sr;
                let k = ((TAU * kph).sin() + 0.5 * (2.0 * TAU * kph).sin()) * env(tk, 0.001, 0.03) * knock * 0.7;
                out + k
            } else {
                out
            }
        })
        .collect()
}

/// `Make::Slash`'s parts.
struct SlashParts {
    chop: f32,
    weight: f32,
    edge: f32,
    wet: f32,
    tear: f32,
    slice: f32,
    soft: f32,
    length: f32,
    muffle: f32,
}

fn slash(p: &SlashParts, sr: f32, rng: &mut Rng) -> Vec<f32> {
    let SlashParts { chop, weight, edge, wet, tear, slice, soft, length, muffle } = *p;
    let n = frames(length * 1.4 + 0.03, sr);
    // Flesh parting: tiny wet bursts (1.5-5 ms, 0.7-2.6 kHz) scattered through
    // the chop, thinning out, each its own pitch and loudness.
    let mut grains = vec![0.0f32; n];
    if tear > 0.0 {
        let mut at = 0.004;
        while at < length {
            let (hz, len, loud) = (rng.range(700.0, 2600.0), rng.range(0.0015, 0.005), rng.range(0.3, 1.0) * (-at / (length * 0.5)).exp());
            let mut f = Filter::new(Pass::Band, 3.0, sr);
            let start = frames(at, sr);
            for k in 0..frames(len * 3.0, sr) {
                if let Some(g) = grains.get_mut(start + k) {
                    let t = k as f32 / sr;
                    *g += f.tick(rng.noise(), hz) * env(t, 0.0002, len) * loud * 1.3;
                }
            }
            at += -(1.0 - rng.unit()).max(1e-6).ln() / tear;
        }
    }
    let (mut bite, mut meat, mut under, mut lowpass, mut blade) = (Filter::new(Pass::Band, 1.6, sr), Filter::new(Pass::Band, 0.9, sr), Filter::new(Pass::Low, 0.7, sr), Filter::new(Pass::Low, 0.6, sr), Filter::new(Pass::Band, 2.2, sr));
    let (chop, weight) = (chop * rng.range(0.88, 1.12), weight * rng.range(0.9, 1.1));
    // (Each take its own flutter and a slightly different gap after the bite.)
    let (flutter, gap) = (rng.range(28.0, 46.0), rng.range(0.003, 0.007));
    let mut ph = 0.0;
    (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            let x = rng.noise();
            // The edge's bite: a bright tick, sweeping down.
            let bite_hz = 2400.0 + 3200.0 * (-t / 0.012).exp();
            let b = bite.tick(x, bite_hz) * env(t, 0.0004, 0.028) * edge * 2.6;
            // The chop, just after: falling, fluttering (wet).
            let tc = (t - gap).max(0.0);
            let on = if t < gap { 0.0 } else { 1.0 };
            let hz = chop * (1.35 - 0.7 * (tc / length).min(1.0));
            let squelch = 1.0 + wet * 0.7 * (TAU * flutter * tc).sin();
            let c = meat.tick(x, hz) * env(tc, soft, length * 0.75) * squelch * on * 4.2;
            // The cut: noise sweeping down from high as the blade goes
            // through.
            let s = blade.tick(x, 1800.0 + 3700.0 * (-t / 0.03).exp()) * env(t, 0.0015, 0.06) * slice * 3.0;
            // The weight behind it: a thump dropping in pitch.
            ph += weight * (1.0 + 2.0 * (-tc / 0.012).exp()) / sr;
            // (Its overtones carry it on small speakers, which lose what's
            // under ~150 Hz.)
            let thump = if weight > 0.0 { 1.0 } else { 0.0 };
            let w = ((TAU * ph).sin() + 0.6 * (2.0 * TAU * ph).sin() + 0.3 * (3.0 * TAU * ph).sin()) * env(tc, 0.002, length * 0.6) * on * 0.3 * thump;
            // A low rumble under it all (none without the thump).
            let r = under.tick(x, 320.0) * env(tc, 0.004, length * 1.1) * on * 1.2 * thump;
            lowpass.tick((1.6 * (b + s + c + w + r + grains[i])).tanh(), muffle)
        })
        .collect()
}

// ---- loops ----

/// Short events (crackles, drops, bubbles) at `rate` a second, each drawn
/// by `draw` into the buffer at its frame.
fn scatter(b: &mut Buf, rate: f32, sr: f32, rng: &mut Rng, mut draw: impl FnMut(&mut Buf, usize, &mut Rng)) {
    let n = b.len();
    let mut i = 0usize;
    if rate <= 0.0 {
        return;
    }
    loop {
        // (Poisson: exponential gaps.)
        let gap = -(1.0 - rng.unit()).max(1e-6).ln() / rate;
        i += frames(gap, sr).max(1);
        if i >= n {
            break;
        }
        draw(b, i, rng);
    }
}

fn fire(crackle: f32, roar: f32, hiss: f32, secs: f32, sr: f32, rng: &mut Rng) -> Buf {
    let n = frames(secs, sr);
    let mut b = Buf::zeros(n);
    let dt = 1.0 / sr;
    for (ch, seed) in [(0, 11u64), (1, 23)] {
        let mut r = Rng::new(rng.next() ^ seed);
        let (mut brown, mut lp, mut hp, mut floor) = (Brown::default(), Filter::new(Pass::Low, 0.7, sr), Filter::new(Pass::High, 0.7, sr), Filter::new(Pass::High, 0.7, sr));
        let (mut breath, mut flare) = (Wander::new(&mut r, 0.5), Wander::new(&mut r, 1.5));
        let out = if ch == 0 { &mut b.l } else { &mut b.r };
        for o in out.iter_mut() {
            let (a, f) = (breath.tick(&mut r, dt), flare.tick(&mut r, dt));
            let low = floor.tick(lp.tick(brown.tick(&mut r), 400.0 + 600.0 * a), 140.0) * roar * 2.5 * (0.6 + 0.4 * a);
            let air = hp.tick(r.noise(), 4000.0) * hiss * (0.3 + 0.7 * f);
            *o = low + air;
        }
    }
    // Crackles: tiny bright bursts, a few loud; now and then a low pop.
    scatter(&mut b, crackle, sr, rng, |b, at, r| {
        let loud = 0.15 + 0.85 * r.unit().powi(4);
        let (hz, len, pan) = (r.range(1500.0, 6000.0), r.range(0.001, 0.006), r.noise() * 0.8);
        let mut f = Filter::new(Pass::Band, 2.0, sr);
        for k in 0..frames(len * 3.0, sr) {
            let t = k as f32 / sr;
            b.add(at + k, f.tick(r.noise(), hz) * env(t, 0.0002, len) * loud * 3.0, pan);
        }
    });
    scatter(&mut b, crackle * 0.04, sr, rng, |b, at, r| {
        let (hz, pan) = (r.range(120.0, 260.0), r.noise() * 0.6);
        for k in 0..frames(0.06, sr) {
            let t = k as f32 / sr;
            b.add(at + k, (TAU * hz * t).sin() * env(t, 0.001, 0.05) * 0.5, pan);
        }
    });
    b
}

fn cave(rumble: f32, wind: f32, hum: f32, secs: f32, sr: f32, rng: &mut Rng) -> Buf {
    let n = frames(secs, sr);
    let mut b = Buf::zeros(n);
    let dt = 1.0 / sr;
    for ch in 0..2 {
        let mut r = Rng::new(rng.next());
        let (mut brown, mut lp, mut bp) = (Brown::default(), Filter::new(Pass::Low, 0.7, sr), Filter::new(Pass::Band, 1.2, sr));
        let (mut sweep, mut swell) = (Wander::new(&mut r, 0.08), Wander::new(&mut r, 0.1));
        let out = if ch == 0 { &mut b.l } else { &mut b.r };
        for (i, o) in out.iter_mut().enumerate() {
            let t = i as f32 / sr;
            let low = lp.tick(brown.tick(&mut r), 90.0) * rumble;
            let (s, w) = (sweep.tick(&mut r, dt), swell.tick(&mut r, dt));
            let air = bp.tick(brown.tick(&mut r) * 0.5 + r.noise() * 0.15, 250.0 + 500.0 * s) * wind * (0.25 + 0.75 * w);
            let tone = hum * 0.05 * ((TAU * 55.0 * t).sin() + 0.6 * (TAU * 82.6 * t).sin()) * (0.6 + 0.4 * (TAU * t / 9.0).sin());
            *o = low + air + tone;
        }
    }
    b
}

fn rain(drops: f32, secs: f32, sr: f32, rng: &mut Rng) -> Buf {
    let n = frames(secs, sr);
    let mut b = Buf::zeros(n);
    for ch in 0..2 {
        let mut r = Rng::new(rng.next());
        let (mut hp, mut lp) = (Filter::new(Pass::High, 0.7, sr), Filter::new(Pass::Low, 0.7, sr));
        let out = if ch == 0 { &mut b.l } else { &mut b.r };
        for o in out.iter_mut() {
            *o = lp.tick(hp.tick(r.noise(), 1200.0), 7000.0) * 0.35;
        }
    }
    scatter(&mut b, drops, sr, rng, |b, at, r| {
        let (hz, loud, pan) = (r.range(2000.0, 6000.0), 0.1 + 0.5 * r.unit().powi(3), r.noise());
        let mut f = Filter::new(Pass::Band, 3.0, sr);
        for k in 0..frames(0.01, sr) {
            let t = k as f32 / sr;
            b.add(at + k, f.tick(r.noise(), hz) * env(t, 0.0002, 0.004) * loud * 3.0, pan);
        }
    });
    b
}

fn wind(gust: f32, secs: f32, sr: f32, rng: &mut Rng) -> Buf {
    let n = frames(secs, sr);
    let mut b = Buf::zeros(n);
    let dt = 1.0 / sr;
    for ch in 0..2 {
        let mut r = Rng::new(rng.next());
        let (mut brown, mut bp, mut whistle) = (Brown::default(), Filter::new(Pass::Band, 0.9, sr), Filter::new(Pass::Band, 14.0, sr));
        let mut g = Wander::new(&mut r, 0.15);
        let out = if ch == 0 { &mut b.l } else { &mut b.r };
        for o in out.iter_mut() {
            let k = g.tick(&mut r, dt);
            let x = brown.tick(&mut r) * 0.6 + r.noise() * 0.2;
            let body = bp.tick(x, 200.0 + 900.0 * k) * (0.2 + 0.8 * k);
            let high = whistle.tick(r.noise(), 700.0 + 500.0 * k) * gust * k * k * 0.5;
            *o = body + high;
        }
    }
    b
}

fn water(bubbles: f32, secs: f32, sr: f32, rng: &mut Rng) -> Buf {
    let n = frames(secs, sr);
    let mut b = Buf::zeros(n);
    let dt = 1.0 / sr;
    for ch in 0..2 {
        let mut r = Rng::new(rng.next());
        let mut bp = Filter::new(Pass::Band, 3.0, sr);
        let mut w = Wander::new(&mut r, 6.0);
        let out = if ch == 0 { &mut b.l } else { &mut b.r };
        for o in out.iter_mut() {
            let k = w.tick(&mut r, dt);
            *o = bp.tick(r.noise(), 300.0 + 1100.0 * k) * (0.3 + 0.7 * k) * 0.8;
        }
    }
    scatter(&mut b, bubbles, sr, rng, |b, at, r| {
        let (f0, loud, pan) = (r.range(300.0, 1000.0), r.range(0.1, 0.4), r.noise() * 0.8);
        let mut ph = 0.0;
        for k in 0..frames(0.04, sr) {
            let t = k as f32 / sr;
            ph += f0 * (1.0 + 0.6 * (t / 0.02).min(1.0)) / sr;
            b.add(at + k, (TAU * ph).sin() * env(t, 0.001, 0.03) * loud, pan);
        }
    });
    b
}

fn lava(glops: f32, secs: f32, sr: f32, rng: &mut Rng) -> Buf {
    let n = frames(secs, sr);
    let mut b = Buf::zeros(n);
    for ch in 0..2 {
        let mut r = Rng::new(rng.next());
        let (mut brown, mut lp, mut hp) = (Brown::default(), Filter::new(Pass::Low, 0.7, sr), Filter::new(Pass::High, 0.7, sr));
        let out = if ch == 0 { &mut b.l } else { &mut b.r };
        for o in out.iter_mut() {
            *o = lp.tick(brown.tick(&mut r), 120.0) * 0.8 + hp.tick(r.noise(), 5000.0) * 0.03;
        }
    }
    scatter(&mut b, glops, sr, rng, |b, at, r| {
        let (f0, pan) = (r.range(50.0, 90.0), r.noise() * 0.7);
        let mut ph = 0.0;
        for k in 0..frames(0.2, sr) {
            let t = k as f32 / sr;
            ph += f0 * (1.0 + 1.2 * (t / 0.08).min(1.0)) / sr;
            b.add(at + k, ((TAU * ph).sin() + r.noise() * 0.2) * env(t, 0.005, 0.15) * 0.6, pan);
        }
    });
    b
}

fn thrust(roar: f32, hiss: f32, flutter: f32, secs: f32, sr: f32, rng: &mut Rng) -> Buf {
    let n = frames(secs, sr);
    let mut b = Buf::zeros(n);
    let dt = 1.0 / sr;
    for ch in 0..2 {
        let mut r = Rng::new(rng.next());
        let (mut brown, mut lp, mut bp, mut floor) = (Brown::default(), Filter::new(Pass::Low, 0.8, sr), Filter::new(Pass::Band, 0.8, sr), Filter::new(Pass::High, 0.7, sr));
        let mut drift = Wander::new(&mut r, 3.0);
        let mut ph = r.unit();
        let out = if ch == 0 { &mut b.l } else { &mut b.r };
        for o in out.iter_mut() {
            let d = drift.tick(&mut r, dt);
            ph = (ph + flutter * (0.9 + 0.2 * d) * dt).fract();
            let flap = 0.7 + 0.3 * (TAU * ph).sin();
            // (Not all under 150 Hz: small speakers would lose it.)
            let low = floor.tick(lp.tick(brown.tick(&mut r), 650.0 + 300.0 * d), 160.0) * roar * 2.5;
            let air = bp.tick(r.noise(), 1600.0 + 800.0 * d) * hiss;
            *o = (low + air) * flap;
        }
    }
    b
}

#[allow(clippy::too_many_arguments)]
fn pads(root: f32, chords: &[Vec<f32>], chord: f32, bright: f32, plucks: f32, scale: &[f32], secs: f32, sr: f32, rng: &mut Rng) -> Buf {
    let n = frames(secs, sr);
    let mut b = Buf::zeros(n);
    if chords.is_empty() {
        return b;
    }
    let hz = |semis: f32| root * 2f32.powf(semis / 12.0);
    // Each chord over its slot and a fade either side (neighbours overlap).
    let (slot, fade) = (chord.max(1.0), 1.8f32);
    let slots = (secs / slot).ceil() as usize + 1;
    for s in 0..slots {
        let notes = &chords[s % chords.len()];
        let (start, end) = (s as f32 * slot - fade, (s + 1) as f32 * slot + fade);
        let (i0, i1) = (frames(start.max(0.0), sr), frames(end, sr).min(n));
        for ch in 0..2 {
            let mut f = Filter::new(Pass::Low, 0.9, sr);
            let detune = if ch == 0 { 0.9965 } else { 1.0035 };
            let phases: Vec<f32> = notes.iter().map(|_| rng.unit()).collect();
            let out = if ch == 0 { &mut b.l } else { &mut b.r };
            for (i, o) in out.iter_mut().enumerate().take(i1).skip(i0) {
                let t = i as f32 / sr;
                // A raised-cosine window over the slot and its fades.
                let w = if t < start + 2.0 * fade { 0.5 - 0.5 * (PI * (t - start) / (2.0 * fade)).cos() } else if t > end - 2.0 * fade { 0.5 - 0.5 * (PI * (end - t) / (2.0 * fade)).cos() } else { 1.0 };
                let mut x = 0.0;
                for (semis, ph) in notes.iter().zip(&phases) {
                    let f0 = hz(*semis);
                    let a = (f0 * t + ph).fract() * 2.0 - 1.0;
                    let c = (f0 * detune * t + ph * 0.7).fract() * 2.0 - 1.0;
                    x += (a + c) * 0.5;
                }
                // (And the lowest note an octave down, round.)
                x += 0.5 * (TAU * hz(notes[0]) * 0.5 * t).sin();
                let cutoff = bright * (0.75 + 0.25 * (TAU * t / 11.0 + ch as f32).sin());
                *o += f.tick(x * 0.3, cutoff) * w;
            }
        }
    }
    // Plucked notes from the scale, up high, now and then.
    if plucks > 0.0 && !scale.is_empty() {
        let beat = slot / 4.0;
        let beats = (secs / beat) as usize;
        for k in 0..beats {
            if rng.unit() >= plucks {
                continue;
            }
            let semis = scale[(rng.unit() * scale.len() as f32) as usize % scale.len()] + if rng.unit() < 0.5 { 12.0 } else { 24.0 };
            let (f0, pan, at) = (hz(semis), rng.noise() * 0.7, frames(k as f32 * beat, sr));
            for i in 0..frames(2.0, sr) {
                let t = i as f32 / sr;
                let x = (TAU * f0 * t).sin() + 0.2 * (TAU * f0 * 2.0 * t).sin();
                b.add(at + i, x * env(t, 0.004, 1.8) * 0.18, pan);
            }
        }
    }
    b
}

/// Heavy wooden door foley: iron latch click, organic stick-slip hinge creak
/// filtered through warm oak body resonances, and frame thump on close.
fn door(open: bool, length: f32, creak: f32, latch: f32, sr: f32, rng: &mut Rng) -> Buf {
    let n = frames(length, sr);
    let mut b = Buf::zeros(n);
    let mut f_wood1 = Filter::new(Pass::Band, 4.2, sr);
    let mut f_wood2 = Filter::new(Pass::Band, 5.5, sr);
    let mut f_iron = Filter::new(Pass::Band, 8.0, sr);
    let mut f_air = Filter::new(Pass::Low, 0.8, sr);
    let mut f_thump = Filter::new(Pass::Low, 1.1, sr);

    // Random per-variant creak cadence & hinge pitch so every door feels alive.
    let creak_rate0 = rng.range(48.0, 74.0);
    let creak_rate1 = rng.range(30.0, 48.0);
    let wood_hz1 = rng.range(260.0, 360.0);
    let wood_hz2 = rng.range(640.0, 860.0);
    let hinge_hz = rng.range(920.0, 1280.0);
    let latch_hz1 = rng.range(1450.0, 1850.0);
    let latch_hz2 = rng.range(2550.0, 3150.0);
    let thump_hz = rng.range(78.0, 102.0);
    let mut slip_phase = rng.unit();
    let mut slip_amp = 0.0f32;
    let mut thump_phase = 0.0f32;

    for i in 0..n {
        let t = i as f32 / sr;
        let u = (t / length.max(0.01)).clamp(0.0, 1.0);
        let mut s = 0.0f32;

        if open {
            // 1. Iron latch unbolt click right at the start (0..0.035s).
            if latch > 0.0 && t < 0.045 {
                let e = env(t, 0.001, 0.022);
                let clack = (TAU * latch_hz1 * t).sin() * 0.45 + (TAU * latch_hz2 * t).sin() * 0.30 + rng.noise() * 0.35;
                let wood_tap = (TAU * 210.0 * t).sin() * env(t, 0.001, 0.018) * 0.45;
                s += (f_iron.tick(clack, latch_hz1) * 0.85 + wood_tap) * e * latch * 0.72;
            }
            // 2. Organic stick-slip wooden hinge creak (0.025..length*0.86).
            if creak > 0.0 && t > 0.022 && u < 0.88 {
                let cu = ((t - 0.022) / (length * 0.84).max(0.02)).clamp(0.0, 1.0);
                let rate = creak_rate0 + (creak_rate1 - creak_rate0) * cu + 9.0 * (TAU * 3.1 * cu).sin();
                slip_phase += rate / sr;
                if slip_phase >= 1.0 {
                    slip_phase -= 1.0;
                    slip_amp = rng.range(0.65, 1.0);
                }
                slip_amp *= (-1.0 / (0.0035 * sr)).exp();
                let excit = slip_amp * (0.7 + 0.3 * rng.noise());
                let c_env = (cu * 5.0).min(1.0) * ((1.0 - cu) * 3.2).min(1.0);
                let w1 = f_wood1.tick(excit, wood_hz1 * (1.0 - 0.14 * cu));
                let w2 = f_wood2.tick(excit, wood_hz2 * (1.0 - 0.10 * cu));
                let h_whine = (TAU * hinge_hz * (1.0 - 0.12 * cu) * t).sin() * slip_amp * 0.08;
                s += (w1 * 0.75 + w2 * 0.48 + h_whine) * c_env * creak * 0.65;
            }
            // 3. Soft wooden air-push & hinge settle near end of swing.
            let air = f_air.tick(rng.noise(), 420.0 + 280.0 * (1.0 - u)) * env(t, 0.05, length * 0.6) * 0.12;
            let stop_t = t - length * 0.72;
            if stop_t >= 0.0 && stop_t < 0.08 {
                let se = env(stop_t, 0.002, 0.045);
                s += (TAU * thump_hz * 1.15 * stop_t).sin() * se * 0.18;
            }
            s += air;
        } else {
            // Closing: brief hinge swoop -> solid oak frame slam -> crisp iron latch catch!
            let slam_at = (length * 0.42).min(0.11);
            if creak > 0.0 && t < slam_at + 0.01 {
                let cu = (t / slam_at.max(0.02)).clamp(0.0, 1.0);
                let rate = creak_rate1 + (creak_rate0 - creak_rate1) * cu;
                slip_phase += rate / sr;
                if slip_phase >= 1.0 {
                    slip_phase -= 1.0;
                    slip_amp = rng.range(0.55, 0.95);
                }
                slip_amp *= (-1.0 / (0.003 * sr)).exp();
                let excit = slip_amp * (0.7 + 0.3 * rng.noise());
                let c_env = (cu * 4.0).min(1.0) * (1.0 - cu * 0.4);
                let w1 = f_wood1.tick(excit, wood_hz1 * 0.92);
                let w2 = f_wood2.tick(excit, wood_hz2 * 0.90);
                let air = f_air.tick(rng.noise(), 520.0) * c_env * 0.14;
                s += ((w1 * 0.65 + w2 * 0.40) * c_env * creak * 0.55) + air;
            }
            // Heavy oak-frame slam thump at `slam_at`.
            let dt_slam = t - slam_at;
            if dt_slam >= 0.0 {
                let freq = thump_hz * (1.0 + 0.55 * (-dt_slam * 36.0).exp());
                thump_phase += TAU * freq / sr;
                let body = thump_phase.sin() * env(dt_slam, 0.002, 0.095) * 0.72;
                let panel = (TAU * (thump_hz * 2.25) * dt_slam).sin() * env(dt_slam, 0.001, 0.048) * 0.34;
                let knock = f_thump.tick(rng.noise(), 950.0 * (-dt_slam * 18.0).exp() + 180.0) * env(dt_slam, 0.001, 0.055) * 0.65;
                s += (body + panel + knock) * 0.92;
            }
            // Crisp metallic latch catch just 18 ms after the door hits the jamb.
            let dt_latch = t - (slam_at + 0.018);
            if latch > 0.0 && dt_latch >= 0.0 && dt_latch < 0.04 {
                let le = env(dt_latch, 0.0008, 0.018);
                let click = (TAU * latch_hz2 * dt_latch).sin() * 0.45 + (TAU * latch_hz1 * dt_latch).sin() * 0.40 + rng.noise() * 0.35;
                s += f_iron.tick(click, latch_hz2 * 0.85) * le * latch * 0.62;
            }
        }
        b.add(i, s, rng.noise() * 0.08);
    }
    b
}

/// Multi-layered tactile prop shatter foley:
/// - `wood`: crisp splintering oak plank snaps & tumbling board clatters (crates/barrels)
/// - `hollow`: deep resonant barrel/box cavity boom
/// - `metal`: clattering wrought-iron barrel hoops
/// - `clay`: brittle terracotta snap + delicate stereo shard tinkles (potted plants)
fn smash(wood: f32, hollow: f32, clay: f32, metal: f32, length: f32, sr: f32, rng: &mut Rng) -> Buf {
    let n = frames(length, sr);
    let mut b = Buf::zeros(n);

    // 1. Primary impact punch (hollow drum boom for barrels, sharp oak thump for crates, clay pop for pots).
    let base_hz = if hollow > 0.4 {
        rng.range(88.0, 112.0)
    } else if clay > 0.4 {
        rng.range(340.0, 440.0)
    } else {
        rng.range(125.0, 160.0)
    };
    let mut body_phase = 0.0f32;
    let mut f_hit = Filter::new(Pass::Band, if hollow > 0.4 { 1.8 } else { 1.1 }, sr);
    let hit_len = frames(0.14f32.min(length), sr);
    for i in 0..hit_len {
        let t = i as f32 / sr;
        let freq = base_hz * (1.0 + 0.75 * (-t * 42.0).exp());
        body_phase += TAU * freq / sr;
        let cavity = body_phase.sin() * env(t, 0.001, if hollow > 0.4 { 0.095 } else { 0.048 }) * (0.45 + 0.65 * hollow);
        let crack_hz = if clay > 0.4 { 2600.0 } else { 1350.0 };
        let crack = f_hit.tick(rng.noise(), crack_hz * (-t * 16.0).exp() + 260.0) * env(t, 0.0008, 0.042) * 0.78;
        b.add(i, (cavity + crack) * 0.85, 0.0);
    }

    // 2. Staggered wood-fiber splinter snaps + tumbling plank knocks (crates & barrels).
    if wood > 0.0 {
        let snaps = 6 + (rng.next() % 4) as usize;
        for k in 0..snaps {
            let delay = if k < 2 { rng.range(0.004, 0.025) } else { rng.range(0.022, (length * 0.62).max(0.05)) };
            let at = frames(delay, sr);
            let dur = frames(rng.range(0.028, 0.075), sr);
            let pan = rng.range(-0.65, 0.65);
            let hz = rng.range(480.0, 2150.0);
            let knock_hz = rng.range(240.0, 460.0);
            let amp = wood * rng.range(0.32, 0.72) * (1.0 - delay / length.max(0.1) * 0.55);
            let mut f = Filter::new(Pass::Band, rng.range(2.2, 4.5), sr);
            for i in 0..dur {
                let t = i as f32 / sr;
                let e = env(t, 0.0007, dur as f32 / sr * 0.55);
                let snap_n = f.tick(rng.noise(), hz * (1.0 - 0.25 * t * 15.0).max(0.5));
                let plank = (TAU * knock_hz * t).sin() * env(t, 0.001, 0.022) * 0.42;
                b.add(at + i, (snap_n * 0.95 + plank) * e * amp, pan);
            }
        }
    }

    // 3. Iron barrel-hoop metallic clatter/twang (barrels).
    if metal > 0.0 {
        for _ in 0..2 {
            let delay = rng.range(0.015, (length * 0.45).max(0.04));
            let at = frames(delay, sr);
            let dur = frames(rng.range(0.09, 0.16), sr);
            let pan = rng.range(-0.55, 0.55);
            let p0 = rng.range(720.0, 1080.0);
            let p1 = p0 * rng.range(1.48, 1.72);
            let amp = metal * rng.range(0.24, 0.42);
            for i in 0..dur {
                let t = i as f32 / sr;
                let e = env(t, 0.001, 0.085);
                let ring = (TAU * p0 * t).sin() * 0.6 + (TAU * p1 * t).sin() * 0.4 + rng.noise() * 0.18 * env(t, 0.001, 0.015);
                b.add(at + i, ring * e * amp, pan);
            }
        }
    }

    // 4. Brittle terracotta ceramic shatter + cascading shard tinkles (potted plants).
    if clay > 0.0 {
        let shards = 8 + (rng.next() % 5) as usize;
        for k in 0..shards {
            let delay = if k < 2 { rng.range(0.002, 0.018) } else { rng.range(0.018, (length * 0.72).max(0.05)) };
            let at = frames(delay, sr);
            let dur = frames(rng.range(0.032, 0.085), sr);
            let pan = rng.range(-0.72, 0.72);
            let f1 = rng.range(1850.0, 4400.0);
            let f2 = f1 * rng.range(1.31, 1.62);
            let amp = clay * rng.range(0.22, 0.55) * (1.0 - delay / length.max(0.1) * 0.45);
            let mut f = Filter::new(Pass::Band, 5.5, sr);
            for i in 0..dur {
                let t = i as f32 / sr;
                let e = env(t, 0.0005, 0.032);
                let ping = (TAU * f1 * t).sin() * 0.55 + (TAU * f2 * t).sin() * 0.35 + f.tick(rng.noise(), f1) * 0.45;
                b.add(at + i, ping * e * amp, pan);
            }
        }
    }
    b
}

/// Hollow Knight-inspired player damage stinger (`player_heart_hit`,
/// `player_steel_hit`, `heart_shatter`), designed to fire dry/unmuffled right
/// as the world ducks and low-passes into a brief shock vacuum:
/// 1. Frame-0 dark impact slam + sharp dry crack transient (zero latency)
/// 2. Heavy chest-cavity sub-bass drop + warm saturated low-mid punch
/// 3. Tight, dry brittle shell/mask fracture cracks clustered in 0..65 ms
///    (crunchy porcelain/chitin snaps — never lingering tinkly bell chimes)
/// 4. Optional hammered-steel plate dent for Steel Heart absorption
/// 5. Dark downward hollow-recoil whoosh melting into the muffled world
fn hero_hit(sub: f32, crack: f32, shatter: f32, steel: f32, length: f32, sr: f32, rng: &mut Rng) -> Buf {
    let n = frames(length.max(0.24), sr);
    let mut b = Buf::zeros(n);

    // 1. Frame-0 heavy slam + chest-cavity sub-bass drop + hollow recoil.
    let mut sub_ph = 0.0f32;
    let mut hollow_ph = 0.0f32;
    let mut f_snap = Filter::new(Pass::Band, 1.3, sr);
    let mut f_crunch = Filter::new(Pass::Band, 1.1, sr);
    let mut f_body = Filter::new(Pass::Low, 0.85, sr);
    let mut f_vac_l = Filter::new(Pass::Band, 1.3, sr);
    let mut f_vac_r = Filter::new(Pass::Band, 1.3, sr);
    let sub_hi = rng.range(175.0, 205.0);
    let sub_lo = rng.range(34.0, 42.0);
    let hollow_hi = rng.range(340.0, 410.0);
    let hollow_lo = rng.range(155.0, 195.0);
    let snap_hz = rng.range(1650.0, 2350.0);

    for i in 0..n {
        let t = i as f32 / sr;

        // Sharp, visceral initial crack/slap transient (0..20 ms).
        let snap_e = env(t, 0.00025, 0.014);
        let crack_n = f_snap.tick(rng.noise(), snap_hz * (1.0 - 0.45 * (t / 0.025).min(1.0)));
        let crunch_n = f_crunch.tick(rng.noise(), 920.0 * (-t / 0.032).exp() + 260.0) * env(t, 0.0006, 0.038);
        let transient = ((crack_n * 1.65 + crunch_n * 1.45) * snap_e * crack * 1.6).tanh();

        // Heavy chest-cavity sub-bass slam: fast punch drop + deep dark boom,
        // driven with warm harmonics so both headphones and laptop speakers feel it.
        let f_sub = sub_lo + (sub_hi - sub_lo) * (0.62 * (-t / 0.013).exp() + 0.38 * (-t / 0.085).exp());
        sub_ph += TAU * f_sub / sr;
        let sub_env = env(t, 0.0008, (length * 0.72).min(0.28));
        let sub_wave = sub_ph.sin() + 0.42 * (2.0 * sub_ph).sin() + 0.18 * (3.0 * sub_ph).sin();
        let sub_punch = (sub_wave * 1.45).tanh() * sub_env * sub * 1.05;

        // Dark hollow vessel recoil groan (subtle downward pitch cavity resonance).
        let f_hol = hollow_lo + (hollow_hi - hollow_lo) * (-t / 0.055).exp();
        hollow_ph += TAU * f_hol / sr;
        let hollow_res = hollow_ph.sin() * env(t, 0.002, 0.11) * (0.24 * sub);

        // Low-end impact weight noise (dark compressed thump, no high-end hiss).
        let low_thump = f_body.tick(rng.noise(), 520.0 * (-t / 0.045).exp() + 120.0) * env(t, 0.0008, 0.075) * (0.75 + 0.35 * sub);

        // Master punch compression on center channel for visceral weight.
        let center = ((transient * 0.75 + sub_punch + hollow_res + low_thump * 0.75) * 1.25).tanh();
        b.add(i, center, 0.0);

        // Dark sucked-breath / vacuum recoil tail (stereo width) bridging into the muffle.
        let vac_hz = 960.0 * (-t / 0.085).exp() + 165.0;
        let vac_e = env(t, 0.012, (length * 0.75).max(0.16)) * (0.34 + 0.16 * sub);
        b.l[i] += f_vac_l.tick(rng.noise(), vac_hz) * vac_e;
        b.r[i] += f_vac_r.tick(rng.noise(), vac_hz * 1.05) * vac_e;
    }

    // 2. Tight, dry brittle shell / mask fracture snaps (0..68 ms) — crisp
    //    porcelain/chitin cracks that cut cleanly without sounding like chimes.
    if shatter > 0.0 {
        // Primary dry fracture split right on impact (1..5 ms).
        let p_at = frames(rng.range(0.001, 0.004), sr);
        let p_dur = frames(0.032, sr);
        let p_hz = rng.range(1850.0, 2650.0);
        let mut p_bp = Filter::new(Pass::Band, 2.6, sr);
        let mut p_hi = Filter::new(Pass::Band, 3.2, sr);
        for i in 0..p_dur {
            let t = i as f32 / sr;
            let e = env(t, 0.0002, 0.011);
            let crack_mid = p_bp.tick(rng.noise(), p_hz) * 1.4;
            let crack_hi = p_hi.tick(rng.noise(), p_hz * 1.95) * env(t, 0.00015, 0.006) * 1.1;
            // Very brief damped ceramic body knock (7 ms decay — crack, not bell).
            let shell = (TAU * (p_hz * 0.92) * t).sin() * env(t, 0.0002, 0.007) * 0.35;
            b.add(p_at + i, ((crack_mid + crack_hi + shell) * e * shatter * 1.25).tanh() * 0.65, rng.range(-0.18, 0.18));
        }

        // 4-5 tightly clustered stereo micro-fractures (dry snapping shell pieces).
        let snaps = 4 + (rng.next() % 2) as usize;
        for k in 0..snaps {
            let delay = if k == 0 {
                rng.range(0.006, 0.014)
            } else {
                rng.range(0.014, (length * 0.22).min(0.072))
            };
            let at = frames(delay, sr);
            // Tighter decay for standard hits, slightly longer crystalline tail when shatter > 1.1 (heart_shatter).
            let decay = if shatter > 1.1 { rng.range(0.012, 0.022) } else { rng.range(0.005, 0.011) };
            let dur = frames(decay * 3.5, sr);
            let pan = if k % 2 == 0 { rng.range(-0.68, -0.22) } else { rng.range(0.22, 0.68) };
            let hz = rng.range(1900.0, 4200.0);
            let amp = shatter * rng.range(0.32, 0.56) * (1.0 - delay / 0.11).clamp(0.35, 1.0);
            let mut f = Filter::new(Pass::Band, 3.4, sr);
            for i in 0..dur {
                let t = i as f32 / sr;
                let e = env(t, 0.0002, decay);
                let dry_snap = f.tick(rng.noise(), hz * (1.0 - 0.2 * (t / decay).min(1.0))) * 1.35;
                let ping = (TAU * hz * t).sin() * env(t, 0.0002, decay * 0.65) * if shatter > 1.1 { 0.42 } else { 0.20 };
                b.add(at + i, (dry_snap + ping) * e * amp, pan);
            }
        }
    }

    // 3. Hammered-steel armor absorption dent (heavy plate impact for Steel Hearts).
    if steel > 0.0 {
        let base = rng.range(760.0, 960.0);
        let ratios = [1.0f32, 1.54, 2.31, 3.28];
        let decays = [0.13f32, 0.09, 0.055, 0.032];
        let amps = [0.58f32, 0.44, 0.26, 0.16];
        let ring_n = frames((length * 0.72).min(0.24), sr);
        let mut f_scrape = Filter::new(Pass::Band, 2.8, sr);
        for i in 0..ring_n {
            let t = i as f32 / sr;
            let mut m = 0.0f32;
            for ((&r, &d), &a) in ratios.iter().zip(&decays).zip(&amps) {
                let hz = base * r * (1.0 + 0.05 * (-t / 0.010).exp());
                m += (TAU * hz * t).sin() * env(t, 0.0004, d) * a;
            }
            let scrape = f_scrape.tick(rng.noise(), base * 2.4) * env(t, 0.0003, 0.025) * 0.78;
            b.add(i, ((m + scrape) * steel * 0.85).tanh() * 0.68, 0.0);
        }
    }

    b
}

// ---- composed acoustic/chamber dark-fantasy soundtrack ----

#[inline]
fn midi_hz(midi: f32) -> f32 {
    440.0 * 2.0f32.powf((midi - 69.0) / 12.0)
}

/// Intimate felt upright piano note: warm fundamental + decaying upper
/// harmonics, soft felt-hammer thump on attack, subtle unison detune, and
/// natural stereo placement (low notes slightly left, high notes slightly right).
fn add_felt_piano(b: &mut Buf, start_s: f32, midi: f32, dur_s: f32, vel: f32, bright: f32, sr: f32, rng: &mut Rng) {
    let f0 = midi_hz(midi);
    let jitter = rng.range(-0.008, 0.008);
    let at = frames((start_s + jitter).max(0.0), sr);
    let tail = (dur_s + 1.8).min(5.2);
    let n = frames(tail, sr);
    let pan = ((midi - 60.0) / 30.0).clamp(-0.62, 0.62) + rng.range(-0.06, 0.06);
    let detune = 1.0 + rng.range(0.0009, 0.0017);
    let ph0 = rng.unit() * TAU;
    let ph1 = rng.unit() * TAU;
    // Upper harmonics decay much faster than the fundamental, like a real felt piano.
    let h_amps = [1.0f32, 0.42 * bright, 0.19 * bright, 0.09 * bright, 0.045 * bright, 0.022 * bright];
    let h_rates = [0.75f32, 1.55, 2.7, 4.1, 5.8, 7.6];
    let mut f_felt = Filter::new(Pass::Low, 0.8, sr);

    for i in 0..n {
        let t = i as f32 / sr;
        let atk = (t / 0.009).min(1.0);
        let rel = if t > dur_s { (-(t - dur_s) * 2.4).exp() } else { 1.0 };
        let mut s = 0.0f32;
        for h in 0..h_amps.len() {
            let k = (h + 1) as f32;
            // Slight piano-string inharmonicity (`B * k^2`) for acoustic realism.
            let inharm = (1.0 + 0.00028 * k * k).sqrt();
            let hz = f0 * k * inharm;
            if hz > sr * 0.42 {
                break;
            }
            let dec = (-t * h_rates[h] / (0.65 + 0.35 * (72.0 / midi.max(36.0)))).exp();
            let w1 = (TAU * hz * t + ph0 * k).sin();
            let w2 = (TAU * hz * detune * t + ph1 * k).sin();
            s += (w1 + 0.65 * w2) * 0.6 * h_amps[h] * dec;
        }
        // Soft felt-hammer mechanical thump right on attack (~18 ms).
        let thump = if t < 0.035 {
            f_felt.tick(rng.noise(), (f0 * 2.4).clamp(180.0, 950.0)) * env(t, 0.001, 0.012) * 0.14
        } else {
            0.0
        };
        b.add(at + i, (s * atk * rel + thump) * vel * 0.24, pan);
    }
}

/// Expressive bowed cello / chamber string voice: warm harmonic stack sculpted
/// through cello-body formants, smooth bow-pressure swell, delayed natural
/// vibrato (~4.7 Hz), and faint rosin-bow air.
#[allow(clippy::too_many_arguments)]
fn add_bowed_string(b: &mut Buf, start_s: f32, midi: f32, dur_s: f32, vel: f32, pan: f32, bright: f32, sr: f32, rng: &mut Rng) {
    let f0 = midi_hz(midi);
    let at = frames(start_s.max(0.0), sr);
    let attack = (dur_s * 0.30).clamp(0.28, 1.35);
    let release = (dur_s * 0.35).clamp(0.45, 1.8);
    let total = dur_s + release;
    let n = frames(total, sr);
    let vib_hz = rng.range(4.3, 5.1);
    let vib_depth = if midi < 45.0 { 0.0022 } else { 0.0045 };
    let detune = 1.0032;
    let mut ph1 = rng.unit();
    let mut ph2 = rng.unit();
    let mut f_body = Filter::new(Pass::Low, 0.75, sr);
    let mut f_res = Filter::new(Pass::Band, 1.8, sr);
    let mut f_air = Filter::new(Pass::Band, 2.2, sr);
    let cutoff = (f0 * (4.2 + 2.8 * bright)).clamp(240.0, 2200.0);

    for i in 0..n {
        let t = i as f32 / sr;
        let a = if t < attack {
            0.5 - 0.5 * (PI * t / attack).cos()
        } else if t > dur_s {
            0.5 + 0.5 * (PI * ((t - dur_s) / release).min(1.0)).cos()
        } else {
            1.0
        };
        // Vibrato blooms naturally after the bow settles.
        let vib_in = ((t - attack * 0.55) / 0.7).clamp(0.0, 1.0);
        let vib = 1.0 + vib_depth * vib_in * (TAU * vib_hz * t).sin();
        ph1 = (ph1 + f0 * vib / sr).fract();
        ph2 = (ph2 + f0 * detune * (2.0 - vib) / sr).fract();

        // Warm bowed-string waveform (mellow saw + mellow triangle blend).
        let saw1 = ph1 * 2.0 - 1.0;
        let saw2 = ph2 * 2.0 - 1.0;
        let tri = 1.0 - 4.0 * (ph1 - 0.5).abs();
        let raw = (saw1 + saw2) * 0.34 + tri * 0.38;
        let body = f_body.tick(raw, cutoff * (0.72 + 0.28 * a));
        let wood = f_res.tick(raw, if midi < 48.0 { 220.0 } else { 490.0 }) * 0.32;
        let rosin = f_air.tick(rng.noise(), (f0 * 3.5).clamp(700.0, 2600.0)) * 0.032;
        b.add(at + i, (body + wood + rosin) * a * vel * 0.23, pan);
    }
}

/// Medieval gut-string harp / lute pluck: crisp warm transient with woody decay.
fn add_harp_pluck(b: &mut Buf, start_s: f32, midi: f32, vel: f32, pan: f32, sr: f32, rng: &mut Rng) {
    let f0 = midi_hz(midi);
    let at = frames((start_s + rng.range(-0.006, 0.006)).max(0.0), sr);
    let n = frames(2.4, sr);
    let ph = rng.unit() * TAU;
    let mut f_pluck = Filter::new(Pass::Band, 2.0, sr);
    for i in 0..n {
        let t = i as f32 / sr;
        let atk = (t / 0.004).min(1.0);
        let s = (TAU * f0 * t + ph).sin() * (-t * 1.4).exp()
            + 0.45 * (TAU * f0 * 2.0 * t + ph).sin() * (-t * 2.8).exp()
            + 0.18 * (TAU * f0 * 3.0 * t + ph).sin() * (-t * 4.8).exp()
            + 0.08 * (TAU * f0 * 4.0 * t + ph).sin() * (-t * 7.2).exp();
        let nail = if t < 0.025 { f_pluck.tick(rng.noise(), (f0 * 3.0).clamp(600.0, 3400.0)) * env(t, 0.0005, 0.008) * 0.22 } else { 0.0 };
        b.add(at + i, (s * atk + nail) * vel * 0.18, pan);
    }
}

/// Distant breathy wooden flute / mourning voice: pure warm tone, gentle air
/// breath noise, and lyrical vibrato.
fn add_hollow_flute(b: &mut Buf, start_s: f32, midi: f32, dur_s: f32, vel: f32, pan: f32, sr: f32, rng: &mut Rng) {
    let f0 = midi_hz(midi);
    let at = frames(start_s.max(0.0), sr);
    let attack = (dur_s * 0.25).clamp(0.14, 0.55);
    let release = (dur_s * 0.30).clamp(0.28, 0.9);
    let n = frames(dur_s + release, sr);
    let vib_hz = rng.range(4.8, 5.6);
    let mut ph = rng.unit();
    let mut f_breath = Filter::new(Pass::Band, 3.2, sr);
    for i in 0..n {
        let t = i as f32 / sr;
        let a = if t < attack {
            0.5 - 0.5 * (PI * t / attack).cos()
        } else if t > dur_s {
            0.5 + 0.5 * (PI * ((t - dur_s) / release).min(1.0)).cos()
        } else {
            1.0
        };
        let vib_in = ((t - 0.22) / 0.55).clamp(0.0, 1.0);
        // Subtle pitch scoop into the note like a real wooden flute breath.
        let scoop = 1.0 - 0.014 * (-t / 0.09).exp();
        let hz = f0 * scoop * (1.0 + 0.0055 * vib_in * (TAU * vib_hz * t).sin());
        ph = (ph + hz / sr).fract();
        let tone = (TAU * ph).sin() + 0.16 * (TAU * 2.0 * ph).sin() + 0.04 * (TAU * 3.0 * ph).sin();
        let air = f_breath.tick(rng.noise(), (f0 * 2.2).clamp(900.0, 3800.0)) * (0.14 + 0.12 * (-t / 0.18).exp());
        b.add(at + i, (tone * 0.78 + air) * a * vel * 0.19, pan);
    }
}

/// Eerie bowed-glass / crystal harmonic shimmer (underground & moonlit night).
fn add_bowed_glass(b: &mut Buf, start_s: f32, midi: f32, dur_s: f32, vel: f32, pan: f32, sr: f32, rng: &mut Rng) {
    let f0 = midi_hz(midi);
    let at = frames(start_s.max(0.0), sr);
    let n = frames(dur_s + 1.4, sr);
    let p1 = rng.unit() * TAU;
    let p2 = rng.unit() * TAU;
    let beat_hz = rng.range(0.35, 0.75);
    for i in 0..n {
        let t = i as f32 / sr;
        let u = (t / (dur_s + 1.4)).clamp(0.0, 1.0);
        let a = (PI * u).sin().powf(1.6);
        let shimmer = 0.78 + 0.22 * (TAU * beat_hz * t).sin();
        let s = (TAU * f0 * t + p1).sin() * 0.65
            + (TAU * (f0 * 1.0028) * t + p2).sin() * 0.35
            + (TAU * (f0 * 2.756) * t).sin() * 0.08 * a;
        b.add(at + i, s * a * shimmer * vel * 0.11, pan);
    }
}

/// Distant dampened stone / frame-drum cavern pulse for deep underground tension.
fn add_cavern_pulse(b: &mut Buf, start_s: f32, hz: f32, vel: f32, pan: f32, sr: f32, rng: &mut Rng) {
    let at = frames(start_s.max(0.0), sr);
    let n = frames(0.95, sr);
    let mut ph = 0.0f32;
    let mut f_lp = Filter::new(Pass::Low, 0.8, sr);
    for i in 0..n {
        let t = i as f32 / sr;
        let f = hz * (1.0 + 0.65 * (-t / 0.035).exp());
        ph += TAU * f / sr;
        let skin = ph.sin() * env(t, 0.008, 0.42);
        let air = f_lp.tick(rng.noise(), 130.0) * env(t, 0.004, 0.18) * 0.35;
        b.add(at + i, (skin + air) * vel * 0.28, pan);
    }
}

/// Render a composed dark-fantasy acoustic/chamber piece (`day`, `night`, `cave`)
/// into a seamless `loops`-second stereo buffer.
fn score(mood: &str, brightness: f32, loops: f32, sr: f32, rng: &mut Rng) -> Buf {
    let secs = if loops > 0.0 { loops } else { 64.0 };
    // Extra tail folded seamlessly over the start (like `Pads`) so reverb and
    // final cadence notes carry cleanly across the loop boundary.
    let tail = 4.0;
    let mut b = Buf::zeros(frames(secs + tail, sr));

    match mood {
        "day" => {
            // "Ashen Meadow": D Dorian / Minor bittersweet 3/4 waltz (24 bars = 72 beats).
            let beat = secs / 72.0;
            let bar_s = beat * 3.0;
            // (root bass, arp triad/9th, cello sustain note)
            let chords: [(f32, [f32; 4], f32); 24] = [
                // Section A: intimate dawn over ancient ruins
                (38.0, [50.0, 57.0, 64.0, 65.0], 50.0), // Dm9
                (38.0, [50.0, 57.0, 62.0, 65.0], 50.0), // Dm
                (34.0, [46.0, 53.0, 57.0, 62.0], 46.0), // Bbmaj7
                (34.0, [46.0, 53.0, 62.0, 65.0], 46.0), // Bbmaj7
                (36.0, [48.0, 55.0, 62.0, 64.0], 48.0), // C6/9
                (36.0, [48.0, 55.0, 60.0, 64.0], 48.0), // C
                (33.0, [45.0, 52.0, 57.0, 62.0], 45.0), // Asus4
                (33.0, [45.0, 52.0, 57.0, 61.0], 45.0), // A (dark-fantasy leading tone C#)
                // Section A': warm cello enters, melody rises
                (38.0, [50.0, 57.0, 64.0, 65.0], 50.0), // Dm9
                (38.0, [50.0, 57.0, 65.0, 69.0], 53.0), // Dm/F
                (34.0, [46.0, 53.0, 57.0, 62.0], 46.0), // Bbmaj7
                (34.0, [46.0, 53.0, 60.0, 62.0], 50.0), // Bbmaj9
                (41.0, [53.0, 60.0, 64.0, 69.0], 53.0), // Fmaj7 (sunlight breaking through)
                (40.0, [48.0, 55.0, 60.0, 64.0], 52.0), // C/E
                (33.0, [45.0, 52.0, 60.0, 64.0], 45.0), // Am7
                (33.0, [45.0, 52.0, 57.0, 62.0], 45.0), // Asus4
                // Section B: "Distant Horizon" — breathy flute joins, poignant descent home
                (43.0, [55.0, 58.0, 62.0, 65.0], 43.0), // Gm7
                (43.0, [55.0, 62.0, 65.0, 69.0], 46.0), // Gm9
                (41.0, [50.0, 57.0, 62.0, 65.0], 41.0), // Dm/F
                (41.0, [53.0, 57.0, 60.0, 64.0], 45.0), // Fmaj7
                (34.0, [46.0, 53.0, 62.0, 65.0], 46.0), // Bbmaj7
                (36.0, [48.0, 55.0, 62.0, 64.0], 48.0), // C(add9)
                (33.0, [45.0, 52.0, 57.0, 60.0], 45.0), // Am
                (38.0, [50.0, 57.0, 62.0, 64.0], 38.0), // Dm(add9) — quiet open cadence
            ];

            for (bar, &(bass, arp, cello)) in chords.iter().enumerate() {
                let t0 = bar as f32 * bar_s;
                // Gentle waltz piano accompaniment: warm bass on beat 1, rolling upper notes on 1.5, 2, 2.5.
                let dyn_k = match bar {
                    0..=3 => 0.72,
                    4..=7 => 0.80,
                    8..=15 => 0.90,
                    16..=21 => 0.96,
                    _ => 0.70,
                };
                add_felt_piano(&mut b, t0, bass, bar_s * 1.15, 0.72 * dyn_k, brightness * 0.85, sr, rng);
                add_felt_piano(&mut b, t0 + beat * 0.5, arp[0], beat * 2.2, 0.44 * dyn_k, brightness * 0.85, sr, rng);
                add_felt_piano(&mut b, t0 + beat * 1.0, arp[1], beat * 1.9, 0.50 * dyn_k, brightness * 0.9, sr, rng);
                add_felt_piano(&mut b, t0 + beat * 1.5, arp[2], beat * 1.6, 0.42 * dyn_k, brightness * 0.9, sr, rng);
                if bar % 2 == 0 || bar >= 8 {
                    add_felt_piano(&mut b, t0 + beat * 2.0, arp[3], beat * 1.4, 0.46 * dyn_k, brightness * 0.95, sr, rng);
                }

                // Warm bowed cello swells enter gently at bar 4 and carry through to the cadence.
                if bar >= 4 && bar % 2 == 0 {
                    let c_vel = if bar >= 16 { 0.62 } else if bar >= 8 { 0.52 } else { 0.36 };
                    add_bowed_string(&mut b, t0 + 0.05, cello, bar_s * 1.92, c_vel, -0.28, brightness * 0.85, sr, rng);
                    if bar >= 8 && bar < 22 {
                        // Upper viola harmony fifth/third breathing on the right side.
                        add_bowed_string(&mut b, t0 + beat * 0.5, arp[2], bar_s * 1.65, c_vel * 0.45, 0.32, brightness * 0.75, sr, rng);
                    }
                }

                // Delicate medieval harp harmonics in A' and B.
                if bar >= 8 && bar < 22 && bar % 2 == 1 {
                    add_harp_pluck(&mut b, t0 + beat * 0.0, arp[1] + 12.0, 0.36, 0.42, sr, rng);
                    add_harp_pluck(&mut b, t0 + beat * 1.5, arp[3] + 12.0, 0.28, -0.38, sr, rng);
                }
            }

            // Lyrical felt-piano melody (beat index, midi note, duration in beats, velocity).
            // Designed with real phrasing & breathing space (like Hollow Knight / Limgrave).
            let melody: &[(f32, f32, f32, f32)] = &[
                // Phrase 1 (bars 0-3): wistful signature motif
                (2.0, 69.0, 2.0, 0.72), // A4
                (4.0, 65.0, 1.5, 0.66), // F4
                (5.5, 64.0, 1.5, 0.62), // E4
                (6.0, 62.0, 3.0, 0.74), // D4 (on Bbmaj7!)
                (9.5, 64.0, 1.0, 0.58), // E4
                (10.5, 65.0, 1.5, 0.68), // F4
                // Phrase 2 (bars 4-7): gentle lift & dark-fantasy C# resolution
                (12.0, 67.0, 2.0, 0.74), // G4
                (14.0, 64.0, 1.5, 0.64), // E4
                (15.5, 62.0, 2.0, 0.60), // D4
                (18.0, 64.0, 2.5, 0.66), // E4 (over Asus4)
                (21.0, 61.0, 2.5, 0.58), // C#4 (bittersweet pull back to D)
                // Phrase 3 (bars 8-15): yearning upper climb
                (24.0, 69.0, 2.0, 0.78), // A4
                (26.0, 72.0, 1.5, 0.76), // C5
                (27.5, 70.0, 1.5, 0.72), // Bb4
                (29.0, 69.0, 1.5, 0.70), // A4
                (30.0, 65.0, 2.5, 0.74), // F4
                (33.0, 62.0, 1.5, 0.64), // D4
                (34.5, 64.0, 1.5, 0.68), // E4
                (36.0, 69.0, 2.5, 0.80), // A4 (warm Fmaj7 peak)
                (38.5, 67.0, 1.5, 0.72), // G4
                (40.0, 65.0, 2.0, 0.68), // F4
                (42.0, 64.0, 2.5, 0.64), // E4
                (45.0, 62.0, 2.5, 0.58), // D4
                // Phrase 4 (bars 16-23): spacious twilight reflection
                (54.0, 69.0, 2.5, 0.66), // A4
                (57.0, 65.0, 2.5, 0.62), // F4
                (60.0, 64.0, 2.0, 0.64), // E4
                (62.0, 65.0, 1.5, 0.62), // F4
                (63.5, 67.0, 2.0, 0.66), // G4
                (66.0, 64.0, 2.5, 0.58), // E4
                (69.0, 62.0, 3.0, 0.64), // D4 (home)
            ];
            for &(bt, m, dur, vel) in melody {
                add_felt_piano(&mut b, bt * beat, m, dur * beat, vel, brightness * 1.05, sr, rng);
            }

            // Breathy wooden flute sings the B-section horizon line (bars 16-21).
            let flute: &[(f32, f32, f32, f32)] = &[
                (48.5, 70.0, 2.8, 0.56), // Bb4
                (51.5, 69.0, 1.5, 0.50), // A4
                (53.0, 67.0, 2.0, 0.48), // G4
                (55.5, 69.0, 2.8, 0.56), // A4
                (58.5, 65.0, 2.2, 0.48), // F4
                (61.0, 64.0, 2.5, 0.46), // E4
                (64.0, 62.0, 3.2, 0.42), // D4
            ];
            for &(bt, m, dur, vel) in flute {
                add_hollow_flute(&mut b, bt * beat, m, dur * beat, vel, 0.24, sr, rng);
            }
        }
        "night" => {
            // "Moonlit Courtyard": A Aeolian with Phrygian shadow, slow 4/4 nocturne (16 bars = 64 beats).
            let beat = secs / 64.0;
            let bar_s = beat * 4.0;
            // (cello bass, upper cello harmony, harp chord)
            let bars: [(f32, f32, [f32; 3]); 16] = [
                (33.0, 48.0, [52.0, 57.0, 64.0]), // Am9
                (29.0, 45.0, [52.0, 57.0, 60.0]), // Fmaj7
                (38.0, 50.0, [53.0, 57.0, 64.0]), // Dm9
                (40.0, 47.0, [52.0, 57.0, 59.0]), // Esus4
                (33.0, 52.0, [55.0, 59.0, 64.0]), // Am9
                (35.0, 50.0, [55.0, 59.0, 62.0]), // G/B
                (29.0, 48.0, [53.0, 59.0, 64.0]), // Fmaj7(#11)
                (40.0, 47.0, [52.0, 55.0, 59.0]), // Em7
                // Phrygian haunted shadow (Bb over A!)
                (33.0, 46.0, [53.0, 58.0, 62.0]), // Bb/A (eerie gothic tension)
                (33.0, 48.0, [52.0, 57.0, 60.0]), // Am
                (38.0, 50.0, [53.0, 57.0, 62.0]), // Dm
                (40.0, 46.0, [52.0, 56.0, 59.0]), // E(b9)
                (29.0, 45.0, [52.0, 57.0, 60.0]), // Fmaj7
                (38.0, 48.0, [53.0, 57.0, 60.0]), // Dm7
                (40.0, 47.0, [52.0, 57.0, 59.0]), // Esus4
                (33.0, 45.0, [52.0, 57.0, 64.0]), // Am(add9)
            ];

            for (bar, &(bass, hi, harp)) in bars.iter().enumerate() {
                let t0 = bar as f32 * bar_s;
                add_bowed_string(&mut b, t0, bass, bar_s * 1.08, 0.56, -0.25, brightness * 0.7, sr, rng);
                if bar >= 2 {
                    add_bowed_string(&mut b, t0 + beat * 0.4, hi, bar_s * 0.95, 0.36, 0.28, brightness * 0.65, sr, rng);
                }
                // Sparse moonlit harp arpeggio every second bar (or throughout middle section).
                if bar % 2 == 0 || (bar >= 8 && bar < 14) {
                    add_harp_pluck(&mut b, t0 + beat * 0.25, harp[0], 0.38, -0.35, sr, rng);
                    add_harp_pluck(&mut b, t0 + beat * 1.5, harp[1], 0.34, 0.15, sr, rng);
                    add_harp_pluck(&mut b, t0 + beat * 2.75, harp[2], 0.32, 0.42, sr, rng);
                }
                // Ghostly bowed-glass overtone during the Phrygian courtyard shadow.
                if bar == 8 || bar == 11 {
                    add_bowed_glass(&mut b, t0 + beat * 0.5, if bar == 8 { 82.0 } else { 76.0 }, bar_s * 1.4, 0.44, 0.45, sr, rng);
                }
            }

            // Sparse crystalline high felt-piano droplets hanging in midnight air.
            let drops: &[(f32, f32, f32, f32)] = &[
                (1.0, 76.0, 2.8, 0.60),  // E5
                (5.0, 72.0, 2.8, 0.56),  // C5
                (9.0, 74.0, 2.2, 0.54),  // D5
                (11.5, 72.0, 1.8, 0.48), // C5
                (13.0, 71.0, 3.2, 0.56), // B4
                (17.5, 69.0, 2.8, 0.58), // A4
                (21.0, 71.0, 2.4, 0.52), // B4
                (25.0, 76.0, 2.6, 0.58), // E5
                (27.5, 74.0, 2.0, 0.50), // D5
                (29.5, 71.0, 3.0, 0.52), // B4
                // Haunted Phrygian descent
                (33.0, 77.0, 2.6, 0.62), // F5
                (36.5, 76.0, 2.4, 0.58), // E5
                (40.5, 74.0, 2.2, 0.56), // D5
                (42.5, 72.0, 1.8, 0.50), // C5
                (45.0, 71.0, 3.2, 0.56), // B4
                (50.0, 72.0, 2.8, 0.52), // C5
                (54.0, 69.0, 2.8, 0.50), // A4
                (58.0, 71.0, 2.4, 0.46), // B4
                (61.0, 69.0, 3.2, 0.48), // A4
            ];
            for &(bt, m, dur, vel) in drops {
                add_felt_piano(&mut b, bt * beat, m, dur * beat, vel, brightness * 0.92, sr, rng);
            }

            // Distant mourning flute sigh in bars 8-13.
            let flute: &[(f32, f32, f32, f32)] = &[
                (34.0, 69.0, 3.0, 0.42), // A4
                (37.5, 70.0, 2.2, 0.46), // Bb4 (haunting half-step!)
                (40.0, 69.0, 3.2, 0.42), // A4
                (44.5, 64.0, 3.5, 0.38), // E4
                (49.5, 65.0, 2.8, 0.40), // F4
                (53.0, 64.0, 3.2, 0.36), // E4
            ];
            for &(bt, m, dur, vel) in flute {
                add_hollow_flute(&mut b, bt * beat, m, dur * beat, vel, -0.30, sr, rng);
            }
        }
        _ => {
            // "Beneath the Stone" (cave/underground): vast D Phrygian subterranean dread (16 bars = 64 beats).
            let beat = secs / 64.0;
            let bar_s = beat * 4.0;
            // Deep contrabass open fifths & unsettling Phrygian Eb tension.
            let drones: [(f32, f32, f32); 8] = [
                (26.0, 33.0, 50.0), // D1 + A1 + D3
                (27.0, 34.0, 51.0), // Eb1 + Bb1 + Eb3 (dark subterranean shift)
                (26.0, 33.0, 53.0), // D1 + A1 + F3
                (24.0, 31.0, 48.0), // C1 + G1 + C3
                (22.0, 29.0, 46.0), // Bb0 + F1 + Bb2
                (27.0, 33.0, 50.0), // Eb1 + A1 (tritone shadow!)
                (21.0, 28.0, 45.0), // A0 + E1 + A2
                (26.0, 33.0, 50.0), // D1 + A1 + D3
            ];

            for (idx, &(low, fifth, mid)) in drones.iter().enumerate() {
                let t0 = idx as f32 * bar_s * 2.0;
                add_bowed_string(&mut b, t0, low, bar_s * 2.15, 0.68, -0.18, brightness * 0.55, sr, rng);
                add_bowed_string(&mut b, t0 + beat * 0.5, fifth, bar_s * 2.0, 0.48, 0.22, brightness * 0.55, sr, rng);
                if idx % 2 == 1 {
                    add_bowed_string(&mut b, t0 + beat * 1.2, mid, bar_s * 1.65, 0.30, 0.35, brightness * 0.6, sr, rng);
                }
                // Eerie crystal / bowed-glass resonance in alternating caverns.
                let glass_note = match idx {
                    0 => Some((74.0, -0.45)), // D5
                    1 => Some((75.0, 0.48)),  // Eb5
                    3 => Some((79.0, -0.38)), // G5
                    5 => Some((81.0, 0.42)),  // A5
                    6 => Some((76.0, -0.42)), // E5
                    _ => None,
                };
                if let Some((gm, gpan)) = glass_note {
                    add_bowed_glass(&mut b, t0 + beat * 1.5, gm, bar_s * 1.6, 0.52, gpan, sr, rng);
                }
                // Distant dampened subterranean heartbeat pulse in the deeper half.
                if (2..=6).contains(&idx) {
                    add_cavern_pulse(&mut b, t0 + beat * 0.0, 48.0, 0.52, -0.1, sr, rng);
                    add_cavern_pulse(&mut b, t0 + beat * 1.25, 42.0, 0.34, 0.12, sr, rng);
                }
            }

            // Lonely echoing cold piano tolls (massive space between notes — eerie & iconic).
            let tolls: &[(f32, f32, f32, f32)] = &[
                (2.0, 74.0, 3.6, 0.58),  // D5
                (6.5, 69.0, 3.2, 0.48),  // A4
                (11.0, 75.0, 3.8, 0.56), // Eb5 (chilling Phrygian half-step)
                (14.5, 74.0, 3.4, 0.52), // D5
                (21.0, 77.0, 3.4, 0.52), // F5
                (24.0, 74.0, 3.0, 0.46), // D5
                (28.5, 72.0, 3.6, 0.50), // C5
                (35.0, 70.0, 3.5, 0.52), // Bb4
                (39.0, 69.0, 3.0, 0.48), // A4
                (44.0, 75.0, 3.8, 0.58), // Eb5 (over tritone bass!)
                (47.0, 74.0, 3.4, 0.50), // D5
                (52.0, 69.0, 3.8, 0.48), // A4
                (56.5, 64.0, 3.4, 0.44), // E4
                (60.0, 62.0, 4.0, 0.50), // D4
            ];
            for &(bt, m, dur, vel) in tolls {
                add_felt_piano(&mut b, bt * beat, m, dur * beat, vel, brightness * 0.88, sr, rng);
            }

            // Single haunting ghostly breath-flute echo deep in the cave.
            add_hollow_flute(&mut b, 20.5 * beat, 65.0, 4.2 * beat, 0.34, 0.36, sr, rng);
            add_hollow_flute(&mut b, 25.0 * beat, 64.0, 3.8 * beat, 0.30, 0.32, sr, rng);
            add_hollow_flute(&mut b, 45.0 * beat, 63.0, 4.0 * beat, 0.34, -0.34, sr, rng);
            add_hollow_flute(&mut b, 49.5 * beat, 62.0, 4.5 * beat, 0.30, -0.28, sr, rng);
        }
    }

    // Fold the reverb/sustain tail over the start for a seamless loop.
    looped(b, secs, sr)
}

// ---- combat, archery, creature, UI & environmental immersion synths ----

/// Sekiro / Hollow Knight ringing steel parry clash: sharp blade-edge bite,
/// shimmering twin steel harmonics, hot spark sizzle, and crisp hilt thump.
fn parry_clash(pitch: f32, length: f32, sr: f32, rng: &mut Rng) -> Buf {
    let n = frames(length.max(0.24), sr);
    let mut b = Buf::zeros(n);
    let base = pitch * rng.range(0.94, 1.07);
    let partials = [
        (1.0f32, 0.55f32, 0.30f32, -0.25f32),
        (1.007, 0.42, 0.28, 0.25),
        (1.58, 0.36, 0.22, -0.18),
        (2.39, 0.28, 0.16, 0.30),
        (3.17, 0.20, 0.11, -0.35),
        (4.42, 0.14, 0.06, 0.15),
    ];
    let mut f_bite = Filter::new(Pass::Band, 2.2, sr);
    let mut f_spark = Filter::new(Pass::High, 0.8, sr);
    let mut thump_ph = 0.0f32;
    for i in 0..n {
        let t = i as f32 / sr;
        // Frame-0 blade impact bite + hilt punch.
        let bite = f_bite.tick(rng.noise(), 3400.0 * (-t / 0.015).exp() + 1400.0) * env(t, 0.0002, 0.018) * 1.4;
        thump_ph += TAU * (110.0 + 180.0 * (-t / 0.008).exp()) / sr;
        let hilt = thump_ph.sin() * env(t, 0.0005, 0.032) * 0.42;
        b.add(i, ((bite + hilt) * 1.2).tanh() * 0.65, 0.0);

        // Shimmering twin-blade metallic ring.
        for &(r, amp, dec, pan) in &partials {
            let hz = base * r * (1.0 + 0.03 * (-t / 0.007).exp());
            let s = (TAU * hz * t).sin() * env(t, 0.0004, (dec * length / 0.36).max(0.03)) * amp;
            b.add(i, s * 0.42, pan);
        }

        // Brief hot spark sizzle right after impact (3..55 ms).
        if t < 0.08 && rng.unit() < 0.08 {
            let sp = f_spark.tick(rng.noise(), 5200.0) * env(t, 0.001, 0.045) * 0.65;
            b.add(i, sp, rng.range(-0.65, 0.65));
        }
    }
    b
}

/// Tactile wooden bow & arrow foley: draw tension creak, subtle leather/nock
/// ready tick, snappy bowstring twang + arrow zip, and surface-specific arrow hits.
fn bow_foley(stage: &str, length: f32, sr: f32, rng: &mut Rng) -> Buf {
    let n = frames(length.max(0.06), sr);
    let mut b = Buf::zeros(n);
    match stage {
        "draw" => {
            // Strained yew-wood limb creak + taut bowstring fiber stretch.
            let mut f_wood = Filter::new(Pass::Band, 5.0, sr);
            let mut f_fiber = Filter::new(Pass::Band, 3.2, sr);
            let mut slip_ph = rng.unit();
            let mut slip = 0.0f32;
            let w_hz = rng.range(380.0, 520.0);
            for i in 0..n {
                let t = i as f32 / sr;
                let u = (t / length.max(0.05)).clamp(0.0, 1.0);
                let rate = 34.0 + 28.0 * u;
                slip_ph += rate / sr;
                if slip_ph >= 1.0 {
                    slip_ph -= 1.0;
                    slip = rng.range(0.55, 1.0);
                }
                slip *= (-1.0 / (0.0032 * sr)).exp();
                let e = (u * 3.5).min(1.0) * ((1.0 - u) * 2.5).min(1.0);
                let wood = f_wood.tick(slip * (0.7 + 0.3 * rng.noise()), w_hz * (1.0 + 0.18 * u)) * 0.65;
                let hemp = f_fiber.tick(rng.noise(), 1450.0 + 950.0 * u) * 0.28;
                b.add(i, (wood + hemp) * e * 0.72, rng.noise() * 0.08);
            }
        }
        "ready" => {
            // Tactile leather-nock settle click + faint wooden tension glint (no arcade beep).
            let mut f_click = Filter::new(Pass::Band, 4.5, sr);
            let mut f_wood = Filter::new(Pass::Band, 6.0, sr);
            let hz = rng.range(1150.0, 1450.0);
            for i in 0..n {
                let t = i as f32 / sr;
                let click = f_click.tick(rng.noise(), 2400.0) * env(t, 0.0003, 0.011) * 0.85;
                let wood = (TAU * hz * t).sin() * env(t, 0.0005, 0.024) * 0.35
                    + f_wood.tick(rng.noise(), 620.0) * env(t, 0.001, 0.022) * 0.45;
                b.add(i, (click + wood) * 0.82, 0.0);
            }
        }
        "release" => {
            // Snappy bowstring twang + wood limb kick + feathered arrow air zip.
            let mut ph = 0.0f32;
            let mut f_zip = Filter::new(Pass::Band, 2.2, sr);
            let mut f_slap = Filter::new(Pass::Band, 1.8, sr);
            let twang0 = rng.range(165.0, 205.0);
            let twang1 = rng.range(92.0, 114.0);
            for i in 0..n {
                let t = i as f32 / sr;
                let f = twang1 + (twang0 - twang1) * (-t / 0.018).exp();
                ph += TAU * f / sr;
                // Plucked string twang (rich damped harmonics).
                let twang = (ph.sin() + 0.55 * (2.0 * ph).sin() + 0.28 * (3.0 * ph).sin() * (-t / 0.03).exp()) * env(t, 0.0004, 0.072) * 0.62;
                let slap = f_slap.tick(rng.noise(), 1350.0) * env(t, 0.0002, 0.010) * 0.95;
                // Fast feathered zip sweeping down through the air.
                let zip_hz = 4600.0 * (-t / 0.045).exp() + 950.0;
                let zip = f_zip.tick(rng.noise(), zip_hz) * env(t, 0.003, 0.068) * 0.85;
                b.add(i, ((twang + slap + zip) * 1.15).tanh() * 0.85, 0.0);
            }
        }
        "arrow_wood" => {
            // Solid resonant *thunk!* + brief vibrating arrow shaft hum.
            let mut ph = 0.0f32;
            let mut f_knock = Filter::new(Pass::Band, 3.0, sr);
            let wood_hz = rng.range(195.0, 260.0);
            let shaft_hz = rng.range(98.0, 128.0);
            for i in 0..n {
                let t = i as f32 / sr;
                ph += TAU * (wood_hz * (1.0 + 0.45 * (-t / 0.008).exp())) / sr;
                let thunk = ph.sin() * env(t, 0.0005, 0.036) * 0.72;
                let bite = f_knock.tick(rng.noise(), 1150.0) * env(t, 0.0003, 0.014) * 0.85;
                let shaft = (TAU * shaft_hz * t).sin() * env(t, 0.004, 0.095) * 0.28;
                b.add(i, (thunk + bite + shaft) * 0.88, 0.0);
            }
        }
        "arrow_dirt" => {
            // Dull earthy thud + brief grit scatter.
            let mut f_thud = Filter::new(Pass::Low, 0.9, sr);
            let mut f_grit = Filter::new(Pass::Band, 1.5, sr);
            for i in 0..n {
                let t = i as f32 / sr;
                let thud = f_thud.tick(rng.noise(), 420.0 * (-t / 0.025).exp() + 110.0) * env(t, 0.0008, 0.042) * 1.1;
                let sub = (TAU * 95.0 * t).sin() * env(t, 0.001, 0.028) * 0.42;
                let grit = f_grit.tick(rng.noise(), 1600.0) * env(t, 0.002, 0.05) * 0.25;
                b.add(i, (thud + sub + grit) * 0.82, 0.0);
            }
        }
        _ => {
            // "arrow_stone": crisp spark ricochet *tink-zip!*
            let p0 = rng.range(2600.0, 3800.0);
            let p1 = p0 * rng.range(1.38, 1.62);
            let mut f_spark = Filter::new(Pass::Band, 3.2, sr);
            for i in 0..n {
                let t = i as f32 / sr;
                let tink = ((TAU * p0 * t).sin() * 0.55 + (TAU * p1 * t).sin() * 0.35) * env(t, 0.0002, 0.038);
                let scrape = f_spark.tick(rng.noise(), 4200.0 * (-t / 0.02).exp() + 1400.0) * env(t, 0.0003, 0.028) * 0.75;
                b.add(i, (tink + scrape) * 0.85, rng.range(-0.2, 0.2));
            }
        }
    }
    b
}

/// The swing already played. Start with the bite immediately, with a short
/// falling punch behind it that still carries on small speakers.
fn strike(material: Strike, sr: f32, rng: &mut Rng) -> Buf {
    use Strike::*;
    // Resonance, weight, edge, wet flutter and density of the tear.
    let (chop, weight, edge, wet, tear) = match material {
        Bone | ArmoredBone => (570.0, 116.0, 0.61, 0.0, 0.0),
        Steel => (410.0, 98.0, 0.48, 0.0, 0.0),
        Shell => (1020.0, 134.0, 0.74, 0.26, 160.0),
        Wood => (455.0, 118.0, 0.42, 0.0, 0.0),
        Flesh => (660.0, 105.0, 0.54, 0.95, 350.0),
        Ooze => (385.0, 96.0, 0.35, 1.42, 440.0),
        Spirit => (830.0, 140.0, 0.40, 0.0, 0.0),
    };
    let parts = SlashParts {
        chop, weight, edge, wet, tear, slice: 0.22, soft: 0.0014,
        length: 0.18, muffle: 6900.0,
    };
    let mut b = Buf::mono(slash(&parts, sr, rng));

    // Leave space for the hard surfaces to ring over the low punch.
    b.scale(match material {
        Flesh | Ooze => 0.88,
        Spirit => 0.64,
        Shell => 0.68,
        _ => 0.56,
    });
    if material != Spirit {
        for (i, v) in thud(weight, 0.56, 0.2, 0.115, 850.0, sr, rng).into_iter().enumerate() {
            b.add(i, v * 0.50, 0.0);
        }
    }

    // A hollow first knock and a few splinters catching up with it.
    // Bones knock twice in the low mids before the loose joints chatter.
    if matches!(material, Bone | ArmoredBone | Shell | Wood) {
        let (root, count) = match material {
            Shell => (1120.0, 7),
            Wood => (340.0, 3),
            _ => (510.0, 5),
        };
        let root = root * rng.range(0.90, 1.10);
        let mut delay = rng.range(0.001, 0.003);
        for k in 0..count {
            let at = frames(delay, sr);
            let hz = root * if k == 0 { 1.0 } else { rng.range(1.25, 2.35) };
            let decay = if k == 0 { 0.064 } else { rng.range(0.019, 0.045) };
            let amp = if k == 0 { 0.78 } else { 0.80 / (k as f32).sqrt() };
            let pan = rng.range(-0.18, 0.18);
            let mut grit = Filter::new(Pass::Band, 2.2, sr);
            for i in 0..frames(decay, sr) {
                let t = i as f32 / sr;
                let phase = TAU * hz * t;
                let knock = phase.sin() + 0.48 * (2.31 * phase).sin();
                let split = grit.tick(rng.noise(), hz * 2.6) * env(t, 0.0002, 0.008);
                b.add(at + i, amp * (knock * env(t, 0.0004, decay) + 2.8 * split), pan);
            }
            delay += if material == Shell { rng.range(0.003, 0.008) } else { rng.range(0.012, 0.026) };
        }
    }
    if matches!(material, Bone | ArmoredBone) {
        // Two loose joints answer the fracture. Use the same timbre as
        // the idle rattle, baked into the hit independently of its cooldown.
        let at = frames(rng.range(0.060, 0.085), sr);
        let loose = bones(2, 0.14, sr, rng);
        for (channel, joints) in [(&mut b.l, loose.l), (&mut b.r, loose.r)] {
            for (v, clack) in channel[at..].iter_mut().zip(joints) {
                *v += 0.88 * clack;
            }
        }
    }
    if matches!(material, Steel | ArmoredBone) {
        // A short dent, leaving the long bright ring for parries and criticals.
        let (hz, ring, gain) = if material == Steel { (770.0, 0.21, 1.0) } else { (1130.0, 0.17, 0.9) };
        for (i, v) in clang(hz, ring, 0.24, 0.4, 7000.0, sr, rng).into_iter().enumerate() {
            b.add(i, v * gain, 0.0);
        }
    }
    if material == Ooze {
        // Pockets popping at different depths as the weapon comes free.
        for k in 0..6 {
            let at = frames(0.012 + k as f32 * rng.range(0.013, 0.023), sr);
            let hz = rng.range(230.0, 680.0);
            let pan = rng.range(-0.35, 0.35);
            for i in 0..frames(0.038, sr) {
                let t = i as f32 / sr;
                let pop = (TAU * hz * t * (1.0 + 18.0 * t)).sin() * env(t, 0.001, 0.038);
                b.add(at + i, 0.38 * pop, pan);
            }
        }
    } else if material == Spirit {
        // Air rushing back into the cut.
        for (i, v) in whoosh(2800.0, 360.0, 0.20, 5.0, sr, rng).into_iter().enumerate() {
            b.add(i, 0.135 * v, 0.0);
        }
    }
    for v in b.l.iter_mut().chain(&mut b.r) {
        *v = (0.95 * *v).tanh();
    }
    b
}

/// Dry hollow clattering skeleton bones (ambient rattle or full collapse tumble).
fn bones(pieces: u32, length: f32, sr: f32, rng: &mut Rng) -> Buf {
    let n = frames(length.max(0.10), sr);
    let mut b = Buf::zeros(n);
    let count = pieces.clamp(1, 14) as usize;
    for k in 0..count {
        let delay = if count <= 2 {
            k as f32 * rng.range(0.022, 0.048)
        } else if k < 3 {
            rng.range(0.0, 0.035)
        } else {
            rng.range(0.028, (length * 0.72).max(0.08))
        };
        let at = frames(delay, sr);
        let decay = rng.range(0.007, 0.019);
        let dur = frames(decay * 4.0, sr);
        let pan = if count <= 2 { rng.range(-0.22, 0.22) } else { rng.range(-0.72, 0.72) };
        // Hollow dry bone woody-ivory resonance: two tight mid-high formants.
        let f1 = rng.range(780.0, 1480.0);
        let f2 = f1 * rng.range(1.62, 2.25);
        let amp = rng.range(0.45, 0.95) * (1.0 - delay / (length * 1.15).max(0.1)).clamp(0.32, 1.0);
        let mut bp = Filter::new(Pass::Band, 5.2, sr);
        for i in 0..dur {
            let t = i as f32 / sr;
            let e = env(t, 0.0003, decay);
            let knock = (TAU * f1 * t).sin() * 0.52 + (TAU * f2 * t).sin() * 0.34;
            let clack = bp.tick(rng.noise(), f1 * 1.3) * env(t, 0.0002, decay * 0.7) * 1.15;
            b.add(at + i, (knock + clack) * e * amp * 0.75, pan);
        }
    }
    b
}

/// Distinct elemental spell casts so Fire, Frost, Void, Storm, Acid, and Arcane
/// each sound immediately identifiable.
fn spell_cast(element: &str, length: f32, sr: f32, rng: &mut Rng) -> Buf {
    let n = frames(length.max(0.18), sr);
    let mut b = Buf::zeros(n);
    match element {
        "fire" => {
            // Sudden ember ignition *whoomph* + crackling flame sparks.
            let mut f_woosh = Filter::new(Pass::Band, 1.0, sr);
            let mut f_crackle = Filter::new(Pass::Band, 3.0, sr);
            let mut ph = 0.0f32;
            for i in 0..n {
                let t = i as f32 / sr;
                let u = (t / length).clamp(0.0, 1.0);
                let hz = 220.0 + 950.0 * (PI * u.powf(0.65)).sin();
                let flame = f_woosh.tick(rng.noise(), hz) * env(t, 0.012, length * 0.72) * 1.35;
                ph += TAU * (105.0 * (-t / 0.045).exp() + 48.0) / sr;
                let pop = ph.sin() * env(t, 0.002, 0.055) * 0.52;
                let sp = if rng.unit() < 0.025 { f_crackle.tick(rng.noise(), rng.range(2400.0, 5600.0)) * 1.4 } else { 0.0 };
                b.add(i, ((flame + pop + sp) * 1.1).tanh() * 0.8, rng.noise() * 0.15);
            }
        }
        "frost" => {
            // Crisp crystalline ice crack + cold shimmering rush.
            let mut f_wind = Filter::new(Pass::Band, 2.2, sr);
            let f1 = rng.range(2600.0, 3400.0);
            let f2 = f1 * 1.498;
            let f3 = f1 * 2.12;
            for i in 0..n {
                let t = i as f32 / sr;
                let wind = f_wind.tick(rng.noise(), 4400.0 * (-t / 0.08).exp() + 1200.0) * env(t, 0.005, length * 0.75) * 0.95;
                let crystal = ((TAU * f1 * t).sin() * 0.45 + (TAU * f2 * t).sin() * 0.35 + (TAU * f3 * t).sin() * 0.22) * env(t, 0.001, 0.11);
                b.add(i, (wind + crystal * 0.65) * 0.8, 0.0);
            }
            // Tiny stereo ice-shard crackles.
            for k in 0..4 {
                let at = frames(rng.range(0.005, length * 0.45), sr);
                let hz = rng.range(3600.0, 6200.0);
                let pan = if k % 2 == 0 { -0.55 } else { 0.55 };
                for i in 0..frames(0.032, sr) {
                    let t = i as f32 / sr;
                    b.add(at + i, (TAU * hz * t).sin() * env(t, 0.0003, 0.015) * 0.32, pan);
                }
            }
        }
        "void" => {
            // Dark reverse-swell gravity warp + unsettling sub-pitch bend.
            let mut ph1 = 0.0f32;
            let mut ph2 = 0.0f32;
            let mut f_air = Filter::new(Pass::Band, 3.8, sr);
            for i in 0..n {
                let t = i as f32 / sr;
                let u = (t / length).clamp(0.0, 1.0);
                // Swells inward then snaps down into deep void!
                let f = if u < 0.38 { 95.0 + 185.0 * (u / 0.38).powi(2) } else { 280.0 * (-(u - 0.38) * 3.8).exp() + 44.0 };
                ph1 += TAU * f / sr;
                ph2 += TAU * (f * 1.498) / sr;
                let e = (u / 0.32).min(1.0) * (1.0 - u).max(0.0).powf(0.8);
                let tone = (ph1.sin() * 0.7 + ph2.sin() * 0.3) * e;
                let swirl = f_air.tick(rng.noise(), 420.0 + 1400.0 * (1.0 - u)) * e * 0.75;
                b.add(i, (tone + swirl * 0.45) * 0.85, (TAU * u * 1.5).sin() * 0.35);
            }
        }
        "storm" => {
            // Snappy electric arc crack + ozone fizz.
            let mut f_arc = Filter::new(Pass::Band, 1.6, sr);
            let mut ph = 0.0f32;
            let mut hz = 320.0f32;
            let mut hold = 0usize;
            for i in 0..n {
                let t = i as f32 / sr;
                if hold == 0 {
                    hz = rng.range(180.0, 920.0);
                    hold = frames(rng.range(0.004, 0.011), sr);
                }
                hold -= 1;
                ph = (ph + hz / sr).fract();
                let z = (ph * 2.0 - 1.0) * 0.55 + rng.noise() * 0.65;
                let snap = f_arc.tick(z, 3200.0 * (-t / 0.04).exp() + 900.0) * env(t, 0.0003, length * 0.65) * 1.3;
                b.add(i, snap.tanh() * 0.82, rng.range(-0.3, 0.3));
            }
        }
        "acid" => {
            // Wet bubbling chemical hiss-spit.
            let mut f_hiss = Filter::new(Pass::Band, 2.0, sr);
            for i in 0..n {
                let t = i as f32 / sr;
                let h = f_hiss.tick(rng.noise(), 2400.0 * (-t / 0.06).exp() + 900.0) * env(t, 0.002, length * 0.7) * 1.1;
                b.add(i, h * 0.75, 0.0);
            }
            for _ in 0..5 {
                let at = frames(rng.range(0.01, length * 0.6), sr);
                let f0 = rng.range(480.0, 1100.0);
                let mut ph = 0.0f32;
                for i in 0..frames(0.025, sr) {
                    let t = i as f32 / sr;
                    ph += TAU * f0 * (1.0 + 0.9 * (t / 0.02)) / sr;
                    b.add(at + i, ph.sin() * env(t, 0.001, 0.016) * 0.35, rng.range(-0.4, 0.4));
                }
            }
        }
        "beam_radiant" => {
            // Seamless crossfading Hann-windowed grain for the Radiant Staff's
            // Vaporiser cutting beam: warm saturated plasma-light hum + sizzling
            // incandescent white-heat sear.
            let mut f_sizzle = Filter::new(Pass::Band, 1.5, sr);
            let mut f_body = Filter::new(Pass::Low, 1.1, sr);
            let f0 = rng.range(112.0, 120.0);
            let mut ph1 = rng.unit() * TAU;
            let mut ph2 = rng.unit() * TAU;
            let mut ph3 = rng.unit() * TAU;
            let mut ph_flut = rng.unit() * TAU;
            for i in 0..n {
                let t = i as f32 / sr;
                let u = (t / length).clamp(0.0, 1.0);
                let win = (PI * u).sin().powf(1.2);
                let x = rng.noise();
                ph_flut += TAU * 26.0 / sr;
                let flut = 1.0 + 0.08 * ph_flut.sin();
                ph1 += TAU * f0 / sr;
                ph2 += TAU * (f0 * 2.0) / sr;
                ph3 += TAU * (f0 * 3.005) / sr;
                let hum = f_body.tick(((ph1.sin() * 0.55 + ph2.sin() * 0.35 + ph3.sin() * 0.22) * 1.6).tanh(), 1400.0) * 0.55 * flut;
                let sizzle = f_sizzle.tick(x, 3400.0 + 900.0 * ph_flut.sin()) * 0.85;
                let crack = if rng.unit() < 0.015 { rng.noise() * 0.65 } else { 0.0 };
                let out = ((hum + sizzle * 0.55 + crack * 0.35) * 1.1).tanh() * win * 0.72;
                b.add(i, out, ph_flut.cos() * 0.14);
            }
        }
        "beam_fire" => {
            // Seamless crossfading grain for Blaze Staff's Fire Ray: focused
            // roaring solar-torch jet + warm thermal rumble + ember crackles.
            let mut f_jet = Filter::new(Pass::Band, 0.95, sr);
            let mut f_low = Filter::new(Pass::Low, 0.85, sr);
            let mut f_sp = Filter::new(Pass::Band, 2.6, sr);
            for i in 0..n {
                let t = i as f32 / sr;
                let u = (t / length).clamp(0.0, 1.0);
                let win = (PI * u).sin().powf(1.2);
                let x = rng.noise();
                let jet = f_jet.tick(x, 780.0 + 420.0 * (TAU * 7.0 * t).sin()) * 1.2;
                let rumble = f_low.tick(x, 180.0) * 0.9;
                let sp = if rng.unit() < 0.022 { f_sp.tick(rng.noise(), rng.range(2600.0, 5200.0)) * 1.1 } else { 0.0 };
                b.add(i, ((jet + rumble + sp) * 0.85).tanh() * win * 0.76, rng.noise() * 0.12);
            }
        }
        "beam_frost" => {
            // Seamless crossfading grain for Frost Staff's Frost Ray: biting
            // sub-zero crystalline wind + singing ice-prism shimmer.
            let mut f_wind = Filter::new(Pass::Band, 1.6, sr);
            let f1 = rng.range(1620.0, 1740.0);
            let mut ph1 = rng.unit() * TAU;
            let mut ph2 = rng.unit() * TAU;
            for i in 0..n {
                let t = i as f32 / sr;
                let u = (t / length).clamp(0.0, 1.0);
                let win = (PI * u).sin().powf(1.2);
                let x = rng.noise();
                let wind = f_wind.tick(x, 2200.0 + 650.0 * (TAU * 5.0 * t).sin()) * 1.05;
                ph1 += TAU * f1 / sr;
                ph2 += TAU * (f1 * 1.498) / sr;
                let chime = (ph1.sin() * 0.35 + ph2.sin() * 0.22) * 0.42;
                b.add(i, (wind * 0.65 + chime) * win * 0.72, (TAU * 3.0 * t).sin() * 0.22);
            }
        }
        "radiant" => {
            // Punchy dark-fantasy light-lance discharge (Elden Ring Glintstone /
            // Hollow Knight Soul Spirit feel): tight sub-kinetic kick + saturated
            // FM light-shear sweep + fast directional air-whoosh + warm stereo
            // golden shimmer tail.
            let mut f_core = Filter::new(Pass::Low, 1.3, sr);
            let mut f_air = Filter::new(Pass::Band, 0.9, sr);
            let mut f_crack = Filter::new(Pass::Band, 1.6, sr);
            let mut ph_kick = 0.0f32;
            let mut ph_lance = 0.0f32;
            let mut ph_mod = 0.0f32;
            let mut ph_sh_l = 0.0f32;
            let mut ph_sh_r = 0.0f32;
            let base = rng.range(235.0, 265.0);
            let chim = rng.range(1140.0, 1280.0);
            for i in 0..n {
                let t = i as f32 / sr;
                let u = (t / length).clamp(0.0, 1.0);
                let x = rng.noise();
                // 1) Tight kinetic recoil kick (240 -> 58 Hz in 38 ms).
                let kick_hz = 58.0 + 185.0 * (-t / 0.022).exp();
                ph_kick += TAU * kick_hz / sr;
                let kick = (ph_kick.sin() * 1.6).tanh() * env(t, 0.001, 0.058) * 0.72;
                // 2) Focused radiant lance core: fast downward FM sweep with
                //    incandescent transient bite blooming into resonant warmth.
                let lance_hz = base * (1.0 + 2.8 * (-t / 0.028).exp());
                let mod_idx = 2.4 * (-t / 0.024).exp() + 0.25;
                ph_mod += TAU * (lance_hz * 2.0) / sr;
                ph_lance += TAU * lance_hz / sr;
                let raw_lance = (ph_lance + ph_mod.sin() * mod_idx).sin();
                let lance = f_core.tick((raw_lance * 1.45).tanh(), 3800.0 * (-t / 0.065).exp() + 580.0)
                    * env(t, 0.0015, 0.115) * 0.78;
                // 3) Crisp air-shear whoosh + incandescent muzzle crack.
                let crack = f_crack.tick(x, 4400.0 * (-t / 0.018).exp() + 1400.0) * env(t, 0.0004, 0.026) * 0.72;
                let air_hz = 2600.0 * (480.0f32 / 2600.0).powf(u.powf(0.85));
                let air = f_air.tick(x, air_hz) * (PI * u).sin().powf(1.25) * 1.15;
                // 4) Warm stereo golden fifth shimmer tucked behind the punch.
                let shimmer_env = env(t, 0.008, length * 0.85) * 0.22;
                ph_sh_l += TAU * chim / sr;
                ph_sh_r += TAU * (chim * 1.503) / sr;
                let sh_l = (ph_sh_l.sin() * 0.7 + (ph_sh_l * 2.0).sin() * 0.3) * shimmer_env;
                let sh_r = (ph_sh_r.sin() * 0.7 + (ph_sh_r * 2.0).sin() * 0.3) * shimmer_env;
                let center = ((kick + lance + crack + air * 0.62) * 1.05).tanh() * 0.88;
                b.l[i] += center + sh_l;
                b.r[i] += center + sh_r;
            }
        }
        _ => {
            // "arcane" / force: weighty kinetic pulse + darker resonant sweep +
            // crisp air shear + subtle stereo arcane overtone.
            let mut f_core = Filter::new(Pass::Low, 1.4, sr);
            let mut f_air = Filter::new(Pass::Band, 0.95, sr);
            let mut ph_kick = 0.0f32;
            let mut ph_pulse = 0.0f32;
            let mut ph_mod = 0.0f32;
            let base = rng.range(190.0, 220.0);
            for i in 0..n {
                let t = i as f32 / sr;
                let u = (t / length).clamp(0.0, 1.0);
                let x = rng.noise();
                let kick_hz = 52.0 + 160.0 * (-t / 0.024).exp();
                ph_kick += TAU * kick_hz / sr;
                let kick = (ph_kick.sin() * 1.55).tanh() * env(t, 0.001, 0.062) * 0.72;
                let pulse_hz = base * (1.0 + 2.4 * (-t / 0.032).exp());
                let mod_idx = 1.9 * (-t / 0.028).exp() + 0.2;
                ph_mod += TAU * (pulse_hz * 1.5) / sr;
                ph_pulse += TAU * pulse_hz / sr;
                let pulse = f_core.tick(((ph_pulse + ph_mod.sin() * mod_idx).sin() * 1.4).tanh(), 3000.0 * (-t / 0.07).exp() + 520.0)
                    * env(t, 0.002, 0.12) * 0.76;
                let air_hz = 2200.0 * (420.0f32 / 2200.0).powf(u.powf(0.85));
                let air = f_air.tick(x, air_hz) * (PI * u).sin().powf(1.25) * 1.1;
                b.add(i, ((kick + pulse + air * 0.65) * 1.05).tanh() * 0.86, (u - 0.5) * 0.14);
            }
        }
    }
    b
}

/// Glass with a note in it. Raised: partials coming in one over another,
/// each sliding up onto its pitch, frost ticking across. Struck: all of
/// them at once, bent down by the blow, a thump under it, and the air
/// going back the way it came.
fn pane(turns: bool, length: f32, sr: f32, rng: &mut Rng) -> Buf {
    let n = frames(length, sr);
    let mut b = Buf::zeros(n);
    let root = rng.range(392.0, 415.0);
    for (k, ratio) in [1.0f32, 1.498, 2.11, 2.97, 4.18, 5.43].into_iter().enumerate() {
        let late = if turns { 0.0 } else { 0.035 * k as f32 };
        let pan = (k as f32 - 2.5) * 0.24;
        let beat = rng.range(3.0, 7.0);
        let mut ph = rng.unit() * TAU;
        for i in 0..n {
            let t = i as f32 / sr - late;
            if t < 0.0 {
                continue;
            }
            let bend = if turns { 1.0 + 0.11 * (-t / 0.05).exp() } else { 1.0 - 0.16 * (-t / 0.07).exp() };
            ph += TAU * root * ratio * bend / sr;
            let e = if turns { env(t, 0.001, length * (1.0 - 0.11 * k as f32)) } else { env(t, 0.06, length * (0.9 - 0.08 * k as f32)) };
            let shiver = 1.0 + 0.25 * (TAU * beat * t).sin();
            b.add(i, ph.sin() * e * shiver * 0.5 / (1.0 + 0.55 * k as f32), pan);
        }
    }
    let mut air = Filter::new(Pass::Band, 1.6, sr);
    let mut ph = 0.0f32;
    for i in 0..n {
        let t = i as f32 / sr;
        let u = t / length;
        if turns {
            ph += TAU * (62.0 + 120.0 * (-t / 0.03).exp()) / sr;
            let thump = (ph.sin() * 1.6).tanh() * env(t, 0.001, 0.16) * 0.7;
            let back = air.tick(rng.noise(), 500.0 + 3600.0 * (u * 2.2).min(1.0)) * env((t - 0.02).max(0.0), 0.05, 0.3) * 0.9;
            b.add(i, thump + back, 0.0);
        } else {
            let gather = air.tick(rng.noise(), 900.0 + 4200.0 * u.min(1.0)) * (PI * (u * 1.6).min(1.0)).sin().max(0.0) * 0.55;
            let tick = if rng.unit() < 26.0 / sr { rng.noise() * 2.6 } else { 0.0 };
            b.add(i, gather + tick * (1.0 - u).max(0.0), rng.noise() * 0.6);
        }
    }
    b
}

/// Tactile movement, creature, and dark-fantasy UI foley.
fn foley(kind: &str, length: f32, sr: f32, rng: &mut Rng) -> Buf {
    let n = frames(length.max(0.08), sr);
    let mut b = Buf::zeros(n);
    match kind {
        "dash" => {
            // Same clean, smooth downward wide-band air-whoosh family as
            // `air_jump` (`Whoosh(1600 -> 400, q: 0.8)`), just slightly brisker
            // and fuller (2000 -> 420 Hz) with a whisper of low air cushion.
            let mut f_whoosh = Filter::new(Pass::Band, 0.85, sr);
            let mut f_cushion = Filter::new(Pass::Low, 0.75, sr);
            for i in 0..n {
                let t = i as f32 / sr;
                let u = (t / length).clamp(0.0, 1.0);
                let x = rng.noise();
                let hz = 2000.0 * (420.0f32 / 2000.0).powf(u);
                let whoosh = f_whoosh.tick(x, hz) * (PI * u).sin().powf(1.35) * 2.25;
                let cushion = f_cushion.tick(x, 340.0) * (PI * u).sin().powf(1.5) * 0.28;
                b.add(i, (whoosh + cushion) * 0.78, (u - 0.5) * 0.16);
            }
        }
        "jump" => {
            // Subtle boot push-off + light cloak rustle (organic, non-beepy).
            let mut f_rustle = Filter::new(Pass::Band, 1.3, sr);
            let mut ph = 0.0f32;
            for i in 0..n {
                let t = i as f32 / sr;
                ph += TAU * (115.0 + 55.0 * (t / length).min(1.0)) / sr;
                let boot = ph.sin() * env(t, 0.001, 0.032) * 0.36;
                let cloth = f_rustle.tick(rng.noise(), 850.0 + 950.0 * (t / length).min(1.0)) * env(t, 0.003, length * 0.75) * 0.9;
                b.add(i, (boot + cloth) * 0.72, 0.0);
            }
        }
        "pickup" => {
            // Tactile leather satchel / cloth pouch tuck (no retro arcade sine blip!).
            let mut f_cloth = Filter::new(Pass::Band, 1.8, sr);
            let mut f_settle = Filter::new(Pass::Band, 3.5, sr);
            let wood_hz = rng.range(420.0, 560.0);
            for i in 0..n {
                let t = i as f32 / sr;
                let rustle = f_cloth.tick(rng.noise(), 1350.0 + 700.0 * (t / length).min(1.0)) * env(t, 0.003, 0.038) * 0.95;
                let dt2 = (t - 0.018).max(0.0);
                let settle = if t >= 0.018 {
                    (f_settle.tick(rng.noise(), 850.0) * 0.5 + (TAU * wood_hz * dt2).sin() * 0.42) * env(dt2, 0.001, 0.026)
                } else {
                    0.0
                };
                b.add(i, (rustle + settle) * 0.78, 0.0);
            }
        }
        "potion_no" => {
            // Dull muffled hollow glass stop (replaces harsh error beep).
            let mut f_dull = Filter::new(Pass::Band, 3.0, sr);
            for i in 0..n {
                let t = i as f32 / sr;
                let knock = (TAU * 230.0 * t).sin() * env(t, 0.001, 0.028) * 0.55;
                let clink = f_dull.tick(rng.noise(), 720.0) * env(t, 0.001, 0.022) * 0.65;
                b.add(i, (knock + clink) * 0.72, 0.0);
            }
        }
        "coins" => {
            // Crisp tumbling metal coins in stereo.
            let clinks = 2 + (rng.next() % 2) as usize;
            for k in 0..clinks {
                let at = frames(k as f32 * rng.range(0.022, 0.044), sr);
                let f1 = rng.range(3400.0, 4600.0);
                let f2 = f1 * rng.range(1.42, 1.56);
                let pan = rng.range(-0.35, 0.35);
                for i in 0..frames(0.09, sr) {
                    let t = i as f32 / sr;
                    let e = env(t, 0.0003, 0.038);
                    let ring = (TAU * f1 * t).sin() * 0.5 + (TAU * f2 * t).sin() * 0.38 + (TAU * f1 * 2.12 * t).sin() * 0.16;
                    b.add(at + i, ring * e * 0.55, pan);
                }
            }
        }
        "discovery" => {
            // Sombre dark-fantasy milestone discovery: resonant low bronze bell + warm D-minor fifth chord!
            let notes = [293.66f32, 440.0, 587.33, 659.25]; // D4, A4, D5, E5 (open Dadd9!)
            for (k, &hz) in notes.iter().enumerate() {
                let at = frames(k as f32 * 0.085, sr);
                let dur = (length - k as f32 * 0.085).max(0.45);
                let pan = (k as f32 - 1.5) * 0.22;
                for i in 0..frames(dur, sr) {
                    let t = i as f32 / sr;
                    let tone = (TAU * hz * t).sin() * 0.65
                        + (TAU * (hz * 2.0) * t).sin() * 0.24 * (-t * 2.2).exp()
                        + (TAU * (hz * 3.005) * t).sin() * 0.10 * (-t * 4.0).exp();
                    b.add(at + i, tone * env(t, 0.006, dur * 0.85) * 0.36, pan);
                }
            }
            // Subtle deep bronze bell fundamental under it (D3 = 146.83 Hz).
            for i in 0..n {
                let t = i as f32 / sr;
                let bell = ((TAU * 146.83 * t).sin() + 0.3 * (TAU * 293.66 * t).sin() * (-t * 1.8).exp()) * env(t, 0.01, length * 0.9);
                b.add(i, bell * 0.30, 0.0);
            }
        }
        "slime_die" => {
            // Wet squelchy burst + fizzy rapid evaporate hiss.
            let mut f_wet = Filter::new(Pass::Band, 2.2, sr);
            let mut f_fizz = Filter::new(Pass::High, 0.9, sr);
            let mut ph = 0.0f32;
            for i in 0..n {
                let t = i as f32 / sr;
                ph += TAU * (210.0 * (-t / 0.04).exp() + 65.0) / sr;
                let splat = ph.sin() * env(t, 0.002, 0.065) * 0.55;
                let squelch = f_wet.tick(rng.noise(), 950.0 * (-t / 0.08).exp() + 320.0) * env(t, 0.003, 0.14) * 1.1;
                let fizz = f_fizz.tick(rng.noise(), 2800.0) * env(t, 0.015, length * 0.72) * 0.38;
                b.add(i, (splat + squelch + fizz) * 0.78, rng.noise() * 0.18);
            }
        }
        "wraith_wail" => {
            // Chilling breathy phantom sigh + icy crystalline shiver.
            let mut f_wind = Filter::new(Pass::Band, 4.5, sr);
            let mut f_ice = Filter::new(Pass::Band, 8.0, sr);
            let mut ph = 0.0f32;
            let f0 = rng.range(540.0, 740.0);
            let vib = rng.range(5.2, 7.4);
            for i in 0..n {
                let t = i as f32 / sr;
                let u = (t / length).clamp(0.0, 1.0);
                let hz = f0 * (1.0 - 0.34 * u.powf(1.3)) * (1.0 + 0.025 * (TAU * vib * t).sin());
                ph += TAU * hz / sr;
                let e = (u * 3.8).min(1.0) * (1.0 - u).max(0.0).powf(1.2);
                let sigh = (ph.sin() * 0.45 + (ph * 2.01).sin() * 0.15) * e;
                let breath = f_wind.tick(rng.noise(), hz * 1.8) * e * 0.85;
                let frost = f_ice.tick(rng.noise(), 3800.0 - 1200.0 * u) * e * 0.38;
                b.add(i, (sigh + breath + frost) * 0.68, (TAU * u).sin() * 0.42);
            }
        }
        _ => {
            // "necro_chant": hollow dark spectral summoning pulse / bone-tether hum.
            let mut f_ch = Filter::new(Pass::Band, 4.2, sr);
            let base = rng.range(82.0, 108.0);
            for i in 0..n {
                let t = i as f32 / sr;
                let u = (t / length).clamp(0.0, 1.0);
                let e = (u * 3.2).min(1.0) * (1.0 - u).max(0.0).powf(1.1);
                let drone = (TAU * base * t).sin() * 0.55
                    + (TAU * (base * 1.498) * t).sin() * 0.35
                    + (TAU * (base * 2.01) * t).sin() * 0.25;
                let whisper = f_ch.tick(rng.noise(), 520.0 + 260.0 * (PI * u).sin()) * 0.72;
                b.add(i, (drone + whisper) * e * 0.65, rng.noise() * 0.1);
            }
        }
    }
    b
}

/// Spatialized environmental one-shots (overworld wildlife + underground & structure immersion).
fn nature_shot(kind: &str, length: f32, sr: f32, rng: &mut Rng) -> Buf {
    let n = frames(length.max(0.20), sr);
    let mut b = Buf::zeros(n);
    match kind {
        "bird" => {
            // Soft, natural distant woodland songbird (2-3 gentle melodic chirps, never shrill).
            let notes = 2 + (rng.next() % 2) as usize;
            let mut cursor = 0.02f32;
            let base = rng.range(1950.0, 2850.0);
            for k in 0..notes {
                let dur = rng.range(0.048, 0.088);
                let at = frames(cursor, sr);
                let f_start = base * rng.range(0.88, 1.15);
                let f_end = f_start * if k % 2 == 0 { rng.range(1.16, 1.34) } else { rng.range(0.74, 0.88) };
                let mut ph = 0.0f32;
                for i in 0..frames(dur, sr) {
                    let t = i as f32 / sr;
                    let u = (t / dur).clamp(0.0, 1.0);
                    let hz = f_start + (f_end - f_start) * u * u * (3.0 - 2.0 * u);
                    ph += TAU * hz / sr;
                    let e = (PI * u).sin().powf(1.35);
                    b.add(at + i, (ph.sin() + 0.08 * (2.0 * ph).sin()) * e * 0.36, rng.range(-0.2, 0.2));
                }
                cursor += dur + rng.range(0.055, 0.13);
            }
        }
        "crow" => {
            // Haunting distant raven/crow caw (2 raspy nasal *KAAWW-KAAW* croaks with pitch scoop).
            let caws = 2usize;
            let mut cursor = 0.02f32;
            let base_p = rng.range(260.0, 320.0);
            for c_i in 0..caws {
                let dur = rng.range(0.28, 0.36);
                let at = frames(cursor, sr);
                let mut f1 = Filter::new(Pass::Band, 4.5, sr);
                let mut f2 = Filter::new(Pass::Band, 5.5, sr);
                let mut f3 = Filter::new(Pass::Band, 4.0, sr);
                let mut ph = rng.unit();
                let pitch = base_p * if c_i == 0 { 1.0 } else { 0.93 };
                for i in 0..frames(dur, sr) {
                    let t = i as f32 / sr;
                    let u = (t / dur).clamp(0.0, 1.0);
                    // Characteristic crow scoop: quick rise into harsh peak, then downward fall.
                    let hz = pitch * (0.86 + 0.26 * (PI * u.powf(0.65)).sin() - 0.18 * u);
                    ph = (ph + hz / sr).fract();
                    // Harsh nasal crow buzz (pulse train + rapid vocal rasp).
                    let pulse = if ph < 0.22 { 1.0 } else { -0.28 };
                    let rasp_mod = 0.72 + 0.28 * (TAU * 58.0 * t).sin();
                    let src = pulse * rasp_mod + rng.noise() * 0.25;
                    let c = f1.tick(src, 1280.0 - 220.0 * u) * 0.95
                        + f2.tick(src, 2150.0 - 320.0 * u) * 0.72
                        + f3.tick(src, 3150.0 - 400.0 * u) * 0.32;
                    let e = (u * 8.0).min(1.0) * ((1.0 - u) * 3.8).min(1.0);
                    b.add(at + i, (c * e * 1.15).tanh() * 0.50, 0.0);
                }
                cursor += dur + rng.range(0.11, 0.18);
            }
        }
        "owl" => {
            // Lonely hollow nocturnal owl hoot ("hoo... hoo-hoo") in open night air.
            let hoots = [(0.02f32, 0.28f32, 1.0f32), (0.48, 0.18, 0.96), (0.74, 0.38, 0.92)];
            let base = rng.range(360.0, 440.0);
            let mut f_air = Filter::new(Pass::Band, 4.0, sr);
            for (start, dur, ratio) in hoots {
                let at = frames(start, sr);
                let mut ph = 0.0f32;
                for i in 0..frames(dur, sr) {
                    let t = i as f32 / sr;
                    let u = (t / dur).clamp(0.0, 1.0);
                    let hz = base * ratio * (0.96 + 0.06 * (PI * u).sin());
                    ph += TAU * hz / sr;
                    let e = (PI * u).sin().powf(1.3);
                    let h = ph.sin() * 0.78 + f_air.tick(rng.noise(), hz * 1.4) * 0.16;
                    b.add(at + i, h * e * 0.48, 0.0);
                }
            }
        }
        "stone_shift" => {
            // Distant underground cavern settling groan + tumbling small pebbles.
            let mut f_low = Filter::new(Pass::Low, 0.9, sr);
            let mut f_creak = Filter::new(Pass::Band, 3.0, sr);
            for i in 0..n {
                let t = i as f32 / sr;
                let u = (t / length).clamp(0.0, 1.0);
                let e = (u * 4.0).min(1.0) * (1.0 - u).max(0.0).powf(1.4);
                let groan = f_low.tick(rng.noise(), 95.0) * e * 1.1
                    + f_creak.tick(rng.noise(), 210.0 - 70.0 * u) * e * 0.55;
                b.add(i, groan * 0.65, 0.0);
            }
            // Scattered small pebbles clinking down into the dark.
            let pebs = 4 + (rng.next() % 4) as usize;
            for _ in 0..pebs {
                let at = frames(rng.range(0.08, length * 0.78), sr);
                let hz = rng.range(1200.0, 3200.0);
                let pan = rng.range(-0.65, 0.65);
                let mut f = Filter::new(Pass::Band, 4.5, sr);
                for i in 0..frames(0.024, sr) {
                    let t = i as f32 / sr;
                    b.add(at + i, f.tick(rng.noise(), hz) * env(t, 0.0004, 0.010) * 0.52, pan);
                }
            }
        }
        "wood_creak" => {
            // Unsettling old Haunted Manor settling floorboard / timber groan:
            // continuous stick-slip sweep (145 -> 58 Hz) through warm oak formants.
            let mut f1 = Filter::new(Pass::Band, 6.0, sr);
            let mut f2 = Filter::new(Pass::Band, 7.5, sr);
            let mut f3 = Filter::new(Pass::Band, 5.0, sr);
            let mut slip_ph = rng.unit();
            let mut slip = 0.0f32;
            let r0 = rng.range(125.0, 175.0);
            let r1 = rng.range(48.0, 74.0);
            let hz1 = rng.range(310.0, 440.0);
            let hz2 = rng.range(780.0, 1080.0);
            let hz3 = rng.range(1450.0, 1950.0);
            for i in 0..n {
                let t = i as f32 / sr;
                let u = (t / length).clamp(0.0, 1.0);
                let rate = r0 * (r1 / r0).powf(u) + 14.0 * (TAU * 1.8 * u).sin();
                slip_ph += rate / sr;
                if slip_ph >= 1.0 {
                    slip_ph -= 1.0;
                    slip = rng.range(0.65, 1.0);
                }
                slip *= (-1.0 / (0.0022 * sr)).exp();
                let exc = slip * (0.75 + 0.25 * rng.noise());
                let e = (u * 3.5).min(1.0) * (1.0 - u).max(0.0).powf(1.1);
                let s = f1.tick(exc, hz1 * (1.0 - 0.16 * u)) * 0.72
                    + f2.tick(exc, hz2 * (1.0 - 0.18 * u)) * 0.52
                    + f3.tick(exc, hz3 * (1.0 - 0.14 * u)) * 0.24;
                b.add(i, (s * e * 1.3).tanh() * 0.68, rng.noise() * 0.08);
            }
        }
        _ => {
            // "hall_draft": lonely whistling cold draft through Citadel stone arches.
            let mut f1 = Filter::new(Pass::Band, 6.5, sr);
            let mut f2 = Filter::new(Pass::Band, 2.2, sr);
            let base = rng.range(310.0, 490.0);
            for i in 0..n {
                let t = i as f32 / sr;
                let u = (t / length).clamp(0.0, 1.0);
                let e = (PI * u).sin().powf(1.5);
                let x = rng.noise();
                let whistle = f1.tick(x, base * (0.88 + 0.24 * (PI * u).sin())) * 0.72;
                let air = f2.tick(x, 220.0 + 180.0 * (PI * u).sin()) * 0.55;
                b.add(i, (whistle + air) * e * 0.58, (u - 0.5) * 0.6);
            }
        }
    }
    b
}

/// Seamless looping environmental immersion beds (`crickets_bed`, `gas_hiss_bed`, `crystal_hum_bed`).
fn nature_bed(kind: &str, secs: f32, sr: f32, rng: &mut Rng) -> Buf {
    let n = frames(secs, sr);
    let mut b = Buf::zeros(n);
    match kind {
        "crickets_bed" => {
            // Warm nocturnal cricket chorus: 3 gentle stereo-placed crickets chirping at natural offsets.
            let crickets = [
                (4150.0f32, 1.35f32, -0.62f32, 0.34f32),
                (4520.0, 1.72, 0.58, 0.30),
                (3880.0, 2.15, 0.12, 0.24),
            ];
            for (carrier, period, pan, amp) in crickets {
                let mut at = rng.range(0.1, period * 0.8);
                while at < secs - 0.4 {
                    // Each chirp is 3-4 soft rapid pulses (~32 ms each).
                    let pulses = 3 + (rng.next() % 2) as usize;
                    for p in 0..pulses {
                        let start = frames(at + p as f32 * 0.048, sr);
                        let p_n = frames(0.032, sr);
                        for i in 0..p_n {
                            let t = i as f32 / sr;
                            let u = t / 0.032;
                            let e = (PI * u).sin().powf(1.4);
                            let s = ((TAU * carrier * t).sin() * 0.75 + (TAU * (carrier * 1.006) * t).sin() * 0.25) * e * amp;
                            b.add(start + i, s, pan);
                        }
                    }
                    at += period * rng.range(0.82, 1.24);
                }
            }
        }
        "gas_hiss_bed" => {
            // Subtle eerie underground marsh-gas / firedamp seepage hiss + soft chemical wisps.
            let dt = 1.0 / sr;
            for ch in 0..2 {
                let mut r = Rng::new(rng.next());
                let mut bp1 = Filter::new(Pass::Band, 2.4, sr);
                let mut bp2 = Filter::new(Pass::Band, 4.5, sr);
                let mut w = Wander::new(&mut r, 0.55);
                let out = if ch == 0 { &mut b.l } else { &mut b.r };
                for o in out.iter_mut() {
                    let k = w.tick(&mut r, dt);
                    let x = r.noise();
                    let hiss = bp1.tick(x, 1950.0 + 1150.0 * k) * (0.45 + 0.55 * k);
                    let wisp = bp2.tick(x, 3600.0 + 900.0 * (1.0 - k)) * 0.35;
                    *o = (hiss + wisp) * 0.42;
                }
            }
        }
        _ => {
            // "crystal_hum_bed": delicate shimmering harmonic glass-crystal aura near crystal clusters.
            let dt = 1.0 / sr;
            let notes = [587.33f32, 880.0, 1174.66, 1318.51]; // D5, A5, D6, E6
            for ch in 0..2 {
                let mut r = Rng::new(rng.next());
                let mut w1 = Wander::new(&mut r, 0.22);
                let mut w2 = Wander::new(&mut r, 0.31);
                let phases: Vec<f32> = notes.iter().map(|_| r.unit() * TAU).collect();
                let det = if ch == 0 { 0.9988 } else { 1.0012 };
                let out = if ch == 0 { &mut b.l } else { &mut b.r };
                for (i, o) in out.iter_mut().enumerate() {
                    let t = i as f32 / sr;
                    let a1 = 0.45 + 0.55 * w1.tick(&mut r, dt);
                    let a2 = 0.35 + 0.65 * w2.tick(&mut r, dt);
                    let s = (TAU * notes[0] * det * t + phases[0]).sin() * 0.42 * a1
                        + (TAU * notes[1] * det * t + phases[1]).sin() * 0.30 * a2
                        + (TAU * notes[2] * det * t + phases[2]).sin() * 0.18 * a1 * a2
                        + (TAU * notes[3] * det * t + phases[3]).sin() * 0.12 * a2;
                    *o = s * 0.35;
                }
            }
        }
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every recipe makes a sound: finite, not silent, levelled.
    #[test]
    fn every_recipe_renders_a_sound() {
        let sr = 48_000.0;
        let makes = [
            Make::Thud { pitch: 90.0, drop: 0.5, noise: 0.5, length: 0.2, bright: 2500.0 },
            Make::Clang { pitch: 900.0, ring: 0.3, length: 0.5, grit: 0.5, muffle: 4000.0 },
            Make::Whoosh { from: 300.0, to: 2000.0, length: 0.2, q: 1.0 },
            Make::Burst { cutoff: 1500.0, length: 0.08, q: 1.0, body: 120.0, grit: 0.5 },
            Make::Drip { pitch: 1400.0, rise: 0.5, length: 0.12 },
            Make::Boom { length: 1.2, sub: 1.0 },
            Make::Zap { pitch: 200.0, length: 0.3 },
            Make::Groan { pitch: 70.0, length: 1.2, sag: 0.3, rasp: 0.6 },
            Make::Chime { pitch: 800.0, notes: vec![0.0, 7.0, 12.0], length: 0.8 },
            Make::Pluck { pitch: 440.0, length: 1.2, bright: 0.8 },
            Make::Blip { pitch: 600.0, to: 1200.0, length: 0.1 },
            Make::Step { heel: 80.0, scuff: 900.0, q: 0.8, grit: 0.3, length: 0.1, muffle: 1500.0 },
            Make::Swish { low: 350.0, high: 2600.0, length: 0.22, q: 1.8, whistle: 0.4 },
            Make::Impact { body: 110.0, crack: 0.6, flesh: 1300.0, slice: 0.5, ring: 0.3, length: 0.14, muffle: 3000.0 },
            Make::Slash { chop: 900.0, weight: 80.0, edge: 0.6, wet: 0.5, tear: 200.0, slice: 0.5, soft: 0.01, length: 0.16, muffle: 5000.0 },
            Make::Cut { low: 900.0, high: 4200.0, length: 0.08, tail: 0.06, tear: 250.0, snap: 0.5, meat: 0.5, crunch: 0.5, knock: 0.3 },
            Make::Fizz { pop: 0.8, hiss: 0.6, length: 0.6, bubbles: 60.0 },
            Make::Door { open: true, length: 0.34, creak: 0.72, latch: 0.85 },
            Make::Door { open: false, length: 0.24, creak: 0.45, latch: 1.0 },
            Make::Smash { wood: 1.0, hollow: 0.8, clay: 0.0, metal: 0.6, length: 0.36 },
            Make::Smash { wood: 0.0, hollow: 0.2, clay: 1.0, metal: 0.0, length: 0.32 },
            Make::HeroHit { sub: 1.0, crack: 1.0, shatter: 1.0, steel: 0.0, length: 0.38 },
            Make::HeroHit { sub: 0.72, crack: 0.85, shatter: 0.25, steel: 1.0, length: 0.34 },
            Make::Parry { pitch: 1650.0, length: 0.36 },
            Make::Bow { stage: "release".into(), length: 0.18 },
            Make::Bones { pieces: 9, length: 0.42 },
            Make::SpellCast { element: "frost".into(), length: 0.26 },
            Make::Foley { kind: "dash".into(), length: 0.16 },
            Make::Voice { take: voice::Take::Sob, length: 2.6 },
            Make::Voice { take: voice::Take::Scream, length: 1.2 },
            Make::Voice { take: voice::Take::Moan, length: 2.0 },
            Make::Pane { turns: false, length: 0.7 },
            Make::Pane { turns: true, length: 0.8 },
            Make::Nature { kind: "crow".into(), length: 0.75 },
            Make::Fire { crackle: 20.0, roar: 0.6, hiss: 0.1 },
            Make::Cave { rumble: 0.6, wind: 0.5, hum: 0.3 },
            Make::Rain { drops: 60.0 },
            Make::Wind { gust: 0.5 },
            Make::Water { bubbles: 12.0 },
            Make::Lava { glops: 1.5 },
            Make::Thrust { roar: 1.0, hiss: 0.4, flutter: 30.0 },
            Make::Pads { root: 110.0, chords: vec![vec![0.0, 7.0, 16.0], vec![5.0, 9.0, 12.0]], chord: 4.0, bright: 1200.0, plucks: 0.3, scale: vec![0.0, 2.0, 4.0, 7.0, 9.0] },
            Make::Score { mood: "day".into(), brightness: 1.0 },
            Make::Nature { kind: "crickets_bed".into(), length: 1.0 },
        ];
        for (i, m) in makes.iter().enumerate() {
            let loops = if i >= 33 { 6.0 } else { 0.0 };
            let mut b = render(m, sr, i as u64, loops);
            assert!(!b.is_empty(), "{m:?}: empty");
            assert!(b.l.iter().chain(&b.r).all(|x| x.is_finite()), "{m:?}: not finite");
            assert!(b.peak() > 1e-3, "{m:?}: silent");
            if loops > 0.0 {
                assert_eq!(b.len(), (loops * sr) as usize, "{m:?}: a loop keeps its length");
            }
            level(&mut b, 0.9, 0.0);
            assert!(b.peak() <= 0.98);
        }
    }
}
