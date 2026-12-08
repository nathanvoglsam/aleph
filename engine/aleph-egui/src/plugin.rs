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

use aleph_alloc::instrumentation::IAllocationCategory;
use engine_api::label::make_label;
use engine_api::make_plugin_description_for_crate;
use engine_api::platform::{
    AClipboard, AEventsRing, AFrameTimer, AMouse, AOpenUrl, AWindow, EventsRingCursor,
};
use engine_api::plugin::{
    IPlugin, IPluginRegistrar, IRegistryAccessor, InitOrder, PluginDescription, Provides,
};
use engine_api::schedule::CoreStage;

use crate::api::{AEguiHost, AEguiHostPinned, AEguiRenderData, Egui, IEguiRenderData, RenderData};
use crate::host::{EguiHost, EguiRenderData};
use crate::utils::InputManager;

pub struct PluginEgui();

impl PluginEgui {
    pub fn new() -> Self {
        Self()
    }
}

impl IPlugin for PluginEgui {
    fn get_description(&self) -> PluginDescription {
        make_plugin_description_for_crate!()
    }

    fn register(&mut self, registrar: &mut dyn IPluginRegistrar) {
        // We export two interfaces for interacting with egui
        registrar.provides::<AEguiHost>(Provides::Always);
        registrar.provides::<AEguiHostPinned>(Provides::Always);
        registrar.provides::<AEguiRenderData>(Provides::Always);

        // We need to get handles to all these when we initialize to save querying them every frame
        registrar.requires::<AWindow>(InitOrder::After);
        registrar.requires::<AMouse>(InitOrder::After);
        registrar.requires::<AFrameTimer>(InitOrder::After);
        registrar.requires::<AEventsRing>(InitOrder::After);
        registrar.requires::<AClipboard>(InitOrder::After);
        registrar.requires::<AOpenUrl>(InitOrder::After);
    }

    fn on_init(&mut self, registry: &mut dyn IRegistryAccessor) {
        let render_data: Arc<EguiRenderData> = Arc::default();
        let (host, host_pinned) = EguiHost::new_pair();
        let host = Arc::new(host);
        let host_pinned = Arc::new(host_pinned);

        let window = registry.get_interface::<AWindow>().unwrap().get();
        let mouse = registry.get_interface::<AMouse>().unwrap().get();
        let frame_timer = registry.get_interface::<AFrameTimer>().unwrap().get();
        let events_ring = registry.get_interface::<AEventsRing>().unwrap().get();
        let clipboard = registry.get_interface::<AClipboard>().unwrap().get();
        let open_url = registry.get_interface::<AOpenUrl>().unwrap().get();

        let host_handle = host.clone();
        let host_pinned_handle = host_pinned.clone();
        let rnd = render_data.clone();
        let mut events_cursor = EventsRingCursor::new();
        let mut input_manager = InputManager::new();
        registry
            .core()
            .schedule
            .add_exclusive_at_end_system_to_stage(
                CoreStage::PostUpdate.into(),
                make_label!("egui::frame"),
                move || {
                    Egui::with(|| {
                        let input = input_manager.get_egui_input(
                            &mut events_cursor,
                            clipboard.as_ref(),
                            window.as_ref(),
                            frame_timer.as_ref(),
                            events_ring.as_ref(),
                        );

                        let output = crate::host::run_frame(
                            host_handle.as_ref(),
                            host_pinned_handle.as_ref(),
                            input,
                        );

                        crate::utils::process_egui_output(
                            output.platform_output,
                            mouse.as_ref(),
                            clipboard.as_ref(),
                            open_url.as_ref(),
                            window.as_ref(),
                            host_handle.context().egui_wants_keyboard_input(),
                        );

                        let egui_ctx = host_handle.context();
                        let jobs: Vec<egui::ClippedPrimitive> =
                            egui_ctx.tessellate(output.shapes, output.pixels_per_point);

                        rnd.put(RenderData {
                            primitives: jobs,
                            textures_delta: output.textures_delta,
                        });
                    })
                },
            );

        registry.provide(AEguiHost(host));
        registry.provide(AEguiHostPinned(host_pinned));
        registry.provide(AEguiRenderData(render_data));
    }
}

impl Default for PluginEgui {
    fn default() -> Self {
        Self::new()
    }
}
