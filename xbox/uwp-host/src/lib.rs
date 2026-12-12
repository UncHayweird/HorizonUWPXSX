//! Starts a game as a UWP app, for the unofficial Xbox port. Written for the port from the public
//! WinRT documentation (`Windows.ApplicationModel.Core`, `Windows.Storage`).
//!
//! CoreApplication gives a UWP app one view: a CoreWindow owned by a thread the system starts,
//! with the executable's stack reserve. The game runs entirely on that thread, inside
//! `IFrameworkView::Run`, so winit's UWP backend can drive the window from there.
//!
//! A UWP app has no console and may write only to its own folders, so the host also:
//! - sends standard output and standard error to `output.txt` in LocalState, where Device
//!   Portal's file explorer can fetch it;
//! - points the variables that name data folders (`APPDATA`, `HOME`, `HORIZON_HOME`, ...) into
//!   LocalState, so nothing tries to write where the app may not;
//! - sizes the game's thread pools to the processors the console gives it
//!   (`HORIZON_WORKER_THREADS`): an Xbox game sees 8 but gets 6.

#![cfg(target_vendor = "uwp")]

mod game_files;

use std::ffi::OsString;
use std::fs::File;
use std::io::Write;
use std::os::windows::io::AsRawHandle;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::Mutex;

