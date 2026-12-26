//! Sends a `Canvas` and the ground under it to the graphics card, in one paint callback of egui.
//!
//! Colours are the sRGB values of the theme, blended as they are, exactly as egui and a browser do: the scope matches the mock-ups and the
//! rest of the window.

use crate::canvas::{Canvas, Instance};
use crate::font;
use crate::polar::{self, PolarData, PolarImage, PolarLayer};
use crate::relief::{self, Level, Relief, ReliefData};
use crate::theme::Theme;
use crate::view::View;
use egui::{Color32, Painter, Pos2};
use egui_wgpu::{Callback, CallbackResources, CallbackTrait, RenderState, ScreenDescriptor};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

/// One texel of a relief without any slope.
const FLAT_GROUND: &[u8] = &[128, 128, 0, 0];

const SHADERS: &str = concat!(include_str!("shapes.wgsl"), include_str!("relief.wgsl"), include_str!("polar.wgsl"));

/// To be called once, before the first `paint`. Also makes the picture of the letters.
pub fn install(render_state: &RenderState) {
    let resources = ScopeResources::new(&render_state.device, &render_state.queue, render_state.target_format);
    render_state.renderer.write().callback_resources.insert(resources);
}

/// Draws the ground, then the canvas, over `view.rect`. Several scopes may be painted in one frame.
pub fn paint(painter: &Painter, view: &View, relief: Option<&Relief>, theme: &Theme, canvas: Canvas) {
    paint_with(painter, view, relief, Vec::new(), theme, canvas);
}

/// Same, with what radars receive or see over the ground: the relief, then the first shapes of the canvas (`Canvas::ground_count`).
pub fn paint_with(painter: &Painter, view: &View, relief: Option<&Relief>, polars: Vec<PolarLayer>, theme: &Theme, canvas: Canvas) {
    let scope = ScopeCallback {
        view: *view,
        relief: relief.cloned(),
        polars,
        land: theme.land,
        relief_light: theme.relief_light,
        relief_shade: theme.relief_shade,
        ground_count: canvas.ground_count.min(canvas.instances.len()),
        instances: canvas.instances,
        frame_part: AtomicUsize::new(usize::MAX),
    };
    painter.with_clip_rect(view.rect).add(Callback::new_paint_callback(view.rect, scope));
}

/// `Globals` in shapes.wgsl.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    screen_px: [f32; 2],
    pixels_per_point: f32,
    steepest_slope: f32,
    glyph_top_em: f32,
    glyph_texels_per_em: f32,
    glyph_distance_range: f32,
    highest_m: f32,
    relief_origin: [f32; 2],
    relief_right: [f32; 2],
    relief_down: [f32; 2],
    light_direction: [f32; 2],
    relief_cells: [f32; 2],
    relief_strength: f32,
    padding: f32,
    land: [f32; 4],
    relief_light: [f32; 4],
    relief_shade: [f32; 4],
}

struct ScopeCallback {
    view: View,
    relief: Option<Relief>,
    polars: Vec<PolarLayer>,
    land: Color32,
    relief_light: Color32,
    relief_shade: Color32,
    instances: Vec<Instance>,
    ground_count: usize,
    /// Index in `ScopeResources::frame_parts`, known once prepared.
    frame_part: AtomicUsize,
}

impl Drop for ScopeCallback {
    fn drop(&mut self) {
        Canvas::recycle(std::mem::take(&mut self.instances));
    }
}

