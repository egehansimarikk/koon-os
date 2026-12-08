#!/usr/bin/env bash
# Build step (Shell Edition only): add Kōon Hub's error watcher to koon-shell's
# labwc autostart and set up the labwc config migration.
#
# labwc does not run XDG autostart, so koon-apps' org.koon.Hub.Watch.desktop
# does nothing in the Kōon Desktop. The lines below are appended to
# /usr/share/koon-shell/labwc/autostart, which start-koon-desktop copies for
# new accounts. They run the watcher only on an image that ships that entry:
# after a rollback to an older one, the account keeps this autostart, and the
# older koon-hub has no watcher.
#
# koon-shell copies its labwc files to ~/.config/koon/labwc only at an
# account's first login. This publishes the image's rc.xml and autostart, with
# a version stamp, in /etc/xdg/koon/labwc, and makes the Kōon Desktop session
# run /usr/libexec/koon/koon-session, which updates older accounts before
# labwc starts.
#
# SCHEMA counts changes to those two files, not Kōon OS releases: accounts with
# their own edits get a backup and new files only when it goes up. RC_SCHEMA and
# AUTOSTART_SCHEMA are the SCHEMA in which each file last changed; an account
# that already has that one keeps its file.
#
# When rc.xml or autostart changes (a new koon-shell, which fails the build
# here, or the lines appended below):
#   1. raise SCHEMA by one and set the changed file's *_SCHEMA to it,
#   2. set the checksums below (those of koon-shell's own files),
#   3. add the new lines to files/shell/usr/share/koon-os/labwc-stock.sha256
#      (keep the old ones).
#
# Run this once, after koon-shell.sh, the files module (shell) and its chmod.
# koon-apps.sh (common.yml, later) checks that the watcher line is there.
set -euo pipefail

SCHEMA=2
RC_SCHEMA=1
AUTOSTART_SCHEMA=2
RC_SHA256="5d6f61f700cbd993d1f5d40b8f412951c374d82c4dce984d179197aaa4c4294e"
AUTOSTART_SHA256="0f5aba7e042672e17b76968e8d4b0f96d0374fd5f5c97e8c1e8da6c55b6d1165"

source_dir=/usr/share/koon-shell/labwc
defaults=/etc/xdg/koon/labwc
session=/usr/share/wayland-sessions/koon-desktop.desktop
wrapper=/usr/libexec/koon/koon-session
migrate=/usr/libexec/koon/labwc-migrate
stock=/usr/share/koon-os/labwc-stock.sha256

fail() {
    echo "koon-labwc-migration: $*" >&2
    exit 1
}

for program in "$wrapper" "$migrate"; do
    [[ -x "$program" ]] || fail "$program is missing or not executable"
done

for entry in "rc.xml $RC_SHA256" "autostart $AUTOSTART_SHA256"; do
    read -r name expected <<<"$entry"
    got="$(sha256sum "$source_dir/$name" | cut -d' ' -f1)"
    [[ "$got" == "$expected" ]] ||
        fail "$source_dir/$name changed ($got). Raise SCHEMA and update the checksums; see the top of this script"
done

! grep -q 'koon-hub --watch-errors' "$source_dir/autostart" ||
    fail "koon-shell's autostart runs the error watcher itself now. Remove the lines this script appends"
cat >>"$source_dir/autostart" <<'APPENDED'

# Kōon OS: Kōon Hub's error watcher (alerts when something breaks). labwc does
# not run XDG autostart, so the entry tested for here does not start it.
if [ -f /etc/xdg/autostart/org.koon.Hub.Watch.desktop ] && command -v koon-hub >/dev/null 2>&1; then
    koon-hub --watch-errors >/dev/null 2>&1 &
fi
APPENDED

"$migrate" --check-stock "$source_dir" || fail "$stock does not list the new defaults"

install -d -m 0755 "$defaults"
install -m 0644 "$source_dir/rc.xml" "$source_dir/autostart" "$defaults/"
printf '%s\n' "$SCHEMA" >"$defaults/.version"
printf '%s\n' "$RC_SCHEMA" >"$defaults/.rc.xml.version"
printf '%s\n' "$AUTOSTART_SCHEMA" >"$defaults/.autostart.version"
chmod 0644 "$defaults/.version" "$defaults/.rc.xml.version" "$defaults/.autostart.version"

# The file keeps its name, so the greeter's default_session still finds it.
#
# The "true &" is what makes logging in work. koon-greeter sends greetd the
# arguments "/bin/sh", "-c", "exec <Exec>", and greetd joins them with spaces,
# unquoted, into "exec /bin/sh -c exec <Exec>". With a plain path as Exec the
# inner shell runs only "exec", exits 0, and the login screen comes back. With
# this line the outer shell starts that no-op in the background and then execs
# the wrapper. It also works with a greeter that sends Exec as it is, so keep
# it until no supported koon-shell release has the old greeter.
session_exec="/usr/bin/true & exec $wrapper"
[[ -x /usr/bin/true ]] || fail "/usr/bin/true is missing"
# "&" in a sed replacement means "the matched text", so escape it.
sed -i "s|^Exec=start-koon-desktop\$|Exec=${session_exec//&/\\&}|" "$session"
grep -qxF "Exec=$session_exec" "$session" || fail "could not point $session at $wrapper"

# Run the line as greetd would, with a marker in place of the wrapper, both
# for koon-greeter's three arguments and for Exec sent on its own.
probe="${session_exec/"$wrapper"/echo started}"
for command in "exec /bin/sh -c exec $probe" "exec $probe"; do
    [[ "$(/bin/sh -c "$command")" == started ]] ||
        fail "greetd would not start the session with '$command'"
done
grep -q "exec /usr/bin/start-koon-desktop" "$wrapper" ||
    fail "$wrapper no longer runs start-koon-desktop"

# As in koon-shell.sh: check the types the policy will give the files.
if command -v matchpathcon >/dev/null; then
    check_type() { # type path
        local got
        got="$(matchpathcon -n "$2" | cut -d: -f3)"
        [[ "$got" == "$1" ]] || fail "$2 would be labelled $got, not $1"
    }
    check_type bin_t "$wrapper"
    check_type bin_t "$migrate"
    check_type usr_t "$stock"
    check_type etc_t "$defaults/rc.xml"
    check_type etc_t "$defaults/.version"
    check_type etc_t "$defaults/.autostart.version"
else
    echo "koon-labwc-migration: matchpathcon not found; SELinux types not checked" >&2
fi

echo "labwc config migration set up (schema $SCHEMA)"
