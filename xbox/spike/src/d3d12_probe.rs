//! Direct3D 12 and DXGI without wgpu: the adapters, their memory budget, and the device's
//! feature tiers. wgpu-hal hides adapters below resource binding tier 2 and some other cases, so
//! this answers what the console offers even if wgpu then finds nothing.
//!
//! d3d12.dll and dxgi.dll are loaded with LoadLibraryExW, as wgpu-hal does, so the exe does not
//! import them.

use std::ffi::c_void;

use windows::Win32::Graphics::Direct3D::{
    D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_12_0,
    D3D_FEATURE_LEVEL_12_1, D3D_FEATURE_LEVEL_12_2,
};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::{
    DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ERROR_NOT_FOUND, DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
    DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter1, IDXGIAdapter3,
    IDXGIAdapter4, IDXGIFactory2,
};
use windows::core::{GUID, HRESULT, Interface};

use crate::probes::{load, symbol};
use crate::{Res, report};

const MIB: f64 = 1024.0 * 1024.0;

type CreateDxgiFactory2 = unsafe extern "system" fn(u32, *const GUID, *mut *mut c_void) -> HRESULT;
type D3d12CreateDevice =
    unsafe extern "system" fn(*mut c_void, D3D_FEATURE_LEVEL, *const GUID, *mut *mut c_void) -> HRESULT;

