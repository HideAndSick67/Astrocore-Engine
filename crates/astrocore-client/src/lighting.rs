//! Свет и поле зрения клиента: карта освещения считается на процессоре с шагом в долю
//! тайла и умножается на нарисованный мир. Образец — освещение и FOV `Clyde` Robust.
//!
//! Каждый источник хранит готовое пятно света с тенями; оно пересчитывается, только когда
//! источник сдвинулся или рядом изменились преграды. Кадр складывает пятна видимых
//! источников и закрывает чёрным всё, что не видно из глаза.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use astrocore_light::{LightMask, OccluderGrid, PointLight, ProjectedLights, collect_occluders};
use astrocore_map::{ContainerManager, InContainer};
use astrocore_map::{Transform as GameTransform, TransformWorldExt, WorldTransform};
use astrocore_net::{ClientNet, Detached};
use bevy::asset::{AssetPath, RenderAssetUsages, embedded_asset, embedded_path};
use bevy::camera::visibility::RenderLayers;
use bevy::image::ImageSampler;
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, BlendComponent, BlendFactor, BlendOperation, BlendState, Extent3d,
    RenderPipelineDescriptor, SpecializedMeshPipelineError, TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;
use bevy::sprite_render::{
    AlphaMode2d, Material2d, Material2dKey, Material2dPipeline, Material2dPlugin,
};
use bevy::window::PrimaryWindow;

use crate::Game;
use crate::apertures::{Composition, LOWER_LAYER};

mod frame;
mod lower;
use crate::unshaded::{UnshadedMaterial, UnshadedTarget};
use crate::view::Eye;
use crate::view::WorldCamera;

/// Точек карты освещения на сторону тайла.
pub const TEXELS_PER_TILE: i32 = 8;

/// Наибольшая дальность источника, которую учитывает поиск источников и преград, тайлы.
const MAX_LIGHT_RADIUS: f32 = 16.0;

/// Сколько пятен света считается за кадр: остальные источники загорятся в следующих
/// кадрах, зато вход в освещённый зал не даёт рывка.
const NEW_LIGHTS_PER_FRAME: usize = 8;

/// Глубина карты освещения: поверх мира, под интерфейсом.
const OVERLAY_DEPTH: f32 = 950.0;

/// Настройки света клиента.
#[derive(Resource, Debug, Clone, Copy)]
pub struct Lighting {
    /// Свет и тени включены; иначе мир рисуется полностью освещённым.
    pub enabled: bool,
    /// Невидимое из глаза закрыто чёрным (`DrawFov` глаза в Robust).
    pub fov: bool,
    /// Свет там, куда не достают источники (`AmbientLightColor` карты).
    pub ambient: astrocore_math::Color,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            enabled: true,
            fov: true,
            ambient: astrocore_math::Color::BLACK,
        }
    }
}

/// Материал карты освещения: её цвет умножается на нарисованный под ней мир.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct LightMaterial {
    #[texture(0)]
    #[sampler(1)]
    texture: Handle<Image>,
}

impl Material2d for LightMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("light.wesl")).with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }

    fn specialize(
        _: &Material2dPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: Material2dKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // Итог = мир × свет; прозрачность мира не меняется.
        let multiply = BlendState {
            color: BlendComponent {
                src_factor: BlendFactor::Dst,
                dst_factor: BlendFactor::Zero,
                operation: BlendOperation::Add,
            },
            alpha: BlendComponent {
                src_factor: BlendFactor::Zero,
                dst_factor: BlendFactor::One,
                operation: BlendOperation::Add,
            },
        };
        if let Some(fragment) = &mut descriptor.fragment {
            for target in fragment.targets.iter_mut().flatten() {
                target.blend = Some(multiply);
            }
        }
        Ok(())
    }
}

/// Пятно света одного источника: доля яркости по точкам карты освещения, с тенями.
struct Kernel {
    key: u64,
    /// Левая нижняя точка пятна на общей сетке карты освещения.
    origin: (i32, i32),
    size: i32,
    values: Vec<u8>,
}

#[derive(Component)]
pub(crate) struct LightOverlay;

/// Состояние расчёта света.
#[derive(Resource, Default)]
pub(crate) struct LightState {
    kernels: HashMap<LampKey, Kernel>,
    /// Загруженные маски: прототип → картинка (`None` — не загрузилась).
    masks: HashMap<String, Option<std::sync::Arc<LightMask>>>,
    /// Ключ и маска поля зрения последнего кадра.
    fov: Option<(u64, Vec<bool>)>,
    overlay: Option<(Entity, Handle<Image>, Handle<LightMaterial>)>,
    /// Прямоугольник сложения светящегося (ADR-0016) и его материал.
    unshaded: Option<(Entity, Handle<UnshadedMaterial>)>,
}

#[derive(Resource, Default)]
pub(crate) struct LowerLightState(LightState);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
enum LampKey {
    Entity(bevy_ecs::entity::Entity),
    Projection(usize),
}

