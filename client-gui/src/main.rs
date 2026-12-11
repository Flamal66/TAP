mod network;
mod sprites;
mod view;

use std::collections::{HashMap, VecDeque};

use client_core::{
    display_name, format_error, format_event, format_response, parse_chat, parse_inventory, parse_look,
    parse_player_count, parse_talk, Channel, ChatLine, Look, Message,
};
use eframe::egui;
use network::{spawn_network, Net, NetEvent};
use view::{Dialogue, SceneView};

// Quel écran afficher : un seul champ remplace plusieurs booléens.
#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Login,      // saisie de l'adresse et du pseudo
    Connecting, // CONNECT envoyé, on attend la réponse du serveur
    Game,       // connecté
}

// L'ÉTAT de l'application : tout ce qui doit survivre d'une image à l'autre.
struct App {
    screen: Screen,
    net: Option<Net>, // None tant qu'on n'est pas connecté au serveur
    // Noms des commandes envoyées dont la réponse n'est pas encore arrivée (le serveur répond dans
    // l'ordre). Pas de Mutex : l'envoi et la réception se font tous deux dans le thread de l'UI.
    pending: VecDeque<String>,
    // écran de connexion
    addr: String,
    name: String,
    login_error: Option<String>,
    // écran de jeu
    room: Option<Look>,                     // la salle courante, None tant que la réponse à LOOK n'est pas arrivée
    inventory: Vec<String>,                 // ids des objets portés
    names: HashMap<String, String>,         // id -> nom réel donné par le serveur (via LOOK), pour l'inventaire et TALK
    server_players: Option<u32>,            // nombre de joueurs sur le serveur (WHO, EVT STATS)
    scene: SceneView,                       // vue Game Boy de la salle (et dialogue TALK en cours)
    invite_from: Option<String>,            // chef de groupe qui nous a invités (EVT GROUP INVITE)
    invite_input: String,                   // pseudo à inviter
    chats: HashMap<Channel, Vec<ChatLine>>, // un historique par canal (Global, Salle, Groupe)
    tab: Channel,                           // onglet de chat affiché
    chat_input: String,                     // saisie du chat (distincte de la saisie des commandes)
    input: String,                          // saisie des commandes brutes
    logs: Vec<String>,                      // journal : réponses, erreurs et événements qui ne sont pas du chat
}

impl App {
    fn new(addr: String) -> Self {
        Self {
            screen: Screen::Login,
            net: None,
            pending: VecDeque::new(),
            addr,
            name: String::new(),
            login_error: None,
            room: None,
            inventory: Vec::new(),
            names: HashMap::new(),
            server_players: None,
            scene: SceneView::default(),
            invite_from: None,
            invite_input: String::new(),
            chats: HashMap::new(),
            tab: Channel::Global,
            chat_input: String::new(),
            input: String::new(),
            logs: Vec::new(),
        }
    }

    // Clic sur « Se connecter » : ouvre la connexion si besoin, puis envoie CONNECT.
    fn connect(&mut self, ctx: &egui::Context) {
        let name = self.name.trim().to_string();
        if name.is_empty() || name.contains(' ') {
            self.login_error = Some("Le pseudo ne doit être ni vide ni contenir d'espace.".to_string());
            return;
        }
        // Après une erreur de pseudo, la connexion existe déjà : on la réutilise.
        if self.net.is_none() {
            match spawn_network(self.addr.trim(), ctx.clone()) {
                Ok(net) => self.net = Some(net),
                Err(e) => {
                    self.login_error = Some(e.to_string());
                    return;
                }
            }
        }
        // CONNECT n'entre pas dans `pending` : sa réponse est traitée par l'écran de connexion.
        if let Some(net) = &self.net {
            let _ = net.tx.send(format!("CONNECT {}", name));
        }
        self.pending.clear();
        self.login_error = None;
        self.screen = Screen::Connecting;
    }

