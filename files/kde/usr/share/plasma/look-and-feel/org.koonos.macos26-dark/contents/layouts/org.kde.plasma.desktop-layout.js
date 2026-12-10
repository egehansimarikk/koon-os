// macOS 26 layout (Dark): a thin translucent menu bar at the top with the
// launcher and the global menu on the left, the tray and clock on the right,
// and a floating dock at the bottom that moves out of the way of windows.
// Plasma runs this when the theme is applied with "Desktop and window
// layout" ticked in the Global Theme dialog; it replaces the panels you had.
// The title bar buttons (layouts/defaults) come with the same box. KWin's
// blur and Magic Lamp come from /usr/share/koon-os/presets/macos26, merged by
// /usr/libexec/koon/kvantum-sync. Keep in step with the Light theme's copy,
// which differs only in its wallpaper.

const wallpaper = "file:///usr/share/wallpapers/KoonHorizon/";

// --- Menu bar ----------------------------------------------------------------

const bar = new Panel;
bar.location = "top";
bar.floating = false;
bar.height = 28;
bar.hiding = "none";
// Always translucent, so KWin's blur shows through it.
bar.opacity = "translucent";

const launcher = bar.addWidget("org.kde.plasma.kickoff");
launcher.currentConfigGroup = ["General"];
launcher.writeConfig("icon", "koon-os-logo");

// The focused window's menus (File, Edit, ...), as on macOS. KDE and Qt apps
// show their menus here; apps without a D-Bus menu keep their own menu bar.
bar.addWidget("org.kde.plasma.appmenu");

bar.addWidget("org.kde.plasma.panelspacer");

const tray = bar.addWidget("org.kde.plasma.systemtray");
// Keep the volume control in the bar, never tucked into the overflow popup.
// The tray's settings belong to a separate, hidden containment.
const trayContainment = desktopById(tray.readConfig("SystrayContainmentId"));
if (trayContainment) {
    trayContainment.currentConfigGroup = ["General"];
    trayContainment.writeConfig("shownItems", ["org.kde.plasma.volume"]);
}

bar.addWidget("org.kde.plasma.digitalclock");

// --- Dock --------------------------------------------------------------------

const dock = new Panel;
dock.location = "bottom";
// Floating: a gap between the dock and the screen edge, rounded corners.
dock.floating = true;
dock.alignment = "center";
// As wide as its icons.
dock.lengthMode = "fit";
// Hides when a window would cover it, comes back when the window moves away.
dock.hiding = "dodgewindows";
dock.opacity = "translucent";
dock.height = 56;

const tasks = dock.addWidget("org.kde.plasma.icontasks");
tasks.currentConfigGroup = ["General"];
tasks.writeConfig("maxStripes", 1);
tasks.writeConfig("showToolTips", true);
// EasyEffects is a Flatpak that installs after first boot.
tasks.writeConfig("launchers", [
    "applications:org.kde.dolphin.desktop",
    "preferred://browser",
    "applications:org.kde.konsole.desktop",
    "applications:systemsettings.desktop",
    "applications:com.github.wwmm.easyeffects.desktop",
]);

dock.addWidget("org.kde.plasma.marginsseparator");
dock.addWidget("org.kde.plasma.trash");

// --- Wallpaper ---------------------------------------------------------------

for (const desktop of desktopsForActivity(currentActivity())) {
    desktop.wallpaperPlugin = "org.kde.image";
    desktop.currentConfigGroup = ["Wallpaper", "org.kde.image", "General"];
    desktop.writeConfig("Image", wallpaper);
}
