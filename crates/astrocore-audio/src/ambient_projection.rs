//! Постоянные звуки, виртуальные источники которых игра размещает в проёмах.
//! В сеть уходит позиция выхода звука, но не сущность на другом этаже.

use astrocore_math::Vec2;
use bevy_ecs::component::Component;
use serde::{Deserialize, Serialize};

use crate::AmbientSound;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectedAmbient {
    pub key: u64,
    pub position: Vec2,
    pub z: i16,
    pub ambient: AmbientSound,
}

#[derive(Component, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProjectedAmbients {
    pub sources: Vec<ProjectedAmbient>,
}
