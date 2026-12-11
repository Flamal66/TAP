CARGO = cargo run -p
ADDR ?=

all:
	cargo build --workspace

install:
	cargo fetch

run-client:
	$(CARGO) client-cli $(ADDR)

run-client-gui:
	$(CARGO) client-gui $(ADDR)

run-server:
	$(CARGO) server

lint:
	cargo clippy --workspace --all-targets -- -D warnings

clean:
	rm -rf target/

.PHONY: all install run-client run-client-gui run-server lint clean
