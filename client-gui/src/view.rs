//! Vue « Game Boy » de la salle, au thème de La Légende de Brumeval.
//!
//! La scène est dessinée pixel par pixel dans une petite image de 192×160 (palette à 4 verts du
//! Game Boy d'origine), puis affichée agrandie en « plus proche voisin » : elle peut donc remplir
//! tout l'espace disponible tout en gardant des pixels nets.
//!
//! Le serveur ne donne aucune coordonnée : la disposition est inventée ici, mais STABLE
//! (sorties = portes sur le mur de leur direction, le reste placé par hash de l'id).
//! Le décor dépend de la salle (`room.auberge`, `room.grotte`...) ; la brume dérive sur les lieux
//! de plein air.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use client_core::{display_name, Look};
use eframe::egui::{
    self, Color32, ColorImage, CursorIcon, FontId, Pos2, Rect, Sense, Shape, Stroke, TextureHandle, TextureOptions, Vec2,
};

use crate::sprites::{self, Sprite};

// Palette du Game Boy d'origine, du plus sombre au plus clair.
const C0: Color32 = Color32::from_rgb(0x0f, 0x38, 0x0f);
const C1: Color32 = Color32::from_rgb(0x30, 0x62, 0x30);
const C2: Color32 = Color32::from_rgb(0x8b, 0xac, 0x0f);
const C3: Color32 = Color32::from_rgb(0x9b, 0xbc, 0x0f);

const CELL: i32 = 16; // une case = un sprite de 16×16 pixels
const COLS: i32 = 12;
const ROWS: i32 = 10;
const W: i32 = COLS * CELL; // 192
const H: i32 = ROWS * CELL; // 160

/// Hauteur laissée au chat sous la vue (onglets, historique, saisie).
const RESERVED_BELOW: f32 = 150.0;

type Cell = (i32, i32);

const HERO_CELL: Cell = (6, 5); // le joueur est toujours au centre

// ---------------------------------------------------------------------------------------------
// Image de travail
// ---------------------------------------------------------------------------------------------

struct Canvas {
    px: Vec<Color32>,
}

impl Canvas {
    fn new() -> Self {
        Self { px: vec![C3; (W * H) as usize] }
    }

    fn put(&mut self, x: i32, y: i32, color: Color32) {
        if (0..W).contains(&x) && (0..H).contains(&y) {
            self.px[(y * W + x) as usize] = color;
        }
    }

    fn get(&self, x: i32, y: i32) -> Color32 {
        self.px[(y * W + x) as usize]
    }

    fn sprite(&mut self, x: i32, y: i32, sprite: &Sprite) {
        for (dy, row) in sprite.iter().enumerate() {
            for (dx, ch) in row.chars().enumerate() {
                let color = match ch {
                    '#' => C0,
                    'o' => C1,
                    '+' => C2,
                    '-' => C3,
                    _ => continue, // '.' = transparent
                };
                self.put(x + dx as i32, y + dy as i32, color);
            }
        }
    }
}

/// Un cran plus clair dans la palette (pour la brume).
fn lighten(c: Color32) -> Color32 {
    if c == C0 {
        C1
    } else if c == C1 {
        C2
    } else {
        C3
    }
}

