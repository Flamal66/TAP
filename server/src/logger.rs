// Journalisation structurée : une ligne JSON par événement, avec horodatage et niveau.
// INFO va sur la sortie standard, WARN et ERROR sur la sortie d'erreur.

use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

// Construit la ligne : {"ts_ms", "level", "event", ...champs}
fn entry(level: &str, event: &str, fields: Value) -> Value {
    let ts_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let mut line = json!({"ts_ms": ts_ms, "level": level, "event": event});
    if let (Value::Object(line), Value::Object(fields)) = (&mut line, fields) {
        line.extend(fields);
    }
    line
}

pub fn log(level: &str, event: &str, fields: Value) {
    let line = entry(level, event, fields);
    if level == "INFO" {
        println!("{}", line);
    } else {
        eprintln!("{}", line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ligne_json_avec_champs() {
        let line = entry("WARN", "response", json!({"player": "alice", "response": "ERR 404 X"}));
        assert_eq!(line["level"], "WARN");
        assert_eq!(line["event"], "response");
        assert_eq!(line["player"], "alice");
        assert!(line["ts_ms"].as_u64().unwrap() > 0);
    }
}
