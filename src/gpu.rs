//! GPU setup, screenshot textures, on-screen presentation and offscreen export.

use std::sync::{Arc, OnceLock};

use egui::{
    Color32, FontData, FontDefinitions, FontFamily, FullOutput, Pos2, Rect, TextureId, Vec2, pos2,
};
use egui_wgpu::{Renderer, RendererOptions, ScreenDescriptor, wgpu};
use egui_winit::winit::window::Window;

use crate::annotate::{self, Blurred, Shape, Xform};
use crate::platform::{self, Frame};

/// Blur strength, in cells of the downsampled copy.
const BLUR_SIGMA: f32 = 2.6;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

pub struct Gpu {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    export: Painter,
}

/// An egui context with the renderer holding its textures.
pub struct Painter {
    pub ctx: egui::Context,
    renderer: Renderer,
}

/// Screenshot textures registered with both painters.
pub struct Images {
    pub size: Vec2,
    pub screen: (TextureId, Blurred),
    export: (TextureId, Blurred),
}

/// An image with its blurred copy, ready to be uploaded. Made off the main thread.
pub struct Prepared {
    frame: Frame,
    /// Width, height and pixels of the small blurred copy.
    blurred: (u32, u32, Vec<u8>),
    /// Image pixels per pixel of the blurred copy.
    block: u32,
    /// Wider than the screen it is for, so it will be shrunk to fit.
    shrunk: bool,
}

impl Prepared {
    pub fn new(frame: Frame, screen_width: u32) -> Self {
        // Blurring a small copy is fast, and stretching it back up stays smooth.
        // Based on the screen too: text in a small image is as large as anywhere else.
        let block = (frame.width.max(screen_width) / 300).clamp(3, 16);
        let (w, h, pixels) = annotate::downsample(&frame.bgra, frame.width, frame.height, block);
        let pixels = annotate::gaussian(&pixels, w, h, BLUR_SIGMA);
        Self {
            blurred: (w, h, pixels),
            block,
            shrunk: frame.width > screen_width,
            frame,
        }
    }

    pub fn largest_side(&self) -> u32 {
        self.frame.width.max(self.frame.height)
    }
}

/// Text first, then symbols, then egui's own fonts. Shared by all windows.
fn fonts() -> FontDefinitions {
    static FONTS: OnceLock<FontDefinitions> = OnceLock::new();
    let load = || {
        let mut fonts = FontDefinitions::default();
        let first_readable = |paths: &[&str]| paths.iter().find_map(|p| std::fs::read(p).ok());
        let families = fonts.families.entry(FontFamily::Proportional).or_default();
        for (position, paths) in [platform::UI_FONTS, platform::SYMBOL_FONTS]
            .into_iter()
            .enumerate()
        {
            if let Some(bytes) = first_readable(paths) {
                let name = format!("system-{position}");
                let mut data = FontData::from_owned(bytes);
                if position == 1 {
                    data.tweak.scale = 1.25; // The symbols are drawn small,
                    data.tweak.y_offset_factor = 0.07; // and would then sit too high.
                }
                fonts.font_data.insert(name.clone(), Arc::new(data));
                families.insert(position.min(families.len()), name);
            }
        }
        fonts
    };
    FONTS.get_or_init(load).clone()
}

fn context() -> egui::Context {
    let ctx = egui::Context::default();
    ctx.set_fonts(fonts());
    ctx.set_visuals(egui::Visuals::dark());
    ctx
}

impl Painter {
    fn new(device: &wgpu::Device) -> Self {
        // Dithering would alter screenshot pixels.
        let options = RendererOptions {
            dithering: false,
            ..Default::default()
        };
        Self {
            ctx: context(),
            renderer: Renderer::new(device, FORMAT, options),
        }
    }

    fn upload_textures(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        output: &mut FullOutput,
    ) {
        for (id, deltas) in output.textures_delta.set.drain() {
            for delta in &deltas {
                self.renderer.update_texture(device, queue, id, delta);
            }
        }
    }

    fn paint(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mut output: FullOutput,
        view: &wgpu::TextureView,
        size: [u32; 2],
    ) {
        let ppp = output.pixels_per_point;
        self.upload_textures(device, queue, &mut output);
        let jobs = self.ctx.tessellate(output.shapes, ppp);
        let descriptor = ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point: ppp,
        };
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut buffers =
            self.renderer
                .update_buffers(device, queue, &mut encoder, &jobs, &descriptor);
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                })
                .forget_lifetime();
            self.renderer.render(&mut pass, &jobs, &descriptor);
        }
        buffers.push(encoder.finish());
        queue.submit(buffers);
        for id in output.textures_delta.free.drain() {
            self.renderer.free_texture(&id);
        }
    }
}

