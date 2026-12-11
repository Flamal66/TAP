//! Données structurées renvoyées par le serveur (au lieu du texte formaté de `format.rs`).
//! Un client graphique en a besoin pour construire ses boutons et ses listes.

use std::collections::BTreeMap;

use serde::Deserialize;

/// La salle où se trouve le joueur.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Room {
    pub id: String,
    pub name: String,
    #[serde(default)] // le serveur peut omettre la description
    pub description: String,
    /// direction -> id de la salle d'arrivée ; BTreeMap = ordre alphabétique stable.
    #[serde(default)]
    pub exits: BTreeMap<String, String>,
}

/// Réponse complète à `LOOK`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Look {
    pub room: Room,
    #[serde(default)]
    pub players: Vec<String>,
    #[serde(default)]
    pub items: Vec<String>,
    #[serde(default)]
    pub npcs: Vec<String>,
    /// Noms d'affichage des objets présents (absent chez un ancien serveur).
    #[serde(default)]
    pub item_details: Vec<ItemDetail>,
    /// Noms et drapeaux des PNJ présents.
    #[serde(default)]
    pub npc_details: Vec<NpcDetail>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ItemDetail {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct NpcDetail {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub hostile: bool,
    #[serde(default)]
    pub quest_giver: bool,
}

impl Look {
    /// Nom réel (fourni par le serveur) d'un objet ou d'un PNJ de la salle, s'il est connu.
    pub fn real_name(&self, id: &str) -> Option<&str> {
        let item = self.item_details.iter().find(|d| d.id == id).map(|d| d.name.as_str());
        item.or_else(|| self.npc_details.iter().find(|d| d.id == id).map(|d| d.name.as_str()))
    }

    /// Le PNJ est-il hostile ?
    pub fn is_hostile(&self, id: &str) -> bool {
        self.npc_details.iter().any(|d| d.id == id && d.hostile)
    }

    /// Le PNJ donne-t-il une quête ?
    pub fn is_quest_giver(&self, id: &str) -> bool {
        self.npc_details.iter().any(|d| d.id == id && d.quest_giver)
    }
}

/// `Some(Look)` si `data` est bien une réponse `LOOK`, `None` sinon (autre commande, JSON invalide...).
pub fn parse_look(data: &str) -> Option<Look> {
    serde_json::from_str(data).ok()
}

/// `Some(liste d'ids)` si `data` est bien une réponse `INVENTORY` (un tableau JSON de chaînes).
pub fn parse_inventory(data: &str) -> Option<Vec<String>> {
    serde_json::from_str(data).ok()
}

/// Nom lisible d'un identifiant : `item.herbs` -> `Herbs`, `npc.vieux_boulanger` -> `Vieux boulanger`.
/// Heuristique locale (le serveur ne fournit pas les noms dans `LOOK`) : seul l'id sert aux commandes.
pub fn display_name(id: &str) -> String {
    let base = id.rsplit('.').next().unwrap_or(id).replace(['_', '-'], " ");
    let base = base.trim();
    let mut chars = base.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => id.to_string(),
    }
}

/// Nombre de joueurs connectés : `players=3` (RFC, réponse à `WHO` et `EVT STATS`)
/// ou l'exemple JSON du sujet `{"room": [...], "server": 3}`.
pub fn parse_player_count(data: &str) -> Option<u32> {
    if let Some(n) = data.trim().strip_prefix("players=") {
        return n.trim().parse().ok();
    }
    let v: serde_json::Value = serde_json::from_str(data).ok()?;
    u32::try_from(v.get("server")?.as_u64()?).ok()
}

/// Réponse à `TALK` : `{"npc": "...", "dialogue": "..."}`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Talk {
    pub npc: String,
    pub dialogue: String,
}

pub fn parse_talk(data: &str) -> Option<Talk> {
    serde_json::from_str(data).ok()
}

/// Les trois canaux de discussion de la RFC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Channel {
    Global,
    Room,
    Group,
}

impl Channel {
    /// Le mot-clé de portée de la RFC (`CHAT <portée> <texte>` et `EVT <portée> CHAT ...`).
    pub fn scope(self) -> &'static str {
        match self {
            Channel::Global => "GLOBAL",
            Channel::Room => "ROOM",
            Channel::Group => "GROUP",
        }
    }
}

/// Un message de discussion reçu.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatLine {
    pub author: String,
    pub text: String,
}

