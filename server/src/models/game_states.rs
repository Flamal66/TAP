use crate::models::player::Player;
use crate::models::world::World;
use crate::models::group::Group;
use std::collections::HashMap;

pub struct GameState {
    pub world: World,
    pub players: HashMap<String, Player>,
    pub groups: HashMap<String, Group>,
    pub invitations: HashMap<String, String>
}