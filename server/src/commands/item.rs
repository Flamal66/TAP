use crate::commands::combat::MAX_HP;
use crate::commands::lookup::find_resource;
use crate::models::game_states::GameState;
use crate::logger::log;
use serde_json::json;
use crate::outcome::{Event, Outcome, Target};

// Nombre maximum d'objets dans un inventaire (section Protocol Implementation)
pub const INVENTORY_LIMIT: usize = 20;

// Associe chaque ID d'une liste à son nom affiché, pour find_resource
fn with_names(ids: &[String], game_state: &GameState) -> Vec<(String, String)> {
    let mut candidates: Vec<(String, String)> = Vec::new();
    for id in ids {
        if let Some(item) = game_state.world.items.get(id) {
            candidates.push((id.clone(), item.name.clone()));
        }
    }
    candidates
}

// =========== TAKE ===========

pub fn handle_take(username: &str, args: &str, game_state: &mut GameState) -> Outcome {
    if args.trim().is_empty() {
        return Outcome::err(400, "BAD_SYNTAX");
    }
    let (room_id, carried) = match game_state.players.get(username) {
        Some(player) => (player.current_room.clone(), player.inventory.items.len()),
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    };

    let room = match game_state.world.locations.get(&room_id) {
        Some(room) => room,
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    };

    let item_id = match find_resource(args, &with_names(&room.items, game_state)) {
        Some(item_id) => item_id,
        None => return Outcome::err(404, "ITEM_NOT_FOUND"),
    };

    // Un ennemi vivant garde les objets de sa salle
    let guarded = room.npcs.iter().any(|npc_id| {
        game_state
            .world
            .npcs
            .get(npc_id)
            .is_some_and(|npc| npc.hostile && npc.is_alive())
    });
    if guarded {
        return Outcome::err(411, "ITEM_GUARDED");
    }
    if carried >= INVENTORY_LIMIT {
        return Outcome::err(410, "INVENTORY_FULL");
    }

    // L'objet passe de la salle à l'inventaire : il n'existe toujours qu'une fois
    if let Some(room) = game_state.world.locations.get_mut(&room_id) {
        room.items.retain(|id| *id != item_id);
    }
    if let Some(player) = game_state.players.get_mut(username) {
        player.inventory.items.push(item_id.clone());
    }
    log("INFO", "item_taken", json!({"player": username, "item": item_id, "room": room_id}));

    Outcome::ok(format!("taken={}", item_id)).with_event(
        Target::RoomExcept {
            room: room_id,
            except: username.to_string(),
        },
        format!("ROOM ITEM TAKEN {} {}", username, item_id),
    )
}

// =========== DROP ===========

pub fn handle_drop(username: &str, args: &str, game_state: &mut GameState) -> Outcome {
    if args.trim().is_empty() {
        return Outcome::err(400, "BAD_SYNTAX");
    }
    let (room_id, inventory) = match game_state.players.get(username) {
        Some(player) => (player.current_room.clone(), player.inventory.items.clone()),
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    };

    let item_id = match find_resource(args, &with_names(&inventory, game_state)) {
        Some(item_id) => item_id,
        None => return Outcome::err(404, "ITEM_NOT_IN_INVENTORY"),
    };

    // L'objet passe de l'inventaire à la salle
    if let Some(player) = game_state.players.get_mut(username) {
        player.inventory.items.retain(|id| *id != item_id);
    }
    match game_state.world.locations.get_mut(&room_id) {
        Some(room) => room.items.push(item_id.clone()),
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    }
    log("INFO", "item_dropped", json!({"player": username, "item": item_id, "room": room_id}));

    Outcome::ok(format!("dropped={}", item_id)).with_event(
        Target::RoomExcept {
            room: room_id,
            except: username.to_string(),
        },
        format!("ROOM ITEM DROPPED {} {}", username, item_id),
    )
}

// =========== USE_ITEM ===========

