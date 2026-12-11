mod client;
mod commands;
mod logger;
mod models;
mod network;
mod outcome;
mod world_loader;

use serde_json::json;
use self::logger::log;
use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::net::{IpAddr, TcpListener};
use std::time::{Duration, Instant};
use std::thread;
use std::sync::{Arc, Mutex};

use self::client::{handle_client, over_limit};
use self::models::game_states::GameState;
use self::network::network::NetworkState;


// Nombre maximum de clients connectés en même temps
const MAX_CLIENTS: usize = 64;

fn main() {
    // Chargement du monde : le serveur refuse de démarrer si world.json est invalide
    let world = match world_loader::load_world("data/world.json") {
        Ok(file) => world_loader::build_world(file),
        Err(e) => {
            log("ERROR", "world_invalid", json!({"error": e}));
            std::process::exit(1);
        }
    };

    // 0.0.0.0 : accepte aussi les clients des autres machines
    let addr = "0.0.0.0:7878";
    let listener = TcpListener::bind(addr).expect("Failed to bind");
    let game_states = Arc::new(Mutex::new(GameState {
        world,
        players: std::collections::HashMap::new(),
        groups: std::collections::HashMap::new(),
        invitations: std::collections::HashMap::new(),
    }));
    let network_state = Arc::new(Mutex::new(NetworkState::new()));

    // Connexions récentes par IP, pour refuser plus de 5 connexions en 10 s
    // shortcut: une entrée par IP jamais supprimée, suffisant pour quelques dizaines de clients
    let mut recent_connections: HashMap<IpAddr, VecDeque<Instant>> = HashMap::new();

    log("INFO", "server_started", json!({"addr": addr}));
    // Boucle qui produit un flux de résultats représentant les connexions entrantes
    for stream in listener.incoming() {
        let network_state_clone = network_state.clone();
        match stream {
            // Dans le cas ou le stream est conforme
            Ok(mut stream) => {
                let adresse = match stream.peer_addr() {
                    Ok(addr) => addr.to_string(),
                    _ => "inconnue".to_owned()
                };

                if let Ok(peer) = stream.peer_addr() {
                    let times = recent_connections.entry(peer.ip()).or_default();
                    if over_limit(times, Instant::now(), 5, Duration::from_secs(10)) {
                        log("WARN", "connection_flood", json!({"addr": adresse}));
                        continue;
                    }
                }
                if network_state.lock().unwrap().senders.len() >= MAX_CLIENTS {
                    log("WARN", "server_full", json!({"addr": adresse}));
                    let _ = stream.write_all(b"ERR 503 SERVER_FULL\n");
                    continue;
                }

                log("INFO", "client_connected", json!({"addr": adresse}));
                // Clone de l'Arc pour partager GameState avec le thread client
                let game_states_clone = game_states.clone();

                // Enregistrement du client et récupération de son canal de réception
                let receiver = network_state.lock().unwrap().add_client(adresse.clone());
                
                // Prise en charge du client dans un thread pour ne pas bloquer le colde
                thread::spawn(move|| {
                    handle_client(stream,
                        game_states_clone,
                        network_state_clone,
                        receiver);
                });
            }
            // Pour tous les autres cas
            Err(e) => {
                log("WARN", "accept_failed", json!({"error": e.to_string()}));
            }
        }
    }
}
