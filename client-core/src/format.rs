//! Mise en forme lisible des réponses `OK ...` du serveur.
//!
//! Tout est purement local : ce qui part sur le réseau reste de la syntaxe RFC.
//! En cas de donnée inattendue (JSON invalide, champ absent...), on renvoie
//! la ligne brute pour ne jamais perdre d'information.

use serde_json::Value;

/// Met en forme les données d'une réponse `OK` selon la commande qui l'a provoquée.
/// `command` est le nom RFC en majuscules (`LOOK`...) ; pour `GROUP`, il inclut
/// la sous-commande (`GROUP CREATE`, `GROUP JOIN`...).
pub fn format_response(command: &str, data: &str) -> String {
    let formatted = match command {
        "LOOK" => json(data).and_then(|v| look(&v)),
        "INVENTORY" => json(data).and_then(|v| inventory(&v)),
        "STATUS" => json(data).and_then(|v| status(&v)),
        "ATTACK" => json(data).and_then(|v| attack(&v)),
        "QUEST" => json(data).and_then(|v| quest(&v)),
        "QUESTS" => json(data).and_then(|v| quests(&v)),
        "TALK" => talk(data),
        "WHO" => who(data),
        "MOVE" => data.strip_prefix("room=").map(|r| format!("Vous arrivez dans {}.", r)),
        "TAKE" => data.strip_prefix("taken=").map(|i| format!("Vous prenez {}.", i)),
        "DROP" => data.strip_prefix("dropped=").map(|i| format!("Vous posez {}.", i)),
        "GROUP CREATE" => group_id(data).map(|id| format!("Groupe créé{}.", id)),
        "GROUP JOIN" => group_id(data).map(|id| format!("Vous avez rejoint le groupe{}.", id)),
        "GROUP INVITE" if data.is_empty() => Some("Invitation envoyée.".to_string()),
        "GROUP LEAVE" if data.is_empty() => Some("Vous avez quitté le groupe.".to_string()),
        "QUIT" if data == "bye" => Some("Au revoir !".to_string()),
        _ => None,
    };
    formatted.unwrap_or_else(|| data.to_string())
}

/// Met en forme une erreur `ERR <code> <texte>` : traduit les codes standard de la RFC (section 8.2).
/// Le texte du serveur peut avoir des précisions après le mot-clé : elles sont gardées entre parenthèses.
/// Code ou message inconnu : `erreur <code> : <texte>` tel quel.
pub fn format_error(code: u16, text: &str) -> String {
    let (key, extra) = match text.split_once(' ') {
        Some((k, e)) => (k, e.trim()),
        None => (text, ""),
    };
    let meaning = match (code, key) {
        (201, "NAME_IN_USE") => Some("Ce pseudo est déjà utilisé."),
        (301, "NO_EXIT") => Some("Vous ne pouvez pas aller dans cette direction."),
        (401, "NOT_IN_GROUP") => Some("Vous n'êtes dans aucun groupe."),
        (402, "ALREADY_IN_GROUP") => Some("Vous êtes déjà dans un groupe."),
        (404, "ITEM_NOT_FOUND") => Some("Cet objet n'est pas ici."),
        (404, "ITEM_NOT_IN_INVENTORY") => Some("Cet objet n'est pas dans votre inventaire."),
        (404, "NPC_NOT_FOUND") => Some("Ce PNJ n'est pas ici."),
        (404, "GROUP_NOT_FOUND") => Some("Groupe introuvable (utilisez le pseudo du chef)."),
        (405, "NPC_NOT_HOSTILE") => Some("Ce PNJ ne peut pas être attaqué."),
        (406, "NO_QUEST_AVAILABLE") => Some("Aucune quête disponible."),
        (900, "CONNECTION_FAILED") => Some("La connexion a échoué."),
        (901, "SEND_FAILED") => Some("L'envoi du message a échoué."),
        _ => None,
    };
    match meaning {
        Some(m) if extra.is_empty() => format!("erreur {} : {}", code, m),
        Some(m) => format!("erreur {} : {} ({})", code, m, extra),
        None => format!("erreur {} : {}", code, text),
    }
}

