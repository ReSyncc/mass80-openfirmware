# Host-side workspace tasks. Run from host/.
#   make test      — full regression suite
#   make lint      — rustfmt check + clippy (deny warnings) + no_std check of m80-proto
#   make run-sim   — simulator on tcp://127.0.0.1:7880 (sends SUBSCRIBE 1000 ms after HELLO)
#   make run-d     — m80d against the simulator, socket in ./target/m80d.sock
#   make ctl ARGS="status"   — m80ctl against that socket

CARGO ?= cargo
PORT  ?= 7880
SOCK  ?= target/m80d.sock

.PHONY: all test lint fmt build release run-sim run-d run-emu ctl check-targets clean

all: lint test

test:
	$(CARGO) test --workspace

lint:
	$(CARGO) fmt --all --check
	$(CARGO) clippy --workspace --all-targets -- -D warnings
	$(CARGO) clippy --workspace --all-targets --all-features -- -D warnings
	$(CARGO) check -p m80-proto --no-default-features

fmt:
	$(CARGO) fmt --all

build:
	$(CARGO) build --workspace

release:
	$(CARGO) build --release -p m80d -p m80ctl -p m80-sim

run-sim:
	$(CARGO) run -p m80-sim -- --listen 127.0.0.1:$(PORT) --root target/simcard --subscribe-ms 1000

run-d:
	$(CARGO) run -p m80d -- run --endpoint tcp://127.0.0.1:$(PORT) --socket $(SOCK) --lock-file target/m80d.lock

# Against the emulator's UART1 TCP bridge (set PORT to the emulator's link port).
run-emu:
	$(CARGO) run -p m80d -- run --endpoint tcp://127.0.0.1:$(PORT) --socket $(SOCK) --lock-file target/m80d.lock

ctl:
	$(CARGO) run -q -p m80ctl -- --socket $(SOCK) $(ARGS)

# Cross-target compile checks (needs `rustup target add x86_64-pc-windows-msvc x86_64-unknown-linux-gnu`).
check-targets:
	$(CARGO) clippy --workspace --all-targets --target x86_64-unknown-linux-gnu -- -D warnings
	$(CARGO) clippy --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings

clean:
	$(CARGO) clean
