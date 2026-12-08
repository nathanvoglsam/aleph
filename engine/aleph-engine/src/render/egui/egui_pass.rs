//
//
// This file is a part of Aleph
//
// https://github.com/nathanvoglsam/aleph
//
// MIT License
//
// Copyright (c) 2020 Aleph Engine
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.
//

use std::sync::Arc;

use aleph_device_allocators::{IUploadAllocator, UploadBumpAllocator};
use aleph_frame_graph::*;
use aleph_magnesium::renderer::frame_graph::{GraphArgs, GraphSwapImageInfo};
use aleph_magnesium::renderer::render_plane::RenderPlaneOutput;
use aleph_magnesium::renderer::shader_accessor::{IShaderAccessor, IShaderAccessorExt};
use aleph_magnesium::renderer::state_cache::{IStateCacheKey, StateCache};
use aleph_magnesium::resource::texture::TextureHandle;
use aleph_math::Vec2;
use aleph_nstr::nstr;
use aleph_pin_board::PinBoard;
use api::ecs::register_component;
use egui_api::RenderData;

use crate::render::shaders;

struct EguiPassPayload {
    render_target: ResourceMut,
    vtx_buffer: ResourceMut,
    idx_buffer: ResourceMut,
}

/// The input the pass expects in the execute phase, to be pulled from the context pin board.
pub struct EguiPassContext {
    pub font_handle: TextureHandle,
    pub render_data: RenderData,
}

register_component!(EguiPassContext);

