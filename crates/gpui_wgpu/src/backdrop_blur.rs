//! The blur of the glass, ported from `gpui_apple`'s `backdrop_blur.rs`, which explains it. Only
//! the headless renderer uses it, so that pictures drawn on Linux show what a Mac shows. It runs
//! each pass over the whole level instead of only the rectangles that are needed, which comes out
//! the same and only costs more.

use bytemuck::{Pod, Zeroable};
use gpui::{Backdrop, Bounds, ScaledPixels, Size};
use std::ops::Range;

const MAX_LEVELS: usize = 6;
const MIN_LEVELS: usize = 2;
const DOWN_OFFSET: f32 = 1.;
const UP_OFFSET_MIN: f32 = 0.5;
const UP_OFFSET_STEP: f32 = 0.25;
const UP_OFFSET_STEPS: usize = 7;
const SIGMA_TABLE: [[f32; UP_OFFSET_STEPS]; MAX_LEVELS - MIN_LEVELS + 1] = [
    [2.72, 3.07, 3.48, 3.84, 4.25, 4.77, 5.30],
    [5.84, 6.64, 7.58, 8.41, 9.35, 10.52, 11.72],
    [11.86, 13.52, 15.45, 17.17, 19.10, 21.51, 23.97],
    [23.82, 27.16, 31.05, 34.51, 38.39, 43.25, 48.21],
    [47.69, 54.37, 62.17, 69.10, 76.89, 86.62, 96.55],
];

/// The levels of the pyramid and the upsampling offset for a blur radius.
fn plan(blur_radius: ScaledPixels) -> (usize, f32) {
    let sigma = blur_radius.0 / 2.;
    for (row, levels) in SIGMA_TABLE.iter().zip(MIN_LEVELS..) {
        if row.last().is_some_and(|widest| sigma <= *widest) {
            let offset = row
                .windows(2)
                .enumerate()
                .find_map(|(step, pair)| match *pair {
                    [narrow, wide] if sigma <= wide => {
                        let fraction = ((sigma - narrow) / (wide - narrow)).clamp(0., 1.);
                        Some(UP_OFFSET_MIN + UP_OFFSET_STEP * (step as f32 + fraction))
                    }
                    _ => None,
                });
            return (levels, offset.unwrap_or(UP_OFFSET_MIN));
        }
    }
    (
        MAX_LEVELS,
        UP_OFFSET_MIN + UP_OFFSET_STEP * (UP_OFFSET_STEPS - 1) as f32,
    )
}

fn visible_bounds(backdrop: &Backdrop) -> Bounds<ScaledPixels> {
    backdrop.bounds.intersect(&backdrop.content_mask.bounds)
}

/// Runs of backdrops with the same draw order and radius that don't overlap blur together.
fn groups(backdrops: &[Backdrop]) -> Vec<Range<usize>> {
    let mut groups = Vec::new();
    let mut start = 0;
    for (index, backdrop) in backdrops.iter().enumerate() {
        let joins = backdrops
            .get(start..index)
            .unwrap_or_default()
            .iter()
            .all(|member| {
                member.order == backdrop.order
                    && member.blur_radius == backdrop.blur_radius
                    && !visible_bounds(member).intersects(&visible_bounds(backdrop))
            });
        if !joins {
            groups.push(start..index);
            start = index;
        }
    }
    if start < backdrops.len() {
        groups.push(start..backdrops.len());
    }
    groups
}

#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
struct Params {
    bounds: [f32; 4],
    mask_bounds: [f32; 4],
    corner_radii: [f32; 4],
    mask_corner_radii: [f32; 4],
    viewport_size: [f32; 2],
    opacity: f32,
    offset: f32,
}

pub(crate) struct BackdropBlur {
    layout: wgpu::BindGroupLayout,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    format: wgpu::TextureFormat,
}

