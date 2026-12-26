//! How strong the wave is at any place around an antenna: relief, curve of the Earth, bent by the air, reflections, diffraction.
//!
//! For a detection: a [`Walk`] over the ground, then [`Walk::strength`] for each altitude and each wavelength. Nothing is stored between
//! two looks.

mod bearing;
mod elementary;
pub mod equation;
mod mirrors;
mod strength;
mod walk;

pub use bearing::{Bearing, Level};
pub use strength::{FLOOR_DB, Path, Wave};
pub use walk::{Grid, Ridge, Sight, Walk};
