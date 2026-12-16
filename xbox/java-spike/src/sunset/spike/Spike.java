// The Java spike's test program (unofficial Xbox port). The host loads the packaged Java runtime
// into the app's own process and calls Spike.run with LocalState's path; everything here prints to
// output.txt. It checks what horizon-prepare's exporters will need of the console: the JIT, many
// threads, the garbage collector under a few hundred MiB, reading jars and writing files in
// LocalState, and HTTPS. It touches no game files. Each check is separate, so one that fails says
// why and the rest still run. It never calls System.exit: that would end Sunset.
package sunset.spike;

import java.io.IOException;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.time.Duration;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

public final class Spike {
    private Spike() {}

    private static final long STARTED = System.nanoTime();

    private static void say(String line) {
        long ms = (System.nanoTime() - STARTED) / 1_000_000;
        System.out.println("Java spike [" + ms + " ms]: " + line);
        System.out.flush();
    }

    private interface Check {
        String run() throws Exception;
    }

    private static int failed;

    private static void check(String name, Check check) {
        long start = System.nanoTime();
        try {
            String result = check.run();
            say(name + ": ok in " + (System.nanoTime() - start) / 1_000_000 + " ms (" + result + ")");
        } catch (Throwable t) {
            failed++;
            say(name + ": FAILED after " + (System.nanoTime() - start) / 1_000_000 + " ms: " + t);
            t.printStackTrace(System.out);
            System.out.flush();
        }
    }

    private static String mib(long bytes) {
        return (bytes >> 20) + " MiB";
    }

    /** Called by the host. localState is the app's LocalState folder. */
    public static void run(String localState) {
        Runtime rt = Runtime.getRuntime();
        say("Java " + System.getProperty("java.runtime.version") + " ("
                + System.getProperty("java.vm.name") + ", " + System.getProperty("java.vendor")
                + ") on " + System.getProperty("os.name") + " " + System.getProperty("os.version")
                + " " + System.getProperty("os.arch"));
        say("java.home " + System.getProperty("java.home") + "; " + rt.availableProcessors()
                + " processors; heap max " + mib(rt.maxMemory()) + ", now " + mib(rt.totalMemory()));

        check("JIT", () -> {
            // The same work a few times: once the JIT compiles it, the later rounds are faster.
            StringBuilder rounds = new StringBuilder();
            long sum = 0;
            for (int round = 0; round < 5; round++) {
                long start = System.nanoTime();
                for (int i = 0; i < 20_000_000; i++) {
                    sum += (i ^ (sum >>> 3)) * 31 + (i % 7);
                }
                rounds.append(round == 0 ? "" : ", ").append((System.nanoTime() - start) / 1_000_000).append(" ms");
            }
            return "rounds " + rounds + "; " + (sum & 1);
        });

        check("Threads", () -> {
            int n = Math.max(2, rt.availableProcessors());
            ExecutorService pool = Executors.newFixedThreadPool(n);
            try {
                List<Future<byte[]>> results = new ArrayList<>();
                for (int t = 0; t < n * 4; t++) {
                    final int seed = t;
                    results.add(pool.submit(() -> {
                        MessageDigest sha = MessageDigest.getInstance("SHA-1");
                        byte[] block = new byte[1 << 20];
                        for (int i = 0; i < 64; i++) {
                            block[i] = (byte) (seed + i);
                            sha.update(block);
                        }
                        return sha.digest();
                    }));
                }
                for (Future<byte[]> result : results) {
                    result.get();
                }
            } finally {
                pool.shutdown();
            }
            return n + " threads hashed " + (n * 4 * 64) + " MiB";
        });

        check("Memory", () -> {
            // About 600 MiB live at once, then dropped: the exporters hold big maps for a while.
            // 256 KiB pieces: well under half a heap region, so they are ordinary objects.
            List<long[]> held = new ArrayList<>();
            for (int i = 0; i < 2400; i++) {
                held.add(new long[32 * 1024]);
            }
            long used = rt.totalMemory() - rt.freeMemory();
            held.clear();
            System.gc();
            long after = rt.totalMemory() - rt.freeMemory();
            return "held " + mib(used) + ", " + mib(after) + " after a collection";
        });

        Path dir = Path.of(localState, "home", "java-spike");
        check("Files", () -> {
            Files.createDirectories(dir);
            Path file = dir.resolve("written-by-java.txt");
            String text = "Written by the Java spike.\n";
            Files.writeString(file, text);
            String back = Files.readString(file);
            if (!back.equals(text)) {
                throw new IOException("read back something else");
            }
            return "wrote and read " + file;
        });

        check("Jars", () -> {
            // The spike's own jar, the way the exporters will open Mojang's.
            String jar = Path.of(Spike.class.getProtectionDomain().getCodeSource().getLocation().toURI()).toString();
            int entries = 0;
            try (ZipFile zip = new ZipFile(jar)) {
                for (var e = zip.entries(); e.hasMoreElements(); ) {
                    ZipEntry entry = e.nextElement();
                    zip.getInputStream(entry).readAllBytes();
                    entries++;
                }
            }
            return "read " + entries + " entries of " + jar;
        });

        check("HTTPS", () -> {
            // Mojang's public list of versions (no game files), over Java's own TLS.
            HttpClient client = HttpClient.newBuilder().connectTimeout(Duration.ofSeconds(15)).build();
            HttpRequest request = HttpRequest.newBuilder(
                            URI.create("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"))
                    .timeout(Duration.ofSeconds(30))
                    .build();
            HttpResponse<byte[]> response = client.send(request, HttpResponse.BodyHandlers.ofByteArray());
            String body = new String(response.body(), StandardCharsets.UTF_8);
            return "status " + response.statusCode() + ", " + response.body().length + " bytes"
                    + (body.contains("\"latest\"") ? ", a version list" : ", not a version list");
        });

        say("done: " + (failed == 0 ? "every check passed" : failed + " check(s) failed")
                + "; heap now " + mib(rt.totalMemory() - rt.freeMemory()) + " used of " + mib(rt.totalMemory()));
    }
}
