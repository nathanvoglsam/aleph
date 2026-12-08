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

pub mod async_fence;
pub mod async_loader;
pub mod config;
mod core;
pub mod default_resources;
mod egui;
mod shaders;

use std::io::Read;
use std::sync::Arc;

use aleph_magnesium::renderer::builder::RendererBuilder;
use aleph_magnesium::renderer::render_plane::DefaultRenderPlane;
use aleph_magnesium::renderer::shader_accessor::ShaderAccessor;
use aleph_shader_db::ArchivedShaderDatabase;
use aleph_vfs::IRouterExt;
use api::ecs::world::World;
use api::make_plugin_description_for_crate;
use api::platform::*;
use api::plugin::*;
use api::rhi::ARhiProvider;
use egui_api::AEguiRenderData;
use mg::renderer::builder::ApplicationSurface;

use crate::core::async_io::worker::{AsyncLoaderQueue, AsyncLoaderWorker, AsyncLoaderWorkerHandle};
use crate::gltf::loader::GltfLoader;
use crate::render::async_loader::systems::async_load_resolver::{
    AsyncLoadResolverQueue, AsyncLoadResolverSystem,
};
use crate::render::config::Config;
use crate::render::core::resources::render_scene::RenderSceneResource;
use crate::render::core::systems::capture_previous_transforms::CapturePreviousTransformsSystem;
use crate::render::core::systems::publish_egui_scene::PublishEguiSceneSystem;
use crate::render::core::systems::publish_render_scene::PublishRenderSceneSystem;
use crate::render::core::systems::render::RenderSystem;
use crate::render::core::systems::surface_sender::SurfaceSenderSystem;
use crate::render::core::systems::window_mailbox_sender::WindowMailboxSenderSystem;
use crate::render::default_resources::DefaultResources;
use crate::render::egui::render_plane::{EguiRenderPlane, WindowMailbox};

pub struct PluginRender {
    device: Option<Arc<dyn rhi::IDevice>>,
    loader_queue: Option<AsyncLoaderQueue>,
    loader_thread: Option<AsyncLoaderWorkerHandle>,
}

impl PluginRender {
    pub fn new() -> Self {
        Self {
            device: None,
            loader_queue: None,
            loader_thread: None,
        }
    }
}

impl IPlugin for PluginRender {
    fn get_description(&self) -> PluginDescription {
        make_plugin_description_for_crate!()
    }

    fn register(&mut self, registrar: &mut dyn IPluginRegistrar) {
        registrar.requires::<AEventsRing>(InitOrder::After);
        registrar.requires::<AWindow>(InitOrder::After);
        registrar.requires::<ARhiProvider>(InitOrder::After);
        registrar.requires::<ARouter>(InitOrder::After);

        registrar.uses::<AEguiRenderData>(InitOrder::After);

        registrar.provides::<AsyncLoaderQueue>(Provides::Always);
        registrar.provides::<GltfLoader>(Provides::Always);
    }

