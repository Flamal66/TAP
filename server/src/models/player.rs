pub struct Player {
    pub username: String,
    pub health: u32,
    pub attack: u32,
    #[allow(dead_code)]
    pub is_active: bool,
    pub inventory: Inventory,
    pub current_room: String,
    pub group_id: Option<String>,
}

pub struct Inventory {
    // Ids des objets portés (le détail est dans World.items)
    pub items: Vec<String>,
}
