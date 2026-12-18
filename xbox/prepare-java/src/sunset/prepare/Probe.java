// The prepare probe's Java side (unofficial Xbox port, LGPL-3.0-or-later). Sunset's host calls
// Probe.run in one Java virtual machine inside the app's process; horizon-prepare on a PC starts a
// separate Java process for each side instead. This checks the console can do the same work in
// one process: Mojang's code from the jars the console downloaded from Mojang, each side in a
// class loader of its own, so each has its own copy of Mojang's static state.
//
// It names no Mojang type at compile time (everything is found by name, at run time, in the
// downloaded jars), so it compiles in CI without them. It never calls System.exit: that would end
// Sunset. Each step is separate, so one that fails says why and the next still runs.
package sunset.prepare;

import java.io.InputStream;
import java.io.PrintStream;
import java.lang.management.ManagementFactory;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

public final class Probe {
    private Probe() {}

    private static final long STARTED = System.nanoTime();
    private static final PrintStream OUT = System.out;
    private static final PrintStream ERR = System.err;

    private static void say(String line) {
        long ms = (System.nanoTime() - STARTED) / 1_000_000;
        OUT.println("Prepare probe [" + ms + " ms]: " + line);
        OUT.flush();
    }

    private interface Step {
        String run(ClassLoader loader) throws Throwable;
    }

    private static String mib(long bytes) {
        return (bytes >> 20) + " MiB";
    }

    private static String memory() {
        Runtime rt = Runtime.getRuntime();
        var classes = ManagementFactory.getClassLoadingMXBean();
        return "heap " + mib(rt.totalMemory() - rt.freeMemory()) + " used of " + mib(rt.totalMemory())
                + "; classes " + classes.getLoadedClassCount() + " loaded, " + classes.getUnloadedClassCount()
                + " unloaded; threads " + Thread.activeCount();
    }

    /** One side's work in a class loader of its own over `classpath`, then the loader dropped. */
    private static void side(String name, String classpath, Step step) {
        long start = System.nanoTime();
        say(name + ": starting (" + memory() + ")");
        List<URL> urls = new ArrayList<>();
        try {
            for (String entry : classpath.split(";")) {
                if (!entry.isEmpty()) urls.add(Path.of(entry).toUri().toURL());
            }
        } catch (Exception e) {
            say(name + ": FAILED: a bad class path entry: " + e);
            return;
        }
        Thread thread = Thread.currentThread();
        ClassLoader previous = thread.getContextClassLoader();
        // Closed only after any failure is reported: reporting may load Mojang's classes.
        URLClassLoader loader = new URLClassLoader("sunset-" + name, urls.toArray(new URL[0]),
                ClassLoader.getPlatformClassLoader());
        try {
            thread.setContextClassLoader(loader);
            String result = step.run(loader);
            say(name + ": ok in " + (System.nanoTime() - start) / 1_000_000 + " ms (" + result + ")");
        } catch (Throwable t) {
            Throwable cause = t instanceof java.lang.reflect.InvocationTargetException && t.getCause() != null ? t.getCause() : t;
            try {
                say(name + ": FAILED after " + (System.nanoTime() - start) / 1_000_000 + " ms: " + cause);
                cause.printStackTrace(OUT);
            } catch (Throwable reporting) {
                say(name + ": FAILED with " + cause.getClass().getName() + " (reporting it threw " + reporting.getClass().getName() + ")");
            }
            OUT.flush();
        } finally {
            thread.setContextClassLoader(previous);
            // Bootstrap replaces System.out and System.err for the whole process.
            System.setOut(OUT);
            System.setErr(ERR);
            try {
                loader.close();
            } catch (Throwable t) {
                say(name + ": closing the loader threw " + t);
            }
        }
        System.gc();
        say(name + ": loader closed (" + memory() + ")");
    }

    private static Object call(ClassLoader loader, String type, String method) throws Throwable {
        return Class.forName(type, true, loader).getMethod(method).invoke(null);
    }

    /** What horizon-prepare's Java workers do first: Mojang's version and bootstrap. */
    private static int bootstrap(ClassLoader loader) throws Throwable {
        call(loader, "net.minecraft.SharedConstants", "tryDetectVersion");
        call(loader, "net.minecraft.server.Bootstrap", "bootStrap");
        Object registries = Class.forName("net.minecraft.core.registries.BuiltInRegistries", true, loader)
                .getField("REGISTRY").get(null);
        int count = 0;
        for (Object ignored : (Iterable<?>) registries) count++;
        return count;
    }

