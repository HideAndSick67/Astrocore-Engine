//! Расчёт рисунка света для камеры одного этажа. ADR-0030; затенение нижнего этажа
//! опирается на Content.Client/_KD/ZLevels/Lighting (KingdomDream @ bb84097c31a1bab3c6d1712fb9aab865ca1e56c4).
//! Нет пока: независимого незатеняемого слоя нижних спрайтов и нескольких нижних гридов в одном проходе.

use super::*;

pub(super) struct Viewport {
    pub(super) center: Vec2,
    pub(super) half: Vec2,
    pub(super) min: IVec2,
    pub(super) size: IVec2,
    pub(super) scale: f32,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn image(
    world: &mut bevy_ecs::world::World,
    map: bevy_ecs::entity::Entity,
    level: i16,
    grid_entity: Option<bevy_ecs::entity::Entity>,
    viewport: &Viewport,
    lighting: &Lighting,
    resources: &astrocore_resources::Resources,
    state: &mut LightState,
    fov_origin: Option<astrocore_math::Vec2>,
) -> Image {
    let (center, half, min, size, scale) =
        (viewport.center, viewport.half, viewport.min, viewport.size, viewport.scale);
    let (width, height) = (size.x as usize, size.y as usize);
    // Преграды грида, на котором стоит игрок.
    let grid = grid_entity.and_then(|grid| world.world_transform(grid));
    let occluders = match grid_entity {
        Some(grid_entity) => {
            let reach = half + Vec2::splat(MAX_LIGHT_RADIUS);
            let corners = [
                Vec2::new(-reach.x, -reach.y),
                Vec2::new(reach.x, -reach.y),
                Vec2::new(-reach.x, reach.y),
                Vec2::new(reach.x, reach.y),
            ]
            .map(|corner| {
                let point = center + corner;
                to_grid(&grid, astrocore_math::Vec2::new(point.x, point.y))
            });
            let low = corners.iter().fold(corners[0], |a, b| a.min(*b)).floor();
            let high = corners.iter().fold(corners[0], |a, b| a.max(*b)).ceil();
            collect_occluders(
                world,
                grid_entity,
                grid.map_or(level, |pose| level.saturating_sub(pose.level)),
                (low.x as i32, low.y as i32),
                ((high.x - low.x) as i32 + 1, (high.y - low.y) as i32 + 1),
            )
        }
        None => OccluderGrid::new(0, 0, 0, 0),
    };
    let grid_key = grid.map(|g| {
        (
            g.position.x.to_bits(),
            g.position.y.to_bits(),
            g.rotation.0.to_bits(),
        )
    });

    // Источники света рядом с окном.
    let mut lamps: Vec<Lamp> = Vec::new();
    let mut sources = world.query_filtered::<(
        bevy_ecs::entity::Entity,
        &PointLight,
        &GameTransform,
    ), Without<Detached>>();
    for (entity, light, transform) in sources.iter(world) {
        if !light.enabled
            || light.radius <= 0.0
            || light.energy <= 0.0
            || transform.map() != Some(map)
        {
            continue;
        }
        let Some(placement) = world.world_transform(entity) else {
            continue;
        };
        let position = placement.to_world(light.offset);
        let radius = light.radius.min(MAX_LIGHT_RADIUS);
        let away = (Vec2::new(position.x, position.y) - center).abs();
        if placement.level != level || away.x > half.x + radius || away.y > half.y + radius {
            continue;
        }
        if occluded_by_container(world, entity) {
            continue;
        }
        let mask = light
            .light_mask
            .clone()
            .map(|id| (id, light.mask_world_rotation(placement.rotation)));
        lamps.push(Lamp {
            mask: None,
            mask_id: mask,
            id: LampKey::Entity(entity),
            light: PointLight {
                radius,
                ..light.clone()
            },
            position,
        });
    }

    // Это уже спроецированные точки: исходная сущность соседнего
    // этажа не обязана быть в PVS клиента.
    if let Some(projected) = world.get::<ProjectedLights>(map) {
        let mut near: Vec<_> = projected.lights.iter().copied().filter(|sample| {
            let away = (sample.position - center).abs();
            sample.z == level
                && sample.radius.is_finite()
                && sample.energy.is_finite()
                && sample.radius > 0.0
                && sample.energy > 0.0
                && away.x <= half.x + sample.radius
                && away.y <= half.y + sample.radius
        }).collect();
        crate::projected_lights::limit(&mut near, 6);
        for (index, sample) in near.into_iter().enumerate() {
            lamps.push(Lamp {
                id: LampKey::Projection(index),
                light: PointLight {
                    color: sample.color,
                    radius: sample.radius.min(MAX_LIGHT_RADIUS),
                    energy: sample.energy,
                    softness: sample.softness,
                    cast_shadows: false,
                    ..Default::default()
                },
                position: sample.position,
                mask: None,
                mask_id: None,
            });
        }
    }

    // Маски подгружаются один раз на прототип.
    for lamp in &mut lamps {
        let Some((id, rotation)) = lamp.mask_id.clone() else {
            continue;
        };
        let loaded = state
            .masks
            .entry(id.clone())
            .or_insert_with(|| load_mask(world, resources, &id).map(std::sync::Arc::new))
            .clone();
        lamp.mask = loaded.map(|mask| (mask, rotation));
    }

    // Пятна света: готовые берутся из памяти, изменившиеся пересчитываются.
    let mut budget = NEW_LIGHTS_PER_FRAME;
    state
        .kernels
        .retain(|entity, _| lamps.iter().any(|lamp| lamp.id == *entity));
    for lamp in &lamps {
        let local = to_grid(&grid, lamp.position);
        let key = hash_of((
            // Сдвиг источника заметен с половины точки карты освещения.
            (lamp.position.x * scale * 2.0).round() as i32,
            (lamp.position.y * scale * 2.0).round() as i32,
            lamp.light.radius.to_bits(),
            lamp.light.falloff.to_bits(),
            lamp.light.curve_factor.to_bits(),
            lamp.light.cast_shadows,
            lamp.mask_id
                .as_ref()
                .map(|(id, rotation)| (id.clone(), (rotation.0 * 64.0).round() as i32)),
            grid_key,
            lamp.light.cast_shadows.then(|| {
                occluders.window(
                    local.x.floor() as i32,
                    local.y.floor() as i32,
                    lamp.light.radius.ceil() as i32,
                )
            }),
        ));
        if state
            .kernels
            .get(&lamp.id)
            .is_some_and(|kernel| kernel.key == key)
        {
            continue;
        }
        if budget == 0 {
            // Устаревшее пятно лучше убрать, чем показывать свет сквозь новую стену.
            state.kernels.remove(&lamp.id);
            continue;
        }
        budget -= 1;
        state
            .kernels
            .insert(lamp.id, compute_kernel(key, lamp, &occluders, &grid));
    }

    // Сумма света по точкам.
    let ambient = world.get::<astrocore_light::MapAmbientColors>(map)
        .and_then(|colors| colors.floors.get(&level).copied())
        .unwrap_or(lighting.ambient);
    let ambient =
        bevy::color::Color::srgb(ambient.r, ambient.g, ambient.b)
            .to_linear();
    let mut buffer = vec![[ambient.red, ambient.green, ambient.blue]; width * height];
    for lamp in &lamps {
        let Some(kernel) = state.kernels.get(&lamp.id) else {
            continue;
        };
        let color =
            bevy::color::Color::srgb(lamp.light.color.r, lamp.light.color.g, lamp.light.color.b)
                .to_linear();
        let tint = [color.red, color.green, color.blue].map(|c| c * lamp.light.energy / 255.0);
        let x_range =
            kernel.origin.0.max(min.x)..(kernel.origin.0 + kernel.size).min(min.x + size.x);
        let y_range =
            kernel.origin.1.max(min.y)..(kernel.origin.1 + kernel.size).min(min.y + size.y);
        for y in y_range {
            let kernel_row = ((y - kernel.origin.1) * kernel.size - kernel.origin.0) as isize;
            let buffer_row = ((y - min.y) * size.x - min.x) as isize;
            for x in x_range.clone() {
                let value = kernel.values[(kernel_row + x as isize) as usize];
                if value != 0 {
                    let texel = &mut buffer[(buffer_row + x as isize) as usize];
                    let value = f32::from(value);
                    texel[0] += tint[0] * value;
                    texel[1] += tint[1] * value;
                    texel[2] += tint[2] * value;
                }
            }
        }
    }

    // Поле зрения: пересчитывается, когда глаз перешёл на другую точку или изменились
    // преграды.
    // Глаз сущности игрока может видеть без поля зрения (призрак).
    let mut hidden: Option<&Vec<bool>> = None;
    if let Some(fov_origin) = fov_origin {
        let key = hash_of((
            (fov_origin.x * scale).floor() as i32,
            (fov_origin.y * scale).floor() as i32,
            min,
            size,
            grid_key,
            &occluders,
        ));
        if state.fov.as_ref().is_none_or(|(old, _)| *old != key) {
            let from = to_grid(&grid, fov_origin);
            let mut mask = Vec::with_capacity(width * height);
            for y in 0..size.y {
                for x in 0..size.x {
                    let point = texel_center(min.x + x, min.y + y);
                    mask.push(occluders.visible(from, to_grid(&grid, point)));
                }
            }
            state.fov = Some((key, mask));
        }
        if let Some((_, mask)) = &state.fov {
            for (texel, visible) in buffer.iter_mut().zip(mask) {
                if !visible {
                    *texel = [0.0; 3];
                }
            }
            hidden = Some(mask);
        }
    }

    // Картинка: строка 0 — верх.
    let mut data = vec![255u8; width * height * 4];
    for y in 0..height {
        let row = (height - 1 - y) * width * 4;
        for x in 0..width {
            let texel = buffer[y * width + x];
            for channel in 0..3 {
                data[row + x * 4 + channel] =
                    (texel[channel].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            // Прозрачность — видимость из глаза: её читает сложение светящегося.
            if hidden.is_some_and(|mask| !mask[y * width + x]) {
                data[row + x * 4 + 3] = 0;
            }
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: width as u32,
            height: height as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::linear();

    image
}
