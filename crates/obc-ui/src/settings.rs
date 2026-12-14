//! User settings persisted in `obcr.toml` (DESIGN §7.7).

use serde::{Deserialize, Serialize};

use crate::present::{Aspect, Presentation};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub video: VideoSettings,
    pub audio: AudioSettings,
    pub input: InputSettings,
    pub game: GameSettings,
    pub net: NetSettings,
    pub data_dir: Option<String>,
}

/// Network game settings (the original kept none; docs/re/NETCOMMS.md).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetSettings {
    /// UDP port: the original's IPX socket number (default 0x4003).
    pub port: u16,
    /// The address last joined (play over the Internet), if any.
    pub join: String,
    /// Character or team last chosen (0–2).
    pub choice: i16,
    /// Simulated outgoing packet loss in percent (testing; not in a menu).
    #[serde(skip)]
    pub loss_percent: u8,
}

impl Default for NetSettings {
    fn default() -> Self {
        Self { port: obc_net::DEFAULT_PORT, join: String::new(), choice: 0, loss_percent: 0 }
    }
}

/// Options the original kept in `CONFIG.DAT` (GAMEFLOW §10).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameSettings {
    /// GAME TYPE: 0–2 difficulty 1–3, 3 Random, 4 Network, 5 Network
    /// Teams, 6 Modem (direct connection).
    pub gametype: i16,
    /// VIEW SIZE: 12, 14, 16, 18 or 20.
    pub viewsize: u16,
    /// Textured floors and ceilings (`floormode`, F5 off / F6 on; CONFIG.DAT 0x11A).
    pub floor_textures: bool,
    /// The `nsr250` parameter: Alt+LShift+B enables bogus mode in game.
    #[serde(skip)]
    pub nsr250: bool,
    /// `quicksaveslot` (DS:0x420): the slot last saved from the menu, for F9.
    pub quicksave_slot: Option<u8>,
    /// OPTIONS > QUICK SAVE (issue #23, OBCR's): `false` LAST SLOT, the
    /// original's F9 into `quicksave_slot`; `true` OWN SLOT, F9 into a
    /// separate quicksave file that the ten slots never share. QUICK LOAD
    /// loads whichever F9 writes.
    pub quicksave_own: bool,
    /// The high-score table (the original keeps it in `CONFIG.DAT`); empty
    /// means the defaults from `COUNT.EXE`.
    pub scores: Vec<Score>,
    /// The mod chosen in the MODS screen (its id); empty for the original game.
    pub active_mod: String,
    /// Each mod's own high-score table, by mod id.
    pub mod_scores: std::collections::BTreeMap<String, Vec<Score>>,
    /// `--mod PATH`: a mod for this run only (not saved).
    #[serde(skip)]
    pub mod_path: Option<std::path::PathBuf>,
    /// OPTIONS > GAMEPLAY FIXES: the opt-in fixes of original bugs a new
    /// game starts with (obc_sim::fixes; a loaded game keeps its own).
    pub fixes: obc_sim::fixes::Fixes,
    /// FRAME RATE: 70 Hz tics per original frame, 1-5 (70, 35, 23, 17 or
    /// 14 frames a second; default 2). The original measured `tics` per
    /// frame, so its hand bob, knock-back and per-frame movement cap ran at
    /// the speed of the machine (issue #13, docs/re/PLAYER.md §3.11a).
    pub frame_tics: i16,
}

impl GameSettings {
    /// FRAME RATE, clamped to the values offered (1-5 tics a frame).
    pub fn frame_tics(&self) -> i16 {
        self.frame_tics.clamp(1, 5)
    }

