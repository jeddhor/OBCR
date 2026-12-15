//! Front end: intro and title (`DemoLoop` 1497:1442), the control panel
//! (`US_ControlPanel` 1618:061a, GAMEFLOW §4), help, quit and credits.
//! The OPTIONS screen holds the port's own settings (display, controls,
//! audio); it opens with O from the main menu, or from AUDIO MIX.

use std::sync::Arc;

use obc_audio::{AudioCommand, Pan, Volumes};
use obc_core::input::{InputState, pad, sc};
use obc_render::Framebuffer;
use obc_render::draw2d::{draw_pic, draw_text, text_width};
use obc_render::palette::{Palette, faded};
use obc_sim::world::World;

use crate::assets::Assets;
use crate::game::Game;
use crate::present::Aspect;
use crate::saves;
use crate::screen::{Ctx, Frame, Screen, Transition};
use crate::sound::DIGI_RATE;

/// Full-screen pictures (VGAGRAPH pic numbers).
mod pic {
    pub const STORY: usize = 1;
    pub const TITLE: usize = 2;
    pub const HELP: usize = 3;
    pub const MENU: usize = 4;
    pub const CITY: usize = 5;
    pub const CREDITS: usize = 6;
    pub const VICTORY: usize = 7;
    pub const CITY_BLUE: usize = 8;
    pub const SPLAT: usize = 20;
    pub const CURSOR_OFF: usize = 22;
    pub const CURSOR_ON: usize = 23;
}

/// Menu sound (`SD_PlaySound(85)` per cursor step).
pub(crate) const MOVE_SOUND: u16 = 85;
/// `TicDelay(20)` between repeated cursor steps.
const REPEAT_TICS: u32 = 20;

/// Nearest palette entry to an 8-bit colour.
pub fn nearest(pal: &Palette, rgb: [u8; 3]) -> u8 {
    let d =
        |c: &[u8; 3]| -> i32 { (0..3).map(|i| (i32::from(c[i]) - i32::from(rgb[i])).pow(2)).sum() };
    (0..256).min_by_key(|&i| d(&pal[i])).unwrap_or(0) as u8
}

/// Nearest palette entry to an 8-bit colour other than `not`.
pub fn nearest_except(pal: &Palette, rgb: [u8; 3], not: u8) -> u8 {
    let d =
        |c: &[u8; 3]| -> i32 { (0..3).map(|i| (i32::from(c[i]) - i32::from(rgb[i])).pow(2)).sum() };
    (0..256).filter(|&i| i != usize::from(not)).min_by_key(|&i| d(&pal[i])).unwrap_or(0) as u8
}

pub(crate) fn play_digi(ctx: &Ctx, id: u16) {
    if let Some(d) = ctx.assets.digi.get(usize::from(id)).filter(|d| !d.is_empty()) {
        ctx.audio.send(AudioCommand::PlayDigi {
            channel: 0,
            samples: Arc::from(d.as_slice()),
            rate: DIGI_RATE,
            pan: Pan::default(),
        });
    }
}

/// `StartCPMusic(song)` (1618:1efc); returns at once with `cdmusic`.
fn start_cp_music(ctx: &Ctx, song: usize) {
    if crate::cdaudio::active(ctx) {
        return;
    }
    if let Ok(m) = ctx.assets.audio.music(300 + song) {
        ctx.audio.send(AudioCommand::StartMusic(Arc::from(m)));
    }
}

fn any_key(input: &InputState) -> bool {
    input.events.iter().any(|e| e.down && !e.repeat) || input.pad.buttons & !input.pad_prev != 0
}

fn select(input: &InputState) -> bool {
    input.pressed(sc::ENTER)
        || input.pressed(sc::SPACE)
        || input.pad_pressed(pad::SOUTH | pad::START)
}

fn back(input: &InputState) -> bool {
    input.pressed(sc::ESCAPE) || input.pad_pressed(pad::EAST | pad::BACK)
}

/// A pixel order for `FizzleFade`: pixel (x, y) appears at frame `fizzle(x, y) % frames`.
fn fizzle(x: usize, y: usize) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^ (h >> 12)
}

/// Draws a full-screen pic into the layer (no transparency).
fn show_pic(out: &mut Frame, a: &Assets, n: usize) {
    out.frame.clear(0);
    out.layer.clear(0);
    if let Some(p) = a.pics.get(n) {
        draw_pic(out.layer, p, 0, 0);
    }
    out.layer_key = None;
}

/// A centred message window on the 320×200 layer, picture palette colours.
pub fn message_box(fb: &mut Framebuffer, a: &Assets, pal: &Palette, lines: &[&str]) {
    let Some(font) = a.fonts.first() else { return };
    let lh = i32::from(font.height) + 2;
    let w = lines.iter().map(|l| text_width(font, l.as_bytes())).max().unwrap_or(0) + 20;
    let h = lh * lines.len() as i32 + 12;
    let (x, y) = (160 - w / 2, 100 - h / 2);
    fb.bar(x - 2, y - 2, w + 4, h + 4, nearest(pal, [255, 255, 255]));
    fb.bar(x, y, w, h, nearest(pal, [24, 24, 72]));
    let fg = nearest(pal, [255, 255, 255]);
    for (i, l) in lines.iter().enumerate() {
        let tw = text_width(font, l.as_bytes());
        draw_text(fb, font, l.as_bytes(), 160 - tw / 2, y + 6 + lh * i as i32, fg);
    }
}

// ---------------------------------------------------------------- title

/// Intro (pic 1), title (pic 2) with gunfire and splats, then the menu.
pub struct Title {
    stage: u8,
    t: u32,
    splats: Vec<(i32, i32, u32)>,
    /// `PlaySequence("F1")` has run (`introshown`).
    f1: bool,
}

/// Fades in `DemoLoop` (`VL_FadeOut(…, 80)` unless stated).
const FADE: u32 = 80;

impl Title {
    pub fn new() -> Self {
        // Presentation-only random positions: the original's 24 US_RndT calls
        // precede NewGame, which reseeds nothing in single player, but OBCR's
        // simulation starts every game at rndindex 0 (DESIGN determinism).
        let mut rng = obc_core::rng::Rng::new();
        let mut r = || i32::from(rng.rnd_t());
        let mut splats = Vec::new();
        let mut when = 0u32;
        for i in 0..9 {
            let x = if i % 2 == 0 { r() % 125 } else { 300 - r() % 125 };
            let y = if i % 4 < 2 { r() % 60 } else { 180 - r() % 60 };
            splats.push((x, y, when));
            when += match i {
                1 | 5 => (r() % 10) as u32,
                2 | 6 => (r() % 20) as u32,
                3 | 7 => (r() % 30) as u32,
                _ => 0,
            } + 4;
        }
        Self { stage: 0, t: 0, splats, f1: false }
    }
}

impl Default for Title {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen for Title {
    fn name(&self) -> &'static str {
        "title"
    }

    fn tick(&mut self, ctx: &mut Ctx) -> Transition {
        if self.stage == 0 && self.t == 0 && !self.f1 {
            start_cp_music(ctx, 8);
            // DemoLoop step 4: PlaySequence("F1"), the CD's opening movie.
            self.f1 = true;
            if let Some(s) = crate::sequence::Sequence::load(ctx.assets, "F1") {
                return Transition::Push(Box::new(s));
            }
        }
        let key = any_key(ctx.input);
        self.t += 1;
        // Stages: 0 story fade-in (65), 1 story hold (275), 2 fade-out,
        // 3 title + sound (100), 4 splats, 5 hold (210), 6 fade-out.
        let next = match self.stage {
            0 => self.t >= 65 || key,
            1 => self.t >= 275 || key,
            2 => self.t >= FADE,
            3 => {
                if self.t == 1 {
                    play_digi(ctx, 86);
                }
                self.t >= 100 || key
            }
            4 => self.t > self.splats.last().map_or(0, |s| s.2) || key,
            5 => self.t >= 210 || key,
            _ => self.t >= FADE / 4 || key,
        };
        if next {
            if self.stage == 6 || (key && self.stage >= 3) {
                return Transition::Replace(main_menu(ctx.assets));
            }
            self.stage = if key && self.stage < 2 { 2 } else { self.stage + 1 };
            self.t = 0;
        }
        Transition::None
    }

    fn draw(&mut self, a: &Assets, out: &mut Frame) {
        let n = if self.stage < 3 { pic::STORY } else { pic::TITLE };
        show_pic(out, a, n);
        if self.stage >= 4
            && let Some(p) = a.pics.get(pic::SPLAT)
        {
            let shown = if self.stage == 4 { self.t } else { u32::MAX };
            for &(x, y, when) in &self.splats {
                if when <= shown {
                    obc_render::draw2d::draw_pic_masked(out.layer, p, x, y, 0);
                }
            }
        }
        out.palette = match self.stage {
            0 => faded(&a.picpal, 65 - self.t.min(65) as i32, 65, [0, 0, 0]),
            2 => faded(&a.picpal, self.t as i32, FADE as i32, [0, 0, 0]),
            6 => faded(&a.picpal, self.t as i32, (FADE / 4) as i32, [0, 0, 0]),
            _ => a.picpal,
        };
    }
}

// ---------------------------------------------------------------- control panel

