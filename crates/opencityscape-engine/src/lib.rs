//! OpenCityscape runtime engine: `.wld` world + animated `.mdl` rendering and first-person play.
//!
//! Everything except [`gpu`] and [`app`] is GPU-free so spawn resolution, matrix math, and
//! collision can be unit-tested headlessly.

pub mod actor;
pub mod app;
pub mod assets;
pub mod collision;
pub mod combat;
pub mod gpu;
pub mod math;
pub mod player;
pub mod scene;
pub mod sim;
pub mod spawn;
pub mod vfs;
pub mod weapon;
pub mod world;
