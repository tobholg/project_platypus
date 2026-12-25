//! Their chains: links that hang and swing from a cuff, pay out when
//! they're thrown and are drawn back in after, lie on the floor, part when
//! they've been struck enough, and fall where they're cut.

use super::*;
use crate::combat::{LiveBlade, LiveBlades};

/// Links in a chain as it hangs, cells apart; how hard it falls; what's
/// left on a cuff when it's parted.
pub(super) const LINKS: usize = 11;
pub(super) const LINK: f32 = 4.0;
const FALL: f32 = 300.0;
const STUB: usize = 3;
/// Drawn back in: so many links a tick.
const REEL: usize = 2;
/// One lies where it fell this long (s).
const LIES: f32 = 5.0;

/// A chain: its links, and where they were last tick (it swings).
#[derive(Clone, Debug)]
pub(super) struct Chain {
    pub pts: Vec<Vec2>,
    pub prev: Vec<Vec2>,
    /// What it'll still take before it parts; none left, it has.
    pub iron: f32,
    /// How much of it there is (ice grows back, link by link).
    pub grown: f32,
}

impl Default for Chain {
    fn default() -> Self {
        Chain { pts: Vec::new(), prev: Vec::new(), iron: 1.0, grown: 1.0 }
    }
}

impl Chain {
    pub fn whole(&self) -> bool {
        self.iron > 0.0 && self.grown >= 1.0
    }

    pub fn tip(&self) -> Vec2 {
        self.pts.last().copied().unwrap_or_default()
    }

    /// How many links hang when it's let hang.
    fn hangs(&self) -> usize {
        STUB + ((LINKS - STUB) as f32 * if self.iron > 0.0 { self.grown.clamp(0.0, 1.0) } else { 0.0 }) as usize
    }

    /// Let hang from `wrist`, a tick: falling, swinging, bunching on a floor
    /// under it (`solid`), what was paid out drawn back in.
    pub fn hang(&mut self, wrist: Vec2, solid: impl Fn(Vec2) -> bool) {
        let n = self.hangs();
        if self.pts.is_empty() || self.pts[0].distance(wrist) > 90.0 {
            self.pts = (0..n).map(|i| wrist - Vec2::Y * LINK * i as f32).collect();
            self.prev = self.pts.clone();
        }
        let len = self.pts.len();
        if len > n {
            self.pts.truncate(n.max(len.saturating_sub(REEL)));
        } else if len < n {
            self.pts.push(self.tip() - Vec2::Y * LINK * 0.5);
        }
        self.prev.resize(self.pts.len(), self.tip());
        self.fall(Some(wrist), solid);
    }

    fn fall(&mut self, held: Option<Vec2>, solid: impl Fn(Vec2) -> bool) {
        for i in 0..self.pts.len() {
            let v = (self.pts[i] - self.prev[i]) * 0.97;
            self.prev[i] = self.pts[i];
            self.pts[i] += v - Vec2::Y * FALL * DT * DT;
        }
        for _ in 0..7 {
            for i in 1..self.pts.len() {
                let d = self.pts[i] - self.pts[i - 1];
                let len = d.length().max(1e-4);
                let fix = d * (1.0 - LINK / len);
                if i == 1 && held.is_some() {
                    self.pts[i] -= fix;
                } else {
                    self.pts[i - 1] += fix * 0.5;
                    self.pts[i] -= fix * 0.5;
                }
            }
            if let Some(w) = held {
                self.pts[0] = w;
            }
        }
        // (A cuff in the rock: its chain's in there with it.)
        if held.is_some_and(&solid) {
            return;
        }
        for i in 0..self.pts.len() {
            let p = self.pts[i];
            if solid(p)
                && let Some(up) = (1..12).map(|k| p + Vec2::Y * k as f32).find(|&q| !solid(q))
            {
                self.pts[i] = up;
                // (It drags.)
                self.prev[i] = Vec2::new(up.x.lerp(self.prev[i].x, 0.4), up.y);
            }
        }
    }

    /// Drawn out from `a` to `b`, as many links as that takes; `way` off the
    /// line it goes, at 0..1 along it (cells).
    pub fn stretch(&mut self, a: Vec2, b: Vec2, way: impl Fn(f32) -> f32) {
        let n = ((a.distance(b) / LINK).ceil() as usize).clamp(2, 90) + 1;
        let side = (b - a).normalize_or(Vec2::X).perp();
        self.pts = (0..n)
            .map(|i| {
                let u = i as f32 / (n - 1) as f32;
                a.lerp(b, u) + side * way(u)
            })
            .collect();
        self.prev = self.pts.clone();
    }

    /// Laid out link by link (`at`: how far along it, in cells).
    pub fn lay(&mut self, n: usize, at: impl Fn(f32) -> Vec2) {
        self.pts = (0..n).map(|i| at(i as f32 * LINK)).collect();
        self.prev = self.pts.clone();
    }

