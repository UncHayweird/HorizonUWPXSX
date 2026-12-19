// horizon-prepare's Java, inside Sunset's own process (unofficial Xbox port, LGPL-3.0-or-later).
// On a PC horizon-prepare starts Java processes: javac, exporter workers, the data generator. A
// UWP app can't start processes, so Sunset's host (java_vm.rs) keeps one Java virtual machine and
// sends each of those here instead, one at a time, on one Java thread with a large stack. Each
// former process gets a class loader of its own, so each has its own copy of Mojang's static
// state, and the loader is dropped when the process would have ended.
//
// It names no Mojang or Horizon type at compile time (they are found by name, at run time, in
// the console's own files), so it compiles in CI without them. It never calls System.exit: that
// would end Sunset.
package sunset.prepare;

import java.io.IOException;
import java.io.OutputStream;
import java.io.PrintStream;
import java.lang.reflect.InvocationTargetException;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

public final class Host {
    private Host() {}

    /** The virtual machine's own output (Sunset's output.txt): Bootstrap replaces System.out. */
    private static final PrintStream OUT = System.out;
    private static final PrintStream ERR = System.err;

    private static final String WORKER = "dev.horizonlab.parity.PrepareWorker";

    /**
     * A bootstrapped exporter worker: its loader, what puts its registries' tags back, and its
     * log, open until the worker closes (Mojang's log4j keeps the System.out it started with).
     */
    private record Worker(URLClassLoader loader, Object reset, PrintStream log) {}

    private static final Map<String, Worker> WORKERS = new HashMap<>();
    private static int next;

    private static void say(String line) {
        OUT.println("Java host: " + line);
        OUT.flush();
    }

    /**
     * Called by the host with one request: an operation on the first line, then `key=value`
     * lines (`arg=` once per argument, in order). Returns "ok:" and a value, or "error:" and why.
     */
    public static String call(String request) {
        String[] lines = request.split("\n", -1);
        String op = lines[0];
        Map<String, String> values = new HashMap<>();
        List<String> args = new ArrayList<>();
        for (int i = 1; i < lines.length; i++) {
            int eq = lines[i].indexOf('=');
            if (eq <= 0) continue;
            String key = lines[i].substring(0, eq), value = lines[i].substring(eq + 1);
            if (key.equals("arg")) args.add(value);
            else values.put(key, value);
        }
        long started = System.nanoTime();
        try {
            String value = switch (op) {
                case "javac" -> javac(values.get("log"), args);
                case "main" -> main(values.get("classpath"), values.get("class"), args, values.get("log"));
                case "worker" -> worker(values.get("classpath"), values.get("log"));
                case "run" -> run(values.get("id"), values.get("class"), args, values.get("log"));
                case "close" -> close(values.get("id"));
                default -> throw new IllegalArgumentException("unknown operation " + op);
            };
            return "ok:" + value;
        } catch (Throwable t) {
            Throwable cause = unwrap(t);
            try {
                say(op + " failed after " + ms(started) + " ms: " + cause);
            } catch (Throwable ignored) {
                // Reporting must not hide the failure.
            }
            return "error:" + cause;
        } finally {
            // Bootstrap replaces System.out and System.err for the whole process.
            System.setOut(OUT);
            System.setErr(ERR);
        }
    }

    private static long ms(long since) {
        return (System.nanoTime() - since) / 1_000_000;
    }

    private static Throwable unwrap(Throwable t) {
        while (t instanceof InvocationTargetException && t.getCause() != null) t = t.getCause();
        return t;
    }

    /** The line that names the failure: an exception's or javac's first error, else the first. */
    private static String firstLine(String text) {
        String first = null;
        for (String line : text.split("\\R")) {
            if (line.isBlank()) continue;
            if (first == null) first = line.strip();
            if (line.matches("^\\S*(Exception|Error)\\b.*") || line.startsWith("error: ") || line.contains(": error: ")) return line.strip();
        }
        return first == null ? "(no output)" : first;
    }