/// Reconnaît `EVT <portée> CHAT <pseudo> <message>` (`scope` et `data` tels que fournis par `Message::Event`).
/// `None` pour tout autre événement.
pub fn parse_chat(scope: &str, data: &str) -> Option<(Channel, ChatLine)> {
    let channel = match scope {
        "GLOBAL" => Channel::Global,
        "ROOM" => Channel::Room,
        "GROUP" => Channel::Group,
        _ => return None,
    };
    let rest = data.strip_prefix("CHAT ")?;
    let (author, text) = rest.split_once(' ')?;
    Some((channel, ChatLine { author: author.to_string(), text: text.trim().to_string() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn look_complet() {
        let raw = r#"{ "room": { "id": "loc.bakery", "name": "Village Bakery", "description": "Chaud.", "exits": {"south": "loc.square", "east": "loc.x"} }, "players": ["alice"], "items": ["item.herbs"], "npcs": [] }"#;
        let look = parse_look(raw).unwrap();
        assert_eq!(look.room.name, "Village Bakery");
        assert_eq!(look.room.description, "Chaud.");
        // BTreeMap : "east" avant "south"
        let exits: Vec<_> = look.room.exits.keys().cloned().collect();
        assert_eq!(exits, vec!["east", "south"]);
        assert_eq!(look.players, vec!["alice"]);
        assert_eq!(look.items, vec!["item.herbs"]);
        assert!(look.npcs.is_empty());
    }

    #[test]
    fn champs_optionnels_absents() {
        let look = parse_look(r#"{ "room": { "id": "loc.a", "name": "A" } }"#).unwrap();
        assert_eq!(look.room.description, "");
        assert!(look.room.exits.is_empty());
        assert!(look.players.is_empty());
    }

    #[test]
    fn autres_reponses_refusees() {
        assert_eq!(parse_look("connected"), None);
        assert_eq!(parse_look(r#"["item.herbs"]"#), None); // INVENTORY
        assert_eq!(parse_look(r#"{"hp": 10}"#), None); // STATUS
    }

    #[test]
    fn inventaire() {
        assert_eq!(parse_inventory("[]"), Some(vec![]));
        assert_eq!(
            parse_inventory(r#"["item.herbs", "item.key"]"#),
            Some(vec!["item.herbs".to_string(), "item.key".to_string()])
        );
        assert_eq!(parse_inventory(r#"{"hp": 10}"#), None); // STATUS
        assert_eq!(parse_inventory("connected"), None);
    }

    #[test]
    fn chat_par_canal() {
        let (channel, line) = parse_chat("GLOBAL", "CHAT bob salut tout le monde").unwrap();
        assert_eq!(channel, Channel::Global);
        assert_eq!(line, ChatLine { author: "bob".to_string(), text: "salut tout le monde".to_string() });
        assert_eq!(parse_chat("ROOM", "CHAT amy yo").unwrap().0, Channel::Room);
        assert_eq!(parse_chat("GROUP", "CHAT amy yo").unwrap().0, Channel::Group);
    }

    #[test]
    fn chat_refuse_les_autres_evenements() {
        assert_eq!(parse_chat("ROOM", "PRESENCE ENTER bob"), None);
        assert_eq!(parse_chat("STATS", "players=3"), None);
        assert_eq!(parse_chat("GLOBAL", "CHAT bob"), None); // pas de message
    }

    #[test]
    fn portee_rfc() {
        assert_eq!(Channel::Global.scope(), "GLOBAL");
        assert_eq!(Channel::Room.scope(), "ROOM");
        assert_eq!(Channel::Group.scope(), "GROUP");
    }

    #[test]
    fn noms_d_affichage() {
        assert_eq!(display_name("item.herbs"), "Herbs");
        assert_eq!(display_name("npc.vieux_boulanger"), "Vieux boulanger");
        assert_eq!(display_name("room.auberge"), "Auberge");
        assert_eq!(display_name("sans_point"), "Sans point");
        assert_eq!(display_name("été.épée"), "Épée");
        assert_eq!(display_name(""), "");
    }

    #[test]
    fn nombre_de_joueurs() {
        assert_eq!(parse_player_count("players=5"), Some(5));
        assert_eq!(parse_player_count(r#"{"room": ["a"], "server": 7}"#), Some(7));
        assert_eq!(parse_player_count("players=abc"), None);
        assert_eq!(parse_player_count("connected"), None);
    }

    #[test]
    fn dialogue_talk() {
        let t = parse_talk(r#"{"npc": "npc.ancienne", "dialogue": "Bonjour."}"#).unwrap();
        assert_eq!(t, Talk { npc: "npc.ancienne".to_string(), dialogue: "Bonjour.".to_string() });
        assert_eq!(parse_talk(""), None);
        assert_eq!(parse_talk("Bonjour."), None);
    }

    /// Réponse réelle du serveur (branche `serveur`, 10/11/2026) : elle contient en plus `item_details`
    /// et `npc_details`, que `Look` lit désormais.
    #[test]
    fn look_reel_du_serveur() {
        let raw = r#"{"room":{"id":"room.auberge","name":"Auberge du Sanglier","description":"Une salle basse et enfumée.","exits":{"east":"room.moulin","south":"room.place"}},"players":["testeur"],"items":["item.epee"],"npcs":[],"item_details":[{"id":"item.epee","name":"Épée rouillée"}],"npc_details":[]}"#;
        let look = parse_look(raw).unwrap();
        assert_eq!(look.room.id, "room.auberge");
        assert_eq!(look.items, vec!["item.epee"]);
        assert_eq!(look.players, vec!["testeur"]);
        assert_eq!(look.room.exits.len(), 2);
        assert_eq!(look.real_name("item.epee"), Some("Épée rouillée"));
        assert_eq!(look.real_name("item.inconnu"), None);
    }

    #[test]
    fn look_npc_details() {
        let raw = r#"{"room":{"id":"room.place","name":"Place"},"npcs":["npc.loup"],"npc_details":[{"id":"npc.loup","name":"Loup Noir","hostile":true,"quest_giver":false}]}"#;
        let look = parse_look(raw).unwrap();
        assert_eq!(look.real_name("npc.loup"), Some("Loup Noir"));
        assert!(look.is_hostile("npc.loup"));
        assert!(!look.is_quest_giver("npc.loup"));
    }
}
