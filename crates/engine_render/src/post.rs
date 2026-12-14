use crate::context::RenderContext;

/// HDR color/depth targets, indoor/outdoor eye-adaptation exposure, ACES tonemap, and Fast AA (FXAA).
pub struct PostSystem {
    pub hdr_tex: wgpu::Texture,
    pub hdr_view: wgpu::TextureView,
    pub depth_tex: wgpu::Texture,
    pub depth_view: wgpu::TextureView,
    pub pipeline: wgpu::RenderPipeline,
    pub bind_group_layout: wgpu::BindGroupLayout,
    pub bind_group: Option<wgpu::BindGroup>,
    pub current_exposure: f32,
    pub fxaa_enabled: bool,
}

impl PostSystem {
    pub fn new(
        ctx: &RenderContext,
        frame_buf: &wgpu::Buffer,
        vol_view: &wgpu::TextureView,
        linear_sampler: &wgpu::Sampler,
    ) -> Self {
        let (hdr_tex, hdr_view, depth_tex, depth_view) = create_targets(&ctx.device, ctx.size.0, ctx.size.1);

        let bind_group_layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                tex2d_entry(1),
                tex2d_entry(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let shader = ctx.load_shader_with_common(
            "post_tonemap_fxaa",
            include_str!("../../../assets/shaders/post_tonemap_fxaa.wgsl"),
        );
        let pl = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post_pl"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let pipeline = ctx.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("post_pipeline"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: ctx.config.format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        let mut post = Self {
            hdr_tex,
            hdr_view,
            depth_tex,
            depth_view,
            pipeline,
            bind_group_layout,
            bind_group: None,
            current_exposure: 1.0,
            fxaa_enabled: true,
        };
        post.rebuild_bind_group(&ctx.device, frame_buf, vol_view, linear_sampler);
        post
    }

    pub fn resize(
        &mut self,
        device: &wgpu::Device,
        w: u32,
        h: u32,
        frame_buf: &wgpu::Buffer,
        vol_view: &wgpu::TextureView,
        linear_sampler: &wgpu::Sampler,
    ) {
        let (ht, hv, dt, dv) = create_targets(device, w, h);
        self.hdr_tex = ht;
        self.hdr_view = hv;
        self.depth_tex = dt;
        self.depth_view = dv;
        self.rebuild_bind_group(device, frame_buf, vol_view, linear_sampler);
    }

    pub fn rebuild_bind_group(
        &mut self,
        device: &wgpu::Device,
        frame_buf: &wgpu::Buffer,
        vol_view: &wgpu::TextureView,
        linear_sampler: &wgpu::Sampler,
    ) {
        self.bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("post_bg"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: frame_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&self.hdr_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(vol_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(linear_sampler) },
            ],
        }));
    }

    /// Smoothly adapts eye exposure between bright snowy outdoors and dim interiors.
    pub fn update_exposure(&mut self, indoor_factor: f32, sun_int: f32, dt: f32) {
        let outdoor_target = (1.15 / (0.6 + sun_int * 0.22)).clamp(0.45, 1.35);
        let indoor_target = 1.65;
        let target = outdoor_target * (1.0 - indoor_factor) + indoor_target * indoor_factor;
        self.current_exposure += (target - self.current_exposure) * (dt * 2.5).min(1.0);
    }
}

fn tex2d_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn create_targets(
    device: &wgpu::Device,
    w: u32,
    h: u32,
) -> (wgpu::Texture, wgpu::TextureView, wgpu::Texture, wgpu::TextureView) {
    let size = wgpu::Extent3d {
        width: w.max(1),
        height: h.max(1),
        depth_or_array_layers: 1,
    };
    let hdr_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("hdr_color"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let hdr_view = hdr_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scene_depth"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

    (hdr_tex, hdr_view, depth_tex, depth_view)
}
