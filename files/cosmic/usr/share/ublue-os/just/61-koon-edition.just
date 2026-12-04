# Kōon OS COSMIC Edition: stand-ins for the commands of the other editions.
#
# Every edition ships a file at this path; the justfile imports it. Commands
# for every edition are in 60-koon.just. The COSMIC Edition has no commands of
# its own.

# The names below open a welcome window (KDE and Shell Editions) or run KDE
# Plasma tools (KDE Edition). Here they are private (not in the `ujust` list)
# and only say so, so scripts and old habits that call them get a message and
# exit status 0, not an error.

[private]
koon-welcome *args:
    @echo "koon-welcome opens the welcome window of the Kōon OS KDE and Shell Editions. The COSMIC Edition has none: run ujust to list its commands."

[private]
koon-defaults *args:
    @echo "koon-defaults applies KDE Plasma settings (Kōon OS KDE Edition). Nothing was changed. COSMIC keeps its settings in COSMIC Settings."

[private]
layout-deepin *args:
    @echo "layout-deepin changes the KDE Plasma layout (Kōon OS KDE Edition). Nothing was changed."

[private]
layout-default *args:
    @echo "layout-default restores the KDE Plasma layout (Kōon OS KDE Edition). Nothing was changed."
