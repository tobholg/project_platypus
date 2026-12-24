//! Conversations. Someone speaks; so do you; and between, now and then,
//! it's told what there is to see (narration, nobody's words). Each is a file
//! (`assets/data/talk/`): who's in it, and its parts, each a few lines and
//! then what you can say to them, which leads to another part.
//!
//! What's said is set down one line at a time in a column at the right of
//! the screen (`converse/panel.rs`), the speaker's portrait (a painting,
//! `assets/portraits/`) standing beside it. The world goes on; nothing in
//! it hurts you while you talk.
//!
//! Begun by a `Begin`; `Ended` says it's over. What a part does (`Does`)
//! it does as it's come to; what the whole does (`leaves`) it does however
//! it's left: walked away from, or cut short.

pub(crate) mod panel;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use bevy::prelude::*;
use serde::Deserialize;

use crate::combat::Invulnerable;
use crate::creatures::player::LocalPlayer;
use crate::creatures::{Health, Kinematics};
use crate::data::{data_path, load_ron};
use crate::hands::items::{Inventory, Items, Stack};
use crate::progress::Progress;

/// Who can speak in it.
#[derive(Clone, Debug, Deserialize)]
pub struct Who {
    pub name: String,
    pub color: (u8, u8, u8),
    /// Their painting (`assets/portraits/<this>.png`). None: whoever's
    /// painting is up stays up.
    #[serde(default)]
    pub portrait: Option<String>,
}

/// When something's said, or can be.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub enum If {
    #[default]
    Always,
    /// So when it began (`Begin::is`).
    Is(String),
    /// Noted of the player (`Does::Note`), or a milestone reached.
    Done(String),
    /// A part that's been come to, this time.
    Heard(String),
    Not(Box<If>),
    All(Vec<If>),
    Any(Vec<If>),
}

#[derive(Clone, Debug, Deserialize)]
pub struct Line {
    /// Who says it; nobody (left out): it's narration.
    #[serde(default)]
    pub who: String,
    pub says: String,
    #[serde(default)]
    pub when: If,
}

/// Something you can say.
#[derive(Clone, Debug, Deserialize)]
pub struct Ask {
    pub say: String,
    /// The part it leads to; none: that's the end of it.
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub when: If,
    /// Can be said again (else it's gone once it's said).
    #[serde(default)]
    pub again: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub enum Does {
    /// So many of an item, into the pack.
    Give(String, u32),
    /// Noted of the player, for good (`Progress::done`).
    Note(String),
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Part {
    pub says: Vec<Line>,
    pub asks: Vec<Ask>,
    /// Nothing to say: on to this part; none: the end.
    pub then: Option<String>,
    pub does: Vec<Does>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Script {
    pub who: BTreeMap<String, Who>,
    /// The part it begins with.
    pub start: String,
    pub parts: BTreeMap<String, Part>,
    /// Done when it's over, however it's left.
    #[serde(default)]
    pub leaves: Vec<Does>,
}

/// What's known, to say what can be said.
#[derive(Clone, Copy)]
pub struct Known<'a> {
    pub is: &'a HashSet<String>,
    pub done: &'a BTreeSet<String>,
}

/// What it's waiting for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waits {
    /// The next line.
    Next,
    /// You, to say something (`Talk::asks`).
    You,
    /// To be left.
    Over,
}

/// A conversation, as far as it's got.
pub struct Talk {
    script: Arc<Script>,
    part: String,
    line: usize,
    heard: HashSet<String>,
    said: HashSet<(String, usize)>,
    /// Parts come to whose doings aren't done yet.
    owed: Vec<Does>,
}

impl Talk {
    pub fn new(script: Arc<Script>) -> Self {
        let start = script.start.clone();
        let mut t = Talk { script, part: String::new(), line: 0, heard: HashSet::new(), said: HashSet::new(), owed: Vec::new() };
        t.go(start);
        t
    }

    fn go(&mut self, part: String) {
        self.owed.extend(self.script.parts.get(&part).into_iter().flat_map(|p| p.does.iter().cloned()));
        self.heard.insert(part.clone());
        self.part = part;
        self.line = 0;
    }