fn hash(s: &str) -> u64 {
    // FNV-1a : simple, et identique à chaque lancement (contrairement au hasher par défaut de HashMap)
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Bruit déterministe par pixel.
fn noise(x: i32, y: i32, seed: u64) -> u64 {
    let mut v = seed ^ (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    v ^= v >> 29;
    v = v.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    v ^ (v >> 32)
}

// ---------------------------------------------------------------------------------------------
// Lieux
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum Biome {
    Village,
    Inn,
    Mill,
    Bridge,
    Forest,
    Cave,
    Glade,
    Forge,
}

impl Biome {
    fn from_room(room_id: &str) -> Self {
        match room_id.rsplit('.').next().unwrap_or("") {
            "auberge" => Biome::Inn,
            "moulin" => Biome::Mill,
            "pont" => Biome::Bridge,
            "lisiere" => Biome::Forest,
            "grotte" => Biome::Cave,
            "clairiere" => Biome::Glade,
            "forge" => Biome::Forge,
            _ => Biome::Village,
        }
    }

    /// La brume de Brumeval ne s'invite pas dans les bâtiments ni dans la grotte.
    fn foggy(self) -> bool {
        matches!(self, Biome::Village | Biome::Bridge | Biome::Forest | Biome::Glade)
    }

    /// Sur le pont, seul le tablier est praticable (le reste est de l'eau).
    fn walkable(self, (x, y): Cell) -> bool {
        self != Biome::Bridge || is_deck(x, y)
    }
}

/// Tablier du pont : une croix qui relie les quatre murs.
fn is_deck(x: i32, y: i32) -> bool {
    (4..=5).contains(&y) || (5..=6).contains(&x)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Decor {
    Tree,
    Bush,
    Rock,
    Menhir,
    Anvil,
    Fire,
    Fountain,
    Barrel,
    Millstone,
}

/// Décor fixe de chaque lieu (ignoré s'il gêne une porte ou le joueur).
fn decor_plan(biome: Biome) -> &'static [(Decor, Cell)] {
    use Decor::*;
    match biome {
        Biome::Village => &[(Fountain, (3, 3)), (Barrel, (9, 2)), (Bush, (2, 7)), (Bush, (9, 7)), (Barrel, (10, 7))],
        Biome::Inn => &[(Barrel, (1, 1)), (Barrel, (2, 1)), (Barrel, (10, 1)), (Barrel, (10, 8))],
        Biome::Mill => &[(Millstone, (2, 2)), (Barrel, (10, 1)), (Barrel, (10, 2)), (Barrel, (1, 8)), (Millstone, (9, 7))],
        Biome::Bridge => &[],
        Biome::Forest => &[
            (Tree, (1, 1)),
            (Tree, (3, 1)),
            (Tree, (8, 1)),
            (Tree, (10, 2)),
            (Tree, (1, 3)),
            (Tree, (2, 7)),
            (Tree, (3, 8)),
            (Tree, (9, 8)),
            (Tree, (10, 6)),
            (Bush, (2, 5)),
            (Bush, (9, 3)),
            (Bush, (8, 7)),
        ],
        Biome::Cave => &[(Rock, (1, 1)), (Rock, (10, 1)), (Rock, (2, 7)), (Rock, (9, 6)), (Rock, (7, 2)), (Rock, (4, 7))],
        Biome::Glade => &[
            (Menhir, (3, 2)),
            (Menhir, (8, 2)),
            (Menhir, (3, 7)),
            (Menhir, (8, 7)),
            (Bush, (1, 1)),
            (Bush, (10, 8)),
            (Bush, (10, 1)),
            (Bush, (1, 8)),
        ],
        Biome::Forge => &[(Anvil, (3, 3)), (Fire, (9, 2)), (Barrel, (1, 1)), (Barrel, (10, 7)), (Barrel, (10, 8))],
    }
}

// ---------------------------------------------------------------------------------------------
// Disposition (pure : mêmes entrées, même scène)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Npc,
    Item,
    Player,
}

#[derive(Debug, Clone, PartialEq)]
struct Thing {
    kind: Kind,
    id: String,
    cell: Cell,
}

#[derive(Debug, Clone, PartialEq)]
struct Door {
    direction: String,
    cells: Vec<Cell>,
    stairs: bool, // direction autre que nord/sud/est/ouest : un escalier dans la salle
}

#[derive(Debug, PartialEq)]
struct Scene {
    biome: Biome,
    doors: Vec<Door>,
    props: Vec<(Decor, Cell)>,
    things: Vec<Thing>,
}

fn door_cells(direction: &str, stair_slot: &mut usize) -> (Vec<Cell>, bool) {
    match direction {
        "north" => (vec![(5, 0), (6, 0)], false),
        "south" => (vec![(5, ROWS - 1), (6, ROWS - 1)], false),
        "west" => (vec![(0, 4), (0, 5)], false),
        "east" => (vec![(COLS - 1, 4), (COLS - 1, 5)], false),
        _ => {
            const SLOTS: [Cell; 4] = [(2, 2), (9, 2), (2, 7), (9, 7)];
            let cell = SLOTS[*stair_slot % SLOTS.len()];
            *stair_slot += 1;
            (vec![cell], true)
        }
    }
}

fn layout(look: &Look, me: &str) -> Scene {
    let biome = Biome::from_room(&look.room.id);
    let mut taken: HashSet<Cell> = HashSet::new();
    taken.insert(HERO_CELL);

    let mut doors = Vec::new();
    let mut stair_slot = 0;
    for direction in look.room.exits.keys() {
        let (cells, stairs) = door_cells(direction, &mut stair_slot);
        for &(x, y) in &cells {
            taken.insert((x, y));
            // on libère le chemin devant la porte (2 cases vers l'intérieur de la salle)
            for depth in 1..=2 {
                taken.insert(match direction.as_str() {
                    "north" => (x, y + depth),
                    "south" => (x, y - depth),
                    "west" => (x + depth, y),
                    "east" => (x - depth, y),
                    _ => (x, y),
                });
            }
        }
        doors.push(Door { direction: direction.clone(), cells, stairs });
    }

    // le décor passe avant les personnages ; s'il gêne une porte ou le joueur, on l'ignore
    let props: Vec<(Decor, Cell)> = decor_plan(biome).iter().copied().filter(|&(_, cell)| taken.insert(cell)).collect();

    let mut things = Vec::new();
    let groups = [
        (Kind::Item, look.items.iter().collect::<Vec<_>>()),
        (Kind::Npc, look.npcs.iter().collect()),
        (Kind::Player, look.players.iter().filter(|p| p.as_str() != me).collect()),
    ];
    for (kind, ids) in groups {
        for id in ids {
            if let Some(cell) = place(biome, &look.room.id, id, &mut taken) {
                things.push(Thing { kind, id: id.clone(), cell });
            }
        }
    }
    Scene { biome, doors, props, things }
}

/// Case libre de l'intérieur (x 1..=10, y 1..=8) à partir du hash de `room/id` ; sonde la suivante si prise.
fn place(biome: Biome, room_id: &str, id: &str, taken: &mut HashSet<Cell>) -> Option<Cell> {
    const IW: u64 = (COLS - 2) as u64;
    const N: u64 = IW * (ROWS - 2) as u64;
    let start = hash(&format!("{}/{}", room_id, id)) % N;
    for step in 0..N {
        let idx = (start + step) % N;
        let cell = (1 + (idx % IW) as i32, 1 + (idx / IW) as i32);
        if biome.walkable(cell) && taken.insert(cell) {
            return Some(cell);
        }
    }
    None
}

fn sprite_for(kind: Kind, id: &str) -> &'static Sprite {
    let key = id.rsplit('.').next().unwrap_or(id);
    match (kind, key) {
        (Kind::Npc, "ancienne") => &sprites::ANCIENNE,
        (Kind::Npc, "brenna") => &sprites::BRENNA,
        (Kind::Npc, "gobelins" | "gobelin") => &sprites::GOBELIN,
        (Kind::Npc, "loup") => &sprites::LOUP,
        (Kind::Npc, _) => &sprites::NPC,
        (Kind::Item, "epee") => &sprites::EPEE,
        (Kind::Item, "minerai") => &sprites::MINERAI,
        (Kind::Item, "herbes") => &sprites::HERBES,
        (Kind::Item, "herbes_2") => &sprites::BAUME,
        (Kind::Item, "bouclier") => &sprites::BOUCLIER,
        (Kind::Item, _) => &sprites::ITEM,
        (Kind::Player, _) => &sprites::PLAYER,
    }
}

