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

use std::ffi::c_void;
use std::sync::Arc;

use api::platform::IClipboard;

///
/// Object that provides implementation of `IClipboard`
///
pub struct Clipboard {
    /// The `sdl3` crate's safe clipboard wrapper. Holding a `VideoSubsystem`, it is `!Send` and
    /// `!Sync`, which keeps this object bound to the main thread like the raw SDL clipboard calls
    /// it wraps.
    clipboard: sdl3::clipboard::ClipboardUtil,
}

impl Clipboard {
    pub(crate) fn new(clipboard: sdl3::clipboard::ClipboardUtil) -> Arc<Self> {
        Arc::new(Self { clipboard })
    }
}

impl IClipboard for Clipboard {
    fn has(&self) -> bool {
        self.clipboard.has_clipboard_text()
    }

    fn get(&self) -> Option<String> {
        self.clipboard.clipboard_text().ok()
    }

    fn set(&self, value: &str) {
        let _ = self.clipboard.set_clipboard_text(value);
    }

    fn get_primary_selection(&self) -> Option<String> {
        self.clipboard.primary_selection_text().ok()
    }

    fn set_primary_selection(&self, value: &str) {
        let _ = self.clipboard.set_primary_selection_text(value);
    }

    fn set_image(&self, rgba: &[u8], width: u32, height: u32) -> bool {
        let expected = width as usize * height as usize * 4;
        if rgba.len() != expected {
            return false;
        }

        let bmp = encode_bmp(rgba, width, height);
        let data = Box::new(ClipboardImageData { bmp });
        let userdata = Box::into_raw(data) as *mut c_void;

        // Offer both the standard and the legacy X11 BMP mime types so as many targets as possible
        // recognize the image.
        const MIME_TYPES: [*const i8; 2] = [c"image/bmp".as_ptr(), c"image/x-bmp".as_ptr()];

        // Safety: The callbacks are plain `extern "C"` functions with no captured state. `userdata`
        //         points at a `Box<ClipboardImageData>` that we leaked above, and
        //         `clipboard_cleanup` frees it. This function must only be called on the main
        //         thread, matching SDL's documented thread-safety requirements.
        unsafe {
            let ok = sdl3::sys::clipboard::SDL_SetClipboardData(
                Some(clipboard_image_data_callback),
                Some(clipboard_image_cleanup_callback),
                userdata,
                MIME_TYPES.as_ptr(),
                MIME_TYPES.len(),
            );

            if !ok {
                // SDL rejected our data; free the leaked box ourselves.
                let _ = Box::from_raw(userdata as *mut ClipboardImageData);
            }

            ok
        }
    }

    fn get_image(&self) -> Option<(Vec<u8>, u32, u32)> {
        // Safety: These functions are only safe to call from the main thread. We enforce that via
        //         an unsafe constructor and denying Send+Sync on the Clipboard object.
        unsafe {
            let bmp = c"image/bmp";
            let bmp_legacy = c"image/x-bmp";

            let (buf, size) = if sdl3::sys::clipboard::SDL_HasClipboardData(bmp.as_ptr()) {
                let mut size = 0usize;
                let buf = sdl3::sys::clipboard::SDL_GetClipboardData(bmp.as_ptr(), &mut size);
                (buf, size)
            } else if sdl3::sys::clipboard::SDL_HasClipboardData(bmp_legacy.as_ptr()) {
                let mut size = 0usize;
                let buf =
                    sdl3::sys::clipboard::SDL_GetClipboardData(bmp_legacy.as_ptr(), &mut size);
                (buf, size)
            } else {
                return None;
            };

            if buf.is_null() || size == 0 {
                return None;
            }

            let slice = std::slice::from_raw_parts(buf as *const u8, size);
            let result = decode_bmp(slice);

            sdl3::sys::stdinc::SDL_free(buf);

            result
        }
    }
}

struct ClipboardImageData {
    bmp: Vec<u8>,
}

