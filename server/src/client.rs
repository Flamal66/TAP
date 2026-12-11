use crate::commands::check_command;
use crate::logger::log;
use serde_json::json;
use crate::commands::item::drop_inventory;
use crate::commands::world::handle_connect;
use crate::commands::group::handle_g_leave;
use crate::models::game_states::GameState;
use crate::network::network::NetworkState;
use crate::outcome::{Outcome, Target};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::TcpStream;
use std::sync::mpsc::TryRecvError;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// Limites anti-abus (README, section Limits)
const MAX_LINE: usize = 1024;
const MAX_COMMANDS_PER_SECOND: usize = 10;
const MAX_CHATS_PER_5S: usize = 5;

// Note un événement à l'instant now ; true s'il y en a plus de max dans la fenêtre
pub fn over_limit(times: &mut VecDeque<Instant>, now: Instant, max: usize, window: Duration) -> bool {
    while times.front().is_some_and(|t| now.duration_since(*t) >= window) {
        times.pop_front();
    }
    times.push_back(now);
    times.len() > max
}

// Fonction pour transmettre le message au flux client
fn send_message(stream: &Arc<Mutex<TcpStream>>, message: &str) -> Result<(), std::io::Error> {
    stream.lock().unwrap().write_all(message.as_bytes())?;
    Ok(())
}

// Nettoyage du joueur lors de la déconnexion
// Nettoyage du joueur lors de la déconnexion
fn cleanup_client(
    game_states: &Arc<Mutex<GameState>>,
    adresse: &str,
    network_state: &Arc<Mutex<NetworkState>>,
    username: &Option<String>,
    broadcast_leave: bool,
) {
    // Récupérer la salle du joueur avant sa suppression
    let mut player_room: Option<String> = None;

    // Événements ITEM DROPPED de l'inventaire déposé dans la salle
    let mut drop_events = Vec::new();

    // Événements GROUP LEAVE
    let mut group_events = Vec::new();

    if let Some(name) = username.as_deref() {
        match game_states.lock() {
            Ok(mut game) => {
                if let Some(player) = game.players.get(name) {
                    player_room = Some(player.current_room.clone());
                }

                // Les objets portés restent dans le monde :
                // ils sont déposés dans la salle
                drop_events = drop_inventory(name, &mut game);

                // Faire quitter le groupe au joueur avant sa suppression
                if game.players.get(name).is_some_and(|player| player.group_id.is_some()) {
                    let outcome = handle_g_leave(name, &mut game);
                    group_events = outcome.events;
                }

                // Supprimer l'invitation éventuelle du joueur
                game.invitations.remove(name);

                // Supprimer le joueur de GameState
                game.players.remove(name);
            }
            Err(e) => {
                log(
                    "ERROR",
                    "internal_error",
                    json!({
                        "addr": adresse,
                        "detail": format!("Impossible de nettoyer GameState : {}", e)
                    }),
                );
            }
        }
    }

    // Diffuser les événements aux joueurs concernés
    // et supprimer le client de NetworkState
    match game_states.lock() {
        Ok(game) => {
            match network_state.lock() {
                Ok(mut network) => {
                    // Diffuser les événements ITEM DROPPED
                    for event in &drop_events {
                        network.broadcast(&event.target, &event.line, &game);
                    }

                    // Diffuser les événements GROUP LEAVE
                    for event in &group_events {
                        network.broadcast(&event.target, &event.line, &game);
                    }

                    // Diffuser le départ de la salle
                    if broadcast_leave {
                        if let (Some(name), Some(room)) =
                            (username.as_deref(), player_room.as_deref())
                        {
                            network.broadcast(
                                &Target::RoomExcept {
                                    room: room.to_string(),
                                    except: name.to_string(),
                                },
                                &format!("EVT ROOM PRESENCE LEAVE {}\n", name),
                                &game,
                            );
                        }
                    }

                    // Supprimer le client du registre réseau
                    network.remove_client(adresse);
                }
                Err(e) => {
                    log(
                        "ERROR",
                        "internal_error",
                        json!({
                            "addr": adresse,
                            "detail": format!("Impossible de nettoyer NetworkState : {}", e)
                        }),
                    );
                }
            }
        }
        Err(e) => {
            log(
                "ERROR",
                "internal_error",
                json!({
                    "addr": adresse,
                    "detail": format!("Impossible de verrouiller GameState : {}", e)
                }),
            );

            // On tente tout de même de supprimer le client réseau
            match network_state.lock() {
                Ok(mut network) => {
                    network.remove_client(adresse);
                }
                Err(e) => {
                    log(
                        "ERROR",
                        "internal_error",
                        json!({
                            "addr": adresse,
                            "detail": format!("Impossible de nettoyer NetworkState : {}", e)
                        }),
                    );
                }
            }
        }
    }
}

