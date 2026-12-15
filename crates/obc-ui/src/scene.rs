//! Builds renderer input from the simulation (`World` → `Scene`).

use obc_render::view3d::{DoorView, FloorParams, SpriteRef, WeaponView};
use obc_sim::data::LevelTables;
use obc_sim::world::{World, class, dir};

/// Actor positions at the previous frame boundary, by object id.
pub type PrevPositions = [Option<(i32, i32)>];

/// Per-frame buffers the scene borrows.
#[derive(Default)]
pub struct SceneBuffers {
    pub doors: Vec<DoorView>,
    pub sprites: Vec<SpriteRef>,
    /// Enhanced HUMAN SCALE (issue #29): the drawn size, in percent, of
    /// allies, soldiers and black suits; 0 or 100 is the original's.
    pub human_scale: u8,
}

impl SceneBuffers {
    /// Fills doors and sprites from the world. Statics come first, then actors
    /// in list order after the player (the original's `vislist` order).
    /// `lerp`: previous actor positions by object id and the blend factor, to
    /// interpolate moving actors (Enhanced).
    pub fn fill(&mut self, w: &World, lerp: Option<(&PrevPositions, f32)>) {
        self.doors.clear();
        self.doors.extend(w.doors.iter().map(|d| DoorView { position: d.position, page: d.kind }));
        self.sprites.clear();
        for s in &w.statics {
            if s.shape == -1 {
                continue;
            }
            self.sprites.push(SpriteRef {
                x: (i32::from(s.tilex) << 16) + 0x8000,
                y: (i32::from(s.tiley) << 16) + 0x8000,
                tile_x: s.tilex,
                tile_y: s.tiley,
                shape: s.shape as u16,
                is_static: true,
                rotate: 0,
                facing: 0,
                scale: 100,
            });
        }
        let mut cur = w.plr().next;
        while let Some(id) = cur {
            let o = w.obj(id);
            cur = o.next;
            let Some(st) = w.data.state(o.state) else { continue };
            if st.shape == 0 {
                continue;
            }
            let shape = if st.shape == -1 { o.temp1 } else { st.shape };
            let (mut x, mut y) = (o.x, o.y);
            if let Some((prev, t)) = lerp
                && let Some(Some((px, py))) = prev.get(id as usize).copied()
                && (o.x - px).abs() <= 0x10000
                && (o.y - py).abs() <= 0x10000
            {
                x = px + ((o.x - px) as f32 * t) as i32;
                y = py + ((o.y - py) as f32 * t) as i32;
            }
            let facing = if o.obclass == class::GRENADE {
                i32::from(o.angle)
            } else {
                dir::DIRANGLE[usize::from(o.dir.min(8))]
            };
            self.sprites.push(SpriteRef {
                x,
                y,
                tile_x: o.tilex as u8,
                tile_y: o.tiley as u8,
                shape: shape as u16,
                is_static: false,
                rotate: st.rotate as u8,
                facing,
                scale: if is_human(o.obclass) { self.human_scale } else { 100 },
            });
        }
    }
}

/// The classes HUMAN SCALE shrinks (issue #29): allies, the soldier
/// ("Terrorist 1") with his disguised variants on a stool, crouching, on a
/// toilet and playing dead, and the black suit ("Terrorist 2"). Their
/// corpses keep their class, so they shrink too. Bosses and sub-bosses,
/// rats, the saucer, the swamp creature and effects keep their size.
pub fn is_human(obclass: u16) -> bool {
    matches!(
        obclass,
        class::ALLY
            | class::SOLDIER
            | class::STOOL
            | class::CROUCH
            | class::TOILET
            | class::PRONE
            | class::BLACK_SUIT
    )
}

/// The percentage HUMAN SCALE draws at, from its setting ("original" or "80").
pub fn human_scale_percent(setting: &str) -> u8 {
    match setting {
        "80" => 80,
        _ => 100,
    }
}

/// Floor/ceiling parameters for a level (docs/re/RENDERER.md §3.1).
pub fn floor_params(levels: &LevelTables, w: &World, mode: u8) -> FloorParams {
    let m = LevelTables::index(w.level.colors);
    let r = usize::from(levels.rindex.get(m).copied().unwrap_or(0)).min(levels.ramps.len() - 1);
    let f = usize::from(levels.findex.get(m).copied().unwrap_or(0)).min(levels.ramps.len() - 1);
    FloorParams {
        mode,
        cc: levels.rclr.get(m).copied().unwrap_or(0),
        fc: levels.fclr.get(m).copied().unwrap_or(0),
        rc: levels.ramps[r].1,
        rlim: levels.ramps[r].0,
        rf: levels.ramps[f].0,
        fl: levels.ramps[f].1,
        quad: if w.level.sewer { 0x8400 } else { 0x7600 },
        sets: w.floor_sets,
    }
}

/// Hand-weapon sprites per weapon: left and right halves (DS:0x0D2A, DS:0x0D34).
const WEAPON_LEFT: [u16; 5] = [544, 552, 560, 568, 576];
const WEAPON_RIGHT: [u16; 5] = [584, 592, 600, 608, 616];
/// `bobx[]` (DS:0x31DC) and `bobframe[]` (DS:0x31FC).
const BOBX: [i32; 16] = [0, 1, 2, 3, 4, 3, 2, 1, 0, -1, -2, -3, -4, -3, -2, -1];
const BOBFRAME: [u16; 16] = [7, 7, 6, 5, 4, 5, 6, 7, 7, 7, 6, 5, 4, 5, 6, 7];

/// The weapon to draw (`DrawPlayerWeapon` 1b4a:1013), bobbing by *walkcount*.
pub fn weapon_view(w: &World) -> Option<WeaponView> {
    let g = &w.gamestate;
    if !(0..5).contains(&g.weapon) {
        return None;
    }
    let b = (w.ply.walkcount & 15) as usize;
    let idle = !w.buttonheld[0] && g.attackframe == 0;
    let frame = if idle { BOBFRAME[b] } else { g.weaponframe.max(0) as u16 };
    let i = g.weapon as usize;
    Some(WeaponView { left: WEAPON_LEFT[i] + frame, right: WEAPON_RIGHT[i] + frame, bob: BOBX[b] })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Issue #29: allies, soldiers (with their disguises) and black suits
    /// shrink; bosses, sub-bosses, rats, the saucer, the swamp creature and
    /// effects do not.
    #[test]
    fn human_scale_covers_allies_and_terrorists_only() {
        for c in [
            class::ALLY,
            class::SOLDIER,
            class::STOOL,
            class::CROUCH,
            class::TOILET,
            class::PRONE,
            class::BLACK_SUIT,
        ] {
            assert!(is_human(c), "class {c}");
        }
        for c in [
            class::PLAYER,
            class::RAT,
            class::GIANT_RAT,
            class::SAUCER,
            class::BOSS,
            class::GUNNER,
            class::RED_VEST,
            class::RED_GIANT,
            class::FAT_MAN,
            class::MANHOLE,
            class::SWAMP,
            class::FLAME,
            class::GRENADE,
            class::FIRE,
            class::EXPLOSION,
        ] {
            assert!(!is_human(c), "class {c}");
        }
        assert_eq!((human_scale_percent("80"), human_scale_percent("original")), (80, 100));
    }
}
