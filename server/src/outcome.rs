// Contrat entre les commandes du jeu et la partie réseau :
// une commande n'écrit jamais sur un socket, elle renvoie un Outcome
// avec la réponse pour le joueur et les événements à envoyer aux autres.
// Chaque ligne finit déjà par \n, la partie réseau l'envoie telle quelle

// Destinataires d'un événement
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    // Un seul joueur, par son pseudo
    Player(String),
    // Tous les joueurs d'une salle, par l'id de la salle
    Room(String),
    // Tous les joueurs d'une salle sauf un (en général l'auteur de l'action)
    RoomExcept { room: String, except: String },
    // Tous les membres d'un groupe, par l'id du groupe
    Group(String),
    // Tous les joueurs connectés
    All,
}

// Une ligne d'événement et ses destinataires
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub target: Target,
    pub line: String,
}

// Résultat d'une commande
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    // "OK ..." ou "ERR ..." pour le joueur qui a envoyé la commande
    pub response: String,
    // Événements envoyés après la réponse, dans cet ordre
    pub events: Vec<Event>,
}

impl Outcome {
    // Réponse de succès : "OK" seul ou "OK <data>"
    pub fn ok(data: impl Into<String>) -> Self {
        let data = data.into();
        let response = if data.is_empty() {
            String::from("OK\n")
        } else {
            format!("OK {}\n", data)
        };
        Outcome { response, events: Vec::new() }
    }

    // Réponse d'erreur : "ERR <code> <MESSAGE>"
    pub fn err(code: u16, message: &str) -> Self {
        Outcome {
            response: format!("ERR {} {}\n", code, message),
            events: Vec::new(),
        }
    }

    // Ajoute un événement, data est ce qui suit "EVT " (ex : "ROOM PRESENCE ENTER alice")
    pub fn with_event(mut self, target: Target, data: impl Into<String>) -> Self {
        self.events.push(Event {
            target,
            line: format!("EVT {}\n", data.into()),
        });
        self
    }
}

// =========== Tests ===========
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ok_sans_donnees() {
        assert_eq!(Outcome::ok("").response, "OK\n");
    }

    #[test]
    fn ok_avec_donnees() {
        assert_eq!(Outcome::ok("taken=item.epee").response, "OK taken=item.epee\n");
    }

    #[test]
    fn format_erreur() {
        assert_eq!(Outcome::err(301, "NO_EXIT").response, "ERR 301 NO_EXIT\n");
    }

    #[test]
    fn ordre_des_evenements() {
        let outcome = Outcome::ok("room=room.auberge")
            .with_event(Target::Room("room.place".into()), "ROOM PRESENCE LEAVE alice")
            .with_event(
                Target::RoomExcept { room: "room.auberge".into(), except: "alice".into() },
                "ROOM PRESENCE ENTER alice",
            );
        assert_eq!(outcome.events.len(), 2);
        assert_eq!(outcome.events[0].line, "EVT ROOM PRESENCE LEAVE alice\n");
        assert_eq!(outcome.events[1].line, "EVT ROOM PRESENCE ENTER alice\n");
    }
}