    /**
     * What the console allows of the file operations javac's file manager makes: the run-time
     * image (jrt:/), and the first class path jar as a zip file system and by real path.
     */
    private static String fileChecks(List<String> args) {
        var out = new StringBuilder();
        Path modules = Path.of(System.getProperty("java.home"), "lib", "modules");
        check(out, "java.home " + System.getProperty("java.home") + ", user.dir " + System.getProperty("user.dir"), () -> "");
        check(out, "real path of lib/modules", () -> modules.toRealPath().toString());
        check(out, "jrt:/ file system", () -> {
            var fs = java.nio.file.FileSystems.getFileSystem(java.net.URI.create("jrt:/"));
            return "java.base present: " + Files.exists(fs.getPath("/modules/java.base/java/lang/Object.class"));
        });
        int cp = args.indexOf("-cp");
        if (cp >= 0 && cp + 1 < args.size()) {
            Path jar = Path.of(args.get(cp + 1).split(java.io.File.pathSeparator)[0]);
            check(out, "real path of " + jar.getFileName(), () -> jar.toRealPath().toString());
            check(out, "zip file system of " + jar.getFileName(), () -> {
                try (var fs = java.nio.file.FileSystems.newFileSystem(jar)) {
                    return "opened, " + fs.getRootDirectories().iterator().next();
                }
            });
        }
        int d = args.indexOf("-d");
        if (d >= 0 && d + 1 < args.size()) {
            Path dir = Path.of(args.get(d + 1));
            check(out, "real path of the output folder", () -> dir.toRealPath().toString());
        }
        return out.toString().strip();
    }

    private interface Check {
        String run() throws Exception;
    }

    private static void check(StringBuilder out, String what, Check check) {
        String result;
        try {
            result = "ok " + check.run();
        } catch (Throwable t) {
            result = "FAILED " + t;
        }
        out.append("  ").append(what).append(": ").append(result).append('\n');
    }

    /** Writes to both streams: javac's output goes to its log and is kept for the failure. */
    private static final class Tee extends OutputStream {
        private final OutputStream a, b;

        Tee(OutputStream a, OutputStream b) {
            this.a = a;
            this.b = b;
        }

        @Override public void write(int c) throws IOException { a.write(c); b.write(c); }

        @Override public void write(byte[] data, int off, int len) throws IOException {
            a.write(data, off, len);
            b.write(data, off, len);
        }

        @Override public void flush() throws IOException { a.flush(); b.flush(); }
    }

    private static PrintStream open(String log) throws IOException {
        OutputStream out = Files.newOutputStream(Path.of(log), StandardOpenOption.CREATE, StandardOpenOption.APPEND);
        return new PrintStream(out, true, StandardCharsets.UTF_8);
    }

    private static String mib(long bytes) {
        return (bytes >> 20) + " MiB";
    }

    private static String memory() {
        Runtime rt = Runtime.getRuntime();
        return "heap " + mib(rt.totalMemory() - rt.freeMemory()) + " used of " + mib(rt.totalMemory());
    }

    /** Options of javac's that take a value: the word after one is never a source file. */
    private static final Set<String> VALUED = Set.of(
            "-encoding", "-cp", "-classpath", "--class-path", "-sourcepath", "--source-path",
            "-d", "-source", "--source", "-target", "--target", "--release");

