//! Navigation is independent of Bevy UI. Push a screen with its own
//! focus, pop to restore the previous one. Draft choices survive Back.
use super::*;
use crate::settings::Settings;
use platypus_worldgen::Preset;

pub(super) const PAGE: usize = 4;
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Screen {
    Home,
    Worlds(usize),
    Create,
    Settings,
    Developer,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Choice {
    Continue,
    NewGame,
    Worlds,
    Settings,
    Dev,
    Arena,
    Quit,
    Back,
    Next(i32),
    Slot(usize),
    Size,
    Difficulty,
    Reroll,
    Create,
    Volume,
    Motion,
    Developer,
}

#[derive(Debug, Clone, Copy)]
struct Visit {
    screen: Screen,
    focus: usize,
}

#[derive(Resource)]
pub(crate) struct Menu {
    visits: Vec<Visit>,
    pub slots: Vec<SlotInfo>,
    pub draft: Launch,
    pub dirty: bool,
}
fn advance(i: usize, n: usize, d: i32) -> usize {
    (i as i32 + d).rem_euclid(n as i32) as usize
}

impl Menu {
    pub fn new(slots: Vec<SlotInfo>, draft: Launch) -> Self {
        Self {
            visits: vec![Visit {
                screen: Screen::Home,
                focus: 0,
            }],
            slots,
            draft,
            dirty: true,
        }
    }
    pub(super) fn screen(&self) -> Screen {
        self.visits.last().unwrap().screen
    }
    pub fn focus(&self) -> usize {
        self.visits.last().unwrap().focus
    }
    pub fn recent(&self) -> Option<&SlotInfo> {
        self.slots.iter().find(|s| s.mode == Mode::Play)
    }
    pub fn choices(&self) -> Vec<Choice> {
        use Choice::*;
        match self.screen() {
            Screen::Home => {
                let mut rows = vec![];
                if self.recent().is_some() {
                    rows.push(Continue);
                }
                rows.extend([NewGame, Worlds, Settings, Quit]);
                rows
            }
            Screen::Create => vec![Size, Difficulty, Reroll, Create, Back],
            Screen::Worlds(page) => {
                let mut rows: Vec<_> = (page * PAGE..self.slots.len().min((page + 1) * PAGE))
                    .map(Slot)
                    .collect();
                if rows.is_empty() {
                    rows.push(NewGame);
                }
                if page > 0 {
                    rows.push(Next(-1));
                }
                if (page + 1) * PAGE < self.slots.len() {
                    rows.push(Next(1));
                }
                rows.push(Back);
                rows
            }
            Screen::Settings => vec![Volume, Motion, Back],
            Screen::Developer => vec![Dev, Arena, Back],
        }
    }
    pub fn step(&mut self, d: i32) {
        let n = self.choices().len();
        self.visits.last_mut().unwrap().focus = advance(self.focus(), n, d);
    }
    pub fn select(&mut self, c: Choice) {
        if let Some(i) = self.choices().iter().position(|&a| a == c) {
            self.visits.last_mut().unwrap().focus = i;
        }
    }
    fn push(&mut self, screen: Screen) {
        self.visits.push(Visit { screen, focus: 0 });
    }
    pub fn act(&mut self, c: Choice, step: i32, settings: &mut Settings) -> Option<Launch> {
        use Choice::*;
        self.dirty = true;
        match c {
            Continue => return self.recent().map(Launch::of),
            Slot(i) => return self.slots.get(i).map(Launch::of),
            NewGame => self.push(Screen::Create),
            Worlds => self.push(Screen::Worlds(0)),
            Settings => self.push(Screen::Settings),
            Developer if self.screen() != Screen::Developer => self.push(Screen::Developer),
            Next(d) => {
                if let Screen::Worlds(page) = self.screen() {
                    let pages = self.slots.len().div_ceil(PAGE).max(1);
                    *self.visits.last_mut().unwrap() = Visit {
                        screen: Screen::Worlds(advance(page, pages, d)),
                        focus: 0,
                    };
                }
            }
            Back => {
                if self.visits.len() > 1 {
                    self.visits.pop();
                }
            }
            Size => {
                let sizes = Preset::ALL;
                let i = sizes
                    .iter()
                    .position(|s| s.name() == self.draft.kind)
                    .unwrap_or(2);
                self.draft.kind = sizes[advance(i, sizes.len(), step)].name().into();
            }
            Difficulty => {
                let all = crate::difficulty::Difficulty::ALL;
                let i = all
                    .iter()
                    .position(|&d| Some(d) == self.draft.difficulty)
                    .unwrap_or(1);
                self.draft.difficulty = Some(all[advance(i, all.len(), step)]);
            }
            Reroll => self.draft.seed = new_seed(),
            Create => return Some(self.draft.clone()),
            Volume => settings.volume = (settings.volume as i32 + step).clamp(0, 10) as u8,
            Motion => settings.title_motion = !settings.title_motion,
            Dev => {
                return Some(Launch {
                    kind: "large".into(),
                    seed: 1,
                    save: Some("large-1".into()),
                    mode: Mode::Dev,
                    difficulty: None,
                });
            }
            Arena => {
                return Some(Launch {
                    kind: "arena".into(),
                    seed: 1,
                    save: None,
                    mode: Mode::Dev,
                    difficulty: None,
                });
            }
            Quit | Developer => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn slot(n: usize, mode: Mode) -> SlotInfo {
        SlotInfo {
            name: format!("world-{n}"),
            kind: "small".into(),
            seed: n as u64,
            shared_water: true,
            mode,
            difficulty: Difficulty::Hardened,
            saved: std::time::UNIX_EPOCH,
        }
    }

    #[test]
    fn continue_prefers_play_and_never_overrides_saved_difficulty() {
        let mut menu = Menu::new(
            vec![slot(1, Mode::Dev), slot(2, Mode::Play), slot(3, Mode::Play)],
            new_game(),
        );
        let mut prefs = Settings::default();
        assert_eq!(menu.choices()[0], Choice::Continue);
        let l = menu.act(Choice::Continue, 1, &mut prefs).unwrap();
        assert_eq!(l.save.as_deref(), Some("world-2"));
        assert_eq!((l.seed, l.difficulty, l.mode), (2, None, Mode::Play));
        assert_eq!(l.kind, "small");
    }

    #[test]
    fn setup_is_a_draft_and_navigation_remembers_focus() {
        let mut menu = Menu::new(vec![], new_game());
        let mut prefs = Settings::default();
        assert_eq!(menu.choices()[0], Choice::NewGame);
        menu.step(1);
        assert_eq!(menu.choices()[menu.focus()], Choice::Worlds);
        for c in [
            Choice::Worlds,
            Choice::NewGame,
            Choice::Size,
            Choice::Difficulty,
            Choice::Back,
            Choice::Back,
        ] {
            assert!(menu.act(c, 1, &mut prefs).is_none());
        }
        assert_eq!((menu.screen(), menu.focus()), (Screen::Home, 1));
        menu.act(Choice::NewGame, 1, &mut prefs);
        let l = menu.act(Choice::Create, 1, &mut prefs).unwrap();
        assert_eq!(l.kind, "small");
        assert_eq!(l.difficulty, Some(Difficulty::Hardened));
        assert_eq!(l.mode, Mode::Play);
    }

    #[test]
    fn pages_use_absolute_slot_indices_and_settings_are_bounded() {
        let mut menu = Menu::new(
            (0..PAGE + 1).map(|n| slot(n, Mode::Dev)).collect(),
            new_game(),
        );
        let mut prefs = Settings::default();
        assert!(!menu.choices().contains(&Choice::Continue));
        for c in [Choice::Worlds, Choice::Next(1)] {
            menu.act(c, 1, &mut prefs);
        }
        assert_eq!(
            menu.choices(),
            [Choice::Slot(PAGE), Choice::Next(-1), Choice::Back]
        );
        assert_eq!(
            menu.act(Choice::Slot(PAGE), 1, &mut prefs).unwrap().seed,
            PAGE as u64
        );
        for c in [
            Choice::Back,
            Choice::Settings,
            Choice::Motion,
            Choice::Volume,
        ] {
            menu.act(c, 1, &mut prefs);
        }
        assert_eq!(prefs.volume, 10);
        assert!(!prefs.title_motion);
        let old: Settings = ron::from_str("(volume:3)").unwrap();
        assert_eq!((old.volume, old.title_motion), (3, true));
    }
}
