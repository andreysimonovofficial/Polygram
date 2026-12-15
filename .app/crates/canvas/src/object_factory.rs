use polygram_core::id_allocator::allocate_id;

use crate::{Canvas, NodeKind, ObjectGeom};

impl Canvas {
    /// Adds a department at the given grid cell position.
    pub fn add_department(&mut self, cell_x: i32, cell_y: i32, name: impl Into<String>) -> String {
        let existing_ids: Vec<String> = self
            .objects
            .iter()
            .map(|object| object.id.clone())
            .collect();
        let id = allocate_id(&existing_ids);
        let name = name.into();
        let ix = self.objects.len() as u32;
        self.objects.push(ObjectGeom {
            ix,
            id: id.clone(),
            name,
            kind: NodeKind::Department,
            rect: polygram_core::layout::Rect::new(cell_x, cell_y, 30, 30),
            direction: None,
            requests: Vec::new(),
            results: Vec::new(),
            parent: None,
            icon: String::new(),
            description: String::new(),
        });
        id
    }

    /// Adds a process at the given grid cell position.
    pub fn add_process(&mut self, cell_x: i32, cell_y: i32, name: impl Into<String>) -> String {
        let existing_ids: Vec<String> = self
            .objects
            .iter()
            .map(|object| object.id.clone())
            .collect();
        let id = allocate_id(&existing_ids);
        let name = name.into();
        let ix = self.objects.len() as u32;
        self.objects.push(ObjectGeom {
            ix,
            id: id.clone(),
            name,
            kind: NodeKind::Process,
            rect: polygram_core::layout::Rect::new(cell_x, cell_y, 16, 16),
            direction: None,
            requests: Vec::new(),
            results: Vec::new(),
            parent: None,
            icon: String::new(),
            description: String::new(),
        });
        id
    }
}
