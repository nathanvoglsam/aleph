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

use aleph_alloc::instrumentation::IAllocationCategory;
use egui::{ViewportId, ViewportInfo};
use engine_api::platform::{
    Cursor, EventsRingCursor, IClipboard, IEventsRing, IFrameTimer, IMouse, IOpenUrl, IWindow,
};
use engine_api::sdl3::event::{Event, WindowEvent};
use engine_api::sdl3::keyboard::{Keycode, Mod, Scancode};
use engine_api::sdl3::mouse::{MouseButton, MouseWheelDirection};

use crate::api::Egui;

/// Stateful input/output translator between the SDL3 event stream and egui.
pub struct InputManager {
    modifiers: egui::Modifiers,
    content_scale: f32,
    pointer_pos_in_points: Option<egui::Pos2>,
    focused: bool,
}

impl InputManager {
    pub fn new() -> Self {
        Self {
            modifiers: egui::Modifiers::default(),
            content_scale: 1.0,
            pointer_pos_in_points: None,
            // A freshly created window typically has focus. Start focused so egui accepts input
            // immediately, matching the previous behavior; `FocusGained`/`FocusLost` will correct
            // this as the window's focus actually changes.
            focused: true,
        }
    }

    pub fn update_window_state(&mut self, window: &dyn IWindow) {
        self.content_scale = window.current_content_scale();
    }

    pub fn get_egui_input(
        &mut self,
        events_cursor: &mut EventsRingCursor,
        clipboard: &dyn IClipboard,
        window: &dyn IWindow,
        frame_timer: &dyn IFrameTimer,
        events_ring: &dyn IEventsRing,
    ) -> egui::RawInput {
        // Need to capture some window/viewport state before processing events
        self.update_window_state(window);

        let events = self.poll_events(clipboard, events_cursor, events_ring);

        let window_size = window.size();
        let screen_rect = egui::Vec2::new(
            window_size.0 as f32 / self.content_scale,
            window_size.1 as f32 / self.content_scale,
        );
        let screen_rect = (screen_rect.x > 0.0 && screen_rect.y > 0.0)
            .then(|| egui::Rect::from_min_size(Default::default(), screen_rect));

        let viewport_info = ViewportInfo {
            native_pixels_per_point: Some(window.current_display_scale()),
            ..Default::default()
        };
        egui::RawInput {
            viewport_id: ViewportId::ROOT,
            viewports: Egui::with(|| std::iter::once((ViewportId::ROOT, viewport_info)).collect()),
            max_texture_side: Some(8192),
            screen_rect,
            time: Some(frame_timer.elapsed_time()),
            predicted_dt: 1.0 / 60_f32,
            focused: self.focused,
            events,
            ..Default::default()
        }
    }

    pub fn poll_events(
        &mut self,
        clipboard: &dyn IClipboard,
        events_cursor: &mut EventsRingCursor,
        events_ring: &dyn IEventsRing,
    ) -> Vec<egui::Event> {
        let mut out = Vec::new();
        let iter = events_cursor.iter::<_, 512>(events_ring);
        for event in iter {
            self.process_event(clipboard, event, &mut out);
        }
        out
    }

