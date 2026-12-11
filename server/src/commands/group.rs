use crate::{models::game_states::GameState, outcome::Outcome};
use crate::models::group::Group;
use crate::outcome::{Target};

// Fonction pour créer un groupe
pub fn handle_g_create(username: &str, group_expected: &str, game_states: &mut GameState) -> Outcome {
    // Nom facultatif (notre extension) : sans argument, le serveur choisit grp-<n> comme dans la RFC
    let group_expected: String = match group_expected.trim() {
        "" => (1..)
            .map(|n| format!("grp-{}", n))
            .find(|id| !game_states.groups.contains_key(id))
            .unwrap_or_default(),
        name => name.to_string(),
    };
    
    // Vérifier que le joueur existe
    match game_states.players.get_mut(username) {
        Some(player) => {
            // Verifier qu'il n'appartient pas a un groupe
            match player.group_id {
                Some(_) => {
                    Outcome::err(402, "ALREADY_IN_GROUP")
                }
                None => {
                    //Vérifier que le group_id n'exite pas déjà
                    match game_states.groups.get(&group_expected) {
                        Some(_) => {
                            Outcome::err(403, "INVALID_GROUP_NAME")
                        }
                        None => {
                            let mut new_group = Group{
                                leader: username.to_string(),
                                members: Vec::new()
                            };
                            new_group.members.push(username.to_string());
                            game_states.groups.insert(group_expected.to_string(),new_group);
                            player.group_id = Some(group_expected.to_string());
                            let data = format!("group={}", group_expected);
                            Outcome::ok(data)
                        }
                    }
                }
            }
        }
        None => {
            Outcome::err(500, "INTERNAL_ERROR")
        }
    }
}

// Fonction pour inviter un joueur dans le groupe
pub fn handle_g_invite(username: &str, player_invited: &str, game_states: &mut GameState) -> Outcome {
    // Vérifier que le joueur existe
    match game_states.players.get(username) {
        Some(player) => {
            // Vérifier que le joueur est bien dans un groupe
            match player.group_id.clone() {
                Some(group_id) => {
                    // Verifier que le joueur est leader
                    if let Some(group) = game_states.groups.get(&group_id){
                        if !(group.leader == username){
                            return Outcome::err(414, "PLAYER_NOT_LEADER");
                        }
                    }
                    // Vérifier que le joueur invité existe
                    match game_states.players.get(player_invited) {
                        Some(invite_player) => {
                            // Verifier que le joueur invité n'est pas dans un groupe
                            match invite_player.group_id {
                                Some(_) => {
                                    Outcome::err(402, "ALREADY_IN_GROUP")
                                }
                                None => {
                                    game_states.invitations.insert(
                                        player_invited.to_string(),
                                        group_id.clone(),
                                    );
                                    Outcome::ok("").with_event(
                                        Target::Player(player_invited.to_string()),
                                        format!("GROUP INVITE {}", username),
                                    )
                                }
                            }
                        }
                        None => {
                            Outcome::err(404, "PLAYER_NOT_FOUND")
                        } 
                    }
                }
                None => {
                    Outcome::err(404, "GROUP_NOT_FOUND")
                }
            }
        }
        None => {
            Outcome::err(500, "INTERNAL_ERROR")
        }
    }
}

// Fonction pour rejoindre un groupe
pub fn handle_g_join(
    username: &str,
    leader_name: &str,
    game_states: &mut GameState,
) -> Outcome {
    // Vérifier que le joueur existe
    if !game_states.players.contains_key(username) {
        return Outcome::err(500, "INTERNAL_ERROR");
    }

    // Vérifier que le joueur n'appartient pas déjà à un groupe
    if let Some(player) = game_states.players.get(username) {
        if player.group_id.is_some() {
            return Outcome::err(402, "ALREADY_IN_GROUP");
        }
    }

    // Trouver le groupe correspondant au leader
    let group_id = match game_states.groups.iter()
        .find(|(_, group)| group.leader == leader_name)
    {
        Some((id, _)) => id.clone(),
        None => return Outcome::err(404, "GROUP_NOT_FOUND"),
    };

    // Vérifier que le joueur possède une invitation pour ce groupe
    match game_states.invitations.get(username) {
        Some(invited_group) if invited_group == &group_id => {}
        _ => return Outcome::err(409, "NOT_INVITED"),
    }

    // Ajouter le joueur aux membres du groupe
    if let Some(group) = game_states.groups.get_mut(&group_id) {
        group.members.push(username.to_string());
    } else {
        return Outcome::err(500, "INTERNAL_ERROR");
    }

    // Mettre à jour le group_id du joueur
    if let Some(player) = game_states.players.get_mut(username) {
        player.group_id = Some(group_id.clone());
    }

    // Supprimer l'invitation utilisée
    game_states.invitations.remove(username);

    // Répondre et prévenir les membres du groupe
    Outcome::ok(format!("group={}", group_id))
        .with_event(
            Target::Group(group_id),
            format!("GROUP JOIN {}", username),
        )
}

// Fonction pour quitter un groupe
pub fn handle_g_leave(username: &str, game_states: &mut GameState) -> Outcome {
    let mut is_empty = false;
    let mut is_leader = false;

    //Vérfier que le joueur existe
    match game_states.players.get_mut(username) {
        Some(player) => {
            // Vérifier que le joueur est bien dans un groupe
            match player.group_id.clone() {
                Some(group_id) => {
                    //Supprimer le joueur du groupe
                    if let Some(group) = game_states.groups.get_mut(&group_id) {
                        //Vérifier si le joueur est leader
                        if username == group.leader {
                            is_leader = true;
                        }
                        
                        if let Some(index) = group.members.iter().position(|x | x == username) {
                            group.members.remove(index);
                            
                            // Verifier si le groupe est vide
                            is_empty = group.members.is_empty();
                        }

                        // Definir nouveau leader
                        if is_leader && !is_empty {
                            if let Some(new_leader) = group.members.first() {
                                group.leader = new_leader.clone();
                            }
                        }
                    }

                    // Supprimer le groupe si vide
                    if is_empty {
                        game_states.groups.remove(&group_id);
                    }
                    player.group_id = None;

                    Outcome::ok("").with_event(
                        Target::Group(group_id.clone()),
                        format!("GROUP LEAVE {}", username),
                        )
                }
                None => {
                    Outcome::err(401, "NOT_IN_GROUP")
                }
            }
        }
        None => {
            Outcome::err(500, "INTERNAL_ERROR")
        }  
    }
}

// =========== Tests ===========
#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_utils::state_with;

    #[test]
    fn nom_facultatif() {
        let mut state = state_with(&[("alice", "room.place"), ("bob", "room.place"), ("carl", "room.place")]);
        assert_eq!(handle_g_create("alice", "", &mut state).response, "OK group=grp-1\n");
        assert_eq!(handle_g_create("bob", "g1", &mut state).response, "OK group=g1\n");
        assert_eq!(handle_g_create("carl", "", &mut state).response, "OK group=grp-2\n");
    }
}
