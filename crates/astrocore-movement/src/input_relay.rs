//! Серверный ввод водителя для транспорта. Кадр сети по-прежнему несёт только клавиши:
//! транспорт выбирает игра, а не клиент. Одна пара водитель–транспорт, без цепочек.
//! Предсказание получает от сервера только признак привязки водительского ввода.

use std::collections::HashMap;

use astrocore_ecs::{EntityDeleted, EventWorldExt};
use astrocore_map::{EntParentChanged, Transform, TransformWorldExt};
use astrocore_net::{Actor, PlayerAttached, PlayerDetached};
use bevy_ecs::{entity::Entity, resource::Resource, world::World};

use crate::{InputMover, MoveButtons};

#[derive(Default, Resource)]
struct Relays {
    targets: HashMap<Entity, Entity>,
    drivers: HashMap<Entity, Entity>,
}

/// Игровая система связывает пристёгнутого водителя с его транспортом.
/// Нельзя перехватить чужой транспорт или перенаправить ввод по цепочке.
pub fn bind_input_relay(world: &mut World, driver: Entity, vehicle: Entity) -> bool {
    if !valid(world, driver, vehicle) {
        return false;
    }
    let Some(mut relays) = world.get_resource_mut::<Relays>() else {
        return false;
    };
    if relays.targets.get(&driver) == Some(&vehicle) {
        return true;
    }
    if relays.targets.contains_key(&driver)
        || relays.drivers.contains_key(&driver)
        || relays.targets.contains_key(&vehicle)
        || relays.drivers.contains_key(&vehicle)
    {
        return false;
    }
    relays.targets.insert(driver, vehicle);
    relays.drivers.insert(vehicle, driver);
    crate::prediction_target::set(world, driver, true);
    neutral(world, driver);
    neutral(world, vehicle);
    true
}

/// Отвязать управление. Чужая пара не затрагивается.
pub fn unbind_input_relay(world: &mut World, driver: Entity, vehicle: Entity) -> bool {
    let Some(mut relays) = world.get_resource_mut::<Relays>() else {
        return false;
    };
    if relays.targets.get(&driver) != Some(&vehicle) {
        return false;
    }
    relays.targets.remove(&driver);
    relays.drivers.remove(&vehicle);
    crate::prediction_target::set(world, driver, false);
    neutral(world, driver);
    neutral(world, vehicle);
    true
}

fn neutral(world: &mut World, entity: Entity) {
    if let Some(mut mover) = world.get_mut::<InputMover>(entity)
        && mover.held != MoveButtons::NONE
    {
        mover.held = MoveButtons::NONE;
    }
}

fn valid(world: &World, driver: Entity, vehicle: Entity) -> bool {
    driver != vehicle
        && world.parent(driver) == Some(vehicle)
        && world.get::<InputMover>(vehicle).is_some()
        && world.get::<Actor>(vehicle).is_none()
}

fn target(world: &World, driver: Entity) -> Option<Entity> {
    world.get_resource::<Relays>()?.targets.get(&driver).copied()
}

fn driver(world: &World, vehicle: Entity) -> Option<Entity> {
    world.get_resource::<Relays>()?.drivers.get(&vehicle).copied()
}

/// Исходная сущность приходит только из сессии, а не из пакета.
pub(crate) fn resolve_input_target(world: &mut World, source: Entity) -> Option<Entity> {
    let Some(vehicle) = target(world, source) else {
        return Some(source);
    };
    if valid(world, source, vehicle) {
        return Some(vehicle);
    }
    unbind_input_relay(world, source, vehicle);
    None
}

pub(crate) fn install(world: &mut World) {
    world.init_resource::<Relays>();
    world.subscribe::<Transform, EntParentChanged>(|world, entity, _| {
        if let Some(vehicle) = target(world, entity)
            && !valid(world, entity, vehicle)
        {
            unbind_input_relay(world, entity, vehicle);
        }
    });
    world.subscribe_broadcast::<EntityDeleted>(|world, event| {
        if let Some(vehicle) = target(world, event.entity) {
            unbind_input_relay(world, event.entity, vehicle);
        } else if let Some(controller) = driver(world, event.entity) {
            unbind_input_relay(world, controller, event.entity);
        }
    });
    world.subscribe_broadcast::<PlayerDetached>(|world, event| {
        if let Some(vehicle) = target(world, event.entity) {
            // Водитель ещё пристёгнут и может снова подключиться, но старый ввод не действует.
            neutral(world, vehicle);
        }
    });
    world.subscribe_broadcast::<PlayerAttached>(|world, event| {
        if let Some(controller) = driver(world, event.entity) {
            unbind_input_relay(world, controller, event.entity);
        }
    });
}