    pub fn process_event(
        &mut self,
        clipboard: &dyn IClipboard,
        event: Event,
        out: &mut Vec<egui::Event>,
    ) {
        match event {
            Event::Window { win_event, .. } => match win_event {
                WindowEvent::FocusGained => {
                    self.focused = true;
                    out.push(egui::Event::WindowFocused(true));
                }
                WindowEvent::FocusLost => {
                    self.focused = false;
                    // Avoid sticky modifiers when focus is lost (egui clears its own copy too).
                    self.modifiers = egui::Modifiers::default();
                    out.push(egui::Event::WindowFocused(false));
                }
                WindowEvent::MouseLeave => {
                    self.pointer_pos_in_points = None;
                    out.push(egui::Event::PointerGone);
                }
                _ => {}
            },
            Event::KeyDown {
                keycode,
                scancode,
                keymod,
                repeat,
                ..
            } => {
                self.update_modifiers(keymod, out);

                // Clipboard shortcuts first. These are matched against the logical key, falling
                // back to the physical key for keyboard layouts without Latin characters.
                let key = keycode
                    .map(translate_key_code)
                    .or_else(|| scancode.map(translate_scancode_code))
                    .flatten();
                if let Some(active_key) = key {
                    if is_cut_command(self.modifiers, active_key) {
                        out.push(egui::Event::Cut);
                    } else if is_copy_command(self.modifiers, active_key) {
                        out.push(egui::Event::Copy);
                    } else if is_paste_command(self.modifiers, active_key) {
                        if let Some(text) = clipboard.get() {
                            let text = text.replace("\r\n", "\n");
                            if !text.is_empty() {
                                out.push(egui::Event::Paste(text));
                            }
                        } else if let Some((rgba, width, height)) = clipboard.get_image() {
                            out.push(egui::Event::PasteImage(std::sync::Arc::new(
                                egui::ColorImage::from_rgba_unmultiplied(
                                    [width as usize, height as usize],
                                    &rgba,
                                ),
                            )));
                        }
                    } else {
                        out.push(egui::Event::Key {
                            key: active_key,
                            physical_key: scancode.map(translate_scancode_code).flatten(),
                            pressed: true,
                            repeat,
                            modifiers: self.modifiers,
                        });
                    }
                }
            }
            Event::KeyUp {
                keycode,
                scancode,
                keymod,
                repeat,
                ..
            } => {
                self.update_modifiers(keymod, out);

                if let Some(key) = keycode.map(translate_key_code).flatten() {
                    let event = egui::Event::Key {
                        key,
                        physical_key: scancode.map(translate_scancode_code).flatten(),
                        pressed: false,
                        repeat,
                        modifiers: self.modifiers,
                    };

                    out.push(event);
                }
            }
            Event::TextEditing { .. } => {
                // IME editing is not supported.
            }
            Event::TextInput { text, .. } => {
                let is_cmd =
                    self.modifiers.ctrl || self.modifiers.command || self.modifiers.mac_cmd;
                if !text.is_empty() && !is_cmd && text.chars().all(is_printable_char) {
                    out.push(egui::Event::Text(text));
                }
            }
            Event::MouseMotion { x, y, .. } => {
                let pos = egui::Pos2::new(x / self.content_scale, y / self.content_scale);
                self.pointer_pos_in_points = Some(pos);
                out.push(egui::Event::PointerMoved(pos));
            }
            Event::MouseButtonDown {
                mouse_btn, x, y, ..
            } => {
                if let Some(button) = translate_mouse_button(mouse_btn) {
                    let pos = egui::Pos2::new(x / self.content_scale, y / self.content_scale);
                    self.pointer_pos_in_points = Some(pos);

                    // Middle-click pastes the PRIMARY selection on X11 and Wayland.
                    if button == egui::PointerButton::Middle
                        && let Some(text) = clipboard.get_primary_selection()
                        && !text.is_empty()
                    {
                        out.push(egui::Event::MiddleClickPaste { pos, text });
                    }

                    let event = egui::Event::PointerButton {
                        pos,
                        button,
                        pressed: true,
                        modifiers: self.modifiers,
                    };
                    out.push(event);
                }
            }
            Event::MouseButtonUp {
                mouse_btn, x, y, ..
            } => {
                if let Some(button) = translate_mouse_button(mouse_btn) {
                    let pos = egui::Pos2::new(x / self.content_scale, y / self.content_scale);
                    self.pointer_pos_in_points = Some(pos);
                    let event = egui::Event::PointerButton {
                        pos,
                        button,
                        pressed: false,
                        modifiers: self.modifiers,
                    };
                    out.push(event);
                }
            }
            Event::MouseWheel {
                x, y, direction, ..
            } => {
                let delta = if matches!(direction, MouseWheelDirection::Normal) {
                    egui::Vec2::new(x, y)
                } else {
                    egui::Vec2::new(-x, -y)
                };
                let event = egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: self.modifiers,
                };
                out.push(event);
            }
            Event::JoyAxisMotion { .. } => {}
            Event::JoyHatMotion { .. } => {}
            Event::JoyButtonDown { .. } => {}
            Event::JoyButtonUp { .. } => {}
            Event::JoyDeviceAdded { .. } => {}
            Event::JoyDeviceRemoved { .. } => {}
            Event::GamepadAxisMotion { .. } => {}
            Event::GamepadButtonDown { .. } => {}
            Event::GamepadButtonUp { .. } => {}
            Event::GamepadAdded { .. } => {}
            Event::GamepadRemoved { .. } => {}
            Event::GamepadRemapped { .. } => {}
            Event::GamepadTouchpadDown { .. } => {}
            Event::GamepadTouchpadMotion { .. } => {}
            Event::GamepadTouchpadUp { .. } => {}
            Event::FingerDown { .. } => {}
            Event::FingerUp { .. } => {}
            Event::FingerMotion { .. } => {}
            Event::FingerCanceled { .. } => {}
            Event::DollarRecord { .. } => {}
            Event::MultiGesture { .. } => {}
            Event::ClipboardUpdate { .. } => {}
            Event::DropFile { .. } => {}
            Event::DropText { .. } => {}
            Event::DropBegin { .. } => {}
            Event::DropComplete { .. } => {}
            Event::AudioDeviceAdded { .. } => {}
            Event::AudioDeviceRemoved { .. } => {}
            Event::PenProximityIn { .. } => {}
            Event::PenProximityOut { .. } => {}
            Event::PenDown { .. } => {}
            Event::PenUp { .. } => {}
            Event::PenMotion { .. } => {}
            Event::PenButtonUp { .. } => {}
            Event::PenButtonDown { .. } => {}
            Event::PenAxis { .. } => {}
            Event::RenderTargetsReset { .. } => {}
            Event::RenderDeviceReset { .. } => {}
            Event::Display { .. } => {}
            _ => {}
        }
    }

    fn update_modifiers(&mut self, keymod: Mod, out: &mut Vec<egui::Event>) {
        let new = translate_modifiers(keymod);
        if new != self.modifiers {
            self.modifiers = new;
            out.push(egui::Event::ModifiersChanged(new));
        }
    }
}