    fn holds(&self, when: &If, k: Known) -> bool {
        match when {
            If::Always => true,
            If::Is(s) => k.is.contains(s),
            If::Done(s) => k.done.contains(s),
            If::Heard(s) => self.heard.contains(s),
            If::Not(w) => !self.holds(w, k),
            If::All(w) => w.iter().all(|w| self.holds(w, k)),
            If::Any(w) => w.iter().any(|w| self.holds(w, k)),
        }
    }

    /// Past what isn't said this time, to what is (or the part's end).
    fn settle(&mut self, k: Known) {
        let script = self.script.clone();
        // (No further than there are parts: a ring of silent ones ends.)
        for _ in 0..=script.parts.len() {
            let Some(p) = script.parts.get(&self.part) else { return };
            while p.says.get(self.line).is_some_and(|l| !self.holds(&l.when, k)) {
                self.line += 1;
            }
            if self.line < p.says.len() || self.asks(k).next().is_some() {
                return;
            }
            let Some(to) = p.then.clone() else { return };
            self.go(to);
        }
    }

    pub fn waits(&mut self, k: Known) -> Waits {
        self.settle(k);
        let more = self.script.parts.get(&self.part).is_some_and(|p| self.line < p.says.len());
        if more {
            Waits::Next
        } else if self.asks(k).next().is_some() {
            Waits::You
        } else {
            Waits::Over
        }
    }

    /// The next line, if that's what it's waiting for.
    pub fn next(&mut self, k: Known) -> Option<Line> {
        (self.waits(k) == Waits::Next).then(|| {
            self.line += 1;
            self.script.parts[&self.part].says[self.line - 1].clone()
        })
    }

    /// What you can say now (which of the part's it is, and the words).
    pub fn asks(&self, k: Known) -> impl Iterator<Item = (usize, &Ask)> {
        let asks = self.script.parts.get(&self.part).map_or(&[][..], |p| &p.asks);
        asks.iter().enumerate().filter(move |(i, a)| (a.again || !self.said.contains(&(self.part.clone(), *i))) && self.holds(&a.when, k))
    }

    /// Say the nth of what you can: the words; whether it goes on.
    pub fn say(&mut self, n: usize, k: Known) -> Option<(String, bool)> {
        let (i, a) = self.asks(k).nth(n).map(|(i, a)| (i, a.clone()))?;
        self.said.insert((self.part.clone(), i));
        let on = a.to.is_some();
        if let Some(to) = a.to {
            self.go(to);
        }
        Some((a.say, on))
    }

    pub fn who(&self, id: &str) -> Option<&Who> {
        self.script.who.get(id)
    }
}

/// Talk with someone: which conversation, with whom (it ends if they go),
/// and what's so (`If::Is`).
#[derive(Message, Clone, Debug)]
pub struct Begin {
    pub id: String,
    pub with: Option<Entity>,
    pub is: Vec<String>,
}

/// It's over (with whom).
#[derive(Message, Clone, Debug)]
pub struct Ended {
    pub with: Option<Entity>,
}

/// Something set down in the column.
#[derive(Clone, Debug)]
pub(crate) enum Entry {
    Said { who: String, says: String },
    You(String),
    /// What's come of it ("Lady Elspeth's ring").
    Gained(String),
}

pub(crate) struct Open {
    pub(crate) id: String,
    with: Option<Entity>,
    is: HashSet<String>,
    pub(crate) talk: Talk,
    pub(crate) log: Vec<Entry>,
    /// How many of them came with the last press.
    pub(crate) fresh: usize,
    /// Whose painting's up.
    pub(crate) face: Option<String>,
    pub(crate) waits: Waits,
}

/// The conversation you're in, if you are.
#[derive(Resource, Default)]
pub struct Converse {
    pub(crate) open: Option<Open>,
}

impl Converse {
    pub fn talking(&self) -> bool {
        self.open.is_some()
    }
    /// What it's waiting for (a scenario's to press).
    pub fn waits(&self) -> Option<Waits> {
        self.open.as_ref().map(|o| o.waits)
    }
}

/// What's been pressed (`panel::capture`, and its buttons).
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub(crate) enum Press {
    On,
    Say(usize),
    Leave,
}

pub struct ConversePlugin;

impl Plugin for ConversePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Converse>()
            .add_message::<Begin>()
            .add_message::<Ended>()
            .add_message::<Press>()
            .add_systems(Update, (begin, turn, unhurt, unhunted).chain());
        panel::install(app);
    }
}