// Vérification et inscription du joueur
fn handle_connect_command(
    requested_username: &str,
    adresse: &str,
    game_states: &Arc<Mutex<GameState>>,
    network_state: &Arc<Mutex<NetworkState>>,
) -> Outcome {
    let mut state = match game_states.lock() {
        Ok(state) => state,
        Err(e) => {
            log("ERROR", "internal_error", json!({
                "addr": adresse,
                "detail": format!("Impossible de verrouiller GameState : {}", e)
            }));
            return Outcome::err(500, "INTERNAL_ERROR");
        }
    };

    let outcome = handle_connect(requested_username, &mut state);
    drop(state);

    // Si le joueur a été correctement inscrit
    if outcome.response == "OK connected\n" {
        let mut network = match network_state.lock() {
            Ok(network) => network,
            Err(e) => {
                log("ERROR", "internal_error", json!({
                    "addr": adresse,
                    "detail": format!("Impossible de verrouiller NetworkState : {}", e)
                }));

                if let Ok(mut state) = game_states.lock() {
                    state.players.remove(requested_username);
                }

                return Outcome::err(500, "INTERNAL_ERROR");
            }
        };

        let username_set = network.set_username(
            adresse,
            requested_username.to_string(),
        );

        // Libérer NetworkState avant de récupérer GameState
        drop(network);

        if !username_set {
            log("ERROR", "internal_error", json!({
                "addr": adresse,
                "detail": format!("Impossible de définir le nom d'utilisateur pour le client : {}", adresse)
            }));

            if let Ok(mut state) = game_states.lock() {
                state.players.remove(requested_username);
            }

            return Outcome::err(500, "INTERNAL_ERROR");
        }
    }

    outcome
}

// Traitement des commandes des joueurs authentifiés
fn handle_authenticated_command(
    command: &str,
    username: &str,
    game_states: &Arc<Mutex<GameState>>,
) -> Outcome {
    let mut state = match game_states.lock() {
        Ok(state) => state,
        Err(e) => {
            log("ERROR", "internal_error", json!({"player": username, "detail": format!("Impossible de verrouiller GameState : {}", e)}));
            return Outcome::err(500, "INTERNAL_ERROR");
        }
    };
    check_command(command, username, &mut state)
}

// Envoyer au client tous les événements disponibles sans attendre de nouvel événement.
fn drain_events(
    receiver: &std::sync::mpsc::Receiver<String>,
    stream_writer: &Arc<Mutex<TcpStream>>,
    adresse: &str,
) -> bool {
    loop {
        match receiver.try_recv() {
            Ok(message) => {
                if let Err(e) = send_message(stream_writer, &message) {
                    log("WARN", "send_failed", json!({"addr": adresse, "error": e.to_string()}));
                    return false;
                }
            }
            Err(TryRecvError::Empty) => return true,
            Err(TryRecvError::Disconnected) => {
                log("WARN", "channel_closed", json!({"addr": adresse}));
                return false;
            }
        }
    }
}