    /**
     * The Java compiler in this process (the runtime has jdk.compiler), through its API rather
     * than its command line, for two things the command line can't do on the console:
     * <ul>
     * <li>{@code --release N} becomes {@code -source N -target N}. Both compile for this
     * runtime's own version, but --release reads lib/ct.sym as a zip file system, and closing a
     * zip file system looks up the zip's real path, walking up from the drive's root. The
     * console refuses that for the package folder, and javac fails at the end with "Cannot
     * close compiler resources" (exit 3) after compiling everything.</li>
     * <li>The file manager is closed here, and a failure to close it (the class path jars are
     * zip file systems too) is reported, not fatal: by then the result is known.</li>
     * <li>Folders on the source and class paths are listed here ({@link Listing}) as well as by
     * javac, which drops a folder whose real path it can't look up.</li>
     * </ul>
     */
    private static String javac(String log, List<String> args) throws Exception {
        long started = System.nanoTime();
        var compiler = javax.tools.ToolProvider.getSystemJavaCompiler();
        if (compiler == null) throw new IllegalStateException("this Java has no compiler (jdk.compiler)");
        List<String> options = new ArrayList<>();
        List<String> files = new ArrayList<>();
        for (int i = 0; i < args.size(); i++) {
            String arg = args.get(i);
            if (arg.equals("--release") && i + 1 < args.size()) {
                String release = args.get(++i);
                options.addAll(List.of("-source", release, "-target", release));
            } else if (VALUED.contains(arg) && i + 1 < args.size()) {
                options.add(arg);
                options.add(args.get(++i));
            } else if (!arg.startsWith("-") && arg.endsWith(".java")) {
                files.add(arg);
            } else {
                options.add(arg);
            }
        }
        boolean ok;
        String closing = null;
        var seen = new java.io.ByteArrayOutputStream();
        try (PrintStream file = open(log);
             PrintStream out = new PrintStream(new Tee(file, seen), true, StandardCharsets.UTF_8);
             var writer = new java.io.PrintWriter(out, true)) {
            var manager = new Listing(compiler.getStandardFileManager(null, null, StandardCharsets.UTF_8),
                    Boolean.getBoolean("sunset.javac.ownListingOnly"));
            try {
                var units = manager.standard().getJavaFileObjectsFromStrings(files);
                ok = compiler.getTask(writer, manager, null, options, null, units).call();
            } catch (RuntimeException e) {
                // The API wraps javac's own failures (a fatal error, running out of memory).
                e.printStackTrace(out);
                ok = false;
            } finally {
                // Each failed close stops at one jar, already shut; closing again goes on to the
                // next, so every jar's file and index are let go now rather than at a collection.
                for (int attempt = 0; attempt < 512; attempt++) {
                    try {
                        manager.close();
                        break;
                    } catch (IOException e) {
                        if (closing == null) {
                            closing = e.toString();
                            out.println("Sunset: closing javac's files failed (not fatal): " + e);
                        }
                    }
                }
            }
        }
        say("javac: " + (ok ? "ok" : "failed") + " in " + ms(started) + " ms (" + memory() + ")"
                + (closing == null ? "" : "; closing its files failed: " + closing));
        if (!ok) {
            // The log stays on the console; its head goes into output.txt with the failure.
            String text = seen.toString(StandardCharsets.UTF_8).strip();
            if (text.length() > 4000) text = text.substring(0, 4000) + "\n...";
            say("javac said:\n" + text);
            say("file checks after javac's failure:\n" + fileChecks(args));
            throw new IllegalStateException("javac failed: " + firstLine(text));
        }
        return "";
    }

    /**
     * javac's file manager, with the folders on its search paths also listed here. On Windows,
     * javac lists a package's folder only after checking the case of its name against the
     * folder's real path ({@code caseMapCheck} in JavacFileManager), and it drops the folder if
     * the real path can't be had. The console refuses real paths under the app's own folders,
     * so javac saw no file in any folder: each exporter's sibling classes on the source path
     * came up as "cannot find symbol" (build 61). The files found here are added to javac's own
     * list, each once; jars and the runtime's modules stay javac's.
     */
    static final class Listing extends javax.tools.ForwardingJavaFileManager<javax.tools.StandardJavaFileManager> {
        private final boolean ownOnly;