// ---------------------------------------------------------------------------------------------
// Rendu dans l'image
// ---------------------------------------------------------------------------------------------

fn floor_color(biome: Biome, x: i32, y: i32, seed: u64, t: f64) -> Color32 {
    let n = noise(x, y, seed);
    match biome {
        // pavés décalés d'une rangée sur l'autre
        Biome::Village => {
            let offset = if (y / 8) % 2 == 0 { 0 } else { 4 };
            if y % 8 == 0 || (x + offset) % 8 == 0 || n.is_multiple_of(29) {
                C2
            } else {
                C3
            }
        }
        // longues lames de parquet
        Biome::Inn => {
            if y % 5 == 0 || (x + (y / 5) * 17) % 56 == 0 || n.is_multiple_of(61) {
                C2
            } else {
                C3
            }
        }
        // planches verticales poussiéreuses du moulin
        Biome::Mill => {
            if x % 6 == 0 || (y + (x / 6) * 11) % 40 == 0 {
                C1
            } else if n.is_multiple_of(29) {
                C3
            } else {
                C2
            }
        }
        // tablier de planches au milieu de l'eau qui ondule
        Biome::Bridge => {
            if is_deck(x / CELL, y / CELL) {
                if x % 4 == 0 || n.is_multiple_of(41) {
                    C2
                } else {
                    C3
                }
            } else {
                let wave = (t * 2.0) as i32;
                if (x / 3 + y + wave) % 7 == 0 {
                    C2
                } else if n.is_multiple_of(47) {
                    C0
                } else {
                    C1
                }
            }
        }
        // herbe, touffes et fleurs
        Biome::Forest | Biome::Glade => {
            if biome == Biome::Glade && n.is_multiple_of(131) {
                C0
            } else if n.is_multiple_of(19) {
                C2
            } else if n.is_multiple_of(61) {
                C1
            } else {
                C3
            }
        }
        // grotte : clair au centre pour rester lisible, de plus en plus sombre près des parois
        Biome::Cave => {
            let dx = (x - W / 2).abs() as f32 / (W / 2) as f32;
            let dy = (y - H / 2).abs() as f32 / (H / 2) as f32;
            let d = dx.max(dy); // 0 au centre, 1 contre les murs
            if d > 0.88 || (d > 0.66 && (x + y) % 2 == 0) || n.is_multiple_of(9) {
                C1
            } else if n.is_multiple_of(71) {
                C3
            } else {
                C2
            }
        }
        // dalles en damier, noircies de suie
        Biome::Forge => {
            if x % 16 == 0 || y % 16 == 0 || n.is_multiple_of(23) {
                C1
            } else if (x / 16 + y / 16) % 2 == 0 {
                C3
            } else {
                C2
            }
        }
    }
}

