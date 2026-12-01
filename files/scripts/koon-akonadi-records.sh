#!/usr/bin/env bash
# Build step: run before the dnf module that removes Akonadi.
#
# Akonadi's uninstall scripts call "update-alternatives --remove". The records
# that tool keeps are in /var/lib/alternatives, and the base image ships
# without them. BlueBuild creates that directory empty before each module, so
# the call exits 2 and the whole removal fails. (Without the directory it
# succeeds, so a plain "dnf remove" in a container does not show this.)
#
# This registers the same entries the packages' install scripts did.
set -euo pipefail

directory=/etc/xdg/akonadi

# register PACKAGE BACKEND PRIORITY
register() {
    rpm -q "$1" > /dev/null || return 0
    update-alternatives --install "$directory/akonadiserverrc" akonadiserverrc \
        "$directory/akonadiserverrc.$2" "$3"
}

register akonadi-server sqlite 8
register akonadi-server-mysql mysql 10