struct Item {
    x: i32,
    y: i32,
    hotkey: u8,
}

const ITEMS: [Item; 10] = [
    Item { x: 283, y: 11, hotkey: 0x2F },  // VIEW SIZE (V)
    Item { x: 283, y: 25, hotkey: 0x19 },  // GAME TYPE (P)
    Item { x: 283, y: 41, hotkey: 0x23 },  // HIGH SCORES (H)
    Item { x: 283, y: 56, hotkey: 0x32 },  // AUDIO MIX (M)
    Item { x: 283, y: 85, hotkey: 0x31 },  // START GAME (N)
    Item { x: 283, y: 112, hotkey: 0x2E }, // CONTINUE (C)
    Item { x: 283, y: 127, hotkey: 0x1E }, // ABORT GAME (A)
    Item { x: 283, y: 142, hotkey: 0x10 }, // EXIT TO DOS (Q)
    Item { x: 283, y: 171, hotkey: 0x26 }, // LOAD GAME (L)
    Item { x: 283, y: 185, hotkey: 0x1F }, // SAVE GAME (S)
];

const VIEW_SIZE: usize = 0;
const GAME_TYPE: usize = 1;
const HIGH_SCORES: usize = 2;
const AUDIO_MIX: usize = 3;
const START_GAME: usize = 4;
const CONTINUE: usize = 5;
const ABORT_GAME: usize = 6;
const EXIT: usize = 7;
const LOAD_GAME: usize = 8;
const SAVE_GAME: usize = 9;

#[derive(Debug, Clone, PartialEq)]
enum Mode {
    Items,
    ViewSize,
    GameType,
    Confirm(usize),
    /// Pic 3 (the original keys), then the KEY BINDINGS screen.
    Help(u32),
    FadeIn(u32),
}

pub struct Menu {
    in_game: bool,
    cur: usize,
    blink: u32,
    repeat: u32,
    mode: Mode,
    /// Copies of the settings shown on the menu, refreshed every tic.
    viewsize: u16,
    gametype: i16,
    /// The game as it was when the panel opened, for SAVE GAME.
    world: Option<Box<World>>,
    /// The active mod's title (none for the original game), and the settings
    /// it was looked up for.
    campaign_title: Option<String>,
    campaign_key: Option<(String, Option<std::path::PathBuf>)>,
}

/// The main menu, out of game.
pub fn main_menu(_a: &Assets) -> Box<dyn Screen> {
    Box::new(Menu::new(false))
}

/// The control panel over a running game (Esc), holding a copy of the world.
pub fn in_game(world: Box<World>) -> Box<dyn Screen> {
    let mut m = Menu::new(true);
    m.world = Some(world);
    Box::new(m)
}

impl Menu {
    fn new(in_game: bool) -> Self {
        Self {
            world: None,
            in_game,
            cur: if in_game { CONTINUE } else { START_GAME },
            blink: 0,
            repeat: 0,
            mode: Mode::FadeIn(0),
            viewsize: 18,
            gametype: 1,
            campaign_title: None,
            campaign_key: None,
        }
    }

    fn active(&self, i: usize) -> bool {
        match i {
            GAME_TYPE | START_GAME => !self.in_game,
            CONTINUE | ABORT_GAME => self.in_game,
            // Game types 4–6 cannot be saved or loaded (GAMEFLOW §4).
            SAVE_GAME => {
                self.in_game && self.world.as_ref().is_some_and(|w| w.gamestate.difficulty < 4)
            }
            LOAD_GAME => !self.in_game && self.gametype < 4,
            _ => true,
        }
    }

    fn step(&mut self, dir: i32) {
        let mut i = self.cur as i32;
        for _ in 0..ITEMS.len() {
            i = (i + dir).rem_euclid(ITEMS.len() as i32);
            if self.active(i as usize) {
                break;
            }
        }
        self.cur = i as usize;
        self.blink = 0;
    }

    fn activate(&mut self, ctx: &mut Ctx) -> Transition {
        match self.cur {
            VIEW_SIZE => self.mode = Mode::ViewSize,
            GAME_TYPE => self.mode = Mode::GameType,
            HIGH_SCORES => {
                return Transition::Push(Box::new(HighScores::new(ctx, None).view_only()));
            }
            AUDIO_MIX => return Transition::Push(Box::new(Options::new(true))),
            START_GAME => {
                let gametype = ctx.settings.game.gametype.clamp(0, 6);
                if gametype >= 4 {
                    // NetSetup (358f:0959); Esc there returns to this menu.
                    return Transition::Push(Box::new(crate::netui::NetSetup::new(ctx, gametype)));
                }
                ctx.audio.send(AudioCommand::StopMusic);
                return Transition::Reset(Box::new(Game::new(ctx, gametype)));
            }
            CONTINUE => return Transition::Pop,
            ABORT_GAME | EXIT => self.mode = Mode::Confirm(self.cur),
            LOAD_GAME => return Transition::Push(Box::new(SlotMenu::new(ctx, None))),
            SAVE_GAME => {
                if let Some(w) = &self.world {
                    return Transition::Push(Box::new(SlotMenu::new(ctx, Some(w.clone()))));
                }
            }
            _ => {}
        }
        Transition::None
    }
}

impl Screen for Menu {
    fn name(&self) -> &'static str {
        "menu"
    }

    fn tick(&mut self, ctx: &mut Ctx) -> Transition {
        let input = ctx.input;
        ctx.requests.relative_mouse = Some(false);
        if matches!(self.mode, Mode::FadeIn(0)) {
            start_cp_music(ctx, 0);
        }
        self.blink += 1;
        if self.blink > 535 {
            self.blink = 501;
        }
        let up = input.down(sc::UP) || input.pad.held(pad::DPAD_UP) || input.pad.left_y < -0.6;
        let down = input.down(sc::DOWN) || input.pad.held(pad::DPAD_DOWN) || input.pad.left_y > 0.6;
        let dir = i32::from(down) - i32::from(up);
        let fresh = input.pressed(sc::UP)
            || input.pressed(sc::DOWN)
            || input.pad_pressed(pad::DPAD_UP | pad::DPAD_DOWN);
        if dir == 0 {
            self.repeat = 0;
        } else if fresh {
            self.repeat = REPEAT_TICS;
        }
        let edge = dir != 0
            && (fresh || {
                self.repeat = self.repeat.saturating_sub(1);
                self.repeat == 0
            });
        if edge && !fresh {
            self.repeat = REPEAT_TICS;
        }

        let t = self.tick_mode(ctx, dir, edge);
        self.viewsize = ctx.settings.game.viewsize;
        self.gametype = ctx.settings.game.gametype;
        let key = (ctx.settings.game.active_mod.clone(), ctx.settings.game.mod_path.clone());
        if self.campaign_key.as_ref() != Some(&key) {
            let path = match &key {
                (_, Some(p)) => Some(p.clone()),
                (id, None) if id.is_empty() => None,
                (id, None) => crate::campaign::find_installed(ctx.save_dir, id),
            };
            self.campaign_title = path
                .and_then(|p| obc_formats::modpack::open(&p).ok())
                .map(|m| m.manifest.info.title);
            self.campaign_key = Some(key);
        }
        t
    }

    fn draw(&mut self, a: &Assets, out: &mut Frame) {
        self.draw_menu(a, out);
    }
}

impl Menu {
    fn tick_mode(&mut self, ctx: &mut Ctx, dir: i32, edge: bool) -> Transition {
        let input = ctx.input;
        match self.mode.clone() {
            Mode::FadeIn(t) => {
                self.mode = if t >= 10 { Mode::Items } else { Mode::FadeIn(t + 1) };
            }
            Mode::Items => {
                if edge {
                    self.step(dir);
                    play_digi(ctx, MOVE_SOUND);
                }
                if back(input) {
                    if self.in_game {
                        return Transition::Pop;
                    }
                    self.mode = Mode::Confirm(EXIT);
                    return Transition::None;
                }
                if input.pressed(sc::H) && !self.in_game {
                    self.mode = Mode::Help(0);
                    return Transition::None;
                }
                if input.pressed(sc::O) {
                    return Transition::Push(Box::new(Options::new(false)));
                }
                // D: the MODS screen (out of game only: a game keeps its campaign).
                if input.pressed(0x20) && !self.in_game {
                    return Transition::Push(Box::new(Mods::new(ctx)));
                }
                if let Some(i) = ITEMS
                    .iter()
                    .enumerate()
                    .position(|(i, it)| input.pressed(it.hotkey) && self.active(i))
                {
                    self.cur = i;
                    return self.activate(ctx);
                }
                if select(input) {
                    return self.activate(ctx);
                }
            }
            Mode::ViewSize => {
                let v = &mut ctx.settings.game.viewsize;
                // Up enlarges; Down or Right shrinks (the original's quirk).
                if input.pressed(sc::UP) || input.pad_pressed(pad::DPAD_UP) {
                    *v = (*v + 2).min(20);
                }
                if input.pressed(sc::DOWN)
                    || input.pressed(sc::RIGHT)
                    || input.pad_pressed(pad::DPAD_DOWN)
                {
                    *v = v.saturating_sub(2).max(12);
                }
                if back(input) || select(input) {
                    self.mode = Mode::Items;
                }
            }
            Mode::GameType => {
                let g = &mut ctx.settings.game.gametype;
                if input.pressed(sc::UP) || input.pad_pressed(pad::DPAD_UP) {
                    *g = (*g + 1).min(6);
                }
                if input.pressed(sc::DOWN)
                    || input.pressed(sc::RIGHT)
                    || input.pad_pressed(pad::DPAD_DOWN)
                {
                    *g = (*g - 1).max(0);
                }
                if back(input) || select(input) {
                    self.mode = Mode::Items;
                }
            }
            Mode::Confirm(what) => {
                if input.pressed(sc::Y) || input.pad_pressed(pad::SOUTH) {
                    return match what {
                        EXIT => {
                            ctx.audio.send(AudioCommand::StopMusic);
                            Transition::Reset(Box::new(QuitScreen::default()))
                        }
                        _ => Transition::Reset(main_menu(ctx.assets)),
                    };
                }
                if input.pressed(sc::N) || back(input) {
                    self.mode = Mode::Items;
                }
            }
            Mode::Help(t) => {
                // Then OBCR's own controls: the live bindings, editable.
                if t > 5 && any_key(input) {
                    self.mode = Mode::Items;
                    return Transition::Push(Box::new(crate::rebind::Rebind::new()));
                }
                self.mode = Mode::Help(t + 1);
            }
        }
        Transition::None
    }

