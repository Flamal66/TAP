*This project has been created as part of the 42 curriculum by jerecaba, fdedieu, gematura.*

🇬🇧 English | [🇫🇷 Français](README-FR.md)

# The Answer Protocol

## Description

A multiplayer text adventure (MUD) in Rust, following RFC 42TAP (`rfc/protocol-rfc.html`): players explore the village of Brumeval, take items, talk to NPCs, fight and complete quests, and see each other in real time. It has a TCP server (`server/`), a CLI client (`client-cli/`), a GUI client (`client-gui/`) and a shared client library (`client-core/`). The goal is a complete, RFC-compliant implementation of the subject: server, two clients, a static world, combat, quests and structured logging.

## Instructions

Requires Rust 1.87+ and Cargo ([rustup](https://rustup.rs)).

```sh
make install         # download dependencies
make                 # build
make run-server      # terminal 1
make run-client      # terminal 2, then type a username and commands (look, go north…)
make run-client-gui  # or the graphical client
```

## Building and Running

Cargo workspace (`server`, `client-core`, `client-cli`, `client-gui`) driven by a Makefile.

| Command | Effect |
|---|---|
| `make install` | Downloads the dependencies (`cargo fetch`: `serde`, `serde_json`, `eframe`/`egui`) |
| `make` / `make all` | Builds the whole workspace |
| `make run-server` | Server on `0.0.0.0:7878`. Run it from the repository root: it reads `data/world.json` and refuses to start if the file is invalid. |
| `make run-client [ADDR=host:port]` | CLI client, `127.0.0.1:7878` by default |
| `make run-client-gui [ADDR=host:port]` | GUI client (egui), same default address |
| `make lint` | `cargo clippy` on the whole workspace, warnings are errors |
| `cargo test --workspace` | All unit tests (server and clients) |
| `make clean` | Removes `target/` |

See [Clients](#clients) for what each client does.

## Architecture

- **Concurrency:** one thread per client. The whole game state is one `GameState` behind `Arc<Mutex>`, so commands run one at a time on a consistent world. Connected clients are in `NetworkState`, behind a second `Mutex`, always locked after the first.
- **Dispatcher:** `check_command` (`server/src/commands.rs`) routes each keyword to a handler in `server/src/commands/`.
- **Handlers return an `Outcome`** (`server/src/outcome.rs`): the response for the player and a list of events with their `Target` (player, room, group, all). They never touch sockets, so the game rules are tested without network.
- **Events:** each client has an `mpsc` channel. The client thread reads its socket with a 50 ms timeout and sends pending events between two reads.
- **World:** loaded and validated at startup (`server/src/world_loader.rs`). Enemy respawns are checked before each command, without a timer thread.

## Protocol Implementation

We follow RFC 42TAP (proto=1). Below are only our deviations and what the RFC leaves open. All extensions are additive: no RFC format is changed.

### Deviations

| Deviation | Reason |
|---|---|
| `WHO` → `OK {"room": ["alice"], "server": 5}` | Subject format. The GUI needs both counters. |
| `TALK` → `OK {"npc": "npc.baker", "dialogue": "..."}` | Subject format. It identifies the speaker. |
| Arguments may contain spaces (the rest of the line) | Needed for `CHAT` and multi-word names. The ABNF says `1*VCHAR`. |
| Trailing `CR` stripped | The `CONNECT` ABNF uses `CRLF`. |

### Parsing and session

- **Keywords** are case-insensitive. **Empty lines** are ignored.
- **Usernames:** 1–20 Unicode letters, digits, `_` or `-`. Uniqueness is case-insensitive.
- **Control characters** are rejected in usernames and stripped from chat.
- **QUIT:** the socket closes right after `OK bye`.
- **Disconnect:** the server removes the player from their room, group and combat, then drops their inventory in the room, then broadcasts the events.

### Command details

| Command | Our choice |
|---|---|
| `LOOK` | Adds `item_details: [{id, name}]` and `npc_details: [{id, name, hostile, quest_giver}]` |
| `MOVE` | Accepts `north/south/east/west/up/down` and `n/s/e/w/u/d` |
| `CHAT` | The sender receives their own `EVT` |
| Item/NPC argument | Matched by exact ID, then display name, then ID without prefix (case-insensitive). The first instance found is used. |
| `TALK` | Each NPC cycles through its dialogue lines, separately for each player |
| `ATTACK` | `status`: `combat`, `victory` or `defeat` |
| `STATUS` | `status`: `healthy` (>50%), `wounded`, `critical` (≤25%) or `in_combat` (takes priority). Adds `"combat": <npc-id or null>`. |
| `QUEST` | First call accepts the quest (`active`). Later calls return `progress`, and complete the quest once objectives are met (`completed` + reward). |
| `GROUP` | `GROUP CREATE` gives an ID `grp-<n>`. Extension: `GROUP CREATE <name>` uses that name instead (`403 INVALID_GROUP_NAME` if it is taken). Only leader can invite. `JOIN` requires an invitation. If the leader leaves, the oldest member takes over. An empty group is deleted. |

Combat and quest rules: see **Combat System** and **Quest System**.

### Added commands

| Command | Response | Errors |
|---|---|---|
| `DEFEND` | `OK {"action": "defend", "attacker_hp", "target_hp", "damage_taken", "status"}` | 408 |
| `FLEE` | `OK {"fled": true, "room": "..."}` or `OK {"fled": false, "attacker_hp", "status"}` | 408 |
| `USE_ITEM <item>` | `OK {"used": "...", "hp", "max_hp"}` | 404 `ITEM_NOT_IN_INVENTORY`, 407 |

### Added events

Room events go to everyone in the room except the actor. The actor always receives their `OK`/`ERR` first. `EVT STATS` is sent to everyone after each connect and disconnect.

| Event | Recipients |
|---|---|
| `EVT ROOM ITEM TAKEN\|DROPPED <name> <item-id>` | Room |
| `EVT ROOM COMBAT {"attacker", "target", "damage", "target_hp", "counter_damage", "attacker_hp"}` | Room |
| `EVT ROOM NPC DEFEATED <npc-id> <name>`, `EVT ROOM NPC RESPAWN <npc-id>` | Room |
| `EVT ROOM DEATH <name>` | Room |
| `EVT PLAYER RESPAWN <room-id> hp=<n>` | Player |
| `EVT PLAYER QUEST {"quest_id", "status", "progress"}` | Player |

### Added error codes

| Code | Messages |
|---|---|
| 202 | `ALREADY_CONNECTED`: second `CONNECT` |
| 203 | `INVALID_NAME` |
| 302 | `IN_COMBAT`: `MOVE` during combat |
| 400 | `UNKNOWN_COMMAND`, `BAD_SYNTAX` (missing or invalid argument, self-invite), `INVALID_ENCODING` |
| 403 | `NOT_AUTHENTICATED`: command before `CONNECT` |
| 404 | `PLAYER_NOT_FOUND`, `GROUP_NOT_FOUND` |
| 407 | `ITEM_NOT_USABLE` |
| 408 | `NOT_IN_COMBAT`: `DEFEND` or `FLEE` |
| 409 | `NOT_INVITED` |
| 410 | `INVENTORY_FULL` |
| 411 | `ITEM_GUARDED`: `TAKE` while a hostile NPC is alive in the room |
| 413 | `LINE_TOO_LONG`: over 1024 bytes; the line is discarded |
| 414 | `PLAYER_NOT_LEADER` |
| 429 | `RATE_LIMITED` |
| 500 | `INTERNAL_ERROR`: the connection stays open |
| 503 | `SERVER_FULL`: sent instead of the greeting, then the socket closes |

`900`/`901` are generated locally by our clients, never sent by the server.

### Limits

| Limit | When exceeded |
|---|---|
| 64 connections | 503, then close |
| 10 commands/s | 429. After 3 violations in 10 s, disconnect |
| 5 chat messages / 5 s | 429 |
| 5 connections / 10 s per IP | Refused |
| 20 inventory items | 410 |

### Client tolerance

Our clients ignore unknown `EVT` lines and unknown JSON fields. They accept `WHO` and `TALK` in both formats, and parse `OK` as JSON only if it starts with `{` or `[`. An unknown `ERR` is displayed and the session continues.


## Server Logging

The server writes one JSON object per line (`server/src/logger.rs`). No dependency other than `serde_json`.

```json
{"ts_ms":1794578746462,"level":"WARN","event":"response","addr":"127.0.0.1:60528","player":"Bob","response":"ERR 404 ITEM_NOT_FOUND"}
```

| Field | Content |
|---|---|
| `ts_ms` | Timestamp, milliseconds since the Unix epoch (UTC) |
| `level` | `INFO`, `WARN` or `ERROR` |
| `event` | Event type (table below) |
| other fields | Depend on the event: `addr` (client IP:port), `player` (`null` before `CONNECT`), `room`, `item`, `npc`, `quest`… |

**Output streams:** `INFO` goes to stdout, `WARN` and `ERROR` go to stderr, so errors can be watched apart: `make run-server 2> errors.log`.

| Event | Level | When |
|---|---|---|
| `server_started` | INFO | Listening address |
| `client_connected`, `client_disconnected` | INFO | TCP connection opened / closed, with `addr` (`quit: true` for a clean `QUIT`) |
| `command` | INFO | Every line received: `addr`, `player`, `line` |
| `response` | INFO for `OK`, WARN for `ERR` | Every response sent: `addr`, `player`, `response` |
| `player_connected`, `player_quit` | INFO | Session start / end |
| `player_moved`, `player_fled` | INFO | Room changes |
| `item_taken`, `item_dropped`, `item_used` | INFO | Item moves (`reason: "disconnect"` when the inventory is dropped) |
| `npc_talk` | INFO | NPC interactions |
| `combat_hit`, `npc_defeated`, `player_death` | INFO | Combat results, with damage and HP |
| `quest_accepted`, `quest_progress`, `quest_completed` | INFO | Quest progress |
| `send_failed`, `read_failed`, `channel_closed`, `accept_failed` | WARN | Network problems with one client |
| `rate_limited`, `flood_disconnect` | WARN | 429 sent (`chat: true` for the chat limit) / third violation in 10 s, client disconnected |
| `line_too_long` | WARN | 413 sent |
| `connection_flood`, `server_full` | WARN | Connection refused: over 5 per 10 s for one IP / 64 clients already connected (503) |
| `internal_error`, `world_invalid` | ERROR | Lock failure, invalid `world.json` (the server stops) |

**Monitoring and abuse detection** with `jq`, since every line is JSON:

```sh
make run-server 2>&1 | tee server.log                                  # keep everything
jq -c 'select(.level != "INFO")' server.log                            # errors only
jq -r 'select(.event == "command") | .addr' server.log | sort | uniq -c | sort -rn   # commands per client (flood)
jq -r 'select(.event == "client_connected") | .addr | split(":")[0]' server.log | uniq -c  # connections per IP
```

Abuse is blocked by the limits above and logged as `WARN` (`rate_limited`, `flood_disconnect`, `line_too_long`, `connection_flood`, `server_full`). A client probing the server also shows up as many `WARN` responses.

**Performance:** one line is built and written per event, without blocking other clients for longer than a `println!`. Logging adds no lock on the game state.

## World Design

**The Legend of Brumeval.** A small village on the edge of a misty forest. An old prophecy announces the return of an ancient evil, and creatures have started coming out of the woods. In-game text is in French.

The world is a single file, `data/world.json`, loaded and validated at startup: the server refuses to start if the file is invalid (11 rules: ID prefixes, existing rooms and exits, return exits, every room reachable, unique names, quest consistency…). Full format and rules: [`docs/world-design.md`](docs/world-design.md).

```
  Auberge ─────── Moulin ─────── Pont de pierre
     │                                 │
  Place du village              Lisière de la forêt ── Grotte du Loup
     │                                 │
   Forge ───────────────────── Clairière aux pierres
```

- **8 rooms** forming a loop, plus an optional dead end (the Wolf's Cave). Every exit has a return exit.
- **NPCs:** L'Ancienne (hints), Brenna (quest giver), Gobelins pillards (30 HP, 5 damage), Loup Noir (80 HP, 12 damage).
- **Items:** Épée rouillée, Minerai d'étoile, Herbes de soin (heals 30), and two quest rewards: Baume de Brenna (heals 30) and Bouclier du héros.
- Each item is a unique instance: it is in one room, in one inventory, or not yet in the world.
- **Guarded items:** `TAKE` returns `411 ITEM_GUARDED` while a hostile NPC is alive in the room.
- IDs are short ASCII words, so `TAKE epee` or `ATTACK loup` work without accents.

## Combat System

Turn-based, started by `ATTACK <npc>` on a hostile NPC in the room.

| Command | Effect |
|---|---|
| `ATTACK` | The player hits first for 10 damage. If the NPC survives, it hits back for its `damage`. |
| `DEFEND` | No damage dealt; the NPC's hit is halved. |
| `FLEE` | 50% chance. Success: the player leaves by the first exit in alphabetical order. Failure: the NPC hits without being hit back. |
| `STATUS` | HP, `max_hp`, status and current opponent. |
| `USE_ITEM` | Allowed during combat: heals without ending the fight. |

- Players start with **100 HP** (the maximum).
- Several players can fight the same NPC: its HP are shared, and each attacker gets its own counter-attack.
- `MOVE` is refused during combat (`302 IN_COMBAT`).
- **Victory:** the NPC is defeated (`EVT ROOM NPC DEFEATED`) and comes back after `respawn_seconds` (60 s goblins, 300 s wolf) with full HP.
- **Death:** at 0 HP the player respawns in `respawn.room` (village square) with `respawn.hp` (50). The inventory is kept. The room receives `EVT ROOM DEATH`, the player `EVT PLAYER RESPAWN`.

Balance: the goblins die in 3 hits. The wolf needs 8 hits and deals 7 × 12 = 84 damage, so a full-HP player wins alone, and healing is needed after a first fight.

## Quest System

Quests go through the RFC commands only: `QUEST <npc>` and `QUESTS`.

| Quest | Giver | Objective | Reward |
|---|---|---|---|
| Le Minerai d'étoile | Brenna | Deliver the Minerai d'étoile (guarded by the wolf) | Bouclier du héros |
| Le Moulin libéré | Brenna | Defeat the Gobelins pillards | Baume de Brenna |

1. `QUEST <npc>` returns the NPC's first quest that is not completed. None left: `406 NO_QUEST_AVAILABLE`.
2. The first call **accepts** the quest (`active`, `progress` `0/1` or `1/1`).
3. A later call **completes** it if the objective is met:
   - `deliver`: the item is in the player's inventory. It is removed from the world.
   - `defeat`: the player dealt the killing blow while the quest was active. They then receive `EVT PLAYER QUEST` with `progress: "1/1"`.
4. The reward goes into the inventory (`410 INVENTORY_FULL` if there is no room).
5. Quests are **global**, because items are unique: the first player to finish closes the quest for everyone. Other players who accepted it see it `completed` in `QUESTS`.

`QUESTS` lists the quests the player accepted, with `quest_id`, `status` and `progress`.

## Clients

Both clients share the `client-core` crate (line parsing, response formatting, data structures) and speak raw RFC 42TAP to the server, so they stay interchangeable with other groups' servers.

### CLI client (`client-cli`)

```sh
make run-client                    # default server: 127.0.0.1:7878
make run-client ADDR=host:port     # another server
```

On start, the client reads the greeting, asks for a username (no spaces), sends `CONNECT <username>` and asks again if it is taken (`ERR 201`). It exits with code 0 after `QUIT`, and with code 1 on an error or a lost connection.

**Command interface: the user-friendly option** (subject V.3, second approach). Simple commands are translated into real RFC commands; what goes on the wire is pure RFC syntax. Keywords are case-insensitive, arguments keep their case.

| Input | Command sent |
|---|---|
| `l`, `look`, `regarder` | `LOOK` |
| `go <dir>`, `move <dir>`, `aller <dir>`, or the direction alone | `MOVE <dir>` |
| `i`, `inv`, `inventory`, `inventaire` | `INVENTORY` |
| `q`, `quit`, `quitter` | `QUIT` |
| `say <text>`, `dire <text>` | `CHAT ROOM <text>` |
| `shout <text>`, `crier <text>` | `CHAT GLOBAL <text>` |
| `gsay <text>`, `gdire <text>` | `CHAT GROUP <text>` |
| `take <item>`, `prendre <item>` | `TAKE <item>` |
| `drop <item>`, `poser <item>` | `DROP <item>` |
| `talk <npc>`, `parler <npc>` | `TALK <npc>` |
| `attack <npc>`, `attaquer <npc>` | `ATTACK <npc>` |

Accepted directions: `n`/`nord`/`north`, `s`/`sud`/`south`, `e`/`est`/`east`, `w`/`o`/`ouest`/`west` (sent as `north`, `south`, `east`, `west`).

- **Any other input is sent as is** (`WHO`, `GROUP JOIN alice`, `STATUS`, `DEFEND`…), so no RFC command is ever blocked. For raw input the keyword (and the `GROUP` subcommand / `CHAT` scope) is upper-cased; arguments are untouched.
- **An unknown direction is also sent** (`go up` gives `MOVE up`), since a world may define other exits.
- **A command that needs an argument, typed without one** (`say` alone), prints a local usage error (`usage : say <texte>`) and sends nothing.

**Help.** In an interactive terminal, a `> ` prompt is shown with a grey reminder of the main commands on the line below (erased when you press Enter). `help` (`aide`, `?`) prints the full list in grey, without contacting the server. Neither is shown when input or output is redirected.

**Display.** Responses are formatted for reading (display only), in `client-core/src/format.rs`:

| Command | Display |
|---|---|
| `LOOK` | room title, description, exits, players, items, NPCs |
| `INVENTORY`, `STATUS`, `ATTACK`, `QUEST`, `QUESTS` | JSON turned into readable text |
| `TALK`, `WHO` | both forms (RFC text or the subject's JSON) |
| `MOVE` | the new room, shown with an automatic `LOOK` |
| `TAKE`, `DROP`, `QUIT`, `GROUP *` | short sentence |
| `CHAT` | nothing (the message comes back as an `EVT`) |
| `EVT ...` | room, global, group and stats events; otherwise `[scope] data` |
| `ERR <code> <text>` | the RFC error codes translated into French; unknown: `erreur <code> : <text>` |

The server answers in order and a response does not name its command, so the client keeps a queue of sent commands and pops one on each `OK`/`ERR` (`EVT` lines pop nothing). If the JSON is invalid or incomplete, the raw data is shown so no information is lost. Known limit: a server that skipped a response would shift the queue (the RFC requires one response per command).

**Colors** (ANSI, in `client-cli` only, so `client-core` stays reusable): chat in blue, other events and successful connection in green, `ATTACK` replies in red, errors and lost connection in yellow, `LOOK` title in bold cyan. Colors are off when output is redirected or `NO_COLOR` is set.

**Architecture.** Two threads: the main thread reads the keyboard and sends commands; a listener thread reads the socket and prints server messages (and sends the automatic `LOOK` after a successful `MOVE`, through its own clone of the socket), so the client stays responsive to asynchronous `EVT` lines. `parse_line` and `translate` are pure functions covered by unit tests.

### GUI client (`client-gui`)

Built with [egui/eframe](https://github.com/emilk/egui) 0.37.

```sh
make run-client-gui                    # default server: 127.0.0.1:7878
make run-client-gui ADDR=host:port     # another server
```

**Screens.** *Connection:* server address and username; a taken username (`ERR 201`) or an unreachable address is shown in red and can be retried without restarting. *Game:*

| Area | Content |
|---|---|
| Center, top | "Game Boy" view of the room: doors, items, NPCs, other players, dialogue |
| Center, bottom | chat in three tabs (Global, Room, Group), separate from the log |
| Left | the room: exits (`MOVE`), players, items (`TAKE`), NPCs (`TALK`, `ATTACK`, and `QUEST <npc>` for quest givers) |
| Right | inventory, with a `DROP` button per item |
| Top | `LOOK`, `STATUS`, `QUESTS`, `WHO`, `QUIT`, player counters, group actions |
| Bottom | log (responses, errors, events) and a raw command field |

**Game Boy view.** The room is drawn in the spirit of the original Game Boy (4-green palette), themed on *The Legend of Brumeval*. The scene is computed in a 192×160 pixel image, then scaled up with nearest-neighbor filtering to fill the space with crisp pixels. There are no image files: the 16×16 sprites are text arrays (`client-gui/src/sprites.rs`) and rendering is in `client-gui/src/view.rs`.

- One scenery per room, deduced from its id (cobbled square with fountain, wooden inn, mill, stone bridge over rippling water, forest edge, dark cave, stone clearing, forge with a flickering fire). Mist drifts over outdoor places.
- Dedicated sprites for the main NPCs and items; generic silhouettes for any other NPC, item or player.
- Stable layout (the server sends no coordinates): a `north`/`south`/`east`/`west` exit becomes a door on the matching wall, any other direction a staircase. The player is at the center; items, NPCs and other players are placed from a hash of their id.

Clicking a door sends `MOVE`, an item `TAKE`, an NPC `TALK`. The `TALK` reply appears in a dialogue box at the bottom of the view.

**How it works.**
- Two network threads (read and write) talk to the UI through `mpsc` channels; the reader wakes the UI with `request_repaint()`, so the interface stays responsive during asynchronous events.
- As in the CLI, a queue of sent commands (`pending`) tells which command each `OK`/`ERR` answers.
- The room is refreshed by an automatic `LOOK` after `MOVE`, `TAKE`, `DROP` and on `EVT ROOM PRESENCE`.
- Displayed names come from the server (`item_details` / `npc_details` of `LOOK`) and are remembered for the inventory; otherwise they are derived from the id. Ids are still used in commands (hover to see them). Hostile NPCs (⚔) and quest givers (❗) are flagged.

**Known limit:** no unread-message counter per chat tab.

## Testing

`cargo test --workspace` runs the unit tests (world validation, every command, combat, quests, groups, limits, logs on the server; line parsing, command translation and response formatting on the clients). For the rest, start the server and two clients (`make run-client`, or `nc localhost 7878`).

**Multiplayer:** connect `alice` and `bob`: each gets `EVT STATS`, and `alice` sees `EVT ROOM PRESENCE ENTER bob`. Then try `WHO`, `CHAT ROOM hi`, `MOVE north` (alice sees `PRESENCE LEAVE`), `TAKE epee` / `DROP epee`, `GROUP CREATE g1` / `GROUP INVITE bob` / `GROUP JOIN alice`. Closing bob's terminal sends `GROUP LEAVE`, `PRESENCE LEAVE` and `STATS` to alice.

**Combat:** from the square, `MOVE north`, `MOVE east` (mill), then `ATTACK gobelins` 3 times: `combat`, `combat`, `victory`. Check `STATUS`, `DEFEND`, `FLEE`, and `MOVE` refused with `302`. The goblins come back after 60 s (`EVT ROOM NPC RESPAWN`). Dying to the wolf gives `EVT PLAYER RESPAWN room.place hp=50`.

**Quests:** at the forge (`MOVE south` from the square), `QUEST brenna` accepts `quest.minerai`. Kill the wolf (cave, east of the forest edge), `TAKE minerai`, then `QUEST brenna`: `completed`, shield in `INVENTORY`. `QUEST brenna` again gives `quest.moulin`: killing the goblins sends `EVT PLAYER QUEST`, and `QUEST brenna` completes it. `QUESTS` lists both.

## Group Contributions

| Member | Responsibilities |
|---|---|
| jerecaba | World design and `data/world.json`; world loading and validation; models; LOOK, MOVE, TAKE, DROP, INVENTORY, USE_ITEM, TALK; combat (ATTACK, DEFEND, FLEE, STATUS, death and respawn, NPC respawn); quests (QUEST, QUESTS); JSON logging; username, chat and encoding validation; rate limits (413, 429, 503, connections per IP); `EVT STATS`; README sections. |
| fdedieu | TCP server and client threads; parsing and command dispatch; `Outcome` and event broadcasting; CONNECT, QUIT, WHO, CHAT; GROUP commands; disconnection cleanup; README Protocol Implementation. |
| gematura | `client-core` (line parsing, response formatting); CLI client (command translation, colors, two-thread loop); GUI client (egui screens, Game Boy room view, chat tabs, inventory and group actions); client sections of the README. |

## Resources

- RFC 42TAP: `rfc/protocol-rfc.html` (in this repository)
- [The Rust Programming Language](https://doc.rust-lang.org/book/), chapter 16 "Fearless Concurrency" (threads, `Mutex`, channels)
- [Rust standard library: `std::net`](https://doc.rust-lang.org/std/net/index.html) and [`std::sync::mpsc`](https://doc.rust-lang.org/std/sync/mpsc/index.html)
- [serde_json documentation](https://docs.rs/serde_json)
- [Multi-user dungeon (Wikipedia)](https://en.wikipedia.org/wiki/Multi-user_dungeon)
- [jq manual](https://jqlang.github.io/jq/manual/), used to read the JSON logs
- [egui / eframe](https://github.com/emilk/egui) and its [documentation](https://docs.rs/egui), used for the GUI client

**Use of AI.** jerecaba used Claude (Claude Code) to review the code against the RFC and the subject, explain Rust concepts, write tests, implement parts of the gameplay, logging and anti-abuse code, and draft the README. Every change was read and tested before being committed.

gematura used Claude (Claude Code) as a tutor for the clients: explaining egui/eframe and Rust concepts (channels, threads), reviewing the CLI and GUI code, and helping write parts of the GUI, the response formatting and the tests. Every change was read, run and tested before being committed.
