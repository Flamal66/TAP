use std::collections::HashMap;

// Salle du monde, avec ce qu'elle contient pendant la partie
pub struct Room {
    pub id: String,
    pub name: String,
    pub description: String,
    // Direction -> id de la salle visée
    pub exits: HashMap<String, String>,
    // Ids des objets posés dans la salle (changent avec TAKE et DROP)
    pub items: Vec<String>,
    // Ids des PNJ présents dans la salle
    pub npcs: Vec<String>,
}
