//! Data-gated: GitHub issue #28, allies firing for ever at a target they
//! never hurt (quirk K-009, docs/re/DELTA_SPEC.md; docs/re/ALLIES.md §4.3).
//!
//! `T_Ally` picks its target with `CheckLineBetween(ally, enemy)`, but
//! `T_AllyShoot` deals damage only if `CheckLineBetween(enemy, ally)` passes,
//! and the original's line test is not symmetric. In the reporter's floor-15
//! save (`.local/issues/i27/svgm0.obcr`, never committed; skipped when absent)
//! an ally one tile south of a motionless saucer fires at it, in Disperse
//! mode, and never hurts it. OBCR keeps this, as the original does.

use std::path::PathBuf;
use std::sync::Arc;

use obc_core::trig::Tables;
use obc_formats::DataDir;
use obc_formats::exe::MzExe;
use obc_sim::data::GameData;
use obc_sim::events::SimEvent;
use obc_sim::world::{ObjId, TicCmd, World, class};

fn reporter_save(name: &str) -> Option<World> {
    let dir = DataDir::open(obc_testdata::data_dir()?).ok()?;
    let exe = MzExe::parse(dir.read("COUNT.EXE").ok()?).ok()?;
    let data = Arc::new(GameData::load(&exe).ok()?);
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path =
        here.ancestors().map(|a| a.join(".local/issues").join(name)).find(|p| p.is_file())?;
    let (_, mut w) =
        obc_sim::save::read(&std::fs::read(path).ok()?, data, Arc::new(Tables::build())).ok()?;
    w.loadedgame = false;
    Some(w)
}

fn find(w: &World, class: u16, x: u16, y: u16) -> ObjId {
    let mut cur = w.plr().next;
    while let Some(id) = cur {
        let o = w.obj(id);
        if o.obclass == class && (o.tilex, o.tiley) == (x, y) {
            return id;
        }
        cur = o.next;
    }
    panic!("no class {class} at ({x},{y})");
}

#[test]
fn allies_fire_for_ever_at_a_saucer_their_shots_cannot_reach() {
    let Some(mut w) = reporter_save("i27/svgm0.obcr") else {
        eprintln!("SKIPPED: the game data or the reporter's save is not present");
        return;
    };
    let saucer = find(&w, class::SAUCER, 52, 44);
    let hp = w.obj(saucer).hitpoints;
    w.godmode = true;
    w.allymode = obc_sim::allies::ALLYMODE_DISPERSE; // the reporter's mode
    let mut shots = 0;
    for _ in 0..2000 {
        w.events.clear();
        w.frame(&TicCmd::default(), 2);
        let fired =
            w.events.iter().filter(|e| matches!(e, SimEvent::SoundAt { id: 45..=47, .. })).count();
        if fired > 0 && w.ally.allytarget == Some(saucer) {
            shots += fired;
        }
    }
    assert!(shots > 100, "the allies keep firing at the saucer: {shots}");
    assert_eq!(w.obj(saucer).hitpoints, hp, "and never hurt it");
}

/// K-009's fix: the same save and mode, and the allies no longer lock on to
/// the saucer they cannot hit.
#[test]
fn with_k009_allies_do_not_fire_at_a_saucer_they_cannot_reach() {
    let Some(mut w) = reporter_save("i27/svgm0.obcr") else {
        eprintln!("SKIPPED: the game data or the reporter's save is not present");
        return;
    };
    let saucer = find(&w, class::SAUCER, 52, 44);
    let hp = w.obj(saucer).hitpoints;
    w.godmode = true;
    w.allymode = obc_sim::allies::ALLYMODE_DISPERSE;
    w.fixes.set(&obc_sim::fixes::K_009, true);
    let mut shots = 0;
    for _ in 0..2000 {
        w.events.clear();
        w.frame(&TicCmd::default(), 2);
        let fired =
            w.events.iter().filter(|e| matches!(e, SimEvent::SoundAt { id: 45..=47, .. })).count();
        if fired > 0 && w.ally.allytarget == Some(saucer) {
            shots += fired;
        }
    }
    eprintln!(
        "K-009 on: {shots} shots at the saucer, hit points {} -> {}",
        hp,
        w.obj(saucer).hitpoints
    );
    assert!(
        shots <= 100 || w.obj(saucer).hitpoints != hp,
        "no endless fire at an unhurt saucer: {shots} shots"
    );
}
