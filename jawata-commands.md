# The commands of jawata-studio

One table: the build and test commands of this repository. An instruction that has someone build or run a test here names
a row's command word for word, with the text in `<angle brackets>` filled in, and the folder it runs in. A command that is
not in the table is not this repository's way of doing it.

`where` is the folder the command runs in, from the repository's root. `who` is who runs it: a worker runs the small
ones; a run of the whole suite is the tester's; the release gate is the release manager's.

Every command that needs Node goes through `build/with-node.sh`, which puts the Node of `.nvmrc` first on the PATH and
says so plainly when that Node is not on the machine. Without it a shell can find an older Node first, and the command
fails on its first option.

| name | where | command | who | what it is for |
|---|---|---|---|---|
| one-test | src-tauri | `cargo test --lib <test name or a part of it>` | worker | The tests of the application crate whose name holds that text. The seat texts are compiled in, so this also runs a seat-text test over a changed seat. |
| app-integration-test | src-tauri | `cargo test --test <test file, without .rs>` | worker | One file of the application crate's integration tests (`src-tauri/tests`), such as `main_seat_text_matches_its_tools`; `cargo test --lib` does not run these. |
| app-check-locked | src-tauri | `flock /tmp/jawata-studio-build.lock cargo check --lib --tests` | worker | The row app-check under the build lock that sprint 28l's binding rules name, so two cargo runs never share the target folder. |
| one-test-locked | src-tauri | `flock /tmp/jawata-studio-build.lock cargo test --lib <test name or a part of it>` | worker | The row one-test under the same build lock. |
| guard-test-locked | src-tauri | `flock /tmp/jawata-studio-build.lock cargo test --test <test file, without .rs>` | worker | One file of the application crate's integration tests (`src-tauri/tests`, for example `ui_thread_is_not_a_sleeping_place` and `heavy_scans_stay_off_the_ui_thread`, the two guards that read `commands.rs` as text), under the same build lock as the row one-test-locked. Row added to this worktree by the chief engineer of sprint 28l step S4, for G3; not committed by the chief engineer. |
| door-test-locked | src-tauri | `unshare --user --map-root-user --pid --fork --mount-proc flock /tmp/jawata-studio-build.lock cargo test --lib <test name or a part of it>` | worker | A unit test of the application crate that starts a listener (the door, sprint 28l S5), in the isolated form that ruling requires, under the same build lock as the row one-test-locked. The test binds port 0 and a temporary folder. Row added to this worktree by the chief engineer of sprint 28l step S5; not committed by the chief engineer. |
| door-net-test-locked | src-tauri | `unshare --user --map-root-user --net --pid --fork --mount-proc sh -c 'ip link set lo up && flock /tmp/jawata-studio-build.lock cargo test --lib <test name or a part of it>'` | worker | A unit test of the application crate that must run with no network (the door's comparison of `downloadOrUpdateJawata`, sprint 28l S5): a namespace without any network, the loopback interface raised as its first command, under the same build lock. Row added to this worktree by the chief engineer of sprint 28l step S5 at the pm's order; not committed by the chief engineer. |
| hook-test | src-tauri | `cargo test -p jawata-hook --test <test file, without .rs>` | worker | One file of the hook crate's integration tests (`src-tauri/jawata-hook/tests`). |
| hook-unit-test | src-tauri | `cargo test -p jawata-hook --lib <test name or a part of it>` | worker | The hook crate's own unit tests whose name holds that text. |
| forwarder-test | src-tauri | `cargo test -p jawata-forwarder <test name or a part of it>` | worker | The tests of the forwarder crate (the one door, `src-tauri/jawata-forwarder`) whose name holds that text. |
| app-check | src-tauri | `cargo check --lib --tests` | worker | Compiles the application crate and its tests without linking, to see that a checkout builds on its own. In a clean worktree the same row runs in the worktree's `src-tauri`. |
| app-lib-tests | src-tauri | `cargo test --lib` | worker | Every unit test of the application crate (stage 1 of the gates), for a clean-worktree proof that a commit stands on its own; a long run, so its command carries the hook's `gate-output-ok` words. |
| crate-build | src-tauri | `cargo build -p jawata-hook` | worker | Builds the hook crate alone, to see that it compiles. |
| sidecar | . | `bash build/build-hook-sidecar.sh` | worker | Builds the hook and the forwarder as the bundled programs. A test that starts the hook through the application runs the bundled copy, so build this after a change to the hook and before such a test. |
| page-test | . | `bash build/with-node.sh npm test` | worker | The page's own tests (`src/lib/*.test.mjs`). |
| one-page-test | . | `bash build/with-node.sh node --experimental-strip-types --no-warnings --test src/lib/<test file>.test.mjs` | worker | One test file of the page (`src/lib`), run the way `page-test` runs them, alone: the shell hook refuses `page-test` as a package-wide run for a worker. |
| page-install | . | `bash build/with-node.sh npm ci` | worker | Installs the worktree's own `node_modules` from `package-lock.json`, so `page-check` finds svelte-check; a clean worktree has none. Run in the background with its log under /tmp. |
| integration-test | src-tauri | `cargo test --test <test file, without .rs>` | worker | One file of the application crate's integration tests (`src-tauri/tests`), alone; a long run carries the hook's `gate-output-ok` words with the file's name. |
| page-check | . | `bash build/with-node.sh npm run check` | worker | Type-checks the page (svelte-check). |
| page-build | . | `bash build/with-node.sh npm run build` | worker | Builds the page into `dist/`, which the application crate's build wants. |
| page-install | . | `bash build/with-node.sh npm ci` | worker | Installs the page's packages from `package-lock.json` into `node_modules` (git-ignored). A fresh worktree needs it before page-check, page-test, page-build and gates. |
| page-one-test | . | `bash build/with-node.sh node --experimental-strip-types --no-warnings --test src/lib/<file>.test.mjs` | worker | One test file of the page, the same way `page-test` runs them all. The jawata shell refuses `page-test` itself to a worker (PACKAGE_RUN_NOT_ALLOWED), so a worker runs the files one by one. |
| page-relock | . | `bash build/with-node.sh npm install` | worker | Brings the lock file and node_modules in line after a dependency line of package.json changed (the pinned `@jawata/screens-port`). |
| page-pin | . | `bash build/with-node.sh bash scripts/pin-screens-port.sh /tmp/28l-chat-s3` | worker | Vendors the built `@jawata/screens-port` of the chat checkout at the pinned commit into `vendor/`; the vendored `dist` is git-ignored, so a fresh worktree needs this once before `page-build`. |
| clean-worktree | . | `bash build/clean-worktree.sh <folder>` | worker | A clean checkout of main beside this one, with the built page and the bundled programs linked in, so a test run is over the step's own change and nothing else. Remove it with `git worktree remove --force <folder>`. |
| gates | . | `bash build/with-node.sh bash build/run-gates.sh` | tester | Green for this repository: the sidecar, the whole Rust workspace's tests, the page's check and tests, and the gates. At a checkpoint, not per step. |
| lib-tests-sandbox | src-tauri | `unshare --user --map-root-user --pid --fork --mount-proc bash -c 'cd <folder>/src-tauri && cargo test --lib --no-fail-fast'` | tester | Every unit test of the three binaries (forwarder, hook, application) inside the sandbox the process-ending tests need, and every binary runs even after a red one. `autonomy::tests::an_unwritable_bound_reports_failure_rather_than_freezing_the_count` and `runner::tests::wall_ttl_breach_reaps_the_seat_process_tree` are red only inside it (ledger rows 28i-R11main-13 and -14). |
| unwired-gate | . | `bash build/with-node.sh bash build/unwired-gate.sh` | tester | The hollow-wiring gate of `gates` alone: items reached only by test code. It runs no test and ends no process. |
| release-gate | . | `bash build/with-node.sh bash build/release-gate.sh` | release manager | The gate before a release. |
| forwarder-build | src-tauri | `cargo build -p jawata-forwarder` | worker | Builds the forwarder alone (`src-tauri/target/debug/jawata-forwarder`), so a script that runs the forwarder runs the checkout's own. |
| studio-build | src-tauri | `cargo build --bin jawata-studio` | worker | Builds the application's own binary (`src-tauri/target/debug/jawata-studio`), so a script that starts the studio, such as the several-windows smoke (`/tmp/7d5d-smoke/smoke.sh`), starts the checkout's own. It wants the built page in `dist/` and the bundled programs in `src-tauri/binaries`. |
| windows-without-java-guard | . | `bash build/windows-without-java-guard.sh <folder of an engine distribution>` | worker | The standing guard of the empty tool list: starts a throwaway engine over an empty workspace named `windows-without-java`, asks `tools/list` through the checkout's forwarder in agent mode, and fails unless the list holds `health_check`, `files` and `hire`. It ends its engine by the recorded pid and removes its folders under /tmp. |
| stop-all-sandbox | . | `bash build/stop-all-sandbox.sh` | worker | The one ignored test `stop_all_sandbox_ends_the_three_earlier_runs_and_no_other`, run inside `unshare --user --map-root-user --pid --fork --mount-proc` with its marker `JAWATA_SANDBOX=1`, cargo's output in a log under /tmp; the exit code is the test's. |

Not in the table on purpose: `npm run tauri dev` and `npm run dev`. A test never takes the development path.
