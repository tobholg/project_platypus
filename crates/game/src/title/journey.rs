//! One transition, one Bevy app. Planning and save decoding run off-thread.
//! Install only under the opaque vista. Keep simulation paused until the
//! player's camera, inventory and streamed terrain have caught up.
use super::*;
use crate::{
    camera::MainCamera,
    creatures::player::LocalPlayer,
    save,
    world::{self, SimMetrics, SimWorld},
};
use bevy::ecs::system::RunSystemOnce;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use platypus_sim::MaterialTable;
use platypus_worldgen::plan::Planning;
use std::sync::{Arc, Mutex};

// The first half of the bar marks completed planning phases. The rest
// uses the fraction of the requested terrain actually in memory.
type Progress = Mutex<(f32, &'static str)>;
fn report(stage: &Progress, value: f32, label: &'static str) {
    *stage.lock().unwrap() = (value, label);
}

struct Prepared {
    sim: SimWorld,
    mode: Mode,
    difficulty: Difficulty,
    slot: Option<save::SaveSlot>,
    snapshot: Option<save::Snapshot>,
    map: crate::map::WorldMap,
}
enum Phase {
    Preparing(Task<Result<Prepared, String>>),
    Streaming,
    Revealing(f32),
    Failed(f32),
}
#[derive(Resource)]
pub(crate) struct Loading {
    phase: Phase,
    milestone: Arc<Progress>,
    alpha: f32,
    progress: f32,
    stable: u8,
}
#[derive(Component)]
pub(super) struct Curtain;
#[derive(Component)]
struct Caption;
#[derive(Component)]
struct Track;
#[derive(Component)]
struct Fill;

pub(super) fn install(app: &mut App) {
    app.add_systems(Startup, paint)
        .add_systems(
            PreUpdate,
            lock_input
                .after(bevy::input::InputSystems)
                .before(crate::pause::key)
                .run_if(resource_exists::<Loading>),
        )
        .add_systems(Update, drive.run_if(resource_exists::<Loading>));
}

fn lock_input(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut taken: ResMut<KeyboardTaken>,
) {
    taken.0 = true;
    keys.reset_all();
    mouse.reset_all();
}

pub(super) fn begin(
    commands: &mut Commands,
    launch: Launch,
    mat: Arc<MaterialTable>,
    choice: Choice,
) {
    let restoring = matches!(choice, Choice::Continue | Choice::Slot(_));
    let milestone = Arc::new(Mutex::new((
        0.,
        if restoring {
            "Opening the world"
        } else {
            "Charting the land"
        },
    )));
    let stage = milestone.clone();
    let task = AsyncComputeTaskPool::get().spawn(async move {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            prepare(launch, mat, choice, &stage)
        }))
        .unwrap_or_else(|_| Err("World preparation failed".into()))
    });
    info!("journey: preparing {choice:?}");
    commands.insert_resource(Loading {
        phase: Phase::Preparing(task),
        milestone,
        alpha: 0.,
        progress: 0.,
        stable: 0,
    });
}

fn prepare(
    l: Launch,
    mat: Arc<MaterialTable>,
    choice: Choice,
    stage: &Progress,
) -> Result<Prepared, String> {
    let dir = l.save.as_deref().map(|name| save::saves_dir().join(name));
    let load = matches!(choice, Choice::Continue | Choice::Slot(_))
        || (choice == Choice::Dev && dir.as_ref().is_some_and(|p| p.join("world.ron").exists()));
    if choice == Choice::Create && dir.as_ref().is_some_and(|p| p.exists()) {
        return Err("New save slot is already occupied".into());
    }
    let meta = if load {
        Some(
            l.save
                .as_deref()
                .and_then(save::peek)
                .filter(|m| m.seed == l.seed && m.kind == l.kind)
                .ok_or("Missing or incompatible world")?,
        )
    } else {
        None
    };
    let difficulty = l
        .difficulty
        .or_else(|| meta.as_ref().map(|m| m.difficulty))
        .unwrap_or_default();
    let shared = meta.as_ref().is_none_or(|m| m.shared_water);
    let generator = crate::make_generator(&l.kind, l.seed, shared, &mat, |phase| {
        let (v, name) = match phase {
            Planning::Land => (0.04, "Raising the mountains"),
            Planning::Water => (0.09, "Filling rivers and lakes"),
            Planning::Caves => (0.14, "Carving the depths"),
            Planning::Settlements => (0.24, "Laying out settlements"),
            Planning::Ruins => (0.29, "Placing the ruins"),
            Planning::Forest => (0.36, "Growing the forests"),
            Planning::Ocean => (0.4, "Mapping the sea floor"),
        };
        report(stage, v, name);
    });
    report(stage, 0.42, "Preparing the skies");
    let mut sim = SimWorld::new(l.seed, mat, generator);
    let mut map = crate::map::WorldMap::default();
    let slot = dir.map(|dir| save::SaveSlot::new(dir, l.kind, l.seed, l.mode, load));
    let mut snapshot = None;
    if let Some(s) = slot.as_ref().filter(|_| load) {
        report(stage, 0.46, "Restoring the world");
        snapshot = Some(save::prepare(s, &mut sim)?);
        let path = s.dir.join("map.bin");
        if path.exists() {
            map = crate::map::read_map(&path, &sim)?;
        }
    }
    Ok(Prepared {
        sim,
        mode: l.mode,
        difficulty,
        slot,
        snapshot,
        map,
    })
}