    fn draw_menu(&mut self, a: &Assets, out: &mut Frame) {
        let pal = a.picpal;
        if let Mode::Help(t) = self.mode {
            show_pic(out, a, pic::MENU);
            if let Some(h) = a.pics.get(pic::HELP) {
                // FizzleFade over 5 frames (2 tics each).
                let shown = (t / 2).min(5);
                for y in 0..200 {
                    for x in 0..320 {
                        if fizzle(x, y) % 5 < shown {
                            out.layer.pixels[y * 320 + x] = h.pixels[y * 320 + x];
                        }
                    }
                }
            }
            out.palette = pal;
            return;
        }
        show_pic(out, a, pic::MENU);
        // Cursor blink (HandleMenu): on, then off at 525–535, repeating from 501.
        let lit = !(525..=535).contains(&self.blink);
        for (i, it) in ITEMS.iter().enumerate() {
            let p = if i == self.cur && lit { pic::CURSOR_ON } else { pic::CURSOR_OFF };
            if let Some(c) = a.pics.get(p) {
                draw_pic(out.layer, c, it.x, it.y);
            }
        }
        let fg = nearest(&pal, [255, 255, 255]);
        let red = nearest(&pal, [255, 40, 40]);
        if let Some(font) = a.fonts.first() {
            // VIEW SIZE at (294/297, 9) and GAME TYPE at (298, 23).
            let vs = match self.viewsize {
                12 => "XS",
                14 => "S",
                16 => "M",
                18 => "L",
                20 => "XL",
                _ => "??",
            };
            let x = if vs.len() > 1 { 294 } else { 297 };
            let c = if self.mode == Mode::ViewSize { fg } else { red };
            draw_text(out.layer, font, vs.as_bytes(), x, 9, c);
            let gt = ["1", "2", "3", "R", "N", "T", "M"][self.gametype.clamp(0, 6) as usize];
            let c = if self.mode == Mode::GameType { fg } else { red };
            draw_text(out.layer, font, gt.as_bytes(), 298, 23, c);
            if matches!(self.mode, Mode::ViewSize | Mode::GameType) {
                draw_text(out.layer, font, b"UP / DOWN", 4, 186, fg);
            } else if !self.in_game {
                draw_text(out.layer, font, b"O OPTIONS   D MODS", 4, 186, fg);
            }
            if let Some(t) = &self.campaign_title {
                let t = fit(font, &format!("MOD: {}", t.to_ascii_uppercase()), 200);
                draw_text(out.layer, font, t.as_bytes(), 4, 174, nearest(&pal, [255, 220, 0]));
            }
        }
        match &self.mode {
            Mode::Confirm(EXIT) => message_box(out.layer, a, &pal, &["BACK TO DOS ", "Y/N"]),
            Mode::Confirm(_) => message_box(out.layer, a, &pal, &["ABORT THIS GAME Y/N "]),
            _ => {}
        }
        out.palette = match self.mode {
            Mode::FadeIn(t) => faded(&pal, 10 - t.min(10) as i32, 10, [0, 0, 0]),
            _ => pal,
        };
    }
}

// ---------------------------------------------------------------- load / save

/// Text entry for save names and high scores (`US_LineInput`).
#[derive(Debug, Clone, Default)]
struct LineInput {
    text: String,
    max: usize,
}

impl LineInput {
    /// Applies this tic's typing. Returns Some(true) on Enter, Some(false) on Esc.
    fn update(&mut self, input: &InputState) -> Option<bool> {
        for c in input.text.chars() {
            if (' '..='~').contains(&c) && self.text.len() < self.max {
                self.text.push(c);
            }
        }
        if input.pressed(sc::BACKSPACE) {
            self.text.pop();
        }
        if input.pressed(sc::ENTER) {
            return Some(true);
        }
        if input.pressed(sc::ESCAPE) {
            return Some(false);
        }
        None
    }
}

/// LOAD GAME / SAVE GAME slot list (GAMEFLOW §9.1): ten slots, the last is
/// AutoSave (loadable, not writable from the menu). LOAD also lists OBCR's
/// separate quicksave when there is one (QUICK SAVE OWN SLOT, issue #23).
pub struct SlotMenu {
    world: Option<Box<World>>,
    slots: Vec<Option<obc_sim::save::SaveHeader>>,
    /// The quicksave's header (loading only), shown as an eleventh row.
    quick: Option<obc_sim::save::SaveHeader>,
    cur: usize,
    editing: Option<LineInput>,
    error: Option<(String, u32)>,
}

impl SlotMenu {
    /// `world` set: save it; otherwise load.
    fn new(ctx: &Ctx, world: Option<Box<World>>) -> Self {
        let slots = saves::list(ctx);
        let quick = if world.is_none() { saves::quick_header(ctx) } else { None };
        let cur = if world.is_some() {
            ctx.settings.game.quicksave_slot.map_or(0, usize::from).min(saves::AUTOSAVE - 1)
        } else {
            slots.iter().position(Option::is_some).unwrap_or(0)
        };
        Self { world, slots, quick, cur, editing: None, error: None }
    }

    fn saving(&self) -> bool {
        self.world.is_some()
    }

    /// Rows shown: the ten slots, and the quicksave when loading one.
    fn rows(&self) -> usize {
        saves::SLOTS + usize::from(self.quick.is_some())
    }

    /// Whether row `i` holds a game to load.
    fn filled(&self, i: usize) -> bool {
        if i == saves::QUICKSAVE { self.quick.is_some() } else { self.slots[i].is_some() }
    }

    fn label(&self, i: usize) -> String {
        if i == saves::QUICKSAVE {
            return self.quick.as_ref().map_or_else(
                || "QuickSave".into(),
                |h| format!("QuickSave  FLOOR {}", h.mapon + 1),
            );
        }
        match &self.slots[i] {
            Some(h) if i == saves::AUTOSAVE => format!("AutoSave  FLOOR {}", h.mapon + 1),
            Some(h) => format!("{}  FLOOR {}", h.name, h.mapon + 1),
            None if i == saves::AUTOSAVE => "AutoSave".into(),
            None if self.saving() => "available".into(),
            None => "empty".into(),
        }
    }

    /// Writes the held world to the current slot; true on success.
    fn save(&mut self, ctx: &mut Ctx, name: &str) -> bool {
        let Some(w) = &self.world else { return false };
        match saves::write(ctx, self.cur, w, name) {
            Ok(()) => {
                ctx.settings.game.quicksave_slot = Some(self.cur as u8);
                true
            }
            Err(e) => {
                self.error = Some((format!("CANT SAVE: {e}"), 175));
                false
            }
        }
    }
}