    fn on_init(&mut self, registry: &mut dyn IRegistryAccessor) {
        let config = registry.config("render").unwrap();
        let config: Config = serde_json::from_value(config.clone()).unwrap();

        // VFS handle
        let router = registry.get_interface::<ARouter>().unwrap().get();

        // Get the handle for the window
        let window = registry.get_interface::<AWindow>().unwrap().get();

        // Get the events ring handle
        let events_ring = registry.get_interface::<AEventsRing>().unwrap().get();

        // Get the render data slot for egui and the egui provider
        let render_data = registry.get_interface::<AEguiRenderData>().map(|v| v.get());

        let rhi_provider = registry.get_interface::<ARhiProvider>().unwrap();
        let surface = rhi_provider.surface().unwrap();
        let adapter = rhi_provider.adapter();
        let device = rhi_provider.device();

        self.device = Some(device.clone());

        Self::log_gpu_info(device.as_ref(), adapter.as_ref());

        let drawable_size = window.drawable_size();
        let drawable_size = rhi::Extent2D::new(drawable_size.0, drawable_size.1);

        // Pull our shader db from our asset vfs using the expected 'well known directory'.
        let shader_db_bin = router.open("__shader/shaders.shaderdb").unwrap();
        let shader_db_bin = {
            let mut data = Vec::new();
            shader_db_bin.reader().read_to_end(&mut data).unwrap();
            data.leak()
        };
        let shader_db = unsafe { rkyv::access_unchecked::<ArchivedShaderDatabase>(shader_db_bin) };
        shader_db.validate_header();
        let shader_db = ShaderAccessor::new(shader_db);

        let (surface_send, surface_recv) = crossbeam::channel::unbounded();

        let window_mailbox = WindowMailbox::new();

        // Construct the renderer object and add the resource into the registry
        let mut renderer = RendererBuilder::new();
        renderer.device(device.clone());
        renderer.surface(ApplicationSurface {
            surface,
            extent: drawable_size,
            notify: Box::new(surface_recv),
        });
        renderer.shader_db(Box::new(shader_db));
        renderer.render_plane(DefaultRenderPlane::default());
        if render_data.is_some() {
            renderer.render_plane(EguiRenderPlane::new(window_mailbox.clone()));
        }
        renderer.render_ahead_frames(config.render_ahead_frames as usize);
        let mut renderer = renderer.build().unwrap();

        // Construct our default resource objects. This creates some basic 1x1 solid colour textures
        // and default dummy materials that can be used as fall backs.
        let default_resources = DefaultResources::new(&mut renderer);
        registry.core().resources.insert(default_resources.clone());

        // Build our async io worker thread and queue
        let (loader_thread, loader_queue) = AsyncLoaderWorker::spawn_with(&mut renderer).unwrap();
        self.loader_queue = Some(loader_queue.clone());
        self.loader_thread = Some(loader_thread);

        registry.core().resources.insert(renderer);

        let loader_resolve_queue = AsyncLoadResolverQueue::default();

        let gltf_loader = GltfLoader {
            loader_queue: loader_queue.clone(),
            dest: loader_resolve_queue.clone(),
            vfs: router.clone(),
            default_material: default_resources.default_material,
        };

        // Construct and register the __render__ scene resource. This is distinct from the
        // simulation scene.
        registry.core().resources.insert(RenderSceneResource {
            scene: World::new(),
        });

        // System to take the send events about the rendering surface into the renderer over the
        // channel that we gave it.
        {
            let system = SurfaceSenderSystem::new(events_ring, surface_send);
            system.register(&mut registry.core().schedule);
        }

        // System to take the send info about the rendering surface into the egui plane over the
        // channel that we gave it.
        {
            let system = WindowMailboxSenderSystem::new(window, window_mailbox);
            system.register(&mut registry.core().schedule);
        }

        // System to update the transform history of entities so we get correct motion vectors. We
        // do this immediately after the main render job gets kicked off as we want to capture the
        // transforms immediately after the last render frame.
        {
            let system = CapturePreviousTransformsSystem;
            system.register(&mut registry.core().schedule);
        }

        // System that responds to messages from the async resource loader and applies them to the
        // scene.
        {
            let system = AsyncLoadResolverSystem::new(loader_resolve_queue);
            system.register(&mut registry.core().schedule);
        }

        // System to copy the simulation scene into the render scene
        {
            let system = PublishRenderSceneSystem;
            system.register(&mut registry.core().schedule);
        }

        // System to publish the egui scene into the render scene
        if let Some(render_data) = render_data {
            let system = PublishEguiSceneSystem::new(render_data);
            system.register(&mut registry.core().schedule);
        }

        // System that kicks off the main render job
        {
            let system = RenderSystem::new(device, &config);
            system.register(&mut registry.core().schedule);
        }

        registry.provide(loader_queue);
        registry.provide(gltf_loader);
    }

    fn on_exit(&mut self) {
        if let Some(device) = self.device.as_deref() {
            // When existing we need to flush all still active GPU work and force a GC cycle to
            // release all references being held live by the resource tracking system. The resource
            // tracking system creates cycles in the object graph so if we don't clear them then
            // we'll leak GPU objects.
            device.wait_idle().unwrap();
            device.garbage_collect().unwrap();
            device.debug_publish_statistics();
        }
    }

    fn on_shutdown(&mut self) {
        if let Some(queue) = self.loader_queue.take() {
            drop(queue);
            if let Some(loader) = self.loader_thread.take() {
                loader.join().unwrap();
            }
        }

        if let Some(device) = self.device.take() {
            // When existing we need to flush all still active GPU work and force a GC cycle to
            // release all references being held live by the resource tracking system. The resource
            // tracking system creates cycles in the object graph so if we don't clear them then
            // we'll leak GPU objects.
            //
            // Same as above, but the async queue might've still done some GPU work
            device.wait_idle().unwrap();
            device.garbage_collect().unwrap();
            device.debug_publish_statistics();

            log::debug!(
                "IDevice::strong_count = '{}' at 'on_shutdown'",
                device.strong_count()
            );
            log::debug!(
                "IDevice::weak_count = '{}' at 'on_shutdown'",
                device.weak_count()
            );
        }
    }
}

impl Default for PluginRender {
    fn default() -> Self {
        Self::new()
    }
}

impl PluginRender {
    ///
    /// Internal function for logging info about the CPU that is being used
    ///
    #[allow(clippy::erasing_op)]
    fn log_gpu_info(device: &dyn rhi::IDevice, adapter: &dyn rhi::IAdapter) {
        let info = adapter.description();

        let gpu_vendor = info.vendor;
        let gpu_name = info.name;
        let dvmem = 0 /* info.DedicatedVideoMemory */ / 1_000_000;
        let dsmem = 0 /* info.DedicatedSystemMemory */ / 1_000_000;
        let ssmem = 0 /* info.SharedSystemMemory */ / 1_000_000;

        log::info!("=== GPU INFO ===");
        log::info!("GPU Vendor    : {}", gpu_vendor);
        log::info!("GPU Name      : {}", gpu_name);
        log::info!("Memory        : {}MB | {}MB | {}MB", dvmem, dsmem, ssmem);
        log::info!("Backend:      : {}", device.get_backend_api());
    }
}