    // Retour à l'écran de connexion : on oublie tout ce qui appartenait à la session.
    // Nom à afficher : celui du serveur s'il est connu, sinon une version lisible de l'id.
    fn name_of(&self, id: &str) -> String {
        self.names.get(id).cloned().unwrap_or_else(|| display_name(id))
    }

    fn reset_session(&mut self, error: Option<String>) {
        self.net = None;
        self.room = None;
        self.names.clear();
        self.inventory.clear();
        self.server_players = None;
        self.scene.dialogue = None;
        self.invite_from = None;
        self.chats.clear();
        self.logs.clear();
        self.pending.clear();
        self.login_error = error;
        self.screen = Screen::Login;
    }

    // Envoie une commande au thread réseau (sans effet si on n'est pas connecté).
    // Le nom est enregistré AVANT l'envoi : la réponse ne peut donc pas arriver avant.
    fn send(&mut self, cmd: &str) {
        let Some(net) = &self.net else { return };
        let mut words = cmd.split_whitespace();
        let mut name = words.next().unwrap_or("").to_uppercase();
        if name == "GROUP" {
            // la réponse dépend de la sous-commande (CREATE, JOIN, INVITE, LEAVE)
            if let Some(sub) = words.next() {
                name = format!("GROUP {}", sub.to_uppercase());
            }
        }
        self.pending.push_back(name);
        let _ = net.tx.send(cmd.to_string());
    }

    // Réponse `OK` : on retire la commande correspondante de la file et on agit selon elle.
    fn on_response(&mut self, data: &str) {
        let command = self.pending.pop_front().unwrap_or_default();
        match command.as_str() {
            "LOOK" => match parse_look(data) {
                Some(look) => {
                    for d in &look.item_details {
                        self.names.insert(d.id.clone(), d.name.clone());
                    }
                    for d in &look.npc_details {
                        self.names.insert(d.id.clone(), d.name.clone());
                    }
                    self.room = Some(look);
                }
                None => self.logs.push(format_response(&command, data)),
            },
            "INVENTORY" => match parse_inventory(data) {
                Some(items) => self.inventory = items,
                None => self.logs.push(format_response(&command, data)),
            },
            "WHO" => match parse_player_count(data) {
                Some(n) => self.server_players = Some(n),
                None => self.logs.push(format_response(&command, data)),
            },
            "TALK" => match parse_talk(data) {
                // le dialogue s'affiche dans la vue, façon boîte de texte
                Some(talk) => {
                    self.scene.dialogue =
                        Some(Dialogue { speaker: self.name_of(&talk.npc), text: talk.dialogue, started: None });
                }
                None => {
                    let text = format_response(&command, data);
                    if !text.is_empty() {
                        self.logs.push(text);
                    }
                }
            },
            // la salle a changé : on rafraîchit, et on ferme un éventuel dialogue
            "MOVE" => {
                self.scene.dialogue = None;
                self.logs.push(format_response(&command, data));
                self.send("LOOK");
            }
            // la salle et l'inventaire ont changé : on rafraîchit les deux
            "TAKE" | "DROP" => {
                self.logs.push(format_response(&command, data));
                self.send("LOOK");
                self.send("INVENTORY");
            }
            "QUIT" => self.reset_session(None),
            _ => {
                let text = format_response(&command, data);
                if !text.is_empty() {
                    self.logs.push(text);
                }
            }
        }
    }

