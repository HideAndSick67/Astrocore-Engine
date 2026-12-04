//! Фоновый свет, заданный игрой для отдельных этажей.
//!
//! Идея соответствует MapLight из Robust @ 1afd692, но локальный этаж хранится в ключе
//! одной карты. Цикл времени и правила крыши остаются в игре.

use std::collections::BTreeMap;

use astrocore_math::Color;
use bevy_ecs::component::Component;
use serde::{Deserialize, Serialize};

/// Серверное фоновое освещение на сущности карты. Отсутствующие этажи
/// используют обычный фон клиента. PVS всегда включает карту наблюдателя.
#[derive(Component, Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MapAmbientColors {
    pub floors: BTreeMap<i16, Color>,
}