/// Источник света кадра.
struct Lamp {
    id: LampKey,
    light: PointLight,
    position: astrocore_math::Vec2,
    /// Маска и её поворот в мире.
    mask: Option<(std::sync::Arc<LightMask>, astrocore_math::Angle)>,
    /// Прототип маски и поворот: картинка подгружается после сбора источников.
    mask_id: Option<(String, astrocore_math::Angle)>,
}

/// Свет сущности закрыт контейнером: она или кто-то из несущих её лежит в контейнере,
/// который не пропускает свет (`ContainerOccluded`).
fn occluded_by_container(world: &bevy_ecs::world::World, entity: bevy_ecs::entity::Entity) -> bool {
    let mut current = entity;
    // Глубина вложенности ограничена: цикл в данных не зациклит поиск.
    for _ in 0..32 {
        let Some(marker) = world.get::<InContainer>(current) else {
            return false;
        };
        let occludes = world
            .get::<ContainerManager>(marker.owner)
            .and_then(|containers| containers.containers.get(&*marker.id))
            .is_none_or(|container| container.occludes_light);
        if occludes {
            return true;
        }
        current = marker.owner;
    }
    false
}

/// Картинка маски по прототипу `lightMask`: поле `maskPath`.
fn load_mask(
    world: &bevy_ecs::world::World,
    resources: &astrocore_resources::Resources,
    id: &str,
) -> Option<LightMask> {
    let path = world
        .get_resource::<astrocore_prototypes::Prototypes>()?
        .resolved_node("lightMask", id)?
        .get("maskPath")?
        .as_str()?
        .trim_start_matches('/')
        .to_owned();
    let bytes = resources.read(&path).ok()?;
    let image = Image::from_buffer(
        &bytes,
        bevy::image::ImageType::Extension("png"),
        bevy::image::CompressedImageFormats::NONE,
        false,
        ImageSampler::nearest(),
        RenderAssetUsages::default(),
    )
    .ok()?;
    let (width, height) = (image.width(), image.height());
    let data = image.data.as_ref()?;
    let stride = data.len() / (width as usize * height as usize).max(1);
    let values = data.chunks(stride.max(1)).map(|pixel| pixel[0]).collect();
    Some(LightMask {
        width,
        height,
        values,
    })
}

