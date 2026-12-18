package dev.horizonlab.parity;

import com.google.gson.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.tags.*;

/** Original launcher transport. Each worker owns one server OR client classpath. */
public final class PrepareWorker {
    private static <T> Runnable restoreTags(Registry<T> registry) {
        var tags = new HashMap<TagKey<T>, List<Holder<T>>>();
        registry.getTags().forEach(tag -> tags.put(tag.key(), tag.stream().toList()));
        return () -> registry.prepareTagReload(new TagLoader.LoadResult<>(registry.key(), tags)).apply();
    }

    /**
     * Mojang's version and bootstrap, once per class loader. Returns what puts every registry's
     * tags back after a task. A host that runs Java in its own process (Sunset on Xbox) calls
     * this and {@link #task} instead of {@link #main}, which reads tasks from stdin and exits.
     */
    public static Runnable start() {
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();
        var resets = new ArrayList<Runnable>();
        for (var registry : BuiltInRegistries.REGISTRY) resets.add(restoreTags(registry));
        System.setProperty("horizon.prepare.reuse", "true");
        return () -> { for (var r : resets) r.run(); };
    }

    /** Runs exporter {@code main} with its output appended to {@code log}: "" or what it threw. */
    public static String task(String log, String main, String[] argv, Runnable reset) throws IOException {
        var previousOut = System.out; var previousErr = System.err;
        String error = "";
        try (var out = new PrintStream(Files.newOutputStream(Path.of(log),
                StandardOpenOption.CREATE, StandardOpenOption.APPEND), true, StandardCharsets.UTF_8)) {
            System.setOut(out); System.setErr(out);
            try {
                Class.forName("dev.horizonlab.parity." + main)
                    .getMethod("main", String[].class).invoke(null, (Object) argv);
            } catch (Throwable failure) {
                failure.printStackTrace(out); error = failure.toString();
            } finally {
                reset.run();
            }
        } finally {
            System.setOut(previousOut); System.setErr(previousErr);
        }
        return error;
    }

    public static void main(String[] args) throws Exception {
        if (args.length > 0 && args[0].equals("validate")) {
            try (var paths = Files.walk(Path.of(args[1]))) {
                for (var path : paths.filter(p -> p.toString().endsWith(".class")).toList()) {
                    String name = Path.of(args[1]).relativize(path).toString()
                        .replace(File.separatorChar, '.').replaceAll("\\.class$", "");
                    var type = Class.forName(name, false, PrepareWorker.class.getClassLoader());
                    type.getDeclaredMethods(); type.getDeclaredConstructors(); type.getDeclaredFields();
                }
            }
            return;
        }
        // Bootstrap replaces System.out. Keep the protocol on the original descriptor.
        var replies = new PrintWriter(new OutputStreamWriter(new FileOutputStream(FileDescriptor.out), StandardCharsets.UTF_8), true);
        System.setOut(System.err);
        var reset = start();
        try (var input = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8))) {
            for (String line; (line = input.readLine()) != null;) {
                var task = JsonParser.parseString(line).getAsJsonArray();
                var values = task.get(2).getAsJsonArray();
                var argv = new String[values.size()];
                for (int i = 0; i < argv.length; i++) argv[i] = values.get(i).getAsString();
                String error = task(task.get(0).getAsString(), task.get(1).getAsString(), argv, reset);
                replies.println(new Gson().toJson(error));
                if (!error.isEmpty()) System.exit(1);
            }
        }
        // Vanilla may have started non-daemon executors. All task outputs are closed now.
        System.exit(0);
    }
}