/// Met en forme un événement asynchrone `EVT <portée> <données>`.
/// Format inattendu : on garde l'affichage brut `[portée] données`.
pub fn format_event(scope: &str, data: &str) -> String {
    let (kind, rest) = match data.split_once(' ') {
        Some((k, r)) => (k, r.trim()),
        None => (data, ""),
    };
    let formatted = match (scope, kind) {
        ("ROOM", "PRESENCE") => match rest.split_once(' ') {
            Some(("ENTER", user)) if !user.is_empty() => Some(format!("→ {} entre dans la salle.", user)),
            Some(("LEAVE", user)) if !user.is_empty() => Some(format!("← {} quitte la salle.", user)),
            _ => None,
        },
        ("ROOM", "CHAT") => chat("salle", rest),
        ("GLOBAL", "CHAT") => chat("global", rest),
        ("GROUP", "CHAT") => chat("groupe", rest),
        ("GROUP", "INVITE") if !rest.is_empty() => Some(format!("{} vous invite dans son groupe.", rest)),
        ("GROUP", "JOIN") if !rest.is_empty() => Some(format!("{} a rejoint le groupe.", rest)),
        ("GROUP", "LEAVE") if !rest.is_empty() => Some(format!("{} a quitté le groupe.", rest)),
        ("STATS", _) => data
            .strip_prefix("players=")
            .map(|n| format!("Joueurs connectés : {}", n)),
        _ => None,
    };
    formatted.unwrap_or_else(|| format!("[{}] {}", scope, data))
}

/// `<pseudo> <message>` -> `[canal] pseudo : message`.
fn chat(channel: &str, rest: &str) -> Option<String> {
    let (user, msg) = rest.split_once(' ')?;
    Some(format!("[{}] {} : {}", channel, user, msg.trim()))
}

/// `group=3` -> `" (n°3)"`. Tolère `group = 3`, et renvoie `""` si l'identifiant est vide.
fn group_id(data: &str) -> Option<String> {
    let id = data.strip_prefix("group")?.trim_start().strip_prefix('=')?.trim();
    Some(if id.is_empty() { String::new() } else { format!(" (n°{})", id) })
}

fn json(data: &str) -> Option<Value> {
    serde_json::from_str(data).ok()
}

/// Texte d'une valeur JSON (chaîne ou nombre), sans guillemets.
fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn list(v: &Value) -> Option<Vec<String>> {
    v.as_array()?.iter().map(text).collect()
}

/// "a, b, c" ou "aucun".
fn join_or_none(items: &[String]) -> String {
    if items.is_empty() {
        "aucun".to_string()
    } else {
        items.join(", ")
    }
}

fn look(v: &Value) -> Option<String> {
    let room = v.get("room")?;
    let name = text(room.get("name")?)?;
    let id = room.get("id").and_then(text);
    let desc = room.get("description").and_then(text).unwrap_or_default();

    let mut exits: Vec<String> = room
        .get("exits")
        .and_then(Value::as_object)
        .map(|m| m.iter().filter_map(|(d, to)| Some(format!("{} → {}", d, text(to)?))).collect())
        .unwrap_or_default();
    exits.sort();

    let players = v.get("players").and_then(list).unwrap_or_default();
    let items = v.get("items").and_then(list).unwrap_or_default();
    let npcs = v.get("npcs").and_then(list).unwrap_or_default();

    let title = match id {
        Some(id) => format!("== {} ({}) ==", name, id),
        None => format!("== {} ==", name),
    };
    Some(format!(
        "{}\n{}\nSorties : {}\nJoueurs : {}\nObjets  : {}\nPNJ     : {}",
        title,
        desc,
        join_or_none(&exits),
        join_or_none(&players),
        join_or_none(&items),
        join_or_none(&npcs),
    ))
}

fn inventory(v: &Value) -> Option<String> {
    let items = list(v)?;
    if items.is_empty() {
        return Some("Inventaire : vide".to_string());
    }
    let lines: Vec<String> = items.iter().map(|i| format!("  - {}", i)).collect();
    Some(format!("Inventaire :\n{}", lines.join("\n")))
}

fn status(v: &Value) -> Option<String> {
    Some(format!(
        "PV : {}/{} — état : {}",
        text(v.get("hp")?)?,
        text(v.get("max_hp")?)?,
        text(v.get("status")?)?
    ))
}

fn attack(v: &Value) -> Option<String> {
    Some(format!(
        "Dégâts infligés : {} — PV de la cible : {} — vos PV : {} ({})",
        text(v.get("damage")?)?,
        text(v.get("target_hp")?)?,
        text(v.get("attacker_hp")?)?,
        text(v.get("status")?)?
    ))
}

