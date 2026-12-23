//! `PLATYPUS_GAITLOG=file`, in any scenario: how a legged creature of
//! `PLATYPUS_KIND` moves, a line a frame, as it's drawn: the time, its box
//! and speed, its body (grip, turned frame, mirrored, its `back` view) and
//! each leg (knee, foot, whether it's down). `tools/gait.py` reads it: how
//! far planted feet slide, how often knees and the body jump, steps a
//! second.
//!
//! `PLATYPUS_CLOCK=60`: every frame is a 60th of a second, however long it
//! took to make (the same motion on a busy machine as on an idle one).

use super::*;
use std::io::Write;

pub(super) fn gait_log(time: Res<Time>, sim: Res<SimWorld>, q: Query<(Entity, &crate::creatures::Creature, &Kinematics, &crate::creatures::body::legs::Legs)>, mut out: Local<Option<std::io::BufWriter<std::fs::File>>>, mut kind: Local<String>) {
    if out.is_none() {
        let Ok(path) = std::env::var("PLATYPUS_GAITLOG") else { return };
        match std::fs::File::create(&path) {
            Ok(f) => *out = Some(std::io::BufWriter::new(f)),
            Err(e) => return error!("gait: {path}: {e}"),
        }
        *kind = std::env::var("PLATYPUS_KIND").unwrap_or_else(|_| "spider".into());
    }
    let Some(out) = out.as_mut() else { return };
    for (e, _, k, legs) in q.iter().filter(|(_, c, ..)| c.kind == *kind) {
        let (grip, index, flip, back) = legs.body_drawn();
        let mut line = format!(
            "{:.4} {} {:.2} {:.2} {:.1} {:.1} {} {:.2} {:.2} {index} {} {}",
            time.elapsed_secs(),
            e.index(),
            k.body.pos.x,
            k.body.pos.y,
            k.body.vel.x,
            k.body.vel.y,
            (k.loco.grounded() || k.loco.clinging().is_some()) as u8,
            grip.x,
            grip.y,
            flip as u8,
            back as u8
        );
        for (_, knee, foot, down) in legs.limbs(&sim) {
            line += &format!(" {:.2} {:.2} {:.2} {:.2} {}", knee.x, knee.y, foot.x, foot.y, down as u8);
        }
        let _ = writeln!(out, "{line}");
    }
    let _ = out.flush();
}

/// (Every frame: `replay.rs` puts it back to the real clock.)
pub(super) fn clock(mut strategy: ResMut<bevy::time::TimeUpdateStrategy>) {
    static FPS: std::sync::LazyLock<Option<f64>> = std::sync::LazyLock::new(|| std::env::var("PLATYPUS_CLOCK").ok().and_then(|v| v.parse().ok()).filter(|f| *f >= 1.0));
    if let Some(fps) = *FPS {
        *strategy = bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f64(1.0 / fps));
    }
}