impl ScopeCallback {
    fn globals(&self, screen: &ScreenDescriptor) -> Globals {
        let scale = screen.pixels_per_point;
        let rgba = |color: Color32| color.to_array().map(|channel| channel as f32 / 255.0);
        // measured over a long way: the positions of the window have few digits
        const MEASURED_PX: f64 = 4096.0;
        let far = MEASURED_PX as f32 / scale;
        let [origin, right, down] = [Pos2::ZERO, Pos2::new(far, 0.0), Pos2::new(0.0, far)].map(|corner| self.view.to_flat(corner));
        let diagonal = [right[0] + down[0] - 2.0 * origin[0], right[1] + down[1] - 2.0 * origin[1]];
        let diagonal_m = diagonal[0].hypot(diagonal[1]);
        let mut globals = Globals {
            screen_px: screen.size_in_pixels.map(|size| size as f32),
            pixels_per_point: scale,
            steepest_slope: relief::STEEPEST_SLOPE,
            glyph_top_em: font::TOP_EM,
            glyph_texels_per_em: font::TEXELS_PER_EM,
            glyph_distance_range: font::DISTANCE_RANGE,
            highest_m: relief::HIGHEST_M,
            relief_origin: [0.5; 2],
            relief_right: [0.0; 2],
            relief_down: [0.0; 2],
            light_direction: diagonal.map(|metres| (metres / diagonal_m) as f32),
            relief_cells: [1.0; 2],
            relief_strength: 0.0,
            padding: 0.0,
            land: rgba(self.land),
            relief_light: rgba(self.relief_light),
            relief_shade: rgba(self.relief_shade),
        };
        if let Some(relief) = &self.relief {
            let data = relief.data();
            let [origin, right, down] = [origin, right, down].map(|position| data.texture_position(position));
            let per_pixel = |end: [f64; 2]| [0, 1].map(|axis| ((end[axis] - origin[axis]) / MEASURED_PX) as f32);
            globals.relief_origin = origin.map(|place| place as f32);
            globals.relief_right = per_pixel(right);
            globals.relief_down = per_pixel(down);
            globals.relief_cells = [data.columns as f32, data.rows as f32];
            globals.relief_strength = 1.0;
        }
        globals
    }
}

impl CallbackTrait for ScopeCallback {
    fn prepare(&self, device: &wgpu::Device, queue: &wgpu::Queue, screen: &ScreenDescriptor, _encoder: &mut wgpu::CommandEncoder, resources: &mut CallbackResources) -> Vec<wgpu::CommandBuffer> {
        let resources: &mut ScopeResources = resources.get_mut().expect("render::install is called at start");
        if let Some(relief) = &self.relief {
            resources.upload_relief(device, queue, relief);
        }
        for polar in &self.polars {
            resources.upload_polar(device, queue, &polar.image);
        }
        let index = resources.frame_parts_used;
        resources.frame_parts_used += 1;
        self.frame_part.store(index, Ordering::Relaxed);
        if resources.frame_parts.len() == index {
            let part = FramePart::new(device, resources);
            resources.frame_parts.push(part);
        }
        let (part, polars) = (&mut resources.frame_parts[index], &resources.polars);
        part.polars.clear();
        for (index, layer) in self.polars.iter().enumerate() {
            if part.polar_uniforms.len() == index {
                part.polar_uniforms.push(uniform_buffer(device, "scope polar", size_of::<polar::Uniforms>()));
            }
            let uniforms = &part.polar_uniforms[index];
            queue.write_buffer(uniforms, 0, bytemuck::bytes_of(&layer.uniforms(&self.view, screen.pixels_per_point)));
            let texture = &polars[&layer.image.data().id].texture;
            part.polars.push(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("scope polar"),
                layout: &resources.polar_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(texture) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&resources.polar_sampler) },
                ],
            }));
        }
        queue.write_buffer(&part.globals, 0, bytemuck::bytes_of(&self.globals(screen)));
        part.reserve(device, self.instances.len());
        if !self.instances.is_empty() {
            queue.write_buffer(&part.instances, 0, bytemuck::cast_slice(&self.instances));
        }
        Vec::new()
    }

    /// Every scope of the frame has its part by now: the next frame starts again from the first one.
    fn finish_prepare(&self, _device: &wgpu::Device, _queue: &wgpu::Queue, _encoder: &mut wgpu::CommandEncoder, resources: &mut CallbackResources) -> Vec<wgpu::CommandBuffer> {
        if let Some(resources) = resources.get_mut::<ScopeResources>() {
            resources.frame_parts_used = 0;
        }
        Vec::new()
    }

    fn paint(&self, info: egui::PaintCallbackInfo, render_pass: &mut wgpu::RenderPass<'static>, resources: &CallbackResources) {
        let Some(resources) = resources.get::<ScopeResources>() else { return };
        let Some(part) = resources.frame_parts.get(self.frame_part.load(Ordering::Relaxed)) else { return };
        // egui gives the rectangle of the scope, rounded: in the whole window, shapes stand exactly where egui's own would
        let [width_px, height_px] = info.screen_size_px;
        render_pass.set_viewport(0.0, 0.0, width_px as f32, height_px as f32, 0.0, 1.0);
        render_pass.set_bind_group(0, &part.bind_group, &[]);

        let relief = self.relief.as_ref().and_then(|relief| resources.reliefs.get(&relief.data().id));
        render_pass.set_pipeline(&resources.ground_pipeline);
        render_pass.set_bind_group(1, relief.map_or(&resources.no_relief, |relief| &relief.bind_group), &[]);
        render_pass.draw(0..3, 0..1);

        let draw_shapes = |render_pass: &mut wgpu::RenderPass<'static>, shapes: std::ops::Range<usize>| {
            if !shapes.is_empty() {
                render_pass.set_pipeline(&resources.shape_pipeline);
                render_pass.set_vertex_buffer(0, part.instances.slice(..));
                render_pass.draw(0..6, shapes.start as u32..shapes.end as u32);
            }
        };
        // the sea is a shape of the map: without any radar picture, all of them go at once
        let first_over = if part.polars.is_empty() { 0 } else { self.ground_count };
        draw_shapes(render_pass, 0..first_over);
        if !part.polars.is_empty() {
            render_pass.set_pipeline(&resources.polar_pipeline);
            for polar in &part.polars {
                render_pass.set_bind_group(1, polar, &[]);
                render_pass.draw(0..3, 0..1);
            }
        }
        draw_shapes(render_pass, first_over..self.instances.len());
    }
}

