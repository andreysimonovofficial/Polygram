mod background;
mod canvas;
mod department_layers;
mod drag_preview;
mod highlight;
mod overlap;
mod process_layers;

pub mod constants;
pub mod container;
pub mod cover;
pub mod cover_geometry;
pub mod edge;
pub mod object;
pub mod process_header;
pub mod row;
pub mod status;
pub mod style;

pub use background::DotGrid;
pub use object::{paint_process, ProcessPaintResult};
pub use row::paint_add_row;
