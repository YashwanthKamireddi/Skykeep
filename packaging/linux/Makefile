# Skykeep's files on a Linux system, in one list: every package built from source installs
# through this (the Arch, AUR and COPR recipes), so a launcher, its icon or a menu can't be
# left out of one package and not another. Each recipe kept its own list before, and the AUR
# one lost the apps' icons: Notes, Photos and the rest showed a blank icon in launchers.
# The .deb and .rpm (Tauri's src-tauri/tauri.conf.json) and the Flatpak keep their own lists;
# check-icons.py proves every package's launchers find their icons.
#
#   make -C packaging/linux install DESTDIR="$pkgdir" PREFIX=/usr [BIN=path/to/quince-app]

PREFIX ?= /usr
DESTDIR ?=
ROOT := $(abspath $(dir $(lastword $(MAKEFILE_LIST)))/../..)
# Cargo names the binary after its crate; installed as `skykeep`. A relative BIN is read from
# the repository's root (make -C moves into this folder first).
BIN ?= target/release/quince-app
PROGRAM := $(if $(filter /%,$(BIN)),$(BIN),$(ROOT)/$(BIN))
ID := io.github.yashwanthkamireddi.Skykeep
DATA := $(DESTDIR)$(PREFIX)/share
PKG := $(ROOT)/packaging

# The main icon at every size the launchers and panels ask for: size:source in src-tauri/icons.
SIZES := 16x16:16x16 24x24:24x24 32x32:32x32 48x48:48x48 64x64:64x64 128x128:128x128 \
	256x256:128x128@2x 512x512:icon

.PHONY: install
install:
	install -Dm755 "$(PROGRAM)" "$(DESTDIR)$(PREFIX)/bin/skykeep"
	@# The metainfo and the search provider name the .deb's launcher (Skykeep.desktop, Tauri's
	@# name for it); here the launcher is installed under the app ID, so both point at that.
	install -d "$(DATA)/metainfo" "$(DATA)/applications" "$(DATA)/gnome-shell/search-providers"
	sed 's|<launchable type="desktop-id">Skykeep.desktop</launchable>|<launchable type="desktop-id">$(ID).desktop</launchable>|' \
		"$(PKG)/$(ID).metainfo.xml" > "$(DATA)/metainfo/$(ID).metainfo.xml"
	@# The menu entry the .deb and .rpm get, with the names this package uses filled in.
	sed -e '/^#/d' \
		-e 's/{{name}}/Skykeep/' \
		-e 's/{{comment}}/Your iCloud, on this computer/' \
		-e 's/{{exec}}/skykeep/g' \
		-e 's/{{icon}}/$(ID)/' \
		-e 's/{{categories}}/Office;Calendar;ContactManagement;/' \
		"$(PKG)/$(ID).desktop.in" > "$(DATA)/applications/$(ID).desktop"
	@# The six apps and Send to iPhone, each its own launcher (skykeep --app notes, …).
	install -m644 "$(PKG)"/apps/*.desktop "$(DATA)/applications/"
	for size in $(SIZES); do \
		install -Dm644 "$(ROOT)/src-tauri/icons/$${size#*:}.png" \
			"$(DATA)/icons/hicolor/$${size%%:*}/apps/$(ID).png" || exit 1; \
	done
	@# Each app's own icon and Send to iPhone's, as PNG at every size, named for its launcher.
	cd "$(PKG)/icons/apps/hicolor" && find . -name '*.png' | while read -r png; do \
		install -Dm644 "$$png" "$(DATA)/icons/hicolor/$$png" || exit 1; \
	done
	@# In the desktop's own search: GNOME Shell's provider, KRunner's D-Bus plugin, and the bus
	@# entry that starts Skykeep hidden when either searches and it is not running.
	sed 's|^DesktopId=Skykeep.desktop$$|DesktopId=$(ID).desktop|' \
		"$(PKG)/$(ID).search-provider.ini" > "$(DATA)/gnome-shell/search-providers/$(ID).search-provider.ini"
	install -Dm644 "$(PKG)/$(ID).SearchProvider.service" "$(DATA)/dbus-1/services/$(ID).SearchProvider.service"
	install -Dm644 "$(PKG)/$(ID).krunner.desktop" "$(DATA)/krunner/dbusplugins/$(ID).krunner.desktop"
	@# Send to iPhone at the top of the file manager's right-click menu: Dolphin, Nemo, and
	@# GNOME Files with its Python extensions.
	install -Dm644 "$(PKG)/file-managers/skykeep-send-to-iphone.desktop" "$(DATA)/kio/servicemenus/skykeep-send-to-iphone.desktop"
	install -Dm644 "$(PKG)/file-managers/skykeep-send-to-iphone.nemo_action" "$(DATA)/nemo/actions/skykeep-send-to-iphone.nemo_action"
	install -Dm644 "$(PKG)/file-managers/skykeep_send_to_iphone.py" "$(DATA)/nautilus-python/extensions/skykeep_send_to_iphone.py"
