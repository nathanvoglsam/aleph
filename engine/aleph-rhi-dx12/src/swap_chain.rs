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

use std::any::TypeId;
use std::mem::{ManuallyDrop, size_of};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use aleph_alloc::blink_alloc::{Blink, BlinkAlloc};
use aleph_alloc::instrumentation::IAllocationCategory;
use aleph_alloc::polyfills::drain::drain_vec;
use aleph_object_system::{ArcObject, Object};
use aleph_rhi_api::*;
use aleph_rhi_impl_utils::owned_desc::OwnedTextureDesc;
use aleph_rhi_impl_utils::{
    Rhi, RhiRoot, abort_on_unwind, manually_drop, try_clone_value_into_slot,
};
use parking_lot::Mutex;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::IUnknown;

use crate::device::Device;
use crate::internal::set_name;
use crate::surface::Surface;
use crate::swap_image::SwapImage;
use crate::texture::{ImageViewObject, Texture};

pub struct SwapChain {
    pub(crate) this: Weak<Self>,
    pub(crate) device: Arc<Device>,
    pub(crate) surface: Arc<Surface>,
    pub(crate) swap_chain: IDXGISwapChain4,
    pub(crate) queue_support: QueueType,
    pub(crate) inner: Mutex<SwapChainState>,
    pub(crate) acquired: AtomicBool,
}

impl IGetPlatformInterface for SwapChain {
    unsafe fn __query_platform_interface(&self, target: TypeId, out: *mut ()) -> Option<()> {
        unsafe { try_clone_value_into_slot::<IDXGISwapChain4>(&self.swap_chain, out, target) }
    }
}

pub struct SwapChainState {
    pub config: SwapChainConfiguration,
    pub textures: Vec<Arc<Object<Texture>>, RhiRoot>,
    pub dxgi_format: DXGI_FORMAT,
    pub dxgi_flags: DXGI_SWAP_CHAIN_FLAG,
}

impl SwapChain {
    pub unsafe fn recreate_swap_images(
        &self,
        state: &mut SwapChainState,
        count: u32,
    ) -> windows::core::Result<()> {
        use ResourceUsageFlags as F;
        state.textures.clear();
        for i in 0..count {
            let resource = unsafe { self.swap_chain.GetBuffer::<ID3D12Resource>(i)? };
            set_name(&resource, &format!("SwapImage-{i}"))?;
            let desc = TextureDesc {
                width: state.config.width,
                height: state.config.height,
                depth: 1,
                format: state.config.format,
                dimension: TextureDimension::Texture2D,
                clear_value: None,
                array_size: 1,
                mip_levels: 1,
                sample_count: 1,
                sample_quality: 0,
                usage: F::RENDER_TARGET,
                name: None,
            };
            let dxgi_format = state.dxgi_format;
            let image_views = BlinkAlloc::with_chunk_size_in(
                size_of::<ImageViewObject>() * 8,
                RhiRoot::default(),
            );
            let image_views = Blink::new_in(image_views);
            let texture = Texture {
                device: self.device.clone(),
                id: self.device.object_counter.next_texture(),
                allocation: None,
                resource: ManuallyDrop::new(resource),
                desc: OwnedTextureDesc::new(desc),
                dxgi_format,
                views: Default::default(),
                rtvs: Default::default(),
                dsvs: Default::default(),
                image_views: Mutex::new(image_views),
            };
            let texture = Object::new_arc(texture);
            state.textures.push(texture);
        }

        Ok(())
    }

    /// Wrapper for `IDXGISwapChain3::ResizeBuffers1`
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn resize_buffers(
        &self,
        buffer_count: u32,
        width: u32,
        height: u32,
        format: DXGI_FORMAT,
        flags: DXGI_SWAP_CHAIN_FLAG,
        queues: &[ID3D12CommandQueue],
    ) -> windows::core::Result<()> {
        // Input validation
        assert!(
            queues.len() <= DXGI_MAX_SWAP_CHAIN_BUFFERS as usize,
            "queues len must be <= 16"
        );
        assert_eq!(
            queues.len(),
            buffer_count as usize,
            "queues len must == buffer count if buffer count != 0"
        );
        assert!(
            buffer_count <= DXGI_MAX_SWAP_CHAIN_BUFFERS,
            "can't have more than 16 swap chain buffers"
        );

        static NODE_MASKS: [u32; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let p_creation_node_mask = NODE_MASKS.as_ptr();

        unsafe {
            // Arg unpack
            let pp_present_queue = queues.as_ptr() as *mut ID3D12CommandQueue;
            let pp_present_queue = pp_present_queue as *mut Option<IUnknown>;
            self.swap_chain.ResizeBuffers1(
                buffer_count,
                width,
                height,
                format,
                flags,
                p_creation_node_mask,
                pp_present_queue,
            )
        }
    }
}

impl ISwapChain for SwapChain {
    fn upgrade(&self) -> Arc<dyn ISwapChain> {
        abort_on_unwind(|| self.this.upgrade().unwrap())
    }

