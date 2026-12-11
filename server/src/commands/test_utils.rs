// Outils partagés par les tests des commandes (compilé seulement pour cargo test)
use std::collections::HashMap;

use crate::models::game_states::GameState;
use crate::models::player::{Inventory, Player};
use crate::world_loader::{build_world, parse_world};

// Monde du projet avec des joueurs placés dans les salles indiquées
pub fn state_with(players: &[(&str, &str)]) -> GameState {
    let file = parse_world(include_str!("../../../data/world.json")).unwrap();
    let mut state = GameState {
        world: build_world(file),
        players: HashMap::new(),
        groups: HashMap::new(),
        invitations: HashMap::new(),
    };
    for (name, room) in players {
        state.players.insert(name.to_string(), Player {
            username: name.to_string(),
            health: 100,
            attack: 10,
            is_active: true,
            inventory: Inventory { items: Vec::new() },
            current_room: room.to_string(),
            group_id: None,
        });
    }
    state
}
