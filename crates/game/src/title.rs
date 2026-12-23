//! A disposable moonlit scene hosts the menus. Only a launch enters a
//! playable world. World drafts belong to navigation, not the view.
mod arrival;
mod flow;
mod journey;
pub(crate) use journey::Loading;
pub(crate) mod scene;
mod view;
use crate::sound::PlaySound;
use bevy::prelude::*;
pub(crate) use flow::Choice;
use flow::Menu;
use serde::Deserialize;

use crate::dev::KeyboardTaken;
use crate::difficulty::Difficulty;
use crate::mode::Mode;
use crate::save::SlotInfo;

/// The game's name (`game.ron`).
#[derive(Resource, Clone, Debug, Deserialize)]
pub struct GameInfo {
    pub title: String,
}

impl GameInfo {
    pub fn load() -> GameInfo {
        crate::data::load_ron(&crate::data::data_path("game.ron")).unwrap_or_else(|e| {
            warn!("{e}");
            GameInfo {
                title: "Morrowell".into(),
            }
        })
    }
}

/// A world to start: its kind, seed, save and mode (and, a new game, how
/// hard it hits: a save keeps its own).
#[derive(Clone, Debug, PartialEq)]
pub struct Launch {
    pub kind: String,
    pub seed: u64,
    pub save: Option<String>,
    pub mode: Mode,
    pub difficulty: Option<Difficulty>,
}

impl Launch {
    fn of(slot: &SlotInfo) -> Launch {
        Launch {
            kind: slot.kind.clone(),
            seed: slot.seed,
            save: Some(slot.name.clone()),
            mode: slot.mode,
            difficulty: None,
        }
    }
}

/// What the game is started again with when this one ends: env set (or,
/// `None`, unset). `main` starts it, after the app's done (and saved).
static RELAUNCH: std::sync::Mutex<Option<Vec<(&'static str, Option<String>)>>> =
    std::sync::Mutex::new(None);

pub fn relaunch(env: Vec<(&'static str, Option<String>)>) {
    if let Ok(mut r) = RELAUNCH.lock() {
        *r = Some(env);
    }
}

/// The title screen again, after leaving a world.
pub fn relaunch_to_title() {
    relaunch(
        [
            "PLATYPUS_WORLD",
            "PLATYPUS_SEED",
            "PLATYPUS_SAVE",
            "PLATYPUS_MODE",
            "PLATYPUS_FRESH",
            "PLATYPUS_DIFFICULTY",
            "PLATYPUS_TITLE",
        ]
        .into_iter()
        .map(|k| (k, None))
        .collect(),
    );
}

/// After the app: start the game again, if it's been asked for, and wait
/// for it.
pub fn relaunch_if_asked() {
    let Some(env) = RELAUNCH.lock().ok().and_then(|mut r| r.take()) else {
        return;
    };
    let Ok(exe) = std::env::current_exe() else {
        return eprintln!("title: where's the game?");
    };
    let mut cmd = std::process::Command::new(exe);
    for (k, v) in env {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
    // (Waited for, so the terminal it was started from keeps it: its logs,
    // Ctrl+C, and its exit code passed on.)
    match cmd.status() {
        Ok(status) => std::process::exit(status.code().unwrap_or(0)),
        Err(e) => eprintln!("title: {e}"),
    }
}

fn new_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(7, |d| d.as_nanos() as u64 % 1_000_000_007)
}
fn new_game() -> Launch {
    let seed = new_seed();
    let name = (1..)
        .map(|n| format!("play-{n}"))
        .find(|n| !crate::save::saves_dir().join(n).exists())
        .expect("a free name");
    Launch {
        kind: "large".into(),
        seed,
        save: Some(name),
        mode: Mode::Play,
        difficulty: Some(Difficulty::default()),
    }
}

fn ago(t: std::time::SystemTime) -> String {
    let s = std::time::SystemTime::now()
        .duration_since(t)
        .map_or(0, |d| d.as_secs());
    match s {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", s / 60),
        3600..86400 => format!("{} h ago", s / 3600),
        86400..172800 => "yesterday".into(),
        _ => format!("{} days ago", s / 86400),
    }
}

pub struct TitlePlugin {
    pub show: bool,
}

#[derive(Resource)]
pub struct Title {
    pub up: bool,
}
#[derive(Component)]
struct Root;
#[derive(Message, Clone, Debug)]
pub(crate) struct Picked(pub(crate) Choice, pub(crate) i32);

impl Plugin for TitlePlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Picked>()
            .insert_resource(GameInfo::load())
            .insert_resource(Title { up: self.show });
        app.add_systems(
            Update,
            arrival::announce.run_if(not(resource_exists::<Loading>)),
        );
        if self.show {
            scene::install(app);
            journey::install(app);
            app.insert_resource(Menu::new(crate::save::slots(), new_game()))
                .add_systems(
                    PreUpdate,
                    capture
                        .after(bevy::input::InputSystems)
                        .after(crate::editor::capture)
                        .run_if(menu_open),
                )
                .add_systems(
                    PreUpdate,
                    choose
                        .after(bevy::ui::UiSystems::Focus)
                        .after(capture)
                        .run_if(menu_open),
                )
                .add_systems(Update, (view::draw, view::look).chain().run_if(menu_open));
        }
    }
}

