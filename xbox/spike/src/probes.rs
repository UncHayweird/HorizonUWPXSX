//! The probes, in the order they run. Each one answers an open question from
//! docs/xbox/HANDOFF.md section 6, or measures something a later phase sizes itself by.

use std::ffi::c_void;
use std::fmt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use windows::ApplicationModel::Package;
use windows::Gaming::Input::{Gamepad, RawGameController};
use windows::Graphics::Display::Core::HdmiDisplayInformation;
use windows::Graphics::Display::DisplayInformation;
use windows::Security::ExchangeActiveSyncProvisioning::EasClientDeviceInformation;
use windows::Storage::ApplicationData;
use windows::System::MemoryManager;
use windows::System::Profile::AnalyticsInfo;
use windows::UI::Core::CoreWindow;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Environment::GetCommandLineW;
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_FLAGS, LoadLibraryExW,
};
use windows::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
    PAGE_PROTECTION_FLAGS, PAGE_READWRITE, VirtualAlloc, VirtualAllocFromApp, VirtualFree,
    VirtualProtect, VirtualProtectFromApp,
};
use windows::Win32::System::SystemInformation::{
    GetSystemCpuSetInformation, GetSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX,
    SYSTEM_CPU_SET_INFORMATION, SYSTEM_INFO,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThreadId, GetCurrentThreadStackLimits,
    GetProcessDefaultCpuSets,
};
use windows::core::{HSTRING, PCSTR, PCWSTR};

use crate::{Res, report};

const MIB: f64 = 1024.0 * 1024.0;
const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

/// Horizon's main-thread stack reserve: 128 MiB + 8 MiB (packaging/executable_link.rs), which
/// horizon_guest_stack checks for with GetCurrentThreadStackLimits.
pub const HORIZON_STACK: usize = 136 * 1024 * 1024;

pub struct ThreadInfo {
    id: u32,
    low: usize,
    high: usize,
}

impl ThreadInfo {
    pub fn current() -> Self {
        let (mut low, mut high) = (0usize, 0usize);
        unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
        Self { id: unsafe { GetCurrentThreadId() }, low, high }
    }

    pub fn stack_reserve(&self) -> usize {
        self.high.saturating_sub(self.low)
    }
}

impl fmt::Display for ThreadInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reserve = self.stack_reserve();
        write!(
            f,
            "id {}, stack reserve {:.1} MiB{}",
            self.id,
            reserve as f64 / MIB,
            if reserve >= HORIZON_STACK { " (enough for Horizon's 136 MiB)" } else { " (LESS than Horizon's 136 MiB)" }
        )
    }
}

pub fn local_state() -> Result<PathBuf, String> {
    let path = ApplicationData::Current()
        .and_then(|d| d.LocalFolder())
        .and_then(|f| f.Path())
        .map_err(|e| format!("ApplicationData LocalFolder: {e}"))?;
    Ok(PathBuf::from(path.to_os_string()))
}

pub fn command_line() -> String {
    unsafe { GetCommandLineW().to_string() }.unwrap_or_else(|e| format!("(unreadable: {e})"))
}

fn hs(r: windows::core::Result<HSTRING>) -> String {
    match r {
        Ok(s) => s.to_string(),
        Err(e) => format!("(error: {e})"),
    }
}

fn show<T: fmt::Debug>(r: windows::core::Result<T>) -> String {
    match r {
        Ok(v) => format!("{v:?}"),
        Err(e) => format!("(error: {e})"),
    }
}

fn bytes(n: u64) -> String {
    format!("{n} ({:.2} GiB)", n as f64 / GIB)
}

/// Runs every probe, pumping window events between them so the app stays responsive.
pub fn run_all(window: &CoreWindow, pump: &dyn Fn()) {
    let steps: [(&str, &dyn Fn() -> Res); 13] = [
        ("Package and folders", &package),
        ("Device and OS", &device),
        ("CPU", &cpu),
        ("Threads and stacks", &threads),
        ("Memory", &memory),
        ("Display", &|| display(window)),
        ("Controllers (at start-up)", &controllers),
        ("DLLs: LoadLibraryExW and GetProcAddress", &dlls),
        ("Files in LocalState", &files),
        ("Executable memory (wasm JIT question)", &jit),
        ("Network", &crate::net_probe::run),
        ("Audio", &audio),
        ("Direct3D 12 and DXGI (raw, without wgpu)", &crate::d3d12_probe::run),
    ];
    for (title, step) in steps {
        report::probe(title, step);
        pump();
    }
    report::probe("Environment variables", &environment);
    pump();
}