pub fn process_egui_output(
    output: egui::PlatformOutput,
    mouse: &dyn IMouse,
    clipboard: &dyn IClipboard,
    open_url: &dyn IOpenUrl,
    window: &dyn IWindow,
    wants_keyboard_input: bool,
) {
    for command in output.commands {
        match command {
            egui::OutputCommand::CopyText(text) => clipboard.set(&text),
            egui::OutputCommand::TextSelectionSettled(text) => {
                clipboard.set_primary_selection(&text);
            }
            egui::OutputCommand::CopyImage(color_image) => {
                let [w, h] = color_image.resolution();
                // `pixels` are premultiplied alpha; convert them back to straight RGBA so the
                // clipboard holds a conventional image.
                let rgba: Vec<u8> = color_image
                    .pixels()
                    .iter()
                    .flat_map(|c| c.to_srgba_unmultiplied())
                    .collect();
                let _ = clipboard.set_image(&rgba, w as u32, h as u32);
            }
            egui::OutputCommand::OpenUrl(open_url_command) => {
                open_url.open_url(&open_url_command.url);
            }
        }
    }

    // egui reports that it wants keyboard input while some widget has keyboard focus (e.g. a
    // `TextEdit`, or any other widget that consumes text). SDL only delivers text input events
    // while text input is active, so mirror egui's state onto the window's SDL text-input state,
    // toggling it only when it actually changes.
    if wants_keyboard_input != window.text_input_active() {
        if wants_keyboard_input {
            window.start_text_input();
        } else {
            window.stop_text_input();
        }
    }

    mouse.set_cursor(translate_cursor(output.cursor_icon));
}

fn translate_cursor(cursor_icon: egui::CursorIcon) -> Cursor {
    match cursor_icon {
        egui::CursorIcon::None => Cursor::No,

        egui::CursorIcon::Default
        | egui::CursorIcon::ContextMenu
        | egui::CursorIcon::Help
        | egui::CursorIcon::Grab
        | egui::CursorIcon::Grabbing
        | egui::CursorIcon::Move
        | egui::CursorIcon::Cell
        | egui::CursorIcon::Copy
        | egui::CursorIcon::Alias => Cursor::Arrow,

        egui::CursorIcon::PointingHand => Cursor::Hand,
        egui::CursorIcon::Text | egui::CursorIcon::VerticalText => Cursor::IBeam,
        egui::CursorIcon::Crosshair => Cursor::Crosshair,
        egui::CursorIcon::Wait => Cursor::Wait,
        egui::CursorIcon::Progress => Cursor::WaitArrow,

        egui::CursorIcon::NotAllowed | egui::CursorIcon::NoDrop => Cursor::No,

        egui::CursorIcon::ResizeHorizontal
        | egui::CursorIcon::ResizeEast
        | egui::CursorIcon::ResizeWest
        | egui::CursorIcon::ResizeColumn => Cursor::SizeWE,

        egui::CursorIcon::ResizeVertical
        | egui::CursorIcon::ResizeNorth
        | egui::CursorIcon::ResizeSouth
        | egui::CursorIcon::ResizeRow => Cursor::SizeNS,

        egui::CursorIcon::ResizeNeSw => Cursor::SizeNESW,
        egui::CursorIcon::ResizeNwSe => Cursor::SizeNWSE,

        egui::CursorIcon::ResizeSouthEast
        | egui::CursorIcon::ResizeSouthWest
        | egui::CursorIcon::ResizeNorthWest
        | egui::CursorIcon::ResizeNorthEast => Cursor::SizeAll,

        egui::CursorIcon::AllScroll | egui::CursorIcon::ZoomIn | egui::CursorIcon::ZoomOut => {
            Cursor::SizeAll
        }
    }
}

fn is_printable_char(chr: char) -> bool {
    let is_in_private_use_area = '\u{e000}' <= chr && chr <= '\u{f8ff}'
        || '\u{f0000}' <= chr && chr <= '\u{ffffd}'
        || '\u{100000}' <= chr && chr <= '\u{10fffd}';

    !is_in_private_use_area && !chr.is_ascii_control()
}

fn is_cut_command(modifiers: egui::Modifiers, keycode: egui::Key) -> bool {
    keycode == egui::Key::Cut
        || (modifiers.command_only() && keycode == egui::Key::X)
        || (cfg!(target_os = "windows") && modifiers.shift && keycode == egui::Key::Delete)
}

fn is_copy_command(modifiers: egui::Modifiers, keycode: egui::Key) -> bool {
    keycode == egui::Key::Copy
        || (modifiers.command_only() && keycode == egui::Key::C)
        || (cfg!(target_os = "windows") && modifiers.ctrl && keycode == egui::Key::Insert)
}

fn is_paste_command(modifiers: egui::Modifiers, keycode: egui::Key) -> bool {
    keycode == egui::Key::Paste
        || (modifiers.command_only() && keycode == egui::Key::V)
        || (cfg!(target_os = "windows") && modifiers.shift && keycode == egui::Key::Insert)
}

