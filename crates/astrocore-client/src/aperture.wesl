import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var lower_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var lower_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> screen: vec4<f32>;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let below = textureSample(lower_texture, lower_sampler, in.position.xy / screen.xy);
    // Камера нижнего этажа смешивает на прозрачном фоне. Восстанавливаем
    // исходную альфу для нормального смешивания материала камеры мира.
    let rgb = below.rgb * screen.z / max(0.0001, below.a);
    return vec4<f32>(rgb, below.a);
}