impl Screen for SlotMenu {
    fn name(&self) -> &'static str {
        "slots"
    }

    fn tick(&mut self, ctx: &mut Ctx) -> Transition {
        let input = ctx.input;
        ctx.requests.relative_mouse = Some(false);
        if let Some((_, t)) = &mut self.error {
            *t = t.saturating_sub(1);
            if *t == 0 || any_key(input) {
                self.error = None;
            }
            return Transition::None;
        }
        if let Some(edit) = &mut self.editing {
            ctx.requests.text_input = Some(true);
            match edit.update(input) {
                Some(true) if !edit.text.trim().is_empty() => {
                    let name = edit.text.trim().to_string();
                    self.editing = None;
                    ctx.requests.text_input = Some(false);
                    return if self.save(ctx, &name) { Transition::Pop } else { Transition::None };
                }
                Some(false) => {
                    self.editing = None;
                    ctx.requests.text_input = Some(false);
                }
                _ => {}
            }
            return Transition::None;
        }
        if back(input) {
            return Transition::Pop;
        }
        let last = if self.saving() { saves::AUTOSAVE - 1 } else { self.rows() - 1 };
        if input.pressed(sc::UP) || input.pad_pressed(pad::DPAD_UP) {
            self.cur = if self.cur == 0 { last } else { self.cur - 1 };
            play_digi(ctx, MOVE_SOUND);
        }
        if input.pressed(sc::DOWN) || input.pad_pressed(pad::DPAD_DOWN) {
            self.cur = if self.cur >= last { 0 } else { self.cur + 1 };
            play_digi(ctx, MOVE_SOUND);
        }
        if !select(input) {
            return Transition::None;
        }
        if self.saving() {
            let text = self.slots[self.cur].as_ref().map(|h| h.name.clone()).unwrap_or_default();
            if input.pad_pressed(pad::SOUTH | pad::START) {
                // A gamepad has no keyboard: keep the slot's name or number it.
                let name = if text.is_empty() { format!("SLOT {}", self.cur + 1) } else { text };
                return if self.save(ctx, &name) { Transition::Pop } else { Transition::None };
            }
            self.editing = Some(LineInput { text, max: saves::NAME_MAX });
            ctx.requests.text_input = Some(true);
        } else if self.filled(self.cur) {
            return match saves::read(ctx, self.cur) {
                Ok((_, w)) => {
                    ctx.audio.send(AudioCommand::StopMusic);
                    Transition::Reset(Box::new(Game::from_world(ctx, w)))
                }
                Err(e) => {
                    self.error = Some((format!("CANT LOAD: {e}"), 175));
                    Transition::None
                }
            };
        }
        Transition::None
    }

    fn draw(&mut self, a: &Assets, out: &mut Frame) {
        show_pic(out, a, pic::CITY_BLUE);
        let pal = a.picpal;
        let fg = nearest(&pal, [255, 255, 255]);
        let hi = nearest(&pal, [255, 220, 0]);
        let dim = nearest(&pal, [140, 140, 170]);
        let Some(font) = a.fonts.first() else { return };
        let title: &[u8] = if self.saving() { b"SAVE GAME" } else { b"LOAD GAME" };
        let tw = text_width(font, title);
        draw_text(out.layer, font, title, 160 - tw / 2, 4, hi);
        // Eleven rows (with the quicksave) sit a little closer.
        let step = if self.rows() > saves::SLOTS { 15 } else { 17 };
        for i in 0..self.rows() {
            let y = 24 + step * i as i32;
            let inactive = self.saving() && i == saves::AUTOSAVE;
            let c = if inactive {
                dim
            } else if i == self.cur {
                hi
            } else {
                fg
            };
            if i == self.cur
                && let Some(p) = a.pics.get(pic::CURSOR_ON)
            {
                draw_pic(out.layer, p, 18, y + 2);
            }
            let text = match &self.editing {
                Some(e) if i == self.cur => format!("{}_", e.text),
                _ => self.label(i),
            };
            out.layer.bar(32, y, 270, 14, nearest(&pal, [16, 16, 48]));
            draw_text(out.layer, font, text.as_bytes(), 36, y + 1, c);
        }
        if let Some((m, _)) = &self.error {
            message_box(out.layer, a, &pal, &[m.as_str()]);
        }
        out.palette = pal;
    }
}

// ---------------------------------------------------------------- high scores

/// The default table in the executable (`COUNT.EXE` file 0x383E4,
/// DATA_FORMATS §7; `BCCD.EXE` 0x38994).
fn default_scores(a: &Assets) -> Vec<crate::settings::Score> {
    a.exe
        .file(a.release.release.scores_offset, 7 * 28)
        .ok()
        .and_then(|b| obc_formats::config::parse_high_scores(b).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|h| crate::settings::Score { name: h.name, score: h.score, completed: h.completed })
        .collect()
}

/// `DrawHighScores(enter)` (2f4d:1422, GAMEFLOW §8) on pic 8. With a new
/// qualifying score, its row is boxed and the name typed (18 characters).
pub struct HighScores {
    scores: Vec<crate::settings::Score>,
    editing: Option<(usize, LineInput)>,
    then_menu: bool,
    t: u32,
}

impl HighScores {
    /// `entry`: the finished game's score and floor, if it may enter the table.
    pub fn new(ctx: &mut Ctx, entry: Option<(i32, u16)>) -> Self {
        // Each campaign keeps its own table (the original's in `scores`).
        let id = crate::campaign::active_id(ctx);
        let defaults = default_scores(ctx.assets);
        let table = ctx.settings.game.scores_for(&id);
        if table.len() != 7 {
            *table = defaults;
        }
        let mut scores = table.clone();
        let mut editing = None;
        if let Some((score, completed)) = entry
            && let Some(i) = scores.iter().position(|s| s.score <= score)
        {
            scores.insert(i, crate::settings::Score { name: String::new(), score, completed });
            scores.truncate(7);
            editing = Some((i, LineInput { text: String::new(), max: 18 }));
        }
        Self { scores, editing, then_menu: true, t: 0 }
    }

    fn view_only(mut self) -> Self {
        self.then_menu = false;
        self
    }

    fn leave(&self, ctx: &Ctx) -> Transition {
        if self.then_menu { Transition::Reset(main_menu(ctx.assets)) } else { Transition::Pop }
    }
}

impl Screen for HighScores {
    fn name(&self) -> &'static str {
        "high-scores"
    }

    fn tick(&mut self, ctx: &mut Ctx) -> Transition {
        self.t += 1;
        ctx.requests.relative_mouse = Some(false);
        if let Some((i, edit)) = &mut self.editing {
            ctx.requests.text_input = Some(true);
            let done =
                edit.update(ctx.input).is_some() || ctx.input.pad_pressed(pad::SOUTH | pad::START);
            if done {
                let name = if edit.text.trim().is_empty() {
                    "PLAYER".to_string()
                } else {
                    edit.text.clone()
                };
                self.scores[*i].name = name;
                let id = crate::campaign::active_id(ctx);
                *ctx.settings.game.scores_for(&id) = self.scores.clone();
                self.editing = None;
                ctx.requests.text_input = Some(false);
                self.t = 0;
            }
            return Transition::None;
        }
        if (self.t > 10 && any_key(ctx.input)) || self.t > 1000 {
            return self.leave(ctx);
        }
        Transition::None
    }

    fn draw(&mut self, a: &Assets, out: &mut Frame) {
        show_pic(out, a, pic::CITY_BLUE);
        let pal = a.picpal;
        let Some(font) = a.fonts.first() else { return };
        let white = nearest(&pal, [255, 255, 255]);
        let title = b"HIGH SCORES";
        draw_text(out.layer, font, title, 160 - text_width(font, title) / 2, 20, white);
        draw_text(out.layer, font, b"NAME", 24, 43, white);
        draw_text(out.layer, font, b"L", 210, 43, white);
        draw_text(out.layer, font, b"SCORE", 246, 43, white);
        for (i, s) in self.scores.iter().enumerate() {
            let y = 62 + 18 * i as i32;
            // Each row its own colours ('W' − 2i and 'o' − 2i).
            let (c1, c2) = (b'W' - 2 * i as u8, b'o' - 2 * i as u8);
            let editing = self.editing.as_ref().filter(|(r, _)| *r == i);
            if editing.is_some() {
                out.layer.bar(20, y - 2, 270, 16, 0x6F);
                out.layer.bar(21, y - 1, 268, 14, 0x30);
            }
            draw_text(out.layer, font, format!("{}.", i + 1).as_bytes(), 6, y, c1);
            let name = match editing {
                Some((_, e)) => format!("{}_", e.text),
                None => s.name.clone(),
            };
            draw_text(out.layer, font, name.as_bytes(), 24, y, c2);
            draw_text(out.layer, font, s.completed.to_string().as_bytes(), 210, y, c1);
            let score = s.score.to_string();
            let w = text_width(font, score.as_bytes());
            draw_text(out.layer, font, score.as_bytes(), 300 - w, y, c2);
        }
        out.palette = pal;
    }
}

// ---------------------------------------------------------------- victory

/// `VictoryScreen` (2390:2877): pic 7 by FizzleFade over 35 frames, held up
/// to 350 tics (a key ends it), then a 35-step fade out.
#[derive(Default)]
pub struct VictoryPic {
    t: u32,
    fading: Option<u32>,
}

impl Screen for VictoryPic {
    fn name(&self) -> &'static str {
        "victory"
    }

    fn tick(&mut self, ctx: &mut Ctx) -> Transition {
        self.t += 1;
        if let Some(f) = &mut self.fading {
            *f += 1;
            return if *f >= 35 { Transition::Pop } else { Transition::None };
        }
        if self.t >= 70 + 350 || (self.t > 70 && any_key(ctx.input)) {
            self.fading = Some(0);
        }
        Transition::None
    }

    fn draw(&mut self, a: &Assets, out: &mut Frame) {
        out.frame.clear(0);
        out.layer.clear(0);
        out.layer_key = None;
        if let Some(p) = a.pics.get(pic::VICTORY) {
            let shown = (self.t / 2).min(35);
            for y in 0..200 {
                for x in 0..320 {
                    if fizzle(x, y) % 35 < shown {
                        out.layer.pixels[y * 320 + x] = p.pixels[y * 320 + x];
                    }
                }
            }
        }
        out.palette = match self.fading {
            Some(f) => faded(&a.picpal, f as i32, 35, [0, 0, 0]),
            None => a.picpal,
        };
    }
}

// ---------------------------------------------------------------- quit