    fn strong_count(&self) -> usize {
        self.this.strong_count()
    }

    fn weak_count(&self) -> usize {
        self.this.weak_count()
    }

    fn present_supported_on_queue(&self, queue: QueueType) -> bool {
        abort_on_unwind(|| queue == self.queue_support)
    }

    fn get_config(&self) -> SwapChainConfiguration {
        abort_on_unwind(|| self.inner.lock().config.clone())
    }

    fn rebuild(
        &self,
        new_size: Option<Extent2D>,
    ) -> Result<SwapChainConfiguration, SwapChainRebuildError> {
        abort_on_unwind(|| {
            let mut inner = self.inner.lock();

            let (width, height) = if let Some(Extent2D { width, height }) = new_size {
                (width, height)
            } else {
                (0, 0)
            };

            // D3D12 requires releasing all references to the D3D12_RESOURCE handles associated with
            // a swap chain *before* calling ResizeBuffers. In order to meet this requirement we
            // will force a full device queue flush and garbage collection cycle.
            //
            // This way we know the only places that can be holding a reference to any of the swap
            // chain resources is the swap chain itself. That means we now have exclusive ownership
            // of the images and releasing the handles should leave them all freed. Assuming no
            // implementation bugs anyway.
            match self.device.wait_idle() {
                Ok(_) => {}
                Err(QueueWaitError::DeviceLost) => return Err(SwapChainRebuildError::DeviceLost),
                Err(QueueWaitError::Platform) => return Err(SwapChainRebuildError::Platform),
            }

            // Assert that we have the only reference to the swap chain textures. D3D12 requires
            // that ID3D12Resources created from the swap chain are fully released before resizing
            // the swap chain
            #[cfg(debug_assertions)]
            for v in inner.textures.iter_mut() {
                assert!(
                    Arc::weak_count(v) == 0 && Arc::strong_count(v) == 1,
                    "It is invalid to resize a swap chain while still holding references to its images"
                )
            }

            let queue = match self.queue_support {
                QueueType::General => self.device.general_queue.as_ref().unwrap().handle.clone(),
                QueueType::Compute => self.device.compute_queue.as_ref().unwrap().handle.clone(),
                QueueType::Transfer => self.device.transfer_queue.as_ref().unwrap().handle.clone(),
            };

            unsafe {
                // Empty the images array as, assuming the rest of the code is correct, that array
                // will hold the only remaining references to the swap chain images.
                //
                // This also handles creating the list of queues we pass to ResizeBuffers
                let queues_list: Vec<ManuallyDrop<ID3D12CommandQueue>> =
                    drain_vec(&mut inner.textures, ..)
                        .map(|_| {
                            // Take a shadow copy queue into ManuallyDrop so we don't increment the
                            // reference count just to pack it into the array.
                            //
                            // This is sound so long as 'queue' always outlives the array and our shadow
                            // copies.
                            core::mem::transmute_copy(&queue)
                        })
                        .collect();
                let queues = manually_drop::view_list_as_inner(&queues_list);

                self.resize_buffers(
                    queues.len() as u32,
                    width,
                    height,
                    DXGI_FORMAT_UNKNOWN,
                    inner.dxgi_flags,
                    queues,
                )
                .unwrap();

                inner.config.width = width;
                inner.config.height = height;
                self.recreate_swap_images(&mut inner, queues.len() as u32)
                    .inspect_err(|v| log::error!("Platform Error: {:#?}", v))
                    .map_err(|_| SwapChainRebuildError::Platform)?;
            }

            self.acquired.store(false, Ordering::SeqCst);

            Ok(inner.config.clone())
        })
    }

    unsafe fn acquire_next_image(&self) -> Result<AcquiredImage, ImageAcquireError> {
        abort_on_unwind(|| {
            let inner = self.inner.lock();

            if self
                .acquired
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_err()
            {
                panic!("Attempted to acquire an image while one is already acquired");
            }

            let index = unsafe { self.swap_chain.GetCurrentBackBufferIndex() };

            let texture = inner.textures[index as usize].clone();
            let texture = ArcObject::from_object(texture);
            let texture = unsafe { TextureHandle::new(texture) };

            let swap_image = Rhi::with(|| {
                Arc::new(SwapImage {
                    swap_chain: self.this.upgrade().unwrap(),
                    texture,
                })
            });
            Ok(AcquiredImage::Ok(swap_image))
        })
    }
}

impl Drop for SwapChain {
    fn drop(&mut self) {
        abort_on_unwind(|| {
            let mut has_swap_chain = self.surface.has_swap_chain.lock();

            // Release the surface as the swap chain no longer owns it
            assert!(*has_swap_chain);
            *has_swap_chain = false;
        })
    }
}
