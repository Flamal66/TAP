// Objet du monde : chaque objet n'existe qu'en un seul exemplaire
// Sa position (salle ou inventaire) est stockée dans Room et Inventory, pas ici
pub struct Item {
    pub id: String,
    pub name: String,
    // PV rendus par USE_ITEM (None si l'objet ne soigne pas)
    pub heal: Option<u32>,
}
