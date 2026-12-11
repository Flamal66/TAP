use std::io::{self, BufRead, BufReader, IsTerminal, Write};
use std::net::TcpStream;
use std::collections::VecDeque;
use std::process;
use std::sync::{Arc, Mutex};
use std::thread;
use client_core::{format_error, format_event, format_response, parse_line, Message};

/// Commandes envoyées dont la réponse n'est pas encore arrivée (le serveur répond dans l'ordre).
type Pending = Arc<Mutex<VecDeque<String>>>;

fn main() {
    if let Err(e) = run() {
        eprint_error(&format!("Erreur : {}", e));
        process::exit(1);
    }
}

fn run() -> io::Result<()> {
    // on appelle le serveur
    let addr = std::env::args().nth(1).unwrap_or_else(|| "127.0.0.1:7878".to_string());
    let stream = TcpStream::connect(&addr)
        .map_err(|e| io::Error::new(e.kind(), format!("connexion à {} impossible : {}", addr, e)))?;

    // 2 variables, une pour ecouter et une pour parler
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);

    handshake(&mut reader, &mut writer)?;

    let pending: Pending = Arc::new(Mutex::new(VecDeque::new()));

    // thread d'écoute
    let pending_rx = Arc::clone(&pending);
    // le thread d'écoute a son propre handle d'écriture : il envoie un LOOK après un MOVE réussi
    let mut writer_rx = writer.try_clone()?;
    let listener = thread::spawn(move || {
        let mut said_bye = false;
        for line in reader.lines() {
            match line {
                Ok(l) => {
                    let msg = parse_line(&l);
                    if display(&msg, &pending_rx) {
                        // MOVE réussi : on décrit la nouvelle salle (son nom, pas seulement son id)
                        let _ = send(&mut writer_rx, &pending_rx, "LOOK");
                    }
                    if msg == Message::Response("bye".to_string()) {
                        said_bye = true;
                    }
                }
                Err(e) => {
                    eprint_error(&format!("Erreur de lecture : {}", e));
                    break;
                }
            }
        }
        if said_bye {
            process::exit(0); // départ volontaire (QUIT)
        }
        print_error("Connexion perdue...");
        process::exit(1);
    });

    // thread principal (envoie les commandes au serveur)
    let mut input = String::new();

    let interactive = io::stdin().is_terminal() && colors_enabled();
    loop {
        if interactive {
            show_prompt();
        }
        // on lit la ligne au clavier
        input.clear();
        if io::stdin().read_line(&mut input)? == 0 {
            // fin de l'entrée (Ctrl+D) : on quitte proprement puis on attend la fin de l'écoute
            let _ = send(&mut writer, &pending, "QUIT");
            let _ = listener.join();
            break;
        }

        if interactive {
            print!("\x1b[K"); // efface la ligne d'aide, restée sous le prompt
            let _ = io::stdout().flush();
        }
        let line = input.trim();
        if line.is_empty() {
            continue;
        }

        // aide locale : rien n'est envoyé au serveur
        if is_help(line) {
            println!("{}", paint(Kind::Hint, HELP, colors_enabled()));
            continue;
        }

        // on traduit la saisie en commande RFC, puis on l'envoie au serveur
        match translate(line) {
            Ok(cmd) => send(&mut writer, &pending, &cmd)?,
            Err(usage) => print_error(&usage),
        }
    }

    Ok(())
}

/// Rappel court affiché en gris sous le prompt.
const HINT: &str = "look · go <dir> · take/drop <objet> · talk/attack <pnj> · say/shout <texte> · inv · help · quit";

