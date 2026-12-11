use std::collections::HashMap;
use std::time::Instant;

// PNJ du monde, avec son état pendant la partie
pub struct Npc {
    pub id: String,
    pub name: String,
    pub hostile: bool,
    // Répliques données à tour de rôle par TALK
    pub dialogue: Vec<String>,
    // Prochaine réplique pour chaque joueur (pseudo -> index dans dialogue)
    pub talk_index: HashMap<String, usize>,
    // Statistiques de combat (à 0 pour les PNJ non hostiles)
    pub max_hp: u32,
    pub hp: u32,
    pub damage: u32,
    pub respawn_seconds: u64,
    // Moment où un ennemi vaincu réapparaît (None = vivant)
    pub respawn_at: Option<Instant>,
    // Pseudos des joueurs qui combattent cet ennemi
    pub fighters: Vec<String>,
}

impl Npc {
    pub fn is_alive(&self) -> bool {
        self.respawn_at.is_none()
    }

    // Fait réapparaître l'ennemi si son délai est écoulé ; true s'il vient de réapparaître
    pub fn update_respawn(&mut self) -> bool {
        match self.respawn_at {
            Some(respawn_at) if Instant::now() >= respawn_at => {
                self.hp = self.max_hp;
                self.respawn_at = None;
                true
            }
            _ => false,
        }
    }
}
