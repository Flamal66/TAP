pub mod combat;
pub mod group;
pub mod item;
pub mod lookup;
pub mod npc;
pub mod player;
pub mod quest;
pub mod world;

#[cfg(test)]
pub mod test_utils;

use crate::models::game_states;
use crate::outcome::{Outcome, Target};

use self::combat::{handle_attack, handle_defend, handle_flee, handle_status};
use self::npc::handle_talk;
use self::quest::{handle_quest, handle_quests};
use self::player::{handle_look, handle_move};

use self::world::{handle_chat, handle_quit, handle_who};

use self::group::{handle_g_create, handle_g_invite, handle_g_join, handle_g_leave};

use self::item::{handle_drop, handle_inventory, handle_take, handle_use_item};

pub fn check_command(
    command: &str,
    username: &str,
    game_states: &mut game_states::GameState,
) -> Outcome {
    // Avant toute commande : LOOK, TAKE (garde), TALK et ATTACK voient les ennemis réapparus
    let respawned = game_states.world.update_respawns();

    let (mut clear_command, args) = parser(command);
    clear_command = clear_command.to_uppercase();
    let outcome = match clear_command.trim() {
        "CONNECT" => Outcome::err(202, "ALREADY_CONNECTED"),
        "LOOK" => handle_look(username, game_states),
        "QUIT" => handle_quit(username),
        "CHAT" => handle_chat(username, &args, game_states),
        "WHO" => handle_who(username, game_states),
        "ATTACK" => handle_attack(username, &args, game_states),
        "DEFEND" => handle_defend(username, game_states),
        "FLEE" => handle_flee(username, game_states),
        "MOVE" => handle_move(username, &args, game_states),
        "GROUP CREATE" => handle_g_create(username, &args, game_states),
        "GROUP INVITE" => handle_g_invite(username, &args, game_states),
        "GROUP JOIN" => handle_g_join(username, &args, game_states),
        "GROUP LEAVE" => handle_g_leave(username, game_states),
        "TAKE" => handle_take(username, &args, game_states),
        "DROP" => handle_drop(username, &args, game_states),
        "INVENTORY" => handle_inventory(username, game_states),
        "USE_ITEM" => handle_use_item(username, &args, game_states),
        "TALK" => handle_talk(username, &args, game_states),
        "STATUS" => handle_status(username, game_states),
        "QUEST" => handle_quest(username, &args, game_states),
        "QUESTS" => handle_quests(username, game_states),
        _ => Outcome::err(400, "UNKNOWN_COMMAND"),
    };
    // Les ennemis réapparus sont annoncés à leur salle, après la réponse
    respawned.into_iter().fold(outcome, |outcome, (room, npc_id)| {
        outcome.with_event(Target::Room(room), format!("ROOM NPC RESPAWN {}", npc_id))
    })
}

fn parser(command: &str) -> (String, String) {
    let mut args = String::new();
    let clear_command;

    // Nettoyer la commande (suppression des espaces et du \n)
    let command = command.trim();

    let command_split = command.split_once(' ');

    if let Some((cmd, arg)) = command_split {
        if cmd.to_uppercase() == "GROUP" {
            let (sub_cmd, sub_arg) = arg.split_once(' ').unwrap_or((arg, ""));

            clear_command = String::from(cmd) + " " + sub_cmd;
            args = String::from(sub_arg.trim());
        } else {
            clear_command = String::from(cmd);
            args = String::from(arg.trim());
        }
    } else {
        clear_command = String::from(command);
    }

    (clear_command, args)
}