fn menu_open(title: Res<Title>, loading: Option<Res<Loading>>) -> bool {
    title.up && loading.is_none()
}

pub(crate) fn capture(
    mut menu: ResMut<Menu>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut taken: ResMut<KeyboardTaken>,
    mut picks: MessageWriter<Picked>,
) {
    use KeyCode::*;
    taken.0 = true;
    if keys.just_pressed(ArrowUp) {
        menu.step(-1);
    } else if keys.any_just_pressed([ArrowDown, Tab]) {
        menu.step(1);
    } else if keys.just_pressed(Escape) {
        picks.write(Picked(Choice::Back, 1));
    } else if keys.just_pressed(F2) {
        picks.write(Picked(Choice::Developer, 1));
    } else if keys.any_just_pressed([Enter, NumpadEnter, Space, ArrowLeft, ArrowRight]) {
        let c = menu.choices()[menu.focus()];
        let adjust = matches!(
            c,
            Choice::Size | Choice::Difficulty | Choice::Motion | Choice::Volume
        );
        if adjust || keys.any_just_pressed([Enter, NumpadEnter, Space]) {
            picks.write(Picked(c, if keys.just_pressed(ArrowLeft) { -1 } else { 1 }));
        }
    }
    keys.reset_all();
}

fn choose(
    mut commands: Commands,
    sim: Res<crate::world::SimWorld>,
    mut menu: ResMut<Menu>,
    interactions: Query<(&Interaction, &view::Hit), Changed<Interaction>>,
    motion: Res<bevy::input::mouse::AccumulatedMouseMotion>,
    mut picks: MessageReader<Picked>,
    mut settings: ResMut<crate::settings::Settings>,
    mut sounds: MessageWriter<PlaySound>,
    mut exit: MessageWriter<AppExit>,
) {
    let mut chosen = picks.read().last().cloned();
    for (i, hit) in &interactions {
        if *i == Interaction::Pressed {
            chosen = Some(Picked(hit.0, hit.1));
        } else if *i == Interaction::Hovered && motion.delta != Vec2::ZERO {
            menu.select(hit.0);
        }
    }
    let Some(Picked(choice, step)) = chosen else {
        return;
    };
    if choice == Choice::Quit {
        exit.write(AppExit::Success);
        return;
    }
    menu.select(choice);
    if let Some(launch) = menu.act(choice, step, &mut settings) {
        journey::begin(&mut commands, launch, sim.materials().clone(), choice);
    } else {
        sounds.write(PlaySound::here("place").volume(0.35).pitch(1.4));
    }
}