/// `Quit(NULL)`: pic 5, then the credits (pic 6) by fizzle, then exit.
#[derive(Default)]
pub struct QuitScreen {
    t: u32,
}

impl Screen for QuitScreen {
    fn name(&self) -> &'static str {
        "quit"
    }

    fn tick(&mut self, ctx: &mut Ctx) -> Transition {
        self.t += 1;
        if self.t > 50 + 70 + 50 + 70 + 30 || (self.t > 50 && any_key(ctx.input) && self.t > 170) {
            return Transition::Quit;
        }
        Transition::None
    }

    fn draw(&mut self, a: &Assets, out: &mut Frame) {
        let t = self.t;
        show_pic(out, a, pic::CITY);
        if t > 120
            && let Some(c) = a.pics.get(pic::CREDITS)
        {
            // FizzleFade over 25 frames (2 tics each).
            let shown = ((t - 120) / 2).min(25);
            for y in 0..200 {
                for x in 0..320 {
                    if fizzle(x, y) % 25 < shown {
                        out.layer.pixels[y * 320 + x] = c.pixels[y * 320 + x];
                    }
                }
            }
        }
        out.palette = if t < 50 {
            faded(&a.picpal, 50 - t as i32, 50, [0, 0, 0])
        } else if t > 240 {
            faded(&a.picpal, (t - 240) as i32, 30, [0, 0, 0])
        } else {
            a.picpal
        };
    }
}

// ---------------------------------------------------------------- options

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Opt {
    Display,
    Scale,
    Aspect,
    Fullscreen,
    Smooth,
    IntegerScale,
    Interpolate,
    FrameRate,
    Textures,
    Floors,
    HumanScale,
    XbrzMenus,
    XbrzHud,
    Controls,
    KeyBindings,
    QuickSave,
    AlwaysRun,
    Mouse,
    PadTurn,
    Rumble,
    Master,
    Sfx,
    Music,
    MusicSource,
    CdTrackEnd,
    Channels,
    Effects,
    Sensor,
    SensorAsleep,
    Fixes,
}

const OPTS: [Opt; 30] = [
    Opt::Display,
    Opt::Scale,
    Opt::Aspect,
    Opt::Fullscreen,
    Opt::Smooth,
    Opt::IntegerScale,
    Opt::Interpolate,
    Opt::FrameRate,
    Opt::Textures,
    Opt::Floors,
    Opt::HumanScale,
    Opt::XbrzMenus,
    Opt::XbrzHud,
    Opt::Controls,
    Opt::KeyBindings,
    Opt::QuickSave,
    Opt::AlwaysRun,
    Opt::Mouse,
    Opt::PadTurn,
    Opt::Rumble,
    Opt::Master,
    Opt::Sfx,
    Opt::Music,
    Opt::MusicSource,
    Opt::CdTrackEnd,
    Opt::Channels,
    Opt::Effects,
    Opt::Sensor,
    Opt::SensorAsleep,
    Opt::Fixes,
];

impl Opt {
    /// Options that act only in the Enhanced display (issue #6: in Classic
    /// they are kept but have no effect, so the menu says so).
    fn enhanced_only(self) -> bool {
        matches!(
            self,
            Opt::Scale
                | Opt::Aspect
                | Opt::Interpolate
                | Opt::Textures
                | Opt::Floors
                | Opt::HumanScale
                | Opt::XbrzMenus
                | Opt::XbrzHud
        )
    }

    /// One line on what the option does, under the list.
    fn help(self) -> &'static str {
        match self {
            Opt::Display => "CLASSIC: THE ORIGINAL PICTURE",
            Opt::Smooth => "BLURS THE STRETCHED PICTURE",
            Opt::IntegerScale => "WHOLE-NUMBER SCALING ONLY",
            Opt::Interpolate => "MOVEMENT DRAWN SMOOTHLY",
            Opt::Textures => "XBRZ ROUNDS OFF TEXTURES",
            Opt::Floors => "STEADY FLOORS AND CEILINGS",
            Opt::HumanScale => "SMALLER SOLDIERS AND ALLIES",
            Opt::XbrzMenus => "XBRZ FOR MENUS AND PICTURES",
            Opt::XbrzHud => "XBRZ SMOOTHS THE STATUS BAR",
            Opt::Sensor => "DEAD ENEMIES ON THE MAP",
            Opt::SensorAsleep => "ENEMIES THE MAP MISSES",
            Opt::Fixes => "FIXES FOR ORIGINAL BUGS",
            Opt::QuickSave => "OWN SLOT: SEPARATE QUICKSAVE",
            _ => "",
        }
    }
}

/// The port's settings: Classic or Enhanced display, resolution, aspect,
/// controls and audio. Left/Right change a value; Esc returns.
pub struct Options {
    cur: usize,
    shown: crate::settings::Settings,
}

impl Options {
    pub fn new(audio_first: bool) -> Self {
        let audio = OPTS.iter().position(|&o| o == Opt::Master).unwrap_or(0);
        Self { cur: if audio_first { audio } else { 0 }, shown: Default::default() }
    }