// Décoder et traiter une ligne complète reçue du client.
fn handle_command_line(
    command: &[u8],
    username: &mut Option<String>,
    adresse: &str,
    game_states: &Arc<Mutex<GameState>>,
    network_state: &Arc<Mutex<NetworkState>>,
) -> Option<Outcome> {
    let command_text = match std::str::from_utf8(command) {
        Ok(command_text) => command_text,
        Err(_) => return Some(Outcome::err(400, "INVALID_ENCODING")),
    };

    if let Some(current_username) = username.as_deref() {
        return Some(handle_authenticated_command(
            command_text,
            current_username,
            game_states,
        ));
    }

    let trimmed_command = command_text.trim();
    let (clear_command, args) = trimmed_command
        .split_once(' ')
        .unwrap_or((trimmed_command, ""));

    if clear_command.to_uppercase() != "CONNECT" {
        return Some(Outcome::err(403, "NOT_AUTHENTICATED"));
    }
    if args.trim().is_empty() {
        return Some(Outcome::err(203, "INVALID_NAME"));
    }

    let requested_username = args.trim();
    let outcome = handle_connect_command(requested_username, adresse, game_states, network_state);
    if outcome.response == "OK connected\n" {
        *username = Some(requested_username.to_string());
    }
    Some(outcome)
}

// Diffuser aux clients concernés les événements produits par une commande.
fn broadcast_outcome_events(
    outcome: &Outcome,
    game_states: &Arc<Mutex<GameState>>,
    network_state: &Arc<Mutex<NetworkState>>,
) {
    if outcome.events.is_empty() {
        return;
    }

    if let Ok(game) = game_states.lock() {
        if let Ok(network) = network_state.lock() {
            for event in &outcome.events {
                network.broadcast(&event.target, &event.line, &game);
            }
        } else {
            log("ERROR", "internal_error", json!({"detail": "Impossible de verrouiller NetworkState pour diffuser les événements"}));
        }
    } else {
        log("ERROR", "internal_error", json!({"detail": "Impossible de verrouiller GameState pour diffuser les événements"}));
    }
}