fn quest(v: &Value) -> Option<String> {
    let mut out = format!(
        "Quête {} [{}]\n  {}",
        text(v.get("quest_id")?)?,
        text(v.get("status")?)?,
        text(v.get("description")?)?
    );
    if let Some(reward) = v.get("reward").and_then(text) {
        out.push_str(&format!("\n  Récompense : {}", reward));
    }
    Some(out)
}

fn quests(v: &Value) -> Option<String> {
    let arr = v.as_array()?;
    if arr.is_empty() {
        return Some("Aucune quête.".to_string());
    }
    let mut lines = Vec::new();
    for q in arr {
        let mut line = format!("  - {} [{}]", text(q.get("quest_id")?)?, text(q.get("status")?)?);
        if let Some(p) = q.get("progress").and_then(text) {
            line.push_str(&format!(" {}", p));
        }
        lines.push(line);
    }
    Some(format!("Quêtes :\n{}", lines.join("\n")))
}

/// RFC : `OK <texte>` ; exemple du sujet : `OK {"npc": ..., "dialogue": ...}`.
/// Les deux formes sont acceptées.
fn talk(data: &str) -> Option<String> {
    let v = json(data)?;
    Some(format!("{} : « {} »", text(v.get("npc")?)?, text(v.get("dialogue")?)?))
}

