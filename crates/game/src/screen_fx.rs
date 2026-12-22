//! The screen's edges, telling how you are without shouting over the world.
//!
//! Three restrained, non-clashing channels with hard opacity caps:
//! 1. **Tunnel-vision corners** (`Tunnel`): dark navy closing in as breath
//!    runs low underwater, or a slow dried-burgundy breath at low health.
//! 2. **Active afflictions** (`Affliction` + `Frost`):
//!    - `Chilled` / frost gets its own delicate crystalline frosted-corner
//!      texture in pale icy silver-blue (distinct from drowning's dark navy).
//!    - Fire/heat, poison/venom, acid, and void share one outer-rim channel;
//!      when two afflictions overlap closely, the rim gently tides between
//!      their hues over ~2.2 s instead of stacking alpha sheets into brown mud.
//! 3. **Transient impulse** (`Impulse` + `ImpulseRim`): a brief dried-crimson
//!    kick when hurt, or a subtle muted-sage whisper while a potion heals you
//!    (yielding momentarily on a hit so red and green never clash).

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::creatures::body::elements::{Burning, CHILL_SECS, Chilled, Coated};
use crate::creatures::player::LocalPlayer;
use crate::creatures::{Harm, Health};

pub struct ScreenFxPlugin;

impl Plugin for ScreenFxPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Glows>().add_systems(Startup, setup).add_systems(Update, show);
    }
}

#[derive(Component)]
struct Edge(Kind);

/// Which visual channel this full-screen edge layer renders.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Tunnel,
    Affliction,
    Frost,
    Impulse,
    ImpulseRim,
}

/// Eased state for every channel (0..1).
#[derive(Resource, Default)]
struct Glows {
    hurt: f32,
    hurt_shown: f32,
    /// Brief crisp silver-steel edge flash when armour absorbs a hit.
    steel_hit: f32,
    steel_shown: f32,
    last_steel_damage: Option<u8>,
    heal: f32,
    heal_shown: f32,
    last_hp: Option<f32>,
    /// Low-health breath phase (0..1).
    beat: f32,
    /// Low-health intensity, eased.
    low: f32,
    /// Breath running low under liquid, eased.
    drown: f32,
    /// Ongoing elemental afflictions, eased.
    heat: f32,
    frost: f32,
    poison: f32,
    acid: f32,
    void: f32,
    /// Slow cross-tide phase (radians) when two afflictions overlap.
    tide: f32,
}

/// Low health: below this share of max HP the corners breathe dark burgundy.
const LOW: f32 = 0.30;
/// Low-health pulse period (seconds per breath, slow to faster near death).
const PULSE_SLOW: f32 = 2.6;
const PULSE_FAST: f32 = 1.8;
/// Soft band and crisp rim depths (shares of viewport height).
const BAND: f32 = 0.105;
const RIM: f32 = 0.042;
/// Tunnel-vision corner reach (drowning / low HP).
const TUNNEL: f32 = 0.24;
/// Hard alpha cap for ongoing elemental rim tints so overlapping effects
/// stay atmospheric and never muddy or obscure the screen.
const AFFLICTION_CAP: f32 = 0.25;

/// Smooth outer-edge vignette `band` deep (share of viewport height).
fn vignette(band: f32) -> Image {
    let (w, h) = (320u32, 180u32);
    let aspect = w as f32 / h as f32;
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            let (ex, ey) = (fx.min(1.0 - fx) * aspect, fy.min(1.0 - fy));
            let d = (ex.powf(-3.0) + ey.powf(-3.0)).powf(-1.0 / 3.0);
            let t = (1.0 - d / band.max(1e-3)).clamp(0.0, 1.0);
            let a = t * t * (3.0 - 2.0 * t);
            px.extend([255, 255, 255, (a * 255.0) as u8]);
        }
    }
    let mut image = Image::new(Extent3d { width: w, height: h, depth_or_array_layers: 1 }, TextureDimension::D2, px, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    image.sampler = ImageSampler::linear();
    image
}

/// Corner-weighted tunnel-vision vignette for drowning & low health.
fn tunnel_vignette(depth: f32) -> Image {
    let (w, h) = (320u32, 180u32);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let nx = ((x as f32 + 0.5) / w as f32 - 0.5) * 2.0;
            let ny = ((y as f32 + 0.5) / h as f32 - 0.5) * 2.0;
            // Elliptical radial distance from screen center: corners reach ~1.41,
            // mid-edges reach 1.0, so vision closes softly from the corners first.
            let r = (nx * nx + ny * ny).sqrt();
            let inner = (1.0 - depth).clamp(0.4, 0.95);
            let t = ((r - inner) / (1.42 - inner)).clamp(0.0, 1.0);
            let a = t * t * (3.0 - 2.0 * t);
            px.extend([255, 255, 255, (a * 255.0) as u8]);
        }
    }
    let mut image = Image::new(Extent3d { width: w, height: h, depth_or_array_layers: 1 }, TextureDimension::D2, px, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    image.sampler = ImageSampler::linear();
    image
}

