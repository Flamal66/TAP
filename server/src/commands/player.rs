use serde::Serialize;
use std::collections::HashMap;

use crate::commands::combat::combat_of;
use crate::models::game_states::GameState;
use crate::logger::log;
use serde_json::json;
use crate::outcome::{Outcome, Target};

// =========== Réponse de LOOK ===========
// Les champs room, players, items et npcs sont ceux de la RFC.
// item_details et npc_details sont nos ajouts (section Protocol Implementation)

#[derive(Serialize)]
pub struct RoomInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub exits: HashMap<String, String>,
}

#[derive(Serialize)]
pub struct ItemDetails {
    pub id: String,
    pub name: String,
}

#[derive(Serialize)]
pub struct NpcDetails {
    pub id: String,
    pub name: String,
    pub hostile: bool,
    pub quest_giver: bool,
}

#[derive(Serialize)]
pub struct LookResponse {
    pub room: RoomInfo,
    pub players: Vec<String>,
    pub items: Vec<String>,
    pub npcs: Vec<String>,
    pub item_details: Vec<ItemDetails>,
    pub npc_details: Vec<NpcDetails>,
}

// Directions acceptées par MOVE : abréviation -> nom complet
const DIRECTIONS: [(&str, &str); 6] = [
    ("n", "north"),
    ("s", "south"),
    ("e", "east"),
    ("w", "west"),
    ("u", "up"),
    ("d", "down"),
];

// =========== LOOK ===========

pub fn handle_look(username: &str, game_state: &mut GameState) -> Outcome {
    let room_id = match game_state.players.get(username) {
        Some(player) => player.current_room.clone(),
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    };

    let world = &game_state.world;
    let room = match world.locations.get(&room_id) {
        Some(room) => room,
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    };

    // Joueurs présents dans la salle, triés pour avoir toujours le même ordre
    let mut players: Vec<String> = game_state
        .players
        .values()
        .filter(|player| player.current_room == room_id)
        .map(|player| player.username.clone())
        .collect();
    players.sort();

    let mut item_details: Vec<ItemDetails> = Vec::new();
    for item_id in &room.items {
        if let Some(item) = world.items.get(item_id) {
            item_details.push(ItemDetails {
                id: item.id.clone(),
                name: item.name.clone(),
            });
        }
    }

    // Seuls les PNJ vivants sont visibles
    let mut npcs: Vec<String> = Vec::new();
    let mut npc_details: Vec<NpcDetails> = Vec::new();
    for npc_id in &room.npcs {
        if let Some(npc) = world.npcs.get(npc_id) {
            if !npc.is_alive() {
                continue;
            }
            npcs.push(npc.id.clone());
            npc_details.push(NpcDetails {
                id: npc.id.clone(),
                name: npc.name.clone(),
                hostile: npc.hostile,
                quest_giver: world.quests.iter().any(|quest| quest.giver == npc.id),
            });
        }
    }

    let look_response = LookResponse {
        room: RoomInfo {
            id: room.id.clone(),
            name: room.name.clone(),
            description: room.description.clone(),
            exits: room.exits.clone(),
        },
        players,
        items: room.items.clone(),
        npcs,
        item_details,
        npc_details,
    };

    match serde_json::to_string(&look_response) {
        Ok(json) => Outcome::ok(json),
        Err(_) => Outcome::err(500, "INTERNAL_ERROR"),
    }
}

// =========== MOVE ===========

pub fn handle_move(username: &str, args: &str, game_state: &mut GameState) -> Outcome {
    let direction = args.trim().to_lowercase();
    if direction.is_empty() {
        return Outcome::err(400, "BAD_SYNTAX");
    }

    // Abréviation (n, s, e, w, u, d) -> nom complet
    let mut direction = direction.as_str();
    for (short, full) in DIRECTIONS {
        if direction == short {
            direction = full;
        }
    }

    let old_room = match game_state.players.get(username) {
        Some(player) => player.current_room.clone(),
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    };
    // On quitte un combat avec FLEE, pas avec MOVE
    if combat_of(game_state, username).is_some() {
        return Outcome::err(302, "IN_COMBAT");
    }

    // Une direction inconnue est traitée comme une sortie absente
    let new_room = match game_state
        .world
        .locations
        .get(&old_room)
        .and_then(|room| room.exits.get(direction))
    {
        Some(new_room) => new_room.clone(),
        None => return Outcome::err(301, "NO_EXIT"),
    };

    if let Some(player) = game_state.players.get_mut(username) {
        player.current_room = new_room.clone();
    }
    log("INFO", "player_moved", json!({"player": username, "from": old_room, "to": new_room}));

    // Le joueur n'est plus dans l'ancienne salle : Room suffit pour LEAVE
    Outcome::ok(format!("room={}", new_room))
        .with_event(
            Target::Room(old_room),
            format!("ROOM PRESENCE LEAVE {}", username),
        )
        .with_event(
            Target::RoomExcept {
                room: new_room,
                except: username.to_string(),
            },
            format!("ROOM PRESENCE ENTER {}", username),
        )
}

