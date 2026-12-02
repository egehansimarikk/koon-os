# Kōon OS Shell Edition: stand-ins for the KDE Edition's commands.
#
# Every edition ships a file at this path; the justfile imports it. These
# names run KDE Plasma tools in the KDE Edition. Here they are private (not in
# the `ujust` list) and only say so, so scripts and old habits that call them
# get a message and exit status 0, not an error. Commands for every edition
# are in 60-koon.just.

[private]
koon-welcome *args:
    @echo "koon-welcome is part of the Kōon OS KDE Edition. This is the Shell Edition, which has no welcome window. Run ujust to list its commands."

[private]
koon-defaults *args:
    @echo "koon-defaults applies KDE Plasma settings (Kōon OS KDE Edition). Nothing was changed. The Shell Edition keeps its settings in ~/.config/koon/."

[private]
layout-deepin *args:
    @echo "layout-deepin changes the KDE Plasma layout (Kōon OS KDE Edition). Nothing was changed."

[private]
layout-default *args:
    @echo "layout-default restores the KDE Plasma layout (Kōon OS KDE Edition). Nothing was changed."