    /// Parted at the cuff: what comes off it.
    pub fn part(&mut self) -> Fallen {
        self.iron = 0.0;
        let at = STUB.min(self.pts.len().saturating_sub(1));
        let (pts, prev) = (self.pts.split_off(at), self.prev.split_off(at));
        Fallen { chain: Chain { pts, prev, ..default() }, left: LIES, ice: false, held: None }
    }

    /// All of it, off one that's dead: held up still, so long.
    pub fn dropped(&mut self, held: f32, ice: bool) -> Fallen {
        let (pts, prev) = (std::mem::take(&mut self.pts), std::mem::take(&mut self.prev));
        Fallen { held: Some((pts[0], held)), chain: Chain { pts, prev, ..default() }, left: LIES + held, ice }
    }
}

/// The blade (nobody's of `me`) that meets a chain, and where.
pub(super) fn cut<'a>(blades: &'a LiveBlades, pts: &[Vec2], me: Entity) -> Option<(&'a LiveBlade, Vec2)> {
    pts.windows(2).find_map(|p| blades.meets(p[0], p[1], me))
}

/// A chain come off one of them.
#[derive(Clone, Debug)]
pub(super) struct Fallen {
    chain: Chain,
    left: f32,
    pub ice: bool,
    /// Not let go of yet: from where, for how long.
    held: Option<(Vec2, f32)>,
}

/// Those lying about.
#[derive(Resource, Default)]
pub(super) struct Lying(pub Vec<Fallen>);

pub(super) fn lie(mut lying: ResMut<Lying>, sim: Res<SimWorld>) {
    for f in &mut lying.0 {
        f.left -= DT;
        let from = f.held.map(|h| h.0);
        f.held = f.held.map(|(at, left)| (at, left - DT)).filter(|h| h.1 > 0.0);
        f.chain.fall(from, |p| solid_at(&sim, p));
    }
    lying.0.retain(|f| f.left > 0.0 && !f.chain.pts.is_empty());
}

/// The wraiths' chains, over the bodies.
#[derive(Resource)]
pub(super) struct ChainCanvas(Canvas);

impl Default for ChainCanvas {
    fn default() -> Self {
        ChainCanvas(Canvas::new("Wraith chains", 11.2))
    }
}

/// Iron, light and dark; and ice.
const IRON: [[u8; 3]; 3] = [[196, 176, 158], [122, 104, 96], [50, 42, 44]];
const COLD: [[u8; 3]; 3] = [[158, 176, 192], [88, 104, 124], [34, 42, 58]];
const ICE: [[u8; 3]; 3] = [[232, 253, 255], [124, 204, 236], [40, 110, 156]];

/// A chain, link by link: one flat to you, a ring you see through; the
/// next edge on. (`rimed`: the link's ice.) A spike at the end of it.
fn chain(px: &mut Pixels, pts: &[Vec2], metal: [[u8; 3]; 3], alpha: f32, rimed: impl Fn(usize) -> bool, spike: bool) {
    let a = (alpha.clamp(0.0, 1.0) * 255.0) as u8;
    let ink = |c: [u8; 3]| [c[0], c[1], c[2], a];
    let mut put = |p: Vec2, c: [u8; 3]| {
        let p = p.floor().as_ivec2();
        px.put(p.x, p.y, ink(c));
    };
    for (i, w) in pts.windows(2).enumerate() {
        let [light, mid, dark] = if rimed(i) { ICE } else { metal };
        let (p, q) = (w[0], w[1]);
        let along = (q - p).normalize_or(Vec2::NEG_Y);
        let side = if along.perp().y >= 0.0 { along.perp() } else { -along.perp() };
        let steps = (p.distance(q) * 1.4).ceil().max(2.0) as i32;
        for s in 0..=steps {
            let u = s as f32 / steps as f32;
            let at = p.lerp(q, u);
            if i % 2 == 0 {
                put(at + side * 1.2, light);
                put(at - side * 1.2, dark);
                if !(0.2..=0.8).contains(&u) {
                    put(at, mid);
                }
            } else {
                put(at + side * 0.5, mid);
                put(at - side * 0.5, dark);
            }
        }
    }
    let n = pts.len();
    if spike && n > 1 {
        // A hook of it, bent back.
        let [light, mid, dark] = if rimed(n - 2) { ICE } else { metal };
        let (tip, along) = (pts[n - 1], (pts[n - 1] - pts[n - 2]).normalize_or(Vec2::NEG_Y));
        let side = along.perp();
        for (x, y, c) in [(0.0, 0.0, mid), (1.0, 0.0, mid), (2.0, 0.0, light), (3.0, 0.4, light), (4.0, 1.2, light), (3.6, 2.2, mid), (2.6, 3.0, light), (1.4, 3.4, light), (1.0, -1.0, dark), (2.0, -1.0, dark), (3.0, -0.6, dark), (4.4, 0.2, dark)] {
            put(tip + along * x + side * y, c);
        }
    }
}

