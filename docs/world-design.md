## World Design

**The Legend of Brumeval.** Brumeval is a small village on the edge of a misty forest. An old prophecy announces the return of an ancient evil, and creatures have started coming out of the woods. The player is a simple traveller who will become the village's hero.

The world is defined in a single JSON file, `data/world.json`, loaded and validated when the server starts. In-game text is in French.

### Map

Seven rooms form a single loop around the village. The Wolf's Cave is an optional dead end.

```
  Auberge ─────── Moulin ─────── Pont de pierre
     │                                 │
  Place du village              Lisière de la forêt ── Grotte du Loup
     │                                 │
   Forge ───────────────────── Clairière aux pierres
```

| Room | ID | Exits | Content |
|---|---|---|---|
| Place du village | `room.place` | north, south | Spawn and respawn point. L'Ancienne. |
| Auberge du Sanglier | `room.auberge` | south, east | Épée rouillée |
| Vieux moulin | `room.moulin` | west, east | Gobelins pillards |
| Pont de pierre | `room.pont` | west, south | — |
| Lisière de la forêt | `room.lisiere` | north, south, east | — |
| Grotte du Loup | `room.grotte` | west | Loup Noir, Minerai d'étoile. Optional dead end. |
| Clairière aux pierres | `room.clairiere` | north, west | Herbes de soin |
| Forge de Brenna | `room.forge` | north, east | Brenna |

**Full circuit:** Place → Auberge → Moulin → Pont → Lisière → Clairière → Forge → Place. Every exit has a return exit in the opposite direction.

IDs are short ASCII French words, so players can target a resource without its prefix or accents, e.g. `ATTACK loup` or `TAKE epee`.

### NPCs

| NPC | ID | Room | Role | HP | Damage |
|---|---|---|---|---|---|
| L'Ancienne | `npc.ancienne` | Place | Dialogue: tells the prophecy and gives hints | — | — |
| Brenna | `npc.brenna` | Forge | Quest giver (both quests) | — | — |
| Gobelins pillards | `npc.gobelins` | Moulin | Weak enemy | 30 | 5 |
| Loup Noir | `npc.loup` | Grotte | Strong enemy, guards the Minerai d'étoile | 80 | 12 |

Defeated enemies come back after `respawn_seconds`: 60 s for the goblins, 300 s for the wolf.

### Items

Each item is a unique instance: it is either in one room, in one player's inventory, or not yet in the world.

| Item | ID | Location | Effect |
|---|---|---|---|
| Épée rouillée | `item.epee` | Auberge | — |
| Minerai d'étoile | `item.minerai` | Grotte | Target of `quest.minerai` |
| Herbes de soin | `item.herbes` | Clairière | Heals 30 HP (`USE_ITEM`) |
| Baume de Brenna | `item.herbes_2` | Not placed | Reward of `quest.moulin`. Heals 30 HP (`USE_ITEM`). |
| Bouclier du héros | `item.bouclier` | Not placed | Reward of `quest.minerai` |

All items can be taken.

**Guarded items:** `TAKE` is refused with `ERR 411 ITEM_GUARDED` while a hostile NPC is alive in the room. The Minerai d'étoile can therefore only be taken once the Loup Noir is defeated, before it respawns. `DROP` is never blocked.

### Quests

| Quest | ID | Giver | Objective | Reward |
|---|---|---|---|---|
| Le Minerai d'étoile | `quest.minerai` | Brenna | Deliver `item.minerai`, found in the Wolf's Cave | `item.bouclier` |
| Le Moulin libéré | `quest.moulin` | Brenna | Defeat `npc.gobelins` | `item.herbes_2` |

The two quests are independent.

### Quest rules

Items are unique instances, so quests are **global**: each quest can be completed once per server run, by the first player who finishes it. This fits the cooperative shared world. Everything goes through the RFC `QUEST <npc>` command; no new command is needed for quests.

1. `QUEST <npc>` returns the first quest of that NPC that is not completed, in the order of the `quests` array. If there is none: `ERR 406 NO_QUEST_AVAILABLE`.
2. The first `QUEST <npc>` on a quest makes it `active` for that player. Several players can have the same quest active.
3. Calling `QUEST <npc>` again while the objective is met completes the quest:
   - `deliver`: the player has the item in their inventory. The item is removed from the world.
   - `defeat`: the player dealt the killing blow to the NPC while the quest was active for them.
4. On completion, the `reward` goes into the player's inventory, the quest becomes `completed` for everyone, and players who still had it active see it as `completed` in `QUESTS`.
5. Healing items are used with `USE_ITEM <item>`, an additional command allowed by RFC 6.1.1. It applies `effect.heal` (HP capped at 100) and removes the item from the world. This is a protocol extension: other groups' clients may not offer it, and it is documented in the README.

### File format

| Key | Content |
|---|---|
| `spawn_room` | Room where new players appear |
| `respawn` | `room` and `hp` used after death |
| `locations` | Rooms, keyed by ID: `name`, `description`, `exits` (direction → room ID), `items` and `npcs` (lists of IDs) |
| `items` | Items, keyed by ID: `name`, `description`, optional `effect` (e.g. `{"heal": 30}`, applied by `USE_ITEM`). Every item can be taken. |
| `npcs` | NPCs, keyed by ID: `name`, `description`, `hostile`, `dialogue` (lines cycled by `TALK`). Hostile NPCs also have `hp`, `damage` and `respawn_seconds`. |
| `quests` | Quests, as an **array** whose order is used by `QUEST <npc>`: `id`, `giver`, `description`, `objective` (`{"type": "deliver", "item": ...}` or `{"type": "defeat", "npc": ...}`), `reward` |

An NPC is a quest giver when at least one quest names it as `giver`. The `quest_giver` flag of `LOOK` is derived from that.

### Validation at startup

The server refuses to start and logs an `ERROR` if any of these rules fails:

1. IDs start with `room.`, `item.`, `npc.` or `quest.` according to their category.
2. `spawn_room` and `respawn.room` exist and hold no hostile NPC, and `respawn.hp` is between 1 and 100.
3. Every exit uses a known direction (`north`, `south`, `east`, `west`, `up`, `down`) and leads to an existing room.
4. Every exit has a return exit in the opposite direction.
5. Every room is reachable from `spawn_room`.
6. Every item and NPC listed in a room exists.
7. An item is placed in at most one room. An item placed in no room must be a quest reward, and a quest reward must not be placed in a room.
8. Every NPC is placed in exactly one room.
9. Display names are unique within items and within NPCs, since commands can target a resource by name.
10. Every NPC has at least one `dialogue` line. A hostile NPC has `hp`, `damage` and `respawn_seconds` greater than 0. A non-hostile NPC has none of them.
11. Quest IDs are unique. For every quest, the `giver` exists and is not hostile, a `deliver` objective targets an existing item, a `defeat` objective targets a hostile NPC, and the `reward` exists and is not the reward of another quest.
