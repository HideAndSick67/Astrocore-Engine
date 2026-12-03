//! Проекция позиционного звука. Движок рассылает звук, но игру не заставляет
//! открывать какие-либо межэтажные маршруты (ADR-0029).

use astrocore_ecs::EventWorldExt;
use astrocore_map::MapCoordinates;
use astrocore_net::{NetEventWorldExt, NetTarget};
use bevy_ecs::{entity::Entity, world::World};
use std::collections::HashSet;

use super::{PlaySound, SoundSource, listeners};

/// Игровые системы могут добавить виртуальные точки выхода одного звука.
/// Глобальные звуки этот запрос не поднимают.
pub struct SoundProjections {
    pub origin: MapCoordinates,
    pub range: f32,
    pub routes: Vec<MapCoordinates>,
}

pub(super) fn send(world: &mut World, origin: MapCoordinates, except: Option<Entity>, event: &PlaySound) {
    let range = event.params.max_distance;
    if !range.is_finite() || range <= 0.0 {
        return;
    }
    let mut request = SoundProjections { origin, range, routes: Vec::new() };
    world.raise_broadcast(&mut request);
    let mut heard = HashSet::new();
    for at in request.routes {
        if at.map != origin.map || at.z == origin.z || !at.position.is_finite() {
            continue;
        }
        let mut projected = event.clone();
        projected.source = SoundSource::Position { position: at.position, z: at.z };
        for session in listeners(world, at, range, except) {
            if heard.insert(session) {
                world.send_net_event(NetTarget::Session(session), &projected);
            }
        }
    }
}
