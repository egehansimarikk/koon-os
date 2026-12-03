#!/usr/bin/env bash
# Self-hosted runners only. Removes what earlier builds left in the runner
# user's own (rootless) podman storage, where the BlueBuild CLI builds,
# rechunks and pushes:
#
#   runner-image-cleanup.sh ghcr.io/<owner>/koon-os-kde
#
# - every tag of the given image, manifest lists included;
# - the base images (ghcr.io/blue-build/base-images/...), which are pulled
#   again at the start of each build;
# - containers of BlueBuild's rpm-ostree helper left by a cancelled job;
# - dangling images.
#
# Why: the CLI never removes the final images, and its own prune keeps
# tagged ones. build-chunked-oci writes to containers-storage:<image>:latest
# and opens whatever is there first, even with rechunk_clear_plan. A list left
# by an earlier (failed) build whose instance is missing made the rechunk fail:
# "OpenImageOptional: reading manifest for image instance ...: file does not
# exist". GitHub's runners start empty, so they never see this.
#
# Assumes one runner per user on the machine: a second runner sharing this
# storage could lose the images of a build in progress.
set -euo pipefail
# Byte-wise [a-z] ranges, whatever the machine's locale.
export LC_ALL=C

image="${1:?Usage: $0 <registry>/<namespace>/<image>}"
if [[ ! "$image" =~ ^[a-z0-9.-]+(/[a-z0-9._-]+)+$ ]]; then
    echo "::error::Invalid image name '$image'."
    exit 2
fi

base_prefix=ghcr.io/blue-build/base-images/
helper=ghcr.io/blue-build/rpm-ostree-container

# Containers first: an image in use by one cannot be removed.
mapfile -t containers < <(
    podman ps -a --format '{{.ID}} {{.Image}}' |
        awk -v h="$helper" 'index($2, h) == 1 { print $1 }'
)
if ((${#containers[@]})); then
    echo "Removing ${#containers[@]} rpm-ostree helper container(s)"
    podman rm -f "${containers[@]}" > /dev/null
fi

# Repository|Tag|ID. Tag is <none> for untagged (digest-only) entries.
mapfile -t entries < <(
    podman images -a --format '{{.Repository}}|{{.Tag}}|{{.ID}}' |
        awk -F'|' -v i="$image" -v b="$base_prefix" '$1 == i || index($1, b) == 1'
)
for entry in "${entries[@]}"; do
    IFS='|' read -r repo tag id <<< "$entry"
    if [[ "$tag" != "<none>" ]]; then
        ref="$repo:$tag"
        # A manifest list is removed as a list; a broken one may refuse,
        # so rmi by name follows either way.
        podman manifest rm "$ref" > /dev/null 2>&1 || true
        podman rmi -f "$ref" > /dev/null 2>&1 || true
    else
        ref="$repo@$id"
        podman rmi -f "$id" > /dev/null 2>&1 || true
    fi
    echo "Removed $ref"
done

podman image prune -f > /dev/null

# Fail here rather than after a 20-minute build.
mapfile -t left < <(
    podman images -a --format '{{.Repository}}:{{.Tag}}' |
        awk -F: -v i="$image" '$1 == i'
)
if ((${#left[@]})); then
    echo "::error::Could not remove ${left[*]} from podman storage. Remove it on the runner as its user (podman rmi -f, or podman system reset)."
    exit 1
fi
podman system df
