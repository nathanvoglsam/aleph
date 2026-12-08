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
use api::platform::{EventsRingCursor, IEventsRing};
use api::schedule::CoreStage;
use api::scheduler::Schedule;
use crossbeam::channel::Sender;
use mg::renderer::surface_notify::SurfaceNotification;
use parking_lot::Mutex;

pub struct SurfaceSenderSystem {
    events_cursor: Mutex<EventsRingCursor>,
    events_ring: Arc<dyn IEventsRing>,
    sender: Sender<SurfaceNotification>,
}

impl SurfaceSenderSystem {
    pub const LABEL: Label = make_label!("render::SurfaceSenderSystem");

    pub fn new(events_ring: Arc<dyn IEventsRing>, sender: Sender<SurfaceNotification>) -> Self {
        Self {
            events_cursor: Default::default(),
            events_ring,
            sender,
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
        let mut new_size = None;
        let mut events_cursor = self.events_cursor.lock();
        for event in events_cursor.iter::<_, 512>(self.events_ring.as_ref()) {
            match event {
                sdl3::event::Event::Window { win_event, .. } => match win_event {
                    sdl3::event::WindowEvent::PixelSizeChanged(width, height) => {
                        new_size = Some((width, height));
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        if let Some((width, height)) = new_size {
            let size = rhi::Extent2D::new(width as u32, height as u32);
            self.sender
                .try_send(SurfaceNotification::Resized(size))
                .ok()
                .unwrap()
        }
    }
}