fn draw_wall(canvas: &mut Canvas, biome: Biome, cell: Cell) {
    let (x, y) = (cell.0 * CELL, cell.1 * CELL);
    let sprite = match biome {
        Biome::Forest | Biome::Glade => &sprites::TREE, // l'herbe du sol reste visible autour
        Biome::Cave => &sprites::WALL_ROCK,
        _ => &sprites::WALL_BRICK,
    };
    canvas.sprite(x, y, sprite);
}

fn draw_door(canvas: &mut Canvas, biome: Biome, cell: Cell, seed: u64) {
    let (x, y) = (cell.0 * CELL, cell.1 * CELL);
    match biome {
        Biome::Inn | Biome::Mill | Biome::Forge => canvas.sprite(x, y, &sprites::DOOR_WOOD),
        Biome::Cave => canvas.sprite(x, y, &sprites::DOOR_DARK),
        // plein air : un chemin de terre qui traverse la lisière
        _ => {
            for dy in 0..CELL {
                for dx in 0..CELL {
                    let n = noise(x + dx, y + dy, seed ^ 0xD00D);
                    canvas.put(x + dx, y + dy, if n.is_multiple_of(7) { C1 } else { C2 });
                }
            }
        }
    }
}

/// Brume : bandes qui dérivent lentement, tramées en damier (un cran plus clair).
fn draw_fog(canvas: &mut Canvas, t: f64) {
    let t = t as f32;
    for y in 0..H {
        for x in 0..W {
            if (x + y) % 2 != 0 {
                continue;
            }
            let (fx, fy) = (x as f32, y as f32);
            let band = (fx * 0.045 + fy * 0.03 + t * 0.7).sin() + (fy * 0.08 - fx * 0.02 + t * 0.45).sin();
            if band > 1.0 {
                let c = lighten(canvas.get(x, y));
                canvas.put(x, y, c);
            }
        }
    }
}

