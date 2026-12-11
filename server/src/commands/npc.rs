use serde::Serialize;

use crate::commands::lookup::find_resource;
use crate::models::game_states::GameState;
use crate::logger::log;
use serde_json::json;
use crate::outcome::Outcome;

// Réponse de TALK, au format du sujet (section Protocol Implementation)
#[derive(Serialize)]
pub struct TalkResponse {
    pub npc: String,
    pub dialogue: String,
}

// =========== TALK ===========

pub fn handle_talk(username: &str, args: &str, game_state: &mut GameState) -> Outcome {
    if args.trim().is_empty() {
        return Outcome::err(400, "BAD_SYNTAX");
    }
    let room_id = match game_state.players.get(username) {
        Some(player) => player.current_room.clone(),
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    };

    // Seuls les PNJ vivants de la salle peuvent répondre
    let room = match game_state.world.locations.get(&room_id) {
        Some(room) => room,
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    };
    let mut candidates: Vec<(String, String)> = Vec::new();
    for npc_id in &room.npcs {
        if let Some(npc) = game_state.world.npcs.get(npc_id) {
            if npc.is_alive() {
                candidates.push((npc.id.clone(), npc.name.clone()));
            }
        }
    }
    let npc_id = match find_resource(args, &candidates) {
        Some(npc_id) => npc_id,
        None => return Outcome::err(404, "NPC_NOT_FOUND"),
    };

    let npc = match game_state.world.npcs.get_mut(&npc_id) {
        Some(npc) => npc,
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    };

    // Chaque joueur fait défiler les répliques à son rythme, puis on recommence au début
    let line = if npc.dialogue.is_empty() {
        String::from("...")
    } else {
        let index = npc.talk_index.entry(username.to_string()).or_insert(0);
        let line = npc.dialogue[*index % npc.dialogue.len()].clone();
        *index = (*index + 1) % npc.dialogue.len();
        line
    };
    log("INFO", "npc_talk", json!({"player": username, "npc": npc_id}));

    let response = TalkResponse {
        npc: npc_id,
        dialogue: line,
    };
    match serde_json::to_string(&response) {
        Ok(json) => Outcome::ok(json),
        Err(_) => Outcome::err(500, "INTERNAL_ERROR"),
    }
}


// =========== Tests ===========
#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_utils::state_with;
    use std::time::{Duration, Instant};

    fn dialogue(outcome: &Outcome) -> serde_json::Value {
        let data = outcome.response.trim_end().strip_prefix("OK ").unwrap();
        serde_json::from_str(data).unwrap()
    }

    #[test]
    fn talk_fait_defiler_les_repliques() {
        let mut state = state_with(&[("alice", "room.forge")]);
        let first = dialogue(&handle_talk("alice", "brenna", &mut state));
        assert_eq!(first["npc"], "npc.brenna");
        assert_eq!(first["dialogue"], "Une lame ne vaut rien sans un bon métal, voyageur.");
        let second = dialogue(&handle_talk("alice", "Brenna", &mut state));
        assert_ne!(first["dialogue"], second["dialogue"]);
        // Brenna a 3 répliques : la 4e revient à la première
        handle_talk("alice", "brenna", &mut state);
        let fourth = dialogue(&handle_talk("alice", "brenna", &mut state));
        assert_eq!(fourth["dialogue"], first["dialogue"]);
    }

    #[test]
    fn talk_chaque_joueur_a_son_rythme() {
        let mut state = state_with(&[("alice", "room.forge"), ("bob", "room.forge")]);
        let a1 = dialogue(&handle_talk("alice", "brenna", &mut state));
        handle_talk("alice", "brenna", &mut state);
        let b1 = dialogue(&handle_talk("bob", "brenna", &mut state));
        assert_eq!(a1["dialogue"], b1["dialogue"]);
    }

    #[test]
    fn talk_pnj_absent_ou_mort() {
        let mut state = state_with(&[("alice", "room.place"), ("bob", "room.grotte")]);
        assert_eq!(handle_talk("alice", "brenna", &mut state).response, "ERR 404 NPC_NOT_FOUND\n");
        state.world.npcs.get_mut("npc.loup").unwrap().respawn_at = Some(Instant::now() + Duration::from_secs(300));
        assert_eq!(handle_talk("bob", "loup", &mut state).response, "ERR 404 NPC_NOT_FOUND\n");
    }

    #[test]
    fn talk_sans_argument() {
        let mut state = state_with(&[("alice", "room.place")]);
        assert_eq!(handle_talk("alice", "", &mut state).response, "ERR 400 BAD_SYNTAX\n");
    }
}