// Soigne de effect.heal PV (sans dépasser MAX_HP), puis l'objet disparaît du monde
pub fn handle_use_item(username: &str, args: &str, game_state: &mut GameState) -> Outcome {
    if args.trim().is_empty() {
        return Outcome::err(400, "BAD_SYNTAX");
    }
    let inventory = match game_state.players.get(username) {
        Some(player) => player.inventory.items.clone(),
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    };
    let item_id = match find_resource(args, &with_names(&inventory, game_state)) {
        Some(item_id) => item_id,
        None => return Outcome::err(404, "ITEM_NOT_IN_INVENTORY"),
    };
    let heal = match game_state.world.items.get(&item_id).and_then(|item| item.heal) {
        Some(heal) => heal,
        None => return Outcome::err(407, "ITEM_NOT_USABLE"),
    };

    let player = match game_state.players.get_mut(username) {
        Some(player) => player,
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    };
    player.inventory.items.retain(|id| *id != item_id);
    player.health = (player.health + heal).min(MAX_HP);
    log("INFO", "item_used", json!({"player": username, "item": item_id, "hp": player.health}));

    Outcome::ok(serde_json::json!({"used": item_id, "hp": player.health, "max_hp": MAX_HP}).to_string())
}

// =========== INVENTORY ===========

// Format de la RFC : OK ["item.a", "item.b"]
pub fn handle_inventory(username: &str, game_state: &GameState) -> Outcome {
    let items = match game_state.players.get(username) {
        Some(player) => &player.inventory.items,
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    };
    match serde_json::to_string(items) {
        Ok(json) => Outcome::ok(json),
        Err(_) => Outcome::err(500, "INTERNAL_ERROR"),
    }
}

// =========== Déconnexion ===========

// Dépose tout l'inventaire du joueur dans sa salle, pour que les objets
// (instances uniques) ne disparaissent pas du monde quand il se déconnecte.
// Renvoie les événements ITEM DROPPED à diffuser aux joueurs de la salle
pub fn drop_inventory(username: &str, game_state: &mut GameState) -> Vec<Event> {
    let mut events: Vec<Event> = Vec::new();
    let (room_id, items) = match game_state.players.get_mut(username) {
        Some(player) => (
            player.current_room.clone(),
            std::mem::take(&mut player.inventory.items),
        ),
        None => return events,
    };
    let room = match game_state.world.locations.get_mut(&room_id) {
        Some(room) => room,
        None => return events,
    };

    for item_id in items {
        log("INFO", "item_dropped", json!({"player": username, "item": item_id, "room": room_id, "reason": "disconnect"}));
        room.items.push(item_id.clone());
        events.push(Event {
            target: Target::Room(room_id.clone()),
            line: format!("EVT ROOM ITEM DROPPED {} {}\n", username, item_id),
        });
    }
    events
}