        /** ownOnly: ignore javac's own folder listing, as on the console (for tests on a PC). */
        Listing(javax.tools.StandardJavaFileManager standard, boolean ownOnly) {
            super(standard);
            this.ownOnly = ownOnly;
        }

        javax.tools.StandardJavaFileManager standard() {
            return fileManager;
        }

        @Override
        public Iterable<javax.tools.JavaFileObject> list(Location location, String packageName,
                Set<javax.tools.JavaFileObject.Kind> kinds, boolean recurse) throws IOException {
            List<javax.tools.JavaFileObject> all = new ArrayList<>();
            Set<Path> seen = new java.util.HashSet<>();
            for (var file : super.list(location, packageName, kinds, recurse)) {
                Path path = pathOf(file);
                if (ownOnly && path != null) continue;
                if (path == null || seen.add(path)) all.add(file);
            }
            if (location.isModuleOrientedLocation() || !fileManager.hasLocation(location)) return all;
            Iterable<? extends Path> roots;
            try {
                roots = fileManager.getLocationAsPaths(location);
            } catch (IllegalArgumentException | IllegalStateException e) {
                return all;
            }
            if (roots == null) return all;
            for (Path root : roots) {
                // Folders only: the runtime's modules (jrt:/) are listed by javac without a real path.
                if (root.getFileSystem() != java.nio.file.FileSystems.getDefault() || !Files.isDirectory(root)) continue;
                Path folder = packageName.isEmpty() ? root : root.resolve(packageName.replace('.', '/'));
                collect(folder, kinds, recurse, seen, all);
            }
            return all;
        }

        private void collect(Path folder, Set<javax.tools.JavaFileObject.Kind> kinds, boolean recurse,
                Set<Path> seen, List<javax.tools.JavaFileObject> all) throws IOException {
            if (!Files.isDirectory(folder)) return;
            List<Path> entries;
            try (var stream = Files.list(folder)) {
                entries = stream.sorted().toList();
            } catch (IOException e) {
                return;
            }
            for (Path entry : entries) {
                String name = entry.getFileName().toString();
                if (Files.isDirectory(entry)) {
                    if (recurse && javax.lang.model.SourceVersion.isIdentifier(name)) {
                        collect(entry, kinds, true, seen, all);
                    }
                } else if (kinds.contains(kindOf(name)) && seen.add(entry.toAbsolutePath().normalize())) {
                    for (var file : fileManager.getJavaFileObjects(entry)) all.add(file);
                }
            }
        }

        private static javax.tools.JavaFileObject.Kind kindOf(String name) {
            for (var kind : javax.tools.JavaFileObject.Kind.values()) {
                if (!kind.extension.isEmpty() && name.endsWith(kind.extension)) return kind;
            }
            return javax.tools.JavaFileObject.Kind.OTHER;
        }

        /** A plain file's path, or null for one in a jar or the runtime's modules. */
        private static Path pathOf(javax.tools.JavaFileObject file) {
            var uri = file.toUri();
            if (!"file".equals(uri.getScheme())) return null;
            try {
                return Path.of(uri).toAbsolutePath().normalize();
            } catch (RuntimeException e) {
                return null;
            }
        }
    }

    private static URLClassLoader loader(String name, String classpath) throws Exception {
        List<URL> urls = new ArrayList<>();
        for (String entry : classpath.split(java.io.File.pathSeparator)) {
            if (!entry.isEmpty()) urls.add(Path.of(entry).toUri().toURL());
        }
        return new URLClassLoader(name, urls.toArray(new URL[0]), ClassLoader.getPlatformClassLoader());
    }

    private static Set<Thread> threads() {
        return new HashSet<>(Thread.getAllStackTraces().keySet());
    }

    /** Threads a loader's code left running keep the loader alive: say so. */
    private static void left(String what, Set<Thread> before) {
        List<String> left = new ArrayList<>();
        for (Thread t : Thread.getAllStackTraces().keySet()) {
            if (!before.contains(t) && t.isAlive() && !t.isDaemon()) left.add(t.getName());
        }
        if (!left.isEmpty()) say(what + " left non-daemon threads running: " + String.join(", ", left));
    }

