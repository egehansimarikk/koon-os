# shellcheck shell=sh
# Kōon OS: hardware video decoding on NVIDIA (nvidia-vaapi-driver), for
# sessions systemd does not set up, such as the Shell Edition's (greetd reads
# /etc/profile). Same rule as
# /usr/lib/systemd/user-environment-generators/60-koon-nvidia-vaapi: only
# while the NVIDIA driver is loaded, since MOZ_DISABLE_RDD_SANDBOX turns off
# the sandbox of Firefox's media decoding process.
if [ -d /sys/module/nvidia_drm ]; then
    export NVD_BACKEND=direct
    export MOZ_DISABLE_RDD_SANDBOX=1
fi
