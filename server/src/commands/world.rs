use crate::models::game_states::GameState;
use crate::logger::log;
use serde_json::json;
use crate::models::player::Player;
use crate::outcome::{Outcome, Target};

// Fonction pour gérer la connexion d'un client
pub fn handle_connect(username: &str, game_states: &mut GameState) -> Outcome {
    // 1 à 20 lettres, chiffres, _ ou - : les pseudos apparaissent dans les EVT, séparés par des espaces
    let valid = (1..=20).contains(&username.chars().count())
        && username.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-');
    if !valid {
        return Outcome::err(203, "INVALID_NAME");
    }
    // Unicité insensible à la casse : Alice et alice ne peuvent pas coexister
    let lower = username.to_lowercase();
    if game_states.players.keys().any(|name| name.to_lowercase() == lower) {
        return Outcome::err(201, "NAME_IN_USE");
    }

    // Le joueur apparaît dans la salle de départ définie dans world.json
    let spawn_room = game_states.world.spawn_room.clone();

    let player = Player {
        username: username.to_string(),
        health: 100,
        attack: 10,
        is_active: true,
        inventory: crate::models::player::Inventory {
            items: Vec::new(),
        },
        current_room: spawn_room.clone(),
        group_id: None,
    };

    // ajoute le joueur au GameState
    game_states.players.insert(username.to_string(), player);
    log("INFO", "player_connected", json!({"player": username}));
    Outcome::ok("connected")
        .with_event(
            Target::RoomExcept {
                room: spawn_room,
                except: username.to_string(),
            },
            format!("ROOM PRESENCE ENTER {}", username),
        )
        .with_event(Target::All, format!("STATS players={}", game_states.players.len()))
}

// Fonction Pour gerer la deconnexion d'un client
pub fn handle_quit(username: &str) -> Outcome {
    log("INFO", "player_quit", json!({"player": username}));
    Outcome::ok("bye")
}

// Format du sujet : joueurs de la salle (triés) et nombre de joueurs sur le serveur
pub fn handle_who(username: &str, game_states: &GameState) -> Outcome {
    let room = match game_states.players.get(username) {
        Some(player) => &player.current_room,
        None => return Outcome::err(500, "INTERNAL_ERROR"),
    };
    let mut in_room: Vec<&String> = game_states
        .players
        .values()
        .filter(|player| &player.current_room == room)
        .map(|player| &player.username)
        .collect();
    in_room.sort();
    Outcome::ok(json!({"room": in_room, "server": game_states.players.len()}).to_string())
}

pub fn handle_chat(username: &str, args: &str, game_states: &mut GameState) -> Outcome {
    // On sépare le scope du message
    let (scope, msg) = match args.split_once(' ') {
        Some((scope, msg)) => (scope.to_uppercase(), msg),
        None => {
            return Outcome::err(400, "BAD_SYNTAX");
        }
    };

    // Les caractères de contrôle (échappements ANSI...) pourraient piloter le terminal des autres joueurs
    let msg: String = msg.chars().filter(|c| !c.is_control()).collect();

    // On vérifie que le message de soit pas vide
    if msg.trim().is_empty() {
        return Outcome::err(400, "BAD_SYNTAX");
    }

    // On diffuse le message selon le scope
    match scope.as_str() {
        "GLOBAL" => {
            Outcome::ok("")
                .with_event(Target::All, format!("GLOBAL CHAT {} {}", username, msg))
        }
        "ROOM" => {
            let current_room = match game_states.players.get(username) {
                Some(player) => player.current_room.clone(),
                None => {
                    return Outcome::err(500, "INTERNAL_ERROR");
                }
            };
            // L'expéditeur reçoit aussi son message, comme pour GLOBAL
            Outcome::ok("").with_event(
                Target::Room(current_room),
                format!("ROOM CHAT {} {}", username, msg),
            )
        }
        "GROUP" => match game_states.players.get(username) {
            Some(player) => match &player.group_id {
                Some(group_id) => {
                    Outcome::ok("").with_event(
                        Target::Group(group_id.clone()),
                        format!("GROUP CHAT {} {}", username, msg),
                    )
                }
                // Code imposé par la RFC
                None => {
                    Outcome::err(401, "NOT_IN_GROUP")
                }
            },
            None => {
                Outcome::err(500, "INTERNAL_ERROR")
            }
        },
        _ => {
            Outcome::err(400, "BAD_SYNTAX")
        }
    }
}


// =========== Tests ===========
#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_utils::state_with;

    #[test]
    fn pseudos_valides_ou_non() {
        let mut state = state_with(&[("alice", "room.place")]);
        for bad in ["a b", "", "x\u{1b}[31m", "abcdefghijklmnopqrstu"] {
            assert_eq!(handle_connect(bad, &mut state).response, "ERR 203 INVALID_NAME\n", "{:?}", bad);
        }
        assert_eq!(handle_connect("Alice", &mut state).response, "ERR 201 NAME_IN_USE\n");
        let outcome = handle_connect("bob_2-é", &mut state);
        assert_eq!(outcome.response, "OK connected\n");
        assert_eq!(outcome.events[1].line, "EVT STATS players=2\n");
    }

    #[test]
    fn who_salle_et_serveur() {
        let state = state_with(&[("bob", "room.place"), ("alice", "room.place"), ("carl", "room.forge")]);
        assert_eq!(handle_who("bob", &state).response, "OK {\"room\":[\"alice\",\"bob\"],\"server\":3}\n");
    }

    #[test]
    fn chat_sans_caracteres_de_controle() {
        let mut state = state_with(&[("alice", "room.place")]);
        let outcome = handle_chat("alice", "GLOBAL hi\u{1b}[2J", &mut state);
        assert_eq!(outcome.events[0].line, "EVT GLOBAL CHAT alice hi[2J\n");
        assert_eq!(handle_chat("alice", "GLOBAL \u{7}", &mut state).response, "ERR 400 BAD_SYNTAX\n");
    }
}