fn draw_prop(canvas: &mut Canvas, decor: Decor, cell: Cell, t: f64) {
    let (x, y) = (cell.0 * CELL, cell.1 * CELL);
    let sprite = match decor {
        Decor::Tree => &sprites::TREE,
        Decor::Bush => &sprites::BUSH,
        Decor::Rock => &sprites::ROCK,
        Decor::Menhir => &sprites::MENHIR,
        Decor::Anvil => &sprites::ANVIL,
        Decor::Fire => {
            if (t * 6.0) as i64 % 2 == 0 {
                &sprites::FIRE_A
            } else {
                &sprites::FIRE_B
            }
        }
        Decor::Fountain => &sprites::FOUNTAIN,
        Decor::Barrel => &sprites::BARREL,
        Decor::Millstone => &sprites::MILLSTONE,
    };
    canvas.sprite(x, y, sprite);
}

fn render(scene: &Scene, room_id: &str, t: f64) -> Canvas {
    let seed = hash(room_id);
    let mut canvas = Canvas::new();

    for y in 0..H {
        for x in 0..W {
            canvas.px[(y * W + x) as usize] = floor_color(scene.biome, x, y, seed, t);
        }
    }

    // murs, puis ouvertures
    let door_at: HashSet<Cell> = scene.doors.iter().filter(|d| !d.stairs).flat_map(|d| d.cells.iter().copied()).collect();
    for cy in 0..ROWS {
        for cx in 0..COLS {
            if cx == 0 || cy == 0 || cx == COLS - 1 || cy == ROWS - 1 {
                if door_at.contains(&(cx, cy)) {
                    draw_door(&mut canvas, scene.biome, (cx, cy), seed);
                } else {
                    draw_wall(&mut canvas, scene.biome, (cx, cy));
                }
            }
        }
    }
    for door in scene.doors.iter().filter(|d| d.stairs) {
        canvas.sprite(door.cells[0].0 * CELL, door.cells[0].1 * CELL, &sprites::STAIRS);
    }
    for &(decor, cell) in &scene.props {
        draw_prop(&mut canvas, decor, cell, t);
    }

    // la brume passe devant le décor, mais derrière les personnages (qui restent lisibles)
    if scene.biome.foggy() {
        draw_fog(&mut canvas, t);
    }

    for thing in &scene.things {
        canvas.sprite(thing.cell.0 * CELL, thing.cell.1 * CELL, sprite_for(thing.kind, &thing.id));
    }
    // le héros respire : il monte d'un pixel une demi-seconde sur deux
    let bob = if (t * 2.0) as i64 % 2 == 0 { 0 } else { -1 };
    canvas.sprite(HERO_CELL.0 * CELL, HERO_CELL.1 * CELL + bob, &sprites::HERO);
    canvas
}

// ---------------------------------------------------------------------------------------------
// Interface
// ---------------------------------------------------------------------------------------------

/// Dialogue en cours avec un PNJ (boîte de texte façon Pokémon, texte qui s'écrit lettre par lettre).
pub struct Dialogue {
    pub speaker: String,
    pub text: String,
    pub started: Option<f64>, // instant d'affichage de la première lettre, fixé au premier dessin
}

/// État de la vue : la texture de la scène et le dialogue éventuel.
#[derive(Default)]
pub struct SceneView {
    tex: Option<TextureHandle>,
    pub dialogue: Option<Dialogue>,
}