fn package() -> Res {
    let package = Package::Current()?;
    let id = package.Id()?;
    report::kv("package full name", hs(id.FullName()));
    report::kv("package family name", hs(id.FamilyName()));
    let v = id.Version()?;
    report::kv("package version", format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision));
    report::kv("installed location", hs(package.InstalledLocation().and_then(|l| l.Path())));
    report::kv("development mode", show(package.IsDevelopmentMode()));
    report::kv("signature kind", show(package.SignatureKind().map(|k| k.0)));

    let data = ApplicationData::Current()?;
    report::kv("LocalFolder", hs(data.LocalFolder().and_then(|f| f.Path())));
    report::kv("LocalCacheFolder", hs(data.LocalCacheFolder().and_then(|f| f.Path())));
    report::kv("TemporaryFolder", hs(data.TemporaryFolder().and_then(|f| f.Path())));
    report::kv("RoamingFolder", hs(data.RoamingFolder().and_then(|f| f.Path())));
    report::kv("std::env::current_dir", format!("{:?}", std::env::current_dir()));
    report::kv("std::env::current_exe", format!("{:?}", std::env::current_exe()));
    report::kv("std::env::temp_dir", format!("{:?}", std::env::temp_dir()));
    Ok(())
}

fn device() -> Res {
    let version = AnalyticsInfo::VersionInfo()?;
    report::kv("device family", hs(version.DeviceFamily()));
    match version.DeviceFamilyVersion().map(|s| s.to_string()) {
        Ok(v) => {
            let n: u64 = v.parse().unwrap_or(0);
            report::kv(
                "device family version",
                format!("{}.{}.{}.{} ({v})", n >> 48, (n >> 32) & 0xffff, (n >> 16) & 0xffff, n & 0xffff),
            );
        }
        Err(e) => report::kv("device family version", format!("(error: {e})")),
    }
    report::kv("device form", hs(AnalyticsInfo::DeviceForm()));
    match EasClientDeviceInformation::new() {
        Ok(eas) => {
            report::kv("system product name", hs(eas.SystemProductName()));
            report::kv("system manufacturer", hs(eas.SystemManufacturer()));
            report::kv("system SKU", hs(eas.SystemSku()));
            report::kv("operating system", hs(eas.OperatingSystem()));
            report::kv("firmware version", hs(eas.SystemFirmwareVersion()));
            report::kv("hardware version", hs(eas.SystemHardwareVersion()));
        }
        Err(e) => report::kv("EasClientDeviceInformation", format!("(error: {e})")),
    }
    Ok(())
}