pub fn pass(
    frame_graph: &mut FrameGraphBuilder<GraphArgs>,
    device: &dyn rhi::IDevice,
    pin_board: &PinBoard,
    state_cache: &mut StateCache,
    pixels_per_point: f32,
) -> RenderPlaneOutput {
    const VERTEX_BUFFER_SIZE: usize = 1024 * 1024 * 4;
    const INDEX_BUFFER_SIZE: usize = 1024 * 1024 * 4;

    let b_desc = &pin_board.get::<GraphSwapImageInfo>().unwrap().desc;

    let key = EguiState::key(b_desc.format);
    let state = state_cache.get_or_insert_with(&key, |cache, k| EguiState::new(cache, device, k.0));

    let mut result = None;
    frame_graph.add_pass(nstr!("EguiPass"), |resources| {
        let render_target_desc = rhi::TextureDesc::texture_2d(b_desc.width, b_desc.height)
            .with_format(rhi::Format::Bgra8UnormSrgb)
            .with_clear_value(rhi::OptimalClearValue::ColorInt(0x00000000))
            .with_name(rhi::obj_name!("RenderTarget"));
        let render_target =
            resources.create_texture(&render_target_desc, rhi::ResourceUsageFlags::RENDER_TARGET);
        result = Some(RenderPlaneOutput {
            id: render_target.into(),
            desc: render_target_desc.strip_name(),
        });

        let vtx_buffer = resources.create_buffer(
            &rhi::BufferDesc::new(VERTEX_BUFFER_SIZE as u64)
                .cpu_write()
                .with_name(rhi::obj_name!("VertexBuffer")),
            rhi::ResourceUsageFlags::VERTEX_BUFFER,
        );

        let idx_buffer = resources.create_buffer(
            &rhi::BufferDesc::new(INDEX_BUFFER_SIZE as u64)
                .cpu_write()
                .with_name(rhi::obj_name!("IndexBuffer")),
            rhi::ResourceUsageFlags::INDEX_BUFFER,
        );

        let data = EguiPassPayload {
            render_target,
            vtx_buffer,
            idx_buffer,
        };

        move |encoder, _graph, resources, args| unsafe {
            let device = resources.device();

            let sampler = &state.layout.sampler;
            let descriptor_arena = resources.descriptor_arena();

            let render_target = resources.get_texture(data.render_target).unwrap();
            let vtx_buffer = resources.get_buffer(data.vtx_buffer).unwrap();
            let idx_buffer = resources.get_buffer(data.idx_buffer).unwrap();

            let extent = device.get_texture_desc(render_target).get_extent_2d();

            let EguiPassContext {
                font_handle,
                render_data,
            } = args.scene.get_singleton_ref::<EguiPassContext>().unwrap();

            let font_view = args.texture_pool.get_ref(*font_handle).unwrap();
            let font_view = font_view.default_view().unwrap();

            let block_layout = state.layout.block_layout.as_ref();
            let block = descriptor_arena.allocate_block(block_layout).unwrap();
            let params = [
                rhi::TextureWrite::srv(font_view).into(),
                rhi::SamplerWrite::new(sampler).into(),
            ];
            resources
                .device()
                .update_parameter_block(block_layout, block, 0, &params);

            // Map and calculate our begin/end pointers for the mapped vertex and index buffer
            // regions
            let v_ptr = device.map_buffer(vtx_buffer).unwrap();
            let vtx_alloc = UploadBumpAllocator::new_from_block(
                vtx_buffer.clone(),
                rhi::ResourceUsageFlags::VERTEX_BUFFER,
                v_ptr,
                0,
                VERTEX_BUFFER_SIZE,
            )
            .unwrap();

            let i_ptr = device.map_buffer(idx_buffer).unwrap();
            let idx_alloc = UploadBumpAllocator::new_from_block(
                idx_buffer.clone(),
                rhi::ResourceUsageFlags::INDEX_BUFFER,
                i_ptr,
                0,
                INDEX_BUFFER_SIZE,
            )
            .unwrap();

            // Get an RTV from our imported back buffer
            let image_view = rhi::ImageView::get_rtv_for(device, render_target).unwrap();

            // Begin a render pass targeting our back buffer
            let mut render = encoder.begin_rendering(
                &rhi::BeginRenderingInfo {
                    layer_count: 1,
                    extent: extent.clone(),
                    color_attachments: &[rhi::RenderingColorAttachmentInfo {
                        image_view,
                        image_layout: rhi::ImageLayout::ColorAttachment,
                        load_op: rhi::AttachmentLoadOp::Clear(rhi::ColorClearValue::Int(0)),
                        store_op: rhi::AttachmentStoreOp::Store,
                    }],
                    depth_stencil_attachment: None,
                    allow_uav_writes: false,
                },
                nstr!("EguiPass::render_pass"),
            );

            render.bind_graphics_pipeline(&state.pipeline);
            render.bind_parameter_blocks(state.layout.binding_signature.as_ref(), 0, &[block]);

            //
            // Push screen size via root constants
            //
            let width_pixels = extent.width as f32;
            let height_pixels = extent.height as f32;
            let width_points = width_pixels / pixels_per_point;
            let height_points = height_pixels / pixels_per_point;
            let size = Vec2::new(width_points, height_points);
            render.set_push_constant_block(size.as_byte_slice());

            //
            // Bind the vertex and index buffers to render with
            //
            render.bind_vertex_buffers(
                0,
                &[rhi::InputAssemblyBufferBinding {
                    buffer: vtx_buffer,
                    offset: 0,
                }],
            );
            render.bind_index_buffer(
                rhi::IndexType::U32,
                &rhi::InputAssemblyBufferBinding {
                    buffer: idx_buffer,
                    offset: 0,
                },
            );

            //
            // Set the viewport state, we're going to be rendering to the whole frame
            //
            render.set_viewports(&[rhi::Viewport {
                x: 0.0,
                y: 0.0,
                width: extent.width as _,
                height: extent.height as _,
                min_depth: 0.0,
                max_depth: 1.0,
            }]);

            let mut vtx_base = 0;
            let mut idx_base = 0;
            for job in render_data.primitives.iter() {
                if let egui_api::egui::epaint::Primitive::Mesh(triangles) = &job.primitive {
                    // Skip doing anything for the job if there's nothing to render
                    if triangles.vertices.is_empty() || triangles.indices.is_empty() {
                        continue;
                    }

                    let v_slice = triangles.vertices.as_slice();
                    vtx_alloc.allocate_objects_clone(v_slice).unwrap();
                    let i_slice = triangles.indices.as_slice();
                    idx_alloc.allocate_objects_copy(i_slice).unwrap();

                    record_job_commands(
                        &mut render,
                        job,
                        extent.clone(),
                        pixels_per_point,
                        vtx_base,
                        idx_base,
                    );

                    vtx_base += triangles.vertices.len();
                    idx_base += triangles.indices.len();
                }
            }

            // Explicitly end the render pass
            drop(render);

            device.unmap_buffer(vtx_buffer).unwrap();
            device.unmap_buffer(idx_buffer).unwrap();
        }
    });

    result.unwrap()
}