    // Réagit à un événement venu du réseau.
    fn handle_event(&mut self, ev: NetEvent) {
        let connecting = self.screen == Screen::Connecting;
        match ev {
            NetEvent::Disconnected(reason) => self.reset_session(Some(format!("Connexion perdue : {}", reason))),
            NetEvent::Message(msg) => match msg {
                // l'accueil du serveur précède la réponse à CONNECT : on l'ignore
                Message::Response(d) if connecting && d.starts_with("hello") => {}
                Message::Response(_) if connecting => {
                    self.screen = Screen::Game;
                    // on affiche la salle, l'inventaire et le nombre de joueurs dès l'arrivée
                    self.send("LOOK");
                    self.send("INVENTORY");
                    self.send("WHO");
                }
                Message::Error { code, text } if connecting => {
                    self.login_error = Some(format_error(code, &text));
                    self.screen = Screen::Login;
                }
                Message::Response(data) => self.on_response(&data),
                Message::Error { code, text } => {
                    self.pending.pop_front(); // l'erreur répond aussi à une commande
                    self.logs.push(format_error(code, &text));
                }
                Message::Event { scope, data } => {
                    if let Some((channel, line)) = parse_chat(&scope, &data) {
                        // un message de discussion va dans l'historique de son canal, pas dans le journal
                        self.chats.entry(channel).or_default().push(line);
                    } else if let (true, Some(n)) = (scope == "STATS", parse_player_count(&data)) {
                        self.server_players = Some(n); // simple compteur : pas de ligne dans le journal
                    } else {
                        // quelqu'un entre ou sort de la salle : la salle a changé
                        if scope == "ROOM" && data.starts_with("PRESENCE") {
                            self.send("LOOK");
                        }
                        // invitation de groupe : on propose « Accepter » dans la barre d'actions
                        if scope == "GROUP" {
                            if let Some(leader) = data.strip_prefix("INVITE ") {
                                self.invite_from = Some(leader.trim().to_string());
                            }
                        }
                        self.logs.push(format_event(&scope, &data));
                    }
                }
                Message::Unknown(line) => self.logs.push(line),
            },
        }
    }

    fn ui_login(&mut self, ui: &mut egui::Ui, connecting: bool) {
        ui.add_enabled_ui(!connecting, |ui| {
            let mut submit = false;
            ui.horizontal(|ui| {
                ui.label("Serveur :");
                ui.text_edit_singleline(&mut self.addr);
            });
            ui.horizontal(|ui| {
                ui.label("Pseudo :");
                let response = ui.text_edit_singleline(&mut self.name);
                submit |= response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            });
            submit |= ui.button("Se connecter").clicked();
            if submit {
                self.connect(ui.ctx());
            }
        });
        if connecting {
            ui.label("Connexion…");
        }
        if let Some(err) = &self.login_error {
            ui.colored_label(egui::Color32::RED, err);
        }
    }