fn cpu() -> Res {
    report::kv("brand string", cpu_brand());
    let mut flags = Vec::new();
    macro_rules! feat {
        ($($f:tt),*) => { $( flags.push(format!("{}={}", $f, std::arch::is_x86_feature_detected!($f))); )* };
    }
    feat!("sse3", "ssse3", "sse4.1", "sse4.2", "popcnt", "avx", "avx2", "fma", "f16c", "bmi1", "bmi2", "lzcnt", "aes", "pclmulqdq");
    report::kv("x86 features", flags.join(" "));
    report::kv(
        "std::thread::available_parallelism",
        format!("{:?}", std::thread::available_parallelism()),
    );
    // Looked up at run time: the supported-API list leaves it out, and a static import the console
    // lacks would stop the exe from loading. 0xffff is ALL_PROCESSOR_GROUPS.
    let active = load("kernel32.dll")
        .map_err(|e| e.to_string())
        .and_then(|k| symbol(k, "GetActiveProcessorCount"))
        .map(|f| {
            let f: unsafe extern "system" fn(u16) -> u32 = unsafe { std::mem::transmute(f) };
            unsafe { f(0xffff) }.to_string()
        });
    report::kv("GetActiveProcessorCount(all)", active.unwrap_or_else(|e| format!("unavailable: {e}")));
    let mut info = SYSTEM_INFO::default();
    unsafe { GetSystemInfo(&mut info) };
    report::kv("GetSystemInfo processors", info.dwNumberOfProcessors);
    report::kv("page size / alloc granularity", format!("{} / {}", info.dwPageSize, info.dwAllocationGranularity));

    // CPU sets: which cores the OS gives this process (Xbox games get 4 exclusive + 2 shared).
    let process = unsafe { GetCurrentProcess() };
    let mut len = 0u32;
    let _ = unsafe { GetSystemCpuSetInformation(None, 0, &mut len, Some(process), None) };
    if len == 0 {
        report::kv("GetSystemCpuSetInformation", "returned no data");
    } else {
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        let ok = unsafe {
            GetSystemCpuSetInformation(
                Some(buf.as_mut_ptr().cast::<SYSTEM_CPU_SET_INFORMATION>()),
                len,
                &mut len,
                Some(process),
                None,
            )
        };
        if ok.as_bool() {
            let base = buf.as_ptr().cast::<u8>();
            let mut offset = 0usize;
            let mut rows = Vec::new();
            while offset < len as usize {
                let entry = unsafe { &*base.add(offset).cast::<SYSTEM_CPU_SET_INFORMATION>() };
                if entry.Size == 0 {
                    break;
                }
                let set = unsafe { entry.Anonymous.CpuSet };
                let flags = unsafe { set.Anonymous1.AllFlags };
                rows.push(format!(
                    "id {} core {} lp {} parked={} allocated={} toThisProcess={} realtime={}",
                    set.Id,
                    set.CoreIndex,
                    set.LogicalProcessorIndex,
                    flags & 1 != 0,
                    flags & 2 != 0,
                    flags & 4 != 0,
                    flags & 8 != 0
                ));
                offset += entry.Size as usize;
            }
            report::kv("CPU sets", rows.len());
            for row in rows {
                report::line(format!("    {row}"));
            }
        } else {
            report::kv("GetSystemCpuSetInformation", windows::core::Error::from_thread());
        }
    }
    let mut count = 0u32;
    let _ = unsafe { GetProcessDefaultCpuSets(process, None, &mut count) };
    report::kv("GetProcessDefaultCpuSets count", count);
    Ok(())
}

fn cpu_brand() -> String {
    use std::arch::x86_64::__cpuid;
    let max = __cpuid(0x8000_0000).eax;
    if max < 0x8000_0004 {
        return "(no brand string)".into();
    }
    let mut bytes = Vec::with_capacity(48);
    for leaf in 0x8000_0002u32..=0x8000_0004 {
        let r = __cpuid(leaf);
        for reg in [r.eax, r.ebx, r.ecx, r.edx] {
            bytes.extend_from_slice(&reg.to_le_bytes());
        }
    }
    String::from_utf8_lossy(&bytes).trim_matches(char::from(0)).trim().to_owned()
}

fn threads() -> Res {
    report::kv("IFrameworkView::Run thread", ThreadInfo::current());
    for (label, size) in [("spawned thread, 136 MiB", HORIZON_STACK), ("spawned thread, 512 MiB", 512 << 20)] {
        let result = std::thread::Builder::new()
            .name("spike-stack-test".into())
            .stack_size(size)
            .spawn(|| ThreadInfo::current().to_string())
            .map(|handle| handle.join());
        match result {
            Ok(Ok(info)) => report::kv(label, info),
            Ok(Err(_)) => report::kv(label, "thread panicked"),
            Err(e) => report::kv(label, format!("spawn failed: {e}")),
        }
    }
    Ok(())
}

