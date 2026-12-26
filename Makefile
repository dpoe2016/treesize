PREFIX ?= $(HOME)/.local
BINDIR := $(PREFIX)/bin
CARGO  ?= cargo
TARGET := target/release/treesize

.PHONY: all build install uninstall check test clean

all: build

build:
	$(CARGO) build --release

install: build
	install -d "$(BINDIR)"
	install -m 755 "$(TARGET)" "$(BINDIR)/treesize"
	@echo "installiert nach $(BINDIR)"

uninstall:
	rm -f "$(BINDIR)/treesize"
	@echo "entfernt aus $(BINDIR)"

check:
	$(CARGO) build
	$(CARGO) test
	@echo "OK"

test:
	$(CARGO) test

clean:
	$(CARGO) clean
