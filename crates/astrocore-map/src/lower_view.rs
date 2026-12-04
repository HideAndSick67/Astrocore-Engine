//! Адресный взгляд вниз, не меняющий положение или этаж тела.
//! Источник: CESharedZLevelsSystem.View.cs и ScalingViewport.CEZLevels.cs,
//! KingdomDream @ bb84097c31a1bab3c6d1712fb9aab865ca1e56c4.
//! Нет пока: авторских смещений перспективы между палубами.

use astrocore_math::Vec2;
use bevy_ecs::{component::Component, entity::Entity, world::World};
use serde::{Deserialize, Serialize};

use crate::{ApertureView, TransformWorldExt};

/// Запрос вида, уже проверенный серверной игровой механикой.
#[derive(Component, Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct LowerLevelView;

pub const LOOK_DOWN_FORWARD: f32 = 1.5;

/// Возвращает нижний этаж и центр взгляда. Проверка плитки не подменяет
/// дополнительную проверку преград в игре.
pub fn open_lower_view(
    world: &World,
    viewer: Entity,
    map: Entity,
    level: i16,
    position: Vec2,
) -> Option<(i16, Vec2)> {
    let rotation = world.world_transform(viewer)?.rotation.0;
    let center = position + Vec2::new(rotation.cos(), rotation.sin()) * LOOK_DOWN_FORWARD;
    let aperture = ApertureView::new(world, map, level)?;
    aperture.contains_tile(world, center).then_some((aperture.lower, center))
}

pub fn active_lower_view(
    world: &World,
    viewer: Entity,
    map: Entity,
    level: i16,
    position: Vec2,
) -> Option<(i16, Vec2)> {
    world.get::<LowerLevelView>(viewer)?;
    open_lower_view(world, viewer, map, level, position)
}
