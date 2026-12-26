# Kōon Disk

- Search Basic Memory in project `main` before substantial changes. Read **Kōon Disk 0.1.0 architecture** and record finalized decisions, constraints or non-obvious fixes in the relevant version section.
- Use Rust 2024 and Slint with winit and software rendering. Keep UI text Turkish, decimal units and comma separators. Keep command execution off the event loop. Preserve the app ID across the launcher, icon, Slint and AppStream.
- Run the GUI as a regular user. Only the private `pkexec … --helper` process handles SMART and partition writes. Keep fixed system tool paths, bounded requests, snapshot checks, protected disks, typed confirmation and cancellation. Never replay an interrupted write. UDisks stays in the user session.
- Never perform destructive tests on real disks. Use fixtures, mocked subprocesses or disposable image files. Do not automate authentication. Redact device identifiers in reports.
- Run `cargo fmt --check`, `cargo build --locked`, `cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked`. Use `cargo run --locked` for manual desktop checks.
- Keep Cargo.toml and ../Cargo.lock, the lock file of [all Kōon apps](../AGENTS.md), in sync. Change the version only when requested. Kōon OS builds this folder into its Shell Edition; packages for other distributions came from version tags in the app's former repository. Keep names in packaging/package.sh and src/updater.rs aligned. Test the packages locally with `cargo build --release --locked` and `bash packaging/package.sh v0.1.2` using nFPM on x86_64.