// Gérer les événements, les commandes et les erreurs pendant la connexion.
fn run_client_loop(
    reader: &mut BufReader<TcpStream>,
    stream_writer: &Arc<Mutex<TcpStream>>,
    receiver: &std::sync::mpsc::Receiver<String>,
    adresse: &str,
    game_states: &Arc<Mutex<GameState>>,
    network_state: &Arc<Mutex<NetworkState>>,
    username: &mut Option<String>,
) -> bool {
    let mut command = Vec::new();
    // Vrai pendant qu'on jette la suite d'une ligne trop longue déjà refusée
    let mut discarding = false;
    let (mut command_times, mut chat_times, mut violations) = (VecDeque::new(), VecDeque::new(), VecDeque::new());

    loop {
        if !drain_events(receiver, stream_writer, adresse) {
            return false;
        }

        // take : on ne lit jamais plus de MAX_LINE + 1 octets (avec le \n) pour une ligne
        let room = (MAX_LINE + 1 - command.len()) as u64;
        match reader.by_ref().take(room).read_until(b'\n', &mut command) {
            Ok(0) => return false,
            Ok(_) if command.last() == Some(&b'\n') => {
                // Fin d'une ligne trop longue, ou ligne vide : ignorée
                if discarding || command.trim_ascii().is_empty() {
                    discarding = false;
                    command.clear();
                    continue;
                }
                let line = String::from_utf8_lossy(&command);
                log("INFO", "command", json!({"addr": adresse, "player": username, "line": line.trim_end()}));

                let now = Instant::now();
                let flood = over_limit(&mut command_times, now, MAX_COMMANDS_PER_SECOND, Duration::from_secs(1));
                let chat_flood = command.len() >= 5
                    && command[..5].eq_ignore_ascii_case(b"CHAT ")
                    && over_limit(&mut chat_times, now, MAX_CHATS_PER_5S, Duration::from_secs(5));
                if flood || chat_flood {
                    log("WARN", "rate_limited", json!({"addr": adresse, "player": username, "chat": chat_flood}));
                    // 3 dépassements du nombre de commandes en 10 s : déconnexion
                    if flood && over_limit(&mut violations, now, 2, Duration::from_secs(10)) {
                        log("WARN", "flood_disconnect", json!({"addr": adresse, "player": username}));
                        return false;
                    }
                    if send_message(stream_writer, "ERR 429 RATE_LIMITED\n").is_err() {
                        return false;
                    }
                    command.clear();
                    continue;
                }
                let Some(outcome) = handle_command_line(
                    &command,
                    username,
                    adresse,
                    game_states,
                    network_state,
                ) else {
                    return false;
                };

                if let Err(e) = send_message(stream_writer, &outcome.response) {
                    log("WARN", "send_failed", json!({"addr": adresse, "error": e.to_string()}));
                    return false;
                }
                let level = if outcome.response.starts_with("ERR") { "WARN" } else { "INFO" };
                log(level, "response", json!({"addr": adresse, "player": username, "response": outcome.response.trim_end()}));

                if outcome.response == "OK bye\n" {
                    // Nettoyer l'état avant de diffuser les événements de départ.
                    cleanup_client(game_states, adresse, network_state, username, true);
                    return true;
                }

                broadcast_outcome_events(&outcome, game_states, network_state);
                command.clear();
            }
            Err(ref e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::TimedOut => {
                // Les octets partiels restent en mémoire et seront complétés au prochain tour.
            }
            Ok(_) => {
                // EOF au milieu d'une ligne : le prochain tour détectera la fermeture.
            }
            Err(e) => {
                log("WARN", "read_failed", json!({"addr": adresse, "error": e.to_string()}));
                return false;
            }
        }

        // MAX_LINE + 1 octets sans \n : 413 une seule fois, puis on jette le reste de la ligne
        if command.len() > MAX_LINE {
            if !discarding {
                log("WARN", "line_too_long", json!({"addr": adresse, "player": username}));
                if send_message(stream_writer, "ERR 413 LINE_TOO_LONG\n").is_err() {
                    return false;
                }
            }
            discarding = true;
            command.clear();
        }
    }
}

// Fonction pour gérer la communication avec un client
pub fn handle_client(
    stream: TcpStream,
    game_states: Arc<Mutex<GameState>>,
    network_state: Arc<Mutex<NetworkState>>,
    receiver: std::sync::mpsc::Receiver<String>,
) {
    let mut username: Option<String> = None;
    let adresse = stream
        .peer_addr()
        .map(|addr| addr.to_string())
        .unwrap_or_else(|_| "inconnue".to_owned());

    let stream_writer = match stream.try_clone() {
        Ok(stream) => Arc::new(Mutex::new(stream)),
        Err(e) => {
            log("ERROR", "internal_error", json!({"addr": adresse, "detail": format!("Impossible de cloner le flux TCP : {}", e)}));
            cleanup_client(&game_states, &adresse, &network_state, &username, true);
            return;
        }
    };

    if let Err(e) = stream.set_read_timeout(Some(Duration::from_millis(50))) {
        log("ERROR", "internal_error", json!({"addr": adresse, "detail": format!("Impossible de définir le timeout TCP : {}", e)}));
        cleanup_client(&game_states, &adresse, &network_state, &username, true);
        return;
    }

    // Envoi du message d'initialisation
    let mut reader = BufReader::new(stream);
    if let Err(e) = send_message(&stream_writer, "OK hello proto=1\n") {
        log("WARN", "send_failed", json!({"addr": adresse, "error": e.to_string()}));
        cleanup_client(&game_states, &adresse, &network_state, &username, true);
        return;
    }

    let quit_requested = run_client_loop(
        &mut reader,
        &stream_writer,
        &receiver,
        &adresse,
        &game_states,
        &network_state,
        &mut username,
    );
    log("INFO", "client_disconnected", json!({"addr": adresse, "player": username, "quit": quit_requested}));
    cleanup_client(
        &game_states,
        &adresse,
        &network_state,
        &username,
        !quit_requested,
    );

    // Nombre de joueurs mis à jour pour tous (RFC 6.2.4)
    if username.is_some() {
        if let (Ok(game), Ok(network)) = (game_states.lock(), network_state.lock()) {
            network.broadcast(&Target::All, &format!("EVT STATS players={}\n", game.players.len()), &game);
        }
    }
}

// =========== Tests ===========
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fenetre_glissante() {
        let (mut times, start) = (VecDeque::new(), Instant::now());
        for _ in 0..10 {
            assert!(!over_limit(&mut times, start, 10, Duration::from_secs(1)));
        }
        assert!(over_limit(&mut times, start, 10, Duration::from_secs(1)));
        // Une seconde plus tard, les anciens événements sortent de la fenêtre
        assert!(!over_limit(&mut times, start + Duration::from_secs(1), 10, Duration::from_secs(1)));
    }
}
