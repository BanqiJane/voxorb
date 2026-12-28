#![allow(dead_code)]

//! Custom Bevy 0.15 WGSL materials for realistic orbital planets & volumetric atmospheric scattering:
//! - `PlanetSurfaceMaterial`: planetary surface shader
//!   (terrain atlas and polar caps + 3D micro-detail + cloud shadows + Fresnel rim + real-time eclipse cones)
//! - `AtmosphereMaterial`: volumetric atmosphere mesh shader
//!   (ray-sphere optical-depth Rayleigh scattering and volumetric clouds)
//! - `build_z_pole_sphere`: Z-pole UV sphere aligning 1:1 with `body_orientation` and `surface_coordinates`.

use crate::clouds::CloudField;
use bevy::asset::load_internal_asset;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::render::render_asset::RenderAssetUsages;
use bevy::render::render_resource::{
    AsBindGroup, CompareFunction, RenderPipelineDescriptor, ShaderRef, ShaderType,
    SpecializedMeshPipelineError,
};

pub const PLANET_SURFACE_SHADER_HANDLE: Handle<Shader> =
    Handle::weak_from_u128(0xa3f7_2d11_84c3_4e21_9b6a_1f90_c7b4_1201);
pub const ATMOSPHERE_SHADER_HANDLE: Handle<Shader> =
    Handle::weak_from_u128(0xb8c4_1e22_91d4_4f32_8c7b_2e01_d8c5_2302);

pub struct SpaceShadersPlugin;

impl Plugin for SpaceShadersPlugin {
    fn build(&self, app: &mut App) {
        load_internal_asset!(
            app,
            PLANET_SURFACE_SHADER_HANDLE,
            "shaders/planet_surface.wgsl",
            Shader::from_wgsl
        );
        load_internal_asset!(
            app,
            ATMOSPHERE_SHADER_HANDLE,
            "shaders/atmosphere.wgsl",
            Shader::from_wgsl
        );
        app.add_plugins((
            MaterialPlugin::<PlanetSurfaceMaterial>::default(),
            MaterialPlugin::<AtmosphereMaterial>::default(),
        ));
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, ShaderType, Debug)]
pub struct PlanetUniforms {
    pub air_color_strength: Vec4,
    pub sunlight_radius: Vec4,
    pub eye_dir_seed: Vec4,
    pub sun_color_radius: Vec4,
    pub eclipse_tint_sun_ang: Vec4,
    pub flags: Vec4,
    pub detail: Vec4,
    pub detail_grid: Vec4,
    pub occluders: [Vec4; 5],
    pub clouds: CloudField,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct PlanetSurfaceMaterial {
    #[uniform(0)]
    pub uniforms: PlanetUniforms,
    #[texture(1)]
    #[sampler(2)]
    pub surface_map: Handle<Image>,
    #[texture(3)]
    pub detail_map: Handle<Image>,
    #[texture(4)]
    pub polar_map: Handle<Image>,
    #[texture(5, dimension = "3d")]
    #[sampler(6)]
    pub noise: Handle<Image>,
}

impl Material for PlanetSurfaceMaterial {
    fn vertex_shader() -> ShaderRef {
        PLANET_SURFACE_SHADER_HANDLE.into()
    }

    fn fragment_shader() -> ShaderRef {
        PLANET_SURFACE_SHADER_HANDLE.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Opaque
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, ShaderType, Debug)]
pub struct AtmosphereUniforms {
    pub air_color_density: Vec4,
    pub sunlight_visibility: Vec4,
    pub radii_scale_inside: Vec4,
    pub planet_center_scale: Vec4,
    pub clouds: CloudField,
}

#[derive(Eq, PartialEq, Hash, Clone)]
pub struct AtmosphereKey {
    pub inside: bool,
}

impl From<&AtmosphereMaterial> for AtmosphereKey {
    fn from(mat: &AtmosphereMaterial) -> Self {
        Self { inside: mat.inside }
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
#[bind_group_data(AtmosphereKey)]
pub struct AtmosphereMaterial {
    #[uniform(0)]
    pub uniforms: AtmosphereUniforms,
    #[texture(1, dimension = "3d")]
    #[sampler(2)]
    pub noise: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub cloud_view: Handle<Image>,
    pub inside: bool,
}

impl Material for AtmosphereMaterial {
    fn vertex_shader() -> ShaderRef {
        ATMOSPHERE_SHADER_HANDLE.into()
    }

    fn fragment_shader() -> ShaderRef {
        ATMOSPHERE_SHADER_HANDLE.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn specialize(
        _pipeline: &MaterialPipeline<Self>,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        if let Some(ds) = descriptor.depth_stencil.as_mut() {
            ds.depth_write_enabled = false;
            if key.bind_group_data.inside {
                ds.depth_compare = CompareFunction::Always;
            }
        }
        Ok(())
    }
}

/// Builds a unit sphere whose poles lie on local `±Z` and whose equirectangular UVs align 1:1
/// with `surface_frame(x, z, size)` and `build_orbital_surface_map` (`lon = (u - 0.5) * TAU`, `lat = (v - 0.5) * PI`).
/// That ensures `body_orientation` spins every planet and moon smoothly around its true tilted polar axis,
/// and orbital continents match voxel ground coordinates underneath.
pub fn build_z_pole_sphere(lon_segments: usize, lat_segments: usize) -> Mesh {
    let cols = lon_segments.max(8);
    let rows = lat_segments.max(6);
    let vert_count = (cols + 1) * (rows + 1);
    let mut positions = Vec::with_capacity(vert_count);
    let mut normals = Vec::with_capacity(vert_count);
    let mut uvs = Vec::with_capacity(vert_count);
    let mut indices = Vec::with_capacity(cols * rows * 6);

    for iv in 0..=rows {
        let v = iv as f32 / rows as f32;
        let lat = (v - 0.5) * std::f32::consts::PI;
        let (slat, clat) = lat.sin_cos();
        for iu in 0..=cols {
            let u = iu as f32 / cols as f32;
            let lon = (u - 0.5) * std::f32::consts::TAU;
            let (slon, clon) = lon.sin_cos();
            let p = [slon * clat, clon * clat, slat];
            positions.push(p);
            normals.push(p);
            uvs.push([u, v]);
        }
    }

    let stride = (cols + 1) as u32;
    for iv in 0..rows {
        for iu in 0..cols {
            let a = iv as u32 * stride + iu as u32;
            let b = a + 1;
            let c = a + stride;
            let d = c + 1;
            // Outward CCW winding: (c - a) x (b - a) = south x east = +normal
            indices.push(a);
            indices.push(c);
            indices.push(b);
            indices.push(b);
            indices.push(c);
            indices.push(d);
        }
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}