fn hash_of(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// Перевод точки мира в координаты грида глаза; без грида координаты совпадают.
fn to_grid(grid: &Option<WorldTransform>, point: astrocore_math::Vec2) -> astrocore_math::Vec2 {
    grid.as_ref().map_or(point, |grid| grid.to_local(point))
}

fn texel_center(x: i32, y: i32) -> astrocore_math::Vec2 {
    let scale = TEXELS_PER_TILE as f32;
    astrocore_math::Vec2::new((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale)
}

fn compute_kernel(
    key: u64,
    lamp: &Lamp,
    occluders: &OccluderGrid,
    grid: &Option<WorldTransform>,
) -> Kernel {
    let scale = TEXELS_PER_TILE as f32;
    let reach = (lamp.light.radius * scale).ceil() as i32;
    let origin = (
        (lamp.position.x * scale).floor() as i32 - reach,
        (lamp.position.y * scale).floor() as i32 - reach,
    );
    let size = reach * 2 + 1;
    let source = to_grid(grid, lamp.position);
    let mut values = vec![0u8; (size * size) as usize];
    for j in 0..size {
        for i in 0..size {
            let point = texel_center(origin.0 + i, origin.1 + j);
            let mut strength = lamp.light.attenuation(point.distance(lamp.position));
            if let Some((mask, rotation)) = &lamp.mask {
                strength *= mask.sample(point - lamp.position, lamp.light.radius, *rotation);
            }
            if strength <= 0.0 {
                continue;
            }
            if lamp.light.cast_shadows && !occluders.visible(source, to_grid(grid, point)) {
                continue;
            }
            values[(j * size + i) as usize] = (strength * 255.0).round() as u8;
        }
    }
    Kernel {
        key,
        origin,
        size,
        values,
    }
}

/// Собирает карту освещения кадра и ставит её поверх мира.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn update_lighting(
    mut commands: Commands,
    mut game: ResMut<Game>,
    eye: Res<Eye>,
    lighting: Res<Lighting>,
    resources: Res<crate::view::GameResources>,
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    camera: Single<&Transform, (With<WorldCamera>, Without<LightOverlay>)>,
    mut state: ResMut<LightState>,
    mut lower_state: ResMut<LowerLightState>,
    composition: Res<Composition>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<LightMaterial>>,
    mut unshaded_materials: ResMut<Assets<UnshadedMaterial>>,
    unshaded: Option<Res<UnshadedTarget>>,
    mut overlays: Query<(&mut Transform, &mut Visibility), With<LightOverlay>>,
) {
    let world = &mut game.0;
    let player = world
        .get_resource::<ClientNet>()
        .and_then(|net| net.attached);
    let (true, Some(map), Some(player)) = (lighting.enabled, eye.map, player) else {
        for (_, mut visibility) in &mut overlays {
            *visibility = Visibility::Hidden;
        }
        return;
    };

    // Прямоугольник карты освещения: окно камеры с запасом в тайл, по общей сетке точек.
    let scale = TEXELS_PER_TILE as f32;
    let aspect = window
        .filter(|window| window.height() > 0.0)
        .map_or(16.0 / 9.0, |window| window.width() / window.height());
    // С зумом и поворотом камеры видно больше: прямоугольник вмещает повёрнутое окно.
    let half = eye.view_half_extents(aspect) + Vec2::ONE;
    let center = camera.translation.truncate();
    let min = ((center - half) * scale).floor().as_ivec2();
    let size = ((half * 2.0) * scale).ceil().as_ivec2() + IVec2::ONE;
    let viewport = frame::Viewport { center, half, min, size, scale };
    let grid_entity = if eye.render_level == eye.level {
        world.get::<GameTransform>(player).and_then(|t| t.grid())
    } else {
        lower::grid(world, map, eye.render_level, center)
    };
    let fov_origin = (lighting.fov
        && world.get::<astrocore_net::Eye>(player).is_none_or(|eye| eye.draw_fov))
    .then_some(astrocore_math::Vec2::new(
        eye.position.x + eye.view_offset.x,
        eye.position.y + eye.view_offset.y,
    ));
    let image = frame::image(
        world, map, eye.render_level, grid_entity, &viewport, &lighting, &resources.0,
        &mut state, fov_origin,
    );

    let target = Transform::from_xyz(
        (min.x as f32 + size.x as f32 / 2.0) / scale,
        (min.y as f32 + size.y as f32 / 2.0) / scale,
        OVERLAY_DEPTH,
    )
    .with_scale(Vec3::new(size.x as f32 / scale, size.y as f32 / scale, 1.0));
    let light_image = draw_overlay(
        &mut commands, &mut state, image, target, 0, &mut images, &mut meshes,
        &mut materials, &mut overlays,
    );

    if let Some(lower) = composition.lower_level() {
        let lower_grid = lower::grid(world, map, lower, center);
        let lower_image = frame::image(
            world, map, lower, lower_grid, &viewport, &lighting, &resources.0,
            &mut lower_state.0, None,
        );
        draw_overlay(
            &mut commands, &mut lower_state.0, lower_image, target, LOWER_LAYER,
            &mut images, &mut meshes, &mut materials, &mut overlays,
        );
    } else if let Some((overlay, _, _)) = &lower_state.0.overlay
        && let Ok((_, mut visibility)) = overlays.get_mut(*overlay)
    {
        *visibility = Visibility::Hidden;
    }

    // Светящееся поверх света (ADR-0016).
    let Some(unshaded) = unshaded else {
        return;
    };
    let screen = Vec4::new(unshaded.size.x as f32, unshaded.size.y as f32, 0.0, 0.0);
    let above = target.with_translation(target.translation.with_z(OVERLAY_DEPTH + 1.0));
    match &state.unshaded {
        Some((overlay, material)) => {
            if let Some(mut material) = unshaded_materials.get_mut(material) {
                material.screen = screen;
                material.mask = unshaded.image.clone();
            }
            if let Ok((mut transform, mut visibility)) = overlays.get_mut(*overlay) {
                *transform = above;
                *visibility = Visibility::Inherited;
            }
        }
        None => {
            let material = unshaded_materials.add(UnshadedMaterial {
                light: light_image,
                mask: unshaded.image.clone(),
                screen,
            });
            let overlay = commands
                .spawn((
                    Mesh2d(meshes.add(Rectangle::new(1.0, 1.0))),
                    MeshMaterial2d(material.clone()),
                    above,
                    LightOverlay,
                ))
                .id();
            state.unshaded = Some((overlay, material));
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn draw_overlay(
    commands: &mut Commands,
    state: &mut LightState,
    image: Image,
    target: Transform,
    layer: usize,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<LightMaterial>,
    overlays: &mut Query<(&mut Transform, &mut Visibility), With<LightOverlay>>,
) -> Handle<Image> {
    match &state.overlay {
        Some((overlay, image_handle, material)) => {
            let _ = images.insert(image_handle, image);
            // Материал помечается изменённым, чтобы отрисовка взяла новую картинку.
            materials.get_mut(material);
            if let Ok((mut transform, mut visibility)) = overlays.get_mut(*overlay) {
                *transform = target;
                *visibility = Visibility::Inherited;
            }
            image_handle.clone()
        }
        None => {
            let image_handle = images.add(image);
            let material = materials.add(LightMaterial {
                texture: image_handle.clone(),
            });
            let overlay = commands
                .spawn((
                    Mesh2d(meshes.add(Rectangle::new(1.0, 1.0))),
                    MeshMaterial2d(material.clone()),
                    target,
                    LightOverlay,
                    RenderLayers::layer(layer),
                ))
                .id();
            state.overlay = Some((overlay, image_handle.clone(), material));
            image_handle
        }
    }
}

/// Подключает свет к приложению клиента.
pub(crate) fn build(app: &mut App) {
    embedded_asset!(app, "light.wesl");
    app.add_plugins(Material2dPlugin::<LightMaterial>::default())
        .init_resource::<Lighting>()
        .init_resource::<LightState>()
        .init_resource::<LowerLightState>();
}
