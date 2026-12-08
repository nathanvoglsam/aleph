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

use std::marker::PhantomData;
use std::sync::Arc;

use api::platform::IOpenUrl;
use sdl3::Sdl;

///
/// Object that provides implementation of `IOpenUrl`
///
pub struct OpenUrl(PhantomData<*const ()>);

impl OpenUrl {
    pub(crate) fn new(_sdl: &Sdl) -> Arc<Self> {
        // The sdl parameter is unused, but we require the caller to pass it since Sdl is pinned
        // to the main thread. It is not possible to create an Sdl object on any other thread.
        //
        // By requiring the caller pass the 'Sdl' reference we ensure that this object is only
        // created on the main thread without any runtime checks.
        Arc::new(Self(Default::default()))
    }
}

impl IOpenUrl for OpenUrl {
    fn open_url(&self, url: &str) {
        // There is no way to tell if the system successfully opened the URL; an `Ok` only
        // means something was launched to try to handle it, so we ignore the result.
        let _ = sdl3::url::open_url(url);
    }
}
