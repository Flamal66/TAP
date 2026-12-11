// Quêtes : QUEST <npc> et QUESTS (règles dans docs/world-design.md, « Quest rules »)
//
// - Une quête est globale : le premier joueur qui la termine la clôt pour tous.
// - Premier QUEST <npc> : la quête devient active pour ce joueur (Quest.active_for).
// - QUEST <npc> suivant : si l'objectif est rempli, la quête est terminée et la récompense
//   va dans l'inventaire, sinon on renvoie la progression.
//   deliver : avoir l'objet sur soi (il disparaît du monde).
//   defeat  : avoir porté le coup fatal pendant que la quête était active (Quest.defeated_by,
//             rempli par ATTACK dans combat.rs).

use serde_json::json;

use crate::commands::item::INVENTORY_LIMIT;
use crate::commands::lookup::find_resource;
use crate::models::game_states::GameState;
use crate::logger::log;
use crate::models::quest::Quest;
use crate::outcome::Outcome;
use crate::world_loader::Objective;

// "1/1" si l'objectif est rempli par ce joueur, sinon "0/1"
pub fn progress(quest: &Quest, state: &GameState, username: &str) -> &'static str {
    let done = match &quest.objective {
        Objective::Deliver { item } => state
            .players
            .get(username)
            .is_some_and(|player| player.inventory.items.contains(item)),
        Objective::Defeat { .. } => quest.defeated_by.iter().any(|name| name == username),
    };
    if done { "1/1" } else { "0/1" }
}

// =========== QUEST ===========

pub fn handle_quest(username: &str, args: &str, state: &mut GameState) -> Outcome {
    if args.trim().is_empty() {
        return Outcome::err(400, "BAD_SYNTAX");
    }
    let room_id = match state.players.get(username) {
        Some(player) => player.current_room.clone(),
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    };

    // Le donneur doit être un PNJ vivant de la salle, comme pour TALK
    let room = match state.world.locations.get(&room_id) {
        Some(room) => room,
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    };
    let candidates: Vec<(String, String)> = room
        .npcs
        .iter()
        .filter_map(|id| state.world.npcs.get(id))
        .filter(|npc| npc.is_alive())
        .map(|npc| (npc.id.clone(), npc.name.clone()))
        .collect();
    let npc_id = match find_resource(args, &candidates) {
        Some(npc_id) => npc_id,
        None => return Outcome::err(404, "NPC_NOT_FOUND"),
    };

    // Première quête non terminée de ce PNJ, dans l'ordre du fichier
    let index = match state.world.quests.iter().position(|q| q.giver == npc_id && !q.completed) {
        Some(index) => index,
        None => return Outcome::err(406, "NO_QUEST_AVAILABLE"),
    };
    let quest = &state.world.quests[index];
    let (quest_id, description, reward) = (quest.id.clone(), quest.description.clone(), quest.reward.clone());
    let reply = |status: &str, progress: &str| {
        Outcome::ok(
            json!({
                "quest_id": quest_id,
                "description": description,
                "reward": reward,
                "status": status,
                "progress": progress,
            })
            .to_string(),
        )
    };

    // Premier appel : le joueur accepte la quête
    if !quest.active_for.iter().any(|name| name == username) {
        let progress = progress(quest, state, username);
        state.world.quests[index].active_for.push(username.to_string());
        log("INFO", "quest_accepted", json!({"player": username, "quest": quest_id}));
        return reply("active", progress);
    }

    if progress(quest, state, username) == "0/1" {
        return reply("active", "0/1");
    }

    // Objectif rempli : l'objet livré disparaît, la récompense arrive dans l'inventaire
    let inventory = match state.players.get_mut(username) {
        Some(player) => &mut player.inventory.items,
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    };
    // deliver échange un objet contre un autre : seul defeat peut remplir l'inventaire
    match &state.world.quests[index].objective {
        Objective::Deliver { item } => inventory.retain(|id| id != item),
        Objective::Defeat { .. } if inventory.len() >= INVENTORY_LIMIT => {
            return Outcome::err(410, "INVENTORY_FULL");
        }
        Objective::Defeat { .. } => {}
    }
    inventory.push(reward.clone());
    state.world.quests[index].completed = true;
    log("INFO", "quest_completed", json!({"player": username, "quest": quest_id, "reward": reward}));
    reply("completed", "1/1")
}

// =========== QUESTS ===========

