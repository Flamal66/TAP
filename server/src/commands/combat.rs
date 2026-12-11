// Combat au tour par tour : ATTACK, DEFEND, FLEE, STATUS, mort et réapparition du joueur
//
// Règles (à reprendre dans la section Combat System du README) :
// - Un combat = un ennemi et les joueurs qui l'attaquent (Npc.fighters). Plusieurs joueurs
//   peuvent frapper le même ennemi, ses PV sont partagés.
// - Initiative : le joueur frappe d'abord. Si l'ennemi survit, il riposte sur ce joueur.
// - ATTACK : inflige player.attack, riposte de npc.damage.
// - DEFEND : n'inflige rien, riposte réduite de moitié.
// - FLEE : une chance sur deux. Réussite : le joueur sort par la première sortie (ordre
//   alphabétique). Échec : l'ennemi frappe sans riposte.
// - À 0 PV, le joueur réapparaît dans respawn.room avec respawn.hp et garde son inventaire.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::commands::lookup::find_resource;
use crate::models::game_states::GameState;
use crate::logger::log;
use crate::outcome::{Outcome, Target};
use crate::world_loader::Objective;

// PV de départ et maximum d'un joueur (sujet)
pub const MAX_HP: u32 = 100;

// =========== Outils ===========

// Ennemi vivant que le joueur combat dans sa salle actuelle, s'il y en a un
// La salle est vérifiée : un pseudo resté dans fighters après une déconnexion ne compte pas
pub fn combat_of(state: &GameState, username: &str) -> Option<String> {
    let room_id = &state.players.get(username)?.current_room;
    let room = state.world.locations.get(room_id)?;
    room.npcs
        .iter()
        .find(|npc_id| {
            state.world.npcs.get(*npc_id).is_some_and(|npc| {
                npc.is_alive() && npc.fighters.iter().any(|f| f == username)
            })
        })
        .cloned()
}

fn leave_combat(state: &mut GameState, username: &str) {
    for npc in state.world.npcs.values_mut() {
        npc.fighters.retain(|f| f != username);
    }
}

// L'ennemi frappe le joueur. Renvoie (dégâts subis, PV restants)
fn npc_hits(state: &mut GameState, username: &str, damage: u32) -> (u32, u32) {
    match state.players.get_mut(username) {
        Some(player) => {
            let taken = damage.min(player.health);
            player.health -= taken;
            (taken, player.health)
        }
        None => (0, 0),
    }
}

// Le joueur est à 0 PV : il quitte le combat et réapparaît, les événements sont ajoutés
fn kill_player(state: &mut GameState, username: &str, mut outcome: Outcome) -> Outcome {
    leave_combat(state, username);
    let respawn_room = state.world.respawn_room.clone();
    let respawn_hp = state.world.respawn_hp;
    let old_room = match state.players.get_mut(username) {
        Some(player) => {
            let old_room = player.current_room.clone();
            player.health = respawn_hp;
            player.current_room = respawn_room.clone();
            old_room
        }
        None => return outcome,
    };
    log("INFO", "player_death", json!({"player": username, "room": old_room, "respawn_room": respawn_room}));

    outcome = outcome
        .with_event(Target::Room(old_room.clone()), format!("ROOM DEATH {}", username))
        .with_event(Target::Room(old_room), format!("ROOM PRESENCE LEAVE {}", username))
        .with_event(
            Target::RoomExcept { room: respawn_room.clone(), except: username.to_string() },
            format!("ROOM PRESENCE ENTER {}", username),
        )
        .with_event(
            Target::Player(username.to_string()),
            format!("PLAYER RESPAWN {} hp={}", respawn_room, respawn_hp),
        );
    outcome
}

fn room_of(state: &GameState, username: &str) -> Option<String> {
    state.players.get(username).map(|player| player.current_room.clone())
}

// Événement envoyé aux autres joueurs de la salle après chaque échange de coups
fn combat_event(username: &str, npc_id: &str, damage: u32, target_hp: u32, counter: u32, attacker_hp: u32) -> String {
    format!(
        "ROOM COMBAT {}",
        json!({
            "attacker": username,
            "target": npc_id,
            "damage": damage,
            "target_hp": target_hp,
            "counter_damage": counter,
            "attacker_hp": attacker_hp,
        })
    )
}

// =========== ATTACK ===========