/// What one scope of one frame needs. Everything is written before anything is drawn, so that two scopes cannot share one.
struct FramePart {
    globals: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    instances: wgpu::Buffer,
    /// One for each polar picture, kept from one frame to the next.
    polar_uniforms: Vec<wgpu::Buffer>,
    /// Those of this frame.
    polars: Vec<wgpu::BindGroup>,
    /// How many `Instance` fit in `instances`.
    capacity: usize,
}

impl FramePart {
    fn new(device: &wgpu::Device, resources: &ScopeResources) -> FramePart {
        let globals = uniform_buffer(device, "scope globals", size_of::<Globals>());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scope globals and letters"),
            layout: &resources.globals_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&resources.atlas) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&resources.sampler) },
            ],
        });
        const FIRST_CAPACITY: usize = 4096;
        FramePart { globals, bind_group, instances: instance_buffer(device, FIRST_CAPACITY), polar_uniforms: Vec::new(), polars: Vec::new(), capacity: FIRST_CAPACITY }
    }

    fn reserve(&mut self, device: &wgpu::Device, count: usize) {
        if count > self.capacity {
            self.capacity = count.next_power_of_two();
            self.instances = instance_buffer(device, self.capacity);
        }
    }
}

fn uniform_buffer(device: &wgpu::Device, label: &str, size: usize) -> wgpu::Buffer {
    let usage = wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST;
    device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: size as u64, usage, mapped_at_creation: false })
}