pub(super) fn draw(
    mut commands: Commands,
    mut canvas: ResMut<ChainCanvas>,
    mut images: ResMut<Assets<Image>>,
    camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>,
    wraiths: Query<(&Wraith, &Animator, &Kinematics)>,
    lying: Res<Lying>,
    mut sprites: CanvasSprites,
) {
    let Ok((cam, loader)) = camera.single() else { return };
    let any = !lying.0.is_empty() || wraiths.iter().any(|(w, ..)| w.alpha > 0.0 || !w.stones.is_empty());
    let Some(mut px) = canvas.0.frame(&mut commands, &mut images, &mut sprites, cam.translation().truncate(), loader.half_extent, any) else { return };
    for f in &lying.0 {
        chain(&mut px, &f.chain.pts, if f.ice { ICE } else { IRON }, f.left.min(1.0), |_| false, true);
    }
    for (w, anim, k) in &wraiths {
        for s in &w.stones {
            s.draw(&mut px);
        }
        if w.alpha <= 0.02 {
            continue;
        }
        // (The picture may be a pose on from the last tick: the first links
        // are drawn from where the wrist's seen to be.)
        let seen = hands_at(anim, k);
        let metal = if w.death == Death::Drowned { COLD } else { IRON };
        for (hand, c) in w.chains.iter().enumerate() {
            if c.pts.len() < 2 {
                continue;
            }
            let off = (seen[hand] - c.pts[0]).clamp_length_max(24.0);
            let pts: Vec<Vec2> = c.pts.iter().enumerate().map(|(i, p)| p + off * (1.0 - i as f32 / 4.0).max(0.0)).collect();
            let n = pts.len() - 1;
            // (The iron's more there than the shade.)
            chain(&mut px, &pts, metal, w.alpha * 1.3, |i| c.grown < 1.0 || hand == 0 && w.rimed(i as f32 / n as f32), c.whole());
        }
    }
}

/// A stone it's pulled down.
#[derive(Clone, Copy, Debug)]
pub(super) struct Stone {
    pub at: Vec2,
    pub vel: Vec2,
    pub size: f32,
}

impl Stone {
    fn draw(&self, px: &mut Pixels) {
        let r = self.size;
        let c = self.at.floor().as_ivec2();
        let e = r.ceil() as i32;
        for y in -e..=e {
            for x in -e..=e {
                // (Lopsided: each its own shape.)
                let k = (x as f32 + 0.35 * y as f32).abs() + y.abs() as f32 * 0.8;
                if k <= r * 1.25 {
                    let up = y as f32 - x as f32 * 0.4;
                    px.put(c.x + x, c.y + y, if k > r * 1.25 - 1.0 && up < 0.0 { [26, 25, 32, 255] } else if up > r * 0.4 { [122, 118, 124, 255] } else { [76, 73, 82, 255] });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_must_meet_a_link() {
        let mut world = World::new();
        let ghost = world.spawn_empty().id();
        let mut c = Chain::default();
        c.stretch(Vec2::ZERO, Vec2::new(80.0, 0.0), |u| (u * 6.0).sin() * 14.0);
        let who = world.spawn_empty().id();
        let mut blades = LiveBlades(vec![LiveBlade { who, cells: vec![Vec2::new(39.0, -14.0)], damage: 10.0, knock: 0.0, dir: Vec2::X }]);
        assert!(cut(&blades, &c.pts, ghost).is_none());
        blades.0[0].cells[0] = c.pts[9].midpoint(c.pts[10]);
        assert!(cut(&blades, &c.pts, ghost).is_some());
        assert!(cut(&blades, &c.pts, who).is_none());
    }

    #[test]
    fn it_pays_out_draws_in_and_parts() {
        let mut c = Chain::default();
        let open = |_: Vec2| false;
        c.hang(Vec2::ZERO, open);
        assert_eq!(c.pts.len(), LINKS);
        c.stretch(Vec2::ZERO, Vec2::new(120.0, 0.0), |_| 0.0);
        assert!(c.pts.windows(2).all(|p| p[0].distance(p[1]) <= LINK + 0.01));
        for _ in 0..60 {
            c.hang(Vec2::ZERO, open);
        }
        assert_eq!(c.pts.len(), LINKS);
        let off = c.part();
        assert!(!c.whole() && off.chain.pts.len() == LINKS - STUB && c.pts.len() == STUB);
        for _ in 0..60 {
            c.hang(Vec2::ZERO, open);
        }
        assert_eq!(c.pts.len(), STUB, "a parted chain doesn't grow back");
    }

    #[test]
    fn it_lies_on_a_floor() {
        let mut c = Chain::default();
        for _ in 0..240 {
            c.hang(Vec2::new(0.0, 20.0), |p| p.y < 0.0);
        }
        assert!(c.pts.iter().all(|p| p.y > -3.0), "{:?}", c.pts);
    }
}