unsafe fn record_job_commands(
    encoder: &mut rhi::RenderEncoder,
    job: &egui_api::egui::ClippedPrimitive,
    swap_extent: rhi::Extent2D,
    pixels_per_point: f32,
    vtx_base: usize,
    idx_base: usize,
) {
    unsafe {
        if let egui_api::egui::epaint::Primitive::Mesh(triangles) = &job.primitive {
            let scissor_rect = calculate_clip_rect(job, swap_extent, pixels_per_point);

            // Reject the command if the scissor rect is 0 as we'll never actually draw anything
            if (scissor_rect.w * scissor_rect.h) == 0 {
                return;
            }

            encoder.set_scissor_rects(&[scissor_rect]);
            encoder.draw_indexed(
                triangles.indices.len() as _,
                1,
                idx_base as _,
                0,
                vtx_base as _,
            );
        }
    }
}

fn calculate_clip_rect(
    job: &egui_api::egui::ClippedPrimitive,
    swap_extent: rhi::Extent2D,
    pixels_per_point: f32,
) -> rhi::Rect {
    let width_pixels = swap_extent.width as f32;
    let height_pixels = swap_extent.height as f32;

    // Calculate clip offset
    let min = job.clip_rect.min;
    let min = egui_api::egui::Pos2 {
        x: min.x * pixels_per_point,
        y: min.y * pixels_per_point,
    };
    let min = egui_api::egui::Pos2 {
        x: min.x.clamp(0.0, width_pixels),
        y: min.y.clamp(0.0, height_pixels),
    };

    // Calculate clip extent
    let max = job.clip_rect.max;
    let max = egui_api::egui::Pos2 {
        x: max.x * pixels_per_point,
        y: max.y * pixels_per_point,
    };
    let max = egui_api::egui::Pos2 {
        x: max.x.clamp(min.x, width_pixels),
        y: max.y.clamp(min.y, height_pixels),
    };

    rhi::Rect {
        x: min.x.round() as _,
        y: min.y.round() as _,
        w: (max.x - min.x).round() as _,
        h: (max.y - min.y).round() as _,
    }
}

#[derive(PartialEq, Eq, Hash)]
pub struct EguiLayoutKey;

impl IStateCacheKey for EguiLayoutKey {
    type Storage = EguiLayout;
}

pub struct EguiLayout {
    pub sampler: rhi::SamplerHandle,
    pub block_layout: Arc<dyn rhi::IParameterBlockLayout>,
    pub binding_signature: Arc<dyn rhi::IBindingSignature>,
}

impl EguiLayout {
    pub fn key() -> EguiLayoutKey {
        EguiLayoutKey
    }

    pub fn new(device: &dyn rhi::IDevice) -> Self {
        let sampler = Self::create_sampler(device);
        let block_layout = Self::create_block_layout(device);
        let binding_signature = Self::create_binding_signature(device, block_layout.as_ref());

        Self {
            sampler,
            block_layout,
            binding_signature,
        }
    }

    pub fn create_block_layout(device: &dyn rhi::IDevice) -> Arc<dyn rhi::IParameterBlockLayout> {
        let desc = rhi::ParameterBlockDesc {
            params: &[
                rhi::ParameterType::Texture2D.param(),
                rhi::ParameterType::SamplerState.param(),
            ],
            visibility: rhi::DescriptorShaderVisibility::All,
            flags: Default::default(),
            name: rhi::obj_name_opt!("ParameterBlockLayout"),
        };
        device.create_parameter_block_layout(&desc).unwrap()
    }

    pub fn create_binding_signature(
        device: &dyn rhi::IDevice,
        block_layout: &dyn rhi::IParameterBlockLayout,
    ) -> Arc<dyn rhi::IBindingSignature> {
        let desc = rhi::BindingSignatureDesc {
            parameter_block_layouts: &[block_layout],
            push_constant_block: rhi::PushConstantBlock::new(16),
            name: rhi::obj_name_opt!("BindingSignature"),
        };
        device.create_binding_signature(&desc).unwrap()
    }

    pub fn create_sampler(device: &dyn rhi::IDevice) -> rhi::SamplerHandle {
        let desc = rhi::SamplerDesc {
            min_filter: rhi::SamplerFilter::Linear,
            mag_filter: rhi::SamplerFilter::Linear,
            mip_filter: rhi::SamplerMipFilter::Linear,
            address_mode_u: rhi::SamplerAddressMode::Clamp,
            address_mode_v: rhi::SamplerAddressMode::Clamp,
            address_mode_w: rhi::SamplerAddressMode::Clamp,
            ..Default::default()
        };
        device.create_sampler(&desc).unwrap()
    }
}

