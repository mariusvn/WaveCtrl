//! The radar scope: projection, themes, layers, labels and the wgpu renderer. It knows `picture`, never `world` (PLAN.md, 3).
//!
//! A view is made of shapes added to a `Canvas`, in the order they are drawn; `render::paint` sends them to the graphics card in one pass:
//! `map::draw`, then what the view adds (coverage, tools), then `traffic::Traffic::draw`.

pub mod canvas;
pub mod font;
pub mod label;
pub mod map;
pub mod polar;
pub mod relief;
pub mod render;
pub mod surface;
pub mod symbol;
pub mod theme;
pub mod traffic;
pub mod view;

pub use canvas::Canvas;
pub use polar::{FOUND_FROM, PolarImage, PolarLayer, PolarLook};
pub use relief::Relief;
pub use theme::Theme;
pub use view::View;
