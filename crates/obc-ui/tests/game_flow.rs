//! Data-gated end-to-end flows through the real screens: level completion,
//! save and load, death and the high-score entry (GAMEFLOW §5, §8, §9).

use obc_audio::Mixer;
use obc_core::input::{InputState, sc};
use obc_formats::DataDir;
use obc_sim::world::ex;
use obc_ui::assets::Assets;
use obc_ui::game::Game;
use obc_ui::screen::{Ctx, Requests, Screen, Transition};
use obc_ui::settings::Settings;

struct Harness {
    assets: Assets,
    settings: Settings,
    saves: std::path::PathBuf,
    stack: Vec<Box<dyn Screen>>,
    audio: obc_audio::MixerHandle,
    _mixer: Mixer,
}

impl Harness {
    fn new(tag: &str) -> Option<Self> {
        let dir = obc_testdata::data_dir()?;
        let assets = Assets::load(DataDir::open(dir).ok()?).ok()?;
        let (mixer, audio) = Mixer::new(48_000);
        let saves =
            std::env::temp_dir().join(format!("obcr-test-saves-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&saves);
        Some(Self {
            assets,
            settings: Settings::default(),
            saves,
            stack: Vec::new(),
            audio,
            _mixer: mixer,
        })
    }

    /// One tic of the top screen with `input`, applying its transition.
    fn tick(&mut self, input: &InputState) {
        let mut requests = Requests::default();
        let mut ctx = Ctx {
            assets: &self.assets,
            audio: &self.audio,
            input,
            settings: &mut self.settings,
            requests: &mut requests,
            save_dir: &self.saves,
        };
        let top = self.stack.last_mut().expect("empty stack");
        match top.tick(&mut ctx) {
            Transition::None => {}
            Transition::Push(s) => self.stack.push(s),
            Transition::Pop => {
                self.stack.pop();
            }
            Transition::Replace(s) => {
                self.stack.pop();
                self.stack.push(s);
            }
            Transition::Reset(s) => {
                self.stack.clear();
                self.stack.push(s);
            }
            Transition::Quit => self.stack.clear(),
        }
    }

    fn idle(&mut self, tics: u32) {
        let input = InputState::default();
        for _ in 0..tics {
            self.tick(&input);
        }
    }

    fn top(&self) -> &'static str {
        self.stack.last().map_or("none", |s| s.name())
    }

    fn game(&mut self) -> &mut Game {
        self.stack.iter_mut().rev().find_map(|s| s.game_mut()).expect("no game on the stack")
    }

    fn with_ctx<R>(&mut self, f: impl FnOnce(&mut Ctx) -> R) -> R {
        let input = InputState::default();
        let mut requests = Requests::default();
        let mut ctx = Ctx {
            assets: &self.assets,
            audio: &self.audio,
            input: &input,
            settings: &mut self.settings,
            requests: &mut requests,
            save_dir: &self.saves,
        };
        f(&mut ctx)
    }
}

/// FRAME RATE (issue #13): the game advances the world one original frame
/// every `frame_tics` tics of the 70 Hz clock, with that many tics, so the
/// simulation clock keeps real time at any setting.
#[test]
fn frame_rate_sets_the_tics_of_each_original_frame() {
    let Some(mut h) = Harness::new("framerate") else {
        eprintln!("skipped: OBC_DATA_DIR not set");
        return;
    };
    for (frame_tics, setting) in [(2u32, 2i16), (4, 4), (1, 1), (5, 9)] {
        h.settings.game.frame_tics = setting;
        let g = h.with_ctx(|ctx| Game::new(ctx, 1));
        h.stack.clear();
        h.stack.push(Box::new(g));
        h.idle(40); // past the fade-in
        // Each time the world moves, it moves `frame_tics` tics, once every
        // `frame_tics` tics of the clock.
        let (mut last, mut since, mut steps) = (h.game().world().tic, 0u32, 0u32);
        for _ in 0..60 {
            h.idle(1);
            since += 1;
            let t = h.game().world().tic;
            if t != last {
                assert_eq!(t - last, frame_tics, "FRAME RATE {setting}: world step");
                if steps > 0 {
                    assert_eq!(since, frame_tics, "FRAME RATE {setting}: clock tics per frame");
                }
                (last, since, steps) = (t, 0, steps + 1);
            }
        }
        assert_eq!(steps, 60 / frame_tics, "FRAME RATE {setting}: frames in 60 tics");
    }
    let _ = std::fs::remove_dir_all(&h.saves);
}

#[test]
fn completing_a_floor_autosaves_plays_the_sequence_and_starts_the_next() {
    let Some(mut h) = Harness::new("floor") else {
        eprintln!("skipped: OBC_DATA_DIR not set");
        return;
    };
    let g = h.with_ctx(|ctx| Game::new(ctx, 1));
    h.stack.push(Box::new(g));
    h.idle(100);
    let health = h.game().world().gamestate.health;
    h.game().world_mut().playstate = ex::COMPLETED;
    let mut saw_sequence = false;
    for _ in 0..2000 {
        h.idle(1);
        saw_sequence |= h.top() == "sequence";
        if h.top() == "game" && h.game().world().gamestate.mapon == 1 {
            break;
        }
    }
    assert!(saw_sequence, "F2 should play after a sewer floor");
    let w = h.game().world();
    assert_eq!(w.gamestate.mapon, 1);
    // +35 on the floor change, then the new level's start-health cap (400).
    assert_eq!(w.gamestate.health, (health + 35).min(400));
    let slots = h.with_ctx(|ctx| obc_ui::saves::list(ctx));
    let auto = slots[obc_ui::saves::AUTOSAVE].as_ref().expect("AutoSave written");
    assert_eq!(auto.mapon, 0, "AutoSave holds the completed floor");
    let _ = std::fs::remove_dir_all(&h.saves);
}

#[test]
fn a_saved_game_loads_and_plays() {
    let Some(mut h) = Harness::new("load") else {
        eprintln!("skipped: OBC_DATA_DIR not set");
        return;
    };
    let g = h.with_ctx(|ctx| Game::new_at(ctx, 2, 6));
    h.stack.push(Box::new(g));
    h.idle(300);
    let before = h.game().world().clone();
    h.with_ctx(|ctx| obc_ui::saves::write(ctx, 3, &before, "TEST")).unwrap();
    let (header, w) = h.with_ctx(|ctx| obc_ui::saves::read(ctx, 3)).unwrap();
    assert_eq!((header.name.as_str(), header.mapon), ("TEST", 6));
    let g = h.with_ctx(|ctx| Game::from_world(ctx, w));
    h.stack.clear();
    h.stack.push(Box::new(g));
    h.idle(300);
    let w = h.game().world();
    assert_eq!(w.gamestate.mapon, 6);
    assert_eq!(w.gamestate.score, before.gamestate.score);
    let _ = std::fs::remove_dir_all(&h.saves);
}

/// Saves `w` in slot 4 and loads it as `LoadTheGame` + `PlayLoop` would.
fn save_and_load(h: &mut Harness, w: &obc_sim::world::World) -> Game {
    h.with_ctx(|ctx| obc_ui::saves::write(ctx, 4, w, "LIGHTS")).unwrap();
    let (_, back) = h.with_ctx(|ctx| obc_ui::saves::read(ctx, 4)).unwrap();
    h.with_ctx(|ctx| Game::from_world(ctx, back))
}

/// Issue #11: the lights come from the loaded floor's generator switch, as
/// `PlayLoop`'s scan of the restored `tilemap` decides (30d6:1b3d), not from
/// floor 1's.
#[test]
fn a_loaded_floor_keeps_its_lights() {
    let Some(mut h) = Harness::new("lights") else {
        eprintln!("skipped: OBC_DATA_DIR not set");
        return;
    };
    let g = h.with_ctx(|ctx| Game::new_at(ctx, 2, 6));
    h.stack.push(Box::new(g));
    h.idle(10);
    // Lit: no switch in the off position.
    let mut lit = h.game().world().clone();
    for t in lit.tilemap.iter_mut().filter(|t| **t == 0x60) {
        *t = 0x5F;
    }
    assert_eq!(save_and_load(&mut h, &lit).lighting(), 1, "lit floor loads lit");
    // Dark: one generator switch, off.
    let mut dark = h.game().world().clone();
    for t in dark.tilemap.iter_mut().filter(|t| **t == 0x5F || **t == 0x60) {
        *t = 1;
    }
    let wall = dark.tilemap.iter().position(|&t| t == 1).unwrap();
    dark.tilemap[wall] = 0x60;
    assert_eq!(save_and_load(&mut h, &dark).lighting(), 2, "dark floor loads dark");
    let _ = std::fs::remove_dir_all(&h.saves);
}

/// Issue #12: the original's `PlayLoop` clears the Map ThermoSensor on a load
/// too (quirk K-001); the opt-in fix keeps it.
#[test]
fn the_heat_sensor_is_lost_on_load_unless_k001_is_on() {
    let Some(mut h) = Harness::new("sensor") else {
        eprintln!("skipped: OBC_DATA_DIR not set");
        return;
    };
    for (fix, kept) in [(false, false), (true, true)] {
        h.settings.game.fixes.set(&obc_sim::fixes::K_001, fix);
        let g = h.with_ctx(|ctx| Game::new_at(ctx, 2, 6));
        h.stack.clear();
        h.stack.push(Box::new(g));
        h.idle(10);
        h.game().world_mut().thermosensor = true;
        let w = h.game().world().clone();
        assert_eq!(w.fixes.on(&obc_sim::fixes::K_001), fix);
        let loaded = save_and_load(&mut h, &w);
        assert_eq!(loaded.world().thermosensor, kept, "fix {fix}");
        assert_eq!(loaded.world().fixes, w.fixes, "the save keeps its fixes");
    }
    let _ = std::fs::remove_dir_all(&h.saves);
}

#[test]
fn dying_ends_in_the_high_score_entry_then_the_menu() {
    let Some(mut h) = Harness::new("death") else {
        eprintln!("skipped: OBC_DATA_DIR not set");
        return;
    };
    let g = h.with_ctx(|ctx| Game::new(ctx, 1));
    h.stack.push(Box::new(g));
    h.idle(50);
    {
        let w = h.game().world_mut();
        w.gamestate.score = 999_999;
        w.gamestate.health = 0;
        w.playstate = ex::DIED;
    }
    let mut seen = Vec::new();
    for _ in 0..3000 {
        h.idle(1);
        if seen.last() != Some(&h.top()) {
            seen.push(h.top());
        }
        if h.top() == "high-scores" {
            break;
        }
    }
    assert_eq!(seen.last(), Some(&"high-scores"), "screens: {seen:?}");
    // Type a name and confirm.
    let input = InputState { text: "TESTER".into(), ..InputState::default() };
    h.tick(&input);
    let mut input = InputState::default();
    input.key(sc::ENTER, true, false);
    h.tick(&input);
    assert_eq!(h.settings.game.scores[0].name, "TESTER");
    assert_eq!(h.settings.game.scores[0].score, 999_999);
    h.idle(20);
    let mut input = InputState::default();
    input.key(sc::SPACE, true, false);
    h.tick(&input);
    assert_eq!(h.top(), "menu");
}

/// One key press (and release) through the screens, then a few tics.
fn press(h: &mut Harness, code: u8) {
    let mut i = InputState::default();
    i.key(code, true, false);
    h.tick(&i);
    let mut i = InputState::default();
    i.key(code, false, false);
    h.tick(&i);
    h.idle(4);
}

const F7: u8 = 0x41;

fn slot_files(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|it| it.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// Issue #23: QUICK SAVE OWN SLOT writes a separate quicksave, never one of
/// the ten slots, and QUICK LOAD (F7) brings it back.
#[test]
fn own_slot_quicksave_is_separate_and_quickload_restores_it() {
    let Some(mut h) = Harness::new("quick-own") else {
        eprintln!("skipped: OBC_DATA_DIR not set");
        return;
    };
    h.settings.game.quicksave_own = true;
    let g = h.with_ctx(|ctx| Game::new_at(ctx, 2, 6));
    h.stack.push(Box::new(g));
    h.idle(120);
    let mine = h.game().world().clone();
    h.with_ctx(|ctx| obc_ui::saves::write(ctx, 3, &mine, "MINE")).unwrap();
    let slot3 = std::fs::read(h.saves.join("svgm3.obcr")).unwrap();

    press(&mut h, sc::F9);
    assert_eq!(h.game().hud_message(), Some("QUICKSAVED"));
    assert_eq!(slot_files(&h.saves), ["quicksave.obcr", "svgm3.obcr"], "only the quicksave is new");
    assert_eq!(std::fs::read(h.saves.join("svgm3.obcr")).unwrap(), slot3, "slot 3 untouched");
    let (header, saved) =
        h.with_ctx(|ctx| obc_ui::saves::read(ctx, obc_ui::saves::QUICKSAVE)).unwrap();
    assert_eq!(header.name, "QUICKSAVE");

    // Play on, then quickload: the saved state comes back.
    h.idle(200);
    press(&mut h, F7);
    assert_eq!(h.top(), "game");
    let w = h.game().world();
    assert_eq!(
        (w.gamestate.mapon, w.gamestate.score, w.gamestate.health),
        (saved.gamestate.mapon, saved.gamestate.score, saved.gamestate.health)
    );
    let (p, q) = (w.plr(), saved.plr());
    assert_eq!((p.x, p.y, p.angle), (q.x, q.y, q.angle), "back where the quicksave was");
    let _ = std::fs::remove_dir_all(&h.saves);
}

/// LAST SLOT (the default) is the original's F9: the slot last saved from
/// the menu, or NO CURRENT SAVE; F7 loads that slot.
#[test]
fn last_slot_quicksave_is_the_originals() {
    let Some(mut h) = Harness::new("quick-last") else {
        eprintln!("skipped: OBC_DATA_DIR not set");
        return;
    };
    assert!(!h.settings.game.quicksave_own, "LAST SLOT by default");
    let g = h.with_ctx(|ctx| Game::new_at(ctx, 2, 6));
    h.stack.push(Box::new(g));
    h.idle(120);
    press(&mut h, sc::F9);
    assert_eq!(h.game().hud_message(), Some("NO CURRENT SAVE"));
    assert!(slot_files(&h.saves).is_empty());

    let w = h.game().world().clone();
    h.with_ctx(|ctx| obc_ui::saves::write(ctx, 2, &w, "MINE")).unwrap();
    h.settings.game.quicksave_slot = Some(2);
    h.idle(30);
    press(&mut h, sc::F9);
    assert_eq!(h.game().hud_message(), Some("SAVED MINE"));
    assert_eq!(slot_files(&h.saves), ["svgm2.obcr"], "no separate quicksave");
    let (_, saved) = h.with_ctx(|ctx| obc_ui::saves::read(ctx, 2)).unwrap();
    h.idle(200);
    press(&mut h, F7);
    let q = saved.plr();
    let p = h.game().world().plr();
    assert_eq!((p.x, p.y, p.angle), (q.x, q.y, q.angle), "F7 loaded slot 2");
    let _ = std::fs::remove_dir_all(&h.saves);
}

/// QUICK LOAD with nothing to load says so and the game goes on.
#[test]
fn quickload_with_nothing_saved_keeps_playing() {
    let Some(mut h) = Harness::new("quick-none") else {
        eprintln!("skipped: OBC_DATA_DIR not set");
        return;
    };
    h.settings.game.quicksave_own = true;
    let g = h.with_ctx(|ctx| Game::new_at(ctx, 2, 6));
    h.stack.push(Box::new(g));
    h.idle(120);
    let before = h.game().world().tic;
    press(&mut h, F7);
    assert_eq!(h.top(), "game");
    assert_eq!(h.game().hud_message(), Some("NO QUICKSAVE"));
    h.idle(20);
    assert!(h.game().world().tic > before, "still playing");
    let _ = std::fs::remove_dir_all(&h.saves);
}