pub fn handle_attack(username: &str, args: &str, state: &mut GameState) -> Outcome {
    if args.trim().is_empty() {
        return Outcome::err(400, "BAD_SYNTAX");
    }
    let (room_id, attack) = match state.players.get(username) {
        Some(player) => (player.current_room.clone(), player.attack),
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    };

    // Cibles possibles : PNJ vivants de la salle, comme pour TALK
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
    if !state.world.npcs[&npc_id].hostile {
        return Outcome::err(405, "NPC_NOT_HOSTILE");
    }

    // Attaquer un autre ennemi fait quitter le combat précédent
    leave_combat(state, username);
    let npc = match state.world.npcs.get_mut(&npc_id) {
        Some(npc) => npc,
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    };
    npc.fighters.push(username.to_string());
    let damage = attack.min(npc.hp);
    npc.hp -= damage;
    let target_hp = npc.hp;
    let npc_damage = npc.damage;
    let npc_name = npc.name.clone();

    // L'ennemi meurt avant de pouvoir riposter
    if target_hp == 0 {
        npc.respawn_at = Some(Instant::now() + Duration::from_secs(npc.respawn_seconds));
        npc.fighters.clear();
        let attacker_hp = state.players[username].health;
        log("INFO", "npc_defeated", json!({"player": username, "npc": npc_id}));
        let data = json!({"attacker_hp": attacker_hp, "target_hp": 0, "damage": damage, "status": "victory"});
        let mut outcome = Outcome::ok(data.to_string());
        // Coup fatal : compte pour les quêtes defeat que ce joueur a acceptées
        for quest in state.world.quests.iter_mut() {
            let targets_npc = matches!(&quest.objective, Objective::Defeat { npc } if *npc == npc_id);
            if targets_npc && !quest.completed && quest.active_for.iter().any(|f| f == username) {
                quest.defeated_by.push(username.to_string());
                log("INFO", "quest_progress", json!({"player": username, "quest": quest.id, "progress": "1/1"}));
                outcome = outcome.with_event(
                    Target::Player(username.to_string()),
                    format!("PLAYER QUEST {}", json!({"quest_id": quest.id, "status": "active", "progress": "1/1"})),
                );
            }
        }
        return outcome
            .with_event(
                Target::RoomExcept { room: room_id.clone(), except: username.to_string() },
                combat_event(username, &npc_id, damage, 0, 0, attacker_hp),
            )
            .with_event(Target::Room(room_id), format!("ROOM NPC DEFEATED {} {}", npc_id, npc_name));
    }

    let (counter, attacker_hp) = npc_hits(state, username, npc_damage);
    log("INFO", "combat_hit", json!({"player": username, "npc": npc_id, "damage": damage, "counter_damage": counter, "player_hp": attacker_hp}));
    let status = if attacker_hp == 0 { "defeat" } else { "combat" };
    let data = json!({"attacker_hp": attacker_hp, "target_hp": target_hp, "damage": damage, "status": status});
    let outcome = Outcome::ok(data.to_string()).with_event(
        Target::RoomExcept { room: room_id, except: username.to_string() },
        combat_event(username, &npc_id, damage, target_hp, counter, attacker_hp),
    );
    if attacker_hp == 0 {
        return kill_player(state, username, outcome);
    }
    outcome
}

// =========== DEFEND ===========

pub fn handle_defend(username: &str, state: &mut GameState) -> Outcome {
    let npc_id = match combat_of(state, username) {
        Some(npc_id) => npc_id,
        None => return Outcome::err(408, "NOT_IN_COMBAT"),
    };
    let room_id = room_of(state, username).unwrap_or_default();
    let npc = &state.world.npcs[&npc_id];
    let (target_hp, half) = (npc.hp, npc.damage / 2);

    let (taken, attacker_hp) = npc_hits(state, username, half);
    let status = if attacker_hp == 0 { "defeat" } else { "combat" };
    let data = json!({
        "action": "defend",
        "attacker_hp": attacker_hp,
        "target_hp": target_hp,
        "damage_taken": taken,
        "status": status,
    });
    let outcome = Outcome::ok(data.to_string()).with_event(
        Target::RoomExcept { room: room_id, except: username.to_string() },
        combat_event(username, &npc_id, 0, target_hp, taken, attacker_hp),
    );
    if attacker_hp == 0 {
        return kill_player(state, username, outcome);
    }
    outcome
}

