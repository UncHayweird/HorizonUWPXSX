//! A Java virtual machine inside Sunset's own process, through the Java Invocation API
//! (`JNI_CreateJavaVM`, from the public JNI specification), for the console to run horizon-prepare's
//! Java steps itself (unofficial Xbox port). Build 55's spike showed the packaged runtime
//! (`java\runtime` beside the exe) starts in about 0.4 s on a Series X.
//!
//! HotSpot can't start a second virtual machine in a process once one has run, so [`start`] makes
//! one per app start and keeps it: it lives, on a thread of its own with a large stack (Mojang's
//! code runs deep), until the app ends. [`request`] hands that thread a call and waits for its
//! answer; calls from any thread run there one at a time.

use std::ffi::{CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_FLAGS, LoadLibraryExW,
};
use windows::core::{HSTRING, s, w};

/// `LOAD_WITH_ALTERED_SEARCH_PATH`: a DLL loaded by its full path finds its own imports beside it.
const ALTERED_SEARCH_PATH: LOAD_LIBRARY_FLAGS = LOAD_LIBRARY_FLAGS(0x8);

/// `JNI_VERSION_1_8`: any Java from 8 on takes it.
const JNI_VERSION: i32 = 0x0001_0008;

/// A call for Java's thread: `class.method(argument)`, a static `String method(String)`, and
/// where its answer goes.
struct Job {
    class: String,
    method: String,
    argument: String,
    answer: Sender<Result<String, String>>,
}

/// How long a call may take, as horizon-prepare gives a Java process on a PC.
const TIMEOUT: Duration = Duration::from_secs(3600);

/// A call outlived [`TIMEOUT`]: Java's thread is still in it, and can't be stopped, so later
/// calls fail at once instead of queueing behind it.
static STUCK: AtomicBool = AtomicBool::new(false);

/// Java's thread, once [`start`] ran: where calls go, or why it couldn't start.
static VM: OnceLock<Result<Mutex<Sender<Job>>, String>> = OnceLock::new();

/// A virtual machine was started (or tried) in this app start.
pub fn started() -> bool {
    VM.get().is_some()
}

/// Java can't be used again in this app start: it failed to start, or a call is [`STUCK`] in it.
/// One that started fine is reused by [`start`].
pub fn unusable() -> bool {
    matches!(VM.get(), Some(Err(_))) || STUCK.load(Ordering::SeqCst)
}

/// The package's `java` folder (the runtime and Sunset's jars), when this build has one.
pub fn java_folder() -> Option<PathBuf> {
    let mut name = [0u16; 1024];
    // SAFETY: None names the exe; the buffer's length is passed with it.
    let len = unsafe { GetModuleFileNameW(None, &mut name) };
    let exe = PathBuf::from(String::from_utf16_lossy(&name[..len as usize]));
    let java = exe.parent()?.join("java");
    java.join("runtime").join("bin").join("server").join("jvm.dll").is_file().then_some(java)
}

/// Loads a DLL by its full path, saying what happened.
fn load(path: &Path) -> Result<HMODULE, String> {
    // SAFETY: a full path to a DLL in the package; its imports are found beside it.
    unsafe { LoadLibraryExW(&HSTRING::from(path), None, ALTERED_SEARCH_PATH) }
        .map_err(|error| format!("{} didn't load: {error}", path.display()))
}

/// Starts the virtual machine with `options` (the class path among them) on Java's thread, once
/// per app start. A later call keeps the one that started, whatever its options, or says again
/// why it couldn't start. Blocking until it has started.
pub fn start(options: Vec<String>) -> Result<(), String> {
    VM.get_or_init(|| {
        let (jobs, inbox) = channel::<Job>();
        let (ready, started) = channel::<Result<(), String>>();
        let spawned =
            std::thread::Builder::new().name("java".into()).stack_size(64 << 20).spawn(move || {
                let env = match create(&options) {
                    Ok(env) => {
                        let _ = ready.send(Ok(()));
                        env
                    }
                    Err(why) => {
                        let _ = ready.send(Err(why));
                        return;
                    }
                };
                // The virtual machine lives on this thread until the app ends: DestroyJavaVM
                // would wait for every non-daemon thread Mojang's code leaves running.
                for job in inbox {
                    // SAFETY: env is this thread's, from JNI_CreateJavaVM.
                    let answer = unsafe { call(env, &job.class, &job.method, &job.argument) };
                    let _ = job.answer.send(answer);
                }
            });
        match spawned {
            Err(e) => Err(format!("no thread for Java: {e}")),
            Ok(_) => match started.recv() {
                Ok(Ok(())) => Ok(Mutex::new(jobs)),
                Ok(Err(why)) => Err(why),
                Err(_) => Err("Java's thread stopped while Java started".to_owned()),
            },
        }
    })
    .as_ref()
    .map(|_| ())
    .map_err(Clone::clone)
}

