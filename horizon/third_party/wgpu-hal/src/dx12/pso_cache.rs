//! Unofficial Xbox port: pipeline states the driver built in an earlier run.
//!
//! On the Xbox the driver takes about 2 s for each terrain pipeline and some 24 s for all of
//! them, every start and every renderer rebuild (build 10's timing), while the shaders
//! themselves come from [`super::disk_cache`] at once. Direct3D 12 can hand back what the driver
//! built (`ID3D12PipelineState::GetCachedBlob`) and take it again in the description's
//! `CachedPSO`, which skips the driver's work. The blobs go to a second file beside the shaders.
//!
//! A blob is found by a hash of everything that makes the pipeline: the root signature as
//! serialized, the shaders' bytecode, and every fixed-function state, written out through
//! `Debug` (no padding bytes, no pointers). The runtime checks a blob against the description
//! and the driver; one it refuses (a console update, a key that matched by mistake) is built
//! again without it and written over. UWP builds only.

use alloc::{format, vec::Vec};
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Graphics::Direct3D12;

use super::disk_cache::Fnv128;
use super::pipeline_desc::RenderPipelineStateStreamDesc;

/// Off: on the Xbox Series X (build 12, 2026-12-12) the first `GetCachedBlob` removed the
/// device (`DXGI_ERROR_DEVICE_REMOVED`), and the game could not start, though the driver reports
/// `D3D12_SHADER_CACHE_SUPPORT_SINGLE_PSO` (support flags 0x63). Kept for a later look.
pub(super) const ENABLED: bool = false;

/// A pipeline the driver built faster than this isn't kept: reading it back saves nothing.
pub(super) const WORTH_KEEPING: core::time::Duration = core::time::Duration::from_millis(5);

fn write_part(hash: &mut Fnv128, bytes: &[u8]) {
    hash.write(&(bytes.len() as u64).to_le_bytes());
    hash.write(bytes);
}

/// The key of a render pipeline. `shaders` are the bytecode of every stage it uses.
pub(super) fn render_key(
    desc: &RenderPipelineStateStreamDesc<'_>,
    layout_key: u128,
    shaders: &[&[u8]],
    inputs: &[Direct3D12::D3D12_INPUT_ELEMENT_DESC],
    views: &[Direct3D12::D3D12_VIEW_INSTANCE_LOCATION],
) -> u128 {
    let mut hash = Fnv128::new();
    write_part(&mut hash, b"render");
    hash.write(&layout_key.to_le_bytes());
    for shader in shaders {
        write_part(&mut hash, shader);
    }
    let state = format!(
        "{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}",
        desc.blend_state,
        desc.sample_mask,
        desc.rasterizer_state,
        desc.depth_stencil_state,
        desc.primitive_topology_type,
        desc.rtv_formats,
        desc.dsv_format,
        desc.sample_desc,
        desc.node_mask,
        desc.flags,
        desc.index_buffer_strip_cut_value,
    );
    write_part(&mut hash, state.as_bytes());
    for input in inputs {
        // The semantic name is a pointer; the port only ever uses naga's one name.
        let element = format!(
            "{}|{:?}|{}|{}|{:?}|{}",
            input.SemanticIndex,
            input.Format,
            input.InputSlot,
            input.AlignedByteOffset,
            input.InputSlotClass,
            input.InstanceDataStepRate,
        );
        write_part(&mut hash, element.as_bytes());
    }
    let views = format!("{:?}|{:?}", views, desc.view_instancing.map(|v| v.Flags));
    write_part(&mut hash, views.as_bytes());
    hash.finish()
}

/// The key of a compute pipeline.
pub(super) fn compute_key(layout_key: u128, shader: &[u8]) -> u128 {
    let mut hash = Fnv128::new();
    write_part(&mut hash, b"compute");
    hash.write(&layout_key.to_le_bytes());
    write_part(&mut hash, shader);
    hash.finish()
}

/// What the driver built for `pipeline`, to keep.
pub(super) fn blob(pipeline: &Direct3D12::ID3D12PipelineState) -> Option<Vec<u8>> {
    match unsafe { pipeline.GetCachedBlob() } {
        Ok(blob) => {
            // SAFETY: the pointer and size describe the blob's buffer, alive while `blob` is.
            let bytes = unsafe {
                core::slice::from_raw_parts(
                    blob.GetBufferPointer().cast::<u8>(),
                    blob.GetBufferSize(),
                )
            };
            Some(bytes.to_vec())
        }
        Err(error) => {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Ordering::Relaxed) {
                std::eprintln!("dx12: the driver gives no pipeline blob to keep: {error}");
            }
            None
        }
    }
}

/// Logs, once, which of Direct3D 12's shader caches the driver says it supports.
pub(super) fn note_support(device: &Direct3D12::ID3D12Device) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if SAID.swap(true, Ordering::Relaxed) {
        return;
    }
    let mut data = Direct3D12::D3D12_FEATURE_DATA_SHADER_CACHE::default();
    let result = unsafe {
        device.CheckFeatureSupport(
            Direct3D12::D3D12_FEATURE_SHADER_CACHE,
            <*mut _>::cast(&mut data),
            size_of_val(&data) as u32,
        )
    };
    match result {
        Ok(()) => std::eprintln!(
            "dx12: driver shader cache support flags {:#x} (1: a pipeline's blob, 2: pipeline \
             libraries, 4: automatic in-process, 8: automatic on disk, 0x10: driver-managed)",
            data.SupportFlags.0
        ),
        Err(error) => std::eprintln!("dx12: driver shader cache support unknown: {error}"),
    }
}

/// A saved blob the driver refused: logged for the first few.
pub(super) fn refused(label: &str, error: &windows::core::Error) {
    static COUNT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    if COUNT.fetch_add(1, Ordering::Relaxed) < 3 {
        std::eprintln!(
            "dx12: the driver refused the kept pipeline for {label} ({error}); building it again"
        );
    }
}