/// Encode straight RGBA8 pixels as an uncompressed 32-bpp bottom-up BMP (`BI_BITFIELDS`) with an
/// explicit alpha channel mask.
fn encode_bmp(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let row_size = width as usize * 4;
    let pixel_data_size = row_size * height as usize;
    let header_size = 14 + 40 + 16; // file header + info header + bitfield masks
    let file_size = header_size + pixel_data_size;

    let mut buf = Vec::with_capacity(file_size);

    // BITMAPFILEHEADER
    buf.extend_from_slice(b"BM");
    buf.extend_from_slice(&(file_size as u32).to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes()); // reserved
    buf.extend_from_slice(&(header_size as u32).to_le_bytes()); // pixel data offset

    // BITMAPINFOHEADER
    buf.extend_from_slice(&40u32.to_le_bytes()); // header size
    buf.extend_from_slice(&(width as i32).to_le_bytes());
    buf.extend_from_slice(&(height as i32).to_le_bytes()); // positive = bottom-up
    buf.extend_from_slice(&1u16.to_le_bytes()); // planes
    buf.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
    buf.extend_from_slice(&3u32.to_le_bytes()); // BI_BITFIELDS
    buf.extend_from_slice(&(pixel_data_size as u32).to_le_bytes()); // image size
    buf.extend_from_slice(&0i32.to_le_bytes()); // x pixels per meter
    buf.extend_from_slice(&0i32.to_le_bytes()); // y pixels per meter
    buf.extend_from_slice(&0u32.to_le_bytes()); // colors used
    buf.extend_from_slice(&0u32.to_le_bytes()); // important colors

    // Channel bit masks: R, G, B, A.
    buf.extend_from_slice(&0x00FF0000u32.to_le_bytes());
    buf.extend_from_slice(&0x0000FF00u32.to_le_bytes());
    buf.extend_from_slice(&0x000000FFu32.to_le_bytes());
    buf.extend_from_slice(&0xFF000000u32.to_le_bytes());

    // Pixel data, bottom-up, stored as BGR(A).
    for y in (0..height).rev() {
        let start = y as usize * row_size;
        let row = &rgba[start..start + row_size];
        for px in row.chunks_exact(4) {
            buf.push(px[2]); // B
            buf.push(px[1]); // G
            buf.push(px[0]); // R
            buf.push(px[3]); // A
        }
    }

    buf
}

/// Decode an uncompressed 24- or 32-bpp BMP into straight RGBA8 pixels.
fn decode_bmp(data: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    if data.len() < 54 || &data[0..2] != b"BM" {
        return None;
    }

    let pixel_offset = u32::from_le_bytes(data[10..14].try_into().ok()?) as usize;
    let header_size = u32::from_le_bytes(data[14..18].try_into().ok()?) as usize;
    if header_size < 40 || data.len() < 14 + header_size {
        return None;
    }

    let width = i32::from_le_bytes(data[18..22].try_into().ok()?);
    let height = i32::from_le_bytes(data[22..26].try_into().ok()?);
    let bpp = u16::from_le_bytes(data[28..30].try_into().ok()?);
    let compression = u32::from_le_bytes(data[30..34].try_into().ok()?);

    let top_down = height < 0;
    let width = width.unsigned_abs();
    let height = height.unsigned_abs();
    if width == 0 || height == 0 {
        return None;
    }

    // Only uncompressed 24/32-bpp bitmaps are supported.
    if (compression != 0 && compression != 3) || (bpp != 24 && bpp != 32) {
        return None;
    }

    let bytes_per_pixel = (bpp / 8) as usize;
    let row_stride = (width as usize * bytes_per_pixel + 3) & !3; // rows padded to 4 bytes
    let data_size = row_stride * height as usize;
    let pixels = data.get(pixel_offset..pixel_offset + data_size)?;

    let mut rgba = vec![0u8; width as usize * height as usize * 4];

    for y in 0..height as usize {
        let src_y = if top_down { y } else { height as usize - 1 - y };
        let src_row = &pixels[src_y * row_stride..(src_y + 1) * row_stride];
        let dst_row = &mut rgba[y * width as usize * 4..(y + 1) * width as usize * 4];
        for x in 0..width as usize {
            let src = &src_row[x * bytes_per_pixel..(x + 1) * bytes_per_pixel];
            let alpha = if bytes_per_pixel == 4 { src[3] } else { 255 };
            dst_row[x * 4] = src[2]; // R
            dst_row[x * 4 + 1] = src[1]; // G
            dst_row[x * 4 + 2] = src[0]; // B
            dst_row[x * 4 + 3] = alpha; // A
        }
    }

    Some((rgba, width, height))
}

/// SDL clipboard data-provider callback. Returns the BMP bytes for the offered mime type.
unsafe extern "C" fn clipboard_image_data_callback(
    userdata: *mut c_void,
    _mime_type: *const i8,
    size: *mut usize,
) -> *const c_void {
    // Safety: `userdata` is the pointer we handed to `SDL_SetClipboardData`, which points at a
    //         leaked `Box<ClipboardImageData>` that remains valid until the cleanup callback runs.
    if userdata.is_null() {
        return std::ptr::null();
    }

    let data = unsafe { &*(userdata as *const ClipboardImageData) };
    if !size.is_null() {
        // Safety: `size` is a valid out-pointer provided by SDL.
        unsafe { *size = data.bmp.len() };
    }
    data.bmp.as_ptr() as *const c_void
}

/// SDL clipboard cleanup callback. Frees the box we leaked in `set_image`.
unsafe extern "C" fn clipboard_image_cleanup_callback(userdata: *mut c_void) {
    if !userdata.is_null() {
        // Safety: `userdata` is the pointer we handed to `SDL_SetClipboardData`, which points at a
        //         leaked `Box<ClipboardImageData>`.
        unsafe { drop(Box::from_raw(userdata as *mut ClipboardImageData)) };
    }
}