impl SceneView {
    /// Dessine la salle et renvoie la commande demandée par un clic (porte = MOVE, objet = TAKE, PNJ = TALK).
    pub fn ui(&mut self, ui: &mut egui::Ui, look: &Look, me: &str) -> Option<String> {
        let now = ui.input(|i| i.time);
        let avail = ui.available_size();
        // la vue prend tout l'espace, sauf de quoi laisser un chat lisible dessous
        let s = (avail.x / W as f32).min((avail.y - RESERVED_BELOW) / H as f32).max(1.0);
        let size = Vec2::new(W as f32, H as f32) * s;
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let origin = rect.min.round();
        let painter = ui.painter_at(rect);

        let scene = layout(look, me);
        let canvas = render(&scene, &look.room.id, now);
        let image = ColorImage::new([W as usize, H as usize], canvas.px);
        let texture = match &mut self.tex {
            Some(tex) => {
                tex.set(image, TextureOptions::NEAREST);
                tex
            }
            None => self.tex.insert(ui.ctx().load_texture("scene", image, TextureOptions::NEAREST)),
        };
        painter.image(
            texture.id(),
            Rect::from_min_size(origin, size),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        // la brume, l'eau et le feu bougent : on redessine régulièrement
        ui.ctx().request_repaint_after(Duration::from_millis(120));

        let cell_rect = |cell: Cell| {
            Rect::from_min_size(
                origin + Vec2::new(cell.0 as f32, cell.1 as f32) * CELL as f32 * s,
                Vec2::splat(CELL as f32 * s),
            )
        };
        let mut command = None;

        // zones cliquables (désactivées pendant un dialogue)
        if self.dialogue.is_none() {
            let mut clickable: Vec<(Rect, String, String)> = Vec::new(); // zone, infobulle, commande
            let dests: HashMap<&String, &String> = look.room.exits.iter().collect();
            for door in &scene.doors {
                let zone = door.cells.iter().map(|&c| cell_rect(c)).reduce(|a, b| a.union(b)).unwrap_or(Rect::NOTHING);
                let dest = dests.get(&door.direction).map(|d| display_name(d)).unwrap_or_default();
                clickable.push((zone, format!("{} → {}", door.direction, dest), format!("MOVE {}", door.direction)));
            }
            for thing in &scene.things {
                let name = look.real_name(&thing.id).map(str::to_string).unwrap_or_else(|| display_name(&thing.id));
                let (tip, cmd) = match thing.kind {
                    Kind::Item => (format!("{} (prendre)", name), format!("TAKE {}", thing.id)),
                    Kind::Npc => (format!("{} (parler)", name), format!("TALK {}", thing.id)),
                    Kind::Player => (thing.id.clone(), String::new()),
                };
                clickable.push((cell_rect(thing.cell), tip, cmd));
            }
            for (i, (zone, tip, cmd)) in clickable.into_iter().enumerate() {
                let response = ui.interact(zone, ui.scope_id().with(("scene", i)), Sense::click());
                if response.hovered() {
                    painter.rect_stroke(zone, 0.0, Stroke::new(s.max(2.0), C0), egui::StrokeKind::Outside);
                }
                let response = response.on_hover_text(tip);
                if !cmd.is_empty() && response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    command = Some(cmd);
                }
            }
        }

        if let Some(d) = self.dialogue.as_mut() {
            let started = *d.started.get_or_insert(now);
            let total = d.text.chars().count();
            let shown = (((now - started) * 30.0) as usize).min(total); // 30 lettres par seconde
            let done = shown >= total;

            let font = FontId::monospace((6.5 * s).max(11.0));
            let inner_w = (W as f32 - 16.0) * s;
            let full = painter.layout(d.text.clone(), font.clone(), C0, inner_w);
            let visible: String = d.text.chars().take(shown).collect();
            let part = painter.layout(visible, font, C0, inner_w);

            let height = (full.size().y + 12.0 * s).max(36.0 * s).min((H as f32 - 12.0) * s);
            let boxr = Rect::from_min_size(
                origin + Vec2::new(4.0, H as f32 - 4.0) * s - Vec2::new(0.0, height),
                Vec2::new((W as f32 - 8.0) * s, height),
            );
            painter.rect_filled(boxr, 0.0, C0);
            painter.rect_filled(boxr.shrink(2.0 * s), 0.0, C3);
            painter.rect_stroke(boxr.shrink(3.5 * s), 0.0, Stroke::new(s, C1), egui::StrokeKind::Inside);
            painter.galley(boxr.min + Vec2::splat(6.0 * s), part, C0);

            if !d.speaker.is_empty() {
                let tag = painter.layout_no_wrap(d.speaker.clone(), FontId::monospace((6.0 * s).max(10.0)), C0);
                let tag_rect = Rect::from_min_size(boxr.min + Vec2::new(6.0 * s, -8.0 * s), tag.size() + Vec2::splat(4.0 * s));
                painter.rect_filled(tag_rect.expand(s), 0.0, C0);
                painter.rect_filled(tag_rect, 0.0, C3);
                painter.galley(tag_rect.min + Vec2::splat(2.0 * s), tag, C0);
            }

            if done {
                // petit triangle « suite » qui clignote
                if (now * 2.0) as i64 % 2 == 0 {
                    let c = boxr.max - Vec2::new(10.0, 9.0) * s;
                    let u = 3.0 * s;
                    painter.add(Shape::convex_polygon(
                        vec![c, c + Vec2::new(2.0 * u, 0.0), c + Vec2::new(u, u)],
                        C0,
                        Stroke::NONE,
                    ));
                }
            } else {
                ui.ctx().request_repaint(); // l'animation du texte demande des images régulières
            }

            // clic : termine l'écriture, puis ferme la boîte
            let response = ui.interact(boxr, ui.scope_id().with("dialogue"), Sense::click());
            if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                if done {
                    self.dialogue = None;
                } else {
                    d.started = Some(now - 1.0e6);
                }
            }
        }
        command
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use client_core::Room;
    use std::collections::BTreeMap;