/// Calls `class`'s `static String method(String)` with `argument` on Java's thread, waiting for
/// its answer. [`start`] first.
pub fn request(class: &str, method: &str, argument: &str) -> Result<String, String> {
    let jobs = match VM.get() {
        Some(Ok(jobs)) => jobs,
        Some(Err(why)) => return Err(why.clone()),
        None => return Err("Java hasn't started".to_owned()),
    };
    if STUCK.load(Ordering::SeqCst) {
        return Err(
            "Java is still in a call that took over an hour: close Sunset and open it again"
                .to_owned(),
        );
    }
    let (answer, answered) = channel();
    let job = Job {
        class: class.to_owned(),
        method: method.to_owned(),
        argument: argument.to_owned(),
        answer,
    };
    jobs.lock()
        .unwrap_or_else(|e| e.into_inner())
        .send(job)
        .map_err(|_| "Java's thread has stopped".to_owned())?;
    match answered.recv_timeout(TIMEOUT) {
        Ok(answer) => answer,
        Err(RecvTimeoutError::Timeout) => {
            STUCK.store(true, Ordering::SeqCst);
            Err(format!("{class}.{method} took over an hour and was given up"))
        }
        Err(RecvTimeoutError::Disconnected) => {
            Err("Java's thread stopped during a call".to_owned())
        }
    }
}

/// Loads the runtime and creates the virtual machine on this thread: its JNIEnv.
fn create(texts: &[String]) -> Result<*mut Env, String> {
    let java = java_folder().ok_or("This build has no Java runtime.")?;
    let bin = java.join("runtime").join("bin");
    // The runtime's own C runtime first (the console has no desktop vcruntime140.dll), so the
    // runtime's DLLs find it loaded whichever folder they are in.
    for name in ["vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll"] {
        let dll = bin.join(name);
        if dll.is_file() {
            load(&dll)?;
        }
    }
    let jvm = load(&bin.join("server").join("jvm.dll"))?;
    // SAFETY: the name is a valid C string; the module is loaded.
    let create = unsafe { GetProcAddress(jvm, s!("JNI_CreateJavaVM")) }
        .ok_or("jvm.dll has no JNI_CreateJavaVM")?;
    // SAFETY: the Invocation API's signature for JNI_CreateJavaVM.
    let create: unsafe extern "system" fn(
        *mut *mut c_void,
        *mut *mut c_void,
        *mut InitArgs,
    ) -> i32 = unsafe { std::mem::transmute(create) };

    let mut texts = texts.to_vec();
    // Extra options from environment.txt, one string separated by spaces.
    if let Ok(extra) = std::env::var("SUNSET_JAVA_OPTIONS") {
        texts.extend(extra.split_whitespace().map(str::to_owned));
    }
    for text in &texts {
        println!("Java: option {text}");
    }
    let strings: Vec<CString> = texts
        .iter()
        .map(|text| CString::new(text.as_str()).map_err(|_| format!("a NUL in option {text}")))
        .collect::<Result<_, _>>()?;
    let mut options: Vec<VmOption> = strings
        .iter()
        .map(|text| VmOption { text: text.as_ptr(), extra: std::ptr::null_mut() })
        .collect();
    // The virtual machine's own messages, and its exit and abort, come through these hooks: its
    // standard output is the C runtime's, which a UWP app's doesn't have.
    options.push(VmOption { text: c"vfprintf".as_ptr(), extra: vm_print as *mut c_void });
    options.push(VmOption { text: c"exit".as_ptr(), extra: vm_exit as *mut c_void });
    options.push(VmOption { text: c"abort".as_ptr(), extra: vm_abort as *mut c_void });
    let mut args = InitArgs {
        version: JNI_VERSION,
        count: options.len() as i32,
        options: options.as_mut_ptr(),
        ignore_unrecognized: 0,
    };

    let started = Instant::now();
    let mut vm: *mut c_void = std::ptr::null_mut();
    let mut env: *mut c_void = std::ptr::null_mut();
    // SAFETY: the arguments live through the call; vm and env are written by it.
    let code = unsafe { create(&mut vm, &mut env, &mut args) };
    if code != 0 || env.is_null() {
        return Err(format!("JNI_CreateJavaVM returned {code}"));
    }
    println!("Java: the virtual machine started in {} ms.", started.elapsed().as_millis());
    Ok(env as *mut Env)
}