fn begin(mut begun: MessageReader<Begin>, mut c: ResMut<Converse>, mut pack: ResMut<crate::hands::InventoryOpen>, mut press: MessageWriter<Press>, mut ended: MessageWriter<Ended>) {
    for b in begun.read() {
        if c.open.is_some() {
            continue;
        }
        let path = data_path(&format!("talk/{}.ron", b.id));
        match load_ron::<Script>(&path) {
            Ok(script) => {
                info!("converse: {} begun, {:?}", b.id, b.is);
                let talk = Talk::new(Arc::new(script));
                c.open = Some(Open { id: b.id.clone(), with: b.with, is: b.is.iter().cloned().collect(), talk, log: Vec::new(), fresh: 0, face: None, waits: Waits::Next });
                press.write(Press::On);
                pack.0 = false;
            }
            Err(e) => {
                error!("converse: {e}");
                ended.write(Ended { with: b.with });
            }
        }
    }
}

/// Walked this far off (cells), it's over.
const FAR: f32 = 260.0;

#[allow(clippy::too_many_arguments)]
fn turn(
    mut commands: Commands,
    mut c: ResMut<Converse>,
    mut presses: MessageReader<Press>,
    mut ended: MessageWriter<Ended>,
    items: Option<Res<Items>>,
    dying: Res<crate::death::Dying>,
    bodies: Query<&Kinematics>,
    mut player: Query<(&Kinematics, &mut Progress, &mut Inventory), With<LocalPlayer>>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
) {
    let presses: Vec<Press> = presses.read().copied().collect();
    if c.open.is_none() {
        return;
    }
    let Ok((k, mut progress, mut inv)) = player.single_mut() else { return };
    let gone = dying.0.is_some() || c.open.as_ref().and_then(|o| o.with).is_some_and(|w| bodies.get(w).map_or(true, |b| b.body.pos.distance(k.body.pos) > FAR));
    let mut left = gone;
    for p in presses {
        let Some(o) = c.open.as_mut().filter(|_| !left) else { break };
        let done = progress.done.clone();
        let is = o.is.clone();
        let known = Known { is: &is, done: &done };
        let from = o.log.len();
        match (p, o.waits) {
            (Press::Leave, _) => left = true,
            (Press::On, Waits::Over) => left = true,
            (Press::On, Waits::Next) => {}
            (Press::Say(n), Waits::You) => match o.talk.say(n, known) {
                Some((words, on)) => {
                    o.log.push(Entry::You(words));
                    left = !on;
                }
                None => continue,
            },
            _ => continue,
        }
        if !left && let Some(l) = o.talk.next(known) {
            if let Some(face) = o.talk.who(&l.who).and_then(|w| w.portrait.clone()) {
                o.face = Some(face);
            }
            info!("converse: {}: {}", l.who, l.says);
            o.log.push(Entry::Said { who: l.who, says: l.says });
            sounds.write(crate::sound::PlaySound::direct("page").volume(0.5));
        }
        let owed = std::mem::take(&mut o.talk.owed);
        let gained = give(&mut commands, &owed, items.as_deref(), k.body.pos, &mut progress, &mut inv);
        o.log.extend(gained.into_iter().map(Entry::Gained));
        o.waits = o.talk.waits(known);
        o.fresh = o.log.len() - from;
    }
    if left && let Some(o) = c.open.take() {
        info!("converse: {} over", o.id);
        let leaves = o.talk.script.leaves.clone();
        give(&mut commands, &leaves, items.as_deref(), k.body.pos, &mut progress, &mut inv);
        ended.write(Ended { with: o.with });
    }
}