    // Barre d'actions : commandes simples, compteurs de joueurs, groupes. Renvoie la commande cliquée.
    fn ui_toolbar(&mut self, ui: &mut egui::Ui) -> Option<String> {
        let mut action = None;
        ui.horizontal(|ui| {
            for cmd in ["LOOK", "STATUS", "QUESTS", "WHO"] {
                if ui.button(cmd).clicked() {
                    action = Some(cmd.to_string());
                }
            }
            ui.separator();
            match &self.room {
                Some(look) => ui.label(format!("Salle : {}", look.players.len())),
                None => ui.label("Salle : ?"),
            };
            match self.server_players {
                Some(n) => ui.label(format!("Serveur : {}", n)),
                None => ui.label("Serveur : ?"),
            };
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("QUIT").clicked() {
                    action = Some("QUIT".to_string());
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label("Groupe :");
            if ui.button("Créer").clicked() {
                action = Some("GROUP CREATE".to_string());
            }
            if ui.button("Quitter").clicked() {
                action = Some("GROUP LEAVE".to_string());
            }
            ui.separator();
            ui.add(egui::TextEdit::singleline(&mut self.invite_input).hint_text("pseudo").desired_width(110.0));
            if ui.button("Inviter").clicked() && !self.invite_input.trim().is_empty() {
                action = Some(format!("GROUP INVITE {}", self.invite_input.trim()));
                self.invite_input.clear();
            }
            if let Some(leader) = self.invite_from.clone() {
                ui.separator();
                ui.label(format!("{} vous invite", leader));
                if ui.button("Accepter").clicked() {
                    action = Some(format!("GROUP JOIN {}", leader));
                    self.invite_from = None;
                }
                if ui.button("Refuser").clicked() {
                    self.invite_from = None;
                }
            }
        });
        action
    }

    // Panneau de la salle. Il ne modifie rien : il RENVOIE la commande du bouton cliqué (s'il y en a un),
    // et l'appelant l'envoie. Ainsi `self` n'est emprunté qu'en lecture pendant le dessin.
    // Les listes montrent des noms lisibles ; l'id (survol) sert aux commandes.
    fn ui_room(&self, ui: &mut egui::Ui) -> Option<String> {
        let Some(look) = &self.room else {
            ui.label("Chargement de la salle…");
            return None;
        };
        let mut action = None;

        ui.heading(&look.room.name);
        ui.label(&look.room.description);

        ui.separator();
        ui.strong("Sorties");
        if look.room.exits.is_empty() {
            ui.label("aucune");
        }
        for (direction, dest) in &look.room.exits {
            if ui.button(format!("{} → {}", direction, display_name(dest))).on_hover_text(dest).clicked() {
                action = Some(format!("MOVE {}", direction));
            }
        }

        ui.separator();
        ui.strong("Joueurs");
        if look.players.is_empty() {
            ui.label("aucun");
        }
        for player in &look.players {
            ui.label(player);
        }

        ui.separator();
        ui.strong("Objets");
        if look.items.is_empty() {
            ui.label("aucun");
        }
        for item in &look.items {
            ui.horizontal(|ui| {
                ui.label(self.name_of(item)).on_hover_text(item);
                if ui.button("TAKE").clicked() {
                    action = Some(format!("TAKE {}", item));
                }
            });
        }

        ui.separator();
        ui.strong("PNJ");
        if look.npcs.is_empty() {
            ui.label("aucun");
        }
        for npc in &look.npcs {
            ui.horizontal(|ui| {
                let mut label = self.name_of(npc);
                if look.is_hostile(npc) {
                    label.push_str(" ⚔");
                }
                if look.is_quest_giver(npc) {
                    label.push_str(" ❗");
                }
                ui.label(label).on_hover_text(npc);
                if ui.button("TALK").clicked() {
                    action = Some(format!("TALK {}", npc));
                }
                if ui.button("ATTACK").clicked() {
                    action = Some(format!("ATTACK {}", npc));
                }
                // la RFC exige QUEST <pnj> : le bouton n'existe que pour les donneurs de quête
                if look.is_quest_giver(npc) && ui.button("QUEST").clicked() {
                    action = Some(format!("QUEST {}", npc));
                }
            });
        }
        action
    }

    // Panneau de l'inventaire : un bouton DROP par objet. Renvoie la commande cliquée, comme `ui_room`.
    fn ui_inventory(&self, ui: &mut egui::Ui) -> Option<String> {
        let mut action = None;
        ui.heading("Inventaire");
        if self.inventory.is_empty() {
            ui.label("vide");
        }
        for item in &self.inventory {
            ui.horizontal(|ui| {
                ui.label(self.name_of(item)).on_hover_text(item);
                if ui.button("DROP").clicked() {
                    action = Some(format!("DROP {}", item));
                }
            });
        }
        action
    }

    // Journal (réponses, erreurs, événements) et saisie des commandes brutes, en bas de la fenêtre.
    fn ui_logs(&mut self, ui: &mut egui::Ui) -> Option<String> {
        ui.strong("Journal");
        egui::ScrollArea::vertical()
            .id_salt("logs")
            .stick_to_bottom(true) // suit les nouvelles lignes tant qu'on est en bas
            .max_height(70.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for line in &self.logs {
                    ui.label(line);
                }
            });
        ui.label("Commande :");
        ui_text(ui, &mut self.input)
    }