impl BackdropBlur {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("backdrop_shaders"),
            source: wgpu::ShaderSource::Wgsl(include_str!("backdrop.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("backdrop_bind_group_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("backdrop_pipeline_layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |vertex: &str, fragment: &str, topology, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let list = wgpu::PrimitiveTopology::TriangleList;
        let down = pipeline("vs_pass", "fs_down", list, None);
        let up = pipeline("vs_pass", "fs_up", list, None);
        let composite = pipeline(
            "vs_composite",
            "fs_composite",
            wgpu::PrimitiveTopology::TriangleStrip,
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            layout,
            down,
            up,
            composite,
            sampler,
            format,
        }
    }

    /// Draws the glass of `backdrops` over `frame`, which has to be sampleable and of `size`.
    pub fn draw(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        frame: &wgpu::TextureView,
        size: Size<gpui::DevicePixels>,
        backdrops: &[Backdrop],
    ) {
        for group in groups(backdrops) {
            let Some(group) = backdrops.get(group) else {
                continue;
            };
            let visible = group
                .iter()
                .filter(|backdrop| {
                    backdrop.blur_radius.0 > 0.
                        && backdrop.opacity > 0.
                        && !visible_bounds(backdrop).is_empty()
                })
                .collect::<Vec<_>>();
            let Some(first) = visible.first() else {
                continue;
            };
            let (level_count, up_offset) = plan(first.blur_radius);
            let levels = (1..=level_count)
                .map(|level| {
                    let divisor = 1 << level;
                    let texture = device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("backdrop_level"),
                        size: wgpu::Extent3d {
                            width: ((size.width.0 + divisor - 1) / divisor) as u32,
                            height: ((size.height.0 + divisor - 1) / divisor) as u32,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: self.format,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                            | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                        texture_binding_view_dimension: None,
                    });
                    texture.create_view(&Default::default())
                })
                .collect::<Vec<_>>();

            let sources = std::iter::once(frame).chain(&levels);
            let downward = Params {
                offset: DOWN_OFFSET,
                ..Default::default()
            };
            for (source, destination) in sources.zip(&levels) {
                let bind_group = self.bind(device, queue, source, &downward);
                Self::pass(encoder, destination, &self.down, &bind_group, 0..3);
            }
            let upward = Params {
                offset: up_offset,
                ..Default::default()
            };
            for (destination, source) in levels.iter().zip(levels.iter().skip(1)).rev() {
                let bind_group = self.bind(device, queue, source, &upward);
                Self::pass(encoder, destination, &self.up, &bind_group, 0..3);
            }

            let Some(blurred) = levels.first() else {
                continue;
            };
            for backdrop in visible {
                let rect = |bounds: Bounds<ScaledPixels>| {
                    [
                        bounds.origin.x.0,
                        bounds.origin.y.0,
                        bounds.size.width.0,
                        bounds.size.height.0,
                    ]
                };
                let radii = |corners: &gpui::Corners<ScaledPixels>| {
                    [
                        corners.top_left.0,
                        corners.top_right.0,
                        corners.bottom_right.0,
                        corners.bottom_left.0,
                    ]
                };
                let params = Params {
                    bounds: rect(backdrop.bounds),
                    mask_bounds: rect(backdrop.content_mask.bounds),
                    corner_radii: radii(&backdrop.corner_radii),
                    mask_corner_radii: radii(&backdrop.content_mask.corner_radii),
                    viewport_size: [size.width.0 as f32, size.height.0 as f32],
                    opacity: backdrop.opacity,
                    offset: 0.,
                };
                let bind_group = self.bind(device, queue, blurred, &params);
                Self::pass(encoder, frame, &self.composite, &bind_group, 0..4);
            }
        }
    }

    fn bind(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        source: &wgpu::TextureView,
        params: &Params,
    ) -> wgpu::BindGroup {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("backdrop_params"),
            size: std::mem::size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, bytemuck::bytes_of(params));
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("backdrop_bind_group"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }

    /// The passes that fill a level overwrite all of it, so loading it first is only needed for
    /// the composite into the frame.
    fn pass(
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        pipeline: &wgpu::RenderPipeline,
        bind_group: &wgpu::BindGroup,
        vertices: Range<u32>,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("backdrop_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(vertices, 0..1);
    }
}