/// Aide complète (commande `help`).
const HELP: &str = "Commandes disponibles (alias français entre parenthèses) :
  look (l, regarder)            décrit la salle
  go <dir> (aller) ou <dir>     se déplacer : n/s/e/w (nord, sud, est, ouest)
  take <objet> (prendre)        ramasser un objet
  drop <objet> (poser)          poser un objet
  talk <pnj> (parler)           parler à un PNJ
  attack <pnj> (attaquer)       attaquer un PNJ
  say <texte> (dire)            chat de la salle
  shout <texte> (crier)         chat global
  gsay <texte> (gdire)          chat de groupe
  inv (i, inventaire)           afficher l'inventaire
  quit (q, quitter)             quitter
Commandes RFC envoyées telles quelles :
  WHO, STATUS, QUEST <pnj>, QUESTS, DEFEND, FLEE, USE_ITEM <objet>,
  GROUP CREATE|INVITE <pseudo>|JOIN <chef>|LEAVE
  help (aide, ?)                cette aide";

/// `help`, `aide` ou `?` : aide locale.
fn is_help(input: &str) -> bool {
    matches!(input.trim().to_lowercase().as_str(), "help" | "aide" | "?")
}

/// Affiche le prompt, avec l'aide en gris sur la ligne du dessous ; le curseur reste sur le prompt.
fn show_prompt() {
    print!("> \n{}\x1b[1A\r\x1b[2C", paint(Kind::Hint, HINT, true));
    let _ = io::stdout().flush();
}

/// Convertit un mot (n, nord, north...) en direction attendue par la RFC.
fn direction(word: &str) -> Option<&'static str> {
    match word.to_lowercase().as_str() {
        "n" | "north" | "nord" => Some("north"),
        "s" | "south" | "sud" => Some("south"),
        "e" | "east" | "est" => Some("east"),
        "w" | "west" | "o" | "ouest" => Some("west"),
        _ => None,
    }
}

/// Traduit une saisie conviviale en commande du protocole.
/// Ok(commande) : à envoyer au serveur. Err(message) : erreur d'usage, affichée localement.
/// Une saisie inconnue est transmise telle quelle (syntaxe brute de la RFC).
fn translate(input: &str) -> Result<String, String> {
    let input = input.trim();
    let (word, arg) = match input.split_once(char::is_whitespace) {
        Some((w, a)) => (w, a.trim()),
        None => (input, ""),
    };
    let word = word.to_lowercase();

    // commandes qui exigent un argument : (RFC, texte d'usage)
    let with_arg = |prefix: &str, usage: &str| -> Result<String, String> {
        if arg.is_empty() {
            Err(format!("usage : {}", usage))
        } else {
            Ok(format!("{} {}", prefix, arg))
        }
    };

    match word.as_str() {
        "l" | "look" | "regarder" => Ok("LOOK".to_string()),
        "i" | "inv" | "inventory" | "inventaire" => Ok("INVENTORY".to_string()),
        "q" | "quit" | "quitter" => Ok("QUIT".to_string()),

        "go" | "move" | "aller" => {
            if arg.is_empty() {
                return Err("usage : go <direction>".to_string());
            }
            // direction inconnue : envoyée telle quelle (le monde peut avoir d'autres sorties)
            Ok(format!("MOVE {}", direction(arg).unwrap_or(arg)))
        }

        "say" | "dire" => with_arg("CHAT ROOM", "say <texte>"),
        "shout" | "crier" => with_arg("CHAT GLOBAL", "shout <texte>"),
        "gsay" | "gdire" => with_arg("CHAT GROUP", "gsay <texte>"),

        "take" | "prendre" => with_arg("TAKE", "take <objet>"),
        "drop" | "poser" => with_arg("DROP", "drop <objet>"),
        "talk" | "parler" => with_arg("TALK", "talk <pnj>"),
        "attack" | "attaquer" => with_arg("ATTACK", "attack <pnj>"),

        // syntaxe brute RFC : GROUP <sous-commande> et CHAT <portée> ont un 2e mot-clé
        "group" | "chat" => {
            let (sub, rest) = match arg.split_once(char::is_whitespace) {
                Some((s, r)) => (s, r.trim()),
                None => (arg, ""),
            };
            Ok(format!("{} {} {}", word.to_uppercase(), sub.to_uppercase(), rest).trim().to_string())
        }

        _ => match direction(&word) {
            // une direction seule suffit pour se déplacer
            Some(dir) if arg.is_empty() => Ok(format!("MOVE {}", dir)),
            // autre syntaxe brute : seul le mot-clé est mis en majuscules, les arguments restent intacts
            _ if arg.is_empty() => Ok(word.to_uppercase()),
            _ => Ok(format!("{} {}", word.to_uppercase(), arg)),
        },
    }
}

