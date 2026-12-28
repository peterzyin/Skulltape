//! How every pixel moves from one frame to the next.
mod camera;
mod field;
mod look;
mod luma;
mod motion;
mod patches;
mod world;

pub use luma::Luma;
pub use motion::{Memory, Motion, FINE};

use crate::pool::Pool;

/// Both frames must have the same size. `memory` is what the pairs before taught, empty at first.
pub fn estimate(a: &Luma, b: &Luma, memory: &mut Memory, pool: &Pool) -> Motion {
    let camera = camera::find(a, b, pool);
    let grid = patches::search(a, b, &camera, pool);
    let world = world::World::new(&camera, &grid, a.width, a.height, pool);
    motion::per_pixel(a, b, &grid, world, memory, pool)
}
