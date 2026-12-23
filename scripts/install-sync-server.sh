#!/bin/sh
# Install the Zenosyne sync server on this computer.
#
# Builds the server, puts it on your PATH, and runs it as a systemd *user*
# service that starts with the computer. Run it again to update the server; the
# data and the password stay. Needs Rust, and nothing needs root.
#
# The server listens on this computer only. docs/setup.md, "Zenosyne sync
# server", says how other devices reach it, and how to switch them to it.
#
# Usage:
#   scripts/install-sync-server.sh [--port PORT] [--prefix DIR] [--no-build]
#                                  [--no-enable] [--uninstall] [--help]
#
#   --port PORT    Where to listen (default: the port of the installed service,
#                  or 8090)
#   --prefix DIR   Set the installation prefix (default: ~/.local)
#   --no-build     Use an existing target/release/zenosyne-sync-server
#   --no-enable    Install the service without starting it
#   --uninstall    Remove the server and its service, and keep its data
#   --help         Show this message

set -eu

script_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH='' cd -- "$script_dir/.." && pwd)

die() { echo "install-sync-server.sh: $1" >&2; exit "${2:-1}"; }
say() { printf '%s\n' "$1"; }

# --- Arguments -------------------------------------------------------------
prefix=${PREFIX:-$HOME/.local}
port=
build=1
enable=1
uninstall=0

while [ $# -gt 0 ]; do
    case $1 in
        --port|--prefix)
            [ $# -ge 2 ] || die "$1 needs a value" 2
            if [ "$1" = --port ]; then port=$2; else prefix=$2; fi
            shift 2
            ;;
        --port=*) port=${1#--port=}; shift ;;
        --prefix=*) prefix=${1#--prefix=}; shift ;;
        --no-build) build=0; shift ;;
        --no-enable) enable=0; shift ;;
        --uninstall) uninstall=1; shift ;;
        --help|-h)
            sed -n '2,/^[^#]/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *) die "unknown option: $1" 2 ;;
    esac
done
case $prefix in
    /*) ;;
    *) die "--prefix must be an absolute path: $prefix" 2 ;;
esac

unit=zenosyne-sync-server.service
unit_dir=${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user
server=$prefix/bin/zenosyne-sync-server
data=${XDG_DATA_HOME:-$HOME/.local/share}/zenosyne-sync-server

# --- Removing it -----------------------------------------------------------
if [ "$uninstall" -eq 1 ]; then
    systemctl --user disable --now "$unit" 2>/dev/null || true
    rm -f "$unit_dir/$unit" "$server"
    systemctl --user daemon-reload 2>/dev/null || true
    say "Removed the sync server. Its data and password are still in $data"
    exit 0
fi

# --- Building and installing it --------------------------------------------
if [ -z "$port" ] && [ -f "$unit_dir/$unit" ]; then
    port=$(sed -n 's/^ExecStart=.* --listen 127\.0\.0\.1:\([0-9]*\)$/\1/p' "$unit_dir/$unit")
fi
port=${port:-8090}
case $port in
    *[!0-9]*) die "--port must be a number: $port" 2 ;;
esac

built=${CARGO_TARGET_DIR:-$repo_root/target}/release/zenosyne-sync-server
if [ "$build" -eq 1 ]; then
    command -v cargo >/dev/null 2>&1 || die "cargo is not installed; see https://rustup.rs"
    ( cd "$repo_root" && cargo build --release --locked -p zenosyne-sync-server )
fi
[ -x "$built" ] || die "there is no $built; run this without --no-build"

mkdir -p "$prefix/bin" "$unit_dir"
# Beside it and then in its place, as a program that runs cannot be written to.
install -m 0755 "$built" "$server.new"
mv -f "$server.new" "$server"

# Escaped for systemd, and then for sed.
server_value=$(printf '%s' "$server" |
    sed 's/\\/\\\\/g; s/"/\\"/g; s/%/%%/g' | sed 's/[\\&|]/\\&/g')
sed "s|@SERVER_BINARY@|$server_value|; s|@PORT@|$port|" \
    "$repo_root/resources/$unit.in" > "$unit_dir/$unit"
chmod 0644 "$unit_dir/$unit"

# Makes up the password the first time, so that it can be shown now.
password=$("$server" password)

if [ "$enable" -eq 1 ]; then
    systemctl --user daemon-reload
    systemctl --user enable "$unit"
    systemctl --user restart "$unit"
    # Without this, the server runs only while you are logged in.
    loginctl enable-linger 2>/dev/null ||
        say "Could not have it start before you log in. Run: sudo loginctl enable-linger $(id -un)"
    sleep 1
    systemctl --user is-active --quiet "$unit" ||
        die "the server did not start; see: journalctl --user -u $unit -n 20"
    say "The sync server is running on this computer, on port $port."
else
    say "Installed. Start it with: systemctl --user enable --now $unit"
fi
say ""
say "To reach it from your other devices with Tailscale:"
say "  sudo tailscale serve --bg --https 8444 $port"
say ""
say "Password, to enter on each device:"
say "  $password"
say ""
say "Then, on every device: Settings, Application, Use the Zenosyne sync server."
