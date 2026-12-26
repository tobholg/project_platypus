//! What's worn, drawn on the wearer (DESIGN §7c): a creature drawn from a
//! text sprite on the humanoid rig is drawn again with the skins of what it
//! wears (`platypus_art::dress`), feet up to head, and plays that instead.
//! Each outfit is made once per kind of creature (`Wardrobe`) and shared.
//!
//! A piece's icon is the same drawing: what changes on a bare mannequin
//! (the player's sprite) when it's put on.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use platypus_art::dress::Skin;

use super::{Equipment, Slot, WORN};
use crate::creatures::Creature;
use crate::creatures::body::animation::Animator;
use crate::creatures::def::{CreatureDef, Creatures, set_art};
use crate::creatures::body::parts::Limb;
use crate::hands::items::Items;

/// Outfits made so far: (creature kind, what's worn) → the creature drawn
/// in it.
#[derive(Resource, Default)]
pub struct Wardrobe(HashMap<String, Arc<CreatureDef>>);

/// The order skins go on: what's under first.
const LAYERS: [Slot; 7] = [Slot::Feet, Slot::Legs, Slot::Body, Slot::Back, Slot::Hands, Slot::Head, Slot::Trinket];

/// The tag of the layers that are the pack on the player's back: off it
/// while something else is worn there (a cape, a thruster pack).
const PACK: &str = "pack";

/// Its art without the pack on its back.
pub fn unpacked(file: &mut platypus_art::ArtFile) {
    for layers in file.poses.values_mut() {
        layers.retain(|l| l.tag.as_deref() != Some(PACK));
    }
}

/// Is any of these (what a body wore) worn on the back?
pub fn backed<'a>(items: &Items, stacks: impl IntoIterator<Item = &'a crate::hands::items::Stack>) -> bool {
    stacks.into_iter().any(|s| items.def(s.item).gear.as_ref().is_some_and(|g| g.slot == Slot::Back && (g.cape.is_some() || g.look.is_none())))
}

/// The skins of what's worn, under to over, and a name for the outfit
/// (`+back`: something on the back, the pack off; nothing on its head,
/// `bare_head`: none drawn there).
fn outfit<'a>(items: &'a Items, eq: &Equipment, bare_head: bool) -> (Vec<&'a Skin>, String, bool) {
    let mut skins = Vec::new();
    let mut name = String::new();
    for layer in LAYERS {
        for (i, s) in eq.worn.iter().enumerate() {
            let Some(s) = s else { continue };
            if WORN[i] != layer || (bare_head && layer == Slot::Head) {
                continue;
            }
            let def = items.def(s.item);
            if let Some(look) = def.gear.as_ref().and_then(|g| g.look.as_ref()) {
                skins.push(look);
                name.push('+');
                name.push_str(&def.id);
            }
        }
    }
    // A cape's skin adds its collar over the armour. Only a pack skin
    // (e.g. a thruster) needs the original pack layers.
    let back = backed(items, eq.worn.iter().flatten());
    if back {
        name.push_str("+back");
    }
    (skins, name, back)
}

/// The skins of these things (what a body wore), under to over, wherever
/// each is worn (what's held has none).
pub fn skins_of<'a>(items: &'a Items, stacks: &[crate::hands::items::Stack]) -> Vec<&'a Skin> {
    let mut out = Vec::new();
    for layer in LAYERS {
        for s in stacks {
            let def = items.def(s.item);
            if let Some(g) = def.gear.as_ref().filter(|g| g.slot == layer)
                && let Some(look) = g.look.as_ref()
            {
                out.push(look);
            }
        }
    }
    out
}

/// Its art without the limbs it's lost (`wounds`): the layers of its
/// weapon arm (`front_arm`, and its aim's fan), its other arm (`back_arm`),
/// its head.
fn without(file: &mut platypus_art::ArtFile, lost: &[Limb]) {
    let gone = |l: &platypus_art::Layer| {
        lost.iter().any(|x| match x {
            Limb::Arm(0) => l.tag.as_deref() == Some("front_arm"),
            Limb::Arm(1) => l.tag.as_deref() == Some("back_arm"),
            Limb::Head => l.part.contains("head") || l.part == "blink",
            _ => false,
        })
    };
    for layers in file.poses.values_mut() {
        layers.retain(|l| !gone(l));
    }
    if lost.contains(&Limb::Arm(0)) {
        file.fans.remove("front_arm");
        file.fans.remove("guard");
    }
}

