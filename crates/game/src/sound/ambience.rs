//! Ambience and music, driven by the world around the camera.
//!
//! A few times a second the cells around the view are sampled: what burns
//! (and where, for panning), lava, water that moved in the last few ticks,
//! rain falling; and whether there's rock overhead (underground). Each
//! looping bed (`*_bed` in sounds.ron) fades toward what that calls for:
//! a fire's roar and crackle as it spreads, a cave's rumble and air under
//! rock, wind and rain in the open. Underground, now and then a drop falls
//! from a ceiling in view (`drip`).
//!
//! Music: a loop per mood (`music_day`, `music_night`, `music_cave`), all
//! playing, crossfaded by where you are and the time of day.

use bevy::prelude::*;
use bevy_seedling::prelude::*;
use platypus_sim::{CellPos, Kind, cell::flags};

use super::{AmbiencePool, MusicPool, PlaySound, SoundBank, synth::Rng};
use crate::camera::MainCamera;
use crate::world::SimWorld;

pub struct AmbiencePlugin;

impl Plugin for AmbiencePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Heard>().add_systems(Update, (start, listen, rockets, drips, ambience_shots, fade, report).chain().after(super::finish));
    }
}

/// The beds and the music, and what drives each.
const BEDS: [(&str, Drive); 13] = [
    ("rocket_bed", Drive::Rocket),
    ("fire_bed", Drive::Fire),
    ("lava_bed", Drive::Lava),
    ("water_bed", Drive::Water),
    ("rain_bed", Drive::Rain),
    ("wind_bed", Drive::Wind),
    ("cave_bed", Drive::Cave),
    ("crickets_bed", Drive::Crickets),
    ("gas_hiss_bed", Drive::Gas),
    ("crystal_hum_bed", Drive::Crystal),
    ("music_day", Drive::Day),
    ("music_night", Drive::Night),
    ("music_cave", Drive::Deep),
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Drive {
    Fire,
    Lava,
    Water,
    Rain,
    Wind,
    Cave,
    Crickets,
    Gas,
    Crystal,
    Day,
    Night,
    Deep,
    Rocket,
}

/// A looping bed: how loud it is now (0..1 of its own volume).
#[derive(Component)]
struct Bed {
    drive: Drive,
    level: f32,
    volume: f32,
}

/// What's around the camera (0..1 each, but `fire_at`: where the fire is).
#[derive(Resource, Default, Debug)]
pub struct Heard {
    pub fire: f32,
    pub fire_at: Vec2,
    pub lava: f32,
    pub water: f32,
    pub rain: f32,
    /// Rock overhead: 0 in the open, 1 deep in a cave.
    pub under: f32,
    /// Any roof (stone or timber) overhead: softens rain and detects interiors.
    pub sheltered: f32,
    /// Inside a generated site (Haunted Manor, Ruined Citadel, ruins, crypts).
    pub site: f32,
    /// Nearby structural timber/planks (Manor floorboards/beams for wood creaks).
    pub manor_wood: f32,
    /// Nearby outdoor foliage/plants (woodland birds & crickets).
    pub foliage: f32,
    /// Proximity to underground flammable firedamp gas pockets (functional hiss!).
    pub gas: f32,
    pub gas_at: Vec2,
    /// Proximity to glowing underground crystal formations.
    pub crystal: f32,
    pub crystal_at: Vec2,
    /// 0 night .. 1 day.
    pub day: f32,
    /// The player's rocket boots firing (seconds of it left), and where.
    pub rocket: f32,
    pub rocket_at: Vec2,
    since: f32,
}

/// How far around the camera it listens (cells).
const REACH: f32 = 300.0;
/// Seconds between listens.
const EVERY: f32 = 0.25;

/// A new set of sounds: the beds (re)started, silent, to fade in.
fn start(mut commands: Commands, bank: Res<SoundBank>, mut seen: Local<u32>, beds: Query<Entity, With<Bed>>) {
    if bank.generation == *seen {
        return;
    }
    *seen = bank.generation;
    for e in &beds {
        commands.entity(e).despawn();
    }
    let legacy_music = matches!(std::env::var("PLATYPUS_MUSIC").as_deref(), Ok("legacy") | Ok("old"));
    for (name, drive) in BEDS {
        let lookup = match (legacy_music, drive) {
            (true, Drive::Day) => "music_day_legacy",
            (true, Drive::Night) => "music_night_legacy",
            (true, Drive::Deep) => "music_cave_legacy",
            _ => name,
        };
        let (Some(def), Some(takes)) = (bank.defs.get(lookup), bank.takes(lookup)) else { continue };
        let player = SamplePlayer::new(takes[0].clone()).looping();
        let quiet = VolumeNode { volume: Volume::SILENT, ..default() };
        let bed = Bed { drive, level: 0.0, volume: def.volume };
        if matches!(drive, Drive::Day | Drive::Night | Drive::Deep) {
            commands.spawn((MusicPool, player, bed, sample_effects![quiet]));
        } else {
            commands.spawn((AmbiencePool, player, bed, Transform::default(), sample_effects![quiet, SpatialBasicNode::default()]));
        }
    }
}

/// Sample the world around the camera.
fn listen(time: Res<Time<Real>>, sim: Res<SimWorld>, day: Option<Res<crate::light::Daylight>>, cam: Query<&GlobalTransform, With<MainCamera>>, mut heard: ResMut<Heard>) {
    heard.since += time.delta_secs();
    if heard.since < EVERY {
        return;
    }
    heard.since = 0.0;
    let Some(c) = cam.iter().next().map(|t| t.translation().truncate()) else { return };
    let world = &sim.world;
    let mats = world.materials();
    let tick = world.tick() as u8;
    let (mut fire, mut fire_at, mut lava, mut water) = (0.0f32, Vec2::ZERO, 0.0f32, 0.0f32);
    let (mut gas, mut gas_at, mut crystal, mut crystal_at) = (0.0f32, Vec2::ZERO, 0.0f32, Vec2::ZERO);
    let (mut wood, mut foliage) = (0.0f32, 0.0f32);
    // (Every other cell each way: a quarter of them, counted four times.)
    let (rx, ry) = (REACH as i32, (REACH * 0.7) as i32);
    for y in (-ry..=ry).step_by(2) {
        for x in (-rx..=rx).step_by(2) {
            let p = CellPos::new(c.x as i32 + x, c.y as i32 + y);
            let Some(cell) = world.get(p) else { continue };
            let ph = mats.phys(cell.material);
            if ph.kind == Kind::Empty {
                continue;
            }
            let d = ((x * x + y * y) as f32).sqrt() / REACH;
            if d >= 1.0 {
                continue;
            }
            let w = 4.0 * (1.0 - d) * (1.0 - d);
            let mname = mats.def(cell.material).name.as_str();
            if ph.kind == Kind::Fire || cell.flags & flags::BURNING != 0 {
                fire += w;
                fire_at += Vec2::new(x as f32, y as f32) * w;
            } else if ph.kind == Kind::Liquid && ph.hot {
                lava += w;
            } else if ph.kind == Kind::Liquid && tick.wrapping_sub(cell.clock) < 4 {
                water += w;
            } else if ph.kind == Kind::Gas && (matches!(mname, "firedamp" | "methane") || mname.contains("gas")) {
                gas += w;
                gas_at += Vec2::new(x as f32, y as f32) * w;
            } else if mname.contains("crystal") {
                crystal += w;
                crystal_at += Vec2::new(x as f32, y as f32) * w;
            } else if ph.kind == Kind::Plant || mname.contains("leaf") || mname.contains("grass") {
                foliage += w;
            } else if ph.kind == Kind::Static && (mname.contains("plank") || mname.contains("wood") || mname.contains("timber")) {
                wood += w;
            }
        }
    }
    let rain = world.particles().iter().filter(|p| p.vel[1] < -0.45 && mats.phys(p.cell.material).kind == Kind::Liquid && (Vec2::from(p.pos) - c).length() < REACH).count() as f32;
    // Rock overhead: columns about the camera, looking up from open air (a
    // hillside beside you, or a tree, isn't a roof).
    let rock = |cell: platypus_sim::Cell| {
        let name = mats.def(cell.material).name.as_str();
        mats.phys(cell.material).kind == Kind::Static && !(name.contains("wood") || name.contains("log") || name.contains("plank") || name.contains("leaf"))
    };
    let any_roof = |cell: platypus_sim::Cell| {
        let name = mats.def(cell.material).name.as_str();
        mats.phys(cell.material).kind == Kind::Static && !name.contains("leaf")
    };
    let (mut roofed, mut sheltered_n, mut open) = (0, 0, 0);
    for k in -3..=3 {
        let x = c.x as i32 + k * 30;
        if world.get(CellPos::new(x, c.y as i32)).is_some_and(|cell| mats.phys(cell.material).kind != Kind::Empty) {
            continue;
        }
        open += 1;
        let mut hit_rock = false;
        let mut hit_any = false;
        for up in (6..240).step_by(2) {
            if let Some(cell) = world.get(CellPos::new(x, c.y as i32 + up)) {
                if !hit_any && any_roof(cell) {
                    hit_any = true;
                }
                if !hit_rock && rock(cell) {
                    hit_rock = true;
                    break;
                }
            }
        }
        if hit_rock {
            roofed += 1;
        }
        if hit_any {
            sheltered_n += 1;
        }
    }
    let roof = if open > 0 { roofed as f32 / open as f32 } else { heard.under };
    let shelter = if open > 0 { sheltered_n as f32 / open as f32 } else { heard.sheltered };
    // And how deep below the ground as generated: well down, it's
    // underground whatever's straight overhead (a shaft dug up to the sky,
    // a chasm).
    let deep = sim.generator.surface_hint(c.x as i32).map_or(0.0, |s| ((s as f32 - c.y - 23.0) / 68.0).clamp(0.0, 1.0));
    let covered = roof.max(deep);
    let in_site = if sim.generator.in_site(c.x as i32, c.y as i32) { 1.0 } else { 0.0 };
    let crystal_zone = if sim.generator.zone_at(c.x as i32, c.y as i32) == Some("crystal") { 0.35 } else { 0.0 };
    let sat = |x: f32, k: f32| 1.0 - (-x / k).exp();
    heard.fire = sat(fire, 135.0);
    heard.fire_at = if fire > 0.0 { fire_at / fire } else { Vec2::ZERO };
    heard.lava = sat(lava, 900.0);
    heard.water = sat(water, 338.0);
    heard.rain = sat(rain, 563.0) * (1.0 - covered);
    heard.under = covered;
    heard.sheltered = shelter.max(covered);
    heard.site = in_site;
    heard.manor_wood = sat(wood, 260.0);
    heard.foliage = sat(foliage, 220.0);
    heard.gas = sat(gas, 65.0);
    heard.gas_at = if gas > 0.0 { gas_at / gas } else { Vec2::ZERO };
    heard.crystal = sat(crystal, 85.0).max(crystal_zone * covered);
    heard.crystal_at = if crystal > 0.0 { crystal_at / crystal } else { Vec2::ZERO };
    heard.day = day.map_or(1.0, |d| {
        let sun = -(d.time * std::f32::consts::TAU).cos();
        ((sun + 0.12) / 0.42).clamp(0.0, 1.0)
    });
}

/// The player's rocket boots firing (the exhaust, `Rocketed`, each tick
/// they do).
fn rockets(time: Res<Time<Real>>, mut fired: MessageReader<crate::creatures::Rocketed>, player: Query<Entity, With<crate::creatures::player::LocalPlayer>>, mut heard: ResMut<Heard>) {
    heard.rocket = (heard.rocket - time.delta_secs()).max(0.0);
    let me = player.single().ok();
    for r in fired.read() {
        if Some(r.entity) == me {
            heard.rocket = 0.12;
            heard.rocket_at = r.at;
        }
    }
}

/// Underground, now and then a drop from a ceiling in view.
fn drips(time: Res<Time<Real>>, sim: Res<SimWorld>, heard: Res<Heard>, cam: Query<&GlobalTransform, With<MainCamera>>, mut next: Local<f32>, mut rng: Local<Option<Rng>>, mut out: MessageWriter<PlaySound>) {
    let rng = rng.get_or_insert_with(|| Rng::new(99));
    *next -= time.delta_secs();
    if *next > 0.0 {
        return;
    }
    // (More often by water.)
    *next = rng.unit() * 3.5 + 1.2 - heard.water * 0.8;
    if heard.under < 0.5 {
        return;
    }
    let Some(c) = cam.iter().next().map(|t| t.translation().truncate()) else { return };
    let world = &sim.world;
    let mats = world.materials();
    let open = |p: CellPos| world.get(p).is_some_and(|cell| matches!(mats.phys(cell.material).kind, Kind::Empty | Kind::Gas));
    let solid = |p: CellPos| world.get(p).is_some_and(|cell| mats.phys(cell.material).kind == Kind::Static);
    for _ in 0..24 {
        let p = CellPos::new(c.x as i32 + (rng.unit() * 540.0 - 270.0) as i32, c.y as i32 + (rng.unit() * 330.0 - 165.0) as i32);
        if !open(p) {
            continue;
        }
        // Up to the ceiling above it.
        if let Some(up) = (1..60).find(|&k| !open(CellPos::new(p.x, p.y + k))) {
            let roof = CellPos::new(p.x, p.y + up);
            if solid(roof) {
                out.write(PlaySound::at("drip", Vec2::new(p.x as f32 + 0.5, (p.y + up) as f32 - 1.0)).volume(0.6 + 0.4 * rng.unit()));
                return;
            }
        }
    }
}

/// Sparse, spatialized environmental immersion one-shots: woodland birds and
/// haunting ruin crows by day, lonely owls at night, creaking old timber and
/// stone-hall drafts inside structures, and distant settling stone underground.
fn ambience_shots(
    time: Res<Time<Real>>,
    heard: Res<Heard>,
    cam: Query<&GlobalTransform, With<MainCamera>>,
    mut next: Local<f32>,
    mut rng: Local<Option<Rng>>,
    mut out: MessageWriter<PlaySound>,
) {
    let rng = rng.get_or_insert_with(|| Rng::new(731));
    *next -= time.delta_secs();
    if *next > 0.0 {
        return;
    }
    let Some(c) = cam.iter().next().map(|t| t.translation().truncate()) else { return };
    let open = 1.0 - heard.under;
    let side = if rng.unit() < 0.5 { -1.0 } else { 1.0 };
    let off = Vec2::new(side * (95.0 + rng.unit() * 195.0), 35.0 + rng.unit() * 110.0);

    if heard.site > 0.5 && heard.sheltered > 0.40 {
        // Inside Haunted Manor or Ruined Citadel: settling timber creaks or eerie stone drafts.
        let sfx = if heard.manor_wood > 0.18 && rng.unit() < 0.72 { "wood_creak" } else { "hall_draft" };
        let at = c + Vec2::new(side * (70.0 + rng.unit() * 160.0), (rng.unit() - 0.3) * 90.0);
        out.write(PlaySound::at(sfx, at).volume(0.65 + 0.35 * rng.unit()));
        *next = 9.0 + rng.unit() * 13.0;
    } else if heard.under > 0.55 {
        // Underground caves/crypts/mines: distant settling stone pebbles or deep tunnel draft.
        let sfx = if rng.unit() < 0.74 { "stone_shift" } else { "hall_draft" };
        let at = c + Vec2::new(side * (120.0 + rng.unit() * 220.0), (rng.unit() - 0.5) * 140.0);
        out.write(PlaySound::at(sfx, at).volume(0.55 + 0.4 * rng.unit()));
        *next = 12.0 + rng.unit() * 16.0;
    } else if open > 0.55 && heard.rain < 0.35 {
        if heard.day > 0.45 {
            // Overworld day: haunting crows near ruins/structures; soft songbirds in open greenery.
            if heard.site > 0.5 {
                out.write(PlaySound::at("crow", c + off).volume(0.7 + 0.3 * rng.unit()));
                *next = 11.0 + rng.unit() * 15.0;
            } else if heard.foliage > 0.12 {
                let sfx = if rng.unit() < 0.18 { "crow" } else { "bird" };
                out.write(PlaySound::at(sfx, c + off).volume(0.65 + 0.35 * rng.unit()));
                *next = 7.5 + rng.unit() * 11.0;
            } else {
                *next = 6.0;
            }
        } else if heard.day < 0.35 {
            // Overworld night: distant owl hoots in open night air, or hollow draft near ruins.
            let sfx = if heard.site > 0.5 { "hall_draft" } else { "owl" };
            out.write(PlaySound::at(sfx, c + off).volume(0.65 + 0.35 * rng.unit()));
            *next = 13.0 + rng.unit() * 16.0;
        } else {
            *next = 5.0;
        }
    } else {
        *next = 5.0;
    }
}

/// `PLATYPUS_SOUND_LOG=1`: what's heard and each bed's level, every 2 s.
fn report(time: Res<Time<Real>>, heard: Res<Heard>, beds: Query<&Bed>, mut since: Local<f32>) {
    if std::env::var("PLATYPUS_SOUND_LOG").is_err() {
        return;
    }
    *since += time.delta_secs();
    if *since < 2.0 {
        return;
    }
    *since = 0.0;
    let levels: Vec<String> = beds.iter().filter(|b| b.level > 0.01).map(|b| format!("{:?} {:.2}", b.drive, b.level)).collect();
    info!(
        "sound: fire {:.2} lava {:.2} water {:.2} rain {:.2} under {:.2} day {:.2}; playing: {}",
        heard.fire,
        heard.lava,
        heard.water,
        heard.rain,
        heard.under,
        heard.day,
        levels.join(", ")
    );
}

/// Each bed toward what the world calls for; the cave's reverb as deep as
/// you are.
#[allow(clippy::too_many_arguments)]
fn fade(time: Res<Time<Real>>, heard: Res<Heard>, bank: Res<SoundBank>, mut verb: Query<&mut VolumeNode, With<super::CaveVerb>>, cam: Query<&GlobalTransform, (With<MainCamera>, Without<Bed>)>, mut beds: Query<(&mut Bed, &SampleEffects, Option<&mut Transform>)>, mut vols: Query<&mut VolumeNode, Without<super::CaveVerb>>) {
    let dt = time.delta_secs();
    let c = cam.iter().next().map_or(Vec2::ZERO, |t| t.translation().truncate());
    let open = 1.0 - heard.under;
    for mut v in &mut verb {
        let want = heard.under * bank.volumes.cave_reverb;
        let now = v.volume.linear();
        let next = now + (want - now) * (dt * 1.5).min(1.0);
        if (next - now).abs() > 1e-4 {
            v.volume = Volume::Linear(next);
        }
    }
    // Inside enclosed haunted/citadel interiors (even during daytime!), smoothly
    // shift the soundtrack from sunny meadow music into dark nocturnal/crypt moods.
    let indoor_gloom = (heard.site * heard.sheltered).clamp(0.0, 1.0);
    for (mut bed, effects, tf) in &mut beds {
        let want = match bed.drive {
            Drive::Fire => heard.fire,
            Drive::Lava => heard.lava,
            Drive::Water => heard.water,
            // Soften rain subtly when sheltered under a roof or ruin archway.
            Drive::Rain => heard.rain * (1.0 - 0.52 * heard.sheltered),
            Drive::Wind => open * (1.0 - 0.55 * heard.sheltered) * 0.6,
            Drive::Cave => heard.under.max(indoor_gloom * 0.35),
            Drive::Crickets => open * (1.0 - heard.day) * (1.0 - heard.rain) * (1.0 - heard.site) * heard.foliage.max(0.25),
            Drive::Gas => heard.gas,
            Drive::Crystal => heard.crystal,
            Drive::Day => open * heard.day * (1.0 - indoor_gloom),
            Drive::Night => (open * (1.0 - heard.day)).max(open * indoor_gloom * 0.68),
            Drive::Deep => heard.under.max(indoor_gloom * 0.36),
            Drive::Rocket => if heard.rocket > 0.0 { 1.0 } else { 0.0 },
        };
        // (Music eases slower than the world's sounds; a rocket at once.)
        let rate = match bed.drive {
            Drive::Day | Drive::Night | Drive::Deep => 0.4,
            Drive::Rocket => 14.0,
            _ => 2.0,
        };
        bed.level += (want - bed.level) * (rate * dt).min(1.0);
        // Spatialized beds follow their actual source in the world.
        if let Some(mut tf) = tf {
            tf.translation = match bed.drive {
                Drive::Fire => c + heard.fire_at * 0.3,
                Drive::Gas => c + heard.gas_at * 0.45,
                Drive::Crystal => c + heard.crystal_at * 0.45,
                Drive::Rocket => heard.rocket_at,
                _ => c,
            }
            .extend(0.0);
        }
        if let Ok(mut v) = vols.get_effect_mut(effects) {
            let gain = bed.level * bed.volume;
            if (v.volume.linear() - gain).abs() > 1e-3 {
                v.volume = Volume::Linear(gain);
            }
        }
    }
}
