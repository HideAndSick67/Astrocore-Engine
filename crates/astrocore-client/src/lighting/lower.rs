//! Выбор грида для карты теней нижней палубы (ADR-0030).
//! Выбирается ближайший к окну грид с тайлами на нужном этаже.

use astrocore_map::{Map, MapGrid, TransformWorldExt};
use astrocore_math::Vec2;
use bevy_ecs::{entity::Entity, world::World};

pub(super) fn grid(world: &World, map: Entity, level: i16, focus: Vec2) -> Option<Entity> {
    world.get::<Map>(map)?.grids().iter().copied().filter_map(|entity| {
        let grid = world.get::<MapGrid>(entity)?;
        let pose = world.world_transform(entity)?;
        let local_level = level.checked_sub(pose.level)?;
        let focus = pose.to_local(focus);
        let distance = grid.chunks()
            .filter(|(chunk, data)| chunk.z == local_level && data.filled() > 0)
            .map(|(chunk, _)| {
                let middle = Vec2::new(chunk.x as f32, chunk.y as f32) * 32.0 + Vec2::splat(16.0);
                focus.distance_squared(middle)
            })
            .min_by(f32::total_cmp)?;
        Some((entity, distance))
    }).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(grid, _)| grid)
}
