//! Сокращение списка спроецированных ламп перед рендером, без координат
//! их исходных сущностей. Образец: KDZLevelProjectedLightingSystem.cs,
//! KingdomDream @ bb84097c31a1bab3c6d1712fb9aab865ca1e56c4.

use astrocore_light::ProjectedLight;
use astrocore_math::{Color, Vec2};

pub(crate) fn limit(lights: &mut Vec<ProjectedLight>, capacity: usize) {
    lights.sort_by(|a, b| b.energy.total_cmp(&a.energy));
    if capacity == 0 {
        lights.clear();
        return;
    }
    if lights.len() <= capacity {
        return;
    }
    let mut merged = lights[capacity - 1];
    let mut total = 0.0;
    let mut position = Vec2::ZERO;
    let mut rgba = [0.0; 4];
    let mut softness = 0.0;
    for light in lights.drain(capacity - 1..) {
        let weight = light.energy.max(0.001);
        total += weight;
        position += light.position * weight;
        softness += light.softness * weight;
        for (out, color) in rgba.iter_mut().zip([light.color.r, light.color.g, light.color.b, light.color.a]) {
            *out += color * weight;
        }
        merged.energy = merged.energy.max(light.energy);
        merged.radius = merged.radius.max(light.radius);
    }
    merged.position = position / total;
    merged.softness = softness / total;
    let [r, g, b, a] = rgba.map(|value| value / total);
    merged.color = Color::rgba(r, g, b, a);
    lights.push(merged);
}
