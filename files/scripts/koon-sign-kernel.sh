#!/usr/bin/env bash
# Build step (every edition): sign the Kōon kernel and the NVIDIA modules built
# for it with the Kōon OS Secure Boot key, then verify every signature.
#
# The private key is the GitHub secret KOON_MOK_KEY (PEM). common.yml mounts it
# as a file for this step only; it is never copied into the image. Users enrol
# the public certificate, files/system/etc/pki/akmods/certs/koon-os.der. Never
# replace the pair without a plan for installed systems: a system whose owner
# has not enrolled the new certificate does not boot with Secure Boot on.
#
# Run after koon-kernel.sh (which leaves sign-file here) and after the files
# module, and before koon-initramfs.sh, which copies the modules.
set -euo pipefail

key=/run/secrets/koon-mok.key
cert=/etc/pki/akmods/certs/koon-os.der
sign_file=/usr/libexec/koon-build/sign-file

fail() {
    echo "koon-sign-kernel: $*" >&2
    exit 1
}

[[ -s "$key" ]] || fail "no signing key. Add the GitHub secret KOON_MOK_KEY (CLAUDE.md, section 3)"
[[ -s "$cert" ]] || fail "$cert is missing. Commit the certificate (CLAUDE.md, section 3)"
[[ -x "$sign_file" ]] || fail "$sign_file is missing. koon-kernel.sh must run first"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
pem="$work/cert.pem"
openssl x509 -inform DER -in "$cert" -out "$pem"
[[ "$(openssl pkey -in "$key" -passin pass: -pubout)" == "$(openssl x509 -in "$pem" -noout -pubkey)" ]] ||
    fail "KOON_MOK_KEY does not belong to $cert"
signer="$(openssl x509 -in "$pem" -noout -subject -nameopt multiline | sed -n 's/^ *commonName *= //p')"
[[ -n "$signer" ]] || fail "$cert has no common name"

kernels=(/usr/lib/modules/*/)
(( ${#kernels[@]} == 1 )) || fail "expected one kernel, found ${#kernels[@]}"
KVER="$(basename "${kernels[0]}")"

# --- kernel -------------------------------------------------------------------

vmlinuz="/usr/lib/modules/$KVER/vmlinuz"
sbsign --key "$key" --cert "$pem" --output "$work/vmlinuz" "$vmlinuz"
install -m 0755 "$work/vmlinuz" "$vmlinuz"
sbverify --cert "$pem" "$vmlinuz" || fail "$vmlinuz is not signed with $cert"

# --- modules ------------------------------------------------------------------

# Checks the signature appended to an uncompressed module: content, CMS
# signature, a 12-byte header ending in the signature's length, and a marker.
verify_module() {
    local ko="$1" size length
    size="$(stat -c %s "$ko")"
    [[ "$(tail -c 28 "$ko" | tr -d '\0')" == "~Module signature appended~" ]] || return 1
    length=$((16#$(tail -c 32 "$ko" | head -c 4 | od -An -tx1 | tr -d ' \n')))
    (( length > 0 && length < size - 40 )) || return 1
    head -c "$((size - 40 - length))" "$ko" >"$work/content"
    tail -c "$((40 + length))" "$ko" | head -c "$length" >"$work/signature"
    openssl cms -verify -binary -inform DER -in "$work/signature" -content "$work/content" \
        -certfile "$pem" -nointern -noverify -out /dev/null
}

decompress() {
    case "$1" in
        *.ko.xz) xz -dc "$1" ;;
        *.ko.zst) zstd -qdc "$1" ;;
        *.ko) cat "$1" ;;
        *) fail "unknown module format: $1" ;;
    esac
}

mapfile -t modules < <(find "/usr/lib/modules/$KVER/extra" -type f -name '*.ko*' | sort)
(( ${#modules[@]} )) || fail "no modules to sign in /usr/lib/modules/$KVER/extra"
for module in "${modules[@]}"; do
    ko="$work/module.ko"
    decompress "$module" >"$ko"
    "$sign_file" sha256 "$key" "$pem" "$ko"
    # The kernel's own options (scripts/Makefile.modinst): its xz decoder reads
    # no other checksum than CRC32.
    case "$module" in
        *.xz) xz -c --check=crc32 --lzma2=dict=1MiB "$ko" >"$work/packed" ;;
        *.zst) zstd -qc "$ko" >"$work/packed" ;;
        *) cp "$ko" "$work/packed" ;;
    esac
    install -m 0644 "$work/packed" "$module"

    # Verify the file that ships, not the copy.
    decompress "$module" >"$work/check.ko"
    verify_module "$work/check.ko" || fail "the signature of $module is not valid"
    [[ "$(modinfo -F signer "$module")" == "$signer" ]] || fail "$module is not signed by $signer"
    echo "signed: $module"
done

# The kernel's own modules are signed while it is built, with a key that is
# inside the kernel. Without that, Secure Boot would block all of them.
[[ -n "$(modinfo -k "$KVER" -F signer nouveau)" ]] || fail "the kernel's own modules are not signed"

rm -rf "$(dirname "$sign_file")"
echo "Kernel $KVER and ${#modules[@]} modules signed by $signer"
