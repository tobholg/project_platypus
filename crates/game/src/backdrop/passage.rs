//! A rare moving shadow in the underground sea, between the distant
//! water and the sunken shelves. No hitbox, sound or emitted light.
use super::*;

const WIDTH: usize = 184;
const HEIGHT: usize = 58;
const FRAMES: usize = 12;

#[derive(Default)]
pub(super) struct Passage {
    entity: Option<Entity>,
    frames: Vec<Handle<Image>>,
}

fn silhouette(phase: f32) -> Vec<u8> {
    let mut pixels = vec![0; WIDTH * HEIGHT * 4];
    for x in 0..WIDTH {
        // Broad blunt head, ribs tapering into a long flexible tail.
        let t = x as f32 / WIDTH as f32;
        let swing = t * t * 9.0 * (phase - t * 6.0).sin();
        let spine = 28.0 + swing - 3.0 * (t * 5.0).sin();
        let girth = 14.0 * (1.0 - t).powf(1.4) * (t * 8.0).min(1.0).sqrt();
        let fin = (1.0 - ((t - 0.44) / 0.09).abs()).max(0.0);
        for y in 0..HEIGHT {
            let d = y as f32 - spine;
            let fluke = (t - 0.86).max(0.0) * 93.0;
            let wing = ((t - 0.26) * 96.0 - d).abs() < 4.0 - 0.16 * d && d > 0.0 && d < 20.0;
            if d.abs() < girth + 1.0
                || (-girth - fin * 10.0..0.0).contains(&d)
                || (fluke > 0.0 && (d.abs() - fluke).abs() < 5.0 - fluke * 0.36)
                || wing
            {
                let i = (y * WIDTH + x) * 4;
                pixels[i..i + 4].copy_from_slice(&[5, 10, 14, 255]);
            }
        }
    }
    pixels
}

impl Passage {
    pub(super) fn place(
        &mut self,
        commands: &mut Commands,
        images: &mut Assets<Image>,
        sprites: &mut Query<(&mut Transform, &mut Sprite, &mut Visibility), Without<MainCamera>>,
        camera: Vec2,
        sea: Option<f32>,
        t: f32,
    ) {
        let x = 2100.0 - (camera.x * 0.045 + t * 23.0).rem_euclid(4200.0);
        let Some(level) = sea.filter(|h| x.abs() < 680.0 && (camera.y - h + 74.0).abs() < 520.0)
        else {
            if let Some(e) = self.entity
                && let Ok((_, _, mut vis)) = sprites.get_mut(e)
            {
                vis.set_if_neq(Visibility::Hidden);
            }
            return;
        };
        let e = *self.entity.get_or_insert_with(|| {
            for f in 0..FRAMES {
                let mut image = Image::new(
                    Extent3d {
                        width: WIDTH as u32,
                        height: HEIGHT as u32,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    silhouette(std::f32::consts::TAU * f as f32 / FRAMES as f32),
                    TextureFormat::Rgba8UnormSrgb,
                    RenderAssetUsages::RENDER_WORLD,
                );
                image.sampler = bevy::image::ImageSampler::nearest();
                self.frames.push(images.add(image));
            }
            commands
                .spawn((
                    Name::new("Distant sea shadow"),
                    Sprite::from_image(self.frames[0].clone()),
                    Visibility::Hidden,
                ))
                .id()
        });
        if let Ok((mut tf, mut sprite, mut vis)) = sprites.get_mut(e) {
            let alpha = 0.65 * ((680.0 - x.abs()) / 370.0).clamp(0.0, 1.0);
            sprite.image = self.frames[(t * 4.0) as usize % FRAMES].clone();
            sprite.color = Color::WHITE.with_alpha(alpha);
            tf.translation = Vec3::new(camera.x + x, level - 74.0 + 5.0 * (t * 0.38).sin(), -2.835);
            tf.scale = Vec3::new(1.7, 1.7, 1.0);
            vis.set_if_neq(Visibility::Inherited);
        }
    }
}
