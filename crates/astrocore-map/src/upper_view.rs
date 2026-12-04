//! Адресный взгляд вверх без изменения координат тела (ADR-0032).
//! Источник поведения: CESharedZLevelsSystem.View.cs и ScalingViewport.CEZLevels.cs,
//! KingdomDream @ bb84097c31a1bab3c6d1712fb9aab865ca1e56c4.
//! Нет пока: автопросмотра лестниц, взгляда вниз и смещения перспективы.

use astrocore_math::Vec2;
use bevy_ecs::{component::Component, entity::Entity, world::World};
use serde::{Deserialize, Serialize};

use crate::ApertureView;

/// Игровое разрешение смотреть вверх. Сервер всё равно сверяет карту и крышу.
#[derive(Component, Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct UpperLevelView;

/// Верхний этаж доступен, если связная пара существует и клетка над глазом прозрачна.
pub fn open_upper_level(world: &World, map: Entity, level: i16, position: Vec2) -> Option<i16> {
    let above = level.checked_add(1)?;
    ApertureView::new(world, map, above)?
        .contains_tile(world, position)
        .then_some(above)
}

/// Уровень фактически доступного верхнего обзора конкретного наблюдателя.
pub fn active_upper_level(
    world: &World,
    viewer: Entity,
    map: Entity,
    level: i16,
    position: Vec2,
) -> Option<i16> {
    world.get::<UpperLevelView>(viewer)?;
    open_upper_level(world, map, level, position)
}
