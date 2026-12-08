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

use api::label::{Label, make_label};
use api::schedule::CoreStage;
use api::scheduler::{ExplicitDependencies, IntoSystem, ResMut, Schedule};
use mg::renderer::Renderer;

use crate::render::core::resources::render_scene::RenderSceneResource;
use crate::render::core::systems::render::RenderSystem;
use crate::render::egui::egui_pass::EguiPassContext;
use crate::render::egui::font_texture::EguiFontTexture;

pub struct PublishEguiSceneSystem {
    font_texture: EguiFontTexture,
    render_data: Arc<dyn egui_api::IEguiRenderData>,
}

impl PublishEguiSceneSystem {
    pub const LABEL: Label = make_label!("render::PublishEguiSceneSystem");

    pub fn new(render_data: Arc<dyn egui_api::IEguiRenderData>) -> Self {
        Self {
            font_texture: EguiFontTexture::new(),
            render_data,
        }
    }

    pub fn register(mut self, schedule: &mut Schedule) {
        let system = move |renderer: ResMut<Renderer>,
                           render_scene: ResMut<RenderSceneResource>| {
            self.run(renderer, render_scene);
        };
        let system = system.system().runs_before(RenderSystem::LABEL);
        schedule.add_system_to_stage(CoreStage::Render.into(), Self::LABEL, system);
    }

    pub fn run(
        &mut self,
        mut renderer: ResMut<Renderer>,
        mut render_scene: ResMut<RenderSceneResource>,
    ) {
        let render_scene = &mut render_scene.scene;

        let mut render_data = self.render_data.take();

        // Filter the deltas to only those that affect the font texture and upload
        // a new font texture immediately.
        let font_updates = render_data
            .textures_delta
            .set
            .iter()
            .filter(|(id, _)| **id == egui_api::egui::TextureId::Managed(0))
            .map(|(_, delta)| delta.as_slice());
        self.font_texture
            .update_font_texture(&mut renderer, font_updates);

        render_data.textures_delta.clear();

        // Pass the egui commands and font texture that so our egui render pass
        // can do its thing.
        let _ = render_scene.insert_singleton(EguiPassContext {
            font_handle: self.font_texture.font_handle.unwrap(),
            render_data,
        });
    }
}
