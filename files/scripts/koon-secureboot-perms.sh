#!/usr/bin/env bash
# Build step (every edition): let normal users read the Secure Boot key.
#
# The BlueBuild base images ship /etc/pki/akmods/certs as 0750 root:akmods,
# and nobody is in the akmods group. "ujust koon-secureboot" (also behind
# "ujust enroll-secure-boot-key") and the welcome window read the certificate
# as the user, so they reported it as missing. It is a public certificate; only
# enrolling it needs root.
#
# Two certificates ship while Kōon OS moves to its own key:
#   blue-build.der  signs this image's kernel and NVIDIA modules (the base's)
#   koon-os.der     will sign the Kōon kernel's (from files/system)
# The base's name for the first, akmods-blue-build.der, becomes a link to the
# second: Kōon Welcome has that path built in, so it then reports the new key
# as missing and offers to enrol it. "ujust koon-secureboot" enrols both.
#
# Private keys stay closed: /etc/pki/akmods/private, if a base ever ships one,
# is 0700, and the build fails if the folder being opened holds anything but
# certificates.
set -euo pipefail

akmods=/etc/pki/akmods
certs="$akmods/certs"
base_name="$certs/akmods-blue-build.der"
base_cert="$certs/blue-build.der"
cert="$certs/koon-os.der"
private="$akmods/private"

fail() {
    echo "koon-secureboot-perms: $*" >&2
    exit 1
}

[[ -f "$cert" ]] || fail "$cert is missing from files/system"
[[ -f "$base_name" && ! -L "$base_name" ]] || fail "$base_name is missing. Check the base image"
mv "$base_name" "$base_cert"
ln -s "$(basename "$cert")" "$base_name"

# Everything in the folder becomes visible, so each entry must be a certificate.
while IFS= read -r -d '' entry; do
    [[ -f "$entry" ]] || fail "$entry is not a file"
    if grep -q 'PRIVATE KEY' "$entry"; then
        fail "$entry holds a private key"
    fi
    openssl x509 -inform DER -in "$entry" -noout 2>/dev/null ||
        openssl x509 -inform PEM -in "$entry" -noout 2>/dev/null ||
        fail "$entry is not a certificate"
done < <(find "$certs" -mindepth 1 -print0)

chmod 0755 "$certs"
chmod 0644 "$cert" "$base_cert"
if [[ -e "$private" ]]; then
    chmod 0700 "$private"
    [[ "$(stat -c %a "$private")" == 700 ]] || fail "$private is not mode 0700"
fi

# Users must be able to pass through every folder above the certificate.
for dir in /etc/pki "$akmods" "$certs"; do
    [[ "$(stat -c %a "$dir")" == 755 ]] || fail "$dir is not mode 0755"
done
for file in "$cert" "$base_cert"; do
    [[ "$(stat -c %a "$file")" == 644 ]] || fail "$file is not mode 0644"
done

echo "$cert and $base_cert are readable by every user"
