# Bugfix Log — fix/batch-bugs-2026-12-27

One line per bug fixed. Format: `#N [priority] files — what was wrong — what changed — commit`.

1. [HIGH] src/player.rs, src/packets.rs, src/server.rs — Riptide dash set no server-visible SPIN_ATTACK state, so other clients never saw the trident spin animation or its end — added `PlayerState.spin_attack` (wire bit 56), `Player.riptide_spin_until` tick deadline set when riptide fires + broadcast, cleared and re-broadcast after `duration::RIPTIDE_SPIN` (20 ticks) in the per-tick loop — commit 82d88ab5ce2cd5fc26959ddbbe1777e5eca778d0