/// Draw a creature in skins (its art as written, dressed and compiled),
/// without what it's lost (and its pack, with something on its back).
fn dressed(base: &CreatureDef, kind: &str, skins: &[&Skin], name: &str, lost: &[Limb], back: bool) -> Result<CreatureDef, String> {
    let file = base.art_file.as_ref().ok_or("not drawn as text")?;
    let mut file = platypus_art::dress::dress(file, skins)?;
    without(&mut file, lost);
    if back {
        unpacked(&mut file);
    }
    let art = platypus_art::compile(&file)?;
    let mut def = base.clone();
    set_art(&mut def, &format!("{kind}{name}"), art);
    def.dressed = def.plants().then(|| Arc::new(file));
    Ok(def)
}

type Dressing<'a> = (
    Entity,
    &'a Creature,
    Ref<'a, Equipment>,
    &'a mut Animator,
    Option<Ref<'a, crate::creatures::body::parts::Severed>>,
    Option<Ref<'a, crate::creatures::body::marks::Marks>>,
    Option<&'a crate::creatures::body::hurt::Bleeds>,
);

/// Whoever's outfit changed (or whose kind was reloaded, or who was made
/// whole again: the player, waking) is drawn in it (without what it's lost).
pub fn dress(
    items: Option<Res<Items>>,
    creatures: Res<Creatures>,
    sim: Res<crate::world::SimWorld>,
    mut wardrobe: ResMut<Wardrobe>,
    mut whole: RemovedComponents<crate::creatures::body::parts::Severed>,
    mut q: Query<Dressing>,
) {
    use crate::creatures::body::marks;
    let Some(items) = items else { return };
    let all = creatures.is_changed();
    if all {
        wardrobe.0.clear();
    }
    let whole: Vec<Entity> = whole.read().collect();
    for (e, c, eq, mut anim, severed, wounds, bleeds) in &mut q {
        if !(all || whole.contains(&e) || eq.is_changed() || severed.as_ref().is_some_and(|s| s.is_changed()) || wounds.as_ref().is_some_and(|m| m.is_changed())) {
            continue;
        }
        // (Only what's drawn in its art's layers: a humanoid's arms, head.)
        let lost: Vec<Limb> = severed.map(|s| s.0.iter().copied().filter(|l| matches!(l, Limb::Arm(0) | Limb::Arm(1) | Limb::Head)).collect()).unwrap_or_default();
        let Some(base) = creatures.get(&c.kind) else {
            continue;
        };
        if base.art_file.is_none() {
            continue;
        }
        let (mut skins, mut name, back) = outfit(&items, &eq, base.bare_head);
        for l in &lost {
            name.push_str(&format!("-{l:?}"));
        }
        // Its wounds, over what it wears (each body's own: not kept).
        let marked = wounds.as_ref().filter(|m| !m.list.is_empty()).map(|m| marks::skin(&m.list, marks::Tissue::of(base.kind.as_deref()), marks::blood_color(&sim, bleeds)));
        if let Some(m) = &marked {
            skins.push(m);
        }
        let want = if skins.is_empty() && lost.is_empty() && !back {
            base.clone()
        } else if marked.is_some() {
            match dressed(base, &c.kind, &skins, &format!("{name}+wounds"), &lost, back) {
                Ok(d) => Arc::new(d),
                Err(e) => {
                    warn!("{} wounded: {e}", c.kind);
                    anim.def.clone()
                }
            }
        } else {
            let key = format!("{}{name}", c.kind);
            match wardrobe.0.get(&key) {
                Some(d) => d.clone(),
                None => match dressed(base, &c.kind, &skins, &name, &lost, back) {
                    Ok(d) => {
                        let d = Arc::new(d);
                        wardrobe.0.insert(key, d.clone());
                        d
                    }
                    Err(e) => {
                        warn!("{} in{name}: {e}", c.kind);
                        base.clone()
                    }
                },
            }
        };
        if !Arc::ptr_eq(&anim.def, &want) {
            anim.def = want;
            anim.refresh();
        }
    }
}