// =========== Tests ===========
#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_utils::state_with;
    use std::time::{Duration, Instant};

    // Extrait le JSON d'une réponse "OK {...}\n"
    fn json(outcome: &Outcome) -> serde_json::Value {
        let data = outcome.response.trim_end().strip_prefix("OK ").unwrap();
        serde_json::from_str(data).unwrap()
    }

    #[test]
    fn look_salle_reelle() {
        let mut state = state_with(&[("alice", "room.place"), ("bob", "room.place"), ("carl", "room.forge")]);
        let v = json(&handle_look("alice", &mut state));
        assert_eq!(v["room"]["id"], "room.place");
        assert_eq!(v["room"]["exits"]["north"], "room.auberge");
        // Seulement les joueurs de la salle
        assert_eq!(v["players"], serde_json::json!(["alice", "bob"]));
        assert_eq!(v["npcs"], serde_json::json!(["npc.ancienne"]));
        assert_eq!(v["npc_details"][0]["name"], "L'Ancienne");
        assert_eq!(v["npc_details"][0]["quest_giver"], false);
    }

    #[test]
    fn look_objets_et_donneur_de_quete() {
        let mut state = state_with(&[("alice", "room.auberge"), ("bob", "room.forge")]);
        let v = json(&handle_look("alice", &mut state));
        assert_eq!(v["items"], serde_json::json!(["item.epee"]));
        assert_eq!(v["item_details"][0]["name"], "Épée rouillée");
        let v = json(&handle_look("bob", &mut state));
        assert_eq!(v["npc_details"][0]["quest_giver"], true);
    }

    #[test]
    fn look_cache_un_ennemi_mort() {
        let mut state = state_with(&[("alice", "room.grotte")]);
        state.world.npcs.get_mut("npc.loup").unwrap().respawn_at = Some(Instant::now() + Duration::from_secs(300));
        let v = json(&handle_look("alice", &mut state));
        assert_eq!(v["npcs"], serde_json::json!([]));
    }

    #[test]
    fn toute_commande_fait_reapparaitre_un_ennemi() {
        let mut state = state_with(&[("alice", "room.grotte")]);
        let loup = state.world.npcs.get_mut("npc.loup").unwrap();
        loup.hp = 0;
        loup.respawn_at = Some(Instant::now());
        // MOVE sans LOOK : la réapparition se fait quand même, dans check_command
        crate::commands::check_command("MOVE west", "alice", &mut state);
        crate::commands::check_command("MOVE east", "alice", &mut state);
        assert_eq!(state.world.npcs["npc.loup"].hp, 80);
        let v = json(&handle_look("alice", &mut state));
        assert_eq!(v["npcs"], serde_json::json!(["npc.loup"]));
        assert_eq!(state.world.npcs["npc.loup"].hp, 80);
    }

    #[test]
    fn move_et_evenements() {
        let mut state = state_with(&[("alice", "room.place")]);
        let outcome = handle_move("alice", "north", &mut state);
        assert_eq!(outcome.response, "OK room=room.auberge\n");
        assert_eq!(state.players["alice"].current_room, "room.auberge");
        assert_eq!(outcome.events.len(), 2);
        assert_eq!(outcome.events[0].target, Target::Room("room.place".to_string()));
        assert_eq!(outcome.events[0].line, "EVT ROOM PRESENCE LEAVE alice\n");
        assert_eq!(
            outcome.events[1].target,
            Target::RoomExcept { room: "room.auberge".to_string(), except: "alice".to_string() }
        );
        assert_eq!(outcome.events[1].line, "EVT ROOM PRESENCE ENTER alice\n");
    }

    #[test]
    fn move_abreviation_et_majuscules() {
        let mut state = state_with(&[("alice", "room.place")]);
        assert_eq!(handle_move("alice", "S", &mut state).response, "OK room=room.forge\n");
        assert_eq!(handle_move("alice", "EAST", &mut state).response, "OK room=room.clairiere\n");
    }

    #[test]
    fn move_sans_sortie() {
        let mut state = state_with(&[("alice", "room.place")]);
        assert_eq!(handle_move("alice", "west", &mut state).response, "ERR 301 NO_EXIT\n");
        assert_eq!(handle_move("alice", "nordouest", &mut state).response, "ERR 301 NO_EXIT\n");
        // Le joueur n'a pas bougé et aucun événement n'est produit
        assert_eq!(state.players["alice"].current_room, "room.place");
        assert!(handle_move("alice", "west", &mut state).events.is_empty());
    }

    #[test]
    fn move_sans_direction() {
        let mut state = state_with(&[("alice", "room.place")]);
        assert_eq!(handle_move("alice", "", &mut state).response, "ERR 400 BAD_SYNTAX\n");
    }
}
