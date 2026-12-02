// Kōon OS Deepin layout: a floating dock, centred at the bottom, as wide as its
// content. Plasma runs this when the theme is applied with its layout, and when
// "ujust layout-deepin" resets the layout. Keep in step with the preset in
// /usr/share/koon-os/presets/deepin-style.

const dock = new Panel;
dock.location = "bottom";
dock.floating = true;
dock.alignment = "center";
dock.lengthMode = "fit";
dock.opacity = "adaptive";
dock.height = 56;

const launcher = dock.addWidget("org.kde.plasma.kickerdash");
launcher.currentConfigGroup = ["General"];
launcher.writeConfig("icon", "koon-os-logo");

const tasks = dock.addWidget("org.kde.plasma.icontasks");
tasks.currentConfigGroup = ["General"];
tasks.writeConfig("iconSpacing", 2);
tasks.writeConfig("showToolTips", true);
// EasyEffects is a Flatpak that installs after first boot.
tasks.writeConfig("launchers", [
    "applications:org.kde.dolphin.desktop",
    "applications:org.kde.konsole.desktop",
    "preferred://browser",
    "applications:systemsettings.desktop",
    "applications:com.github.wwmm.easyeffects.desktop",
]);

dock.addWidget("org.kde.plasma.marginsseparator");
const tray = dock.addWidget("org.kde.plasma.systemtray");
// Keep the volume control on the dock, never tucked into the overflow popup.
const trayContainment = desktopById(tray.readConfig("SystrayContainmentId"));
if (trayContainment) {
    trayContainment.currentConfigGroup = ["General"];
    trayContainment.writeConfig("shownItems", ["org.kde.plasma.volume"]);
}
dock.addWidget("org.kde.plasma.digitalclock");

for (const desktop of desktopsForActivity(currentActivity())) {
    desktop.wallpaperPlugin = "org.kde.image";
    desktop.currentConfigGroup = ["Wallpaper", "org.kde.image", "General"];
    desktop.writeConfig("Image", "file:///usr/share/wallpapers/KoonAurora/");
}
