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

use std::ops::Deref;
use std::sync::Arc;

use aleph_alloc::instrumentation::IAllocationCategory;
use egui::ClippedPrimitive;
use engine_api::label::make_label;
use engine_api::make_plugin_description_for_crate;
use engine_api::platform::{
    AClipboard, AEventsRing, AFrameTimer, AMouse, AOpenUrl, AWindow, EventsRingCursor,
};
use engine_api::plugin::{
    IPlugin, IPluginRegistrar, IRegistryAccessor, InitOrder, PluginDescription, Provides,
};
use engine_api::schedule::CoreStage;

use crate::traits::{
    AEguiContextProvider, AEguiRenderData, EguiContextProvider, EguiRenderData,
    IEguiContextProvider,
};
use crate::utils::InputManager;
use crate::{Egui, IEguiRenderData, RenderData};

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
        registrar.provides::<AEguiContextProvider>(Provides::Always);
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
        let context_provider: Arc<EguiContextProvider> = Arc::default();

        let window = registry.get_interface::<AWindow>().unwrap().get();
        let mouse = registry.get_interface::<AMouse>().unwrap().get();
        let frame_timer = registry.get_interface::<AFrameTimer>().unwrap().get();
        let events_ring = registry.get_interface::<AEventsRing>().unwrap().get();
        let clipboard = registry.get_interface::<AClipboard>().unwrap().get();
        let open_url = registry.get_interface::<AOpenUrl>().unwrap().get();

        let pre_update_frame_timer = frame_timer.clone();
        let pre_update_ctx = context_provider.clone();
        let pre_update_window = window.clone();
        let pre_update_events = events_ring.clone();
        let pre_update_clipboard = clipboard.clone();
        let mut pre_update_events_cursor = EventsRingCursor::new();
        let mut pre_update_input_manager = InputManager::new(window.as_ref());
        registry
            .core()
            .schedule
            .add_exclusive_at_start_system_to_stage(
                CoreStage::PreUpdate.into(),
                make_label!("egui::pre_update"),
                move || {
                    let input = Egui::with(|| {
                        pre_update_input_manager.get_egui_input(
                            &mut pre_update_events_cursor,
                            pre_update_clipboard.as_ref(),
                            pre_update_window.as_ref(),
                            pre_update_frame_timer.as_ref(),
                            pre_update_events.as_ref(),
                        )
                    });
                    pre_update_ctx.begin_frame(input);
                },
            );

        let post_update_mouse = mouse.clone();
        let post_update_rnd = render_data.clone();
        let post_update_ctx = context_provider.clone();
        let post_update_open_url = open_url.clone();
        registry
            .core()
            .schedule
            .add_exclusive_at_end_system_to_stage(
                CoreStage::PostUpdate.into(),
                make_label!("egui::post_update"),
                move || {
                    let render_data = post_update_rnd.deref();
                    let context_provider = post_update_ctx.deref();

                    let mouse = post_update_mouse.deref();
                    let clipboard = clipboard.deref();
                    let open_url = post_update_open_url.deref();

                    let output = context_provider.end_frame();
                    crate::utils::process_egui_output(
                        output.platform_output,
                        mouse,
                        clipboard,
                        open_url,
                    );

                    let egui_ctx = context_provider.get_context();
                    let jobs: Vec<ClippedPrimitive> =
                        Egui::with(|| egui_ctx.tessellate(output.shapes, output.pixels_per_point));

                    render_data.put(RenderData {
                        primitives: jobs,
                        textures_delta: output.textures_delta,
                    });
                },
            );

        registry.provide(AEguiContextProvider(context_provider));
        registry.provide(AEguiRenderData(render_data));
    }
}

impl Default for PluginEgui {
    fn default() -> Self {
        Self::new()
    }
}