pub fn run() -> Res {
    let dxgi = load("dxgi.dll").map_err(|e| format!("LoadLibraryExW(dxgi.dll): {e}"))?;
    let create_factory: CreateDxgiFactory2 = unsafe { std::mem::transmute(symbol(dxgi, "CreateDXGIFactory2")?) };
    let mut raw = std::ptr::null_mut();
    unsafe { create_factory(0, &IDXGIFactory2::IID, &mut raw) }.ok()?;
    let factory = unsafe { IDXGIFactory2::from_raw(raw) };

    let mut adapters: Vec<IDXGIAdapter1> = Vec::new();
    for index in 0.. {
        match unsafe { factory.EnumAdapters1(index) } {
            Ok(adapter) => adapters.push(adapter),
            Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(e) => {
                report::kv(&format!("EnumAdapters1({index})"), e);
                break;
            }
        }
    }
    report::kv("DXGI adapters", adapters.len());
    for (i, adapter) in adapters.iter().enumerate() {
        let desc = unsafe { adapter.GetDesc1() }?;
        let name = String::from_utf16_lossy(&desc.Description);
        report::line(format!(
            "  adapter {i}: {}  vendor {:04x} device {:04x} rev {}  software={}",
            name.trim_end_matches('\0'),
            desc.VendorId,
            desc.DeviceId,
            desc.Revision,
            desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0,
        ));
        report::line(format!(
            "    dedicated video {:.0} MiB, dedicated system {:.0} MiB, shared system {:.0} MiB",
            desc.DedicatedVideoMemory as f64 / MIB,
            desc.DedicatedSystemMemory as f64 / MIB,
            desc.SharedSystemMemory as f64 / MIB,
        ));
        report::line(format!(
            "    IDXGIAdapter3: {}  IDXGIAdapter4: {}",
            adapter.cast::<IDXGIAdapter3>().is_ok(),
            adapter.cast::<IDXGIAdapter4>().is_ok()
        ));
        if let Ok(adapter3) = adapter.cast::<IDXGIAdapter3>() {
            for (label, group) in [("local", DXGI_MEMORY_SEGMENT_GROUP_LOCAL), ("non-local", DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL)] {
                let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                match unsafe { adapter3.QueryVideoMemoryInfo(0, group, &mut info) } {
                    Ok(()) => report::line(format!(
                        "    {label} memory: budget {:.0} MiB, in use {:.0} MiB, reservable {:.0} MiB",
                        info.Budget as f64 / MIB,
                        info.CurrentUsage as f64 / MIB,
                        info.AvailableForReservation as f64 / MIB
                    )),
                    Err(e) => report::line(format!("    {label} memory: {e}")),
                }
            }
        }
    }

    let d3d12 = load("d3d12.dll").map_err(|e| format!("LoadLibraryExW(d3d12.dll): {e}"))?;
    let create_device: D3d12CreateDevice = unsafe { std::mem::transmute(symbol(d3d12, "D3D12CreateDevice")?) };
    let adapter_ptr = adapters.first().map(|a| a.as_raw()).unwrap_or(std::ptr::null_mut());
    let mut raw = std::ptr::null_mut();
    let hr = unsafe { create_device(adapter_ptr, D3D_FEATURE_LEVEL_11_0, &ID3D12Device::IID, &mut raw) };
    if hr.is_err() {
        report::kv("D3D12CreateDevice (FL 11_0)", format!(
            "FAILED {hr:?}: {} (an Xbox app that is not set to Game type gets no Direct3D 12)",
            windows::core::Error::from_hresult(hr)
        ));
        return Ok(());
    }
    let device = unsafe { ID3D12Device::from_raw(raw) };
    report::kv("D3D12CreateDevice (FL 11_0)", "ok");

    let requested = [
        D3D_FEATURE_LEVEL_12_2,
        D3D_FEATURE_LEVEL_12_1,
        D3D_FEATURE_LEVEL_12_0,
        D3D_FEATURE_LEVEL_11_1,
        D3D_FEATURE_LEVEL_11_0,
    ];
    let mut levels = D3D12_FEATURE_DATA_FEATURE_LEVELS {
        NumFeatureLevels: requested.len() as u32,
        pFeatureLevelsRequested: requested.as_ptr(),
        MaxSupportedFeatureLevel: D3D_FEATURE_LEVEL(0),
    };
    if check(&device, D3D12_FEATURE_FEATURE_LEVELS, &mut levels) {
        report::kv("max feature level", format!("0x{:x}", levels.MaxSupportedFeatureLevel.0));
    }

    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS::default();
    if check(&device, D3D12_FEATURE_D3D12_OPTIONS, &mut options) {
        report::kv(
            "resource binding tier",
            format!(
                "{}{}",
                options.ResourceBindingTier.0,
                if options.ResourceBindingTier.0 < 2 { "  <- wgpu-hal hides tier 1 adapters" } else { "" }
            ),
        );
        report::kv("resource heap tier", options.ResourceHeapTier.0);
        report::kv("tiled resources tier", options.TiledResourcesTier.0);
        report::kv("conservative rasterization tier", options.ConservativeRasterizationTier.0);
        report::kv("ROVs / typed UAV loads", format!("{} / {}", options.ROVsSupported.as_bool(), options.TypedUAVLoadAdditionalFormats.as_bool()));
        report::kv("VP/RT index without GS", options.VPAndRTArrayIndexFromAnyShaderFeedingRasterizerSupportedWithoutGSEmulation.as_bool());
        report::kv("GPU VA bits per resource", options.MaxGPUVirtualAddressBitsPerResource);
        report::kv("double precision shader ops", options.DoublePrecisionFloatShaderOps.as_bool());
    }

    let models = [
        D3D_SHADER_MODEL_6_9,
        D3D_SHADER_MODEL_6_8,
        D3D_SHADER_MODEL_6_7,
        D3D_SHADER_MODEL_6_6,
        D3D_SHADER_MODEL_6_5,
        D3D_SHADER_MODEL_6_4,
        D3D_SHADER_MODEL_6_3,
        D3D_SHADER_MODEL_6_2,
        D3D_SHADER_MODEL_6_1,
        D3D_SHADER_MODEL_6_0,
        D3D_SHADER_MODEL_5_1,
    ];
    let mut highest = None;
    for model in models {
        let mut data = D3D12_FEATURE_DATA_SHADER_MODEL { HighestShaderModel: model };
        if unsafe {
            device.CheckFeatureSupport(
                D3D12_FEATURE_SHADER_MODEL,
                (&mut data as *mut D3D12_FEATURE_DATA_SHADER_MODEL).cast(),
                size_of::<D3D12_FEATURE_DATA_SHADER_MODEL>() as u32,
            )
        }
        .is_ok()
        {
            highest = Some(data.HighestShaderModel);
            break;
        }
    }
    report::kv(
        "highest shader model",
        highest.map(|m| format!("{}.{} (DXC needs 6.0+)", m.0 >> 4, m.0 & 0xf)).unwrap_or("unknown".into()),
    );

    for version in [D3D_ROOT_SIGNATURE_VERSION_1_2, D3D_ROOT_SIGNATURE_VERSION_1_1, D3D_ROOT_SIGNATURE_VERSION_1_0] {
        let mut data = D3D12_FEATURE_DATA_ROOT_SIGNATURE { HighestVersion: version };
        if check_quiet(&device, D3D12_FEATURE_ROOT_SIGNATURE, &mut data) {
            report::kv("root signature version", format!("0x{:x}", data.HighestVersion.0));
            break;
        }
    }

    let mut arch = D3D12_FEATURE_DATA_ARCHITECTURE1::default();
    if check(&device, D3D12_FEATURE_ARCHITECTURE1, &mut arch) {
        report::kv("UMA / cache-coherent UMA", format!("{} / {}", arch.UMA.as_bool(), arch.CacheCoherentUMA.as_bool()));
    }
    let mut o1 = D3D12_FEATURE_DATA_D3D12_OPTIONS1::default();
    if check(&device, D3D12_FEATURE_D3D12_OPTIONS1, &mut o1) {
        report::kv("wave ops / lanes min-max", format!("{} / {}-{}", o1.WaveOps.as_bool(), o1.WaveLaneCountMin, o1.WaveLaneCountMax));
        report::kv("int64 shader ops", o1.Int64ShaderOps.as_bool());
    }
    let mut o3 = D3D12_FEATURE_DATA_D3D12_OPTIONS3::default();
    if check(&device, D3D12_FEATURE_D3D12_OPTIONS3, &mut o3) {
        report::kv("copy queue timestamps", o3.CopyQueueTimestampQueriesSupported.as_bool());
        report::kv("view instancing tier", o3.ViewInstancingTier.0);
    }
    let mut o5 = D3D12_FEATURE_DATA_D3D12_OPTIONS5::default();
    if check(&device, D3D12_FEATURE_D3D12_OPTIONS5, &mut o5) {
        report::kv("raytracing tier", o5.RaytracingTier.0);
        report::kv("render passes tier", o5.RenderPassesTier.0);
    }
    let mut o7 = D3D12_FEATURE_DATA_D3D12_OPTIONS7::default();
    if check(&device, D3D12_FEATURE_D3D12_OPTIONS7, &mut o7) {
        report::kv("mesh shader tier", o7.MeshShaderTier.0);
    }
    let mut o12 = D3D12_FEATURE_DATA_D3D12_OPTIONS12::default();
    if check_quiet(&device, D3D12_FEATURE_D3D12_OPTIONS12, &mut o12) {
        report::kv("enhanced barriers", o12.EnhancedBarriersSupported.as_bool());
    }
    let mut va = D3D12_FEATURE_DATA_GPU_VIRTUAL_ADDRESS_SUPPORT::default();
    if check(&device, D3D12_FEATURE_GPU_VIRTUAL_ADDRESS_SUPPORT, &mut va) {
        report::kv("GPU VA bits per process", va.MaxGPUVirtualAddressBitsPerProcess);
    }
    Ok(())
}

fn check<T>(device: &ID3D12Device, feature: D3D12_FEATURE, data: &mut T) -> bool {
    let result = unsafe { device.CheckFeatureSupport(feature, (data as *mut T).cast(), size_of::<T>() as u32) };
    if let Err(e) = &result {
        report::kv(&format!("CheckFeatureSupport({})", feature.0), e);
    }
    result.is_ok()
}

fn check_quiet<T>(device: &ID3D12Device, feature: D3D12_FEATURE, data: &mut T) -> bool {
    unsafe { device.CheckFeatureSupport(feature, (data as *mut T).cast(), size_of::<T>() as u32) }.is_ok()
}