    fn label(o: Opt) -> &'static str {
        match o {
            Opt::Display => "DISPLAY",
            Opt::Scale => "RESOLUTION",
            Opt::Aspect => "ASPECT",
            Opt::Fullscreen => "FULLSCREEN",
            Opt::Smooth => "SMOOTH FILTER",
            Opt::IntegerScale => "INTEGER SCALING",
            Opt::Interpolate => "SMOOTH MOTION",
            Opt::FrameRate => "FRAME RATE",
            Opt::Textures => "TEXTURES",
            Opt::Floors => "FLOORS",
            Opt::HumanScale => "HUMAN SCALE",
            Opt::XbrzMenus => "XBRZ MENUS",
            Opt::XbrzHud => "XBRZ STATUS BAR",
            Opt::Controls => "CONTROL SCHEME",
            Opt::KeyBindings => "KEY BINDINGS",
            Opt::QuickSave => "QUICK SAVE",
            Opt::AlwaysRun => "ALWAYS RUN",
            Opt::Mouse => "MOUSE SPEED",
            Opt::PadTurn => "PAD TURN SPEED",
            Opt::Rumble => "RUMBLE",
            Opt::Master => "MASTER VOLUME",
            Opt::Sfx => "SOUND FX VOLUME",
            Opt::Music => "MUSIC VOLUME",
            Opt::MusicSource => "MUSIC SOURCE",
            Opt::CdTrackEnd => "CD TRACK END",
            Opt::Channels => "SOUND VOICES",
            Opt::Effects => "SOUND EFFECTS",
            Opt::Sensor => "SENSOR: DEAD",
            Opt::SensorAsleep => "SENSOR: ASLEEP",
            Opt::Fixes => "GAMEPLAY FIXES",
        }
    }

    fn value(o: Opt, s: &crate::settings::Settings, cd_audio: bool) -> String {
        let on = |b: bool| if b { "ON".to_string() } else { "OFF".to_string() };
        let pct = |v: f32| format!("{}", (v * 100.0).round() as i32);
        let p = s.video.presentation();
        match o {
            Opt::Display => if p.is_classic() { "CLASSIC" } else { "ENHANCED" }.into(),
            Opt::Scale => format!("{}X  {}", s.video.scale, 200 * s.video.scale),
            Opt::Aspect => s.video.aspect.clone(),
            Opt::Fullscreen => on(s.video.fullscreen),
            Opt::Smooth => on(s.video.smooth),
            Opt::IntegerScale => on(s.video.integer_scale),
            Opt::Interpolate => on(s.video.interpolate),
            Opt::FrameRate => match s.game.frame_tics() {
                1 => "70 FPS".into(),
                2 => "35 FPS".into(),
                t => format!("{} FPS", 70 / t),
            },
            Opt::Textures => match s.video.xbrz {
                n @ 2..=6 => format!("XBRZ {n}X"),
                _ => "SHARP PIXELS".into(),
            },
            Opt::Floors => if s.video.smooth_floors { "SMOOTH" } else { "ORIGINAL" }.into(),
            Opt::HumanScale => if s.video.human_scale == "80" { "80%" } else { "ORIGINAL" }.into(),
            Opt::XbrzMenus => on(s.video.xbrz_menus),
            Opt::XbrzHud => on(s.video.xbrz_hud),
            Opt::Controls => s.input.profile.to_uppercase(),
            Opt::KeyBindings => "CHANGE...".into(),
            Opt::QuickSave => if s.game.quicksave_own { "OWN SLOT" } else { "LAST SLOT" }.into(),
            Opt::AlwaysRun => on(s.input.always_run),
            Opt::Mouse => pct(s.input.mouse_sensitivity),
            Opt::PadTurn => pct(s.input.gamepad_turn_speed),
            Opt::Rumble => on(s.input.rumble),
            Opt::Master => pct(s.audio.master),
            Opt::Sfx => pct(s.audio.sfx),
            Opt::Music => pct(s.audio.music),
            Opt::MusicSource if !cd_audio => "ADLIB (NO CD)".into(),
            Opt::MusicSource => {
                if s.audio.music_source == "adlib" { "ADLIB" } else { "CD AUDIO" }.into()
            }
            Opt::CdTrackEnd => if s.audio.cd_next_track { "NEXT TRACK" } else { "ORIGINAL" }.into(),
            Opt::Channels => {
                if s.audio.channels <= 1 {
                    "1 ORIGINAL".into()
                } else {
                    format!("{} MIXED", s.audio.channels)
                }
            }
            Opt::Effects => match s.audio.effects.as_str() {
                "adlib" => "ADLIB".into(),
                "pc" => "PC SPEAKER".into(),
                _ => "DIGITIZED".into(),
            },
            Opt::Sensor => s.video.sensor_dead.to_uppercase(),
            Opt::SensorAsleep => s.video.sensor_asleep.to_uppercase(),
            Opt::Fixes => {
                let on = obc_sim::fixes::ALL.iter().filter(|f| s.game.fixes.on(f)).count();
                if on == 0 { "ORIGINAL".into() } else { format!("{on} ON") }
            }
        }
    }

    fn change(o: Opt, d: i32, ctx: &mut Ctx) {
        let mut source = false;
        let s = &mut *ctx.settings;
        let step = |v: &mut f32, lo: f32, hi: f32, st: f32| {
            *v = ((*v + st * d as f32) * 20.0).round() / 20.0;
            *v = v.clamp(lo, hi);
        };
        match o {
            Opt::Display => {
                s.video.mode =
                    if s.video.mode == "classic" { "enhanced" } else { "classic" }.into();
            }
            Opt::Scale => s.video.scale = (s.video.scale as i32 + d).clamp(2, 8) as usize,
            Opt::Aspect => {
                let all = [Aspect::Standard, Aspect::Wide16x10, Aspect::Wide16x9, Aspect::Wide21x9];
                let cur = all.iter().position(|a| a.label() == s.video.aspect).unwrap_or(2);
                let n = (cur as i32 + d).rem_euclid(all.len() as i32) as usize;
                s.video.aspect = all[n].label().into();
            }
            Opt::Fullscreen => {
                s.video.fullscreen = !s.video.fullscreen;
                ctx.requests.fullscreen = Some(s.video.fullscreen);
            }
            Opt::Smooth => {
                s.video.smooth = !s.video.smooth;
                ctx.requests.apply_video = true;
            }
            Opt::IntegerScale => {
                s.video.integer_scale = !s.video.integer_scale;
                ctx.requests.apply_video = true;
            }
            Opt::Interpolate => s.video.interpolate = !s.video.interpolate,
            // More frames a second is fewer tics a frame.
            Opt::FrameRate => {
                s.game.frame_tics = (s.game.frame_tics() as i32 - d).clamp(1, 5) as i16;
            }
            Opt::Textures => {
                let all = [0usize, 2, 3, 4, 5, 6];
                let cur = all.iter().position(|&n| n == s.video.xbrz).unwrap_or(0) as i32;
                s.video.xbrz = all[(cur + d).rem_euclid(all.len() as i32) as usize];
            }
            Opt::Floors => s.video.smooth_floors = !s.video.smooth_floors,
            Opt::HumanScale => {
                s.video.human_scale =
                    if s.video.human_scale == "80" { "original" } else { "80" }.into();
            }
            Opt::XbrzMenus => s.video.xbrz_menus = !s.video.xbrz_menus,
            Opt::XbrzHud => s.video.xbrz_hud = !s.video.xbrz_hud,
            Opt::Controls => {
                s.input.profile =
                    if s.input.profile == "modern" { "original" } else { "modern" }.into();
                // A scheme comes with its own default bindings.
                s.input.bindings = crate::bindings::Bindings::defaults(&s.input.profile);
            }
            Opt::KeyBindings | Opt::Fixes => {}
            Opt::QuickSave => s.game.quicksave_own = !s.game.quicksave_own,
            Opt::Sensor => {
                let all = ["original", "dimmed", "grey", "hidden"];
                let cur = all.iter().position(|e| *e == s.video.sensor_dead).unwrap_or(0) as i32;
                s.video.sensor_dead = all[(cur + d).rem_euclid(4) as usize].into();
            }
            Opt::SensorAsleep => {
                s.video.sensor_asleep =
                    if s.video.sensor_asleep == "shown" { "original" } else { "shown" }.into();
            }
            Opt::AlwaysRun => s.input.always_run = !s.input.always_run,
            Opt::Mouse => step(&mut s.input.mouse_sensitivity, 0.25, 4.0, 0.25),
            Opt::PadTurn => step(&mut s.input.gamepad_turn_speed, 0.25, 3.0, 0.25),
            Opt::Rumble => s.input.rumble = !s.input.rumble,
            Opt::Master => step(&mut s.audio.master, 0.0, 1.0, 0.1),
            Opt::Sfx => step(&mut s.audio.sfx, 0.0, 1.0, 0.1),
            Opt::Music => step(&mut s.audio.music, 0.0, 1.0, 0.1),
            Opt::MusicSource => {
                if ctx.assets.has_cd_audio() {
                    s.audio.music_source =
                        if s.audio.music_source == "adlib" { "cd" } else { "adlib" }.into();
                    source = true;
                }
            }
            Opt::CdTrackEnd => s.audio.cd_next_track = !s.audio.cd_next_track,
            Opt::Channels => s.audio.channels = if s.audio.channels <= 1 { 4 } else { 1 },
            Opt::Effects => {
                let all = ["digitized", "adlib", "pc"];
                let cur = all.iter().position(|e| *e == s.audio.effects).unwrap_or(0) as i32;
                s.audio.effects = all[(cur + d).rem_euclid(3) as usize].into();
            }
        }
        let a = &s.audio;
        ctx.audio.send(AudioCommand::SetVolumes(Volumes {
            master: a.master,
            sfx: a.sfx,
            music: a.music,
        }));
        if source {
            crate::cdaudio::source_changed(ctx);
        }
    }
}

impl Screen for Options {
    fn name(&self) -> &'static str {
        "options"
    }

    fn tick(&mut self, ctx: &mut Ctx) -> Transition {
        let input = ctx.input;
        ctx.requests.relative_mouse = Some(false);
        if back(input) {
            return Transition::Pop;
        }
        let pressed_dir = |neg: bool| {
            if neg {
                input.pressed(sc::LEFT) || input.pad_pressed(pad::DPAD_LEFT)
            } else {
                input.pressed(sc::RIGHT)
                    || input.pressed(sc::ENTER)
                    || input.pad_pressed(pad::DPAD_RIGHT | pad::SOUTH)
            }
        };
        if input.pressed(sc::UP) || input.pad_pressed(pad::DPAD_UP) {
            self.cur = (self.cur + OPTS.len() - 1) % OPTS.len();
            play_digi(ctx, MOVE_SOUND);
        }
        if input.pressed(sc::DOWN) || input.pad_pressed(pad::DPAD_DOWN) {
            self.cur = (self.cur + 1) % OPTS.len();
            play_digi(ctx, MOVE_SOUND);
        }
        let d = if pressed_dir(true) {
            -1
        } else if pressed_dir(false) {
            1
        } else {
            0
        };
        if OPTS[self.cur] == Opt::KeyBindings && d != 0 {
            return Transition::Push(Box::new(crate::rebind::Rebind::new()));
        }
        if OPTS[self.cur] == Opt::Fixes && d != 0 {
            return Transition::Push(Box::new(GameplayFixes::default()));
        }
        if d != 0 {
            Self::change(OPTS[self.cur], d, ctx);
        }
        self.shown = ctx.settings.clone();
        Transition::None
    }

    fn draw(&mut self, a: &Assets, out: &mut Frame) {
        out.frame.clear(0);
        out.layer.clear(0);
        out.layer_key = None;
        let pal = a.gamepal;
        let (fg, hi, dim) = (
            nearest(&pal, [255, 255, 255]),
            nearest(&pal, [255, 220, 0]),
            nearest(&pal, [150, 150, 150]),
        );
        out.layer.bar(8, 4, 304, 192, nearest(&pal, [16, 16, 56]));
        let Some(font) = a.fonts.first() else { return };
        draw_text(out.layer, font, b"OPTIONS", 136, 7, hi);
        // Eleven rows fit above the help line; the list scrolls with the cursor.
        const ROWS: usize = 11;
        let first = self.cur.saturating_sub(ROWS - 1).min(OPTS.len() - ROWS);
        if first > 0 {
            draw_text(out.layer, font, b"^", 304, 24, dim);
        }
        if first + ROWS < OPTS.len() {
            draw_text(out.layer, font, b"v", 304, 166, dim);
        }
        // In Classic the Enhanced-only options are greyed out (issue #6).
        let classic = self.shown.video.presentation().is_classic();
        let off = nearest(&pal, [90, 90, 110]);
        for (i, &o) in OPTS.iter().enumerate().skip(first).take(ROWS) {
            let y = 24 + (i - first) as i32 * 14;
            let inert = classic && o.enhanced_only();
            let c = match (i == self.cur, inert) {
                (true, _) => hi,
                (false, true) => off,
                (false, false) => fg,
            };
            draw_text(out.layer, font, Self::label(o).as_bytes(), 20, y, c);
            let v = Self::value(o, &self.shown, a.has_cd_audio());
            let vc = if i == self.cur {
                hi
            } else if inert {
                off
            } else {
                dim
            };
            draw_text(out.layer, font, v.as_bytes(), 180, y, vc);
        }
        let o = OPTS[self.cur];
        let help = if classic && o.enhanced_only() { "ENHANCED DISPLAY ONLY" } else { o.help() };
        if !help.is_empty() {
            let w = text_width(font, help.as_bytes());
            draw_text(out.layer, font, help.as_bytes(), 160 - w / 2, 182, dim);
        }
        out.palette = pal;
    }
}

