# Kōon OS Shell Edition: the desktop wallpaper.
#
# greetd reads /etc/profile (and so this file) before it starts a session, and
# the Kōon Desktop's Hyprland autostart draws $KOON_WALLPAPER with swaybg. The
# login and lock screens use the same picture (/etc/xdg/koon/shell.toml).
# Your own KOON_WALLPAPER, set here before or in
# ~/.config/koon/hyprland/environment, wins.
if [ -z "${KOON_WALLPAPER:-}" ] && [ -r /usr/share/wallpapers/KoonOS/contents/images/3840x2160.png ]; then
    KOON_WALLPAPER=/usr/share/wallpapers/KoonOS/contents/images/3840x2160.png
    export KOON_WALLPAPER
fi