    private static void drop(String what, URLClassLoader loader) {
        try {
            loader.close();
        } catch (Throwable t) {
            say(what + ": closing its loader threw " + t);
        }
        System.gc();
    }

    /** A Java process's `main`: `type.main(args)` in a loader of its own, then the loader dropped. */
    private static String main(String classpath, String type, List<String> args, String log) throws Throwable {
        long started = System.nanoTime();
        Set<Thread> before = threads();
        Thread thread = Thread.currentThread();
        ClassLoader previous = thread.getContextClassLoader();
        URLClassLoader loader = loader("sunset-" + type, classpath);
        try (PrintStream out = open(log)) {
            System.setOut(out);
            System.setErr(out);
            thread.setContextClassLoader(loader);
            try {
                Class.forName(type, true, loader).getMethod("main", String[].class)
                        .invoke(null, (Object) args.toArray(new String[0]));
            } catch (Throwable t) {
                unwrap(t).printStackTrace(out);
                throw t;
            }
        } finally {
            thread.setContextClassLoader(previous);
            System.setOut(OUT);
            System.setErr(ERR);
            left(type, before);
            drop(type, loader);
        }
        say(type + ": ok in " + ms(started) + " ms (" + memory() + ")");
        return "";
    }

    /** An exporter worker process: a loader, Mojang's bootstrap, kept until `close`. */
    private static String worker(String classpath, String log) throws Throwable {
        long started = System.nanoTime();
        Thread thread = Thread.currentThread();
        ClassLoader previous = thread.getContextClassLoader();
        String id = "w" + (++next);
        URLClassLoader loader = loader("sunset-worker-" + id, classpath);
        boolean kept = false;
        PrintStream out = open(log);
        try {
            System.setOut(out);
            System.setErr(out);
            thread.setContextClassLoader(loader);
            try {
                Object reset = Class.forName(WORKER, true, loader).getMethod("start").invoke(null);
                WORKERS.put(id, new Worker(loader, reset, out));
                kept = true;
            } catch (Throwable t) {
                unwrap(t).printStackTrace(out);
                throw t;
            }
        } finally {
            thread.setContextClassLoader(previous);
            System.setOut(OUT);
            System.setErr(ERR);
            if (!kept) {
                out.close();
                drop("worker " + id, loader);
            }
        }
        say("worker " + id + ": bootstrapped in " + ms(started) + " ms (" + memory() + ")");
        return id;
    }

    /** One task on worker `id`; a failed one ends the worker, as it ends a worker process. */
    private static String run(String id, String type, List<String> args, String log) throws Throwable {
        Worker worker = WORKERS.get(id);
        if (worker == null) throw new IllegalStateException("no worker " + id);
        long started = System.nanoTime();
        Thread thread = Thread.currentThread();
        ClassLoader previous = thread.getContextClassLoader();
        String error;
        try {
            thread.setContextClassLoader(worker.loader());
            error = (String) Class.forName(WORKER, true, worker.loader())
                    .getMethod("task", String.class, String.class, String[].class, Runnable.class)
                    .invoke(null, log, type, args.toArray(new String[0]), worker.reset());
        } catch (Throwable t) {
            close(id);
            throw t;
        } finally {
            thread.setContextClassLoader(previous);
        }
        if (!error.isEmpty()) {
            close(id);
            throw new IllegalStateException(error);
        }
        say(type + " on worker " + id + ": ok in " + ms(started) + " ms (" + memory() + ")");
        return "";
    }

    private static String close(String id) {
        Worker worker = WORKERS.remove(id);
        if (worker != null) {
            worker.log().close();
            drop("worker " + id, worker.loader());
            say("worker " + id + ": closed (" + memory() + ")");
        }
        return "";
    }
}