fn instance_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("scope shapes"),
        size: (capacity * size_of::<Instance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

struct UploadedRelief {
    bind_group: wgpu::BindGroup,
    /// Nobody holds the terrain any more: its texture can go.
    source: Weak<ReliefData>,
}

struct UploadedPolar {
    texture: wgpu::TextureView,
    source: Weak<PolarData>,
}

/// Kept by egui's renderer from one frame to the next.
struct ScopeResources {
    ground_pipeline: wgpu::RenderPipeline,
    polar_pipeline: wgpu::RenderPipeline,
    shape_pipeline: wgpu::RenderPipeline,
    globals_layout: wgpu::BindGroupLayout,
    relief_layout: wgpu::BindGroupLayout,
    polar_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// Bearings go round.
    polar_sampler: wgpu::Sampler,
    atlas: wgpu::TextureView,
    /// Bound when there is no terrain.
    no_relief: wgpu::BindGroup,
    /// By `ReliefData::id`.
    reliefs: HashMap<u64, UploadedRelief>,
    /// By `PolarData::id`.
    polars: HashMap<u64, UploadedPolar>,
    frame_parts: Vec<FramePart>,
    frame_parts_used: usize,
}

impl ScopeResources {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, target_format: wgpu::TextureFormat) -> ScopeResources {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("scope"), source: wgpu::ShaderSource::Wgsl(SHADERS.into()) });
        let uniform = wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None };
        let texture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let filtering = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let globals_layout = bind_group_layout(device, "scope globals and letters", &[uniform, texture, filtering]);
        let relief_layout = bind_group_layout(device, "scope relief", &[texture, filtering]);
        let polar_layout = bind_group_layout(device, "scope polar", &[uniform, texture, filtering]);
        let smooth = wgpu::SamplerDescriptor {
            label: Some("scope"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        };
        let sampler = device.create_sampler(&smooth);
        let polar_sampler = device.create_sampler(&wgpu::SamplerDescriptor { address_mode_v: wgpu::AddressMode::Repeat, ..smooth });
        let ground = Pipeline { label: "scope ground", vertex_entry: "vs_ground", fragment_entry: ["fs_ground_gamma", "fs_ground_linear"], vertex_buffers: &[] };
        let polar = Pipeline { label: "scope polar", vertex_entry: "vs_ground", fragment_entry: ["fs_polar_gamma", "fs_polar_linear"], vertex_buffers: &[] };
        let shapes = Pipeline {
            label: "scope shapes",
            vertex_entry: "vs_shape",
            fragment_entry: ["fs_shape_gamma", "fs_shape_linear"],
            vertex_buffers: &[wgpu::VertexBufferLayout {
                array_stride: size_of::<Instance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                // the fields of `Instance`, in their order
                attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Unorm8x4, 4 => Unorm8x4, 5 => Uint32, 6 => Float32],
            }],
        };
        let atlas = font::atlas();
        let atlas = Image { label: "scope letters", format: wgpu::TextureFormat::R8Unorm, bytes_per_texel: 1, levels: &[(atlas.width, atlas.height, atlas.pixels.as_slice())] };
        let flat_ground = Image { label: "scope without relief", format: wgpu::TextureFormat::Rgba8Unorm, bytes_per_texel: 4, levels: &[(1, 1, FLAT_GROUND)] };
        let no_relief = relief_bind_group(device, &relief_layout, &sampler, &flat_ground.upload(device, queue));
        ScopeResources {
            ground_pipeline: ground.create(device, &module, target_format, &[Some(&globals_layout), Some(&relief_layout)]),
            polar_pipeline: polar.create(device, &module, target_format, &[Some(&globals_layout), Some(&polar_layout)]),
            shape_pipeline: shapes.create(device, &module, target_format, &[Some(&globals_layout)]),
            atlas: atlas.upload(device, queue),
            globals_layout,
            relief_layout,
            polar_layout,
            sampler,
            polar_sampler,
            no_relief,
            reliefs: HashMap::new(),
            polars: HashMap::new(),
            frame_parts: Vec::new(),
            frame_parts_used: 0,
        }
    }

    fn upload_polar(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, image: &PolarImage) {
        let data = image.data();
        if self.polars.contains_key(&data.id) {
            return;
        }
        self.polars.retain(|_, uploaded| uploaded.source.strong_count() > 0);
        let levels: Vec<(u32, u32, &[u8])> = data.levels.iter().map(|(width, height, texels)| (*width, *height, texels.as_slice())).collect();
        let bytes_per_texel = polar::BYTES_PER_TEXEL as u32;
        let texture = Image { label: "scope polar", format: wgpu::TextureFormat::Rg8Unorm, bytes_per_texel, levels: &levels }.upload(device, queue);
        self.polars.insert(data.id, UploadedPolar { texture, source: Arc::downgrade(data) });
    }

    fn upload_relief(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, relief: &Relief) {
        let data = relief.data();
        if self.reliefs.contains_key(&data.id) {
            return;
        }
        self.reliefs.retain(|_, uploaded| uploaded.source.strong_count() > 0);
        let levels: Vec<(u32, u32, &[u8])> = data.levels.iter().map(|Level { width, height, texels }| (*width as u32, *height as u32, texels.as_slice())).collect();
        let view = Image { label: "scope relief", format: wgpu::TextureFormat::Rgba8Unorm, bytes_per_texel: 4, levels: &levels }.upload(device, queue);
        let bind_group = relief_bind_group(device, &self.relief_layout, &self.sampler, &view);
        self.reliefs.insert(data.id, UploadedRelief { bind_group, source: Arc::downgrade(data) });
    }
}

/// Bindings numbered from 0.
fn bind_group_layout(device: &wgpu::Device, label: &str, types: &[wgpu::BindingType]) -> wgpu::BindGroupLayout {
    let visibility = wgpu::ShaderStages::VERTEX_FRAGMENT;
    let entries: Vec<_> = (0..).zip(types).map(|(binding, &ty)| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None }).collect();
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries: &entries })
}

fn relief_bind_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, sampler: &wgpu::Sampler, texture: &wgpu::TextureView) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("scope relief"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(texture) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
        ],
    })
}