/// Envoie une commande RFC et mémorise son nom pour mettre en forme la réponse.
/// Le nom est enregistré avant l'envoi : la réponse ne peut pas arriver avant.
fn send(writer: &mut TcpStream, pending: &Pending, cmd: &str) -> io::Result<()> {
    let mut words = cmd.split_whitespace();
    let mut name = words.next().unwrap_or("").to_uppercase();
    if name == "GROUP" {
        // la réponse dépend de la sous-commande (CREATE, JOIN, INVITE, LEAVE)
        if let Some(sub) = words.next() {
            name = format!("GROUP {}", sub.to_uppercase());
        }
    }
    pending.lock().unwrap().push_back(name);
    writer.write_all(format!("{}\n", cmd).as_bytes())
}

/// Catégorie d'un affichage : détermine sa couleur.
#[derive(Debug, PartialEq, Clone, Copy)]
enum Kind {
    Chat,
    Event,
    Combat,
    Look,
    Error,
    Hint,
    Normal,
}

/// Code ANSI de la couleur d'une catégorie (`None` = couleur par défaut du terminal).
fn color_code(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Chat => Some("34"),   // bleu
        Kind::Event => Some("32"),  // vert
        Kind::Combat => Some("31"), // rouge
        Kind::Look => None,         // coloration ligne par ligne : voir `paint_look`
        Kind::Error => Some("33"),  // jaune
        Kind::Hint => Some("90"),   // gris (aide)
        Kind::Normal => None,
    }
}

/// Les couleurs sont coupées si la sortie est redirigée (fichier, pipe) ou si `NO_COLOR` est défini.
fn colors_enabled() -> bool {
    std::env::var_os("NO_COLOR").is_none() && io::stdout().is_terminal()
}

/// Idem pour la sortie d'erreur (`stderr`), qui peut être redirigée séparément.
fn colors_enabled_stderr() -> bool {
    std::env::var_os("NO_COLOR").is_none() && io::stderr().is_terminal()
}

/// Affiche une erreur locale (usage, pseudo refusé, connexion perdue...) en jaune sur stdout.
fn print_error(text: &str) {
    println!("{}", paint(Kind::Error, text, colors_enabled()));
}

/// Idem sur stderr, pour les erreurs fatales ou de lecture.
fn eprint_error(text: &str) {
    eprintln!("{}", paint(Kind::Error, text, colors_enabled_stderr()));
}

/// Entoure `text` du code couleur de `kind`. Chaque ligne est colorée séparément
/// pour ne pas « déborder » sur le prompt ou les textes multi-lignes.
fn paint(kind: Kind, text: &str, enabled: bool) -> String {
    match color_code(kind) {
        Some(code) if enabled => text
            .lines()
            .map(|l| format!("\x1b[{}m{}\x1b[0m", code, l))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => text.to_string(),
    }
}

