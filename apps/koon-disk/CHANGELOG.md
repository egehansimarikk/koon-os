# Changelog

All notable changes to Kōon Disk are documented here.

## [Unreleased]

### Changed

- Kōon Disk has the look of the other Kōon apps: its colors come from the wallpaper and follow it while the window is open, and it is light or dark as chosen in any of them.
- Filesystem colors are the same in light and dark and can also be told apart with color blindness.
- Notices about missing tools and updates push the page down instead of covering it. Escape closes a dialog, and nothing behind an open dialog can be reached with the keyboard.
- On the Kōon Desktop the window draws its own buttons, without a second title bar above its header.

## [0.1.3]

### Added

- Queue partition changes in **Bekleyen İşlemler**, undo or clear pending entries and apply them in order. Follow each step in **Ayrıntılar**. A failure stops the batch and marks unattempted entries.
- Preview queued changes on the partition map and cards. Create partitions in space freed by a pending shrink or deletion.
- Grow or shrink unmounted ext4, single-device Btrfs, NTFS and FAT32 partitions from the right edge. The start sector stays fixed.
- Preview aligned sizes, space gained or added and the remaining adjacent gap in **Yeniden Boyutlandır**. Confirm by typing the partition name.
- Check optional tools per partition and show Turkish progress through the existing Polkit helper.
- Recheck filesystem limits, disk identity, mount status and partition geometry before resizing. Protect system and EFI disks and stop on failed checks without replaying writes.

## [0.1.2]

### Added

- Explore partitions on an interactive, proportional map. Filesystem colors distinguish partitions, and muted areas show unallocated space.
- See mounted partition usage at a glance with bars labeled `used / total`.
- Mount and unmount partitions and power off USB drives through UDisks. Creating, deleting, or formatting a partition requires confirmation and a fresh device check.
- Follow operations with animated progress, stage descriptions, partition map transitions, and completion toasts.
- Check for missing runtime tools, copy the suggested `apt`, `dnf`, or `pacman` command, and recheck after installation.
- Check for updates in the background with guidance tailored to `.deb`, `.rpm`, `pacman`, portable `.tar.gz`, and immutable OS installations.
- Added an SVG app icon embedded in the binary and referenced by the desktop entry, AppStream metadata, and a Polkit policy.
- Added the GPL-3.0-or-later license, CI and release workflows, and GitHub issue templates.

### Changed

- The Create Partition dialog keeps the slider and MB/GB input in sync and offers `%25`, `%50`, and `Tümü` presets. It hides aligned gaps smaller than 4 MiB, selects the largest by default, and shows a dropdown when several are available.
- One Polkit prompt starts a persistent `--helper` session for SMART reports and partition writes. Cancel to browse in read-only mode and use **Yetki al** to retry.

## [0.1.1]

### Added

- Added NVMe endurance and transfer counters, ATA self-test estimates, and temperature colors.

### Changed

- Unified decimal capacity displays and Turkish number formatting.

## [0.1.0]

### Added

- Introduced the Turkish Rust and Slint desktop interface, drive discovery, and on-demand SMART reports.
- Added ATA health warnings and USB–SATA bridge retries.