// =========== FLEE ===========

pub fn handle_flee(username: &str, state: &mut GameState) -> Outcome {
    // shortcut: aléa non cryptographique (clé de hachage aléatoire de la stdlib), suffisant pour un jeu
    let success = RandomState::new().build_hasher().finish().is_multiple_of(2);
    flee(username, state, success)
}

// Séparé de handle_flee pour tester les deux issues sans hasard
pub fn flee(username: &str, state: &mut GameState, success: bool) -> Outcome {
    let npc_id = match combat_of(state, username) {
        Some(npc_id) => npc_id,
        None => return Outcome::err(408, "NOT_IN_COMBAT"),
    };
    let old_room = room_of(state, username).unwrap_or_default();
    let mut exits: Vec<String> = state.world.locations[&old_room].exits.keys().cloned().collect();
    exits.sort();

    if success {
        if let Some(direction) = exits.first() {
            let new_room = state.world.locations[&old_room].exits[direction].clone();
            leave_combat(state, username);
            if let Some(player) = state.players.get_mut(username) {
                player.current_room = new_room.clone();
            }
            log("INFO", "player_fled", json!({"player": username, "npc": npc_id, "room": new_room}));
            return Outcome::ok(json!({"fled": true, "room": new_room}).to_string())
                .with_event(Target::Room(old_room), format!("ROOM PRESENCE LEAVE {}", username))
                .with_event(
                    Target::RoomExcept { room: new_room, except: username.to_string() },
                    format!("ROOM PRESENCE ENTER {}", username),
                );
        }
    }

    // Fuite ratée : l'ennemi frappe sans que le joueur riposte
    let npc_damage = state.world.npcs[&npc_id].damage;
    let (_, attacker_hp) = npc_hits(state, username, npc_damage);
    let status = if attacker_hp == 0 { "defeat" } else { "combat" };
    let outcome = Outcome::ok(json!({"fled": false, "attacker_hp": attacker_hp, "status": status}).to_string());
    if attacker_hp == 0 {
        return kill_player(state, username, outcome);
    }
    outcome
}

// =========== STATUS ===========

pub fn handle_status(username: &str, state: &GameState) -> Outcome {
    let hp = match state.players.get(username) {
        Some(player) => player.health,
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    };
    let combat = combat_of(state, username);
    let status = if combat.is_some() {
        "in_combat"
    } else if hp * 4 <= MAX_HP {
        "critical"
    } else if hp * 2 > MAX_HP {
        "healthy"
    } else {
        "wounded"
    };
    Outcome::ok(json!({"hp": hp, "max_hp": MAX_HP, "status": status, "combat": combat}).to_string())
}

