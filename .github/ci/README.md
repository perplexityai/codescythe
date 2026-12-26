# CI

BuildBuddy Workflows runs the Rust tests, functional tests and Linux BCR overlay
check from [`buildbuddy.yaml`](../../buildbuddy.yaml). BuildBuddy supplies its own
credentials, so the repository stores no BuildBuddy keys. Actions run on the
workflow runner and share results through BuildBuddy's remote cache. Pull
requests and merge queues use a separate cache from `main`.

GitHub Actions runs the browser tests, which need unprivileged user namespaces,
plus hook checks, the macOS BCR check, CLI cross-builds and native artifact smokes. Smoke jobs verify the commit, run attempt, repository, platform
and SHA-256 before executing downloaded binaries. `CI` fails if any of these jobs
or any BuildBuddy action fails or is missing. It waits up to 90 minutes for
BuildBuddy. After rerunning a failed BuildBuddy action, rerun the failed GitHub
Actions jobs too.

GitHub Actions Bazel caches are isolated by job and platform. Browser tests fall
back to the release-build cache for toolchain downloads. Bazel 9 repository
contents caches stay disabled because LLVM repositories can retain absolute
symlinks.

Releases require successful main CI at the exact tagged commit. Publishing stays
in GitHub Actions; no BuildBuddy credentials or staged assets are required.
