// Kōon OS desktop layout. Plasma runs this when an account has no layout yet,
// and when "ujust koon-defaults" resets the layout.

const panel = new Panel;
panel.location = "bottom";
panel.floating = true;
panel.height = 2 * Math.ceil(gridUnit * 2.5 / 2);

// Keep the panel from stretching across very wide screens.
const geometry = screenGeometry(panel.screen);
const widest = Math.ceil(geometry.height * 21 / 9);
if (geometry.width > widest) {
    panel.alignment = "center";
    panel.minimumLength = widest;
    panel.maximumLength = widest;
}

const launcher = panel.addWidget("org.kde.plasma.kickoff");
launcher.currentConfigGroup = ["General"];
launcher.writeConfig("icon", "koon-os-logo");

const tasks = panel.addWidget("org.kde.plasma.icontasks");
tasks.currentConfigGroup = ["General"];
// EasyEffects is a Flatpak that installs after first boot.
tasks.writeConfig("launchers", [
    "applications:org.kde.dolphin.desktop",
    "applications:org.kde.konsole.desktop",
    // Follows the default browser (Firefox unless you change it).
    "preferred://browser",
    "applications:systemsettings.desktop",
    "applications:com.github.wwmm.easyeffects.desktop",
]);

panel.addWidget("org.kde.plasma.marginsseparator");
const tray = panel.addWidget("org.kde.plasma.systemtray");
// Keep the volume control on the panel, never tucked into the overflow popup.
// The tray's settings belong to a separate, hidden containment.
const trayContainment = desktopById(tray.readConfig("SystrayContainmentId"));
if (trayContainment) {
    trayContainment.currentConfigGroup = ["General"];
    trayContainment.writeConfig("shownItems", ["org.kde.plasma.volume"]);
}
panel.addWidget("org.kde.plasma.digitalclock");
panel.addWidget("org.kde.plasma.showdesktop");

for (const desktop of desktopsForActivity(currentActivity())) {
    desktop.wallpaperPlugin = "org.kde.image";
    desktop.currentConfigGroup = ["Wallpaper", "org.kde.image", "General"];
    desktop.writeConfig("Image", "file:///usr/share/wallpapers/KoonOS/");
}
