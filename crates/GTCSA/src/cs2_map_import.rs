//! Shared glTF mesh helpers.
//!
//! The v0.2.2 branch ships the HK cyberpunk map only, so the generic Source 2
//! map importer (and the engine-test `aim_course` / `de_dust2_night` maps) have
//! been removed.  The map builder and the character rig still decode GLB props,
//! so the mesh/transform/image helpers live here.

use glam::{Mat4, Vec3};
use std::collections::HashMap;

use engine_render::{CpuMesh, Vertex};

pub(crate) fn collect_node_tree(
    node: &gltf::Node<'_>,
    parent: Mat4,
    out: &mut Vec<(String, String, Mat4, Option<usize>)>,
) {
    let local = Mat4::from_cols_array_2d(&node.transform().matrix());
    let world = parent * local;
    let name = node.name().unwrap_or("").to_string();
    let extras = node
        .extras()
        .as_ref()
        .map(|e| e.get().to_string())
        .unwrap_or_default();
    out.push((name, extras, world, node.mesh().map(|m| m.index())));
    for child in node.children() {
        collect_node_tree(&child, world, out);
    }
}

pub(crate) fn compute_scene_bounds(
    doc: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    nodes: &[(String, String, Mat4, Option<usize>)],
) -> (Vec3, Vec3) {
    let mut min_p = Vec3::splat(f32::MAX);
    let mut max_p = Vec3::splat(f32::MIN);
    for (_, _, xform, mesh_idx) in nodes {
        let Some(mi) = mesh_idx else { continue };
        let Some(mesh) = doc.meshes().nth(*mi) else {
            continue;
        };
        for prim in mesh.primitives() {
            let reader = prim.reader(|b| Some(&buffers[b.index()]));
            if let Some(pos_iter) = reader.read_positions() {
                for p in pos_iter {
                    let wp = xform.transform_point3(Vec3::from(p));
                    min_p = min_p.min(wp);
                    max_p = max_p.max(wp);
                }
            }
        }
    }
    if min_p.x > max_p.x {
        (Vec3::splat(-10.0), Vec3::splat(10.0))
    } else {
        (min_p, max_p)
    }
}

pub(crate) fn extract_primitive_cpu(
    prim: &gltf::Primitive<'_>,
    buffers: &[gltf::buffer::Data],
    xform: Mat4,
) -> Option<CpuMesh> {
    let reader = prim.reader(|b| Some(&buffers[b.index()]));
    let positions: Vec<[f32; 3]> = reader.read_positions()?.collect();
    if positions.is_empty() {
        return None;
    }
    let raw_indices: Vec<u32> = if let Some(ind) = reader.read_indices() {
        ind.into_u32().collect()
    } else {
        (0..positions.len() as u32).collect()
    };
    if raw_indices.len() < 3 {
        return None;
    }

    let normals: Vec<[f32; 3]> = reader
        .read_normals()
        .map(|n| n.collect())
        .unwrap_or_else(|| vec![[0.0, 1.0, 0.0]; positions.len()]);
    let uvs: Vec<[f32; 2]> = reader
        .read_tex_coords(0)
        .map(|t| t.into_f32().collect())
        .unwrap_or_else(|| vec![[0.0, 0.0]; positions.len()]);
    let tangents: Vec<[f32; 4]> = reader
        .read_tangents()
        .map(|t| t.collect())
        .unwrap_or_else(|| vec![[1.0, 0.0, 0.0, 1.0]; positions.len()]);

    // Compact vertices: Source2Viewer fragments share large POSITION accessors; emit only referenced vertices!
    let mut remap: HashMap<u32, u32> =
        HashMap::with_capacity(raw_indices.len().min(positions.len()));
    let mut verts = Vec::with_capacity(raw_indices.len().min(positions.len()));
    let mut indices = Vec::with_capacity(raw_indices.len());

    for raw_i in raw_indices {
        let idx_usize = raw_i as usize;
        if idx_usize >= positions.len() {
            continue;
        }
        let new_i = *remap.entry(raw_i).or_insert_with(|| {
            let out_i = verts.len() as u32;
            let wp = xform.transform_point3(Vec3::from(positions[idx_usize]));
            let wn = xform
                .transform_vector3(Vec3::from(normals[idx_usize]))
                .normalize_or_zero();
            let t_src = tangents[idx_usize];
            let wt = xform
                .transform_vector3(Vec3::new(t_src[0], t_src[1], t_src[2]))
                .normalize_or_zero();
            verts.push(Vertex {
                pos: wp.to_array(),
                normal: wn.to_array(),
                uv: uvs[idx_usize],
                tangent: [wt.x, wt.y, wt.z, t_src[3]],
            });
            out_i
        });
        indices.push(new_i);
    }

    if indices.len() < 3 || verts.is_empty() {
        return None;
    }
    Some(CpuMesh { verts, indices })
}

pub(crate) fn decode_gltf_image(
    images: &[gltf::image::Data],
    idx: usize,
) -> Option<(u32, u32, Vec<u8>)> {
    let img = images.get(idx)?;
    let rgba = match img.format {
        gltf::image::Format::R8G8B8A8 => img.pixels.clone(),
        gltf::image::Format::R8G8B8 => img
            .pixels
            .chunks_exact(3)
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        gltf::image::Format::R8 => img.pixels.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        gltf::image::Format::R8G8 => img
            .pixels
            .chunks_exact(2)
            .flat_map(|c| [c[0], c[0], c[0], c[1]])
            .collect(),
        gltf::image::Format::R16G16B16 => img
            .pixels
            .chunks_exact(6)
            .flat_map(|c| [c[1], c[3], c[5], 255])
            .collect(),
        gltf::image::Format::R16G16B16A16 => img
            .pixels
            .chunks_exact(8)
            .flat_map(|c| [c[1], c[3], c[5], c[7]])
            .collect(),
        _ => return None,
    };
    Some((img.width, img.height, rgba))
}