/// `class.method(argument)` on this thread, a static `String method(String)`.
///
/// # Safety
///
/// `env` is this thread's live JNIEnv.
unsafe fn call(env: *mut Env, class: &str, method: &str, argument: &str) -> Result<String, String> {
    let class_name = CString::new(class.replace('.', "/")).map_err(|_| "a NUL in the class")?;
    let method_name = CString::new(method).map_err(|_| "a NUL in the method")?;
    let text: Vec<u16> = argument.encode_utf16().collect();
    let started = Instant::now();
    // SAFETY: by the caller's promise; every reference made here is freed with its frame.
    let result = unsafe {
        if env_fn::<PushLocalFrame>(env, PUSH_LOCAL_FRAME)(env, 16) != 0 {
            describe(env);
            return Err("Java has no room for a call".to_owned());
        }
        let result = (|| {
            let found = env_fn::<FindClass>(env, FIND_CLASS)(env, class_name.as_ptr());
            if found.is_null() {
                describe(env);
                return Err(format!("{class} wasn't found"));
            }
            let id = env_fn::<GetStaticMethodId>(env, GET_STATIC_METHOD_ID)(
                env,
                found,
                method_name.as_ptr(),
                c"(Ljava/lang/String;)Ljava/lang/String;".as_ptr(),
            );
            if id.is_null() {
                describe(env);
                return Err(format!("{class}.{method}(String) wasn't found"));
            }
            let string =
                env_fn::<NewString>(env, NEW_STRING)(env, text.as_ptr(), text.len() as i32);
            if string.is_null() {
                describe(env);
                return Err("Java has no room for the call's text".to_owned());
            }
            let value = Value { object: string };
            let answer = env_fn::<CallStaticObjectMethodA>(env, CALL_STATIC_OBJECT_METHOD_A)(
                env, found, id, &value,
            );
            if env_fn::<ExceptionCheck>(env, EXCEPTION_CHECK)(env) != 0 {
                describe(env);
                return Err(format!("{class}.{method} threw (above)"));
            }
            if answer.is_null() {
                return Ok(String::new());
            }
            let len = env_fn::<GetStringLength>(env, GET_STRING_LENGTH)(env, answer);
            let chars =
                env_fn::<GetStringChars>(env, GET_STRING_CHARS)(env, answer, std::ptr::null_mut());
            if chars.is_null() {
                describe(env);
                return Err("Java's answer couldn't be read".to_owned());
            }
            let read =
                String::from_utf16_lossy(std::slice::from_raw_parts(chars, len.max(0) as usize));
            env_fn::<ReleaseStringChars>(env, RELEASE_STRING_CHARS)(env, answer, chars);
            Ok(read)
        })();
        env_fn::<PopLocalFrame>(env, POP_LOCAL_FRAME)(env, std::ptr::null_mut());
        result
    };
    if started.elapsed().as_secs() >= 1 {
        println!("Java: {class}.{method} answered after {} ms.", started.elapsed().as_millis());
    }
    result
}

/// Prints the pending Java exception (to `output.txt`, Java's `System.err`) and clears it.
unsafe fn describe(env: *mut Env) {
    // SAFETY: env is this thread's.
    unsafe { env_fn::<ExceptionDescribe>(env, EXCEPTION_DESCRIBE)(env) };
}

// The Java Invocation API's structures, as the JNI specification lays them out.

#[repr(C)]
struct VmOption {
    text: *const c_char,
    extra: *mut c_void,
}

#[repr(C)]
struct InitArgs {
    version: i32,
    count: i32,
    options: *mut VmOption,
    ignore_unrecognized: u8,
}

/// A JNIEnv: a pointer to the table of JNI functions.
type Env = *const *const c_void;

#[repr(C)]
union Value {
    object: *mut c_void,
    long: i64,
}