fn enter(w: &mut World, mut ready: Prepared) {
    let p = ready.sim.generator.spawn_point();
    let at = ready
        .snapshot
        .as_ref()
        .and_then(save::Snapshot::location)
        .unwrap_or(Vec2::new(p.x as f32, p.y as f32 + 60.));
    super::scene::leave(w, at);
    w.resource_mut::<Title>().up = false;
    w.resource_mut::<Time<Virtual>>().pause();
    w.insert_resource(ready.mode);
    w.insert_resource(ready.difficulty);
    w.insert_resource(ready.sim);
    w.insert_resource(ready.map);
    w.insert_resource(world::Generating::default());
    w.insert_resource(world::LoadedChunks::default());
    w.insert_resource(world::FreshChunks::default());
    w.insert_resource(SimMetrics::default());
    w.insert_resource(crate::clock::WorldClock::default());
    if let Some(mut slot) = ready.slot.take() {
        slot.hold = true;
        w.insert_resource(slot);
    }
    w.insert_resource(save::StagedSave(ready.snapshot));
    w.run_system_once(crate::clock::start).unwrap();
    w.run_system_once(crate::bestiary::stage::setup).unwrap();
    w.run_system_once(save::attach).unwrap();
    w.run_system_once(crate::creatures::spawn::queue_start)
        .unwrap();
    info!("journey: streaming at {}, {}", p.x, p.y);
}

fn smooth(t: f32) -> f32 {
    let a = t.clamp(0., 1.);
    a * a * (3. - 2. * a)
}

