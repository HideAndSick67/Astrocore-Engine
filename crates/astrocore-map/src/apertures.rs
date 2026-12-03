//! Общая область обзора нижней палубы (ADR-0029).
//! Игра выбирает связные уровни и виды проходимого для обзора пола;
//! физика, взаимодействие, свет и звук этого разрешения не наследуют.

use std::collections::BTreeSet;

use astrocore_math::Vec2;
use bevy_ecs::{component::Component, entity::Entity, world::World};
use serde::{Deserialize, Serialize};

use crate::{Map, MapGrid, TileCoord, TransformWorldExt};

/// Окклюдер пола: закреплённая сущность закрывает обзор через свою клетку.
/// Образец FloorOccluderComponent.cs Robust/SS14 из KingdomDream
/// @ bb84097c31a1bab3c6d1712fb9aab865ca1e56c4.
#[derive(Component, Debug, Clone, Default, Serialize, Deserialize)]
pub struct FloorOccluder {}

/// Opt-in политика на сущности карты. Без компонента обзор одноэтажный.
#[derive(Component, Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelApertures {
    pub levels: BTreeSet<i16>,
    pub transparent_tiles: BTreeSet<u16>,
}

/// Один нижний этаж, разрешённый игровой политикой, и геометрия его проёма.
///
/// Ограничение первого этапа: маска строится из целых мировых клеток.
/// Если верхний грид произвольно повёрнут/сдвинут, обзор закрывается.
pub struct ApertureView<'a> {
    grids: &'a [Entity],
    rules: &'a LevelApertures,
    upper: i16,
    pub lower: i16,
}

impl<'a> ApertureView<'a> {
    pub fn new(world: &'a World, map: Entity, upper: i16) -> Option<Self> {
        let lower = upper.checked_sub(1)?;
        let rules = world.get::<LevelApertures>(map)?;
        if !rules.levels.contains(&upper) || !rules.levels.contains(&lower) {
            return None;
        }
        let grids = world.get::<Map>(map)?.grids();
        for &entity in grids {
            let Some(grid) = world.get::<MapGrid>(entity) else {
                continue;
            };
            let pose = world.world_transform(entity)?;
            let turns = pose.rotation.0 / std::f32::consts::FRAC_PI_2;
            let aligned = (turns - turns.round()).abs() <= 1e-4
                && (pose.position - pose.position.round()).abs().max_element() <= 1e-4;
            if !aligned
                && let Some(z) = upper.checked_sub(pose.level)
                && grid.chunks().any(|(chunk, data)| chunk.z == z && data.filled() > 0)
            {
                return None;
            }
        }
        Some(Self { grids, rules, upper, lower })
    }

    /// Все верхние гриды должны оставлять клетку открытой для обзора.
    pub fn contains(&self, world: &World, point: Vec2) -> bool {
        self.contains_with_occluders(world, point, true)
    }

    /// Оптика плитки без окклюдеров: игра отдельно определяет акустику и свет.
    pub fn contains_tile(&self, world: &World, point: Vec2) -> bool {
        self.contains_with_occluders(world, point, false)
    }

    fn contains_with_occluders(&self, world: &World, point: Vec2, check_occluders: bool) -> bool {
        if !point.is_finite() {
            return false;
        }
        self.grids.iter().all(|&entity| {
            let (Some(grid), Some(pose)) = (
                world.get::<MapGrid>(entity),
                world.world_transform(entity),
            ) else {
                return false;
            };
            let Some(z) = self.upper.checked_sub(pose.level) else {
                return true;
            };
            let coord = TileCoord::containing(pose.to_local(point), z);
            let tile = grid.tile(coord);
            (tile.is_empty() || self.rules.transparent_tiles.contains(&tile.type_id))
                && (!check_occluders
                    || !grid.anchored_at(coord).iter().any(|&entity| world.get::<FloorOccluder>(entity).is_some()))
        })
    }
}
