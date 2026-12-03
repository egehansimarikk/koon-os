#!/usr/bin/env bash
# Self-hosted runners only. Removes ghcr.io credentials that earlier jobs left
# on the machine, for the runner's user and for root, and optionally signs in
# again with this job's token.
#
#   ghcr-auth-reset.sh clean   remove every ghcr.io entry
#   ghcr-auth-reset.sh login   clean, then sign podman in (user and root) with
#                              REGISTRY_USER and REGISTRY_TOKEN
#
# A job's GITHUB_TOKEN stops working when the job ends, so an entry left by an
# earlier or cancelled job is always stale. podman, buildah, skopeo, docker and
# cosign read several auth files in turn, and an old entry in one of them can
# be sent instead of the new one: GHCR then answers 401 or 403 when the token
# for a blob upload is requested. Other registries' entries are kept.
set -euo pipefail

REGISTRY=ghcr.io

# Strips ghcr.io from the auth files of the user running this function.
strip_current_user() {
    local uid home f tmp
    uid="$(id -u)"
    home="$(getent passwd "$uid" | cut -d: -f6)"
    local files=(
        "${REGISTRY_AUTH_FILE:-}"
        "${XDG_RUNTIME_DIR:+$XDG_RUNTIME_DIR/containers/auth.json}"
        "/run/user/$uid/containers/auth.json"
        "/run/containers/$uid/auth.json"
        "/tmp/podman-run-$uid/containers/auth.json"
        "$home/.config/containers/auth.json"
        "${DOCKER_CONFIG:-$home/.docker}/config.json"
    )
    for f in "${files[@]}"; do
        [[ -n "$f" && -f "$f" ]] || continue
        if ! jq -e 'type == "object"' "$f" > /dev/null 2>&1; then
            echo "::warning::$f is not a JSON object; left as it is."
            continue
        fi
        # Matches ghcr.io and per-namespace keys such as ghcr.io/owner.
        if ! jq -e --arg r "$REGISTRY" \
            '(.auths // {}) | keys | any(sub("^https?://"; "") | . == $r or startswith($r + "/"))' \
            "$f" > /dev/null; then
            continue
        fi
        tmp="$(mktemp)"
        jq --arg r "$REGISTRY" \
            '.auths |= with_entries(select(.key | sub("^https?://"; "") | (. == $r or startswith($r + "/")) | not))' \
            "$f" > "$tmp"
        # cat keeps the file's owner and mode.
        cat "$tmp" > "$f"
        rm -f "$tmp"
        echo "Removed $REGISTRY entries from $f ($(id -un))"
    done
    # A credential helper (credsStore) keeps its secrets outside config.json.
    if command -v docker > /dev/null && docker info > /dev/null 2>&1; then
        docker logout "$REGISTRY" > /dev/null 2>&1 || true
    fi
}

clean() {
    strip_current_user
    if [[ "$(id -u)" != 0 ]]; then
        sudo -n bash "$0" --current-user-only
    fi
}

login() {
    : "${REGISTRY_USER:?REGISTRY_USER is not set}"
    : "${REGISTRY_TOKEN:?REGISTRY_TOKEN is not set}"
    clean
    printf '%s' "$REGISTRY_TOKEN" |
        podman login "$REGISTRY" --username "$REGISTRY_USER" --password-stdin
    printf '%s' "$REGISTRY_TOKEN" |
        sudo -n podman login "$REGISTRY" --username "$REGISTRY_USER" --password-stdin
}

case "${1:-}" in
    clean) clean ;;
    login) login ;;
    --current-user-only) strip_current_user ;;
    *)
        echo "Usage: $0 clean|login" >&2
        exit 2
        ;;
esac