    // Zone de discussion : onglets Global / Salle / Groupe, historique du canal choisi, saisie.
    fn ui_chat(&mut self, ui: &mut egui::Ui) -> Option<String> {
        ui.horizontal(|ui| {
            for (channel, label) in [(Channel::Global, "Global"), (Channel::Room, "Salle"), (Channel::Group, "Groupe")] {
                ui.selectable_value(&mut self.tab, channel, label);
            }
        });
        ui.separator();
        // on garde de la place sous l'historique pour la ligne de saisie
        egui::ScrollArea::vertical()
            .id_salt("chat")
            .stick_to_bottom(true)
            .max_height((ui.available_height() - 36.0).max(50.0))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for line in self.chats.get(&self.tab).into_iter().flatten() {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(&line.author);
                        ui.label(&line.text);
                    });
                }
            });
        // le texte tapé part sur le canal de l'onglet : CHAT <PORTÉE> <texte>
        ui_text(ui, &mut self.chat_input).map(|text| format!("CHAT {} {}", self.tab.scope(), text))
    }
}

impl eframe::App for App {
    // Appelée à chaque image SANS dessiner : on y vide le canal réseau.
    fn logic(&mut self, _ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let Some(net) = &self.net else { return };
        // try_recv ne bloque jamais : il renvoie Err quand le canal est vide.
        let mut events = Vec::new();
        while let Ok(ev) = net.rx.try_recv() {
            events.push(ev);
        }
        for ev in events {
            self.handle_event(ev);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Les panneaux latéraux, haut et bas se déclarent AVANT le panneau central : il prend l'espace restant.
        if self.screen == Screen::Game {
            let from_toolbar = egui::Panel::top("toolbar").show(ui, |ui| self.ui_toolbar(ui)).inner;
            let from_room = egui::Panel::left("room").min_size(220.0).show(ui, |ui| self.ui_room(ui)).inner;
            let from_inventory =
                egui::Panel::right("inventory").min_size(180.0).show(ui, |ui| self.ui_inventory(ui)).inner;
            let from_logs = egui::Panel::bottom("logs").show(ui, |ui| self.ui_logs(ui)).inner;
            if let Some(cmd) = from_toolbar.or(from_room).or(from_inventory).or(from_logs) {
                self.send(&cmd);
            }
        }
        let from_center = egui::CentralPanel::default()
            .show(ui, |ui| {
                ui.heading("The Answer Protocol");
                match self.screen {
                    Screen::Login => {
                        self.ui_login(ui, false);
                        None
                    }
                    Screen::Connecting => {
                        self.ui_login(ui, true);
                        None
                    }
                    Screen::Game => {
                        // la vue Game Boy au-dessus, le chat en dessous
                        let from_scene = match &self.room {
                            Some(look) => {
                                ui.vertical_centered(|ui| self.scene.ui(ui, look, self.name.trim())).inner
                            }
                            None => None,
                        };
                        ui.separator();
                        let from_chat = self.ui_chat(ui);
                        from_scene.or(from_chat)
                    }
                }
            })
            .inner;
        if let Some(cmd) = from_center {
            self.send(&cmd);
        }
    }
}

// Champ de saisie : renvoie la commande tapée (clic ou Entrée), que l'appelant enverra.
fn ui_text(ui: &mut egui::Ui, input: &mut String) -> Option<String> {
    ui.horizontal(|ui| {
        let response = ui.text_edit_singleline(input);
        let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let click = ui.button("send").clicked();
        if (click || enter) && !input.trim().is_empty() {
            response.request_focus();
            Some(std::mem::take(input))
        } else {
            None
        }
    })
    .inner
}

fn main() -> eframe::Result {
    let addr = std::env::args().nth(1).unwrap_or_else(|| "127.0.0.1:7878".to_string());
    eframe::run_native(
        "The Answer Protocol",
        eframe::NativeOptions::default(),
        Box::new(move |_cc| Ok(Box::new(App::new(addr)))),
    )
}
