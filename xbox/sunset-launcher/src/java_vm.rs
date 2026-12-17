//! A Java virtual machine inside Sunset's own process, through the Java Invocation API
//! (`JNI_CreateJavaVM`, from the public JNI specification), for the console to run horizon-prepare's
//! Java steps itself (unofficial Xbox port). Build 55's spike showed the packaged runtime
//! (`java\runtime` beside the exe) starts in about 0.4 s on a Series X.
//!
//! HotSpot can't start a second virtual machine in a process once one has run, so [`call`] works
//! once per app start; a second call says to restart Sunset. The virtual machine isn't ended:
//! it stays, idle, until the app restarts.

use std::ffi::{CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_FLAGS, LoadLibraryExW,
};
use windows::core::{HSTRING, s, w};

/// `LOAD_WITH_ALTERED_SEARCH_PATH`: a DLL loaded by its full path finds its own imports beside it.
const ALTERED_SEARCH_PATH: LOAD_LIBRARY_FLAGS = LOAD_LIBRARY_FLAGS(0x8);

/// `JNI_VERSION_1_8`: any Java from 8 on takes it.
const JNI_VERSION: i32 = 0x0001_0008;

/// A virtual machine was started in this process.
static STARTED: AtomicBool = AtomicBool::new(false);

/// A virtual machine was started in this app start.
pub fn started() -> bool {
    STARTED.load(Ordering::SeqCst)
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

/// Starts the virtual machine with `options` (the class path among them) on a thread of its own
/// with a large stack (Mojang's code runs deep), calls `class`'s `static void method(String)`
/// with `argument`, and ends the virtual machine. Blocking. Once per app start.
pub fn call(options: Vec<String>, class: &str, method: &str, argument: &str) -> Result<(), String> {
    if STARTED.swap(true, Ordering::SeqCst) {
        return Err("Java already ran in this app start: close Sunset and open it again.".into());
    }
    let (class, method, argument) = (class.to_owned(), method.to_owned(), argument.to_owned());
    std::thread::Builder::new()
        .name("java".into())
        .stack_size(64 << 20)
        .spawn(move || run(&options, &class, &method, &argument))
        .map_err(|e| format!("no thread for Java: {e}"))?
        .join()
        .map_err(|_| "Java's thread panicked".to_owned())?
}

fn run(texts: &[String], class: &str, method: &str, argument: &str) -> Result<(), String> {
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

    let env = env as *mut Env;
    let class_name = CString::new(class).map_err(|_| "class name")?;
    let method_name = CString::new(method).map_err(|_| "method name")?;
    let text = CString::new(argument).map_err(|_| "a NUL in the argument")?;
    let started = Instant::now();
    // SAFETY: env is this thread's, from JNI_CreateJavaVM; the strings are valid C strings.
    let called = unsafe {
        (|| {
            let found = env_fn::<FindClass>(env, FIND_CLASS)(env, class_name.as_ptr());
            if found.is_null() {
                describe(env);
                return Err(format!("{class} wasn't found"));
            }
            let id = env_fn::<GetStaticMethodId>(env, GET_STATIC_METHOD_ID)(
                env,
                found,
                method_name.as_ptr(),
                c"(Ljava/lang/String;)V".as_ptr(),
            );
            if id.is_null() {
                describe(env);
                return Err(format!("{class}.{method}(String) wasn't found"));
            }
            let string = env_fn::<NewStringUtf>(env, NEW_STRING_UTF)(env, text.as_ptr());
            let value = Value { object: string };
            env_fn::<CallStaticVoidMethodA>(env, CALL_STATIC_VOID_METHOD_A)(env, found, id, &value);
            if env_fn::<ExceptionCheck>(env, EXCEPTION_CHECK)(env) != 0 {
                describe(env);
                return Err(format!("{class}.{method} threw (above)"));
            }
            Ok(())
        })()
    };
    println!("Java: {class}.{method} returned after {} ms.", started.elapsed().as_millis());

    // Detached, not destroyed: DestroyJavaVM waits for every non-daemon thread, and Mojang's
    // code may leave executors running. The virtual machine lives on until the app restarts.
    // SAFETY: the vm from JNI_CreateJavaVM, on the thread that made it.
    let code = unsafe {
        let vm = vm as *mut *const *const c_void;
        let detach: unsafe extern "system" fn(*mut *const *const c_void) -> i32 =
            std::mem::transmute(*(*vm).add(DETACH_CURRENT_THREAD));
        detach(vm)
    };
    println!("Java: this thread left the virtual machine ({code}).");
    called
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

// Places in the JNI function tables (JNINativeInterface_, JNIInvokeInterface_), fixed by the
// specification.
const FIND_CLASS: usize = 6;
const EXCEPTION_DESCRIBE: usize = 16;
const GET_STATIC_METHOD_ID: usize = 113;
const CALL_STATIC_VOID_METHOD_A: usize = 143;
const NEW_STRING_UTF: usize = 167;
const EXCEPTION_CHECK: usize = 228;
const DETACH_CURRENT_THREAD: usize = 5;

type FindClass = unsafe extern "system" fn(*mut Env, *const c_char) -> *mut c_void;
type ExceptionDescribe = unsafe extern "system" fn(*mut Env);
type GetStaticMethodId =
    unsafe extern "system" fn(*mut Env, *mut c_void, *const c_char, *const c_char) -> *mut c_void;
type CallStaticVoidMethodA =
    unsafe extern "system" fn(*mut Env, *mut c_void, *mut c_void, *const Value);
type NewStringUtf = unsafe extern "system" fn(*mut Env, *const c_char) -> *mut c_void;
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
