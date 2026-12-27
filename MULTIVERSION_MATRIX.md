# Latest-version and multi-version support

Latest supported client: **Minecraft Bedrock 1.26.60**. Multi-version clients from **1.21.0 to 1.26.60** join on the same UDP 19132 port.

Supported protocols run the same server flow with per-session
translation at the packet boundary (`src/multiprotocol_gameplay.rs`,
included by `src/multiprotocol.rs`): outbound packets are rewritten
into the client family shape, and inbound client packets are
normalised before gameplay handlers see them.

Substitute identity: a block/item the client does not know is
shown as its substitute, but the stack display name is the
original's real name and an NBT marker (`velors_original`)
carries the original id — creative menu, mining drop, drop
entity, pickup/inventory, placement and re-mining all keep the
original identity (example: leaf litter shows as brown carpet
named "Leaf Litter" and places/mines as leaf litter). A client
that knows the original receives it as itself (assigned item
ids 1000+ in the >=776 item registry). Genuine substitute
items have no marker and stay themselves.

"Supported" below means the protocol is accepted on the main port and
its join, chunk, movement, inventory and creative flows are translated
for that client family.

| Protocol | Version | Join/chunks/move/inventory/creative | Session notes |
|---:|---|---|---|
| 685 | 1.21.0 | wired | no crafting data, no title/sound, no mob effects, dynamic-container size unverified |
| 686 | 1.21.2 | wired | same as 685 |
| 712 | 1.21.20 | wired | no crafting data, pale/bundle substituted |
| 729 | 1.21.30 | wired | no crafting data, pale/bundle substituted |
| 748 | 1.21.40 | wired | no crafting data, pale content substituted (bundle known) |
| 766 | 1.21.50 | supported | newer blocks use real-named substitutes |
| 776 | 1.21.60 | wired + crafting | grouped creative group names/icons unverified, sound events dropped |
| 786 | 1.21.70 | wired + crafting | Spring-to-Life originals (leaf litter etc.) sent as themselves; group names/icons unverified |
| 800 | 1.21.80 | wired + crafting | no biome definition list, sound dropped |
| 818 | 1.21.90 | wired + crafting | dried ghast as itself; no biome list |
| 819 | 1.21.93 | wired + crafting | same as 818 |
| 827 | 1.21.100 | wired + crafting | same as 818 |
| 844 | 1.21.111 | wired + crafting | copper/shelf originals as themselves |
| 859 | 1.21.120 | wired + crafting | same as 844 |
| 898 | 1.21.130 | wired + crafting | no command list/output, boss bar/sound dropped |
| 924 | 1.26.0 | wired + crafting | same as 898 |
| 944 | 1.26.10 | wired + crafting | same as 898 |
| 975 | 1.26.20 | wired + crafting | same as 898 |
| 1001 | 1.26.30 | wired + crafting | same as 898 |
| 2168 | 1.26.40 | wired | no crafting data, no player list/skin, no command list/output, scoreboard dropped |
| 2169 | 1.26.45 | wired | same as 2168 |
| 2193 | 1.26.50 | wired | same as 2168 |
| 2225 | 1.26.60 | wired | same as 2168 + other players may be invisible (AddPlayer dropped) |

Compatibility notes:

- No per-version registry dump ships in-tree. Introduction
  versions for pale/bundle and known post-native sets
  (786 Spring to Life, 818 dried ghast, 844 copper/shelves)
  are curated; remaining TSV originals are substituted on
  every supported client (safe against unknown hashes, even
  if a newer client might know the block). Native names
  outside the curated set are assumed known to all supported
  clients.
- Grouped creative (>=776) group names/icons are plain
  category labels; no native group table ships in-tree.
- Placement of a marked original uses a representative
  original state; orientation/state-specific placement is
  not modelled.
- Generated newer blocks keep identity via the state table
  (`World::block` original-name lookup); blocks already
  downgraded to substitute hashes before world storage by
  other paths have lost identity upstream and mine as the
  substitute.
- Dropped rather than guessed: unverified changed packets
  per version (see `translate_outbound`/`translate_inbound`).

## Protocol coverage

The supported range contains 23 protocols. Translation adapters are
created lazily when a player of that version joins, so unused versions
add no idle cost. Substitute blocks and items keep their original names
in the creative menu and in drops.
