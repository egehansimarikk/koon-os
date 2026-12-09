// Kōon OS: hardware video decoding in Firefox (Fedora's RPM reads this
// folder). VA-API: Mesa (AMD, Intel through iHD or i965) and, on NVIDIA,
// nvidia-vaapi-driver, which also needs NVD_BACKEND=direct and
// MOZ_DISABLE_RDD_SANDBOX=1 (set only when the NVIDIA driver is loaded; see
// /usr/lib/systemd/user-environment-generators/60-koon-nvidia-vaapi).
// Defaults only: about:config changes them per profile.
pref("media.ffmpeg.vaapi.enabled", true);
pref("media.hardware-video-decoding.force-enabled", true);
