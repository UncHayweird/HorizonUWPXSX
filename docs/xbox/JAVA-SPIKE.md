# The Java spike

**Result (build 55, 2026-12-17): it works.** Java 25 starts inside Sunset on the Series X in
0.4 s, and every check passed ([STATUS.md](STATUS.md#build-55-the-java-spike-2026-12-16-passed-on-the-console)).
The console will prepare its own game files.

Signing in doesn't make the game's files. About three quarters of them are Mojang's own files,
which a Rust downloader on the console can fetch once sign-in shows the account owns Java
Edition. The other quarter (`facts.json`, `gameplay-facts.json`, block behaviours, items,
registries, commands, world generation, entity models and more) comes only from
horizon-prepare's Java exporters, which run against Mojang's classes. Without them the game
can't start.

The spike asks the question that decides the plan: can the console run a Java virtual machine
inside Sunset's own process?

- **Yes:** Sunset prepares its own game files after sign-in. It downloads the files from Mojang,
  then runs the exporters in the packaged runtime, one virtual machine per app start.
- **No:** a PC companion makes the files and sends them to the console.

## What a spike build does

Spike builds come from CI's `java_spike` input. Each one packages these:

- **`java\runtime`:** Eclipse Temurin's Java 25, from Adoptium, checked against its published
  SHA-256. jlink cuts it down to the modules the exporters use. Its `legal` notices are in the
  licences folder, and `SOURCE.txt` says where its source is.
- **`java\sunset-spike.jar`:** the test program, `xbox/java-spike`.

The build's first launcher run starts the test on a thread of its own beside the launcher. The
host's `java_spike` module does this in six steps:

1. It loads the runtime's own C runtime DLLs. The console has no desktop `vcruntime140.dll`.
2. It loads `jvm.dll` by its full path.
3. It calls `JNI_CreateJavaVM`, from the Java Invocation API.
4. It calls `sunset.spike.Spike.run(LocalState)`.
5. It ends the virtual machine.
6. It prints the time each step took.

The test program's checks:

- **The JIT:** the same work five times. The later rounds are faster once the JIT compiles it.
- **Threads:** a pool as wide as the processors.
- **The garbage collector:** about 600 MiB held at once, then collected.
- **Files:** written and read back in LocalState.
- **Jars:** the program's own jar, read the way the exporters read Mojang's.
- **HTTPS:** Mojang's public version list, with no game files.

No game files are touched or made.

The test runs once per build. `LocalState\java-spike.txt` names the build that ran it, and says
whether it finished, so a crash isn't repeated on every start. Starting a game while it runs ends
it too, so wait for its last line. Deleting that file runs the test again. `SUNSET_JAVA_OPTIONS` in
`environment.txt` adds options to the virtual machine, separated by spaces.

## What it leaves

- **`output.txt`:** the `Java spike` lines, and the virtual machine's own log of its start,
  memory, threads and garbage collection. If the app stopped, they are in `output-crashed.txt`.
- **`LocalState\home\java-spike-crash-<pid>.log`:** written only if the virtual machine crashed.
- **The CI artifact's `build-info/java-import-check.txt`:** each runtime DLL's imports, checked
  against the list of APIs the console supports.

## Risks it tests

- **Loading the DLLs:** whether an AppContainer can load `jvm.dll` and its imports.
- **Code generation:** HotSpot's executable memory, under the `codeGeneration` capability.
- **Exceptions and suspension:** HotSpot's exception handling and thread suspension in the sandbox.
- **Memory:** whether the reservations and peak use fit under the app's limit.
- **Ending the app:** the virtual machine may call `exit`, which would end the app. The `exit` and
  `abort` hooks log it first.