// ---------------------------------------------------------------- fixes

/// OPTIONS > GAMEPLAY FIXES: the opt-in fixes of original bugs
/// (obc_sim::fixes, ADR-008). They apply to new games; a loaded game keeps
/// the fixes it was played with.
#[derive(Default)]
pub struct GameplayFixes {
    cur: usize,
    shown: obc_sim::fixes::Fixes,
}

impl Screen for GameplayFixes {
    fn name(&self) -> &'static str {
        "gameplay-fixes"
    }

    fn tick(&mut self, ctx: &mut Ctx) -> Transition {
        let input = ctx.input;
        ctx.requests.relative_mouse = Some(false);
        if back(input) {
            return Transition::Pop;
        }
        let all = obc_sim::fixes::ALL;
        if !all.is_empty() {
            if input.pressed(sc::UP) || input.pad_pressed(pad::DPAD_UP) {
                self.cur = (self.cur + all.len() - 1) % all.len();
                play_digi(ctx, MOVE_SOUND);
            }
            if input.pressed(sc::DOWN) || input.pad_pressed(pad::DPAD_DOWN) {
                self.cur = (self.cur + 1) % all.len();
                play_digi(ctx, MOVE_SOUND);
            }
            let toggle = input.pressed(sc::LEFT)
                || input.pressed(sc::RIGHT)
                || input.pressed(sc::ENTER)
                || input.pad_pressed(pad::DPAD_LEFT | pad::DPAD_RIGHT | pad::SOUTH);
            if toggle {
                let f = all[self.cur];
                let fixes = &mut ctx.settings.game.fixes;
                let on = fixes.on(f);
                fixes.set(f, !on);
            }
        }
        self.shown = ctx.settings.game.fixes;
        Transition::None
    }

    fn draw(&mut self, a: &Assets, out: &mut Frame) {
        out.frame.clear(0);
        out.layer.clear(0);
        out.layer_key = None;
        let pal = a.gamepal;
        let (fg, hi, dim) = (
            nearest(&pal, [255, 255, 255]),
            nearest(&pal, [255, 220, 0]),
            nearest(&pal, [150, 150, 150]),
        );
        out.layer.bar(8, 4, 304, 192, nearest(&pal, [16, 16, 56]));
        out.palette = pal;
        let Some(font) = a.fonts.first() else { return };
        let title = b"GAMEPLAY FIXES";
        draw_text(out.layer, font, title, 160 - text_width(font, title) / 2, 7, hi);
        let all = obc_sim::fixes::ALL;
        if all.is_empty() {
            draw_text(out.layer, font, b"NONE YET", 132, 90, dim);
            return;
        }
        // Each fix takes two lines: its name, then its quirk number and
        // state. The selected fix's description is at the bottom (issue #16:
        // everything on one line overflowed the box).
        let FixLayout { line, rows, help_y } = fix_layout(font);
        let first = fix_first_row(self.cur, rows, all.len());
        if first > 0 {
            draw_text(out.layer, font, b"^", 300, FIX_TOP, dim);
        }
        if first + rows < all.len() {
            draw_text(out.layer, font, b"v", 300, FIX_TOP + rows as i32 * 2 * line - line, dim);
        }
        for (i, f) in all.iter().enumerate().skip(first).take(rows) {
            let y = FIX_TOP + (i - first) as i32 * 2 * line;
            let sel = i == self.cur;
            let label = fit(font, f.label, FIX_TEXT_WIDTH);
            draw_text(out.layer, font, label.as_bytes(), 20, y, if sel { hi } else { fg });
            let on = self.shown.on(f);
            let state = fix_state(f, on);
            draw_text(out.layer, font, state.as_bytes(), 32, y + line, if on { hi } else { dim });
        }
        for (k, text) in fix_help(font, all[self.cur]).iter().enumerate() {
            draw_text(out.layer, font, text.as_bytes(), 20, help_y + k as i32 * line, dim);
        }
    }
}

/// Where GAMEPLAY FIXES' list starts.
const FIX_TOP: i32 = 24;

/// GAMEPLAY FIXES' layout in a font: its line height, how many fixes fit
/// between the title and the help lines (two lines each), and where the
/// three help lines start. Issue #30: the number of rows comes from the
/// font's real height, so the list never runs into the help.
struct FixLayout {
    line: i32,
    rows: usize,
    help_y: i32,
}

fn fix_layout(font: &obc_formats::vgagraph::Font) -> FixLayout {
    let line = i32::from(font.height).max(8) + 1;
    let help_y = 196 - 3 * line - 2;
    let rows = ((help_y - FIX_TOP) / (2 * line)).max(1) as usize;
    FixLayout { line, rows, help_y }
}

/// The first fix shown, so that the selected one is on screen.
fn fix_first_row(cur: usize, rows: usize, count: usize) -> usize {
    cur.saturating_sub(rows - 1).min(count.saturating_sub(rows))
}
/// The width text may use inside the box (x 20 to 300).
const FIX_TEXT_WIDTH: i32 = 280;

/// "K-001  FIXED" or "K-001  ORIGINAL".
fn fix_state(f: &obc_sim::fixes::Fix, on: bool) -> String {
    format!("{}  {}", f.id(), if on { "FIXED" } else { "ORIGINAL" })
}