    fn look_in(room: &str, exits: &[&str], items: &[&str], npcs: &[&str], players: &[&str]) -> Look {
        Look {
            room: Room {
                id: room.to_string(),
                name: "Test".to_string(),
                description: String::new(),
                exits: exits.iter().map(|d| (d.to_string(), "room.autre".to_string())).collect::<BTreeMap<_, _>>(),
            },
            players: players.iter().map(|s| s.to_string()).collect(),
            items: items.iter().map(|s| s.to_string()).collect(),
            item_details: Vec::new(),
            npc_details: Vec::new(),
            npcs: npcs.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn look(exits: &[&str], items: &[&str], npcs: &[&str], players: &[&str]) -> Look {
        look_in("room.place", exits, items, npcs, players)
    }

    #[test]
    fn disposition_stable() {
        let l = look(&["north", "south"], &["item.herbes"], &["npc.ancienne"], &["alice"]);
        assert_eq!(layout(&l, "moi"), layout(&l, "moi"));
    }

    #[test]
    fn le_lieu_vient_de_l_id_de_la_salle() {
        assert_eq!(Biome::from_room("room.forge"), Biome::Forge);
        assert_eq!(Biome::from_room("room.grotte"), Biome::Cave);
        assert_eq!(Biome::from_room("room.place"), Biome::Village);
        assert_eq!(Biome::from_room("quelque_chose"), Biome::Village);
    }

    #[test]
    fn portes_sur_le_bon_mur() {
        let l = look(&["north", "south", "east", "west"], &[], &[], &[]);
        let scene = layout(&l, "moi");
        let cells = |dir: &str| scene.doors.iter().find(|d| d.direction == dir).unwrap().cells.clone();
        assert!(cells("north").iter().all(|c| c.1 == 0));
        assert!(cells("south").iter().all(|c| c.1 == ROWS - 1));
        assert!(cells("west").iter().all(|c| c.0 == 0));
        assert!(cells("east").iter().all(|c| c.0 == COLS - 1));
    }

    #[test]
    fn direction_inconnue_devient_escalier_a_l_interieur() {
        let l = look(&["up"], &[], &[], &[]);
        let scene = layout(&l, "moi");
        let d = &scene.doors[0];
        assert!(d.stairs);
        let (x, y) = d.cells[0];
        assert!((1..COLS - 1).contains(&x) && (1..ROWS - 1).contains(&y));
    }

    #[test]
    fn rien_ne_se_chevauche_dans_aucun_lieu() {
        let items: Vec<String> = (0..12).map(|i| format!("item.objet{i}")).collect();
        let item_refs: Vec<&str> = items.iter().map(String::as_str).collect();
        for room in ["place", "auberge", "moulin", "pont", "lisiere", "grotte", "clairiere", "forge"] {
            let l = look_in(&format!("room.{room}"), &["north", "east", "up"], &item_refs, &["npc.a", "npc.b"], &["alice", "bob"]);
            let scene = layout(&l, "moi");
            let mut seen = HashSet::new();
            seen.insert(HERO_CELL);
            for d in &scene.doors {
                for c in &d.cells {
                    assert!(seen.insert(*c), "{room} : porte superposée {c:?}");
                }
            }
            for (_, cell) in &scene.props {
                assert!(seen.insert(*cell), "{room} : décor superposé {cell:?}");
            }
            for thing in &scene.things {
                let (x, y) = thing.cell;
                assert!((1..COLS - 1).contains(&x) && (1..ROWS - 1).contains(&y), "{room} : hors de la salle {thing:?}");
                assert!(scene.biome.walkable(thing.cell), "{room} : dans l'eau {thing:?}");
                assert!(seen.insert(thing.cell), "{room} : chevauchement {thing:?}");
            }
            assert_eq!(scene.things.len(), 16, "{room} : tout le monde doit trouver une place");
        }
    }

    #[test]
    fn le_decor_ne_bloque_pas_les_portes() {
        // dans la lisière, les sorties nord/sud/est restent dégagées malgré les arbres
        let l = look_in("room.lisiere", &["north", "south", "east"], &[], &[], &[]);
        let scene = layout(&l, "moi");
        for (_, (x, y)) in &scene.props {
            assert!(!(5..=6).contains(x) || !(1..=2).contains(y), "décor sur le chemin nord : {x},{y}");
            assert!(!(5..=6).contains(x) || !(7..=8).contains(y), "décor sur le chemin sud : {x},{y}");
            assert!(!(9..=10).contains(x) || !(4..=5).contains(y), "décor sur le chemin est : {x},{y}");
        }
    }

    #[test]
    fn le_joueur_local_n_est_pas_dessine_deux_fois() {
        let l = look(&[], &[], &[], &["moi", "alice"]);
        let scene = layout(&l, "moi");
        let ids: Vec<_> = scene.things.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["alice"]);
    }

    #[test]
    fn sprites_propres_aux_personnages_du_theme() {
        assert_eq!(*sprite_for(Kind::Npc, "npc.ancienne"), sprites::ANCIENNE);
        assert_eq!(*sprite_for(Kind::Npc, "npc.loup"), sprites::LOUP);
        assert_eq!(*sprite_for(Kind::Item, "item.herbes_2"), sprites::BAUME);
        assert_eq!(*sprite_for(Kind::Npc, "npc.inconnu"), sprites::NPC);
        assert_eq!(*sprite_for(Kind::Item, "item.inconnu"), sprites::ITEM);
    }

    #[test]
    fn le_rendu_est_deterministe_et_anime() {
        let l = look(&["north"], &[], &["npc.ancienne"], &[]);
        let scene = layout(&l, "moi");
        let a = render(&scene, &l.room.id, 0.0);
        let b = render(&scene, &l.room.id, 0.0);
        let c = render(&scene, &l.room.id, 5.0);
        assert!(a.px == b.px);
        assert!(a.px != c.px, "la brume et le héros doivent bouger avec le temps");
        // seules les 4 couleurs de la palette sont utilisées
        assert!(a.px.iter().all(|p| [C0, C1, C2, C3].contains(p)));
    }

    /// Exporte une image par salle quand `SCENE_DUMP=<dossier>` est défini (pour les regarder à l'œil).
    #[test]
    fn exporte_les_salles_si_demande() {
        let Ok(dir) = std::env::var("SCENE_DUMP") else { return };
        // (salle, sorties, objets, PNJ)
        type Spec = (&'static str, &'static [&'static str], &'static [&'static str], &'static [&'static str]);
        let rooms: [Spec; 8] = [
            ("place", &["north", "south"], &[], &["npc.ancienne"]),
            ("auberge", &["south", "east"], &["item.epee"], &[]),
            ("moulin", &["west", "east"], &[], &["npc.gobelins"]),
            ("pont", &["west", "south"], &[], &[]),
            ("lisiere", &["north", "south", "east"], &[], &[]),
            ("grotte", &["west"], &["item.minerai"], &["npc.loup"]),
            ("clairiere", &["north", "west"], &["item.herbes"], &[]),
            ("forge", &["north", "east"], &["item.bouclier", "item.herbes_2"], &["npc.brenna"]),
        ];
        std::fs::create_dir_all(&dir).unwrap();
        for (name, exits, items, npcs) in rooms {
            let l = look_in(&format!("room.{name}"), exits, items, npcs, &["alice"]);
            let scene = layout(&l, "moi");
            let canvas = render(&scene, &l.room.id, 1.0);
            let mut ppm = format!("P6\n{W} {H}\n255\n").into_bytes();
            for p in &canvas.px {
                ppm.extend_from_slice(&[p.r(), p.g(), p.b()]);
            }
            std::fs::write(format!("{dir}/{name}.ppm"), ppm).unwrap();
        }
    }
}
