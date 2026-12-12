#!/usr/bin/env bash
# Build step (every edition): let normal users read the Secure Boot key.
#
# The BlueBuild base images ship /etc/pki/akmods/certs as 0750 root:akmods,
# and nobody is in the akmods group. "ujust koon-secureboot" (also behind
# "ujust enroll-secure-boot-key") and the welcome window read the certificate
# as the user, so they reported it as missing. It is a public certificate; only
# enrolling it needs root.
#
# The certificate is Kōon OS's own (koon-os.der, from files/system), whose key
# signs the kernel and NVIDIA modules. The base's BlueBuild certificate signs
# nothing in this image. Its name becomes a link to Kōon OS's, because Kōon
# Welcome has that path built in.
#
# Private keys stay closed: /etc/pki/akmods/private, if a base ever ships one,
# is 0700, and the build fails if the folder being opened holds anything but
# certificates.
set -euo pipefail

akmods=/etc/pki/akmods
certs="$akmods/certs"
cert="$certs/koon-os.der"
old_name="$certs/akmods-blue-build.der"
private="$akmods/private"

fail() {
    echo "koon-secureboot-perms: $*" >&2
    exit 1
}

[[ -f "$cert" ]] || fail "$cert is missing. Commit the certificate (CLAUDE.md, section 3)"
ln -sfn "$(basename "$cert")" "$old_name"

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
chmod 0644 "$cert"
if [[ -e "$private" ]]; then
    chmod 0700 "$private"
    [[ "$(stat -c %a "$private")" == 700 ]] || fail "$private is not mode 0700"
fi

# Users must be able to pass through every folder above the certificate.
for dir in /etc/pki "$akmods" "$certs"; do
    [[ "$(stat -c %a "$dir")" == 755 ]] || fail "$dir is not mode 0755"
done
[[ "$(stat -c %a "$cert")" == 644 ]] || fail "$cert is not mode 0644"

echo "$cert is readable by every user"
