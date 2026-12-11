use crate::world_loader::Objective;

// Quête du monde : elle est globale, le premier joueur qui la termine la clôt pour tous
pub struct Quest {
    pub id: String,
    pub giver: String,
    pub description: String,
    pub objective: Objective,
    pub reward: String,
    pub completed: bool,
    // Joueurs qui ont accepté la quête avec QUEST <npc>
    pub active_for: Vec<String>,
    // Joueurs qui ont tué la cible d'une quête defeat pendant qu'elle était active pour eux
    pub defeated_by: Vec<String>,
}
