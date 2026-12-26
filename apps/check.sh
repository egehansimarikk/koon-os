#!/usr/bin/env bash
# Checks every Kōon app. CI runs it before build.sh (.github/workflows/build.yml).
#
# Do not run it as root: some tests check what happens without permission. The
# PipeWire test plays and records in a private session, never in yours. It needs
# pipewire, its command line tools and wireplumber 0.5 or newer. The last checks
# need python3, desktop-file-validate and appstreamcli.
set -euo pipefail

cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")"

cargo fmt --all --check
# With Kōon DSP's screenshot mode, which the image does not use, so that it keeps
# compiling.
cargo clippy --workspace --all-targets --locked --features koondsp-ui/snapshot -- -D warnings
cargo test --workspace --locked
cargo test --workspace --locked --test pipewire -- --ignored --test-threads=1

# The files that are not Rust.
bash -n koon-shell/assets/session/start-koon-desktop
sh -n koon-shell/assets/wayfire/autostart
python3 - <<'EOF'
import configparser
import tomllib

# koon-core's tests check plugin and option names. This finds syntax errors and
# duplicate sections and keys.
for path in (
    "koon-shell/assets/wayfire/wayfire.ini",
    "koon-shell/assets/greeter/wayfire-greeter.ini",
):
    with open(path, encoding="utf-8") as file:
        configparser.ConfigParser(interpolation=None, strict=True).read_file(file)
for path in (
    "koon-shell/assets/config/shell.toml",
    "koon-shell/assets/greeter/greetd.toml",
    "koon-files/assets/files.toml",
):
    with open(path, "rb") as file:
        tomllib.load(file)
EOF
# Not koon-shell's session file: its DesktopNames key is unknown to the validator.
desktop-file-validate --no-hints koon-*/assets/*.desktop koon-*/packaging/*.desktop \
    koon-shell/assets/applications/*.desktop koon-apps/assets/{desktop,autostart}/*.desktop
appstreamcli validate --no-net koon-disk/assets/*.metainfo.xml koon-dsp/packaging/*.metainfo.xml

echo "check.sh: all checks passed"
