*This project has been created as part of the 42 curriculum by jerecaba, fdedieu, gematura.*

🇫🇷 Français | [🇬🇧 English](README.md)

# The Answer Protocol

## Description

Un jeu d'aventure textuel multijoueur (MUD) en Rust, conforme à la RFC 42TAP (`rfc/protocol-rfc.html`) : les joueurs explorent le village de Brumeval, prennent des objets, parlent aux PNJ, combattent et accomplissent des quêtes, et se voient en temps réel. Il comprend un serveur TCP (`server/`), un client CLI (`client-cli/`), un client GUI (`client-gui/`) et une bibliothèque cliente partagée (`client-core/`). L'objectif est une implémentation complète et conforme à la RFC du sujet : serveur, deux clients, monde statique, combat, quêtes et journalisation structurée.

## Instructions

Nécessite Rust 1.87+ et Cargo ([rustup](https://rustup.rs)).

```sh
make install         # téléchargement des dépendances
make                 # compilation
make run-server      # terminal 1
make run-client      # terminal 2, puis un pseudo et des commandes (look, go north…)
make run-client-gui  # ou le client graphique
```

## Compilation et exécution

Workspace Cargo (`server`, `client-core`, `client-cli`, `client-gui`) piloté par un Makefile.

| Commande | Effet |
|---|---|
| `make install` | Télécharge les dépendances (`cargo fetch` : `serde`, `serde_json`, `eframe`/`egui`) |
| `make` / `make all` | Compile tout le workspace |
| `make run-server` | Serveur sur `0.0.0.0:7878`. À lancer depuis la racine du dépôt : il lit `data/world.json` et refuse de démarrer si le fichier est invalide. |
| `make run-client [ADDR=hôte:port]` | Client CLI, `127.0.0.1:7878` par défaut |
| `make run-client-gui [ADDR=hôte:port]` | Client GUI (egui), même adresse par défaut |
| `make lint` | `cargo clippy` sur tout le workspace, les avertissements sont des erreurs |
| `cargo test --workspace` | Tous les tests unitaires (serveur et clients) |
| `make clean` | Supprime `target/` |

Voir [Clients](#clients) pour le détail de chaque client.

## Architecture

- **Concurrence :** un thread par client. Tout l'état du jeu est un seul `GameState` derrière `Arc<Mutex>` : les commandes s'exécutent une par une sur un monde cohérent. Les clients connectés sont dans `NetworkState`, derrière un second `Mutex`, toujours verrouillé après le premier.
- **Dispatcher :** `check_command` (`server/src/commands.rs`) envoie chaque mot-clé vers un gestionnaire de `server/src/commands/`.
- **Les gestionnaires renvoient un `Outcome`** (`server/src/outcome.rs`) : la réponse pour le joueur et une liste d'événements avec leur `Target` (joueur, salle, groupe, tous). Ils ne touchent jamais aux sockets : les règles du jeu se testent sans réseau.
- **Événements :** chaque client a un canal `mpsc`. Le thread du client lit son socket avec un délai de 50 ms et envoie les événements en attente entre deux lectures.
- **Monde :** chargé et validé au démarrage (`server/src/world_loader.rs`). La réapparition des ennemis est vérifiée avant chaque commande, sans thread minuteur.

## Implémentation du protocole

Nous suivons la RFC 42TAP (proto=1). Ne figurent ci-dessous que nos écarts et ce que la RFC laisse ouvert. Toutes les extensions sont additives : aucun format de la RFC n'est modifié.

### Écarts

| Écart | Raison |
|---|---|
| `WHO` → `OK {"room": ["alice"], "server": 5}` | Format du sujet. Le GUI a besoin des deux compteurs. |
| `TALK` → `OK {"npc": "npc.baker", "dialogue": "..."}` | Format du sujet. Il identifie qui parle. |
| Les arguments peuvent contenir des espaces (le reste de la ligne) | Nécessaire pour `CHAT` et les noms en plusieurs mots. L'ABNF indique `1*VCHAR`. |
| `CR` final supprimé | L'ABNF de `CONNECT` utilise `CRLF`. |

### Parsing et session

- **Mots-clés** insensibles à la casse. **Lignes vides** ignorées.
- **Pseudos :** 1 à 20 lettres Unicode, chiffres, `_` ou `-`. Unicité insensible à la casse.
- **Caractères de contrôle** refusés dans les pseudos et supprimés du chat.
- **QUIT :** le socket est fermé juste après `OK bye`.
- **Déconnexion :** le serveur retire le joueur de sa salle, de son groupe et de son combat, dépose son inventaire dans la salle, puis diffuse les événements.

### Détails par commande

| Commande | Notre choix |
|---|---|
| `LOOK` | Ajoute `item_details: [{id, name}]` et `npc_details: [{id, name, hostile, quest_giver}]` |
| `MOVE` | Accepte `north/south/east/west/up/down` et `n/s/e/w/u/d` |
| `CHAT` | L'expéditeur reçoit son propre `EVT` |
| Argument objet/PNJ | Recherche par ID exact, puis nom affiché, puis ID sans préfixe (insensible à la casse). La première instance trouvée est utilisée. |
| `TALK` | Chaque PNJ fait défiler ses répliques, séparément pour chaque joueur |
| `ATTACK` | `status` : `combat`, `victory` ou `defeat` |
| `STATUS` | `status` : `healthy` (>50 %), `wounded`, `critical` (≤25 %) ou `in_combat` (prioritaire). Ajoute `"combat": <npc-id ou null>`. |
| `QUEST` | Le premier appel accepte la quête (`active`). Les appels suivants renvoient `progress` et terminent la quête une fois les objectifs remplis (`completed` + récompense). |
| `GROUP` | `GROUP CREATE` donne un ID `grp-<n>`. Extension : `GROUP CREATE <nom>` utilise ce nom à la place (`403 INVALID_GROUP_NAME` s'il est déjà pris). Seul le chef peut inviter. `JOIN` exige une invitation. Si le chef part, le plus ancien membre prend le relais. Un groupe vide est supprimé. |

Règles de combat et de quêtes : voir **Combat System** et **Quest System**.

### Commandes ajoutées

| Commande | Réponse | Erreurs |
|---|---|---|
| `DEFEND` | `OK {"action": "defend", "attacker_hp", "target_hp", "damage_taken", "status"}` | 408 |
| `FLEE` | `OK {"fled": true, "room": "..."}` ou `OK {"fled": false, "attacker_hp", "status"}` | 408 |
| `USE_ITEM <item>` | `OK {"used": "...", "hp", "max_hp"}` | 404 `ITEM_NOT_IN_INVENTORY`, 407 |

### Événements ajoutés

Les événements de salle vont à tous les joueurs de la salle sauf l'auteur de l'action. L'auteur reçoit toujours son `OK`/`ERR` en premier. `EVT STATS` est envoyé à tous après chaque connexion et déconnexion.

| Événement | Destinataires |
|---|---|
| `EVT ROOM ITEM TAKEN\|DROPPED <name> <item-id>` | Salle |
| `EVT ROOM COMBAT {"attacker", "target", "damage", "target_hp", "counter_damage", "attacker_hp"}` | Salle |
| `EVT ROOM NPC DEFEATED <npc-id> <name>`, `EVT ROOM NPC RESPAWN <npc-id>` | Salle |
| `EVT ROOM DEATH <name>` | Salle |
| `EVT PLAYER RESPAWN <room-id> hp=<n>` | Joueur |
| `EVT PLAYER QUEST {"quest_id", "status", "progress"}` | Joueur |

### Codes d'erreur ajoutés

| Code | Messages |
|---|---|
| 202 | `ALREADY_CONNECTED` : second `CONNECT` |
| 203 | `INVALID_NAME` |
| 302 | `IN_COMBAT` : `MOVE` pendant un combat |
| 400 | `UNKNOWN_COMMAND`, `BAD_SYNTAX` (argument manquant ou invalide, auto-invitation), `INVALID_ENCODING` |
| 403 | `NOT_AUTHENTICATED` : commande avant `CONNECT` |
| 404 | `PLAYER_NOT_FOUND`, `GROUP_NOT_FOUND` |
| 407 | `ITEM_NOT_USABLE` |
| 408 | `NOT_IN_COMBAT` : `DEFEND` ou `FLEE` |
| 409 | `NOT_INVITED` |
| 410 | `INVENTORY_FULL` |
| 411 | `ITEM_GUARDED` : `TAKE` alors qu'un ennemi est vivant dans la salle |
| 413 | `LINE_TOO_LONG` : plus de 1024 octets ; la ligne est ignorée |
| 429 | `RATE_LIMITED` |
| 500 | `INTERNAL_ERROR` : la connexion reste ouverte |
| 503 | `SERVER_FULL` : envoyé à la place du message d'accueil, puis le socket est fermé |

`900`/`901` sont générés localement par nos clients, jamais envoyés par le serveur.

### Limites

| Limite | En cas de dépassement |
|---|---|
| 64 connexions | 503, puis fermeture |
| 10 commandes/s | 429. Après 3 dépassements en 10 s, déconnexion |
| 5 messages de chat / 5 s | 429 |
| 5 connexions / 10 s par IP | Refusée |
| 20 objets en inventaire | 410 |

### Tolérance des clients

Nos clients ignorent les lignes `EVT` et les champs JSON inconnus. Ils acceptent `WHO` et `TALK` dans les deux formats, et n'analysent un `OK` comme du JSON que s'il commence par `{` ou `[`. Un `ERR` inconnu est affiché et la session continue.



## Journalisation du serveur

Le serveur écrit un objet JSON par ligne (`server/src/logger.rs`). Aucune dépendance en dehors de `serde_json`.

```json
{"ts_ms":1794578746462,"level":"WARN","event":"response","addr":"127.0.0.1:60528","player":"Bob","response":"ERR 404 ITEM_NOT_FOUND"}
```

| Champ | Contenu |
|---|---|
| `ts_ms` | Horodatage, en millisecondes depuis l'epoch Unix (UTC) |
| `level` | `INFO`, `WARN` ou `ERROR` |
| `event` | Type d'événement (tableau ci-dessous) |
| autres champs | Selon l'événement : `addr` (IP:port du client), `player` (`null` avant `CONNECT`), `room`, `item`, `npc`, `quest`… |

**Flux de sortie :** `INFO` va sur stdout, `WARN` et `ERROR` sur stderr, pour surveiller les erreurs à part : `make run-server 2> errors.log`.

| Événement | Niveau | Quand |
|---|---|---|
| `server_started` | INFO | Adresse d'écoute |
| `client_connected`, `client_disconnected` | INFO | Connexion TCP ouverte / fermée, avec `addr` (`quit: true` pour un `QUIT` propre) |
| `command` | INFO | Chaque ligne reçue : `addr`, `player`, `line` |
| `response` | INFO pour `OK`, WARN pour `ERR` | Chaque réponse envoyée : `addr`, `player`, `response` |
| `player_connected`, `player_quit` | INFO | Début / fin de session |
| `player_moved`, `player_fled` | INFO | Changements de salle |
| `item_taken`, `item_dropped`, `item_used` | INFO | Déplacements d'objets (`reason: "disconnect"` quand l'inventaire est déposé) |
| `npc_talk` | INFO | Interactions avec les PNJ |
| `combat_hit`, `npc_defeated`, `player_death` | INFO | Résultats de combat, avec dégâts et PV |
| `quest_accepted`, `quest_progress`, `quest_completed` | INFO | Progression des quêtes |
| `send_failed`, `read_failed`, `channel_closed`, `accept_failed` | WARN | Problème réseau avec un client |
| `rate_limited`, `flood_disconnect` | WARN | 429 envoyé (`chat: true` pour la limite du chat) / troisième dépassement en 10 s, client déconnecté |
| `line_too_long` | WARN | 413 envoyé |
| `connection_flood`, `server_full` | WARN | Connexion refusée : plus de 5 en 10 s pour une IP / 64 clients déjà connectés (503) |
| `internal_error`, `world_invalid` | ERROR | Échec de verrou, `world.json` invalide (le serveur s'arrête) |

**Surveillance et détection d'abus** avec `jq`, puisque chaque ligne est du JSON :

```sh
make run-server 2>&1 | tee server.log                                  # tout garder
jq -c 'select(.level != "INFO")' server.log                            # erreurs seulement
jq -r 'select(.event == "command") | .addr' server.log | sort | uniq -c | sort -rn   # commandes par client (flood)
jq -r 'select(.event == "client_connected") | .addr | split(":")[0]' server.log | uniq -c  # connexions par IP
```

Les abus sont bloqués par les limites ci-dessus et journalisés en `WARN` (`rate_limited`, `flood_disconnect`, `line_too_long`, `connection_flood`, `server_full`). Un client qui sonde le serveur apparaît aussi comme beaucoup de réponses `WARN`.

**Performances :** une ligne est construite et écrite par événement, sans bloquer les autres clients plus longtemps qu'un `println!`. La journalisation n'ajoute aucun verrou sur l'état du jeu.

## Conception du monde

**La Légende de Brumeval.** Un petit village à l'orée d'une forêt brumeuse. Une vieille prophétie annonce le retour d'un mal ancien, et des créatures commencent à sortir des bois. Les textes du jeu sont en français.

Le monde tient dans un seul fichier, `data/world.json`, chargé et validé au démarrage : le serveur refuse de démarrer si le fichier est invalide (11 règles : préfixes des ID, salles et sorties existantes, sorties retour, toutes les salles accessibles, noms uniques, cohérence des quêtes…). Format et règles complets : [`docs/world-design.md`](docs/world-design.md).

```
  Auberge ─────── Moulin ─────── Pont de pierre
     │                                 │
  Place du village              Lisière de la forêt ── Grotte du Loup
     │                                 │
   Forge ───────────────────── Clairière aux pierres
```

- **8 salles** formant une boucle, plus un cul-de-sac optionnel (la Grotte du Loup). Chaque sortie a sa sortie retour.
- **PNJ :** L'Ancienne (indices), Brenna (donneuse de quêtes), Gobelins pillards (30 PV, 5 dégâts), Loup Noir (80 PV, 12 dégâts).
- **Objets :** Épée rouillée, Minerai d'étoile, Herbes de soin (soigne 30), et deux récompenses de quête : Baume de Brenna (soigne 30) et Bouclier du héros.
- Chaque objet est une instance unique : il est dans une salle, dans un inventaire, ou pas encore dans le monde.
- **Objets gardés :** `TAKE` renvoie `411 ITEM_GUARDED` tant qu'un PNJ hostile est vivant dans la salle.
- Les ID sont des mots ASCII courts : `TAKE epee` ou `ATTACK loup` fonctionnent sans accents.

## Système de combat

Au tour par tour, lancé par `ATTACK <pnj>` sur un PNJ hostile de la salle.

| Commande | Effet |
|---|---|
| `ATTACK` | Le joueur frappe en premier pour 10 dégâts. Si le PNJ survit, il riposte de ses `damage`. |
| `DEFEND` | Aucun dégât infligé ; le coup du PNJ est divisé par deux. |
| `FLEE` | Une chance sur deux. Réussite : le joueur sort par la première sortie dans l'ordre alphabétique. Échec : le PNJ frappe sans riposte. |
| `STATUS` | PV, `max_hp`, état et adversaire actuel. |
| `USE_ITEM` | Autorisé en combat : soigne sans arrêter le combat. |

- Les joueurs commencent avec **100 PV** (le maximum).
- Plusieurs joueurs peuvent combattre le même PNJ : ses PV sont partagés, et chaque attaquant subit sa propre riposte.
- `MOVE` est refusé pendant un combat (`302 IN_COMBAT`).
- **Victoire :** le PNJ est vaincu (`EVT ROOM NPC DEFEATED`) et revient après `respawn_seconds` (60 s pour les gobelins, 300 s pour le loup) avec tous ses PV.
- **Mort :** à 0 PV, le joueur réapparaît dans `respawn.room` (la place du village) avec `respawn.hp` (50). Il garde son inventaire. La salle reçoit `EVT ROOM DEATH`, le joueur `EVT PLAYER RESPAWN`.

Équilibrage : les gobelins meurent en 3 coups. Le loup en demande 8 et inflige 7 × 12 = 84 dégâts : un joueur à 100 PV gagne seul, mais doit se soigner après un premier combat.

## Système de quêtes

Les quêtes passent uniquement par les commandes de la RFC : `QUEST <pnj>` et `QUESTS`.

| Quête | Donneur | Objectif | Récompense |
|---|---|---|---|
| Le Minerai d'étoile | Brenna | Rapporter le Minerai d'étoile (gardé par le loup) | Bouclier du héros |
| Le Moulin libéré | Brenna | Vaincre les Gobelins pillards | Baume de Brenna |

1. `QUEST <pnj>` renvoie la première quête non terminée du PNJ. S'il n'y en a plus : `406 NO_QUEST_AVAILABLE`.
2. Le premier appel **accepte** la quête (`active`, `progress` `0/1` ou `1/1`).
3. Un appel suivant la **termine** si l'objectif est rempli :
   - `deliver` : l'objet est dans l'inventaire du joueur. Il disparaît du monde.
   - `defeat` : le joueur a porté le coup fatal pendant que la quête était active. Il reçoit alors `EVT PLAYER QUEST` avec `progress: "1/1"`.
4. La récompense va dans l'inventaire (`410 INVENTORY_FULL` s'il n'y a plus de place).
5. Les quêtes sont **globales**, car les objets sont uniques : le premier joueur qui termine clôt la quête pour tous. Les autres joueurs qui l'avaient acceptée la voient `completed` dans `QUESTS`.

`QUESTS` liste les quêtes acceptées par le joueur, avec `quest_id`, `status` et `progress`.

## Clients

Les deux clients partagent la bibliothèque `client-core` (analyse des lignes, mise en forme des réponses, structures de données) et parlent la RFC 42TAP brute au serveur : ils restent interchangeables avec les serveurs des autres groupes.

### Client CLI (`client-cli`)

```sh
make run-client                    # serveur par défaut : 127.0.0.1:7878
make run-client ADDR=hôte:port     # autre serveur
```

Au lancement, le client lit la salutation du serveur, demande un pseudo (sans espace), envoie `CONNECT <pseudo>` et en redemande un s'il est déjà pris (`ERR 201`). Il sort avec le code 0 après un `QUIT`, et avec le code 1 en cas d'erreur ou de connexion perdue.

**Interface de commandes : version conviviale** (sujet V.3, seconde approche). Des commandes simples sont traduites en vraies commandes de la RFC ; ce qui part sur le réseau est de la syntaxe RFC pure. Les mots-clés sont insensibles à la casse, les arguments gardent leur casse.

| Saisie | Commande envoyée |
|---|---|
| `l`, `look`, `regarder` | `LOOK` |
| `go <dir>`, `move <dir>`, `aller <dir>`, ou la direction seule | `MOVE <dir>` |
| `i`, `inv`, `inventory`, `inventaire` | `INVENTORY` |
| `q`, `quit`, `quitter` | `QUIT` |
| `say <texte>`, `dire <texte>` | `CHAT ROOM <texte>` |
| `shout <texte>`, `crier <texte>` | `CHAT GLOBAL <texte>` |
| `gsay <texte>`, `gdire <texte>` | `CHAT GROUP <texte>` |
| `take <objet>`, `prendre <objet>` | `TAKE <objet>` |
| `drop <objet>`, `poser <objet>` | `DROP <objet>` |
| `talk <pnj>`, `parler <pnj>` | `TALK <pnj>` |
| `attack <pnj>`, `attaquer <pnj>` | `ATTACK <pnj>` |

Directions acceptées : `n`/`nord`/`north`, `s`/`sud`/`south`, `e`/`est`/`east`, `w`/`o`/`ouest`/`west` (envoyées sous la forme `north`, `south`, `east`, `west`).

- **Toute autre saisie est transmise telle quelle** (`WHO`, `GROUP JOIN alice`, `STATUS`, `DEFEND`…) : aucune commande de la RFC n'est donc bloquée. Pour une saisie brute, le mot-clé (et la sous-commande de `GROUP` / la portée de `CHAT`) est mis en majuscules ; les arguments restent intacts.
- **Une direction inconnue est aussi transmise** (`go up` donne `MOVE up`), car un monde peut définir d'autres sorties.
- **Une commande qui exige un argument, saisie sans argument** (`say` seul), affiche une erreur d'usage locale (`usage : say <texte>`) et n'envoie rien.

**Aide.** Dans un terminal interactif, un prompt `> ` s'affiche avec un rappel gris des principales commandes sur la ligne du dessous (effacé à l'envoi). `help` (`aide`, `?`) affiche la liste complète en gris, sans contacter le serveur. Rien de tout cela n'apparaît si l'entrée ou la sortie est redirigée.

**Affichage.** Les réponses sont mises en forme pour la lecture (affichage uniquement), dans `client-core/src/format.rs` :

| Commande | Affichage |
|---|---|
| `LOOK` | titre de la salle, description, sorties, joueurs, objets, PNJ |
| `INVENTORY`, `STATUS`, `ATTACK`, `QUEST`, `QUESTS` | JSON converti en texte lisible |
| `TALK`, `WHO` | les deux formes (texte RFC ou JSON du sujet) |
| `MOVE` | la nouvelle salle, affichée par un `LOOK` automatique |
| `TAKE`, `DROP`, `QUIT`, `GROUP *` | phrase courte |
| `CHAT` | rien (le message revient par l'événement `EVT`) |
| `EVT ...` | événements de salle, globaux, de groupe et de stats ; sinon `[portée] données` |
| `ERR <code> <texte>` | les codes d'erreur de la RFC traduits en français ; inconnu : `erreur <code> : <texte>` |

Le serveur répond dans l'ordre et une réponse ne nomme pas sa commande : le client garde donc une file des commandes envoyées et dépile à chaque `OK`/`ERR` (les lignes `EVT` ne dépilent rien). Si le JSON est invalide ou incomplet, la donnée brute est affichée pour ne perdre aucune information. Limite connue : un serveur qui sauterait une réponse décalerait la file (la RFC impose une réponse par commande).

**Couleurs** (ANSI, dans `client-cli` uniquement, pour que `client-core` reste réutilisable) : chat en bleu, autres événements et connexion réussie en vert, réponses à `ATTACK` en rouge, erreurs et connexion perdue en jaune, titre de `LOOK` en cyan gras. Les couleurs sont coupées si la sortie est redirigée ou si `NO_COLOR` est définie.

**Architecture.** Deux threads : le thread principal lit le clavier et envoie les commandes ; un thread d'écoute lit le socket et affiche les messages du serveur (et envoie le `LOOK` automatique après un `MOVE` réussi, par son propre clone du socket), ce qui garde le client réactif aux lignes `EVT` asynchrones. `parse_line` et `translate` sont des fonctions pures couvertes par des tests unitaires.

### Client GUI (`client-gui`)

Réalisé avec [egui/eframe](https://github.com/emilk/egui) 0.37.

```sh
make run-client-gui                    # serveur par défaut : 127.0.0.1:7878
make run-client-gui ADDR=hôte:port     # autre serveur
```

**Écrans.** *Connexion :* adresse du serveur et pseudo ; un pseudo déjà pris (`ERR 201`) ou une adresse injoignable s'affiche en rouge, et on peut réessayer sans relancer. *Jeu :*

| Zone | Contenu |
|---|---|
| Centre, haut | vue « Game Boy » de la salle : portes, objets, PNJ, autres joueurs, dialogue |
| Centre, bas | chat en trois onglets (Global, Salle, Groupe), séparé du journal |
| Gauche | la salle : sorties (`MOVE`), joueurs, objets (`TAKE`), PNJ (`TALK`, `ATTACK`, et `QUEST <pnj>` pour les donneurs de quête) |
| Droite | inventaire, avec un bouton `DROP` par objet |
| Haut | `LOOK`, `STATUS`, `QUESTS`, `WHO`, `QUIT`, compteurs de joueurs, actions de groupe |
| Bas | journal (réponses, erreurs, événements) et champ de commandes brutes |

**Vue Game Boy.** La salle est dessinée dans l'esprit du Game Boy d'origine (palette à 4 verts), au thème de *La Légende de Brumeval*. La scène est calculée dans une image de 192×160 pixels, puis agrandie en « plus proche voisin » pour remplir l'espace avec des pixels nets. Aucun fichier d'image : les sprites 16×16 sont des tableaux de texte (`client-gui/src/sprites.rs`) et le rendu est dans `client-gui/src/view.rs`.

- Un décor par salle, déduit de l'id (place pavée avec fontaine, auberge en parquet, moulin, pont de pierre sur l'eau qui ondule, lisière d'arbres, grotte sombre, clairière aux menhirs, forge avec foyer qui scintille). La brume dérive sur les lieux de plein air.
- Sprites dédiés pour les principaux PNJ et objets ; silhouettes génériques pour tout autre PNJ, objet ou joueur.
- Disposition stable (le serveur ne donne aucune coordonnée) : une sortie `north`, `south`, `east` ou `west` devient une porte sur le mur correspondant, toute autre direction un escalier. Le joueur est au centre ; objets, PNJ et autres joueurs sont placés à partir d'un hash de leur id.

Cliquer sur une porte envoie `MOVE`, sur un objet `TAKE`, sur un PNJ `TALK`. La réponse à `TALK` s'affiche dans une boîte de dialogue en bas de la vue.

**Fonctionnement.**
- Deux threads réseau (lecture et écriture) parlent à l'interface par des canaux `mpsc` ; la lecture réveille l'interface avec `request_repaint()`, qui reste ainsi réactive pendant les événements asynchrones.
- Comme dans le CLI, une file des commandes envoyées (`pending`) indique à quelle commande répond chaque `OK`/`ERR`.
- La salle est rafraîchie par un `LOOK` automatique après `MOVE`, `TAKE`, `DROP` et sur `EVT ROOM PRESENCE`.
- Les noms affichés viennent du serveur (`item_details` / `npc_details` de `LOOK`) et sont mémorisés pour l'inventaire ; à défaut, ils sont dérivés de l'id. Les ids restent utilisés dans les commandes (survol pour les voir). Les PNJ hostiles (⚔) et donneurs de quête (❗) sont signalés.

**Limite connue :** pas de compteur de messages non lus par onglet de chat.

## Tests

`cargo test --workspace` lance les tests unitaires (validation du monde, toutes les commandes, combat, quêtes, groupes, limites, logs côté serveur ; analyse des lignes, traduction des commandes et mise en forme des réponses côté clients). Pour le reste, lancez le serveur et deux clients (`make run-client`, ou `nc localhost 7878`).

**Multijoueur :** connectez `alice` et `bob` : chacun reçoit `EVT STATS`, et `alice` voit `EVT ROOM PRESENCE ENTER bob`. Essayez ensuite `WHO`, `CHAT ROOM salut`, `MOVE north` (alice voit `PRESENCE LEAVE`), `TAKE epee` / `DROP epee`, `GROUP CREATE g1` / `GROUP INVITE bob` / `GROUP JOIN alice`. Fermer le terminal de bob envoie `GROUP LEAVE`, `PRESENCE LEAVE` et `STATS` à alice.

**Combat :** depuis la place, `MOVE north`, `MOVE east` (moulin), puis `ATTACK gobelins` 3 fois : `combat`, `combat`, `victory`. Vérifiez `STATUS`, `DEFEND`, `FLEE`, et `MOVE` refusé avec `302`. Les gobelins reviennent après 60 s (`EVT ROOM NPC RESPAWN`). Mourir face au loup donne `EVT PLAYER RESPAWN room.place hp=50`.

**Quêtes :** à la forge (`MOVE south` depuis la place), `QUEST brenna` accepte `quest.minerai`. Tuez le loup (grotte, à l'est de la lisière), `TAKE minerai`, puis `QUEST brenna` : `completed`, bouclier dans `INVENTORY`. Un nouveau `QUEST brenna` donne `quest.moulin` : tuer les gobelins envoie `EVT PLAYER QUEST`, et `QUEST brenna` la termine. `QUESTS` liste les deux.

## Contributions du groupe

| Membre | Responsabilités |
|---|---|
| jerecaba | Conception du monde et `data/world.json` ; chargement et validation du monde ; modèles ; LOOK, MOVE, TAKE, DROP, INVENTORY, USE_ITEM, TALK ; combat (ATTACK, DEFEND, FLEE, STATUS, mort et réapparition, réapparition des PNJ) ; quêtes (QUEST, QUESTS) ; journalisation JSON ; validation des pseudos, du chat et de l'encodage ; limites de débit (413, 429, 503, connexions par IP) ; `EVT STATS` ; sections du README. |
| fdedieu | Serveur TCP et threads clients ; découpage et répartition des commandes ; `Outcome` et diffusion des événements ; CONNECT, QUIT, WHO, CHAT ; commandes GROUP ; nettoyage à la déconnexion ; section Implémentation du protocole. |
| gematura | `client-core` (analyse des lignes, mise en forme des réponses) ; client CLI (traduction des commandes, couleurs, boucle à deux threads) ; client GUI (écrans egui, vue Game Boy de la salle, onglets de chat, inventaire et actions de groupe) ; sections client du README. |

## Ressources

- RFC 42TAP : `rfc/protocol-rfc.html` (dans ce dépôt)
- [The Rust Programming Language](https://doc.rust-lang.org/book/), chapitre 16 « Fearless Concurrency » (threads, `Mutex`, canaux)
- [Bibliothèque standard Rust : `std::net`](https://doc.rust-lang.org/std/net/index.html) et [`std::sync::mpsc`](https://doc.rust-lang.org/std/sync/mpsc/index.html)
- [Documentation de serde_json](https://docs.rs/serde_json)
- [Multi-user dungeon (Wikipédia)](https://fr.wikipedia.org/wiki/Multi-user_dungeon)
- [Manuel de jq](https://jqlang.github.io/jq/manual/), utilisé pour lire les logs JSON
- [egui / eframe](https://github.com/emilk/egui) et sa [documentation](https://docs.rs/egui), utilisés pour le client GUI

**Utilisation de l'IA.** jerecaba a utilisé Claude (Claude Code) pour relire le code par rapport à la RFC et au sujet, expliquer des notions de Rust, écrire des tests, implémenter une partie du gameplay, des logs et de l'anti-abus, et rédiger le README. Chaque changement a été relu et testé avant d'être commité.

gematura a utilisé Claude (Claude Code) comme tuteur pour les clients : explication d'egui/eframe et de notions de Rust (canaux, threads), relecture du code CLI et GUI, aide à l'écriture d'une partie du GUI, de la mise en forme des réponses et des tests. Chaque changement a été relu, exécuté et testé avant d'être commité.
