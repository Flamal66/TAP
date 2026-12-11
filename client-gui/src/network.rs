//! Couche réseau du GUI : un thread lit le socket, un autre écrit, l'UI parle par canaux.

use std::io::{self, BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use client_core::{parse_line, Message};
use eframe::egui;

// Ce que le thread réseau peut annoncer à l'interface.
// Un canal ne transporte qu'un seul type : l'enum regroupe les différentes sortes de courrier.
pub enum NetEvent {
    Message(Message),     // une ligne du serveur, déjà passée par parse_line
    Disconnected(String), // la connexion est perdue, avec la raison
}

// Les deux bouts de canal vers le thread réseau (n'existent qu'une fois connecté).
pub struct Net {
    pub rx: Receiver<NetEvent>, // réseau -> UI : on y lit les événements
    pub tx: Sender<String>,     // UI -> réseau : on y dépose les commandes à envoyer
}

// Connecte, lance les deux threads, renvoie les deux bouts de canal pour l'UI.
pub fn spawn_network(addr: &str, ctx: egui::Context) -> io::Result<Net> {
    let stream = TcpStream::connect(addr)
        .map_err(|e| io::Error::new(e.kind(), format!("connexion à {} impossible : {}", addr, e)))?;
    let mut writer = stream.try_clone()?; // un flux pour écrire...
    let reader = BufReader::new(stream); // ...un autre pour lire

    let (ev_tx, ev_rx) = mpsc::channel::<NetEvent>(); // réseau -> UI
    let (cmd_tx, cmd_rx) = mpsc::channel::<String>(); // UI -> réseau

    // Thread de lecture : bloque sur le socket sans geler la fenêtre.
    thread::spawn(move || {
        let reason = read_loop(reader, &ev_tx, &ctx);
        let _ = ev_tx.send(NetEvent::Disconnected(reason));
        ctx.request_repaint();
    });

    // Thread d'écriture : attend les commandes de l'UI et les envoie au serveur.
    thread::spawn(move || {
        for cmd in cmd_rx {
            if writer.write_all(format!("{}\n", cmd).as_bytes()).is_err() {
                break;
            }
        }
    });

    Ok(Net { rx: ev_rx, tx: cmd_tx })
}

// Lit les lignes jusqu'à la fin de la connexion et renvoie la raison de l'arrêt.
fn read_loop(reader: BufReader<TcpStream>, ev_tx: &Sender<NetEvent>, ctx: &egui::Context) -> String {
    for line in reader.lines() {
        match line {
            Ok(l) => {
                if ev_tx.send(NetEvent::Message(parse_line(&l))).is_err() {
                    return "interface fermée".to_string();
                }
                ctx.request_repaint(); // réveille l'UI : egui ne redessine pas tout seul
            }
            Err(e) => return e.to_string(),
        }
    }
    "le serveur a fermé la connexion".to_string()
}