fn memory() -> Res {
    report::kv("AppMemoryUsage", show(MemoryManager::AppMemoryUsage().map(bytes)));
    report::kv("AppMemoryUsageLimit", show(MemoryManager::AppMemoryUsageLimit().map(bytes)));
    report::kv("ExpectedAppMemoryUsageLimit", show(MemoryManager::ExpectedAppMemoryUsageLimit().map(bytes)));
    report::kv("AppMemoryUsageLevel", show(MemoryManager::AppMemoryUsageLevel().map(|l| l.0)));
    if let Ok(r) = MemoryManager::GetAppMemoryReport() {
        report::kv("private commit", show(r.PrivateCommitUsage().map(bytes)));
        report::kv("total commit usage / limit", format!(
            "{} / {}",
            show(r.TotalCommitUsage().map(bytes)),
            show(r.TotalCommitLimit().map(bytes))
        ));
    }
    let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    match unsafe { GlobalMemoryStatusEx(&mut status) } {
        Ok(()) => {
            report::kv("GlobalMemoryStatusEx total phys", bytes(status.ullTotalPhys));
            report::kv("GlobalMemoryStatusEx avail phys", bytes(status.ullAvailPhys));
            report::kv("GlobalMemoryStatusEx commit limit", bytes(status.ullTotalPageFile));
            report::kv("GlobalMemoryStatusEx total virtual", bytes(status.ullTotalVirtual));
        }
        Err(e) => report::kv("GlobalMemoryStatusEx", e),
    }

    // How much can really be committed? A Game gets about 5 GB on Xbox One, an App 1 GB. Commit
    // (without touching) 256 MiB blocks until it fails, up to 12 GiB, then give it all back.
    const BLOCK: usize = 256 << 20;
    let mut blocks = Vec::new();
    let mut failure = None;
    while blocks.len() < 48 {
        let p = unsafe { VirtualAlloc(None, BLOCK, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
        if p.is_null() {
            failure = Some(windows::core::Error::from_thread());
            break;
        }
        blocks.push(p);
    }
    let peak = MemoryManager::AppMemoryUsage().map(bytes);
    let committed = blocks.len() * BLOCK;
    for p in blocks {
        let _ = unsafe { VirtualFree(p, 0, MEM_RELEASE) };
    }
    report::kv(
        "commit test",
        match failure {
            Some(e) => format!("committed {:.2} GiB more, then failed: {e}", committed as f64 / GIB),
            None => format!("committed {:.2} GiB more without failing (stopped there)", committed as f64 / GIB),
        },
    );
    report::kv("AppMemoryUsage at that peak", show(peak));
    Ok(())
}

fn display(window: &CoreWindow) -> Res {
    let bounds = window.Bounds()?;
    report::kv("CoreWindow bounds (view pixels)", format!("{} x {} at {},{}", bounds.Width, bounds.Height, bounds.X, bounds.Y));
    match DisplayInformation::GetForCurrentView() {
        Ok(info) => {
            report::kv("RawPixelsPerViewPixel", show(info.RawPixelsPerViewPixel()));
            report::kv("LogicalDpi", show(info.LogicalDpi()));
            report::kv("screen raw pixels", format!(
                "{} x {}",
                show(info.ScreenWidthInRawPixels()),
                show(info.ScreenHeightInRawPixels())
            ));
            report::kv("advanced colour info", show(info.GetAdvancedColorInfo().and_then(|a| a.CurrentAdvancedColorKind()).map(|k| k.0)));
        }
        Err(e) => report::kv("DisplayInformation", e),
    }
    match HdmiDisplayInformation::GetForCurrentView() {
        Ok(hdmi) => {
            if let Ok(mode) = hdmi.GetCurrentDisplayMode() {
                report::kv("HDMI current mode", format!(
                    "{} x {} @ {:.2} Hz, {} bpp, colour space {}, HDR10 {}",
                    show(mode.ResolutionWidthInRawPixels()),
                    show(mode.ResolutionHeightInRawPixels()),
                    mode.RefreshRate().unwrap_or(0.0),
                    show(mode.BitsPerPixel()),
                    show(mode.ColorSpace().map(|c| c.0)),
                    show(mode.IsSmpte2084Supported()),
                ));
            }
            if let Ok(modes) = hdmi.GetSupportedDisplayModes() {
                let mut seen = Vec::new();
                for mode in modes {
                    let entry = format!(
                        "{}x{}@{:.0}",
                        mode.ResolutionWidthInRawPixels().unwrap_or(0),
                        mode.ResolutionHeightInRawPixels().unwrap_or(0),
                        mode.RefreshRate().unwrap_or(0.0)
                    );
                    if !seen.contains(&entry) {
                        seen.push(entry);
                    }
                }
                report::kv("HDMI supported modes", seen.join(", "));
            }
        }
        Err(e) => report::kv("HdmiDisplayInformation", e),
    }
    Ok(())
}

fn controllers() -> Res {
    // The lists fill in once the first gamepad events arrive, so 0 here is normal; the frame loop
    // reports the first gamepad it sees.
    report::kv("Gamepad::Gamepads", show(Gamepad::Gamepads().and_then(|g| g.Size())));
    report::kv("RawGameController count", show(RawGameController::RawGameControllers().and_then(|g| g.Size())));
    Ok(())
}

/// The DLLs Horizon and its dependencies import or load, with the functions that matter from each.
const DLLS: &[(&str, &[&str])] = &[
    ("kernel32.dll", &["LoadLibraryExW", "CreateHardLinkW", "AddVectoredExceptionHandler", "SetThreadStackGuarantee", "GetCurrentThreadStackLimits", "SetThreadSelectedCpuSets", "CreateFiberEx", "VirtualAlloc2", "CreateJobObjectW", "CreateProcessW"]),
    ("kernelbase.dll", &["VirtualAllocFromApp", "VirtualProtectFromApp", "VirtualAlloc2FromApp", "LoadPackagedLibrary"]),
    ("ntdll.dll", &["NtCreateFile", "NtDeviceIoControlFile", "RtlNtStatusToDosError"]),
    ("combase.dll", &["CoCreateInstance", "RoGetActivationFactory", "CoIncrementMTAUsage"]),
    ("ole32.dll", &["CoCreateInstance", "CoInitializeEx"]),
    ("oleaut32.dll", &["SysAllocString"]),
    ("user32.dll", &["CreateWindowExW", "GetClientRect", "MonitorFromWindow", "QueryDisplayConfig", "MessageBoxW", "OpenClipboard"]),
    ("gdi32.dll", &["GetDeviceCaps", "CreateDIBSection"]),
    ("opengl32.dll", &["wglCreateContext"]),
    ("comctl32.dll", &["SetWindowSubclass", "DefSubclassProc"]),
    ("advapi32.dll", &["OpenProcessToken", "GetTokenInformation", "ConvertStringSecurityDescriptorToSecurityDescriptorW", "SetSecurityInfo", "RegOpenKeyExW"]),
    ("shell32.dll", &["ShellExecuteExW", "SHGetKnownFolderPath"]),
    ("psapi.dll", &["GetProcessMemoryInfo"]),
    ("bcrypt.dll", &["BCryptGenRandom"]),
    ("bcryptprimitives.dll", &["ProcessPrng"]),
    ("ws2_32.dll", &["WSAStartup", "WSAIoctl", "getaddrinfo"]),
    ("iphlpapi.dll", &["GetBestRoute2", "GetAdaptersAddresses"]),
    ("userenv.dll", &["GetUserProfileDirectoryW"]),
    ("hid.dll", &["HidD_GetHidGuid"]),
    ("setupapi.dll", &["SetupDiGetClassDevsW"]),
    ("d3d12.dll", &["D3D12CreateDevice", "D3D12GetDebugInterface", "D3D12SerializeVersionedRootSignature", "D3D12GetInterface"]),
    ("dxgi.dll", &["CreateDXGIFactory2", "DXGIGetDebugInterface1"]),
    ("d3dcompiler_47.dll", &["D3DCompile"]),
    ("dxcompiler.dll", &["DxcCreateInstance"]),
    ("dcomp.dll", &["DCompositionCreateDevice"]),
    ("xaudio2_9.dll", &["XAudio2CreateWithVersionInfo"]),
    ("mmdevapi.dll", &["ActivateAudioInterfaceAsync"]),
    ("xinput1_4.dll", &["XInputGetState"]),
    ("dbghelp.dll", &["SymInitializeW", "StackWalk64"]),
    ("winhttp.dll", &["WinHttpOpen"]),
    ("ucrtbase.dll", &["malloc"]),
    ("vcruntime140_app.dll", &["memcpy"]),
    ("vcruntime140.dll", &["memcpy"]),
    ("msvcp140_app.dll", &[]),
    ("api-ms-win-core-winrt-l1-1-0.dll", &["RoGetActivationFactory"]),
    ("api-ms-win-core-memory-l1-1-3.dll", &["VirtualAllocFromApp", "VirtualProtectFromApp"]),
];

fn dlls() -> Res {
    report::line("  Columns: already loaded at start | LoadLibraryExW(name, 0) | functions found");
    for (name, functions) in DLLS {
        let wide = HSTRING::from(*name);
        let loaded = unsafe { GetModuleHandleW(PCWSTR(wide.as_ptr())) }.is_ok();
        let result = unsafe { LoadLibraryExW(PCWSTR(wide.as_ptr()), None, LOAD_LIBRARY_FLAGS(0)) };
        let detail = match result {
            Ok(module) => {
                let mut found = Vec::new();
                for function in *functions {
                    let c = format!("{function}\0");
                    let ok = unsafe { GetProcAddress(module, PCSTR(c.as_ptr())) }.is_some();
                    found.push(format!("{}{function}", if ok { "+" } else { "-" }));
                }
                format!("loads   {}", found.join(" "))
            }
            Err(e) => format!("FAILS   {e}"),
        };
        report::line(format!("  {name:<36} {:<8} {detail}", if loaded { "loaded" } else { "-" }));
    }
    Ok(())
}

/// Loads a system DLL with LoadLibraryExW, the way wgpu-hal does through libloading.
pub fn load(name: &str) -> windows::core::Result<HMODULE> {
    let wide = HSTRING::from(name);
    unsafe { LoadLibraryExW(PCWSTR(wide.as_ptr()), None, LOAD_LIBRARY_FLAGS(0)) }
}

/// Looks up a function in a loaded DLL.
pub fn symbol(module: HMODULE, name: &str) -> Result<unsafe extern "system" fn() -> isize, String> {
    let c = format!("{name}\0");
    unsafe { GetProcAddress(module, PCSTR(c.as_ptr())) }.ok_or_else(|| format!("{name} not exported"))
}

fn files() -> Res {
    let dir = local_state()?;
    let a = dir.join("spike-fs-a.txt");
    let b = dir.join("spike-fs-b.txt");
    let c = dir.join("spike-fs-c.txt");
    for p in [&a, &b, &c] {
        let _ = std::fs::remove_file(p);
    }
    std::fs::write(&a, b"spike")?;
    report::kv("write + read back", format!("{:?}", std::fs::read(&a).map(|v| v == b"spike")));
    report::kv("hard link (CreateHardLinkW)", format!("{:?}", std::fs::hard_link(&a, &b)));
    report::kv("rename over existing", format!("{:?}", std::fs::rename(&a, &b)));
    report::kv("symlink_file", format!("{:?}", std::os::windows::fs::symlink_file(&b, &c)));
    let nested = dir.join("spike-fs-dir").join("x").join("y");
    report::kv("create_dir_all nested", format!("{:?}", std::fs::create_dir_all(&nested)));
    let _ = std::fs::remove_dir_all(dir.join("spike-fs-dir"));
    for p in [&a, &b, &c] {
        let _ = std::fs::remove_file(p);
    }

    let wide = HSTRING::from(dir.as_os_str());
    let (mut free, mut total, mut total_free) = (0u64, 0u64, 0u64);
    match unsafe { GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), Some(&mut free), Some(&mut total), Some(&mut total_free)) } {
        Ok(()) => report::kv("LocalState free / total", format!("{} / {}", bytes(free), bytes(total))),
        Err(e) => report::kv("GetDiskFreeSpaceExW", e),
    }

    if let Ok(install) = Package::Current().and_then(|p| p.InstalledLocation()).and_then(|l| l.Path()) {
        let probe = PathBuf::from(install.to_os_string()).join("spike-write-test.txt");
        let result = std::fs::write(&probe, b"x");
        report::kv("write into the package folder", format!("{result:?} (expected to fail)"));
        let _ = std::fs::remove_file(&probe);
    }

    let mut entries: Vec<String> = std::fs::read_dir(&dir)?
        .filter_map(|e| e.ok())
        .map(|e| {
            let kind = if e.path().is_dir() { "/" } else { "" };
            format!("{}{kind}", e.file_name().to_string_lossy())
        })
        .collect();
    entries.sort();
    report::kv("LocalState holds", entries.join(", "));
    Ok(())
}