    private static String sha256(Path file) throws Exception {
        MessageDigest digest = MessageDigest.getInstance("SHA-256");
        try (InputStream in = Files.newInputStream(file)) {
            byte[] buf = new byte[1 << 16];
            for (int n; (n = in.read(buf)) > 0; ) digest.update(buf, 0, n);
        }
        StringBuilder hex = new StringBuilder();
        for (byte b : digest.digest()) hex.append(String.format("%02x", b));
        return hex.toString();
    }

    /** Where two report files first differ: sizes, line endings, the line and a little of each. */
    private static String difference(Path ours, Path theirs) throws Exception {
        byte[] a = Files.readAllBytes(ours);
        byte[] b = Files.readAllBytes(theirs);
        int at = 0;
        while (at < a.length && at < b.length && a[at] == b[at]) at++;
        int line = 1;
        for (int i = 0; i < at; i++) if (a[i] == '\n') line++;
        return "console " + a.length + " bytes (" + crlf(a) + " CRLF), PC " + b.length + " bytes ("
                + crlf(b) + " CRLF); first difference at byte " + at + ", line " + line
                + ": console \"" + excerpt(a, at) + "\", PC \"" + excerpt(b, at) + "\"";
    }

    private static int crlf(byte[] text) {
        int n = 0;
        for (int i = 1; i < text.length; i++) if (text[i] == '\n' && text[i - 1] == '\r') n++;
        return n;
    }

    /** About 100 bytes of `text` from a little before `at`, with line breaks shown. */
    private static String excerpt(byte[] text, int at) {
        int from = Math.max(0, at - 40), to = Math.min(text.length, at + 60);
        return new String(text, from, to - from, java.nio.charset.StandardCharsets.UTF_8)
                .replace("\r", "\\r").replace("\n", "\\n");
    }

    /** Called by the host: `key=value` lines (server, client, out, pc). */
    public static void run(String argument) {
        Map<String, String> args = new HashMap<>();
        for (String line : argument.split("\n")) {
            int eq = line.indexOf('=');
            if (eq > 0) args.put(line.substring(0, eq), line.substring(eq + 1));
        }
        String server = args.getOrDefault("server", "");
        String client = args.getOrDefault("client", "");
        Path out = Path.of(args.getOrDefault("out", "out"));
        String pc = args.getOrDefault("pc", "");
        say("Java " + System.getProperty("java.runtime.version") + "; " + Runtime.getRuntime().availableProcessors()
                + " processors; heap max " + mib(Runtime.getRuntime().maxMemory()));

        // The server side, as horizon-prepare's server worker starts.
        side("server bootstrap", server, loader -> bootstrap(loader) + " registries");

        // The client side, in a second loader beside the first: the client exporters also build
        // vanilla's entity models, which only the client jar has.
        side("client bootstrap", client, loader -> {
            int registries = bootstrap(loader);
            Object roots = call(loader, "net.minecraft.client.model.geom.LayerDefinitions", "createRoots");
            return registries + " registries; " + ((Map<?, ?>) roots).size() + " entity model layers";
        });

        // Mojang's data generator, last (it may leave its executors behind), with the server
        // side's class path, as horizon-prepare runs it for a launcher without a server bundle.
        say("data generator: starting; its reports go to " + out);
        side("data generator", server, loader -> {
            Class.forName("net.minecraft.data.Main", true, loader).getMethod("main", String[].class)
                    .invoke(null, (Object) new String[] {"--reports", "--output", out.toString()});
            Path reports = out.resolve("reports");
            StringBuilder result = new StringBuilder();
            for (String name : new String[] {"registries.json", "commands.json"}) {
                Path made = reports.resolve(name);
                if (!Files.isRegularFile(made)) {
                    result.append(name).append(" missing; ");
                    continue;
                }
                String hash = sha256(made);
                result.append(name).append(" ").append(Files.size(made)).append(" bytes");
                Path theirs = pc.isEmpty() ? null : Path.of(pc, name);
                if (theirs != null && Files.isRegularFile(theirs)) {
                    if (hash.equals(sha256(theirs))) {
                        result.append(", the same as the PC's");
                    } else {
                        result.append(", DIFFERENT from the PC's");
                        say(name + ": " + difference(made, theirs));
                    }
                } else {
                    result.append(", no PC copy to compare");
                }
                result.append("; ");
            }
            return result.toString();
        });

        // Threads a side left running keep its loader alive.
        List<String> left = new ArrayList<>();
        for (Thread t : Thread.getAllStackTraces().keySet()) {
            if (t != Thread.currentThread() && !t.isDaemon()) left.add(t.getName());
        }
        say("done (" + memory() + "); non-daemon threads left: " + (left.isEmpty() ? "none" : String.join(", ", left)));
    }
}