/// What's come of it, done: the names of what's been given.
fn give(commands: &mut Commands, does: &[Does], items: Option<&Items>, at: Vec2, progress: &mut Progress, inv: &mut Inventory) -> Vec<String> {
    let mut gained = Vec::new();
    for d in does {
        match d {
            Does::Note(id) => {
                progress.done.insert(id.clone());
            }
            Does::Give(id, n) => {
                let Some((items, item)) = items.and_then(|i| Some((i, i.id(id)?))) else {
                    warn!("converse: no such item `{id}`");
                    continue;
                };
                let stack = Stack::new(item, n * items.unit(item));
                let over = inv.add_to_pack(items, stack, crate::hands::items::HOTBAR * crate::hands::items::BARS);
                if over > 0 {
                    crate::hands::spawn_drop(commands, items, at, Stack { count: over, ..stack });
                }
                gained.push(items.def(item).name.clone());
            }
        }
    }
    gained
}

/// Nor does anything hunt you: what was after you loses you, and looks
/// about, till you've done.
fn unhunted(c: Res<Converse>, mut hushed: Local<bool>, mut player: Query<&mut crate::creatures::Team, With<LocalPlayer>>) {
    use crate::creatures::Team;
    let Ok(mut team) = player.single_mut() else { return };
    if c.talking() && *team == Team::Player {
        *hushed = true;
        *team = Team::Neutral;
    } else if !c.talking() && std::mem::take(&mut *hushed) {
        *team = Team::Player;
    }
}