fn jit() -> Res {
    const SIZE: usize = 64 * 1024;
    // 1. Plain VirtualAlloc read-write, then VirtualProtect to execute-read (what wasmtime does).
    let p = unsafe { VirtualAlloc(None, SIZE, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
    if p.is_null() {
        report::kv("VirtualAlloc RW", windows::core::Error::from_thread());
    } else {
        let mut old = PAGE_PROTECTION_FLAGS(0);
        let r = unsafe { VirtualProtect(p, SIZE, PAGE_EXECUTE_READ, &mut old) };
        report::kv("VirtualProtect RW -> RX", format!("{r:?}"));
        let _ = unsafe { VirtualFree(p, 0, MEM_RELEASE) };
    }
    // 2. The *FromApp variants (what PPSSPP uses on UWP), needing the codeGeneration capability.
    let p = unsafe { VirtualAllocFromApp(None, SIZE, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE.0) };
    if p.is_null() {
        report::kv("VirtualAllocFromApp RW", windows::core::Error::from_thread());
    } else {
        let mut old = 0u32;
        let r = unsafe { VirtualProtectFromApp(p, SIZE, PAGE_EXECUTE_READ.0, &mut old) };
        report::kv("VirtualProtectFromApp RW -> RX", format!("{r:?}"));
        let _ = unsafe { VirtualFree(p, 0, MEM_RELEASE) };
    }
    // 3. Read-write-execute in one go (refused under W^X).
    let p = unsafe { VirtualAlloc(None, SIZE, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) };
    if p.is_null() {
        report::kv("VirtualAlloc RWX", windows::core::Error::from_thread());
    } else {
        report::kv("VirtualAlloc RWX", "ok");
        let _ = unsafe { VirtualFree(p, 0, MEM_RELEASE) };
    }
    report::line("  (Pages are not executed; the package declares the codeGeneration capability.)");
    Ok(())
}

fn audio() -> Res {
    audio_mmdevice();
    audio_xaudio2();
    Ok(())
}

/// cpal's WASAPI host starts with CoCreateInstance(MMDeviceEnumerator), which Microsoft documents
/// as desktop-only. CoCreateInstance is looked up in combase.dll so the exe does not import ole32.
fn audio_mmdevice() {
    use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
    use windows::core::{GUID, HRESULT, Interface};
    type CoCreateInstanceFn =
        unsafe extern "system" fn(*const GUID, *mut c_void, u32, *const GUID, *mut *mut c_void) -> HRESULT;

    let result = (|| -> Result<String, String> {
        let combase = load("combase.dll").map_err(|e| e.to_string())?;
        let create: CoCreateInstanceFn = unsafe { std::mem::transmute(symbol(combase, "CoCreateInstance")?) };
        let mut raw = std::ptr::null_mut();
        // CLSCTX_ALL
        unsafe { create(&MMDeviceEnumerator, std::ptr::null_mut(), 0x17, &IMMDeviceEnumerator::IID, &mut raw) }
            .ok()
            .map_err(|e| format!("CoCreateInstance: {e}"))?;
        let enumerator = unsafe { IMMDeviceEnumerator::from_raw(raw) };
        let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
            .map_err(|e| format!("created, but GetDefaultAudioEndpoint: {e}"))?;
        let id = unsafe { device.GetId() }.map(|p| unsafe { p.to_string() }.unwrap_or_default());
        Ok(format!("works, default render endpoint {id:?}"))
    })();
    report::kv("MMDeviceEnumerator (cpal)", match result {
        Ok(s) => s,
        Err(e) => e,
    });
}

/// XAudio2, the planned UWP sound path (phase 4): create the engine and a mastering voice, then
/// play a short, quiet 440 Hz beep. If the user hears it, sound output works.
fn audio_xaudio2() {
    use windows::Win32::Media::Audio::XAudio2::{
        IXAudio2, IXAudio2MasteringVoice, IXAudio2SourceVoice, XAUDIO2_BUFFER, XAUDIO2_END_OF_STREAM,
        XAUDIO2_VOICE_DETAILS,
    };
    use windows::Win32::Media::Audio::{AudioCategory_GameEffects, WAVE_FORMAT_PCM, WAVEFORMATEX};
    use windows::core::{HRESULT, Interface};
    type CreateFn = unsafe extern "system" fn(*mut *mut c_void, u32, u32, u32) -> HRESULT;

    let result = (|| -> Result<String, String> {
        let lib = load("xaudio2_9.dll").map_err(|e| format!("xaudio2_9.dll: {e}"))?;
        let create: CreateFn = unsafe { std::mem::transmute(symbol(lib, "XAudio2CreateWithVersionInfo")?) };
        let mut raw = std::ptr::null_mut();
        // Flags 0, XAUDIO2_USE_DEFAULT_PROCESSOR (0), NTDDI_WIN10.
        unsafe { create(&mut raw, 0, 0, 0x0A00_0000) }.ok().map_err(|e| format!("XAudio2Create: {e}"))?;
        let engine = unsafe { IXAudio2::from_raw(raw) };

        let mut master: Option<IXAudio2MasteringVoice> = None;
        unsafe { engine.CreateMasteringVoice(&mut master, 0, 0, 0, None, None, AudioCategory_GameEffects) }
            .map_err(|e| format!("CreateMasteringVoice: {e}"))?;
        let master = master.ok_or("no mastering voice")?;
        let details: XAUDIO2_VOICE_DETAILS = unsafe { master.GetVoiceDetails() };

        // 0.4 s of 440 Hz at 48 kHz, 16-bit mono, quiet.
        let rate = 48_000u32;
        let samples: Vec<i16> = (0..rate * 2 / 5)
            .map(|i| ((i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 3000.0) as i16)
            .collect();
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut source: Option<IXAudio2SourceVoice> = None;
        unsafe { engine.CreateSourceVoice(&mut source, &format, 0, 2.0, None, None, None) }
            .map_err(|e| format!("CreateSourceVoice: {e}"))?;
        let source = source.ok_or("no source voice")?;
        let buffer = XAUDIO2_BUFFER {
            Flags: XAUDIO2_END_OF_STREAM,
            AudioBytes: (samples.len() * 2) as u32,
            pAudioData: samples.as_ptr().cast(),
            ..Default::default()
        };
        unsafe { source.SubmitSourceBuffer(&buffer, None) }.map_err(|e| format!("SubmitSourceBuffer: {e}"))?;
        unsafe { source.Start(0, 0) }.map_err(|e| format!("Start: {e}"))?;
        std::thread::sleep(Duration::from_millis(500));
        unsafe {
            let _ = source.Stop(0, 0);
            source.DestroyVoice();
            master.DestroyVoice();
        }
        drop(engine);
        Ok(format!(
            "works: mastering voice {} channels at {} Hz; played a 0.4 s beep",
            { details.InputChannels },
            { details.InputSampleRate }
        ))
    })();
    report::kv("XAudio2", match result {
        Ok(s) => s,
        Err(e) => e,
    });
}

fn environment() -> Res {
    let mut names: Vec<String> = std::env::vars_os().map(|(k, _)| k.to_string_lossy().into_owned()).collect();
    names.sort();
    report::kv("names", names.join(", "));
    for key in ["TEMP", "TMP", "LOCALAPPDATA", "APPDATA", "USERPROFILE", "HOME"] {
        report::kv(key, format!("{:?}", std::env::var_os(key)));
    }
    Ok(())
}

/// Times a closure, for the report.
pub fn timed<T>(f: impl FnOnce() -> T) -> (T, Duration) {
    let start = Instant::now();
    let value = f();
    (value, start.elapsed())
}
