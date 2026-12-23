# Folder Lab: build and install following the freedesktop.org layout.
#
#   make                          build target/release/folder-lab
#   sudo make install             install into /usr/local
#   sudo make install PREFIX=/usr install into /usr
#   make install DESTDIR=pkg PREFIX=/usr BIN=target/dist/folder-lab   (for packagers)
#   sudo make uninstall
#
# Every package format (deb, rpm, pacman, xbps, tar.gz) is produced from the
# output of `make install`, so they all contain exactly the same files.

APP_ID   := io.github.ahmed_x86.folder_lab
PREFIX   ?= /usr/local
BINDIR   ?= $(PREFIX)/bin
DATADIR  ?= $(PREFIX)/share
MANDIR   ?= $(DATADIR)/man
BIN      ?= target/release/folder-lab
ICON_DIR := data/icons/hicolor
SIZES    := 16 22 24 32 48 64 128 256 512

.PHONY: all build install uninstall check clean

all build:
	cargo build --release --locked

install:
	install -Dm755 "$(BIN)" "$(DESTDIR)$(BINDIR)/folder-lab"
	@# Outside /usr/bin the launcher may not have the bin dir on its PATH, so
	@# point the desktop entry at the absolute path in that case.
	install -d "$(DESTDIR)$(DATADIR)/applications"
	@if [ "$(BINDIR)" = /usr/bin ]; then \
	  install -m644 data/$(APP_ID).desktop "$(DESTDIR)$(DATADIR)/applications/$(APP_ID).desktop"; \
	else \
	  sed 's|^Exec=folder-lab|Exec=$(BINDIR)/folder-lab|; s|^TryExec=folder-lab|TryExec=$(BINDIR)/folder-lab|' \
	    data/$(APP_ID).desktop > "$(DESTDIR)$(DATADIR)/applications/$(APP_ID).desktop"; \
	  chmod 644 "$(DESTDIR)$(DATADIR)/applications/$(APP_ID).desktop"; \
	fi
	install -Dm644 data/$(APP_ID).metainfo.xml "$(DESTDIR)$(DATADIR)/metainfo/$(APP_ID).metainfo.xml"
	install -Dm644 data/folder-lab.1 "$(DESTDIR)$(MANDIR)/man1/folder-lab.1"
	install -Dm644 $(ICON_DIR)/scalable/apps/$(APP_ID).svg "$(DESTDIR)$(DATADIR)/icons/hicolor/scalable/apps/$(APP_ID).svg"
	for s in $(SIZES); do \
	  install -Dm644 $(ICON_DIR)/$${s}x$${s}/apps/$(APP_ID).png \
	    "$(DESTDIR)$(DATADIR)/icons/hicolor/$${s}x$${s}/apps/$(APP_ID).png"; \
	done
	install -Dm644 LICENSE "$(DESTDIR)$(DATADIR)/licenses/folder-lab/LICENSE"
	install -Dm644 README.md "$(DESTDIR)$(DATADIR)/doc/folder-lab/README.md"
	@if [ -z "$(DESTDIR)" ]; then \
	  echo "Refreshing desktop, MIME and icon caches..."; \
	  update-desktop-database -q "$(DATADIR)/applications" 2>/dev/null || true; \
	  gtk-update-icon-cache -q -t -f "$(DATADIR)/icons/hicolor" 2>/dev/null || true; \
	fi

uninstall:
	rm -f "$(DESTDIR)$(BINDIR)/folder-lab"
	rm -f "$(DESTDIR)$(DATADIR)/applications/$(APP_ID).desktop"
	rm -f "$(DESTDIR)$(DATADIR)/metainfo/$(APP_ID).metainfo.xml"
	rm -f "$(DESTDIR)$(MANDIR)/man1/folder-lab.1"
	rm -f "$(DESTDIR)$(DATADIR)/icons/hicolor/scalable/apps/$(APP_ID).svg"
	for s in $(SIZES); do \
	  rm -f "$(DESTDIR)$(DATADIR)/icons/hicolor/$${s}x$${s}/apps/$(APP_ID).png"; \
	done
	rm -rf "$(DESTDIR)$(DATADIR)/licenses/folder-lab" "$(DESTDIR)$(DATADIR)/doc/folder-lab"
	@if [ -z "$(DESTDIR)" ]; then \
	  update-desktop-database -q "$(DATADIR)/applications" 2>/dev/null || true; \
	  gtk-update-icon-cache -q -t -f "$(DATADIR)/icons/hicolor" 2>/dev/null || true; \
	fi

# Validate the desktop entry and the AppStream file when the tools exist.
check:
	desktop-file-validate data/$(APP_ID).desktop
	appstreamcli validate --no-net data/$(APP_ID).metainfo.xml

clean:
	cargo clean