/// Smooth 2D value noise for crystalline frost tendrils.
fn hash2(x: i32, y: i32) -> f32 {
    let h = platypus_sim::rng::hash(&[x as u64, y as u64, 0xF2057]);
    (h & 0xFFFF) as f32 / 65535.0
}

fn value_noise(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - ix as f32, y - iy as f32);
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let a = hash2(ix, iy);
    let b = hash2(ix + 1, iy);
    let c = hash2(ix, iy + 1);
    let d = hash2(ix + 1, iy + 1);
    (a + (b - a) * ux) + ((c + (d - c) * ux) - (a + (b - a) * ux)) * uy
}

/// Delicate crystalline frosted-corner mask for `Chilled`: creeps into the
/// four corners with faint faceted ice needles and a wispy pale edge trace.
fn frost_vignette() -> Image {
    let (w, h) = (320u32, 180u32);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let fx = (x as f32 + 0.5) / w as f32;
            let fy = (y as f32 + 0.5) / h as f32;
            let nx = (fx - 0.5) * 2.0;
            let ny = (fy - 0.5) * 2.0;
            // Distance from screen center (strongest in the four corners).
            let r = (nx * nx + ny * ny).sqrt();
            // Radial crystal needles fanning inward from the corners.
            let angle = ny.abs().atan2(nx.abs());
            let needle = value_noise(angle * 11.0, r * 6.0) * 0.65 + value_noise(fx * 34.0, fy * 20.0) * 0.35;
            // Corner rime reaches inward along crystalline streaks.
            let corner_reach = 0.90 - needle * 0.22;
            let corner = ((r - corner_reach) / (1.42 - corner_reach)).clamp(0.0, 1.0);
            let corner = corner * corner * (3.0 - 2.0 * corner);
            // Very thin wispy rim along the outer border.
            let edge_d = fx.min(1.0 - fx).min(fy.min(1.0 - fy));
            let rim = (1.0 - edge_d / 0.045).clamp(0.0, 1.0);
            let rim = rim * rim * (0.45 + 0.55 * needle);
            // Crisp specular ice glints inside the frosted corners.
            let facet = value_noise(fx * 58.0 + needle * 2.0, fy * 34.0 - needle * 2.0);
            let frost_alpha = (corner * (0.65 + 0.45 * facet)).max(rim * 0.55).clamp(0.0, 1.0);
            // Subtle white-ice highlight on crystal ridges, pale cyan-white elsewhere.
            let glint = (facet * facet * corner).clamp(0.0, 1.0);
            let r_ch = (210.0 + 45.0 * glint).min(255.0) as u8;
            let g_ch = (238.0 + 17.0 * glint).min(255.0) as u8;
            let b_ch = 255u8;
            px.extend([r_ch, g_ch, b_ch, (frost_alpha * 255.0) as u8]);
        }
    }
    let mut image = Image::new(Extent3d { width: w, height: h, depth_or_array_layers: 1 }, TextureDimension::D2, px, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    image.sampler = ImageSampler::linear();
    image
}

fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let soft = images.add(vignette(BAND));
    let rim = images.add(vignette(RIM));
    let tunnel = images.add(tunnel_vignette(TUNNEL));
    let frost = images.add(frost_vignette());
    for (kind, image) in [
        (Kind::Tunnel, tunnel),
        (Kind::Affliction, soft.clone()),
        (Kind::Frost, frost),
        (Kind::Impulse, soft),
        (Kind::ImpulseRim, rim),
    ] {
        commands.spawn((
            Edge(kind),
            ImageNode::new(image).with_color(Color::NONE).with_mode(bevy::ui::widget::NodeImageMode::Stretch),
            Node { position_type: PositionType::Absolute, left: Val::Px(0.0), right: Val::Px(0.0), top: Val::Px(0.0), bottom: Val::Px(0.0), ..default() },
            GlobalZIndex(-50),
            bevy::ui::FocusPolicy::Pass,
        ));
    }
}

