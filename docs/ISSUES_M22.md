# GitHub issues #24–#31 — plan and findings

**Milestone M22.** Status: implemented 2026-12-14 on `m22/issues`, including the owner's decisions.

Eight issues were reported against 1.0.0-beta.7. As before (ISSUES_M21.md), each was classified first. OBCR bugs were fixed. The original's own behaviour, questions and feature requests went to the owner before anything was implemented.

## Findings

| # | Report | Finding | Confidence | Result |
|---|---|---|---|---|
| 24 | How to activate the cheats | OBCR's cheats match the original's: `obcr --nsr250`, then Alt+Left Shift+B for BOGUS MODE, then Alt+letter with Left Shift **released** (GAMEFLOW §11.1). The diagnostics parameter is not ported; the CD release has no Alt+B. | CONFIRMED | Answer; the game guide now says to release Left Shift |
| 25 | The player gets stuck when closing a door | `CloseDoor` (2281:0528), `OperateDoor` (2281:07f3) and `DoorClosing` (2281:0a95) refuse and reopen exactly as Wolf3D does, and OBCR matches. A sweep of about 2,100 positions found no trap. But OBC's doors move at `tics << 11` (2281:0a14, 2281:0b12), twice Wolf3D's `<< 10` that OBCR used, so a closing door stayed in its blocking state twice as long | CONFIRMED | **OBCR bug** (door speed), fixed. Tests `doors_open_and_close_at_the_originals_speed`, `closing_a_door_never_traps_the_player` |
| 26 | A push wall that should move further | Floor 14's push wall at (59,7) slides its two cells into the mouth of an alcove holding a heat sensor and seals it. The original's two-cell rule, and a map oversight. The CD release's grenades open an unpushed push wall, which leaves the alcove free | CONFIRMED | The original's; documented (LEVEL_CODES §4.7); answer |
| 27 | A see-through block behind another vanishes | Pass C of `AsmRefresh` draws the nearest see-through tile of each column, then jumps to `nextpix` (1d2a:0399) | CONFIRMED | The original's (quirk **K-008**, cosmetic). Owner: fix in Enhanced only. Enhanced draws up to 8 per column, farthest first, with sprites between them. Test `enhanced_draws_every_see_through_tile_of_a_column` |
| 28 | Allies fire for ever at a target | `T_Ally` chooses with `CheckLineBetween(ally, enemy)` (2634:0823); `T_AllyShoot` lands only if `CheckLineBetween(target, ally)` (2634:028b) passes. The test is asymmetric (2634:041a–045e). In the reporter's save: 441 shots at an unhurt saucer | CONFIRMED | The original's (quirk **K-009**). Owner: opt-in fix **K-009 ALLIES AIM ONLY AT REACHABLE**. Tests in `allies_endless_fire.rs` |
| 29 | Allies and terrorists look like giants | Feature request | — | Owner: an Enhanced display option, off by default. **HUMAN SCALE** (ORIGINAL / 80%) scales allies (5), soldiers and their disguises (4, 8–11) and black suits (12), standing on the floor; drawing only |
| 30 | GAMEPLAY FIXES overflows again | At the game font's 14-pixel lines, five fixes reached y 164, over the help lines at 152 | CONFIRMED | **OBCR bug**, fixed: rows come from the font's height, and the list scrolls |
| 31 | Give the light switch gameplay | Feature request; the original's lights only change the palette (#18) | — | Owner: opt-in. **K-010 DARKNESS HIDES YOU**: with the lights off (`World::lighting == 2`), ordinary soldiers (4, 8–12) hit a quarter less often and move at half speed. Rats, drones, swamp creatures, the boss and the sub-bosses (13–17, 22) are exempt; no random number is added or removed |

The quirks were numbered as they were merged: K-008 (see-through) and K-009 (allies); K-010 records that the lights change only the picture. The boss and sub-bosses are the same set for HUMAN SCALE and K-010: the trench-coat boss (13), the gunner (14), the red-vest brute (15), the red giant (16) and the sewer fat man (17, 22).
