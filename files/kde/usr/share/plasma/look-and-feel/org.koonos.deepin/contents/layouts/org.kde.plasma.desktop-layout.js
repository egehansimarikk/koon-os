// Kōon OS Deepin layout: a floating glass dock, centred at the bottom, as wide
// as its content. Plasma runs this when the theme is applied with its layout
// ("Use desktop layout from theme"), and when "ujust layout-deepin" resets the
// layout. Keep in step with the preset in /usr/share/koon-os/presets/deepin-style.

const dock = new Panel;
dock.location = "bottom";
// Floating: Plasma leaves a gap between the dock and the screen edges and
// rounds its corners. It touches the edge only while a window is maximised.
dock.floating = true;
dock.alignment = "center";
dock.lengthMode = "fit";
// Always translucent, so KWin's blur shows through it (the glass look).
dock.opacity = "translucent";
dock.height = 46;

// Kickoff: a compact menu above the dock, with search, favourites and
// categories, instead of the full-screen dashboard.
const launcher = dock.addWidget("org.kde.plasma.kickoff");
launcher.currentConfigGroup = ["General"];
launcher.writeConfig("icon", "koon-os-logo");
// Compact list items: more apps fit in the small menu.
launcher.writeConfig("compactMode", true);

const tasks = dock.addWidget("org.kde.plasma.icontasks");
tasks.currentConfigGroup = ["General"];
// 1 is "small": even gaps between the icons of the 46 px dock.
tasks.writeConfig("iconSpacing", 1);
tasks.writeConfig("maxStripes", 1);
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
