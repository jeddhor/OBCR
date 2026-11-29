# GitHub issues #18–#23 — plan and findings

**Milestone M21.** Status: implemented 2026-11-28 on `m21/issues`, including the owner's decisions (§3).

Six issues were reported against 1.0.0-beta.6. The owner's instruction: fix the bugs, but ask before implementing anything that is not a bug. As in [ISSUES_M19.md](ISSUES_M19.md), each report is classified first (DESIGN §4.3):

- **OBCR bug**: OBCR differs from the original. Fixed.
- **The original's own behaviour**: recorded as a quirk; any change waits for the owner.
- **Question or feature request**: answered, or waits for the owner.

## 1. Plan

| # | Report | Classification before investigating | Approach |
|---|---|---|---|
| 18 | What do the light switches do in gameplay? | Question | Find every reader of the lighting mode and the generators-off flag in `COUNT.EXE`; answer. |
| 19 | Sewer creatures move fast while emerged | Bug suspected | Compare the swamp creature's states and speeds with the original; fix if OBCR differs, else record a quirk. |
| 20 | Live sensor dots vanish on ceiling-lamp cells | Bug suspected | Compare the sensor map's drawing with the original; fix if OBCR differs, else record a quirk. |
| 21 | Flame-killed enemies stay red on the sensor | Bug in OBCR's SENSOR: DEAD option (M19) | Find why they are not counted dead; fix. |
| 22 | With K-004 on, flames (and grenades) still stop at open door walls | Bug in OBCR's fix K-004, which promises that shots pass | Extend the fix to projectiles. |
| 23 | A quicksave in its own slot | Feature request | Ask the owner. |

## 2. Findings

| # | Finding | Confidence | Result |
|---|---|---|---|
| 18 | The lighting mode (DS:0x8F0C) is read only to restore it around menus (`1618:061a`, `1942:04ea`). The generators-off flag (DS:0x3268) is read only by `A_DebugSparkle` (`2390:1274`), which acts only with the floppy release's Alt+T debug key (`30d6:05c4`). Enemy sight and hearing read neither. Turning the lights off only darkens the palette. | CONFIRMED | Answer; GAMEFLOW.md §3; Q-018 answered for generators |
| 19 | When it dives (`T_SwampChase`, 2390:1b31) the swamp creature's speed becomes 0x600; `FirstSighting` (1e43:1fb0–1fe7) triples it on the next sighting, a heard gunshot included. Above water it moves at that speed (0x1200, 12× its starting 0x100) until an attack resets it. OBCR matches every step | CONFIRMED | **The original's behaviour**: quirk K-007, preserved; a test pins it |
| 20 | `Thrust` (208c:0dc7) disconnects the area the player leaves when stepping onto a cell of another area. The lamp cells are a different floor code (another area) from the corridor. Dormant enemies in the area left behind return from `DoActor` (1942:10f5) before the sensor's position write, so they have no dot; corpses keep running and keep theirs. OBCR matches | CONFIRMED by reading | **The original's behaviour**: quirk K-006, preserved |
| 21 | `Ignite` (30d6:0089) kills with `KillActor` and never lowers hit points. The SENSOR: DEAD option judged death by hit points ≤ 0 | CONFIRMED | **OBCR bug**, fixed: an unshootable enemy marked `FL_NONMARK` (set by `KillActor` on every corpse) counts as dead. Test `enemies_killed_by_fire_count_as_dead` |
| 22 | `ProjectileTryMove` (2390:0006) fails on any non-zero `tilemap` byte; an opened door-look wall keeps its open frame there (only its `actorat` is cleared, so only the player passes). Every projectile moves through it | CONFIRMED | **Bug in K-004**, fixed: with the fix on, the player's and the enemies' projectiles pass an opened animated wall, as shots and sight do. Test `projectiles_pass_an_open_door_wall_only_when_fixed` |
| 23 | OBC's F9 saves to the slot last saved from the menu; there is no quickload | — | Waits for the owner |

## 3. The owner's decisions and what was built

| # | Decision | Built |
|---|---|---|
| 19 | Opt-in fix | **K-007 SLOW SWAMP CREATURES**: with it on, the sighting after a dive gives the creature its first-sighting speed (0x300 = 0x100 × 3), not 0x1200. No random number is added or removed. The cap is 0x300 rather than the starting 0x100, because the original already gives 0x300 on the first sighting before any dive. Test `the_swamp_creature_stays_slow_after_resurfacing_with_k007` |
| 20 | Display-only option | **SENSOR: ASLEEP** (ORIGINAL / SHOWN): SHOWN draws every non-ally actor in the map window from its current tile, not just those processed that frame. Drawing only. Test `the_asleep_option_shows_enemies_that_did_not_run` (with the reporter's save) |
| 23 | Separate slot and quickload | **QUICK SAVE** (LAST SLOT, the original and the default / OWN SLOT: `quicksave.obcr` in the campaign's save folder, listed in LOAD GAME). **QUICK LOAD** (F7, rebindable) loads what F9 writes, through the menu's load path. Tests in `game_flow.rs` |