impl Gpu {
    pub fn new() -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: adapter.limits(),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        let export = Painter::new(&device);
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            export,
        })
    }

    /// An egui context for a window.
    pub fn painter(&self) -> Painter {
        Painter::new(&self.device)
    }

    pub fn max_texture_side(&self) -> usize {
        self.device.limits().max_texture_dimension_2d as usize
    }

    pub fn surface(
        &self,
        window: Arc<Window>,
        size: [u32; 2],
    ) -> Result<wgpu::Surface<'static>, String> {
        let surface = self
            .instance
            .create_surface(window)
            .map_err(|e| e.to_string())?;
        self.configure(&surface, size)?;
        Ok(surface)
    }

    pub fn configure(&self, surface: &wgpu::Surface<'_>, size: [u32; 2]) -> Result<(), String> {
        let mut config = surface
            .get_default_config(&self.adapter, size[0].max(1), size[1].max(1))
            .ok_or("surface is not supported by this GPU")?;
        config.format = FORMAT;
        // Captures are converted to sRGB, so the compositor must treat them as sRGB.
        config.color_space = wgpu::SurfaceColorSpace::Srgb;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        // With 1, a frame that is slightly late waits for a whole extra refresh, and
        // dragging drops from 60 to 30 frames per second.
        config.desired_maximum_frame_latency = 2;
        surface.configure(&self.device, &config);
        Ok(())
    }

    fn texture(&self, w: u32, h: u32, bgra: &[u8]) -> wgpu::TextureView {
        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * 4),
            rows_per_image: None,
        };
        self.queue
            .write_texture(texture.as_image_copy(), bgra, layout, size);
        texture.create_view(&Default::default())
    }

    pub fn upload(&mut self, painter: &mut Painter, prepared: &Prepared) -> Images {
        let frame = &prepared.frame;
        let (w, h, pixels) = &prepared.blurred;
        let size = Vec2::new(frame.width as f32, frame.height as f32);
        let covers = Vec2::new(*w as f32, *h as f32) * prepared.block as f32;
        let image = self.texture(frame.width, frame.height, &frame.bgra);
        let blurred = self.texture(*w, *h, pixels);
        let device = &self.device;
        let register = |renderer: &mut Renderer, filter: wgpu::FilterMode| {
            let id = renderer.register_native_texture(device, &image, filter);
            (
                id,
                Blurred {
                    texture: renderer.register_native_texture(
                        device,
                        &blurred,
                        wgpu::FilterMode::Linear,
                    ),
                    covers,
                },
            )
        };
        // Exact pixels, unless the image has to be shrunk to fit.
        let on_screen = if prepared.shrunk {
            wgpu::FilterMode::Linear
        } else {
            wgpu::FilterMode::Nearest
        };
        Images {
            size,
            screen: register(&mut painter.renderer, on_screen),
            export: register(&mut self.export.renderer, wgpu::FilterMode::Nearest),
        }
    }

    pub fn release(&mut self, painter: &mut Painter, images: Images) {
        for (painter, (image, blurred)) in
            [(painter, images.screen), (&mut self.export, images.export)]
        {
            painter.renderer.free_texture(&image);
            painter.renderer.free_texture(&blurred.texture);
        }
        // An empty submission lets wgpu notice that the textures are unused.
        self.queue.submit([]);
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
    }

    /// The next frame to draw on, or none if the surface has none to give. Waits for
    /// the display to be ready for it.
    pub fn frame(
        &self,
        surface: &wgpu::Surface<'_>,
        size: [u32; 2],
    ) -> Result<Option<wgpu::SurfaceTexture>, String> {
        use wgpu::CurrentSurfaceTexture as Current;
        let mut current = surface.get_current_texture();
        if matches!(current, Current::Outdated | Current::Lost) {
            self.configure(surface, size)?;
            current = surface.get_current_texture();
        }
        Ok(match current {
            Current::Success(frame) | Current::Suboptimal(frame) => Some(frame),
            _ => None,
        })
    }

    /// Drop a frame that will not be shown. Changes to the font atlas are only
    /// announced once, so they still have to be applied.
    pub fn skip(&self, painter: &mut Painter, mut output: FullOutput) {
        painter.upload_textures(&self.device, &self.queue, &mut output);
        for id in output.textures_delta.free.drain() {
            painter.renderer.free_texture(&id);
        }
    }

    pub fn present(
        &self,
        painter: &mut Painter,
        frame: wgpu::SurfaceTexture,
        output: FullOutput,
        size: [u32; 2],
    ) {
        let view = frame.texture.create_view(&Default::default());
        painter.paint(&self.device, &self.queue, output, &view, size);
        self.queue.present(frame);
    }

    /// Flatten the annotated crop to RGBA pixels.
    pub fn export(
        &mut self,
        images: &Images,
        crop: Rect,
        shapes: &[Shape],
    ) -> Result<image::RgbaImage, String> {
        let size = [crop.width() as u32, crop.height() as u32];
        let (image, blurred) = images.export;
        let xf = Xform {
            scale: 1.0,
            offset: -crop.min.to_vec2(),
        };
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, crop.size())),
            max_texture_side: Some(self.max_texture_side()),
            ..Default::default()
        };
        let output = self.export.ctx.run_ui(input, |ui| {
            let painter = ui.painter();
            let full = Rect::from_min_size(Pos2::ZERO, images.size);
            painter.image(
                image,
                xf.rect(full),
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            for shape in shapes {
                annotate::draw(painter, shape, xf, blurred);
            }
        });
        Self::render_offscreen((&self.device, &self.queue), &mut self.export, output, size)
    }

    /// Render one frame of overlay output to an image (headless demo).
    pub fn snapshot(
        &self,
        painter: &mut Painter,
        output: FullOutput,
        size: [u32; 2],
    ) -> Result<image::RgbaImage, String> {
        Self::render_offscreen((&self.device, &self.queue), painter, output, size)
    }

    fn render_offscreen(
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        painter: &mut Painter,
        output: FullOutput,
        [w, h]: [u32; 2],
    ) -> Result<image::RgbaImage, String> {
        let extent = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        painter.paint(
            device,
            queue,
            output,
            &target.create_view(&Default::default()),
            [w, h],
        );

        let stride = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: stride as u64 * h as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            extent,
        );
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.map_async(wgpu::MapMode::Read, .., move |r| drop(tx.send(r)));
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| e.to_string())?;
        rx.recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;

        let mapped = buffer
            .slice(..)
            .get_mapped_range()
            .map_err(|e| e.to_string())?;
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for row in mapped.chunks_exact(stride as usize) {
            for p in row[..(w * 4) as usize].as_chunks::<4>().0 {
                rgba.extend([p[2], p[1], p[0], 255]);
            }
        }
        image::RgbaImage::from_raw(w, h, rgba).ok_or_else(|| "bad export size".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(w: u32, h: u32) -> Frame {
        let mut seed = 1u32;
        let bgra = (0..w * h).flat_map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            [
                (seed >> 8) as u8,
                (seed >> 16) as u8,
                (seed >> 24) as u8,
                255,
            ]
        });
        Frame {
            width: w,
            height: h,
            bgra: bgra.collect(),
        }
    }

    #[test]
    fn export_without_annotations_is_pixel_exact() {
        let mut gpu = Gpu::new().unwrap();
        let frame = noise(301, 203);
        let width = frame.width;
        let bgra = frame.bgra.clone();
        let images = gpu.upload(&mut gpu.painter(), &Prepared::new(frame, width));
        let crop = Rect::from_min_max(pos2(17.0, 9.0), pos2(290.0, 200.0));
        let out = gpu.export(&images, crop, &[]).unwrap();
        assert_eq!(out.dimensions(), (273, 191));
        for (x, y, p) in out.enumerate_pixels() {
            let i = (((y + 9) * 301 + x + 17) * 4) as usize;
            let want = [bgra[i + 2], bgra[i + 1], bgra[i], 255];
            assert_eq!(p.0, want, "pixel {x},{y}");
        }
    }

    #[test]
    fn blur_hides_detail_and_is_smooth() {
        let mut gpu = Gpu::new().unwrap();
        // Hard black and white stripes, about as wide as the strokes of large text.
        let (w, h) = (1500u32, 300u32);
        let bgra = (0..w * h).flat_map(|i| {
            let v = if (i % w) / 5 % 2 == 0 { 0 } else { 255 };
            [v, v, v, 255]
        });
        let frame = Frame {
            width: w,
            height: h,
            bgra: bgra.collect(),
        };
        let images = gpu.upload(&mut gpu.painter(), &Prepared::new(frame, w));
        let area = Rect::from_min_max(pos2(200.0, 50.0), pos2(700.0, 250.0));
        let shape = Shape {
            kind: annotate::Kind::Blur(area),
            color: Color32::RED,
            width: 4.0,
        };
        let full = Rect::from_min_max(Pos2::ZERO, pos2(w as f32, h as f32));
        let out = gpu.export(&images, full, &[shape]).unwrap();
        let inside = (210..690).map(|x| out.get_pixel(x, 150).0[0]);
        let (min, max) = (inside.clone().min().unwrap(), inside.max().unwrap());
        assert!(max - min <= 8, "stripes still visible: {min}..{max}");
    }
}