    /// The high-score table of campaign `id` (empty: the original game).
    pub fn scores_for(&mut self, id: &str) -> &mut Vec<Score> {
        if id.is_empty() {
            &mut self.scores
        } else {
            self.mod_scores.entry(id.to_owned()).or_default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Score {
    pub name: String,
    pub score: i32,
    /// Floor reached (1-based).
    pub completed: u16,
}

impl Default for GameSettings {
    fn default() -> Self {
        Self {
            gametype: 1,
            viewsize: 18,
            floor_textures: true,
            nsr250: false,
            quicksave_slot: None,
            quicksave_own: false,
            scores: Vec::new(),
            active_mod: String::new(),
            mod_scores: Default::default(),
            mod_path: None,
            fixes: obc_sim::fixes::Fixes::ORIGINAL,
            frame_tics: 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoSettings {
    /// "classic" or "enhanced".
    pub mode: String,
    /// Enhanced resolution multiple (2..=8).
    pub scale: usize,
    /// "4:3", "16:10", "16:9", "21:9".
    pub aspect: String,
    pub fullscreen: bool,
    pub vsync: bool,
    pub smooth: bool,
    pub integer_scale: bool,
    /// Enhanced: interpolate the view and actors between 35 Hz game frames.
    pub interpolate: bool,
    /// Enhanced: xBRZ factor for walls, floors, sprites and the weapon
    /// (2–6), or 0 for the original texels (ADR-020).
    pub xbrz: usize,
    /// Enhanced: xBRZ for the 2D screens: menus, title and intro pictures,
    /// animated sequences, help and score pages.
    pub xbrz_menus: bool,
    /// Enhanced: xBRZ for the in-game status bar and overlays (small text
    /// suffers, so off by default).
    pub xbrz_hud: bool,
    /// Enhanced: perspective-correct floors and ceilings without the
    /// original's grout lines and per-tile shading (ADR-019).
    pub smooth_floors: bool,
    /// How the heat sensor map shows dead enemies (issue #8): "original"
    /// (the same dot as the living), "dimmed", "grey" or "hidden". Drawing
    /// only; Classic and Enhanced alike.
    pub sensor_dead: String,
    /// Which enemies the heat sensor map shows (issue #20): "original" (only
    /// those that ran this frame, so dormant enemies in an area the player
    /// stepped out of vanish, quirk K-006) or "shown" (every enemy in the
    /// map's window). Drawing only; Classic and Enhanced alike.
    pub sensor_asleep: String,
    /// HUMAN SCALE (issue #29), Enhanced only: "original" or "80" (allies,
    /// soldiers and black suits drawn at 80%, standing on the floor).
    /// Drawing only.
    pub human_scale: String,
    pub window_width: u32,
    pub window_height: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    pub master: f32,
    pub sfx: f32,
    pub music: f32,
    /// Digitized voices: 1 as the original (one Sound Blaster voice with
    /// priorities), up to 4 mixed.
    pub channels: usize,
    /// Effects device: "digitized" (Sound Blaster), "adlib" or "pc" (speaker).
    pub effects: String,
    /// Music: "cd" (the CD release's audio tracks, when ripped) or "adlib".
    pub music_source: String,
    /// Enhanced: when a CD track ends, play the next one (the original
    /// waits for the next floor and plays the same track again).
    pub cd_next_track: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InputSettings {
    /// "modern" (WASD + mouse) or "original" (arrows).
    pub profile: String,
    pub mouse_sensitivity: f32,
    pub invert_mouse: bool,
    pub always_run: bool,
    pub gamepad_deadzone: f32,
    pub gamepad_turn_speed: f32,
    pub rumble: bool,
    /// Keyboard, mouse and gamepad bindings (issue #2); missing actions take
    /// the control scheme's defaults when loaded (an empty default here, so
    /// an old file gets its own scheme's bindings, not the modern ones).
    #[serde(default)]
    pub bindings: crate::bindings::Bindings,
}

impl Default for VideoSettings {
    fn default() -> Self {
        Self {
            mode: "enhanced".into(),
            scale: 4,
            aspect: "16:9".into(),
            fullscreen: false,
            vsync: true,
            smooth: false,
            integer_scale: false,
            interpolate: true,
            xbrz: 4,
            xbrz_menus: true,
            xbrz_hud: false,
            smooth_floors: true,
            sensor_dead: "original".into(),
            sensor_asleep: "original".into(),
            human_scale: "original".into(),
            window_width: 1280,
            window_height: 720,
        }
    }
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            master: 0.8,
            sfx: 1.0,
            music: 0.7,
            channels: 4,
            effects: "digitized".into(),
            music_source: "cd".into(),
            cd_next_track: true,
        }
    }
}

impl Default for InputSettings {
    fn default() -> Self {
        Self {
            profile: "modern".into(),
            mouse_sensitivity: 1.0,
            invert_mouse: false,
            always_run: false,
            gamepad_deadzone: 0.2,
            gamepad_turn_speed: 1.0,
            rumble: true,
            bindings: crate::bindings::Bindings::defaults("modern"),
        }
    }
}

impl VideoSettings {
    pub fn presentation(&self) -> Presentation {
        if self.mode == "classic" {
            return Presentation::CLASSIC;
        }
        let aspect = match self.aspect.as_str() {
            "4:3" => Aspect::Standard,
            "16:10" => Aspect::Wide16x10,
            "21:9" => Aspect::Wide21x9,
            _ => Aspect::Wide16x9,
        };
        Presentation { scale: self.scale.clamp(1, 8), aspect }
    }

    /// The xBRZ factor in effect for the 3D view: 1 (none) in Classic.
    pub fn texture_scale(&self) -> usize {
        if self.mode == "classic" || self.xbrz < 2 { 1 } else { self.xbrz.min(6) }
    }

    /// Whether a screen's 2D layer is upscaled with xBRZ: `hud` for the
    /// in-game status bar and overlays, otherwise menus, pictures and
    /// sequences.
    pub fn layer_xbrz(&self, hud: bool) -> bool {
        self.mode != "classic" && if hud { self.xbrz_hud } else { self.xbrz_menus }
    }

    /// Whether floors and ceilings use the smooth renderer.
    pub fn smooth_floors(&self) -> bool {
        self.mode != "classic" && self.smooth_floors
    }

    pub fn set_presentation(&mut self, p: Presentation) {
        if p.is_classic() {
            self.mode = "classic".into();
        } else {
            self.mode = "enhanced".into();
            self.scale = p.scale;
            self.aspect = p.aspect.label().into();
        }
    }
}

impl Settings {
    pub fn load(path: &std::path::Path) -> Self {
        let mut s: Self = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default();
        let scheme = s.input.profile.clone();
        s.input.bindings.complete(&scheme);
        s
    }

    pub fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(path, text)
    }
}
