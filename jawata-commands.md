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
| hook-test | src-tauri | `cargo test -p jawata-hook --test <test file, without .rs>` | worker | One file of the hook crate's integration tests (`src-tauri/jawata-hook/tests`). |
| hook-unit-test | src-tauri | `cargo test -p jawata-hook --lib <test name or a part of it>` | worker | The hook crate's own unit tests whose name holds that text. |
| forwarder-test | src-tauri | `cargo test -p jawata-forwarder <test name or a part of it>` | worker | The tests of the forwarder crate (the one door, `src-tauri/jawata-forwarder`) whose name holds that text. |
| app-check | src-tauri | `cargo check --lib --tests` | worker | Compiles the application crate and its tests without linking, to see that a checkout builds on its own. In a clean worktree the same row runs in the worktree's `src-tauri`. |
| app-lib-tests | src-tauri | `cargo test --lib` | worker | Every unit test of the application crate (stage 1 of the gates), for a clean-worktree proof that a commit stands on its own; a long run, so its command carries the hook's `gate-output-ok` words. |
| crate-build | src-tauri | `cargo build -p jawata-hook` | worker | Builds the hook crate alone, to see that it compiles. |
| sidecar | . | `bash build/build-hook-sidecar.sh` | worker | Builds the hook and the forwarder as the bundled programs. A test that starts the hook through the application runs the bundled copy, so build this after a change to the hook and before such a test. |
| page-test | . | `bash build/with-node.sh npm test` | worker | The page's own tests (`src/lib/*.test.mjs`). |
| page-check | . | `bash build/with-node.sh npm run check` | worker | Type-checks the page (svelte-check). |
| page-build | . | `bash build/with-node.sh npm run build` | worker | Builds the page into `dist/`, which the application crate's build wants. |
| clean-worktree | . | `bash build/clean-worktree.sh <folder>` | worker | A clean checkout of main beside this one, with the built page and the bundled programs linked in, so a test run is over the step's own change and nothing else. Remove it with `git worktree remove --force <folder>`. |
| gates | . | `bash build/with-node.sh bash build/run-gates.sh` | tester | Green for this repository: the sidecar, the whole Rust workspace's tests, the page's check and tests, and the gates. At a checkpoint, not per step. |
| lib-tests-sandbox | src-tauri | `unshare --user --map-root-user --pid --fork --mount-proc bash -c 'cd <folder>/src-tauri && cargo test --lib --no-fail-fast'` | tester | Every unit test of the three binaries (forwarder, hook, application) inside the sandbox the process-ending tests need, and every binary runs even after a red one. `autonomy::tests::an_unwritable_bound_reports_failure_rather_than_freezing_the_count` and `runner::tests::wall_ttl_breach_reaps_the_seat_process_tree` are red only inside it (ledger rows 28i-R11main-13 and -14). |
| unwired-gate | . | `bash build/with-node.sh bash build/unwired-gate.sh` | tester | The hollow-wiring gate of `gates` alone: items reached only by test code. It runs no test and ends no process. |
| release-gate | . | `bash build/with-node.sh bash build/release-gate.sh` | release manager | The gate before a release. |

Not in the table on purpose: `npm run tauri dev` and `npm run dev`. A test never takes the development path.