pub const fn translate_mouse_button(button: MouseButton) -> Option<egui::PointerButton> {
    let v = match button {
        MouseButton::Unknown => return None,
        MouseButton::Left => egui::PointerButton::Primary,
        MouseButton::Middle => egui::PointerButton::Middle,
        MouseButton::Right => egui::PointerButton::Secondary,
        MouseButton::X1 => egui::PointerButton::Extra1,
        MouseButton::X2 => egui::PointerButton::Extra2,
    };
    Some(v)
}

pub fn translate_modifiers(m: Mod) -> egui::Modifiers {
    let mac_cmd = if cfg!(any(target_os = "macos", target_os = "ios")) {
        m.contains(Mod::LGUIMOD) || m.contains(Mod::RGUIMOD)
    } else {
        false
    };

    let command = if cfg!(any(target_os = "macos", target_os = "ios")) {
        mac_cmd
    } else {
        m.contains(Mod::LCTRLMOD) || m.contains(Mod::RCTRLMOD)
    };

    egui::Modifiers {
        alt: m.contains(Mod::LALTMOD) || m.contains(Mod::RALTMOD),
        ctrl: m.contains(Mod::LCTRLMOD) || m.contains(Mod::RCTRLMOD),
        shift: m.contains(Mod::LSHIFTMOD) || m.contains(Mod::RSHIFTMOD),
        mac_cmd,
        command,
        ..Default::default()
    }
}

const fn keycode_table_index(key: Keycode) -> usize {
    let key = key as u32;
    let code = key & !(Keycode::ScancodeMask as u32);

    (code as usize)
        | if key & (Keycode::ScancodeMask as u32) != 0 {
            512
        } else {
            0
        }
}

