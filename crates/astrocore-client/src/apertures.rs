//! Композиция одной нижней палубы через клеточную маску (ADR-0029).
//! Существующий рендер рисует нижний этаж в отдельную текстуру, которую
//! камера игрока читает только на прямоугольниках открытых верхних клеток.

use std::collections::{HashMap, HashSet};

use astrocore_map::ApertureView;
use bevy::asset::{AssetPath, embedded_asset, embedded_path};
use bevy::camera::{ClearColorConfig, RenderTarget, visibility::RenderLayers};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, TextureFormat};
use bevy::shader::ShaderRef;
use bevy::sprite_render::{AlphaMode2d, Material2d, Material2dPlugin};
use bevy::window::PrimaryWindow;

use crate::{
    Game,
    view::{Eye, TILE_DEPTH, WorldCamera, world_projection},
};

/// Слой презентации нижней палубы. Камера проёмов композитит его в основной вид.
pub const LOWER_LAYER: usize = 2;
pub(crate) const PORTAL_LAYER: usize = 3;

#[derive(Component)]
struct LowerCamera;

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct PortalMaterial {
    #[texture(0)]
    #[sampler(1)]
    below: Handle<Image>,
    #[uniform(2)]
    screen: Vec4,
}

impl Material2d for PortalMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("aperture.wesl")).with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

/// Состояние прохода нижней палубы. Игровые визуальные системы могут добавить в него
/// свои эффекты с [`LOWER_LAYER`], не рисуя их поверх закрытых клеток.
#[derive(Resource)]
pub struct Composition {
    image: Handle<Image>,
    material: Handle<PortalMaterial>,
    cell: Handle<Mesh>,
    size: UVec2,
    openings: HashMap<IVec2, Entity>,
    lower_level: Option<i16>,
}

impl Composition {
    /// Этаж отрисовки, если в текущем кадре есть хотя бы один видимый проём.
    pub fn lower_level(&self) -> Option<i16> {
        self.lower_level
    }
}

fn image(size: UVec2) -> Image {
    Image::new_target_texture(size.x, size.y, TextureFormat::Rgba8UnormSrgb, None)
}

fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<PortalMaterial>>,
) {
    let size = UVec2::ONE;
    let image = images.add(image(size));
    let cell = meshes.add(Rectangle::new(1.0, 1.0));
    let material = materials.add(PortalMaterial {
        below: image.clone(),
        screen: Vec4::ONE,
    });
    commands.spawn((
        LowerCamera,
        Camera2d,
        Camera {
            is_active: false,
            order: -2,
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
        RenderTarget::Image(image.clone().into()),
        world_projection(),
        RenderLayers::layer(LOWER_LAYER),
    ));
    commands.insert_resource(Composition {
        image,
        material,
        cell,
        size,
        openings: HashMap::new(),
        lower_level: None,
    });
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn compose(
    mut commands: Commands,
    game: Res<Game>,
    eye: Res<Eye>,
    world_camera: Single<(&Transform, &Projection), (With<WorldCamera>, Without<LowerCamera>)>,
    mut below: Single<(&mut Camera, &mut Transform, &mut Projection), With<LowerCamera>>,
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    mut composition: ResMut<Composition>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<PortalMaterial>>,
) {
    let (main_transform, main_projection) = *world_camera;
    let (camera, transform, projection) = &mut *below;
    let mut visible = HashSet::new();
    composition.lower_level = None;
    let world = &game.0;
    if let Some(window) = window
        && let Some(aperture) = eye.map.and_then(|map| ApertureView::new(world, map, eye.render_level))
    {
        let size = window.physical_size().max(UVec2::ONE);
        if size != composition.size {
            let _ = images.insert(&composition.image, image(size));
            composition.size = size;
        }
        let tint = if eye.level == eye.render_level { 0.65 } else { 1.0 };
        let screen = size.as_vec2().extend(tint).extend(0.0);
        if materials
            .get(&composition.material)
            .is_some_and(|material| material.screen != screen)
            && let Some(material) = materials.get_mut(&composition.material)
        {
            material.screen = screen;
        }
        **transform = *main_transform;
        **projection = main_projection.clone();
        let center = main_transform.translation.truncate();
        let half = eye.view_half_extents(size.x as f32 / size.y as f32).min(Vec2::splat(64.0));
        let min = (center - half).floor().as_ivec2();
        let max = (center + half).floor().as_ivec2();
        for x in min.x..=max.x {
            for y in min.y..=max.y {
                let cell = IVec2::new(x, y);
                let middle = cell.as_vec2() + Vec2::splat(0.5);
                if aperture.contains(world, middle) {
                    visible.insert(cell);
                }
            }
        }
        if !visible.is_empty() {
            composition.lower_level = Some(aperture.lower);
        }
    }
    camera.is_active = !visible.is_empty();
    for cell in &visible {
        if composition.openings.contains_key(cell) {
            continue;
        }
        let at = cell.as_vec2() + Vec2::splat(0.5);
        let entity = commands.spawn((
            Mesh2d(composition.cell.clone()),
            MeshMaterial2d(composition.material.clone()),
            Transform::from_xyz(at.x, at.y, TILE_DEPTH - 1.0),
            RenderLayers::layer(PORTAL_LAYER),
        )).id();
        composition.openings.insert(*cell, entity);
    }
    composition.openings.retain(|cell, entity| {
        let keep = visible.contains(cell);
        if !keep {
            commands.entity(*entity).despawn();
        }
        keep
    });
}

pub(crate) fn build(app: &mut App) {
    embedded_asset!(app, "aperture.wesl");
    app.add_plugins(Material2dPlugin::<PortalMaterial>::default())
        .add_systems(Startup, spawn)
        .add_systems(
            Update,
            compose.after(crate::view::apply_eye).before(crate::lighting::update_lighting),
        );
}
