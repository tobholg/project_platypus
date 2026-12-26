//! Sample joint motion into the regular sprite atlas once, before dress,
//! wounds and hit masks. The displayed pose and the gameplay anchors are
//! always the same frame, including after a change of equipment.
use platypus_art::{ArtFile, Clip, Layer};
use std::f32::consts::TAU;

pub(crate) mod player;
mod skeleton;
mod zombie;

pub(crate) fn prepare(name: &str, file: &mut ArtFile) {
    match name {
        "zombie" | "zombie_crimson" => zombie::prepare(file, name == "zombie_crimson"),
        "player" => player::prepare(file),
        "skeleton" | "skeleton_archer" | "skeleton_mage" => skeleton::prepare(file),
        _ => return,
    }
    // Same pivot and drawn direction as the authored aim fan. Five
    // degrees moves the wrist by roughly one pixel at this scale.
    if let Some(fan) = file.fans.get_mut("front_arm")
        && let Some(first) = fan.first().cloned()
        && first.from.is_some()
        && fan.iter().all(|f| f.part == first.part && f.from == first.from)
    {
        *fan = (-18..=18).map(|i| platypus_art::FanArm { angle: 5.0 * i as f32, ..first.clone() }).collect();
    }
}

fn bake(file: &mut ArtFile, name: &str, n: usize, seconds: f32, looping: bool, sample: impl Fn(f32) -> Vec<Layer>) {
    let mut frames = Vec::with_capacity(n);
    for i in 0..n {
        let phase = i as f32 / if looping { n } else { n - 1 } as f32;
        let id = format!("motion_{name}_{i:02}");
        file.poses.insert(id.clone(), sample(phase));
        frames.push(id);
    }
    file.clips.insert(name.into(), Clip { frames, fps: n as f32 / seconds, looping });
}

fn ease(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn motion_keeps_equipment_and_bite_anchors() {
        for (name, text) in [
            ("player", include_str!("../../../../../../assets/art/player.ron")),
            ("zombie", include_str!("../../../../../../assets/art/zombie.ron")),
            ("zombie_crimson", include_str!("../../../../../../assets/art/zombie_crimson.ron")),
        ] {
            let mut file = platypus_art::parse(text).unwrap();
            prepare(name, &mut file);
            let art = platypus_art::compile(&file).unwrap();
            assert_eq!(file.fans["front_arm"].len(), 37);
            let clips: &[&str] = if name == "player" {
                &[
                    "idle",
                    "run",
                    "jump",
                    "fall",
                    "sprint",
                    "sit_down",
                    "fireside",
                    "crouch_walk",
                    "crouch",
                    "land",
                    "swim",
                    "tread",
                    "rocket",
                    "kick",
                    "float",
                    "brake",
                    "plunge",
                    "strike_down",
                    "wall",
                    "hurt",
                    "dash",
                    "terrified",
                    "guard",
                    "guard_walk",
                ]
            } else {
                &["idle", "run", "rush", "drag", "jump", "fall", "tell", "lunge", "hurt"]
            };
            for &clip in clips {
                let frames = &art.clips[clip].frames;
                assert!(frames.len() >= 8);
                for f in frames {
                    let anchors: &[&str] = if name == "player" {
                        &["foot_near", "foot_far", "brow", "hand", "back_arm.hand", "cape_outer", "cape_inner"]
                    } else {
                        &["hand", "mouth", "back_arm.hand"]
                    };
                    for &anchor in anchors {
                        let &(x, y) = art.anchors[anchor].get(f).unwrap_or_else(|| panic!("{name}/{clip}: missing {anchor}"));
                        assert!(x >= 0 && x < art.size.0 as i32 && y >= 0 && y < art.size.1 as i32, "{name}/{clip}: {anchor} out at {x},{y}");
                    }
                }
            }
        }
    }

    /// Every kind of skeleton: its hands stay in its frames (its weapon's
    /// drawn from them), its stride's sampled finely, its aim's every five
    /// degrees.
    #[test]
    fn skeletons_keep_their_hands() {
        for (name, text) in [
            ("skeleton", include_str!("../../../../../../assets/art/skeleton.ron")),
            ("skeleton_archer", include_str!("../../../../../../assets/art/skeleton_archer.ron")),
            ("skeleton_mage", include_str!("../../../../../../assets/art/skeleton_mage.ron")),
        ] {
            let mut file = platypus_art::parse(text).unwrap();
            prepare(name, &mut file);
            let art = platypus_art::compile(&file).unwrap();
            assert_eq!(file.fans["front_arm"].len(), 37);
            for clip in ["idle", "stalk", "run", "rattle", "jump", "fall", "hurt"] {
                let frames = &art.clips[clip].frames;
                assert!(frames.len() >= 12, "{name}/{clip}: {} frames", frames.len());
                for f in frames {
                    let &(x, y) = art.anchors["hand"].get(f).unwrap_or_else(|| panic!("{name}/{clip}: no hand"));
                    assert!(x >= 0 && x < art.size.0 as i32 && y >= 0 && y < art.size.1 as i32, "{name}/{clip}: hand out at {x},{y}");
                }
            }
        }
    }
}