/// Resolve one or more simultaneous ongoing afflictions into a single clean,
/// non-muddying rim color + bounded alpha. When two afflictions have comparable
/// strength, the hue tides smoothly between them instead of mixing into brown.
fn resolve_affliction(entries: [([f32; 3], f32); 4], tide: f32) -> Color {
    let mut active: Vec<([f32; 3], f32)> = entries.into_iter().filter(|&(_, a)| a > 0.004).collect();
    if active.is_empty() {
        return Color::NONE;
    }
    active.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (c0, a0) = active[0];
    let (rgb, alpha) = if let Some(&(c1, a1)) = active.get(1)
        && a1 * 2.2 > a0
    {
        // Smoothly tide between the two active afflictions (biased toward the stronger one).
        let ratio = (a1 / (a0 + a1)).clamp(0.15, 0.5);
        let wave = 0.5 - 0.5 * tide.cos();
        let w = (wave * ratio * 1.85).clamp(0.0, 1.0);
        // Smoothstep the transition so each hue reads clearly at the crests of the tide.
        let s = w * w * (3.0 - 2.0 * w);
        let rgb = [c0[0] + (c1[0] - c0[0]) * s, c0[1] + (c1[1] - c0[1]) * s, c0[2] + (c1[2] - c0[2]) * s];
        (rgb, a0.max(a1).min(AFFLICTION_CAP))
    } else {
        (c0, a0.min(AFFLICTION_CAP))
    };
    Color::srgba(rgb[0], rgb[1], rgb[2], alpha)
}

/// Resolve transient hit flash (Red Heart or Steel Heart) vs healing whisper
/// so crimson, steel-silver, and green never mix into muddy hues.
fn resolve_impulse(hurt_shown: f32, steel_shown: f32, heal_shown: f32) -> (Color, Color) {
    let hurt = hurt_shown.clamp(0.0, 1.0);
    let steel = steel_shown.clamp(0.0, 1.0);
    let heal = heal_shown.clamp(0.0, 1.0);
    // Hollow Knight-style hit impact vignette: punchy dark-crimson outer band
    // with a sharp crimson rim that momentarily takes priority over steel/heal glow.
    if hurt > 0.03 {
        let band = Color::srgba(0.68, 0.04, 0.05, hurt * 0.44);
        let rim = Color::srgba(0.84, 0.08, 0.07, hurt * 0.36);
        return (band, rim);
    }
    // Steel Heart deflection/absorption: crisp silver-steel edge glint.
    if steel > 0.03 {
        let band = Color::srgba(0.72, 0.80, 0.94, steel * 0.32);
        let rim = Color::srgba(0.86, 0.92, 1.0, steel * 0.30);
        return (band, rim);
    }
    if heal > 0.005 {
        let yield_k = (1.0 - hurt.max(steel) / 0.03).clamp(0.0, 1.0);
        let band_a = 0.14 * heal * heal * yield_k;
        let rim_a = 0.21 * (1.0 - (1.0 - heal).powi(3)) * yield_k;
        let band = Color::srgba(0.22, 0.68, 0.36, band_a);
        let rim = Color::srgba(0.30, 0.78, 0.44, rim_a);
        return (band, rim);
    }
    (Color::NONE, Color::NONE)
}

type You<'a> = (
    &'a Health,
    Option<&'a crate::potion::Mending>,
    Option<&'a crate::creatures::body::signs::Signs>,
    Option<&'a crate::breath::Breath>,
    Option<&'a Burning>,
    Option<&'a Chilled>,
    Option<&'a Coated>,
);

fn ease(cur: &mut f32, want: f32, dt: f32, rise: f32, fall: f32) {
    let tau = if want > *cur { rise } else { fall };
    *cur += (want - *cur) * (1.0 - (-dt / tau).exp());
}