/// RFC : `OK players=<n>` ; exemple du sujet : `OK {"room": [...], "server": n}`.
fn who(data: &str) -> Option<String> {
    if let Some(n) = data.strip_prefix("players=") {
        return Some(format!("Joueurs connectés : {}", n));
    }
    let v = json(data)?;
    let room = v.get("room").and_then(list)?;
    Some(format!(
        "Dans la salle ({}) : {}\nSur le serveur : {}",
        room.len(),
        join_or_none(&room),
        text(v.get("server")?)?
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn look_formate() {
        let raw = r#"{ "room": { "id": "loc.bakery", "name": "Village Bakery", "description": "Chaud.", "exits": {"south": "loc.square", "east": "loc.x"} }, "players": ["alice"], "items": ["item.herbs"], "npcs": [] }"#;
        let out = format_response("LOOK", raw);
        assert_eq!(
            out,
            "== Village Bakery (loc.bakery) ==\nChaud.\nSorties : east → loc.x, south → loc.square\nJoueurs : alice\nObjets  : item.herbs\nPNJ     : aucun"
        );
    }

    #[test]
    fn json_invalide_renvoie_brut() {
        assert_eq!(format_response("LOOK", "{ pas du json"), "{ pas du json");
        assert_eq!(format_response("STATUS", r#"{"hp": 80}"#), r#"{"hp": 80}"#);
    }

    #[test]
    fn inventaire() {
        assert_eq!(format_response("INVENTORY", "[]"), "Inventaire : vide");
        assert_eq!(
            format_response("INVENTORY", r#"["item.herbs", "item.loaf_bread"]"#),
            "Inventaire :\n  - item.herbs\n  - item.loaf_bread"
        );
    }

    #[test]
    fn statut_et_combat() {
        assert_eq!(
            format_response("STATUS", r#"{"hp": 80, "max_hp": 100, "status": "healthy"}"#),
            "PV : 80/100 — état : healthy"
        );
        assert_eq!(
            format_response("ATTACK", r#"{"attacker_hp": 80, "target_hp": 15, "damage": 10, "status": "combat"}"#),
            "Dégâts infligés : 10 — PV de la cible : 15 — vos PV : 80 (combat)"
        );
    }

    #[test]
    fn quetes() {
        assert_eq!(
            format_response("QUEST", r#"{"quest_id": "fetch_herbs", "description": "Apporte 3 herbes", "reward": "gold_coin", "status": "available"}"#),
            "Quête fetch_herbs [available]\n  Apporte 3 herbes\n  Récompense : gold_coin"
        );
        assert_eq!(
            format_response("QUESTS", r#"[{"quest_id": "a", "status": "active", "progress": "1/3"}, {"quest_id": "b", "status": "completed"}]"#),
            "Quêtes :\n  - a [active] 1/3\n  - b [completed]"
        );
        assert_eq!(format_response("QUESTS", "[]"), "Aucune quête.");
    }

    #[test]
    fn talk_et_who_deux_formes() {
        assert_eq!(format_response("TALK", "Welcome!"), "Welcome!");
        assert_eq!(
            format_response("TALK", r#"{"npc": "guard", "dialogue": "Stay safe."}"#),
            "guard : « Stay safe. »"
        );
        assert_eq!(format_response("WHO", "players=5"), "Joueurs connectés : 5");
        assert_eq!(
            format_response("WHO", r#"{"room": ["alice", "bob"], "server": 5}"#),
            "Dans la salle (2) : alice, bob\nSur le serveur : 5"
        );
    }

    #[test]
    fn deplacements_et_objets() {
        assert_eq!(format_response("MOVE", "room=loc.bakery"), "Vous arrivez dans loc.bakery.");
        assert_eq!(format_response("TAKE", "taken=item.herbs"), "Vous prenez item.herbs.");
        assert_eq!(format_response("DROP", "dropped=item.herbs"), "Vous posez item.herbs.");
        assert_eq!(format_response("QUIT", "bye"), "Au revoir !");
    }

    #[test]
    fn autres_commandes_inchangees() {
        assert_eq!(format_response("GROUP", "group=3"), "group=3");
        assert_eq!(format_response("GROUP KICK", ""), "");
        assert_eq!(format_response("CHAT", ""), "");
    }

    #[test]
    fn evenements() {
        assert_eq!(format_event("ROOM", "PRESENCE ENTER alice"), "→ alice entre dans la salle.");
        assert_eq!(format_event("ROOM", "PRESENCE LEAVE alice"), "← alice quitte la salle.");
        assert_eq!(format_event("ROOM", "CHAT bob salut tout le monde"), "[salle] bob : salut tout le monde");
        assert_eq!(format_event("GLOBAL", "CHAT alice Hello everyone"), "[global] alice : Hello everyone");
        assert_eq!(format_event("GROUP", "CHAT carl on y va"), "[groupe] carl : on y va");
        assert_eq!(format_event("GROUP", "INVITE dave"), "dave vous invite dans son groupe.");
        assert_eq!(format_event("GROUP", "JOIN eve"), "eve a rejoint le groupe.");
        assert_eq!(format_event("GROUP", "LEAVE eve"), "eve a quitté le groupe.");
        assert_eq!(format_event("STATS", "players=5"), "Joueurs connectés : 5");
    }

    #[test]
    fn evenement_inconnu_renvoye_brut() {
        assert_eq!(format_event("WORLD", "BOOM 3"), "[WORLD] BOOM 3");
        assert_eq!(format_event("ROOM", "PRESENCE ENTER"), "[ROOM] PRESENCE ENTER");
        assert_eq!(format_event("GLOBAL", "CHAT alice"), "[GLOBAL] CHAT alice");
    }

    #[test]
    fn groupes() {
        assert_eq!(format_response("GROUP CREATE", "group=3"), "Groupe créé (n°3).");
        assert_eq!(format_response("GROUP JOIN", "group=3"), "Vous avez rejoint le groupe (n°3).");
        // le serveur actuel renvoie `group =` sans identifiant
        assert_eq!(format_response("GROUP CREATE", "group ="), "Groupe créé.");
        assert_eq!(format_response("GROUP INVITE", ""), "Invitation envoyée.");
        assert_eq!(format_response("GROUP LEAVE", ""), "Vous avez quitté le groupe.");
        // forme inattendue : ligne brute
        assert_eq!(format_response("GROUP JOIN", "oups"), "oups");
    }

    #[test]
    fn erreurs_traduites() {
        assert_eq!(format_error(201, "NAME_IN_USE"), "erreur 201 : Ce pseudo est déjà utilisé.");
        assert_eq!(format_error(404, "ITEM_NOT_FOUND"), "erreur 404 : Cet objet n'est pas ici.");
        assert_eq!(
            format_error(404, "ITEM_NOT_IN_INVENTORY"),
            "erreur 404 : Cet objet n'est pas dans votre inventaire."
        );
        assert_eq!(format_error(404, "NPC_NOT_FOUND"), "erreur 404 : Ce PNJ n'est pas ici.");
        assert_eq!(
            format_error(404, "GROUP_NOT_FOUND"),
            "erreur 404 : Groupe introuvable (utilisez le pseudo du chef)."
        );
        assert_eq!(format_error(301, "NO_EXIT north"), "erreur 301 : Vous ne pouvez pas aller dans cette direction. (north)");
    }

    #[test]
    fn erreur_inconnue_inchangee() {
        assert_eq!(format_error(999, "BOOM"), "erreur 999 : BOOM");
        // bon texte mais mauvais code : pas de traduction hasardeuse
        assert_eq!(format_error(500, "NAME_IN_USE"), "erreur 500 : NAME_IN_USE");
    }
}
