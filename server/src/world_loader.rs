// Chargement et validation de data/world.json
// Le fichier est lu dans des structures qui collent au format JSON (WorldFile),
// puis validé avec les 11 règles de docs/world-design.md.
// Si une règle échoue, le serveur ne doit pas démarrer

use std::collections::{HashMap, HashSet, VecDeque};
use serde::Deserialize;

use crate::models::items::Item;
use crate::models::npc::Npc;
use crate::models::quest::Quest;
use crate::models::room::Room;
use crate::models::world::World;

// Directions autorisées et leur direction opposée (règles 3 et 4)
const DIRECTIONS: [(&str, &str); 6] = [
    ("north", "south"),
    ("south", "north"),
    ("east", "west"),
    ("west", "east"),
    ("up", "down"),
    ("down", "up"),
];

// =========== Structures du fichier JSON ===========
// deny_unknown_fields : une faute de frappe dans un nom de champ fait échouer le chargement

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldFile {
    pub spawn_room: String,
    pub respawn: Respawn,
    pub locations: HashMap<String, RoomDef>,
    pub items: HashMap<String, ItemDef>,
    pub npcs: HashMap<String, NpcDef>,
    // Tableau et pas map : l'ordre des quêtes compte pour QUEST <npc>
    pub quests: Vec<QuestDef>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Respawn {
    pub room: String,
    pub hp: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomDef {
    pub name: String,
    pub description: String,
    pub exits: HashMap<String, String>,
    pub items: Vec<String>,
    pub npcs: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemDef {
    pub name: String,
    // Exigée dans world.json mais pas encore affichée par une commande
    #[allow(dead_code)]
    pub description: String,
    // Champ optionnel : absent dans le JSON = None
    pub effect: Option<Effect>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Effect {
    pub heal: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NpcDef {
    pub name: String,
    // Exigée dans world.json mais pas encore affichée par une commande
    #[allow(dead_code)]
    pub description: String,
    pub hostile: bool,
    pub dialogue: Vec<String>,
    // Uniquement pour les ennemis (règle 10)
    pub hp: Option<u32>,
    pub damage: Option<u32>,
    pub respawn_seconds: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestDef {
    pub id: String,
    pub giver: String,
    pub description: String,
    pub objective: Objective,
    pub reward: String,
}

// Le champ "type" du JSON choisit la variante : {"type": "deliver", "item": ...}
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Objective {
    Deliver { item: String },
    Defeat { npc: String },
}

// =========== Chargement ===========

// Lit le fichier, le parse et le valide
// Renvoie toutes les erreurs trouvées d'un coup, pas seulement la première
pub fn load_world(path: &str) -> Result<WorldFile, String> {
    let content = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(e) => return Err(format!("impossible de lire {} : {}", path, e)),
    };
    parse_world(&content)
}

// Parse et valide un monde à partir du texte JSON (séparé de load_world pour les tests)
pub fn parse_world(content: &str) -> Result<WorldFile, String> {
    let world: WorldFile = match serde_json::from_str(content) {
        Ok(world) => world,
        Err(e) => return Err(format!("JSON invalide : {}", e)),
    };

    let errors = validate(&world);
    if errors.is_empty() {
        Ok(world)
    } else {
        Err(errors.join("\n"))
    }
}

// =========== Conversion vers l'état du jeu ===========

// Transforme le fichier validé en monde utilisable par les commandes
// À n'appeler qu'après parse_world ou load_world (le monde doit être valide)
pub fn build_world(file: WorldFile) -> World {
    let mut locations: HashMap<String, Room> = HashMap::new();
    for (id, room) in file.locations {
        locations.insert(id.clone(), Room {
            id,
            name: room.name,
            description: room.description,
            exits: room.exits,
            items: room.items,
            npcs: room.npcs,
        });
    }

    let mut items: HashMap<String, Item> = HashMap::new();
    for (id, item) in file.items {
        items.insert(id.clone(), Item {
            id,
            name: item.name,
            heal: item.effect.map(|effect| effect.heal),
        });
    }

    let mut npcs: HashMap<String, Npc> = HashMap::new();
    for (id, npc) in file.npcs {
        // Les PNJ non hostiles n'ont pas de statistiques : on met 0
        let hp = npc.hp.unwrap_or(0);
        npcs.insert(id.clone(), Npc {
            id,
            name: npc.name,
            hostile: npc.hostile,
            dialogue: npc.dialogue,
            talk_index: HashMap::new(),
            max_hp: hp,
            hp,
            damage: npc.damage.unwrap_or(0),
            respawn_seconds: npc.respawn_seconds.unwrap_or(0),
            respawn_at: None,
            fighters: Vec::new(),
        });
    }

    let mut quests: Vec<Quest> = Vec::new();
    for quest in file.quests {
        quests.push(Quest {
            id: quest.id,
            giver: quest.giver,
            description: quest.description,
            objective: quest.objective,
            reward: quest.reward,
            completed: false,
            active_for: Vec::new(),
            defeated_by: Vec::new(),
        });
    }

    World {
        spawn_room: file.spawn_room,
        respawn_room: file.respawn.room,
        respawn_hp: file.respawn.hp,
        locations,
        items,
        npcs,
        quests,
    }
}

// =========== Validation ===========

// Applique les 11 règles et renvoie la liste des erreurs (vide si le monde est valide)
pub fn validate(world: &WorldFile) -> Vec<String> {
    let mut errors: Vec<String> = Vec::new();

    // --------- Règle 1 : préfixes des IDs ---------
    check_prefix(world.locations.keys(), "room.", &mut errors);
    check_prefix(world.items.keys(), "item.", &mut errors);
    check_prefix(world.npcs.keys(), "npc.", &mut errors);
    check_prefix(world.quests.iter().map(|q| &q.id), "quest.", &mut errors);

    // --------- Règle 2 : salle de départ et réapparition ---------
    if !world.locations.contains_key(&world.spawn_room) {
        errors.push(format!("spawn_room {} n'existe pas", world.spawn_room));
    }
    if !world.locations.contains_key(&world.respawn.room) {
        errors.push(format!("respawn.room {} n'existe pas", world.respawn.room));
    }
    if !(1..=100).contains(&world.respawn.hp) {
        errors.push(format!("respawn.hp doit être entre 1 et 100 (actuel : {})", world.respawn.hp));
    }
    // Les joueurs y apparaissent sans pouvoir fuir : aucun ennemi ne doit s'y trouver
    for (key, room_id) in [("spawn_room", &world.spawn_room), ("respawn.room", &world.respawn.room)] {
        if let Some(room) = world.locations.get(room_id) {
            if room.npcs.iter().any(|npc_id| world.npcs.get(npc_id).is_some_and(|npc| npc.hostile)) {
                errors.push(format!("{} {} contient un ennemi", key, room_id));
            }
        }
    }

    // --------- Règles 3 et 4 : sorties valides et réciproques ---------
    for (room_id, room) in &world.locations {
        for (direction, target) in &room.exits {
            let opposite = match opposite_of(direction) {
                Some(opposite) => opposite,
                None => {
                    errors.push(format!("{} : direction inconnue {}", room_id, direction));
                    continue;
                }
            };
            let target_room = match world.locations.get(target) {
                Some(target_room) => target_room,
                None => {
                    errors.push(format!("{} : la sortie {} mène à {} qui n'existe pas", room_id, direction, target));
                    continue;
                }
            };
            if target_room.exits.get(opposite) != Some(room_id) {
                errors.push(format!("{} : la sortie {} vers {} n'a pas de retour par {}", room_id, direction, target, opposite));
            }
        }
    }

    // --------- Règle 5 : toutes les salles accessibles depuis spawn_room ---------
    if world.locations.contains_key(&world.spawn_room) {
        let reachable = reachable_rooms(world);
        for room_id in world.locations.keys() {
            if !reachable.contains(room_id) {
                errors.push(format!("{} n'est pas accessible depuis {}", room_id, world.spawn_room));
            }
        }
    }

    // --------- Règle 6 : objets et PNJ des salles existent ---------
    // On compte au passage combien de fois chacun est placé (règles 7 et 8)
    let mut item_count: HashMap<&String, u32> = HashMap::new();
    let mut npc_count: HashMap<&String, u32> = HashMap::new();
    for (room_id, room) in &world.locations {
        for item_id in &room.items {
            if !world.items.contains_key(item_id) {
                errors.push(format!("{} : l'objet {} n'existe pas", room_id, item_id));
            }
            *item_count.entry(item_id).or_insert(0) += 1;
        }
        for npc_id in &room.npcs {
            if !world.npcs.contains_key(npc_id) {
                errors.push(format!("{} : le PNJ {} n'existe pas", room_id, npc_id));
            }
            *npc_count.entry(npc_id).or_insert(0) += 1;
        }
    }

    // --------- Règle 7 : objets placés au plus une fois, récompenses non placées ---------
    let rewards: HashSet<&String> = world.quests.iter().map(|q| &q.reward).collect();
    for item_id in world.items.keys() {
        let count = *item_count.get(item_id).unwrap_or(&0);
        let is_reward = rewards.contains(item_id);
        if count > 1 {
            errors.push(format!("{} est placé dans {} salles", item_id, count));
        }
        if count == 0 && !is_reward {
            errors.push(format!("{} n'est placé nulle part et n'est la récompense d'aucune quête", item_id));
        }
        if count > 0 && is_reward {
            errors.push(format!("{} est une récompense de quête et ne doit pas être placé dans une salle", item_id));
        }
    }

    // --------- Règle 8 : PNJ placés exactement une fois ---------
    for npc_id in world.npcs.keys() {
        let count = *npc_count.get(npc_id).unwrap_or(&0);
        if count != 1 {
            errors.push(format!("{} doit être placé dans une seule salle (actuel : {})", npc_id, count));
        }
    }

    // --------- Règle 9 : noms d'affichage uniques (sans tenir compte de la casse) ---------
    check_unique_names(world.items.iter().map(|(id, item)| (id, &item.name)), &mut errors);
    check_unique_names(world.npcs.iter().map(|(id, npc)| (id, &npc.name)), &mut errors);

    // --------- Règle 10 : statistiques de combat ---------
    for (npc_id, npc) in &world.npcs {
        // TALK fait tourner les répliques avec un modulo : une liste vide planterait
        if npc.dialogue.is_empty() {
            errors.push(format!("{} n'a aucune réplique dans dialogue", npc_id));
        }
        if npc.hostile {
            if npc.hp.unwrap_or(0) == 0 || npc.damage.unwrap_or(0) == 0 || npc.respawn_seconds.unwrap_or(0) == 0 {
                errors.push(format!("{} est hostile : hp, damage et respawn_seconds doivent être supérieurs à 0", npc_id));
            }
        } else if npc.hp.is_some() || npc.damage.is_some() || npc.respawn_seconds.is_some() {
            errors.push(format!("{} n'est pas hostile : il ne doit pas avoir hp, damage ni respawn_seconds", npc_id));
        }
    }

    // --------- Règle 11 : quêtes cohérentes ---------
    let mut quest_ids: HashSet<&String> = HashSet::new();
    let mut given_rewards: HashSet<&String> = HashSet::new();
    for quest in &world.quests {
        if !quest_ids.insert(&quest.id) {
            errors.push(format!("{} est défini plusieurs fois", quest.id));
        }
        // Un objet n'existe qu'une fois : il ne peut récompenser qu'une seule quête
        if !given_rewards.insert(&quest.reward) {
            errors.push(format!("{} : la récompense {} est déjà donnée par une autre quête", quest.id, quest.reward));
        }
        match world.npcs.get(&quest.giver) {
            None => errors.push(format!("{} : le donneur {} n'existe pas", quest.id, quest.giver)),
            Some(giver) if giver.hostile => errors.push(format!("{} : le donneur {} est hostile", quest.id, quest.giver)),
            Some(_) => {}
        }
        match &quest.objective {
            Objective::Deliver { item } => {
                if !world.items.contains_key(item) {
                    errors.push(format!("{} : l'objet à livrer {} n'existe pas", quest.id, item));
                }
            }
            Objective::Defeat { npc } => match world.npcs.get(npc) {
                None => errors.push(format!("{} : le PNJ à vaincre {} n'existe pas", quest.id, npc)),
                Some(target) if !target.hostile => errors.push(format!("{} : le PNJ à vaincre {} n'est pas hostile", quest.id, npc)),
                Some(_) => {}
            },
        }
        if !world.items.contains_key(&quest.reward) {
            errors.push(format!("{} : la récompense {} n'existe pas", quest.id, quest.reward));
        }
    }

    // Tri pour avoir toujours le même ordre (les HashMap ne garantissent pas d'ordre)
    errors.sort();
    errors
}

// --------- Fonctions utilitaires ---------

fn opposite_of(direction: &str) -> Option<&'static str> {
    for (dir, opposite) in DIRECTIONS {
        if dir == direction {
            return Some(opposite);
        }
    }
    None
}

fn check_prefix<'a>(ids: impl Iterator<Item = &'a String>, prefix: &str, errors: &mut Vec<String>) {
    for id in ids {
        if !id.starts_with(prefix) {
            errors.push(format!("{} doit commencer par {}", id, prefix));
        }
    }
}

fn check_unique_names<'a>(entries: impl Iterator<Item = (&'a String, &'a String)>, errors: &mut Vec<String>) {
    let mut seen: HashMap<String, &String> = HashMap::new();
    for (id, name) in entries {
        if let Some(other) = seen.insert(name.to_lowercase(), id) {
            errors.push(format!("{} et {} portent le même nom « {} »", other, id, name));
        }
    }
}

// Parcours en largeur depuis spawn_room : renvoie les salles que l'on peut atteindre
fn reachable_rooms(world: &WorldFile) -> HashSet<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut queue: VecDeque<String> = VecDeque::new();
    seen.insert(world.spawn_room.clone());
    queue.push_back(world.spawn_room.clone());

    while let Some(room_id) = queue.pop_front() {
        if let Some(room) = world.locations.get(&room_id) {
            for target in room.exits.values() {
                if seen.insert(target.clone()) {
                    queue.push_back(target.clone());
                }
            }
        }
    }
    seen
}

// =========== Tests ===========
#[cfg(test)]
mod tests {
    use super::*;

    // Le vrai monde du projet, inclus à la compilation
    const WORLD: &str = include_str!("../../data/world.json");

    fn world() -> WorldFile {
        serde_json::from_str(WORLD).unwrap()
    }

    // Vérifie qu'une des erreurs contient le texte attendu
    fn assert_error(world: &WorldFile, expected: &str) {
        let errors = validate(world);
        assert!(
            errors.iter().any(|e| e.contains(expected)),
            "erreur attendue : « {} », obtenues : {:?}", expected, errors
        );
    }

    #[test]
    fn monde_du_projet_valide() {
        let result = parse_world(WORLD);
        assert!(result.is_ok(), "{}", result.unwrap_err());
    }

    #[test]
    fn conversion_du_monde() {
        let w = build_world(world());
        assert_eq!(w.locations.len(), 8);
        assert_eq!(w.spawn_room, "room.place");
        assert_eq!(w.respawn_hp, 50);
        assert_eq!(w.locations["room.grotte"].items, vec!["item.minerai".to_string()]);
        assert_eq!(w.items["item.herbes"].heal, Some(30));
        assert_eq!(w.items["item.epee"].heal, None);
        let loup = &w.npcs["npc.loup"];
        assert!(loup.is_alive());
        assert_eq!((loup.hp, loup.max_hp, loup.damage), (80, 80, 12));
        assert_eq!(w.npcs["npc.brenna"].hp, 0);
        // L'ordre du fichier est conservé
        assert_eq!(w.quests[0].id, "quest.minerai");
        assert_eq!(w.quests[1].id, "quest.moulin");
        assert!(!w.quests[0].completed);
    }

    #[test]
    fn champ_inconnu_refuse() {
        let content = WORLD.replace("\"respawn_seconds\"", "\"respawn_second\"");
        assert!(parse_world(&content).is_err());
    }

    #[test]
    fn regle_1_prefixe() {
        let mut w = world();
        let room = w.locations.remove("room.pont").unwrap();
        w.locations.insert("pont".to_string(), room);
        assert_error(&w, "pont doit commencer par room.");
    }

    #[test]
    fn regle_2_hp_de_reapparition() {
        let mut w = world();
        w.respawn.hp = 0;
        assert_error(&w, "respawn.hp");
    }

    #[test]
    fn regle_3_sortie_vers_salle_inexistante() {
        let mut w = world();
        w.locations.get_mut("room.pont").unwrap().exits.insert("up".to_string(), "room.ciel".to_string());
        assert_error(&w, "room.ciel qui n'existe pas");
    }

    #[test]
    fn regle_3_direction_inconnue() {
        let mut w = world();
        let pont = w.locations.get_mut("room.pont").unwrap();
        let target = pont.exits.remove("south").unwrap();
        pont.exits.insert("sud".to_string(), target);
        assert_error(&w, "direction inconnue sud");
    }

    #[test]
    fn regle_4_sortie_sans_retour() {
        let mut w = world();
        w.locations.get_mut("room.grotte").unwrap().exits.clear();
        assert_error(&w, "n'a pas de retour");
    }

    #[test]
    fn regle_5_salle_inaccessible() {
        let mut w = world();
        // On coupe la grotte dans les deux sens : plus aucun chemin n'y mène
        w.locations.get_mut("room.grotte").unwrap().exits.clear();
        w.locations.get_mut("room.lisiere").unwrap().exits.remove("east");
        assert_error(&w, "room.grotte n'est pas accessible");
    }

    #[test]
    fn regle_6_objet_inexistant() {
        let mut w = world();
        w.locations.get_mut("room.pont").unwrap().items.push("item.fantome".to_string());
        assert_error(&w, "l'objet item.fantome n'existe pas");
    }

    #[test]
    fn regle_7_objet_place_deux_fois() {
        let mut w = world();
        w.locations.get_mut("room.pont").unwrap().items.push("item.epee".to_string());
        assert_error(&w, "item.epee est placé dans 2 salles");
    }

    #[test]
    fn regle_7_recompense_placee() {
        let mut w = world();
        w.locations.get_mut("room.pont").unwrap().items.push("item.bouclier".to_string());
        assert_error(&w, "item.bouclier est une récompense");
    }

    #[test]
    fn regle_7_objet_orphelin() {
        let mut w = world();
        w.locations.get_mut("room.auberge").unwrap().items.clear();
        assert_error(&w, "item.epee n'est placé nulle part");
    }

    #[test]
    fn regle_8_pnj_non_place() {
        let mut w = world();
        w.locations.get_mut("room.forge").unwrap().npcs.clear();
        assert_error(&w, "npc.brenna doit être placé dans une seule salle");
    }

    #[test]
    fn regle_9_nom_en_double() {
        let mut w = world();
        w.items.get_mut("item.herbes_2").unwrap().name = "herbes de soin".to_string();
        assert_error(&w, "portent le même nom");
    }

    #[test]
    fn regle_10_ennemi_sans_reapparition() {
        let mut w = world();
        w.npcs.get_mut("npc.loup").unwrap().respawn_seconds = None;
        assert_error(&w, "npc.loup est hostile");
    }

    #[test]
    fn regle_10_pnj_pacifique_avec_hp() {
        let mut w = world();
        w.npcs.get_mut("npc.brenna").unwrap().hp = Some(50);
        assert_error(&w, "npc.brenna n'est pas hostile");
    }

    #[test]
    fn regle_11_donneur_hostile() {
        let mut w = world();
        w.quests[0].giver = "npc.loup".to_string();
        assert_error(&w, "le donneur npc.loup est hostile");
    }

    #[test]
    fn regle_11_vaincre_un_pnj_pacifique() {
        let mut w = world();
        w.quests[1].objective = Objective::Defeat { npc: "npc.ancienne".to_string() };
        assert_error(&w, "npc.ancienne n'est pas hostile");
    }

    #[test]
    fn regle_11_quete_en_double() {
        let mut w = world();
        let copy = w.quests[0].clone();
        w.quests.push(copy);
        assert_error(&w, "quest.minerai est défini plusieurs fois");
    }

    #[test]
    fn regle_2_reapparition_pres_d_un_ennemi() {
        let mut w = world();
        w.respawn.room = "room.grotte".to_string();
        assert_error(&w, "respawn.room room.grotte contient un ennemi");
    }

    #[test]
    fn regle_10_dialogue_vide() {
        let mut w = world();
        w.npcs.get_mut("npc.brenna").unwrap().dialogue.clear();
        assert_error(&w, "npc.brenna n'a aucune réplique");
    }

    #[test]
    fn regle_11_recompense_donnee_deux_fois() {
        let mut w = world();
        w.quests[1].reward = w.quests[0].reward.clone();
        assert_error(&w, "est déjà donnée par une autre quête");
    }
}
