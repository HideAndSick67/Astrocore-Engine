//! Сетевой признак управления из серверной привязки. Передаётся только водителю.
//! Цель не передаётся ни в кадре ввода, ни отдельной ссылкой: клиент уже знает родителя.

use astrocore_map::TransformWorldExt;
use astrocore_net::{NetComponent, NetError, NetRegistryWorldExt, WriteContext};
use astrocore_physics::Physics;
use bevy_ecs::{component::Component, entity::Entity, world::World};

use crate::InputMover;

#[derive(Component, Debug, Clone, Copy, Default)]
struct Driving(bool);

impl NetComponent for Driving {
    const NAME: &'static str = "MovementDrivingInput";

    fn write(&self, _: &World, entity: Entity, ctx: &WriteContext, out: &mut Vec<u8>) {
        out.push(u8::from(self.0 && ctx.attached == Some(entity)));
    }

    fn apply(world: &mut World, entity: Entity, bytes: &[u8]) -> Result<(), NetError> {
        let driving = match bytes {
            [0] => false,
            [1] => true,
            _ => return Err(NetError::Decode("неверное состояние ввода водителя".into())),
        };
        set(world, entity, driving);
        Ok(())
    }
}

pub(crate) fn register(world: &mut World) {
    world.register_net_component::<Driving>();
}

pub(crate) fn set(world: &mut World, entity: Entity, active: bool) {
    if let Some(mut driving) = world.get_mut::<Driving>(entity) {
        if driving.0 != active {
            driving.0 = active;
        }
    } else if active
        && let Ok(mut target) = world.get_entity_mut(entity)
    {
        target.insert(Driving(true));
    }
}

pub(crate) fn is_driving(world: &World, entity: Entity) -> bool {
    world.get::<Driving>(entity).is_some_and(|state| state.0)
}

pub(crate) fn target(world: &World, driver: Entity) -> Option<Entity> {
    let entity = if is_driving(world, driver) {
        world.parent(driver)?
    } else {
        driver
    };
    (world.get::<InputMover>(entity).is_some() && world.get::<Physics>(entity).is_some())
        .then_some(entity)
}
