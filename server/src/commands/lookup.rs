// Recherche d'un objet ou d'un PNJ à partir de ce que tape le joueur
// Ordre de recherche (section Protocol Implementation) :
//   1. ID exact               (item.epee)
//   2. nom affiché            (Épée rouillée, sans tenir compte de la casse)
//   3. ID sans son préfixe    (epee, sans tenir compte de la casse)
// Si plusieurs candidats correspondent, le premier est retenu

// candidates : liste de (id, nom affiché) parmi lesquels chercher
pub fn find_resource(query: &str, candidates: &[(String, String)]) -> Option<String> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    let lower = query.to_lowercase();

    // 1. ID exact
    for (id, _) in candidates {
        if id == query {
            return Some(id.clone());
        }
    }
    // 2. Nom affiché
    for (id, name) in candidates {
        if name.to_lowercase() == lower {
            return Some(id.clone());
        }
    }
    // 3. ID sans préfixe : "item.epee" -> "epee"
    for (id, _) in candidates {
        let short = match id.split_once('.') {
            Some((_, short)) => short,
            None => id.as_str(),
        };
        if short.to_lowercase() == lower {
            return Some(id.clone());
        }
    }
    None
}

// =========== Tests ===========
#[cfg(test)]
mod tests {
    use super::*;

    fn candidates() -> Vec<(String, String)> {
        vec![
            ("item.epee".to_string(), "Épée rouillée".to_string()),
            ("item.herbes".to_string(), "Herbes de soin".to_string()),
        ]
    }

    #[test]
    fn par_id_exact() {
        assert_eq!(find_resource("item.epee", &candidates()), Some("item.epee".to_string()));
    }

    #[test]
    fn par_nom_en_plusieurs_mots_et_casse() {
        assert_eq!(find_resource("herbes DE soin", &candidates()), Some("item.herbes".to_string()));
        assert_eq!(find_resource("épée rouillée", &candidates()), Some("item.epee".to_string()));
    }

    #[test]
    fn par_id_sans_prefixe() {
        assert_eq!(find_resource("EPEE", &candidates()), Some("item.epee".to_string()));
    }

    #[test]
    fn introuvable() {
        assert_eq!(find_resource("bouclier", &candidates()), None);
        assert_eq!(find_resource("  ", &candidates()), None);
    }
}