#[derive(PartialEq, Eq, Hash)]
pub struct EguiStateKey(pub rhi::Format);

impl IStateCacheKey for EguiStateKey {
    type Storage = EguiState;
}

pub struct EguiState {
    pub layout: Arc<EguiLayout>,
    pub pipeline: rhi::GraphicsPipelineHandle,
}

impl EguiState {
    pub fn key(format: rhi::Format) -> EguiStateKey {
        EguiStateKey(format)
    }

    pub fn new(cache: &mut StateCache, device: &dyn rhi::IDevice, format: rhi::Format) -> Self {
        let key = EguiLayout::key();
        let layout = cache.get_or_insert_with(&key, |_, _| EguiLayout::new(device));

        let pipeline = Self::create_pipeline_state(
            device,
            layout.binding_signature.as_ref(),
            cache.shader_db(),
            format,
        );

        Self { layout, pipeline }
    }

    pub fn create_pipeline_state(
        device: &dyn rhi::IDevice,
        binding_signature: &dyn rhi::IBindingSignature,
        shader_db: &dyn IShaderAccessor,
        format: rhi::Format,
    ) -> rhi::GraphicsPipelineHandle {
        let rasterizer_state_new = rhi::RasterizerStateDesc {
            cull_mode: rhi::CullMode::None,
            front_face: rhi::FrontFaceOrder::CounterClockwise,
            polygon_mode: rhi::PolygonMode::Fill,
            depth_bias: 0,
            depth_bias_clamp: 0.0,
            depth_bias_slope_factor: 0.0,
        };

        let depth_stencil_state_new = rhi::DepthStencilStateDesc {
            depth_test: false,
            ..Default::default()
        };

        let vertex_layout_new = rhi::VertexInputStateDesc {
            input_bindings: &[rhi::VertexInputBindingDesc {
                binding: 0,
                stride: 20,
                input_rate: rhi::VertexInputRate::PerVertex,
            }],
            input_attributes: &[
                rhi::VertexInputAttributeDesc {
                    location: 0,
                    binding: 0,
                    format: rhi::VertexFormat::Float2,
                    offset: 0,
                },
                rhi::VertexInputAttributeDesc {
                    location: 1,
                    binding: 0,
                    format: rhi::VertexFormat::Float2,
                    offset: 8,
                },
                rhi::VertexInputAttributeDesc {
                    location: 2,
                    binding: 0,
                    format: rhi::VertexFormat::UChar4Normalized,
                    offset: 16,
                },
            ],
        };

        let input_assembly_state_new = rhi::InputAssemblyStateDesc {
            primitive_topology: rhi::PrimitiveTopology::TriangleList,
        };

        let blend_state_new = rhi::BlendStateDesc {
            attachments: &[rhi::AttachmentBlendState {
                blend_enabled: true,
                src_factor: rhi::BlendFactor::One,
                dst_factor: rhi::BlendFactor::OneMinusSrcAlpha,
                blend_op: rhi::BlendOp::Add,
                alpha_src_factor: rhi::BlendFactor::OneMinusDstAlpha,
                alpha_dst_factor: rhi::BlendFactor::One,
                alpha_blend_op: rhi::BlendOp::Add,
                color_write_mask: rhi::ColorComponentFlags::all(),
            }],
        };

        let vertex_shader = shader_db.load_stage(shaders::egui::egui_vert()).unwrap();
        let fragment_shader = shader_db.load_stage(shaders::egui::egui_frag()).unwrap();

        let graphics_pipeline_desc_new = rhi::GraphicsPipelineDesc {
            shader_stages: &[vertex_shader, fragment_shader],
            binding_signature,
            vertex_layout: &vertex_layout_new,
            input_assembly_state: &input_assembly_state_new,
            rasterizer_state: &rasterizer_state_new,
            depth_stencil_state: &depth_stencil_state_new,
            blend_state: &blend_state_new,
            render_target_formats: &[format],
            depth_stencil_format: None,
            name: rhi::obj_name_opt!("GraphicsPipelineState"),
        };

        device
            .create_graphics_pipeline(&graphics_pipeline_desc_new)
            .unwrap()
    }
}