/// Colore le résultat de `LOOK` : titre de la salle en cyan gras, étiquettes en gras.
/// Les lignes qui ne ressemblent pas à la mise en forme attendue sont laissées telles quelles.
fn paint_look(text: &str, enabled: bool) -> String {
    if !enabled {
        return text.to_string();
    }
    const LABELS: [&str; 4] = ["Sorties :", "Joueurs :", "Objets  :", "PNJ     :"];
    text.lines()
        .map(|line| {
            if line.starts_with("== ") {
                format!("\x1b[1;36m{}\x1b[0m", line)
            } else if let Some(label) = LABELS.iter().find(|l| line.starts_with(**l)) {
                format!("\x1b[1m{}\x1b[0m{}", label, &line[label.len()..])
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Catégorie d'un événement : le chat (toutes portées) se distingue des autres événements.
fn event_kind(data: &str) -> Kind {
    if data.split_whitespace().next() == Some("CHAT") {
        Kind::Chat
    } else {
        Kind::Event
    }
}

/// Catégorie d'une réponse `OK` selon la commande d'origine.
fn response_kind(command: &str) -> Kind {
    match command {
        "ATTACK" => Kind::Combat,
        "CHAT" => Kind::Chat,
        "LOOK" => Kind::Look,
        _ => Kind::Normal,
    }
}

/// Affiche un message. Renvoie `true` si c'était la réponse à un `MOVE` réussi.
fn display(msg: &Message, pending: &Pending) -> bool {
    let color = colors_enabled();
    match msg {
        Message::Response(data) => {
            let command = pending.lock().unwrap().pop_front().unwrap_or_default();
            if command == "MOVE" && data.starts_with("room=") {
                return true; // l'affichage vient du LOOK envoyé juste après
            }
            let text = format_response(&command, data);
            if !text.is_empty() {
                let kind = response_kind(&command);
                let shown = if kind == Kind::Look { paint_look(&text, color) } else { paint(kind, &text, color) };
                println!("{}", shown);
            }
        }
        Message::Error { code, text } => {
            pending.lock().unwrap().pop_front();
            println!("{}", paint(Kind::Error, &format_error(*code, text), color));
        }
        Message::Event { scope, data } => {
            println!("{}", paint(event_kind(data), &format_event(scope, data), color))
        }
        Message::Unknown(raw) => println!("{}", paint(Kind::Error, &format!("? {}", raw), color)),
    }
    false
}

fn handshake(reader: &mut BufReader<TcpStream>, writer: &mut TcpStream) -> io::Result<()> {
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "Connexion perdue..."));
    }
    match parse_line(line.trim()) {
        Message::Response(d) if d.starts_with("hello") => {}
        _ => {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "salutation inattendue du serveur"));
        }
    }

    loop {
        print!("Pseudo : ");
        io::stdout().flush()?;

        let mut name = String::new();
        if io::stdin().read_line(&mut name)? == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "Entrée fermée"));
        }
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        if name.contains(' ') {
            print_error("Le pseudo ne doit pas contenir d'espace.");
            continue;
        }

        writer.write_all(format!("CONNECT {}\n", name).as_bytes())?;

        // un événement peut précéder la réponse : on l'ignore et on relit une ligne
        let reply = loop {
            line.clear();
            if reader.read_line(&mut line)? == 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "Connexion perdue..."));
            }
            match parse_line(line.trim()) {
                Message::Event { .. } => continue,
                other => break other,
            }
        };
        match reply {
            Message::Response(_) => {
                println!("{}", paint(Kind::Event, &format!("Connecté en tant que {}", name), colors_enabled()));
                return Ok(());
            }
            Message::Error { code: 201, .. } => print_error("Ce pseudo est déjà utilisé, essaie-en un autre."),
            other => {
                return Err(io::Error::new(io::ErrorKind::InvalidData, format!("Réponse inattendue : {:?}", other)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(s: &str) -> Result<String, String> {
        Ok(s.to_string())
    }

    #[test]
    fn traduit_commandes_simples() {
        assert_eq!(translate("look"), ok("LOOK"));
        assert_eq!(translate("L"), ok("LOOK"));
        assert_eq!(translate("regarder"), ok("LOOK"));
        assert_eq!(translate("inv"), ok("INVENTORY"));
        assert_eq!(translate("quitter"), ok("QUIT"));
    }

    #[test]
    fn traduit_deplacements() {
        assert_eq!(translate("go north"), ok("MOVE north"));
        assert_eq!(translate("aller nord"), ok("MOVE north"));
        assert_eq!(translate("go o"), ok("MOVE west"));
        assert_eq!(translate("s"), ok("MOVE south"));
        assert_eq!(translate("ouest"), ok("MOVE west"));
        // direction inconnue : transmise telle quelle
        assert_eq!(translate("go haut"), ok("MOVE haut"));
    }

    #[test]
    fn traduit_chat() {
        assert_eq!(translate("say salut tout le monde"), ok("CHAT ROOM salut tout le monde"));
        assert_eq!(translate("crier  hello "), ok("CHAT GLOBAL hello"));
        assert_eq!(translate("gsay on y va"), ok("CHAT GROUP on y va"));
    }

    #[test]
    fn objets_avec_espaces() {
        assert_eq!(translate("take Healing Potion"), ok("TAKE Healing Potion"));
        assert_eq!(translate("poser item.herbs"), ok("DROP item.herbs"));
    }

    #[test]
    fn erreur_locale_sans_argument() {
        assert_eq!(translate("say"), Err("usage : say <texte>".to_string()));
        assert_eq!(translate("take   "), Err("usage : take <objet>".to_string()));
        assert_eq!(translate("go"), Err("usage : go <direction>".to_string()));
    }

    #[test]
    fn saisie_inconnue_transmise_telle_quelle() {
        assert_eq!(translate("WHO"), ok("WHO"));
        assert_eq!(translate("GROUP JOIN alice"), ok("GROUP JOIN alice"));
        assert_eq!(translate("CHAT GLOBAL salut"), ok("CHAT GLOBAL salut"));
        assert_eq!(translate("status"), ok("STATUS"));
        assert_eq!(translate("group join alice"), ok("GROUP JOIN alice"));
        assert_eq!(translate("group create"), ok("GROUP CREATE"));
        assert_eq!(translate("chat global Hello You"), ok("CHAT GLOBAL Hello You"));
        assert_eq!(translate("quest Baker man"), ok("QUEST Baker man"));
    }

    #[test]
    fn categories() {
        assert_eq!(event_kind("CHAT bob salut"), Kind::Chat);
        assert_eq!(event_kind("PRESENCE ENTER alice"), Kind::Event);
        assert_eq!(event_kind("players=5"), Kind::Event);
        assert_eq!(response_kind("ATTACK"), Kind::Combat);
        assert_eq!(response_kind("LOOK"), Kind::Look);
        assert_eq!(response_kind("INVENTORY"), Kind::Normal);
    }

    #[test]
    fn aide_locale() {
        assert!(is_help("help") && is_help(" AIDE ") && is_help("?"));
        assert!(!is_help("help me") && !is_help("look"));
        assert_eq!(paint(Kind::Hint, "x", true), "\x1b[90mx\x1b[0m");
    }

    #[test]
    fn peinture() {
        assert_eq!(paint(Kind::Chat, "salut", true), "\x1b[34msalut\x1b[0m");
        assert_eq!(paint(Kind::Error, "a\nb", true), "\x1b[33ma\x1b[0m\n\x1b[33mb\x1b[0m");
        // couleurs coupées ou catégorie normale : texte inchangé
        assert_eq!(paint(Kind::Chat, "salut", false), "salut");
        assert_eq!(paint(Kind::Normal, "salut", true), "salut");
    }

    #[test]
    fn peinture_look() {
        let look = "== Salle (loc.a) ==\nDescription : calme.\nSorties : east → loc.b\nPNJ     : aucun";
        assert_eq!(
            paint_look(look, true),
            "\x1b[1;36m== Salle (loc.a) ==\x1b[0m\nDescription : calme.\n\x1b[1mSorties :\x1b[0m east → loc.b\n\x1b[1mPNJ     :\x1b[0m aucun"
        );
        assert_eq!(paint_look(look, false), look);
        assert_eq!(response_kind("LOOK"), Kind::Look);
    }
}