fn show(time: Res<Time<Real>>, mut glows: ResMut<Glows>, player: Query<You, With<LocalPlayer>>, mut edges: Query<(&Edge, &mut ImageNode)>) {
    let dt = time.delta_secs().min(0.1);
    let Ok((h, mending, signs, held, burning, chilled, coated)) = player.single() else {
        // No live body. Clear the last hit and elemental overlays.
        *glows = Glows::default();
        for (_, mut img) in &mut edges {
            img.color = Color::NONE;
        }
        return;
    };
    let alive = h.hp > 0.0;
    let t = time.elapsed_secs();

    // 1. Transient hit (Red Heart or Steel Heart) & heal impulses.
    if let Some(was) = glows.last_hp
        && was - h.hp >= 0.5
        && alive
    {
        let frac = (was - h.hp) / h.max.max(1.0);
        // Punchy Hollow Knight hit shock: 1 heart hits ~0.72, 2+ hearts saturate 1.0.
        glows.hurt = (glows.hurt + 0.46 + 1.5 * frac).min(1.0);
    }
    glows.last_hp = Some(h.hp);
    let cur_sd = h.hearts.as_ref().map_or(0, |p| p.steel_damage);
    if let Some(was_sd) = glows.last_steel_damage
        && cur_sd > was_sd
        && alive
    {
        glows.steel_hit = (glows.steel_hit + 0.78).min(1.0);
    }
    glows.last_steel_damage = Some(cur_sd);
    let hurt_target = glows.hurt;
    ease(&mut glows.hurt_shown, hurt_target, dt, 0.022, 0.16);
    glows.hurt *= (-dt / 0.34).exp();
    let steel_target = glows.steel_hit;
    ease(&mut glows.steel_shown, steel_target, dt, 0.02, 0.12);
    glows.steel_hit *= (-dt / 0.22).exp();

    glows.heal = if alive { mending.map_or(0.0, |m| (m.left / m.total.max(0.01)).clamp(0.0, 1.0)) } else { 0.0 };
    glows.heal_shown = if glows.heal > glows.heal_shown {
        glows.heal_shown + (glows.heal - glows.heal_shown) * (1.0 - (-dt / 0.06).exp())
    } else {
        glows.heal
    };

    // 2. Tunnel-vision corners (low health & drowning).
    let share = h.hp / h.max.max(1.0);
    let low_k = if alive && share < LOW { (LOW - share) / LOW } else { 0.0 };
    let period = PULSE_SLOW + (PULSE_FAST - PULSE_SLOW) * low_k;
    glows.beat = (glows.beat + dt / period).fract();
    let want_low = if low_k > 0.0 { 0.09 + 0.16 * low_k } else { 0.0 };
    ease(&mut glows.low, want_low, dt, 0.4, 0.45);
    let breath = 0.5 - 0.5 * (glows.beat * std::f32::consts::TAU).cos();
    let low = glows.low * (0.60 + 0.40 * breath);

    let want_drown = held
        .filter(|b| b.under && alive)
        .map_or(0.0, |b| ((0.45 - b.share()) / 0.45).clamp(0.0, 1.0));
    ease(&mut glows.drown, want_drown, dt, 0.28, 0.35);
    let drown = glows.drown * 0.78;

    // Brief Hollow Knight-style dark corner shock squeeze when struck!
    let hit_squeeze = (glows.hurt_shown * 0.48).max(glows.steel_shown * 0.22);
    let tunnel_color = if drown > 0.005 || low > 0.005 || hit_squeeze > 0.01 {
        let total = drown + low + hit_squeeze;
        let dw = drown / total;
        let lw = low / total;
        let hw = hit_squeeze / total;
        let r = 0.015 * dw + 0.28 * lw + 0.12 * hw;
        let g = 0.045 * dw + 0.015 * lw + 0.01 * hw;
        let b = 0.15 * dw + 0.02 * lw + 0.02 * hw;
        Color::srgba(r, g, b, drown.max(low).max(hit_squeeze).min(0.80))
    } else {
        Color::NONE
    };

    // 3. Elemental afflictions (frost on its own crystalline corner mask;
    //    heat, poison, acid, void on one shared non-muddying rim channel).
    let want_heat = if alive {
        let b = burning.map_or(0.0, |b| b.share.clamp(0.0, 1.0));
        let s = signs.map_or(0.0, |s| s.heat());
        b.max(s)
    } else {
        0.0
    };
    let want_frost = if alive {
        let c = chilled.map_or(0.0, |c| (c.cold * (c.left / CHILL_SECS).clamp(0.0, 1.0).sqrt()).clamp(0.0, 1.0));
        let s = signs.map_or(0.0, |s| s.felt(Harm::Frost));
        c.max(s)
    } else {
        0.0
    };
    let want_poison = if alive {
        let c = coated.map_or(0.0, |c| c.share("venom").max(c.share("scorpion_venom")));
        let s = signs.map_or(0.0, |s| s.felt(Harm::Poison));
        c.max(s)
    } else {
        0.0
    };
    let want_acid = if alive {
        let c = coated.map_or(0.0, |c| c.share("acid"));
        let s = signs.map_or(0.0, |s| s.felt(Harm::Acid));
        c.max(s)
    } else {
        0.0
    };
    let want_void = if alive { signs.map_or(0.0, |s| s.felt(Harm::Void)) } else { 0.0 };

    ease(&mut glows.heat, want_heat, dt, 0.15, 0.45);
    ease(&mut glows.frost, want_frost, dt, 0.14, 0.55);
    ease(&mut glows.poison, want_poison, dt, 0.18, 0.50);
    ease(&mut glows.acid, want_acid, dt, 0.12, 0.40);
    ease(&mut glows.void, want_void, dt, 0.15, 0.50);

    // Advance overlap tide slowly (~2.2 s cycle).
    glows.tide = (glows.tide + dt * std::f32::consts::TAU / 2.2) % std::f32::consts::TAU;

    let heat_a = glows.heat * 0.23 * (0.86 + 0.14 * (t * 5.3).sin() * (t * 2.1).sin());
    let poison_a = glows.poison * 0.22 * (0.78 + 0.22 * (t * 2.6).sin());
    let acid_a = glows.acid * 0.20 * (0.80 + 0.20 * (t * 7.8).sin());
    let void_a = glows.void * 0.24 * (0.84 + 0.16 * (t * 3.1).sin());

    let affliction_color = resolve_affliction(
        [
            ([0.88, 0.30, 0.05], heat_a),   // Fire / ember-amber
            ([0.46, 0.14, 0.56], poison_a), // Poison / bruised plum-violet
            ([0.48, 0.72, 0.10], acid_a),   // Acid / sharp chartreuse
            ([0.24, 0.08, 0.44], void_a),   // Void / deep abyssal indigo
        ],
        glows.tide,
    );

    let frost_a = glows.frost * 0.26 * (0.90 + 0.10 * (t * 1.9).sin());
    let frost_color = if frost_a > 0.004 { Color::srgba(0.72, 0.89, 1.0, frost_a) } else { Color::NONE };

    let (impulse_band, impulse_rim) = resolve_impulse(glows.hurt_shown, glows.steel_shown, glows.heal_shown);

    for (edge, mut img) in &mut edges {
        img.color = match edge.0 {
            Kind::Tunnel => tunnel_color,
            Kind::Affliction => affliction_color,
            Kind::Frost => frost_color,
            Kind::Impulse => impulse_band,
            Kind::ImpulseRim => impulse_rim,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_afflictions_stay_within_opacity_cap_and_tide_cleanly() {
        let fire = [0.88, 0.30, 0.05];
        let poison = [0.46, 0.14, 0.56];
        let entries = [(fire, 0.22), (poison, 0.21), ([0.0; 3], 0.0), ([0.0; 3], 0.0)];

        // At tide = 0, primary hue (fire) leads cleanly without exceeding AFFLICTION_CAP.
        let c0 = resolve_affliction(entries, 0.0).to_srgba();
        assert!((c0.red - fire[0]).abs() < 0.02, "primary hue at tide trough: {c0:?}");
        assert!(c0.alpha <= AFFLICTION_CAP + 1e-4, "bounded opacity: {}", c0.alpha);

        // At tide = PI, hue shifts cleanly toward secondary (poison), still capped.
        let c1 = resolve_affliction(entries, std::f32::consts::PI).to_srgba();
        assert!(c1.blue > c0.blue + 0.25, "tides toward poison hue at crest: {c0:?} -> {c1:?}");
        assert!(c1.alpha <= AFFLICTION_CAP + 1e-4, "bounded opacity: {}", c1.alpha);
    }

    #[test]
    fn hit_impulse_yields_heal_glow_so_red_and_green_never_clash() {
        let (band, rim) = resolve_impulse(0.6, 0.4, 0.9);
        let b = band.to_srgba();
        let r = rim.to_srgba();
        assert!(b.red > b.green * 4.0, "crimson takes over during hit flash: {b:?}");
        assert!(b.alpha <= 0.45 && r.alpha <= 0.37, "bounded punchy hit opacity: {b:?}, {r:?}");

        let (steel_b, steel_r) = resolve_impulse(0.0, 0.75, 0.9);
        let sb = steel_b.to_srgba();
        let sr = steel_r.to_srgba();
        assert!(sb.blue > sb.red && sr.blue >= sr.red, "cool silver-steel rim on armor hit: {sb:?}, {sr:?}");

        let (heal_b, heal_r) = resolve_impulse(0.0, 0.0, 1.0);
        let hb = heal_b.to_srgba();
        let hr = heal_r.to_srgba();
        assert!(hb.green > hb.red * 2.0, "muted sage during pure heal: {hb:?}");
        assert!(hb.alpha <= 0.15 && hr.alpha <= 0.22, "subtle heal opacity: {hb:?}, {hr:?}");
    }
}
