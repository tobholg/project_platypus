//! Location titles follow the player's body, never the free camera.
use super::*;
use crate::creatures::{Kinematics, player::LocalPlayer};
use platypus_worldgen::{Basin, ChunkGenerator};

fn region(genr: &dyn ChunkGenerator, x: i32, y: i32) -> Option<&'static str> {
    let surface = genr.surface_hint(x)?;
    if y >= surface - 110 {
        return Some(match genr.biome_hint(x)? {
            "plains" => "The Plains",
            "forest" => "The Forest",
            "deep forest" => "The Deep Forest",
            "mountains" => "The Mountains",
            "swamp" => "The Marshes",
            "ocean" => "The Coast",
            "jungle" => "The Jungle",
            "desert" => "The Desert",
            "tundra" => "The Tundra",
            _ => return None,
        });
    }
    if let Some((basin, _)) = genr.basin_at(x, y) {
        return Some(match basin {
            Basin::Lake => "The Sunken Lake",
            Basin::Sea => "The Sunless Sea",
        });
    }
    Some(match genr.zone_at(x, y).or_else(|| genr.band_hint(y))? {
        "fungal" => "The Fungal Caves",
        "crystal" => "The Crystal Caves",
        "toxic" => "The Poison Caves",
        "caverns" => "The Caverns",
        "deep" => "The Depths",
        "underworld" => "The Underworld",
        _ => "The Underground",
    })
}
#[derive(Default)]
pub(crate) struct Visit {
    current: Option<&'static str>,
    candidate: Option<&'static str>,
    dwell: f32,
    age: f32,
}
impl Visit {
    fn tick(&mut self, place: &'static str, dt: f32) -> bool {
        self.age += dt;
        if self.candidate != Some(place) {
            self.candidate = Some(place);
            self.dwell = 0.;
        }
        self.dwell += dt;
        let ready = if self.current.is_none() {
            self.dwell >= 0.3
        } else {
            self.dwell >= 1.3 && self.age >= 6.
        };
        if ready && self.current != self.candidate {
            self.current = self.candidate;
            self.age = 0.;
            return true;
        }
        false
    }
}
#[derive(Component)]
pub(crate) struct Place;

pub(crate) fn announce(
    mut commands: Commands,
    time: Res<Time<Virtual>>,
    assets: Res<AssetServer>,
    sim: Res<crate::world::SimWorld>,
    player: Query<&Kinematics, With<LocalPlayer>>,
    mut visit: Local<Visit>,
    mut titles: Query<(Entity, &mut TextColor, &mut TextShadow), With<Place>>,
) {
    let Ok(k) = player.single() else {
        return;
    };
    if !sim.generator.wild() {
        return;
    }
    let p = k.body.pos.floor().as_ivec2();
    let Some(name) = region(sim.generator.as_ref(), p.x, p.y) else {
        return;
    };
    if visit.tick(name, time.delta_secs()) {
        info!("arrival: {name}");
        commands.spawn((
            Place,
            GlobalZIndex(30),
            Text::new(name),
            TextFont {
                font: assets.load::<Font>("fonts/EBGaramond.ttf").into(),
                font_size: FontSize::Px(36.),
                ..default()
            },
            TextColor(Color::NONE),
            TextShadow {
                offset: Vec2::new(1., 2.),
                color: Color::NONE,
            },
            TextLayout::justify(Justify::Center),
            Node {
                position_type: PositionType::Absolute,
                top: percent(15.),
                width: percent(100),
                ..default()
            },
        ));
    }
    for (e, mut color, mut shadow) in &mut titles {
        if visit.age > 3.5 {
            commands.entity(e).despawn();
            continue;
        }
        let a = (visit.age / 0.55).min((3.5 - visit.age) / 1.).clamp(0., 1.);
        let a = a * a * (3. - 2. * a);
        color.0 = Color::srgba(0.97, 0.91, 0.78, a);
        shadow.color = Color::srgba(0., 0., 0., 0.9 * a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settle_before_naming_and_ignore_border_jitter() {
        let mut v = Visit::default();
        assert!(v.tick("A", 0.4));
        for _ in 0..15 {
            assert!(!v.tick("B", 0.4));
            assert!(!v.tick("A", 0.4));
        }
        assert!(v.tick("B", 1.4));
        assert!(!v.tick("A", 1.5));
        assert!(!v.tick("B", 8.));
    }
}
