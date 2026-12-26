# shellcheck shell=bash
# Not a build step: the scripts that install a Kōon app (koon-shell.sh,
# koon-files.sh, koon-disk.sh, koon-dsp.sh, koon-apps.sh, koon-store.sh) source it
# after defining fail().
#
# apps/build.sh compiles the apps, the Cargo workspace in apps/, before the image
# build, and puts each one's files in files/apps/<app>, with the paths and modes
# they get on the installed system. BlueBuild mounts files/ for every module, so
# the image build neither downloads nor compiles an app. No recipe may copy
# files/apps with the files module: each edition gets only some of it.
APP_FILES="$(dirname "$(realpath "${BASH_SOURCE[0]}")")/../apps"

# app_files APP: prints the paths of the app's files, without the leading slash.
app_files() {
    local dir="$APP_FILES/$1" other
    [[ -d "$dir" ]] ||
        fail "files/apps/$1 is missing. Run apps/build.sh before building the image"
    other="$(find "$dir" ! -type d ! -type f)"
    [[ -z "$other" ]] || fail "neither a file nor a folder: $other"
    find "$dir" -type f -printf '%P\n' | LC_ALL=C sort
}

# install_app_file APP PATH [TARGET]: copies one of them to /PATH, or to TARGET.
install_app_file() {
    local source="$APP_FILES/$1/$2" target="${3:-/$2}"
    [[ -f "$source" ]] || fail "apps/build.sh no longer stages $2 for $1"
    # Never replace a file from a package, the base image or another app.
    [[ ! -e "$target" && ! -L "$target" ]] || fail "$target already exists"
    install -D -m "$(stat -c %a "$source")" "$source" "$target"
}

# install_app APP [PATH…]: copies all of them, except the given ones.
install_app() {
    local app="$1" files path skipped
    shift
    files="$(app_files "$app")"
    for skipped in "$@"; do
        [[ -f "$APP_FILES/$app/$skipped" ]] ||
            fail "apps/build.sh no longer stages $skipped for $app"
    done
    while read -r path; do
        for skipped in "$@"; do
            [[ "$path" != "$skipped" ]] || continue 2
        done
        install_app_file "$app" "$path"
    done <<<"$files"
}
