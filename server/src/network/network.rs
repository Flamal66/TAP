use crate::models::game_states::GameState;
use crate::logger::log;
use serde_json::json;
use crate::outcome::Target;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};

pub struct ConnectedClient {
    #[allow(dead_code)]
    pub addresse: String,
    pub username: Option<String>,
    pub sender: Sender<String>,
}

pub struct NetworkState {
    pub senders: HashMap<String, ConnectedClient>,
}

impl NetworkState {
    pub fn new() -> Self {
        NetworkState {
            senders: HashMap::new(),
        }
    }

    pub fn add_client(&mut self, client_id: String) -> Receiver<String> {
        let (tx, rx) = channel();
        self.senders.insert(
            client_id.clone(),
            ConnectedClient {
                addresse: client_id,
                username: None,
                sender: tx,
            },
        );
        rx
    }

    pub fn set_username(&mut self, address: &str, username: String) -> bool {
        if let Some(client) = self.senders.get_mut(address) {
            client.username = Some(username);
            true
        } else {
            false
        }
    }

    pub fn remove_client(&mut self, address: &str) {
        self.senders.remove(address);
    }

    pub fn broadcast(&self, target: &Target, message: &str, game_states: &GameState) {
        for client in self.senders.values() {
            let matches = match target {
                Target::All => client.username.is_some(),
                Target::Player(name) => client.username.as_deref() == Some(name),
                Target::Room(room) | Target::RoomExcept { room, .. } => {
                    client
                        .username
                        .as_deref()
                        .and_then(|name| game_states.players.get(name))
                        .is_some_and(|player| player.current_room == *room)
                        && match target {
                            Target::RoomExcept { except, .. } => {
                                client.username.as_deref() != Some(except)
                            }
                            _ => true,
                        }
                }
                Target::Group(group) => client
                    .username
                    .as_deref()
                    .and_then(|name| game_states.players.get(name))
                    .is_some_and(|player| player.group_id.as_deref() == Some(group)),
            };
            if matches {
                if let Err(e) = client.sender.send(message.to_string()) {
                    log("WARN", "send_failed", json!({"player": client.username, "error": e.to_string()}));
                }
            }
        }
    }
}
