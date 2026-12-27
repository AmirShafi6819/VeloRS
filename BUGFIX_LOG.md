# Bugfix Log — fix/batch-bugs-2026-12-27

One line per bug fixed. Format: `#N [priority] files — what was wrong — what changed — commit`.

1. [HIGH] src/player.rs, src/packets.rs, src/server.rs — Riptide dash set no server-visible SPIN_ATTACK state, so other clients never saw the trident spin animation or its end — added `PlayerState.spin_attack` (wire bit 56), `Player.riptide_spin_until` tick deadline set when riptide fires + broadcast, cleared and re-broadcast after `duration::RIPTIDE_SPIN` (20 ticks) in the per-tick loop — commit 82d88ab5ce2cd5fc26959ddbbe1777e5eca778d0

2. [HIGH] src/server.rs — Trident throw fired instantly with no server-side charging/holding state, so other clients never saw a charge pose — wrapped the existing instant throw with `begin_use(TridentCharge)` / `end_use` so the USING_ITEM pose + ArmPose::ThrowTrident broadcast to seers around the throw, without touching throw timing/damage logic (riptide path from bug #1 untouched) — commit 178d5cf3d11fa691ac5d0ffda929ff4fcb11b311

3. [HIGH] src/entities.rs — Piglin AI already tracks `admire_until` and the held offhand item, but `mob_metadata_bytes` never sent the ADMIRING extended flag (bit 94), so a piglin holding gold never played the admire animation for other clients — set bit 94 in the extended metadata word whenever `admire_until != 0` for a live piglin — commit 630ed026eeee0b25750387d4450036a83a2f4819

4. [HIGH] src/entities.rs — Warden sonic beam/sound/damage fired instantly in the same tick as the attack decision, with no charge-up, so the ~60-tick vanilla telegraph and the SONIC_BOOM metadata flag (bit 107) never showed on other clients — added `Mob.warden_sonic_charge_until`: the attack decision now starts a charge deadline (now + WARDEN_SONIC_DURATION) instead of firing immediately, the existing particle/sound/damage code fires once the deadline elapses, and bit 107 is set in extended metadata for the charge's duration — commit fcc0ef80181c967afd8c33d93e2ada48c25e00e9

5. [HIGH] src/entities.rs — Wither spawn-charge machine already interpolated health (health_fraction) via the health attribute, but metadata never sent the CHARGED flag, WITHER_INVULNERABLE_TIME (key 48), or the scale growth accompanying the vanilla summon animation — derived `wither_charge_ticks_left` from the existing WitherCharge state, set CHARGED (bit 27) while charging, send ticks_left as key 48, and grow `meta_scale` 0.5x -> 1.0x over the same ticks-remaining ratio health_fraction already uses — commit c8371ced3bfc0e5a410d9f7d383342afdc2b3228
