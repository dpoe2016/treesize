PREFIX ?= $(HOME)/.local
BINDIR := $(PREFIX)/bin

.PHONY: all install uninstall check clean

all: check

install:
	install -d "$(BINDIR)"
	install -m 755 treesize "$(BINDIR)/treesize"
	install -m 755 treesize_tui.py "$(BINDIR)/treesize_tui.py"
	@echo "installiert nach $(BINDIR)"

uninstall:
	rm -f "$(BINDIR)/treesize" "$(BINDIR)/treesize_tui.py"
	@echo "entfernt aus $(BINDIR)"

check:
	bash -n treesize
	python3 -m py_compile treesize_tui.py
	@echo "OK"

clean:
	rm -rf __pycache__