struct Image<'a> {
    label: &'a str,
    format: wgpu::TextureFormat,
    bytes_per_texel: u32,
    /// Width, height, texels; each level half the one before.
    levels: &'a [(u32, u32, &'a [u8])],
}

impl Image<'_> {
    fn upload(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
        let size = |width: u32, height: u32| wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(self.label),
            size: size(self.levels[0].0, self.levels[0].1),
            mip_level_count: self.levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (mip_level, &(width, height, texels)) in (0..).zip(self.levels) {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &texture, mip_level, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                texels,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * self.bytes_per_texel), rows_per_image: Some(height) },
                size(width, height),
            );
        }
        texture.create_view(&wgpu::TextureViewDescriptor::default())
    }
}

struct Pipeline<'a> {
    label: &'a str,
    vertex_entry: &'a str,
    /// For a framebuffer that keeps values as they are, and for one that converts to sRGB.
    fragment_entry: [&'a str; 2],
    vertex_buffers: &'a [wgpu::VertexBufferLayout<'a>],
}

impl Pipeline<'_> {
    fn create(&self, device: &wgpu::Device, module: &wgpu::ShaderModule, target_format: wgpu::TextureFormat, bind_group_layouts: &[Option<&wgpu::BindGroupLayout>]) -> wgpu::RenderPipeline {
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(self.label), bind_group_layouts, immediate_size: 0 });
        // as egui's own
        let blend = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::OneMinusDstAlpha, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
        };
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(self.label),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some(self.vertex_entry),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: self.vertex_buffers,
            },
            // triangles, whichever way they turn
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some(self.fragment_entry[target_format.is_srgb() as usize]),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState { format: target_format, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::naga;

    #[test]
    fn shaders_are_valid_and_read_what_is_sent() {
        let module = naga::front::wgsl::parse_str(SHADERS).unwrap_or_else(|e| panic!("{}", e.emit_to_string(SHADERS)));
        let mut validator = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty());
        validator.validate(&module).unwrap_or_else(|e| panic!("{}", e.emit_to_string(SHADERS)));
        let globals = module.types.iter().find(|(_, ty)| ty.name.as_deref() == Some("Globals")).unwrap().1;
        let naga::TypeInner::Struct { members, span } = &globals.inner else { panic!("Globals is a structure") };
        assert_eq!((*span as usize, members.len()), (size_of::<Globals>(), 17));
        let polar = module.types.iter().find(|(_, ty)| ty.name.as_deref() == Some("Polar")).unwrap().1;
        let naga::TypeInner::Struct { span, .. } = &polar.inner else { panic!("Polar is a structure") };
        assert_eq!(*span as usize, size_of::<polar::Uniforms>());
        for entry in ["fs_polar_gamma", "fs_polar_linear", "vs_ground", "vs_shape", "fs_ground_gamma", "fs_ground_linear", "fs_shape_gamma", "fs_shape_linear"] {
            assert!(module.entry_points.iter().any(|point| point.name == entry), "{entry}");
        }
        assert_eq!(size_of::<Instance>(), 48);
    }

    #[test]
    fn the_relief_follows_the_view() {
        let relief = Relief::new(20, 10, -5000.0, -2000.0, 500.0, &[0; 200]);
        let view = View { centre: [1000.0, 300.0], up_deg: 30.0, metres_per_point: 12.0, ..View::default() };
        let callback = ScopeCallback {
            view,
            relief: Some(relief.clone()),
            polars: Vec::new(),
            land: Color32::BLACK,
            relief_light: Color32::WHITE,
            relief_shade: Color32::BLACK,
            instances: Vec::new(),
            ground_count: 0,
            frame_part: AtomicUsize::new(0),
        };
        let globals = callback.globals(&ScreenDescriptor { size_in_pixels: [2488, 1668], pixels_per_point: 2.0 });
        // the north-east corner of the terrain, half a cell past its last height
        let corner_px = view.to_screen([4750.0, 2750.0]) * 2.0;
        for axis in [0, 1] {
            let place = globals.relief_origin[axis] + globals.relief_right[axis] * corner_px.x + globals.relief_down[axis] * corner_px.y;
            assert!((place - 1.0).abs() < 1e-3, "{axis}: {place}");
        }
        // north up, the light goes to the south-east; here up is 30° further to the right
        let [east, north] = globals.light_direction;
        assert!((east.atan2(north).to_degrees() - 165.0).abs() < 0.1);
    }
}
