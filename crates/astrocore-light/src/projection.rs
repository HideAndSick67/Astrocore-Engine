//! Сетевой контракт виртуального света (ADR-0029): игра публикует готовые
//! пятна света на карте, без ссылок на сущность-источник за перекрытием.

use astrocore_math::{Color, Vec2};
use bevy_ecs::component::Component;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectedLight {
    pub z: i16,
    pub position: Vec2,
    pub color: Color,
    pub radius: f32,
    pub energy: f32,
    pub softness: f32,
}

#[derive(Component, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProjectedLights {
    pub lights: Vec<ProjectedLight>,
}