#[allow(clippy::too_many_arguments)]
fn drive(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut load: ResMut<Loading>,
    mut clock: ResMut<Time<Virtual>>,
    mut slot: Option<ResMut<save::SaveSlot>>,
    metrics: Res<SimMetrics>,
    pending: Option<Res<save::PendingPlayer>>,
    player: Query<&crate::creatures::Kinematics, With<LocalPlayer>>,
    camera: Single<&GlobalTransform, With<MainCamera>>,
    mut vista: Single<(&mut ImageNode, &mut Visibility, &ComputedNode), With<Curtain>>,
    mut label: Single<(&mut Text, &mut TextColor), With<Caption>>,
    mut track: Single<&mut BackgroundColor, (With<Track>, Without<Fill>)>,
    mut fill: Single<
        (&mut Node, &mut BackgroundColor),
        (With<Fill>, Without<Curtain>, Without<Track>),
    >,
    settings: Res<crate::settings::Settings>,
) {
    let dt = time.delta_secs().min(0.08);
    let l = &mut *load;
    let mut alpha = smooth(l.alpha);
    let text;
    let target;
    match &mut l.phase {
        Phase::Preparing(job) => {
            l.alpha = (l.alpha + dt / 0.46).min(1.);
            (target, text) = *l.milestone.lock().unwrap();
            // Wait for a fully opaque frame before retiring the glade.
            if alpha >= 1.
                && let Some(result) = block_on(poll_once(job))
            {
                match result {
                    Ok(ready) => {
                        commands.queue(move |w: &mut World| enter(w, ready));
                        l.phase = Phase::Streaming;
                    }
                    Err(e) => {
                        error!("journey: {e}");
                        l.phase = Phase::Failed(0.);
                    }
                }
            }
        }
        Phase::Streaming => {
            let (present, needed) = metrics.coverage;
            target = 0.5 + 0.46 * present as f32 / needed.max(1) as f32;
            let settled = player
                .single()
                .is_ok_and(|k| camera.translation().truncate().distance(k.body.pos) < 80.);
            let ready = needed > 0 && present == needed && pending.is_none() && settled;
            l.stable = if ready { l.stable.saturating_add(1) } else { 0 };
            text = if ready {
                "Lighting the way"
            } else {
                "Drawing the landscape"
            };
            if l.stable >= 3 && l.progress > 0.93 {
                info!(
                    "journey: ready, {present}/{needed} loader chunks, player and camera in place"
                );
                l.phase = Phase::Revealing(0.);
            }
        }
        Phase::Revealing(t) => {
            *t += dt;
            target = 1.;
            text = "Lighting the way";
            alpha = 1. - smooth((*t - 0.12) / 0.52);
            if *t >= 0.64 {
                clock.unpause();
                if let Some(s) = slot.as_mut() {
                    s.hold = false;
                }
                commands.remove_resource::<Loading>();
                info!("journey: playing");
            }
        }
        Phase::Failed(t) => {
            *t += dt;
            target = l.progress;
            text = "Could not open this world";
            alpha = 1. - smooth((*t - 1.6) / 0.45);
            if *t >= 2.05 {
                commands.remove_resource::<Loading>();
            }
        }
    }
    let advance = (target - l.progress).clamp(
        0.,
        dt * if matches!(l.phase, Phase::Preparing(_)) {
            0.32
        } else {
            1.5
        },
    );
    l.progress += advance;
    *vista.1 = if alpha > 0. {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    vista.0.color = Color::WHITE.with_alpha(alpha);
    // Pan the vista within the window while keeping type and bar still.
    let y = if settings.title_motion {
        (time.elapsed_secs() * 0.28).sin() * 5.
    } else {
        0.
    };
    // Crop to cover the entire viewport, including when resized mid-load.
    // Auto-fit would expose the incoming HUD at the top and bottom.
    let size = vista.2.size().max(Vec2::ONE);
    let crop = size * (480. / size.x).min(280. / size.y);
    vista.0.rect = Some(Rect::from_center_size(Vec2::new(240., 146. + y), crop));
    if label.0.0 != text {
        label.0.0 = text.into();
    }
    label.1.0 = Color::srgba(0.96, 0.90, 0.78, alpha);
    track.0 = Color::srgba(0.38, 0.34, 0.30, alpha);
    fill.1.0 = Color::srgba(0.98, 0.78, 0.46, alpha);
    fill.0.width = percent(100. * l.progress);
}

fn paint(mut commands: Commands, mut images: ResMut<Assets<Image>>, assets: Res<AssetServer>) {
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    use platypus_backdrop::depths;
    let band = depths::bands()
        .into_iter()
        .find(|b| b.name == "mine")
        .unwrap();
    let mut rgba = depths::still(&band, 104, -36, 480, 292, false, 173);
    for (i, p) in rgba.chunks_exact_mut(4).enumerate() {
        let y = (i / 480) as f32 / 292.;
        let x = (i % 480) as f32 / 480.;
        let v = (1. - smooth((y - 0.48) / 0.39) * 0.93) * (1. - (x - 0.5).powi(2) * 2.4);
        for k in 0..3 {
            p[k] = (p[k] as f32 * v * [0.86, 1., 1.13][k]) as u8;
        }
        p[3] = 255;
    }
    let image = images.add(Image::new(
        Extent3d {
            width: 480,
            height: 292,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    ));
    let root = commands
        .spawn((
            Curtain,
            Visibility::Hidden,
            GlobalZIndex(950),
            ImageNode {
                color: Color::NONE,
                image_mode: bevy::ui::widget::NodeImageMode::Stretch,
                ..ImageNode::new(image)
            },
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(root),
        Caption,
        Text::new(""),
        TextColor(Color::NONE),
        TextFont {
            font: assets.load::<Font>("fonts/EBGaramond.ttf").into(),
            font_size: FontSize::Px(30.),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            bottom: percent(19.),
            align_self: AlignSelf::Center,
            ..default()
        },
    ));
    let track = commands
        .spawn((
            ChildOf(root),
            Track,
            BackgroundColor(Color::NONE),
            Node {
                position_type: PositionType::Absolute,
                bottom: percent(16.),
                left: percent(35.),
                width: percent(30.),
                height: px(3.),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(track),
        Fill,
        BackgroundColor(Color::NONE),
        Node {
            height: percent(100),
            width: percent(0),
            ..default()
        },
    ));
}