const KEYCODE_TO_EGUI_KEY: [Option<egui::Key>; 1024] = {
    let mut table = [None; 1024];

    table[keycode_table_index(Keycode::Return)] = Some(egui::Key::Enter);
    table[keycode_table_index(Keycode::Escape)] = Some(egui::Key::Escape);
    table[keycode_table_index(Keycode::Backspace)] = Some(egui::Key::Backspace);
    table[keycode_table_index(Keycode::Tab)] = Some(egui::Key::Tab);
    table[keycode_table_index(Keycode::Space)] = Some(egui::Key::Space);
    table[keycode_table_index(Keycode::Exclaim)] = Some(egui::Key::Exclamationmark);
    table[keycode_table_index(Keycode::Apostrophe)] = Some(egui::Key::Quote);
    table[keycode_table_index(Keycode::Plus)] = Some(egui::Key::Plus);
    table[keycode_table_index(Keycode::Comma)] = Some(egui::Key::Comma);
    table[keycode_table_index(Keycode::Minus)] = Some(egui::Key::Minus);
    table[keycode_table_index(Keycode::Period)] = Some(egui::Key::Period);
    table[keycode_table_index(Keycode::Slash)] = Some(egui::Key::Slash);
    table[keycode_table_index(Keycode::_0)] = Some(egui::Key::Num0);
    table[keycode_table_index(Keycode::_1)] = Some(egui::Key::Num1);
    table[keycode_table_index(Keycode::_2)] = Some(egui::Key::Num2);
    table[keycode_table_index(Keycode::_3)] = Some(egui::Key::Num3);
    table[keycode_table_index(Keycode::_4)] = Some(egui::Key::Num4);
    table[keycode_table_index(Keycode::_5)] = Some(egui::Key::Num5);
    table[keycode_table_index(Keycode::_6)] = Some(egui::Key::Num6);
    table[keycode_table_index(Keycode::_7)] = Some(egui::Key::Num7);
    table[keycode_table_index(Keycode::_8)] = Some(egui::Key::Num8);
    table[keycode_table_index(Keycode::_9)] = Some(egui::Key::Num9);
    table[keycode_table_index(Keycode::Colon)] = Some(egui::Key::Colon);
    table[keycode_table_index(Keycode::Semicolon)] = Some(egui::Key::Semicolon);
    table[keycode_table_index(Keycode::Equals)] = Some(egui::Key::Equals);
    table[keycode_table_index(Keycode::Question)] = Some(egui::Key::Questionmark);
    table[keycode_table_index(Keycode::LeftBracket)] = Some(egui::Key::OpenBracket);
    table[keycode_table_index(Keycode::Backslash)] = Some(egui::Key::Backslash);
    table[keycode_table_index(Keycode::RightBracket)] = Some(egui::Key::CloseBracket);
    table[keycode_table_index(Keycode::Grave)] = Some(egui::Key::Backtick);
    table[keycode_table_index(Keycode::A)] = Some(egui::Key::A);
    table[keycode_table_index(Keycode::B)] = Some(egui::Key::B);
    table[keycode_table_index(Keycode::C)] = Some(egui::Key::C);
    table[keycode_table_index(Keycode::D)] = Some(egui::Key::D);
    table[keycode_table_index(Keycode::E)] = Some(egui::Key::E);
    table[keycode_table_index(Keycode::F)] = Some(egui::Key::F);
    table[keycode_table_index(Keycode::G)] = Some(egui::Key::G);
    table[keycode_table_index(Keycode::H)] = Some(egui::Key::H);
    table[keycode_table_index(Keycode::I)] = Some(egui::Key::I);
    table[keycode_table_index(Keycode::J)] = Some(egui::Key::J);
    table[keycode_table_index(Keycode::K)] = Some(egui::Key::K);
    table[keycode_table_index(Keycode::L)] = Some(egui::Key::L);
    table[keycode_table_index(Keycode::M)] = Some(egui::Key::M);
    table[keycode_table_index(Keycode::N)] = Some(egui::Key::N);
    table[keycode_table_index(Keycode::O)] = Some(egui::Key::O);
    table[keycode_table_index(Keycode::P)] = Some(egui::Key::P);
    table[keycode_table_index(Keycode::Q)] = Some(egui::Key::Q);
    table[keycode_table_index(Keycode::R)] = Some(egui::Key::R);
    table[keycode_table_index(Keycode::S)] = Some(egui::Key::S);
    table[keycode_table_index(Keycode::T)] = Some(egui::Key::T);
    table[keycode_table_index(Keycode::U)] = Some(egui::Key::U);
    table[keycode_table_index(Keycode::V)] = Some(egui::Key::V);
    table[keycode_table_index(Keycode::W)] = Some(egui::Key::W);
    table[keycode_table_index(Keycode::X)] = Some(egui::Key::X);
    table[keycode_table_index(Keycode::Y)] = Some(egui::Key::Y);
    table[keycode_table_index(Keycode::Z)] = Some(egui::Key::Z);
    table[keycode_table_index(Keycode::LeftBrace)] = Some(egui::Key::OpenCurlyBracket);
    table[keycode_table_index(Keycode::Pipe)] = Some(egui::Key::Pipe);
    table[keycode_table_index(Keycode::RightBrace)] = Some(egui::Key::CloseCurlyBracket);
    table[keycode_table_index(Keycode::Delete)] = Some(egui::Key::Delete);
    table[keycode_table_index(Keycode::F1)] = Some(egui::Key::F1);
    table[keycode_table_index(Keycode::F2)] = Some(egui::Key::F2);
    table[keycode_table_index(Keycode::F3)] = Some(egui::Key::F3);
    table[keycode_table_index(Keycode::F4)] = Some(egui::Key::F4);
    table[keycode_table_index(Keycode::F5)] = Some(egui::Key::F5);
    table[keycode_table_index(Keycode::F6)] = Some(egui::Key::F6);
    table[keycode_table_index(Keycode::F7)] = Some(egui::Key::F7);
    table[keycode_table_index(Keycode::F8)] = Some(egui::Key::F8);
    table[keycode_table_index(Keycode::F9)] = Some(egui::Key::F9);
    table[keycode_table_index(Keycode::F10)] = Some(egui::Key::F10);
    table[keycode_table_index(Keycode::F11)] = Some(egui::Key::F11);
    table[keycode_table_index(Keycode::F12)] = Some(egui::Key::F12);
    table[keycode_table_index(Keycode::F13)] = Some(egui::Key::F13);
    table[keycode_table_index(Keycode::F14)] = Some(egui::Key::F14);
    table[keycode_table_index(Keycode::F15)] = Some(egui::Key::F15);
    table[keycode_table_index(Keycode::F16)] = Some(egui::Key::F16);
    table[keycode_table_index(Keycode::F17)] = Some(egui::Key::F17);
    table[keycode_table_index(Keycode::F18)] = Some(egui::Key::F18);
    table[keycode_table_index(Keycode::F19)] = Some(egui::Key::F19);
    table[keycode_table_index(Keycode::F20)] = Some(egui::Key::F20);
    table[keycode_table_index(Keycode::F21)] = Some(egui::Key::F21);
    table[keycode_table_index(Keycode::F22)] = Some(egui::Key::F22);
    table[keycode_table_index(Keycode::F23)] = Some(egui::Key::F23);
    table[keycode_table_index(Keycode::F24)] = Some(egui::Key::F24);
    table[keycode_table_index(Keycode::Insert)] = Some(egui::Key::Insert);
    table[keycode_table_index(Keycode::Home)] = Some(egui::Key::Home);
    table[keycode_table_index(Keycode::PageUp)] = Some(egui::Key::PageUp);
    table[keycode_table_index(Keycode::End)] = Some(egui::Key::End);
    table[keycode_table_index(Keycode::PageDown)] = Some(egui::Key::PageDown);
    table[keycode_table_index(Keycode::Right)] = Some(egui::Key::ArrowRight);
    table[keycode_table_index(Keycode::Left)] = Some(egui::Key::ArrowLeft);
    table[keycode_table_index(Keycode::Down)] = Some(egui::Key::ArrowDown);
    table[keycode_table_index(Keycode::Up)] = Some(egui::Key::ArrowUp);
    table[keycode_table_index(Keycode::Cut)] = Some(egui::Key::Cut);
    table[keycode_table_index(Keycode::Copy)] = Some(egui::Key::Copy);
    table[keycode_table_index(Keycode::Paste)] = Some(egui::Key::Paste);
    table[keycode_table_index(Keycode::LCtrl)] = Some(egui::Key::ControlLeft);
    table[keycode_table_index(Keycode::LShift)] = Some(egui::Key::ShiftLeft);
    table[keycode_table_index(Keycode::LAlt)] = Some(egui::Key::AltLeft);
    table[keycode_table_index(Keycode::LGui)] = Some(egui::Key::SuperLeft);
    table[keycode_table_index(Keycode::RCtrl)] = Some(egui::Key::ControlRight);
    table[keycode_table_index(Keycode::RShift)] = Some(egui::Key::ShiftRight);
    table[keycode_table_index(Keycode::RAlt)] = Some(egui::Key::AltRight);
    table[keycode_table_index(Keycode::RGui)] = Some(egui::Key::SuperRight);
    table[keycode_table_index(Keycode::KpEnter)] = Some(egui::Key::Enter);
    table[keycode_table_index(Keycode::KpBackspace)] = Some(egui::Key::Backspace);
    table[keycode_table_index(Keycode::KpTab)] = Some(egui::Key::Tab);
    table[keycode_table_index(Keycode::KpSpace)] = Some(egui::Key::Space);
    table[keycode_table_index(Keycode::KpExclam)] = Some(egui::Key::Exclamationmark);
    table[keycode_table_index(Keycode::KpPlus)] = Some(egui::Key::Plus);
    table[keycode_table_index(Keycode::KpComma)] = Some(egui::Key::Comma);
    table[keycode_table_index(Keycode::KpMinus)] = Some(egui::Key::Minus);
    table[keycode_table_index(Keycode::KpPeriod)] = Some(egui::Key::Period);
    table[keycode_table_index(Keycode::KpDecimal)] = Some(egui::Key::Period);
    table[keycode_table_index(Keycode::KpDivide)] = Some(egui::Key::Slash);
    table[keycode_table_index(Keycode::Kp0)] = Some(egui::Key::Num0);
    table[keycode_table_index(Keycode::Kp1)] = Some(egui::Key::Num1);
    table[keycode_table_index(Keycode::Kp2)] = Some(egui::Key::Num2);
    table[keycode_table_index(Keycode::Kp3)] = Some(egui::Key::Num3);
    table[keycode_table_index(Keycode::Kp4)] = Some(egui::Key::Num4);
    table[keycode_table_index(Keycode::Kp5)] = Some(egui::Key::Num5);
    table[keycode_table_index(Keycode::Kp6)] = Some(egui::Key::Num6);
    table[keycode_table_index(Keycode::Kp7)] = Some(egui::Key::Num7);
    table[keycode_table_index(Keycode::Kp8)] = Some(egui::Key::Num8);
    table[keycode_table_index(Keycode::Kp9)] = Some(egui::Key::Num9);
    table[keycode_table_index(Keycode::KpColon)] = Some(egui::Key::Colon);
    table[keycode_table_index(Keycode::KpEquals)] = Some(egui::Key::Equals);
    table[keycode_table_index(Keycode::KpEqualsAs400)] = Some(egui::Key::Equals);
    table[keycode_table_index(Keycode::KpA)] = Some(egui::Key::A);
    table[keycode_table_index(Keycode::KpB)] = Some(egui::Key::B);
    table[keycode_table_index(Keycode::KpC)] = Some(egui::Key::C);
    table[keycode_table_index(Keycode::KpD)] = Some(egui::Key::D);
    table[keycode_table_index(Keycode::KpE)] = Some(egui::Key::E);
    table[keycode_table_index(Keycode::KpF)] = Some(egui::Key::F);
    table[keycode_table_index(Keycode::KpLeftBrace)] = Some(egui::Key::OpenCurlyBracket);
    table[keycode_table_index(Keycode::KpVerticalBar)] = Some(egui::Key::Pipe);
    table[keycode_table_index(Keycode::KpDblVerticalBar)] = Some(egui::Key::Pipe);
    table[keycode_table_index(Keycode::KpRightBrace)] = Some(egui::Key::CloseCurlyBracket);
    table[keycode_table_index(Keycode::Prior)] = Some(egui::Key::PageUp);
    table[keycode_table_index(Keycode::Return2)] = Some(egui::Key::Enter);
    table[keycode_table_index(Keycode::AcBack)] = Some(egui::Key::BrowserBack);

    table
};