// =========== Tests ===========
#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_utils::state_with;

    fn json(outcome: &Outcome) -> serde_json::Value {
        let data = outcome.response.trim_end().strip_prefix("OK ").unwrap();
        serde_json::from_str(data).unwrap()
    }

    #[test]
    fn attaque_et_riposte() {
        // Gobelins : 30 PV, 5 de dégâts. Joueur : 10 d'attaque
        let mut state = state_with(&[("alice", "room.moulin"), ("bob", "room.moulin")]);
        let outcome = handle_attack("alice", "Gobelins pillards", &mut state);
        let v = json(&outcome);
        assert_eq!((v["damage"].as_u64(), v["target_hp"].as_u64(), v["attacker_hp"].as_u64()), (Some(10), Some(20), Some(95)));
        assert_eq!(v["status"], "combat");
        // Bob voit le combat, Alice non (elle a la réponse)
        assert!(outcome.events[0].line.starts_with("EVT ROOM COMBAT "));
        assert_eq!(outcome.events[0].target, Target::RoomExcept { room: "room.moulin".into(), except: "alice".into() });
    }

    #[test]
    fn victoire_puis_ennemi_absent() {
        let mut state = state_with(&[("alice", "room.moulin")]);
        handle_attack("alice", "gobelins", &mut state);
        handle_attack("alice", "gobelins", &mut state);
        let outcome = handle_attack("alice", "gobelins", &mut state);
        assert_eq!(json(&outcome)["status"], "victory");
        assert_eq!(outcome.events[1].line, "EVT ROOM NPC DEFEATED npc.gobelins Gobelins pillards\n");
        assert!(!state.world.npcs["npc.gobelins"].is_alive());
        assert_eq!(combat_of(&state, "alice"), None);
        assert_eq!(handle_attack("alice", "gobelins", &mut state).response, "ERR 404 NPC_NOT_FOUND\n");
    }

    #[test]
    fn mort_et_reapparition() {
        let mut state = state_with(&[("alice", "room.grotte")]);
        state.players.get_mut("alice").unwrap().health = 5;
        let outcome = handle_attack("alice", "loup", &mut state);
        assert_eq!(json(&outcome)["status"], "defeat");
        assert_eq!(json(&outcome)["attacker_hp"], 0);
        let alice = &state.players["alice"];
        assert_eq!((alice.current_room.as_str(), alice.health), ("room.place", 50));
        assert_eq!(combat_of(&state, "alice"), None);
        let lines: Vec<&str> = outcome.events.iter().map(|e| e.line.as_str()).collect();
        assert!(lines.contains(&"EVT ROOM DEATH alice\n"));
        assert!(lines.contains(&"EVT PLAYER RESPAWN room.place hp=50\n"));
    }

    #[test]
    fn erreurs_de_cible() {
        let mut state = state_with(&[("alice", "room.forge")]);
        assert_eq!(handle_attack("alice", "", &mut state).response, "ERR 400 BAD_SYNTAX\n");
        assert_eq!(handle_attack("alice", "loup", &mut state).response, "ERR 404 NPC_NOT_FOUND\n");
        assert_eq!(handle_attack("alice", "brenna", &mut state).response, "ERR 405 NPC_NOT_HOSTILE\n");
    }

    #[test]
    fn defend_divise_la_riposte() {
        let mut state = state_with(&[("alice", "room.grotte")]);
        assert_eq!(handle_defend("alice", &mut state).response, "ERR 408 NOT_IN_COMBAT\n");
        handle_attack("alice", "loup", &mut state); // 100 - 12 = 88
        let v = json(&handle_defend("alice", &mut state));
        assert_eq!((v["damage_taken"].as_u64(), v["attacker_hp"].as_u64()), (Some(6), Some(82)));
        assert_eq!(v["target_hp"], 70);
    }

    #[test]
    fn fuite_reussie_et_ratee() {
        let mut state = state_with(&[("alice", "room.moulin")]);
        assert_eq!(flee("alice", &mut state, true).response, "ERR 408 NOT_IN_COMBAT\n");
        handle_attack("alice", "gobelins", &mut state); // 95 PV
        let v = json(&flee("alice", &mut state, false));
        assert_eq!((v["fled"].as_bool(), v["attacker_hp"].as_u64()), (Some(false), Some(90)));
        // Première sortie par ordre alphabétique : east -> room.pont
        let v = json(&flee("alice", &mut state, true));
        assert_eq!(v["room"], "room.pont");
        assert_eq!(state.players["alice"].current_room, "room.pont");
        assert_eq!(combat_of(&state, "alice"), None);
    }

    #[test]
    fn status_selon_les_pv_et_le_combat() {
        let mut state = state_with(&[("alice", "room.moulin")]);
        let status = |state: &GameState| json(&handle_status("alice", state))["status"].clone();
        assert_eq!(status(&state), "healthy");
        state.players.get_mut("alice").unwrap().health = 50;
        assert_eq!(status(&state), "wounded");
        state.players.get_mut("alice").unwrap().health = 25;
        assert_eq!(status(&state), "critical");
        handle_attack("alice", "gobelins", &mut state);
        let v = json(&handle_status("alice", &state));
        assert_eq!((v["status"].clone(), v["combat"].clone()), ("in_combat".into(), "npc.gobelins".into()));
    }

    #[test]
    fn reapparition_annoncee() {
        let mut state = state_with(&[("alice", "room.moulin")]);
        for _ in 0..3 {
            handle_attack("alice", "gobelins", &mut state);
        }
        state.world.npcs.get_mut("npc.gobelins").unwrap().respawn_at = Some(Instant::now());
        let look = crate::commands::check_command("LOOK", "alice", &mut state);
        assert_eq!(look.events.last().unwrap().line, "EVT ROOM NPC RESPAWN npc.gobelins\n");
        assert!(state.world.npcs["npc.gobelins"].is_alive());
    }
}
