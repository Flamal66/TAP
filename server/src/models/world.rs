use std::collections::HashMap;
use crate::models::items::Item;
use crate::models::npc::Npc;
use crate::models::quest::Quest;
use crate::models::room::Room;

// État complet du monde pendant la partie, construit à partir de data/world.json
pub struct World {
    // Salle où apparaissent les nouveaux joueurs
    pub spawn_room: String,
    // Salle et PV d'un joueur qui réapparaît après sa mort
    pub respawn_room: String,
    pub respawn_hp: u32,
    pub locations: HashMap<String, Room>,
    // Catalogue de tous les objets, où qu'ils soient
    pub items: HashMap<String, Item>,
    pub npcs: HashMap<String, Npc>,
    // Dans l'ordre du fichier : QUEST <npc> propose la première non terminée
    pub quests: Vec<Quest>,
}

impl World {
    // Fait réapparaître les ennemis dont le délai est écoulé
    // Appelée une fois avant chaque commande (check_command) pour que toutes voient le même état
    // Renvoie (salle, id) de chaque ennemi qui vient de réapparaître
    pub fn update_respawns(&mut self) -> Vec<(String, String)> {
        let mut respawned = Vec::new();
        for npc in self.npcs.values_mut() {
            if npc.update_respawn() {
                if let Some((room_id, _)) = self.locations.iter().find(|(_, room)| room.npcs.contains(&npc.id)) {
                    respawned.push((room_id.clone(), npc.id.clone()));
                }
            }
        }
        respawned
    }
}