use windows::ApplicationModel::Core::{
    CoreApplication, CoreApplicationView, IFrameworkView, IFrameworkView_Impl,
    IFrameworkViewSource, IFrameworkViewSource_Impl,
};
use windows::Storage::ApplicationData;
use windows::UI::Core::{CoreProcessEventsOption, CoreWindow};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Console::{STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
use windows::Win32::System::SystemInformation::{
    GetSystemCpuSetInformation, SYSTEM_CPU_SET_INFORMATION,
};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows_core::{HSTRING, Ref, Result, implement};

/// The exit code when the app can't start at all (EX_SOFTWARE).
const CANNOT_START: i32 = 70;

/// The app's folders. Everything it keeps is under LocalState, the one folder a UWP app may write
/// that also survives updates, and that Device Portal's file explorer shows.
#[derive(Clone, Debug)]
pub struct Folders {
    pub local_state: PathBuf,
    /// The package's temporary folder; the system may empty it between runs.
    pub temporary: Option<PathBuf>,
}

impl Folders {
    /// Saves, `options.txt` and resource packs (the game's `--game-dir`).
    pub fn game(&self) -> PathBuf {
        self.local_state.join("game")
    }

    /// Logs and crash reports (`--home`, `HORIZON_HOME`).
    pub fn home(&self) -> PathBuf {
        self.local_state.join("home")
    }

    /// The prepared game data, made on a PC and copied here (`--resources`).
    pub fn resources(&self) -> PathBuf {
        self.local_state.join("resources")
    }

    /// This run's standard output and standard error.
    pub fn output(&self) -> PathBuf {
        self.local_state.join("output.txt")
    }

    /// The arguments to start the game with: a UWP app's own command line holds only the
    /// system's `-ServerName:` switch.
    pub fn game_arguments(&self) -> Vec<OsString> {
        vec![
            "--game-dir".into(),
            self.game().into_os_string(),
            "--home".into(),
            self.home().into_os_string(),
            "--resources".into(),
            self.resources().into_os_string(),
        ]
    }
}

type Game = Box<dyn FnOnce(&Folders) + Send>;

/// Runs `game` as this UWP app's one view, on the CoreWindow's thread, then ends the process.
/// Call it first in `main`, before any other thread starts.
pub fn run(game: impl FnOnce(&Folders) + Send + 'static) -> ! {
    // SAFETY: first call on the process's only thread; the host makes this thread an MTA one
    // before CoreApplication starts the view's own thread.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };

    let folders = match local_state() {
        Ok(local_state) => Folders { local_state, temporary: temporary_folder() },
        // Without LocalState there is nowhere to write even the reason.
        Err(_) => std::process::exit(CANNOT_START),
    };
    for folder in [folders.game(), folders.home(), folders.resources()] {
        let _ = std::fs::create_dir_all(folder);
    }
    capture_output(&folders);
    report_crashes();
    // SAFETY: no other thread exists yet, so nothing reads the environment while it changes.
    unsafe { redirect_data_folders(&folders) };

    println!(
        "Sunset, an unofficial Xbox port of Horizon (personal build, not made or supported by \
         Horizon's developers, Mojang or Microsoft). Host {}, build {}.",
        env!("CARGO_PKG_VERSION"),
        option_env!("XBOX_BUILD_ID").unwrap_or("local"),
    );
    println!("LocalState: {}", folders.local_state.display());
    let source: IFrameworkViewSource =
        ViewSource { game: Mutex::new(Some(Box::new(game))), folders }.into();
    if let Err(error) = CoreApplication::Run(&source) {
        eprintln!("CoreApplication::Run failed: {error}");
        let _ = std::io::stderr().flush();
        std::process::exit(CANNOT_START);
    }
    let _ = std::io::stdout().flush();
    std::process::exit(0)
}

/// How many logical processors the system gives this process, from its CPU sets: an Xbox game
/// sees 8 but 2 belong to the system (phase 0 test). None where no set is marked as this
/// process's, as on a desktop PC.
/// Logs the cores and memory the system gave the app, and sizes Horizon's thread pools to the
/// cores. Called once the window is up: the phase 0 test found a Game's own cores from there,
/// and a check before `CoreApplication::Run` found none on a Game (console test 1 of build 2).
fn report_resources() {
    let mut allotted = allotted_processors();
    // In case the system hands them out a moment after the window comes up.
    for _ in 0..10 {
        if allotted.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        allotted = allotted_processors();
    }
    if let Some(count) = allotted
        && std::env::var_os("HORIZON_WORKER_THREADS").is_none()
    {
        // SAFETY: the game, the only Rust code that reads the environment, hasn't started; the
        // system's own threads use Windows' environment calls, which lock the block themselves.
        unsafe { std::env::set_var("HORIZON_WORKER_THREADS", count.to_string()) };
    }
    println!(
        "Processors: {} visible, {} given to this game alone.",
        std::thread::available_parallelism().map_or(0, |n| n.get()),
        allotted.map_or_else(|| "none".to_string(), |count| count.to_string()),
    );
    // A Game gets about 5 GiB and cores of its own; an App gets about 1 GiB and shares the
    // system's cores. Dev Home's "App type" setting decides which.
    let memory_limit = windows::System::MemoryManager::AppMemoryUsageLimit().unwrap_or(0);
    println!("Memory limit: {:.2} GiB.", memory_limit as f64 / (1u64 << 30) as f64);
    if memory_limit > 0 && memory_limit < 3 << 30 {
        println!(
            "This looks like it runs as an App, not a Game (less memory, no cores of its own). In \
             Dev Home, highlight it, press View, then View details, and set App type to Game."
        );
    } else if allotted.is_none() {
        println!(
            "No cores of its own found; Horizon sizes its thread pools to every processor it sees."
        );
    }
}

fn allotted_processors() -> Option<usize> {
    /// `SYSTEM_CPU_SET_INFORMATION_ALLOCATED_TO_TARGET_PROCESS`.
    const TO_THIS_PROCESS: u8 = 4;
    // SAFETY: a pseudo-handle for this process; it needs no closing.
    let process = unsafe { GetCurrentProcess() };
    let mut length = 0u32;
    // SAFETY: a size query, with no buffer.
    let _ = unsafe { GetSystemCpuSetInformation(None, 0, &mut length, Some(process), None) };
    if length == 0 {
        return None;
    }
    // u64s, so each entry (a multiple of 8 bytes) is aligned for its fields.
    let mut buffer = vec![0u64; (length as usize).div_ceil(8)];
    // SAFETY: the buffer holds `length` bytes, as the size query asked.
    let filled = unsafe {
        GetSystemCpuSetInformation(
            Some(buffer.as_mut_ptr().cast::<SYSTEM_CPU_SET_INFORMATION>()),
            length,
            &mut length,
            Some(process),
            None,
        )
    };
    if !filled.as_bool() {
        return None;
    }
    let base = buffer.as_ptr().cast::<u8>();
    let (mut offset, mut count) = (0usize, 0usize);
    while offset + size_of::<SYSTEM_CPU_SET_INFORMATION>() <= length as usize {
        // SAFETY: an entry the call wrote, inside the buffer (checked above), 8-byte aligned.
        let entry = unsafe { &*base.add(offset).cast::<SYSTEM_CPU_SET_INFORMATION>() };
        if entry.Size == 0 {
            break;
        }
        // SAFETY: the only kind of entry is a CPU set, and its flags are plain bits.
        let flags = unsafe { entry.Anonymous.CpuSet.Anonymous1.AllFlags };
        if flags & TO_THIS_PROCESS != 0 {
            count += 1;
        }
        offset += entry.Size as usize;
    }
    (count > 0).then_some(count)
}

fn local_state() -> Result<PathBuf> {
    let path = ApplicationData::Current()?.LocalFolder()?.Path()?;
    Ok(PathBuf::from(path.to_os_string()))
}

fn temporary_folder() -> Option<PathBuf> {
    let path = ApplicationData::Current().ok()?.TemporaryFolder().ok()?.Path().ok()?;
    Some(PathBuf::from(path.to_os_string()))
}

/// Prints why the game stopped when a native fault ends it, which leaves no panic message (on
/// UWP, Rust does not report a stack overflow either): the code, the address, the exe's base
/// (the offset between them is looked up in `horizon_client.pdb`) and the thread. Looked up at
/// run time, as the import audit's list does not show the console has it.
fn report_crashes() {
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::System::LibraryLoader::{
        GetModuleFileNameW, GetModuleHandleW, GetProcAddress,
    };
    use windows::core::{s, w};

    #[repr(C)]
    struct Record {
        code: u32,
        flags: u32,
        inner: *const Record,
        address: usize,
        count: u32,
        information: [usize; 15],
    }
    #[repr(C)]
    struct Pointers {
        record: *const Record,
        context: *const std::ffi::c_void,
    }
    type Filter = unsafe extern "system" fn(*const Pointers) -> i32;

    unsafe extern "system" fn filter(pointers: *const Pointers) -> i32 {
        // SAFETY: the system passes a valid record for the exception being raised.
        let record = unsafe { &*(*pointers).record };
        // The module holding the address: build 6's crash was in a system DLL, where an offset
        // from the exe meant nothing. GetModuleHandleExW is looked up like the filter itself.
        let mut module = HMODULE::default();
        // SAFETY: kernel32 is loaded; GetModuleHandleExW with FROM_ADDRESS (4) and
        // UNCHANGED_REFCOUNT (2) reads the address only to find its module.
        let found = unsafe { GetModuleHandleW(w!("kernel32.dll")) }
            .ok()
            .and_then(|kernel32| unsafe { GetProcAddress(kernel32, s!("GetModuleHandleExW")) })
            .is_some_and(|f| {
                let f: unsafe extern "system" fn(u32, usize, *mut HMODULE) -> i32 =
                    unsafe { std::mem::transmute(f) };
                unsafe { f(4 | 2, record.address, &mut module) != 0 }
            });
        let mut name = [0u16; 260];
        // SAFETY: `module` is a loaded module; the buffer's length is passed with it.
        let len = if found { unsafe { GetModuleFileNameW(Some(module), &mut name) } } else { 0 };
        let name = String::from_utf16_lossy(&name[..len as usize]);
        let thread = std::thread::current();
        eprintln!(
            "The game crashed: exception {:#010x} at {:#x} ({} + {:#x}) on thread {:?}.",
            record.code,
            record.address,
            if name.is_empty() { "unknown module" } else { &name },
            record.address.wrapping_sub(module.0 as usize),
            thread.name().unwrap_or("unnamed"),
        );
        if record.code == 0xC000_0005 && record.count >= 2 {
            let kind = ["reading", "writing"].get(record.information[0]).unwrap_or(&"running");
            eprintln!("  Access violation {kind} {:#x}.", record.information[1]);
        }
        0 // EXCEPTION_CONTINUE_SEARCH: the system ends the process as before.
    }

    // SAFETY: kernel32 is loaded in every process; the name is a valid C string.
    let set = unsafe { GetModuleHandleW(w!("kernel32.dll")) }.ok().and_then(|kernel32| unsafe {
        GetProcAddress(kernel32, s!("SetUnhandledExceptionFilter"))
    });
    match set {
        Some(set) => {
            // SAFETY: SetUnhandledExceptionFilter takes a filter and returns the previous one.
            let set: unsafe extern "system" fn(Option<Filter>) -> Option<Filter> =
                unsafe { std::mem::transmute(set) };
            unsafe { set(Some(filter)) };
        }
        None => eprintln!("No crash reports: SetUnhandledExceptionFilter not found."),
    }
}

/// Sends standard output and standard error to `output.txt`, keeping the last run's as
/// `output-previous.txt`. Rust's standard streams look the handle up on every write.
fn capture_output(folders: &Folders) {
    let path = folders.output();
    let _ = std::fs::rename(&path, folders.local_state.join("output-previous.txt"));
    let Ok(file) = File::create(&path) else {
        return;
    };
    let handle = HANDLE(file.as_raw_handle());
    // SAFETY: `handle` is an open file, kept open for the rest of the process (forgotten below).
    unsafe {
        let _ = SetStdHandle(STD_OUTPUT_HANDLE, handle);
        let _ = SetStdHandle(STD_ERROR_HANDLE, handle);
    }
    std::mem::forget(file);
}

/// Points the variables that name data folders into LocalState. The user's own profile folders
/// exist on the console but a UWP app may not write there.
///
/// # Safety
///
/// No other thread may read or write the environment meanwhile.
unsafe fn redirect_data_folders(folders: &Folders) {
    let local = &folders.local_state;
    let mut set = vec![
        ("HORIZON_HOME", folders.home()),
        ("HOME", local.clone()),
        ("USERPROFILE", local.clone()),
        ("APPDATA", local.join("AppData").join("Roaming")),
        ("LOCALAPPDATA", local.join("AppData").join("Local")),
    ];
    if let Some(temporary) = &folders.temporary {
        set.push(("TEMP", temporary.clone()));
        set.push(("TMP", temporary.clone()));
    }
    for (name, path) in set {
        let _ = std::fs::create_dir_all(&path);
        // SAFETY: the caller guarantees no other thread uses the environment now.
        unsafe { std::env::set_var(name, path) };
    }
}

#[implement(IFrameworkViewSource)]
struct ViewSource {
    game: Mutex<Option<Game>>,
    folders: Folders,
}

impl IFrameworkViewSource_Impl for ViewSource_Impl {
    fn CreateView(&self) -> Result<IFrameworkView> {
        let game = self.game.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
        Ok(View { game: Mutex::new(game), folders: self.folders.clone() }.into())
    }
}

#[implement(IFrameworkView)]
struct View {
    game: Mutex<Option<Game>>,
    folders: Folders,
}

impl IFrameworkView_Impl for View_Impl {
    fn Initialize(&self, _view: Ref<CoreApplicationView>) -> Result<()> {
        Ok(())
    }

    fn SetWindow(&self, _window: Ref<CoreWindow>) -> Result<()> {
        Ok(())
    }

    fn Load(&self, _entry_point: &HSTRING) -> Result<()> {
        Ok(())
    }

    /// Runs the game on this, the CoreWindow's thread. Returning ends the app.
    fn Run(&self) -> Result<()> {
        // Take down the splash screen now; the game shows its own loading screen soon after.
        if let Ok(window) = CoreWindow::GetForCurrentThread() {
            let _ = window.Activate();
        }
        report_resources();
        // Unpack game files uploaded since the last start, keeping the window answering the
        // system meanwhile.
        let dispatcher = CoreWindow::GetForCurrentThread().and_then(|w| w.Dispatcher()).ok();
        game_files::unpack_uploaded(&self.folders, || {
            if let Some(dispatcher) = &dispatcher {
                let _ = dispatcher.ProcessEvents(CoreProcessEventsOption::ProcessAllIfPresent);
            }
        });
        let game = self.game.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
        if let Some(game) = game {
            let folders = self.folders.clone();
            // A panic must not unwind into the system's code that called Run.
            if std::panic::catch_unwind(AssertUnwindSafe(move || game(&folders))).is_err() {
                eprintln!("The game stopped with a panic; its message is above.");
            }
        }
        let _ = std::io::stdout().flush();
        let _ = std::io::stderr().flush();
        Ok(())
    }

    fn Uninitialize(&self) -> Result<()> {
        Ok(())
    }
}