// Places in the JNI function table (JNINativeInterface_), fixed by the specification.
const FIND_CLASS: usize = 6;
const EXCEPTION_DESCRIBE: usize = 16;
const PUSH_LOCAL_FRAME: usize = 19;
const POP_LOCAL_FRAME: usize = 20;
const GET_STATIC_METHOD_ID: usize = 113;
const CALL_STATIC_OBJECT_METHOD_A: usize = 116;
const NEW_STRING: usize = 163;
const GET_STRING_LENGTH: usize = 164;
const GET_STRING_CHARS: usize = 165;
const RELEASE_STRING_CHARS: usize = 166;
const EXCEPTION_CHECK: usize = 228;

type FindClass = unsafe extern "system" fn(*mut Env, *const c_char) -> *mut c_void;
type ExceptionDescribe = unsafe extern "system" fn(*mut Env);
type PushLocalFrame = unsafe extern "system" fn(*mut Env, i32) -> i32;
type PopLocalFrame = unsafe extern "system" fn(*mut Env, *mut c_void) -> *mut c_void;
type GetStaticMethodId =
    unsafe extern "system" fn(*mut Env, *mut c_void, *const c_char, *const c_char) -> *mut c_void;
type CallStaticObjectMethodA =
    unsafe extern "system" fn(*mut Env, *mut c_void, *mut c_void, *const Value) -> *mut c_void;
type NewString = unsafe extern "system" fn(*mut Env, *const u16, i32) -> *mut c_void;
type GetStringLength = unsafe extern "system" fn(*mut Env, *mut c_void) -> i32;
type GetStringChars = unsafe extern "system" fn(*mut Env, *mut c_void, *mut u8) -> *const u16;
type ReleaseStringChars = unsafe extern "system" fn(*mut Env, *mut c_void, *const u16);
type ExceptionCheck = unsafe extern "system" fn(*mut Env) -> u8;

/// The function at `index` in env's table.
///
/// # Safety
///
/// `env` is a live JNIEnv and `F` is the type of the function at `index`.
unsafe fn env_fn<F: Copy>(env: *mut Env, index: usize) -> F {
    // SAFETY: by the caller's promise.
    unsafe {
        let slot = (*env).add(index);
        std::mem::transmute_copy(&*slot)
    }
}

/// The virtual machine's `vfprintf` hook: formats with the C runtime's own printf (looked up at
/// run time, as the host looks up what the console may lack) and prints it to `output.txt`.
unsafe extern "system" fn vm_print(
    _file: *mut c_void,
    format: *const c_char,
    args: *mut c_void,
) -> i32 {
    type Format = unsafe extern "C" fn(
        u64,
        *mut c_char,
        usize,
        *const c_char,
        *mut c_void,
        *mut c_void,
    ) -> i32;
    static FORMAT: std::sync::OnceLock<Option<Format>> = std::sync::OnceLock::new();
    let format_fn = FORMAT.get_or_init(|| {
        // SAFETY: valid names; ucrtbase is loaded in every process that uses the C runtime.
        let module = unsafe { GetModuleHandleW(w!("ucrtbase.dll")) }.ok()?;
        let f = unsafe { GetProcAddress(module, s!("__stdio_common_vsprintf")) }?;
        // SAFETY: the C runtime's signature for __stdio_common_vsprintf.
        Some(unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, Format>(f) })
    });
    let mut buffer = [0u8; 2048];
    let text = match format_fn {
        // SAFETY: options 2 is the standard snprintf behaviour; the buffer's size is passed.
        Some(f) => {
            let n = unsafe {
                f(2, buffer.as_mut_ptr().cast(), buffer.len(), format, std::ptr::null_mut(), args)
            };
            let n = if n < 0 { buffer.len() - 1 } else { (n as usize).min(buffer.len() - 1) };
            String::from_utf8_lossy(&buffer[..n]).into_owned()
        }
        // SAFETY: the format is a C string.
        None => unsafe { std::ffi::CStr::from_ptr(format) }.to_string_lossy().into_owned(),
    };
    // Its lines come in pieces, each ending its own way.
    eprint!("{text}");
    text.len() as i32
}

/// The virtual machine's `exit` hook: it is about to end the process.
unsafe extern "system" fn vm_exit(code: i32) {
    use std::io::Write;
    eprintln!("Java: the virtual machine is ending the app (exit code {code}).");
    let _ = std::io::stderr().flush();
}

/// The virtual machine's `abort` hook: it is about to abort the process.
unsafe extern "system" fn vm_abort() {
    use std::io::Write;
    eprintln!("Java: the virtual machine is aborting the app.");
    let _ = std::io::stderr().flush();
}
