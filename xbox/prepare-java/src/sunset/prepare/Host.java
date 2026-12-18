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

    private static String firstLine(String text) {
        for (String line : text.split("\\R")) {
            if (!line.isBlank()) return line.strip();
        }
        return "(no output)";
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

    /** The Java compiler in this process (the runtime has jdk.compiler). */
    private static String javac(String log, List<String> args) throws Exception {
        long started = System.nanoTime();
        var compiler = javax.tools.ToolProvider.getSystemJavaCompiler();
        if (compiler == null) throw new IllegalStateException("this Java has no compiler (jdk.compiler)");
        int code;
        var seen = new java.io.ByteArrayOutputStream();
        try (PrintStream file = open(log);
             PrintStream out = new PrintStream(new Tee(file, seen), true, StandardCharsets.UTF_8)) {
            code = compiler.run(null, out, out, args.toArray(new String[0]));
        }
        say("javac: exit " + code + " in " + ms(started) + " ms (" + memory() + ")");
        if (code != 0) {
            // The log stays on the console; its end goes into output.txt with the failure.
            String text = seen.toString(StandardCharsets.UTF_8).strip();
            if (text.length() > 2000) text = "..." + text.substring(text.length() - 2000);
            say("javac said:\n" + text);
            throw new IllegalStateException("javac failed (exit " + code + "): " + firstLine(text));
        }
        return "";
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