// Quêtes acceptées par le joueur, actives ou terminées (par lui ou par un autre)
pub fn handle_quests(username: &str, state: &GameState) -> Outcome {
    let list: Vec<serde_json::Value> = state
        .world
        .quests
        .iter()
        .filter(|quest| quest.active_for.iter().any(|name| name == username))
        .map(|quest| {
            let (status, progress) = if quest.completed {
                ("completed", "1/1")
            } else {
                ("active", progress(quest, state, username))
            };
            json!({"quest_id": quest.id, "status": status, "progress": progress})
        })
        .collect();
    Outcome::ok(serde_json::Value::from(list).to_string())
}

// =========== Tests ===========
#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::combat::handle_attack;
    use crate::commands::test_utils::state_with;

    fn json(outcome: &Outcome) -> serde_json::Value {
        let data = outcome.response.trim_end().strip_prefix("OK ").unwrap();
        serde_json::from_str(data).unwrap()
    }

    #[test]
    fn livrer_le_minerai() {
        let mut state = state_with(&[("alice", "room.forge")]);
        let v = json(&handle_quest("alice", "brenna", &mut state));
        assert_eq!((v["quest_id"].clone(), v["status"].clone(), v["progress"].clone()), ("quest.minerai".into(), "active".into(), "0/1".into()));
        // Sans le minerai : toujours active
        assert_eq!(json(&handle_quest("alice", "brenna", &mut state))["status"], "active");

        state.players.get_mut("alice").unwrap().inventory.items.push("item.minerai".into());
        let v = json(&handle_quest("alice", "brenna", &mut state));
        assert_eq!(v["status"], "completed");
        assert_eq!(state.players["alice"].inventory.items, vec!["item.bouclier".to_string()]);
        // Brenna propose ensuite la quête suivante
        assert_eq!(json(&handle_quest("alice", "brenna", &mut state))["quest_id"], "quest.moulin");
    }

    #[test]
    fn vaincre_les_gobelins() {
        let mut state = state_with(&[("alice", "room.forge")]);
        state.world.quests[0].completed = true;
        assert_eq!(json(&handle_quest("alice", "brenna", &mut state))["quest_id"], "quest.moulin");

        state.players.get_mut("alice").unwrap().current_room = "room.moulin".into();
        handle_attack("alice", "gobelins", &mut state);
        handle_attack("alice", "gobelins", &mut state);
        let kill = handle_attack("alice", "gobelins", &mut state);
        let quest_evt = kill.events.iter().find(|e| e.target == crate::outcome::Target::Player("alice".into())).unwrap();
        assert_eq!(quest_evt.line, "EVT PLAYER QUEST {\"progress\":\"1/1\",\"quest_id\":\"quest.moulin\",\"status\":\"active\"}\n");
        state.players.get_mut("alice").unwrap().current_room = "room.forge".into();
        let v = json(&handle_quest("alice", "brenna", &mut state));
        assert_eq!(v["status"], "completed");
        assert!(state.players["alice"].inventory.items.contains(&"item.herbes_2".to_string()));
        assert_eq!(handle_quest("alice", "brenna", &mut state).response, "ERR 406 NO_QUEST_AVAILABLE\n");
    }

    #[test]
    fn tuer_sans_avoir_accepte_ne_compte_pas() {
        let mut state = state_with(&[("alice", "room.moulin")]);
        for _ in 0..3 {
            handle_attack("alice", "gobelins", &mut state);
        }
        assert!(state.world.quests[1].defeated_by.is_empty());
    }

    #[test]
    fn quete_globale_et_quests() {
        let mut state = state_with(&[("alice", "room.forge"), ("bob", "room.forge")]);
        handle_quest("alice", "brenna", &mut state);
        handle_quest("bob", "brenna", &mut state);
        state.players.get_mut("bob").unwrap().inventory.items.push("item.minerai".into());
        handle_quest("bob", "brenna", &mut state);
        // Alice n'a rien fait, mais la quête est terminée pour tout le monde
        assert_eq!(
            json(&handle_quests("alice", &state)),
            serde_json::json!([{"quest_id": "quest.minerai", "status": "completed", "progress": "1/1"}])
        );
    }

    #[test]
    fn erreurs() {
        let mut state = state_with(&[("alice", "room.place")]);
        assert_eq!(handle_quest("alice", "", &mut state).response, "ERR 400 BAD_SYNTAX\n");
        assert_eq!(handle_quest("alice", "brenna", &mut state).response, "ERR 404 NPC_NOT_FOUND\n");
        assert_eq!(handle_quest("alice", "ancienne", &mut state).response, "ERR 406 NO_QUEST_AVAILABLE\n");
        assert_eq!(handle_quests("alice", &state).response, "OK []\n");
    }
}
