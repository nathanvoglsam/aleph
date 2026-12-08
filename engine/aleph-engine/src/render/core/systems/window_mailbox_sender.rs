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
use api::platform::IWindow;
use api::schedule::CoreStage;
use api::scheduler::Schedule;

use crate::render::egui::render_plane::{WindowMailbox, WindowMailboxInfo};

pub struct WindowMailboxSenderSystem {
    window: Arc<dyn IWindow>,
    window_mailbox: WindowMailbox,
}

impl WindowMailboxSenderSystem {
    pub const LABEL: Label = make_label!("render::WindowMailboxSenderSystem");

    pub fn new(window: Arc<dyn IWindow>, window_mailbox: WindowMailbox) -> Self {
        Self {
            window,
            window_mailbox,
        }
    }

    pub fn register(self, schedule: &mut Schedule) {
        let system = move || {
            self.run();
        };
        schedule.add_exclusive_at_end_system_to_stage(
            CoreStage::InputCollection.into(),
            Self::LABEL,
            system,
        );
    }

    pub fn run(&self) {
        let info = WindowMailboxInfo {
            current_display_scale: self.window.current_display_scale(),
        };
        self.window_mailbox.publish(info);
    }
}
