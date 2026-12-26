# Changelog

All notable changes to Kōon Store are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed

- The colours are a full Material You 3 palette made from the wallpaper (or from the accent chosen in
  Settings), the same as in the other Kōon apps. Without a wallpaper it is warm charcoal, no longer blue.
- The theme "System" follows the choice of light or dark made in the other Kōon apps, which is the desktop's
  setting unless you changed it there.
- The navigation is a list of pill-shaped entries with names beside their icons; a narrow window shows only
  the icons.
- The action of an app card is at its right edge.
- On the Kōon Desktop the window draws its own buttons, without a second title bar above its header.

## [0.1.4] - 2026-12-22

### Fixed

- Removing a Kōon app no longer fails with `Not a directory (os error 20)`: icon cleanup skips the files
  in `icons/hicolor` (such as `index.theme`), and an icon or menu entry that is already gone is not an error.
- Removing a Flatpak app finds the installation (user or system) it is really in; an app that is already
  gone counts as removed instead of staying in the list.
- The menu caches are refreshed after Flatpak installs and removals too (`kbuildsycoca6 --noincremental`).

## [0.1.3] - 2026-12-19

### Fixed

- Kōon apps installed from a `.tar.gz` or AppImage now appear in the application menu, with their
  icon. The release's own `.desktop` file is used when it has a valid one. Apps installed by an
  earlier version get their entry the next time the store starts, and uninstalling removes it.

## [0.1.2] - 2026-12-19

### Added

- Kōon apps that are already installed system-wide (preinstalled on Kōon OS, or by a package
  manager) show as installed, labelled "System", with **Open** instead of Install. Kōon Store never
  updates or removes them.

### Fixed

- Flathub no longer appears to be missing where it is only set up system-wide: until you choose a
  Flatpak scope yourself, the store uses the system installation there.
- If Flathub is only set up in the installation you did not choose, the banner says so instead of
  calling it missing, and its `flatpak remote-add` command matches your scope.

### Changed

- `settings.json` only holds `flatpak_scope` once you choose one. A `"user"` saved by 0.1.x was
  written without being chosen, so it is detected again.

## [0.1.1] - 2026-12-19

### Changed

- Kōon apps now load from the manifest hosted at `https://koon-os.duckdns.org/apps-manifest.json`,
  so a refresh spends far less of GitHub's anonymous rate limit. Apps it leaves out (at present
  Kōon Notes and the Kōon Suite) still come from their GitHub releases, and so does the whole list
  when the server cannot be reached.
- Downloads listed by the hosted manifest carry no SHA-256 digest yet, so they are not
  checksum-verified (GitHub-sourced downloads still are).

### Fixed

- The manifest parser reads `tag_name` as the version, takes `repo_url` when `repo` is only a
  name, reads GitHub's `digest` field and ignores downloads for other platforms.

## [0.1.0] - 2026-12-18

Initial MVP.

### Added

- Self-update, matched to how Kōon Store was installed: a portable copy replaces itself, a `.deb`
  or `.rpm` install is upgraded through `pkexec`, immutable (OSTree/bootc), development and
  unknown installs only link to the release page. Files come from the GitHub Release over HTTPS
  and are verified against `SHA256SUMS.txt` before anything is applied.
- Quiet update check on start (cached for an hour; offline and rate limits are silent), a notice
  with `current → new` and the install method, and "Check now" in Settings and on Ctrl+R.
- Setting `check_updates` and a Settings toggle, "Automatically check for Kōon Store updates"
  (on by default).
- Kōon Apps load automatically from a built-in registry that reads each app's latest GitHub
  Release (AppImage, `.tar.gz`, `.rpm`; downloads checked against SHA-256), with an optional
  custom `apps-manifest.json` address that overrides the built-in list.
- Flathub browsing and search through the Flathub API v2.
- Flatpak install, update, uninstall and launch through the `flatpak` CLI, in user or system scope.
- Task queue with live progress, cancellation and a task drawer.
- HTTPS-only networking through `curl`.
- XDG-compliant cache (API answers and icons) and settings file.
- English and Turkish localization.
- Multi-color Material You 3 theming: light, dark or system theme with selectable accent colors.
- Keyboard shortcuts: Ctrl+F / Ctrl+K (search), Ctrl+R (refresh), Esc (close / back).
- `koon-m3` pinned as a git dependency (`egehansimarikk/koon-apps`, tag `v0.2.1`).
- CI and release workflows; `.deb`, `.rpm` and portable `.tar.gz` packages.

[Unreleased]: https://github.com/egehansimarikk/Koon-Store/compare/v0.1.4...HEAD
[0.1.4]: https://github.com/egehansimarikk/Koon-Store/compare/v0.1.3...v0.1.4
[0.1.3]: https://github.com/egehansimarikk/Koon-Store/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/egehansimarikk/Koon-Store/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/egehansimarikk/Koon-Store/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/egehansimarikk/Koon-Store/releases/tag/v0.1.0
