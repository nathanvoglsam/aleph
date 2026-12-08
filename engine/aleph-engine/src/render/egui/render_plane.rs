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

use aleph_frame_graph::FrameGraphBuilder;
use mg::renderer::frame_graph::GraphArgs;
use mg::renderer::immediate_resource_builder::ImmediateResourceBuilder;
use mg::renderer::render_plane::{IRenderPlane, RenderPlaneOutput};
use mg::renderer::state_cache::StateCache;
use parking_lot::Mutex;

use crate::render::egui::egui_pass;

pub struct EguiRenderPlane {
    window_mailbox: WindowMailbox,
}

impl EguiRenderPlane {
    pub fn new(window_mailbox: WindowMailbox) -> Self {
        Self { window_mailbox }
    }
}

impl IRenderPlane for EguiRenderPlane {
    fn init_resources(&mut self, _resource_builder: &mut ImmediateResourceBuilder) {
        // nothing
    }

    fn register_passes(
        &self,
        frame_graph: &mut FrameGraphBuilder<GraphArgs>,
        device: &dyn rhi::IDevice,
        pin_board: &aleph_pin_board::PinBoard,
        state_cache: &mut StateCache,
    ) -> RenderPlaneOutput {
        let pixels_per_point = self.window_mailbox.get().current_display_scale;
        egui_pass::pass(
            frame_graph,
            device,
            pin_board,
            state_cache,
            pixels_per_point,
        )
    }
}

/// A mailbox for sharing window-related information, such as the current display scale, between
/// different parts of the application.
///
/// The window can only be interacted with from the main thread, however the render plane must be
/// able to access the current display scale from any thread. This mailbox provides a thread-safe
/// mechanism to share the display scale information.
///
/// The application is expected to update the mailbox with the current display scale whenever it
/// changes, ensuring that the render plane always has access to the latest information.
///
/// It's not catastrophic if the display scale is momentarily out of date, as the render plane will
/// eventually receive the updated value.
#[derive(Clone, Default)]
pub struct WindowMailbox {
    slot: Arc<Mutex<WindowMailboxInfo>>,
}

impl WindowMailbox {
    /// Constructs a new `WindowMailbox` with a safe default state.
    ///
    /// The default state has a display scale of 1.0.
    pub fn new() -> Self {
        Self::default()
    }

    /// Publishes the given `WindowMailboxInfo` to the mailbox, making it available to all readers.
    ///
    /// Replaces the current mailbox information with the provided `WindowMailboxInfo`.
    pub fn publish(&self, info: WindowMailboxInfo) {
        *self.slot.lock() = info;
    }

    /// Atomically retrieves a snapshot of the current `WindowMailboxInfo` from the mailbox.
    ///
    /// Returns a clone of the current mailbox information.
    pub fn get(&self) -> WindowMailboxInfo {
        self.slot.lock().clone()
    }
}

/// Information stored in the `WindowMailbox`, such as the current display scale. Needed by the
/// egui render plane to determine the appropriate display scale.
#[derive(Clone)]
pub struct WindowMailboxInfo {
    pub current_display_scale: f32,
}

impl Default for WindowMailboxInfo {
    fn default() -> Self {
        Self {
            current_display_scale: 1.0,
        }
    }
}