pub fn translate_key_code(key: Keycode) -> Option<egui::Key> {
    KEYCODE_TO_EGUI_KEY[keycode_table_index(key)]
}

const SCANCODE_TO_EGUI_KEY: [Option<egui::Key>; 512] = {
    let mut table = [None; 512];

    table[Scancode::A as usize] = Some(egui::Key::A);
    table[Scancode::B as usize] = Some(egui::Key::B);
    table[Scancode::C as usize] = Some(egui::Key::C);
    table[Scancode::D as usize] = Some(egui::Key::D);
    table[Scancode::E as usize] = Some(egui::Key::E);
    table[Scancode::F as usize] = Some(egui::Key::F);
    table[Scancode::G as usize] = Some(egui::Key::G);
    table[Scancode::H as usize] = Some(egui::Key::H);
    table[Scancode::I as usize] = Some(egui::Key::I);
    table[Scancode::J as usize] = Some(egui::Key::J);
    table[Scancode::K as usize] = Some(egui::Key::K);
    table[Scancode::L as usize] = Some(egui::Key::L);
    table[Scancode::M as usize] = Some(egui::Key::M);
    table[Scancode::N as usize] = Some(egui::Key::N);
    table[Scancode::O as usize] = Some(egui::Key::O);
    table[Scancode::P as usize] = Some(egui::Key::P);
    table[Scancode::Q as usize] = Some(egui::Key::Q);
    table[Scancode::R as usize] = Some(egui::Key::R);
    table[Scancode::S as usize] = Some(egui::Key::S);
    table[Scancode::T as usize] = Some(egui::Key::T);
    table[Scancode::U as usize] = Some(egui::Key::U);
    table[Scancode::V as usize] = Some(egui::Key::V);
    table[Scancode::W as usize] = Some(egui::Key::W);
    table[Scancode::X as usize] = Some(egui::Key::X);
    table[Scancode::Y as usize] = Some(egui::Key::Y);
    table[Scancode::Z as usize] = Some(egui::Key::Z);
    table[Scancode::_1 as usize] = Some(egui::Key::Num1);
    table[Scancode::_2 as usize] = Some(egui::Key::Num2);
    table[Scancode::_3 as usize] = Some(egui::Key::Num3);
    table[Scancode::_4 as usize] = Some(egui::Key::Num4);
    table[Scancode::_5 as usize] = Some(egui::Key::Num5);
    table[Scancode::_6 as usize] = Some(egui::Key::Num6);
    table[Scancode::_7 as usize] = Some(egui::Key::Num7);
    table[Scancode::_8 as usize] = Some(egui::Key::Num8);
    table[Scancode::_9 as usize] = Some(egui::Key::Num9);
    table[Scancode::_0 as usize] = Some(egui::Key::Num0);
    table[Scancode::Return as usize] = Some(egui::Key::Enter);
    table[Scancode::Escape as usize] = Some(egui::Key::Escape);
    table[Scancode::Backspace as usize] = Some(egui::Key::Backspace);
    table[Scancode::Tab as usize] = Some(egui::Key::Tab);
    table[Scancode::Space as usize] = Some(egui::Key::Space);
    table[Scancode::Minus as usize] = Some(egui::Key::Minus);
    table[Scancode::Equals as usize] = Some(egui::Key::Equals);
    table[Scancode::LeftBracket as usize] = Some(egui::Key::OpenBracket);
    table[Scancode::RightBracket as usize] = Some(egui::Key::CloseBracket);
    table[Scancode::Backslash as usize] = Some(egui::Key::Backslash);
    table[Scancode::Semicolon as usize] = Some(egui::Key::Semicolon);
    table[Scancode::Apostrophe as usize] = Some(egui::Key::Quote);
    table[Scancode::Grave as usize] = Some(egui::Key::Backtick);
    table[Scancode::Comma as usize] = Some(egui::Key::Comma);
    table[Scancode::Period as usize] = Some(egui::Key::Period);
    table[Scancode::Slash as usize] = Some(egui::Key::Slash);
    table[Scancode::F1 as usize] = Some(egui::Key::F1);
    table[Scancode::F2 as usize] = Some(egui::Key::F2);
    table[Scancode::F3 as usize] = Some(egui::Key::F3);
    table[Scancode::F4 as usize] = Some(egui::Key::F4);
    table[Scancode::F5 as usize] = Some(egui::Key::F5);
    table[Scancode::F6 as usize] = Some(egui::Key::F6);
    table[Scancode::F7 as usize] = Some(egui::Key::F7);
    table[Scancode::F8 as usize] = Some(egui::Key::F8);
    table[Scancode::F9 as usize] = Some(egui::Key::F9);
    table[Scancode::F10 as usize] = Some(egui::Key::F10);
    table[Scancode::F11 as usize] = Some(egui::Key::F11);
    table[Scancode::F12 as usize] = Some(egui::Key::F12);
    table[Scancode::Insert as usize] = Some(egui::Key::Insert);
    table[Scancode::Home as usize] = Some(egui::Key::Home);
    table[Scancode::PageUp as usize] = Some(egui::Key::PageUp);
    table[Scancode::Delete as usize] = Some(egui::Key::Delete);
    table[Scancode::End as usize] = Some(egui::Key::End);
    table[Scancode::PageDown as usize] = Some(egui::Key::PageDown);
    table[Scancode::Right as usize] = Some(egui::Key::ArrowRight);
    table[Scancode::Left as usize] = Some(egui::Key::ArrowLeft);
    table[Scancode::Down as usize] = Some(egui::Key::ArrowDown);
    table[Scancode::Up as usize] = Some(egui::Key::ArrowUp);
    table[Scancode::KpDivide as usize] = Some(egui::Key::Slash);
    table[Scancode::KpMinus as usize] = Some(egui::Key::Minus);
    table[Scancode::KpPlus as usize] = Some(egui::Key::Plus);
    table[Scancode::KpEnter as usize] = Some(egui::Key::Enter);
    table[Scancode::Kp1 as usize] = Some(egui::Key::Num1);
    table[Scancode::Kp2 as usize] = Some(egui::Key::Num2);
    table[Scancode::Kp3 as usize] = Some(egui::Key::Num3);
    table[Scancode::Kp4 as usize] = Some(egui::Key::Num4);
    table[Scancode::Kp5 as usize] = Some(egui::Key::Num5);
    table[Scancode::Kp6 as usize] = Some(egui::Key::Num6);
    table[Scancode::Kp7 as usize] = Some(egui::Key::Num7);
    table[Scancode::Kp8 as usize] = Some(egui::Key::Num8);
    table[Scancode::Kp9 as usize] = Some(egui::Key::Num9);
    table[Scancode::Kp0 as usize] = Some(egui::Key::Num0);
    table[Scancode::KpPeriod as usize] = Some(egui::Key::Period);
    table[Scancode::NonUsBackslash as usize] = Some(egui::Key::IntlBackslash);
    table[Scancode::KpEquals as usize] = Some(egui::Key::Equals);
    table[Scancode::F13 as usize] = Some(egui::Key::F13);
    table[Scancode::F14 as usize] = Some(egui::Key::F14);
    table[Scancode::F15 as usize] = Some(egui::Key::F15);
    table[Scancode::F16 as usize] = Some(egui::Key::F16);
    table[Scancode::F17 as usize] = Some(egui::Key::F17);
    table[Scancode::F18 as usize] = Some(egui::Key::F18);
    table[Scancode::F19 as usize] = Some(egui::Key::F19);
    table[Scancode::F20 as usize] = Some(egui::Key::F20);
    table[Scancode::F21 as usize] = Some(egui::Key::F21);
    table[Scancode::F22 as usize] = Some(egui::Key::F22);
    table[Scancode::F23 as usize] = Some(egui::Key::F23);
    table[Scancode::F24 as usize] = Some(egui::Key::F24);
    table[Scancode::Cut as usize] = Some(egui::Key::Cut);
    table[Scancode::Copy as usize] = Some(egui::Key::Copy);
    table[Scancode::Paste as usize] = Some(egui::Key::Paste);
    table[Scancode::KpComma as usize] = Some(egui::Key::Comma);
    table[Scancode::KpEqualsAs400 as usize] = Some(egui::Key::Equals);
    table[Scancode::Prior as usize] = Some(egui::Key::PageUp);
    table[Scancode::Return2 as usize] = Some(egui::Key::Enter);
    table[Scancode::KpLeftBrace as usize] = Some(egui::Key::OpenCurlyBracket);
    table[Scancode::KpRightBrace as usize] = Some(egui::Key::CloseCurlyBracket);
    table[Scancode::KpTab as usize] = Some(egui::Key::Tab);
    table[Scancode::KpBackspace as usize] = Some(egui::Key::Backspace);
    table[Scancode::KpA as usize] = Some(egui::Key::A);
    table[Scancode::KpB as usize] = Some(egui::Key::B);
    table[Scancode::KpC as usize] = Some(egui::Key::C);
    table[Scancode::KpD as usize] = Some(egui::Key::D);
    table[Scancode::KpE as usize] = Some(egui::Key::E);
    table[Scancode::KpF as usize] = Some(egui::Key::F);
    table[Scancode::KpVerticalBar as usize] = Some(egui::Key::Pipe);
    table[Scancode::KpDblVerticalBar as usize] = Some(egui::Key::Pipe);
    table[Scancode::KpColon as usize] = Some(egui::Key::Colon);
    table[Scancode::KpSpace as usize] = Some(egui::Key::Space);
    table[Scancode::KpExclam as usize] = Some(egui::Key::Exclamationmark);
    table[Scancode::KpDecimal as usize] = Some(egui::Key::Period);
    table[Scancode::LCtrl as usize] = Some(egui::Key::ControlLeft);
    table[Scancode::LShift as usize] = Some(egui::Key::ShiftLeft);
    table[Scancode::LAlt as usize] = Some(egui::Key::AltLeft);
    table[Scancode::LGui as usize] = Some(egui::Key::SuperLeft);
    table[Scancode::RCtrl as usize] = Some(egui::Key::ControlRight);
    table[Scancode::RShift as usize] = Some(egui::Key::ShiftRight);
    table[Scancode::RAlt as usize] = Some(egui::Key::AltRight);
    table[Scancode::RGui as usize] = Some(egui::Key::SuperRight);
    table[Scancode::AcBack as usize] = Some(egui::Key::BrowserBack);

    table
};

pub const fn translate_scancode_code(key: Scancode) -> Option<egui::Key> {
    if key as usize >= SCANCODE_TO_EGUI_KEY.len() {
        return None;
    }
    SCANCODE_TO_EGUI_KEY[key as usize]
}