/// The help lines under the list: the fix's description, wrapped to the
/// box by the font's real widths (two lines at most), then when fixes apply.
fn fix_help(font: &obc_formats::vgagraph::Font, f: &obc_sim::fixes::Fix) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in f.about.split_whitespace() {
        match lines.last_mut() {
            Some(l) if text_width(font, format!("{l} {word}").as_bytes()) <= FIX_TEXT_WIDTH => {
                l.push(' ');
                l.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines.truncate(2);
    lines.resize(2, String::new());
    lines.push("APPLIES TO NEW GAMES".into());
    lines
}

// ---------------------------------------------------------------- mods

/// One row of the MODS screen.
struct ModRow {
    /// Empty for the original game.
    id: String,
    title: String,
    detail: Vec<String>,
    /// Why it cannot be played, if it cannot.
    error: Option<String>,
}

/// The MODS screen (docs/MODS_AND_OBCEDIT.md §4.4): the original game and
/// every installed mod; Enter makes one the active campaign. Opened with D
/// from the main menu.
pub struct Mods {
    rows: Vec<ModRow>,
    cur: usize,
    /// The active campaign's id when the list was built.
    active: String,
}

/// Fits `s` into `width` pixels, ending in "..." when it is cut.
fn fit(font: &obc_formats::vgagraph::Font, s: &str, width: i32) -> String {
    if text_width(font, s.as_bytes()) <= width {
        return s.to_owned();
    }
    let mut t = s.to_owned();
    while !t.is_empty() && text_width(font, format!("{t}...").as_bytes()) > width {
        t.pop();
    }
    format!("{t}...")
}

/// Splits `s` into lines of at most `n` characters, on spaces.
fn wrap(s: &str, n: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for w in s.split_whitespace() {
        let last = lines.last_mut().expect("one line");
        if !last.is_empty() && last.len() + 1 + w.len() > n {
            lines.push(w.to_owned());
        } else {
            if !last.is_empty() {
                last.push(' ');
            }
            last.push_str(w);
        }
    }
    lines.retain(|l| !l.is_empty());
    lines
}

impl Mods {
    pub fn new(ctx: &Ctx) -> Self {
        let release = ctx.assets.release.release.id;
        let mut rows = vec![ModRow {
            id: String::new(),
            title: "ORIGINAL GAME".into(),
            detail: vec!["OPERATION BODY COUNT, 40 FLOORS".into()],
            error: None,
        }];
        for (path, r) in crate::campaign::installed(ctx.save_dir) {
            let file =
                path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            rows.push(match r {
                Ok((m, problems)) => {
                    let i = &m.manifest.info;
                    let mut detail = vec![format!(
                        "{}{}  {} FLOORS",
                        if i.author.is_empty() {
                            String::new()
                        } else {
                            format!("BY {}  ", i.author)
                        },
                        if i.version.is_empty() {
                            String::new()
                        } else {
                            format!("V{}", i.version)
                        },
                        m.manifest.levels.len()
                    )];
                    // Format 2: what else the mod brings.
                    let a = &m.package.assets;
                    let mut extras = Vec::new();
                    if !m.manifest.arenas.is_empty() {
                        extras.push(format!("{} ARENAS", m.manifest.arenas.len()));
                    }
                    if !a.walls.is_empty() || !a.sprites.is_empty() {
                        extras.push("NEW ART".to_owned());
                    }
                    if !a.sounds.is_empty() {
                        extras.push("SOUNDS".to_owned());
                    }
                    if !a.music.is_empty() {
                        extras.push("MUSIC".to_owned());
                    }
                    if !extras.is_empty() {
                        detail.push(extras.join("  "));
                    }
                    detail.extend(wrap(&i.description, 34).into_iter().take(3));
                    ModRow {
                        id: i.id.clone(),
                        title: i.title.clone(),
                        detail,
                        error: crate::campaign::playable(&m, &problems, release).err(),
                    }
                }
                Err(e) => {
                    ModRow { id: String::new(), title: file, detail: Vec::new(), error: Some(e) }
                }
            });
        }
        let active = crate::campaign::active_id(ctx);
        let cur = rows.iter().position(|r| r.id == active && r.error.is_none()).unwrap_or(0);
        Self { rows, cur, active }
    }

    /// Whether row `i` can be chosen.
    fn choosable(&self, i: usize) -> bool {
        let r = &self.rows[i];
        r.error.is_none() && (i == 0 || !r.id.is_empty())
    }
}

impl Screen for Mods {
    fn name(&self) -> &'static str {
        "mods"
    }

    fn tick(&mut self, ctx: &mut Ctx) -> Transition {
        let input = ctx.input;
        ctx.requests.relative_mouse = Some(false);
        if back(input) {
            return Transition::Pop;
        }
        let n = self.rows.len();
        if input.pressed(sc::UP) || input.pad_pressed(pad::DPAD_UP) {
            self.cur = (self.cur + n - 1) % n;
            play_digi(ctx, MOVE_SOUND);
        }
        if input.pressed(sc::DOWN) || input.pad_pressed(pad::DPAD_DOWN) {
            self.cur = (self.cur + 1) % n;
            play_digi(ctx, MOVE_SOUND);
        }
        if select(input) && self.choosable(self.cur) {
            ctx.settings.game.active_mod = self.rows[self.cur].id.clone();
            ctx.settings.game.mod_path = None;
            return Transition::Pop;
        }
        Transition::None
    }

    fn draw(&mut self, a: &Assets, out: &mut Frame) {
        out.frame.clear(0);
        out.layer.clear(0);
        out.layer_key = None;
        let pal = a.gamepal;
        let (fg, hi, dim, red) = (
            nearest(&pal, [255, 255, 255]),
            nearest(&pal, [255, 220, 0]),
            nearest(&pal, [150, 150, 150]),
            nearest(&pal, [255, 60, 60]),
        );
        out.layer.bar(8, 4, 304, 192, nearest(&pal, [16, 16, 56]));
        out.palette = pal;
        let Some(font) = a.fonts.first() else { return };
        draw_text(out.layer, font, b"MODS", 142, 7, hi);
        const ROWS: usize = 6;
        let first = self.cur.saturating_sub(ROWS - 1);
        for (i, row) in self.rows.iter().enumerate().skip(first).take(ROWS) {
            let y = 24 + (i - first) as i32 * 13;
            let c = match (i == self.cur, row.error.is_some()) {
                (true, _) => hi,
                (false, true) => dim,
                (false, false) => fg,
            };
            if row.id == self.active && self.choosable(i) {
                draw_text(out.layer, font, b">", 14, y, hi);
            }
            let title = fit(font, &row.title.to_ascii_uppercase(), 270);
            draw_text(out.layer, font, title.as_bytes(), 26, y, c);
        }
        if first + ROWS < self.rows.len() {
            draw_text(out.layer, font, b"v", 300, 24 + 5 * 13, dim);
        }
        let row = &self.rows[self.cur];
        let mut y = 108;
        for line in &row.detail {
            draw_text(
                out.layer,
                font,
                fit(font, &line.to_ascii_uppercase(), 288).as_bytes(),
                16,
                y,
                dim,
            );
            y += 12;
        }
        if let Some(e) = &row.error {
            for line in wrap(e, 34).iter().take(2) {
                draw_text(
                    out.layer,
                    font,
                    fit(font, &line.to_ascii_uppercase(), 288).as_bytes(),
                    16,
                    y,
                    red,
                );
                y += 12;
            }
        }
        draw_text(out.layer, font, b"ENTER  PLAY THIS    ESC  BACK", 16, 182, fg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Issue #6: the xBRZ options act only in Enhanced, and the menu says so.
    #[test]
    fn enhanced_only_options_are_marked() {
        for o in
            [Opt::Textures, Opt::XbrzMenus, Opt::XbrzHud, Opt::Floors, Opt::Scale, Opt::HumanScale]
        {
            assert!(o.enhanced_only(), "{o:?}");
        }
        for o in
            [Opt::Smooth, Opt::Display, Opt::Sensor, Opt::SensorAsleep, Opt::Fixes, Opt::Fullscreen]
        {
            assert!(!o.enhanced_only(), "{o:?}");
        }
        let mut s = crate::settings::Settings::default();
        s.video.xbrz = 0;
        assert_eq!(Options::value(Opt::Textures, &s, false), "SHARP PIXELS");
        // Classic really switches xBRZ off: what the greying-out reports.
        s.video.xbrz = 4;
        s.video.mode = "classic".into();
        assert_eq!((s.video.texture_scale(), s.video.layer_xbrz(false)), (1, false));
    }

    /// Every label, value and help line can be drawn in the game's font and
    /// fits the OPTIONS box.
    /// Issue #16: everything on GAMEPLAY FIXES fits its box in the game's
    /// font, and drawing it leaves nothing outside the box.
    #[test]
    fn gameplay_fixes_text_fits_the_box() {
        let Some(dir) = obc_testdata::data_dir() else {
            eprintln!("SKIPPED: original game data not found (set OBC_DATA_DIR)");
            return;
        };
        let a = Assets::load(obc_formats::DataDir::open(dir).unwrap()).unwrap();
        let font = &a.fonts[0];
        let fits = |t: &str, max: i32| {
            for b in t.bytes() {
                assert!(
                    b == b' ' || font.widths[usize::from(b)] > 0,
                    "no glyph {:?} in {t:?}",
                    b as char
                );
            }
            assert!(text_width(font, t.as_bytes()) <= max, "{t:?} is wider than {max}");
        };
        assert!(!obc_sim::fixes::ALL.is_empty());
        for f in obc_sim::fixes::ALL {
            fits(f.label, FIX_TEXT_WIDTH);
            fits(&fix_state(f, true), FIX_TEXT_WIDTH - 12);
            fits(&fix_state(f, false), FIX_TEXT_WIDTH - 12);
            let help = fix_help(font, f);
            for l in &help {
                fits(l, FIX_TEXT_WIDTH);
            }
            let shown = help[..2].join(" ");
            assert_eq!(
                shown.split_whitespace().collect::<Vec<_>>(),
                f.about.split_whitespace().collect::<Vec<_>>(),
                "{}: the description is cut",
                f.id()
            );
        }
        // Drawn: no pixel outside the box (x 8-311, y 4-195), with each fix
        // selected and both states.
        for cur in 0..obc_sim::fixes::ALL.len() {
            for on in [false, true] {
                let mut screen = GameplayFixes {
                    cur,
                    shown: obc_sim::fixes::Fixes(if on { u64::MAX } else { 0 }),
                };
                let mut frame = Framebuffer::new(320, 200);
                let mut layer = Framebuffer::new(320, 200);
                let mut out = Frame {
                    presentation: crate::present::Presentation::CLASSIC,
                    frame: &mut frame,
                    layer: &mut layer,
                    layer_key: None,
                    layer_hud: false,
                    palette: a.gamepal,
                    scroll: 0,
                    alpha: 0.0,
                    smooth_floors: false,
                };
                screen.draw(&a, &mut out);
                // Issue #30: the list stays above the help lines. Clear the
                // help lines' band and redraw nothing else: whatever is left
                // between the list's last row and the help belongs to the list.
                let FixLayout { line, rows, help_y } = fix_layout(font);
                let shown = rows.min(obc_sim::fixes::ALL.len()) as i32;
                assert!(
                    FIX_TOP + shown * 2 * line <= help_y,
                    "{shown} rows of {line} reach the help at {help_y}"
                );
                for y in 0..200 {
                    for x in 0..320 {
                        let inside = (8..312).contains(&x) && (4..196).contains(&y);
                        assert!(
                            inside || layer.get(x, y) == 0,
                            "pixel drawn outside the box at ({x}, {y})"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn options_text_fits_the_game_font() {
        let Some(dir) = obc_testdata::data_dir() else {
            eprintln!("SKIPPED: original game data not found (set OBC_DATA_DIR)");
            return;
        };
        let a = Assets::load(obc_formats::DataDir::open(dir).unwrap()).unwrap();
        let font = &a.fonts[0];
        let s = crate::settings::Settings::default();
        let mut classic = s.clone();
        classic.video.mode = "classic".into();
        for o in OPTS {
            let help = o.help();
            for (text, max) in [
                (Options::label(o).to_owned(), 158),
                (Options::value(o, &s, true), 124),
                (Options::value(o, &classic, false), 124),
                (help.to_owned(), 288),
                ("ENHANCED DISPLAY ONLY".to_owned(), 288),
            ] {
                for b in text.bytes() {
                    assert!(
                        b == b' ' || font.widths[usize::from(b)] > 0,
                        "{o:?}: no glyph {:?}",
                        b as char
                    );
                }
                assert!(text_width(font, text.as_bytes()) <= max, "{o:?}: {text:?} too wide");
            }
        }
        for v in ["DIMMED", "GREY", "HIDDEN", "ORIGINAL", "SHOWN"] {
            assert!(text_width(font, v.as_bytes()) <= 124);
        }
    }
}