/// Nothing hurts you while you talk, nor for a moment after.
fn unhurt(mut commands: Commands, c: Res<Converse>, mut player: Query<(Entity, &Health, Option<&mut Invulnerable>), With<LocalPlayer>>) {
    if !c.talking() {
        return;
    }
    let Ok((e, h, inv)) = player.single_mut() else { return };
    match inv {
        Some(mut i) if !i.dodge => i.left = i.left.max(0.6),
        _ => {
            commands.entity(e).insert(Invulnerable { left: 0.6, hp: h.hp, dodge: false });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scripts() -> Vec<(String, Script)> {
        std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/data/talk"))
            .unwrap()
            .map(|f| f.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "ron"))
            .map(|p| (p.file_stem().unwrap().to_string_lossy().into_owned(), load_ron(&p).unwrap_or_else(|e| panic!("{e}"))))
            .collect()
    }

    fn flags(w: &If, is: &mut BTreeSet<String>, heard: &mut BTreeSet<String>) {
        match w {
            If::Is(s) => {
                is.insert(s.clone());
            }
            If::Heard(s) => {
                heard.insert(s.clone());
            }
            If::Not(w) => flags(w, is, heard),
            If::All(w) | If::Any(w) => w.iter().for_each(|w| flags(w, is, heard)),
            If::Always | If::Done(_) => {}
        }
    }

    fn founds(w: &If, done: &mut BTreeSet<String>) {
        match w {
            If::Done(s) => drop(done.insert(s.clone())),
            If::Not(w) => founds(w, done),
            If::All(w) | If::Any(w) => w.iter().for_each(|w| founds(w, done)),
            If::Always | If::Is(_) | If::Heard(_) => {}
        }
    }

    #[test]
    fn everything_a_conversation_names_is_there() {
        let items = crate::hands::items::test_items();
        let all = scripts();
        assert!(all.iter().any(|(id, _)| id == "ghost_bride"));
        for (id, s) in &all {
            assert!(s.parts.contains_key(&s.start), "{id}: starts nowhere");
            for w in s.who.values() {
                if let Some(p) = &w.portrait {
                    let path = format!("{}/../../assets/portraits/{p}.png", env!("CARGO_MANIFEST_DIR"));
                    assert!(std::path::Path::new(&path).exists(), "{id}: no painting `{p}`");
                }
            }
            for (name, p) in &s.parts {
                for l in &p.says {
                    assert!(l.who.is_empty() || s.who.contains_key(&l.who), "{id}/{name}: who's `{}`?", l.who);
                }
                for to in p.asks.iter().filter_map(|a| a.to.as_ref()).chain(&p.then) {
                    assert!(s.parts.contains_key(to), "{id}/{name}: leads to no such part `{to}`");
                }
                let (mut is, mut heard) = default();
                p.says.iter().map(|l| &l.when).chain(p.asks.iter().map(|a| &a.when)).for_each(|w| flags(w, &mut is, &mut heard));
                assert!(heard.iter().all(|h| s.parts.contains_key(h)), "{id}/{name}: {heard:?}");
            }
            for d in s.parts.values().flat_map(|p| &p.does).chain(&s.leaves) {
                if let Does::Give(item, n) = d {
                    assert!(*n > 0 && items.id(item).is_some(), "{id}: gives no such item `{item}`");
                }
            }
        }
    }

    /// Every conversation, whatever's so, whatever's said, comes to an end;
    /// and every part of it is come to some way.
    #[test]
    fn every_conversation_can_be_got_to_the_end_of() {
        for (id, s) in scripts() {
            let mut is = BTreeSet::new();
            for p in s.parts.values() {
                p.says.iter().map(|l| &l.when).chain(p.asks.iter().map(|a| &a.when)).for_each(|w| flags(w, &mut is, &mut default()));
            }
            let script = Arc::new(s);
            // (With nothing found out; with all of it.)
            let mut noted = BTreeSet::new();
            for p in script.parts.values() {
                p.says.iter().map(|l| &l.when).chain(p.asks.iter().map(|a| &a.when)).for_each(|w| founds(w, &mut noted));
            }
            let mut heard = HashSet::new();
            let is: HashSet<String> = is.into_iter().collect();
            for (so, done) in [(HashSet::new(), BTreeSet::new()), (is.clone(), BTreeSet::new()), (HashSet::new(), noted.clone()), (is, noted)] {
                let k = Known { is: &so, done: &done };
                for seed in 0..300u64 {
                    let mut t = Talk::new(script.clone());
                    let mut steps = 0;
                    loop {
                        steps += 1;
                        assert!(steps < 400, "{id}: no end to it");
                        match t.waits(k) {
                            Waits::Next => drop(t.next(k).unwrap()),
                            Waits::You => {
                                let n = t.asks(k).count();
                                assert!(n <= 9, "{id}/{}: more to say than there are keys", t.part);
                                let (_, on) = t.say(platypus_sim::rng::hash(&[seed, steps]) as usize % n, k).unwrap();
                                if !on {
                                    break;
                                }
                            }
                            Waits::Over => break,
                        }
                    }
                    heard.extend(t.heard);
                }
            }
            for p in script.parts.keys() {
                assert!(heard.contains(p), "{id}: `{p}` is never come to");
            }
        }
    }

    #[test]
    fn what_youve_said_is_gone_and_what_isnt_so_isnt_said() {
        let s: Script = crate::data::parse_ron(
            r#"(who: {"a": (name: "A", color: (1, 2, 3))}, start: "one", parts: {
                "one": (says: [(who: "a", says: "hidden", when: Is("met")), (who: "a", says: "shown")], asks: [(say: "x", to: Some("two")), (say: "y", again: true)]),
                "two": (then: Some("one"), does: [Note("n")]),
            })"#,
        )
        .unwrap();
        let (is, done) = default();
        let k = Known { is: &is, done: &done };
        let mut t = Talk::new(Arc::new(s));
        assert_eq!(t.next(k).unwrap().says, "shown");
        assert_eq!((t.waits(k), t.asks(k).count()), (Waits::You, 2));
        assert_eq!(t.say(0, k), Some(("x".into(), true)));
        // Through the silent part and back, and "x" isn't there to say.
        assert_eq!(t.next(k).unwrap().says, "shown");
        assert_eq!(t.owed, [Does::Note("n".into())]);
        assert_eq!(t.waits(k), Waits::You);
        assert_eq!(t.say(0, k), Some(("y".into(), false)));
    }
}