/// A piece's icon: what it changes on the mannequin (standing), outlined.
pub fn icon(mannequin: &platypus_art::ArtFile, skin: &Skin) -> Option<platypus_art::Pixels> {
    // (Its outline all one colour: a tinted one changes round whatever's
    // worn, and would be drawn as part of it.)
    let mannequin = &platypus_art::ArtFile { soft: false, ..mannequin.clone() };
    let bare = platypus_art::compile(mannequin).ok()?;
    let worn = platypus_art::compile(&platypus_art::dress::dress(mannequin, &[skin]).ok()?).ok()?;
    let f = bare.index("stand")?;
    let (a, b) = (&bare.frames[f], &worn.frames[f]);
    let mut out = platypus_art::Pixels::new(a.w, a.h);
    for y in 0..a.h as i32 {
        for x in 0..a.w as i32 {
            if a.get(x, y) != b.get(x, y) && b.opaque(x, y) {
                out.set(x, y, b.get(x, y));
            }
        }
    }
    let oc = mannequin.outline.unwrap_or((26, 20, 20));
    let mut edged = out.clone();
    for y in 0..a.h as i32 {
        for x in 0..a.w as i32 {
            if !out.opaque(x, y) && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| out.opaque(x + dx, y + dy)) {
                edged.set(x, y, [oc.0, oc.1, oc.2, 255]);
            }
        }
    }
    Some(edged)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gear::GearFile;

    #[test]
    fn capes_meet_the_collar_in_motion() {
        let gear: GearFile = crate::data::parse_ron(include_str!("../../../../assets/data/gear.ron")).unwrap();
        let mut player = platypus_art::parse(include_str!("../../../../assets/art/player.ron")).unwrap();
        crate::creatures::body::motion::prepare("player", &mut player);
        unpacked(&mut player);
        for item in &gear.items {
            let Some(g) = item.gear.as_ref().filter(|g| g.cape.is_some()) else { continue };
            let skin = g.look.as_ref().expect("a worn cape has a collar");
            let dressed = platypus_art::dress::dress(&player, &[skin]).unwrap();
            let art = platypus_art::compile(&dressed).unwrap();
            for (clip, poses) in &art.clips {
                for &i in &poses.frames {
                    let (x, y) = art.anchors["cape_outer"][&i];
                    let (u, v) = art.anchors["cape_inner"][&i];
                    let contact = |x: i32, y: i32| {
                        [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|&(dx, dy)| art.frames[i].opaque(x + dx, y + dy))
                    };
                    assert!(contact(x, y) && contact(u, v), "{} {clip} frame {i} detached", item.id);
                    assert!((6.0..=8.5).contains(&((x - u) as f32).hypot((y - v) as f32)), "{} {clip} frame {i} pin span", item.id);
                }
            }
        }
    }

    /// Every piece's look goes on every humanoid, and changes something
    /// (what's worn on the legs and feet, where it has legs drawn: a lanky
    /// skeleton's are its `legs`'; on the back, where it has a pack).
    #[test]
    fn every_look_dresses_every_humanoid() {
        let gear: GearFile = crate::data::parse_ron(include_str!("../../../../assets/data/gear.ron")).unwrap();
        for rig in [include_str!("../../../../assets/art/player.ron"), include_str!("../../../../assets/art/orc.ron"), include_str!("../../../../assets/art/orc_archer.ron"), include_str!("../../../../assets/art/skeleton.ron")] {
            let file = platypus_art::parse(rig).unwrap();
            let bare = platypus_art::compile(&file).unwrap();
            for item in &gear.items {
                let Some(look) = item.gear.as_ref().and_then(|g| g.look.as_ref()) else {
                    continue;
                };
                if !file.parts.keys().any(|k| k.starts_with("legs")) && item.gear.as_ref().is_some_and(|g| matches!(g.slot, Slot::Legs | Slot::Feet)) {
                    continue;
                }
                // (A back piece is drawn as the pack: none on a rig without one.)
                if !file.parts.contains_key("pack") && item.gear.as_ref().is_some_and(|g| g.slot == Slot::Back) {
                    continue;
                }
                let art = platypus_art::compile(&platypus_art::dress::dress(&file, &[look]).unwrap_or_else(|e| panic!("{}: {e}", item.id))).unwrap_or_else(|e| panic!("{}: {e}", item.id));
                let f = art.index("stand").unwrap();
                assert_ne!(art.frames[f].rgba, bare.frames[f].rgba, "{} changes nothing", item.id);
            }
        }
        let player = platypus_art::parse(include_str!("../../../../assets/art/player.ron")).unwrap();
        let helm = gear.items.iter().find(|i| i.id == "iron_helm").unwrap();
        let p = icon(&player, helm.gear.as_ref().unwrap().look.as_ref().unwrap()).unwrap();
        assert!(p.rgba.chunks(4).filter(|c| c[3] > 0).count() > 10, "the helm's icon shows the helm");
    }
}