// =========== Tests ===========
#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_utils::state_with;
    use std::time::{Duration, Instant};

    #[test]
    fn take_par_nom_puis_inventory() {
        let mut state = state_with(&[("alice", "room.auberge"), ("bob", "room.auberge")]);
        let outcome = handle_take("alice", "épée rouillée", &mut state);
        assert_eq!(outcome.response, "OK taken=item.epee\n");
        assert_eq!(
            outcome.events[0].target,
            Target::RoomExcept { room: "room.auberge".to_string(), except: "alice".to_string() }
        );
        assert_eq!(outcome.events[0].line, "EVT ROOM ITEM TAKEN alice item.epee\n");
        // L'objet a quitté la salle et ne peut plus être pris par bob
        assert!(state.world.locations["room.auberge"].items.is_empty());
        assert_eq!(handle_take("bob", "epee", &mut state).response, "ERR 404 ITEM_NOT_FOUND\n");
        assert_eq!(handle_inventory("alice", &state).response, "OK [\"item.epee\"]\n");
        assert_eq!(handle_inventory("bob", &state).response, "OK []\n");
    }

    #[test]
    fn drop_puis_un_autre_joueur_le_prend() {
        let mut state = state_with(&[("alice", "room.auberge"), ("bob", "room.place")]);
        handle_take("alice", "item.epee", &mut state);
        state.players.get_mut("alice").unwrap().current_room = "room.place".to_string();
        let outcome = handle_drop("alice", "EPEE", &mut state);
        assert_eq!(outcome.response, "OK dropped=item.epee\n");
        assert_eq!(outcome.events[0].line, "EVT ROOM ITEM DROPPED alice item.epee\n");
        assert_eq!(state.world.locations["room.place"].items, vec!["item.epee".to_string()]);
        assert_eq!(handle_take("bob", "epee", &mut state).response, "OK taken=item.epee\n");
    }

    #[test]
    fn drop_objet_non_porte() {
        let mut state = state_with(&[("alice", "room.auberge")]);
        assert_eq!(handle_drop("alice", "epee", &mut state).response, "ERR 404 ITEM_NOT_IN_INVENTORY\n");
    }

    #[test]
    fn take_garde_par_le_loup() {
        let mut state = state_with(&[("alice", "room.grotte")]);
        assert_eq!(handle_take("alice", "minerai", &mut state).response, "ERR 411 ITEM_GUARDED\n");
        // Loup vaincu : le minerai peut être pris
        state.world.npcs.get_mut("npc.loup").unwrap().respawn_at = Some(Instant::now() + Duration::from_secs(300));
        assert_eq!(handle_take("alice", "minerai", &mut state).response, "OK taken=item.minerai\n");
    }

    #[test]
    fn take_inventaire_plein() {
        let mut state = state_with(&[("alice", "room.auberge")]);
        state.players.get_mut("alice").unwrap().inventory.items = vec!["item.x".to_string(); INVENTORY_LIMIT];
        assert_eq!(handle_take("alice", "epee", &mut state).response, "ERR 410 INVENTORY_FULL\n");
    }

    #[test]
    fn deconnexion_depose_l_inventaire() {
        let mut state = state_with(&[("alice", "room.auberge")]);
        handle_take("alice", "epee", &mut state);
        let events = drop_inventory("alice", &mut state);
        assert!(state.players["alice"].inventory.items.is_empty());
        assert_eq!(state.world.locations["room.auberge"].items, vec!["item.epee".to_string()]);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].target, Target::Room("room.auberge".to_string()));
        assert_eq!(events[0].line, "EVT ROOM ITEM DROPPED alice item.epee\n");
        // Inventaire vide : aucun événement
        assert!(drop_inventory("alice", &mut state).is_empty());
    }

    #[test]
    fn take_et_drop_sans_argument() {
        let mut state = state_with(&[("alice", "room.auberge")]);
        assert_eq!(handle_take("alice", "", &mut state).response, "ERR 400 BAD_SYNTAX\n");
        assert_eq!(handle_drop("alice", " ", &mut state).response, "ERR 400 BAD_SYNTAX\n");
    }

    #[test]
    fn use_item_soigne_et_consomme() {
        let mut state = state_with(&[("alice", "room.place")]);
        let alice = state.players.get_mut("alice").unwrap();
        alice.health = 80;
        alice.inventory.items = vec!["item.herbes".into(), "item.epee".into()];
        // 80 + 30 plafonné à 100
        assert_eq!(handle_use_item("alice", "herbes de soin", &mut state).response, "OK {\"hp\":100,\"max_hp\":100,\"used\":\"item.herbes\"}\n");
        assert_eq!(state.players["alice"].inventory.items, vec!["item.epee".to_string()]);
        assert_eq!(handle_use_item("alice", "herbes", &mut state).response, "ERR 404 ITEM_NOT_IN_INVENTORY\n");
        assert_eq!(handle_use_item("alice", "epee", &mut state).response, "ERR 407 ITEM_NOT_USABLE\n");
        assert_eq!(handle_use_item("alice", "", &mut state).response, "ERR 400 BAD_SYNTAX\n");
    }
}
