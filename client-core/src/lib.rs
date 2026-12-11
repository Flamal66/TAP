pub mod data;
pub mod format;
pub use data::{
    display_name, parse_chat, parse_inventory, parse_look, parse_player_count, parse_talk, Channel, ChatLine, ItemDetail,
    Look, NpcDetail, Room, Talk,
};
pub use format::{format_error, format_event, format_response};

#[derive(Debug, PartialEq)]
pub enum Message {
    Response(String),
    Error { code: u16, text: String },
    Event { scope: String, data: String },
    Unknown(String),
}

pub fn parse_line(line: &str) -> Message {
    if line == "OK" {
        return Message::Response(String::new());
    }
    if let Some(rest) = line.strip_prefix("OK ") {
        return Message::Response(rest.to_string());
    }
    if let Some(rest) = line.strip_prefix("ERR ") {
        if let Some((code, text)) = rest.split_once(' ') {
            if let Ok(code) = code.parse::<u16>() {
                return Message::Error { code, text: text.to_string() };
            }
        }
    }
    if let Some(rest) = line.strip_prefix("EVT ") {
        if let Some((scope, data)) = rest.split_once(' ') {
            return Message::Event {
                scope: scope.to_string(),
                data: data.to_string(),
            };
        }
    }
    Message::Unknown(line.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reponse_ok() {
        assert_eq!(parse_line("OK connected"), Message::Response("connected".to_string()));
        assert_eq!(parse_line("OK"), Message::Response(String::new()));
    }

    #[test]
    fn erreur() {
        assert_eq!(
            parse_line("ERR 201 NAME_IN_USE"),
            Message::Error { code: 201, text: "NAME_IN_USE".to_string() }
        );
    }

    #[test]
    fn evenement() {
        assert_eq!(
            parse_line("EVT GLOBAL CHAT bob salut"),
            Message::Event { scope: "GLOBAL".to_string(), data: "CHAT bob salut".to_string() }
        );
    }

    #[test]
    fn ligne_inconnue() {
        assert_eq!(parse_line("n'importe quoi"), Message::Unknown("n'importe quoi".to_string()));
    }
}
