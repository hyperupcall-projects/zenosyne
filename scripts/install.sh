#!/bin/sh
# Install the Zenosyne desktop application and Slack bridge.
#
# A full install builds the debug binary, drops it on your PATH, registers a
# desktop entry and icon so it shows up in the application menu, and installs systemd
# *user* services so the app and the shortcut daemon start with your graphical
# session and the Slack bridge starts at login. Requires Node 22.18+ and pnpm.
# There is one `zenosyne` binary: the side panel, the dock and the
# shortcut daemon are its sidebar, dock and daemon subcommands.
#
# Everything lands under your home directory by default; nothing needs root.
# A full install removes old TimeParagon and TimeSlay installations and moves
# their data directories to their Zenosyne names.
#
# Usage:
#   scripts/install.sh [--prefix DIR] [--slack-only] [--no-build] [--no-enable] [--help]
#
#   --prefix DIR   Set the Zenosyne installation prefix (default: ~/.local)
#   --slack-only   Install only the Slack bridge and its systemd user service
#   --no-build     Use an existing target/debug/zenosyne instead of
#                  building it
#   --no-enable    Do not enable units or start inactive services; services
#                  stopped for this upgrade are still restored
#   --help         Show this message

set -eu

# --- Locate the repository -------------------------------------------------
script_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH='' cd -- "$script_dir/.." && pwd)
resources_dir=$repo_root/resources

# --- Defaults and argument parsing -----------------------------------------
prefix=${PREFIX:-$HOME/.local}
slack_only=0
build=1
enable=1

while [ $# -gt 0 ]; do
    case $1 in
        --prefix)
            [ $# -ge 2 ] || { echo "install.sh: --prefix needs a directory" >&2; exit 2; }
            prefix=$2
            shift 2
            ;;
        --prefix=*)
            prefix=${1#--prefix=}
            shift
            ;;
        --slack-only)
            slack_only=1
            shift
            ;;
        --no-build)
            build=0
            shift
            ;;
        --no-enable)
            enable=0
            shift
            ;;
        --help|-h)
            sed -n '2,/^[^#]/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "install.sh: unknown option: $1" >&2
            exit 2
            ;;
    esac
done

# --- XDG locations ---------------------------------------------------------
data_home=${XDG_DATA_HOME:-$HOME/.local/share}
case $data_home in
    /*) ;;
    *) data_home=$HOME/.local/share ;;
esac
config_home=${XDG_CONFIG_HOME:-$HOME/.config}
state_home=${XDG_STATE_HOME:-$HOME/.local/state}
case $state_home in
    /*) ;;
    *) state_home=$HOME/.local/state ;;
esac

bin_dir=$prefix/bin
app_dir=$data_home/applications
icon_dir=$data_home/icons/hicolor/512x512/apps
unit_dir=$config_home/systemd/user

binary=$bin_dir/zenosyne
slack_dir=$data_home/zenosyne/slack
slack_state=$state_home/zenosyne/slack
slack_env=$slack_state/.env
legacy_slack_env=$config_home/zenosyne/slack/.env

say() { printf '%s\n' "$*"; }

# Stop services before replacing their runtime. Remember active services even
# with --no-enable so an upgrade can restore them.
active_units=""
stop_active_units() {
    if command -v systemctl >/dev/null 2>&1; then
        for unit do
            if systemctl --user is-active --quiet "$unit"; then
                active_units="$active_units $unit"
                systemctl --user stop "$unit"
            fi
        done
    fi
}

# Escape paths for quoted systemd values and sed replacement strings.
unit_value() {
    printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g; s/%/%%/g' | sed 's/[\\&|]/\\&/g'
}
# Single-path directives take the complete value literally, without quotes.
unit_path() { printf '%s' "$1" | sed 's/%/%%/g; s/[\\&|]/\\&/g'; }

# Install the Slack runtime and preserve credentials across upgrades.
install_slack() {
    mkdir -p "$slack_dir/src" "$slack_state" "$unit_dir"
    chmod 0700 "$slack_state"
    install -m 0644 "$repo_root/slack/package.json" "$slack_dir/package.json"
    install -m 0644 "$repo_root/slack/src/"*.ts "$slack_dir/src/"
    install -m 0644 "$repo_root/slack/pnpm-lock.yaml" "$slack_dir/pnpm-lock.yaml"
    # Earlier installs used npm. Drop its lockfile, and its node_modules so no
    # packages it hoisted linger beside pnpm's.
    rm -f "$slack_dir/package-lock.json"
    if [ -f "$slack_dir/node_modules/.package-lock.json" ]; then
        rm -rf "$slack_dir/node_modules"
    fi
    ( cd "$slack_dir" && pnpm install --prod --frozen-lockfile --ignore-scripts )
    install -m 0600 "$repo_root/slack/.env.example" "$slack_state/.env.example"
    if [ ! -e "$slack_env" ]; then
        if [ -f "$legacy_slack_env" ]; then
            install -m 0600 "$legacy_slack_env" "$slack_env"
        elif [ -f "$repo_root/slack/.env" ]; then
            install -m 0600 "$repo_root/slack/.env" "$slack_env"
        fi
    fi
    # Migrate credentials from previous storage locations.
    (
        cd "$repo_root/slack"
        XDG_STATE_HOME="$state_home" XDG_DATA_HOME="$data_home" XDG_CONFIG_HOME="$config_home" \
            "$node_bin" --experimental-strip-types --input-type=module \
            -e 'import { prepareStorage } from "./src/config.ts"; prepareStorage();'
    )

    sed -e "s|@NODE@|$(unit_value "$node_bin")|g" \
        -e "s|@EXEC@|$(unit_value "$binary")|g" \
        -e "s|@SLACK_DIR@|$(unit_value "$slack_dir")|g" \
        -e "s|@ENV_FILE@|$(unit_value "$slack_env")|g" \
        -e "s|@DATA_HOME@|$(unit_value "$data_home")|g" \
        -e "s|@STATE_HOME@|$(unit_value "$state_home")|g" \
        -e "s|@ENV_PATH@|$(unit_path "$slack_env")|g" \
        -e "s|@WORKDIR@|$(unit_path "$slack_dir")|g" \
        "$resources_dir/zenosyne-slack.service.in" > "$unit_dir/zenosyne-slack.service"
    chmod 0644 "$unit_dir/zenosyne-slack.service"
    say "Installed unit:    $unit_dir/zenosyne-slack.service"
    if [ ! -f "$slack_env" ]; then
        say "Slack setup: copy $slack_state/.env.example to $slack_env and fill in the credentials."
        say "Then run: systemctl --user start zenosyne-slack.service"
    fi
}

enable_slack_service() {
    systemctl --user enable zenosyne-slack.service
    systemctl --user restart zenosyne-slack.service
    say "Enabled for login and restarted (when configured): zenosyne-slack.service"
}

# Resolve Node now: systemd does not load shell version-manager setup.
node_bin=$(command -v node) || { echo "install.sh: Node 22.18+ is required for the Slack bridge" >&2; exit 1; }
command -v pnpm >/dev/null 2>&1 || { echo "install.sh: pnpm is required for the Slack bridge" >&2; exit 1; }
"$node_bin" -e 'const [major, minor] = process.versions.node.split(".").map(Number); process.exit(major > 22 || (major === 22 && minor >= 18) ? 0 : 1)' || {
    echo "install.sh: Node 22.18+ is required for the Slack bridge" >&2
    exit 1
}

if [ "$slack_only" -eq 1 ]; then
    stop_active_units zenosyne-slack.service
    install_slack
    if command -v systemctl >/dev/null 2>&1; then
        if [ "$enable" -eq 1 ]; then
            systemctl --user daemon-reload
            enable_slack_service
        elif [ -n "$active_units" ]; then
            systemctl --user daemon-reload
            systemctl --user restart zenosyne-slack.service
        fi
    elif [ "$enable" -eq 1 ]; then
        say "systemctl not found; enable the Slack service yourself with:"
        say "  systemctl --user enable --now zenosyne-slack.service"
    fi
    exit 0
fi

# --- Build -----------------------------------------------------------------
if [ "$build" -eq 1 ]; then
    say "Building the debug binary..."
    ( cd "$repo_root" && cargo build -p zenosyne -p zenosyne-core --bin zenosyne --example sync_database )
fi

built=$repo_root/target/debug/zenosyne
if [ ! -x "$built" ]; then
    echo "install.sh: $built not found; run without --no-build" >&2
    exit 1
fi

# Locate the complete Chromium runtime (resources, locales and shared libraries).
cef_runtime=${ZENOSYNE_CEF_DIR:-${CEF_PATH:-}}
if [ -z "$cef_runtime" ]; then
    # build.rs records the runtime the binary was linked against in its
    # RUNPATH. target/ can also hold runtimes from older CEF versions, which
    # would fail at startup, so don't search for one.
    cef_runtime=$(readelf -d "$built" | sed -n 's/.*(RUNPATH).*\[\(.*\)\]$/\1/p' \
        | tr ':' '\n' | grep '/cef-dll-sys' | head -n 1) || true
fi
if [ -z "$cef_runtime" ] || [ ! -f "$cef_runtime/libcef.so" ]; then
    echo "install.sh: Chromium runtime not found; build first or set ZENOSYNE_CEF_DIR" >&2
    exit 1
fi

# --- Stop the current installation before changing its runtime --------------
stop_active_units zenosyne.service zenosyne-shortcuts.service \
    zenosyne-database-sync.service zenosyne-slack.service

# CEF children use the same executable, but may change their process name.
# Match executable paths in argv instead of the truncated Linux comm field.
# Include development launches as well as the installed sidebar/dock/daemon.
process_pattern=$(printf '%s\n' "$binary" "$built" "$bin_dir/zenosyne-database-sync" \
    "$repo_root/target/debug/examples/sync_database" \
    "$bin_dir/timeparagon" "$bin_dir/timeparagon-database-sync" \
    "$bin_dir/timeslay" "$bin_dir/time-slay" "$bin_dir/timeslay-database-sync" \
    | sed 's/[][\\.^$*+?(){}|]/\\&/g' | paste -sd '|')
process_pattern="^($process_pattern)([[:space:]]|$)"
process_user=$(id -u)
command -v pgrep >/dev/null 2>&1 && command -v pkill >/dev/null 2>&1 || {
    echo "install.sh: pgrep and pkill are required to stop running app processes" >&2
    exit 1
}
stop_app_processes() {
    pkill -TERM -u "$process_user" -f "$process_pattern" 2>/dev/null || true
    tries=0
    while pgrep -u "$process_user" -f "$process_pattern" >/dev/null 2>&1; do
        if [ "$tries" -eq 50 ]; then
            pkill -KILL -u "$process_user" -f "$process_pattern" 2>/dev/null || true
        elif [ "$tries" -ge 70 ]; then
            echo "install.sh: app processes are still running; refusing to replace the runtime" >&2
            exit 1
        fi
        sleep 0.1
        tries=$((tries + 1))
    done
}

# --- Remove the old TimeParagon and TimeSlay installations -----------------
# Zenosyne used to be called TimeParagon, before that TimeSlay, and before
# that time-slay. Stop what those installed, carry their data over and remove
# the rest. Data is moved only when no Zenosyne directory exists yet, so
# nothing is overwritten; the newest old name goes first.
legacy_units="timeparagon.service timeparagon-shortcuts.service timeparagon-slack.service timeparagon-database-sync.service
timeslay.service timeslay-shortcuts.service timeslay-slack.service timeslay-database-sync.service"
if command -v systemctl >/dev/null 2>&1; then
    for unit in $legacy_units; do
        systemctl --user disable --now "$unit" >/dev/null 2>&1 || true
    done
fi
for unit in $legacy_units; do
    if [ -e "$unit_dir/$unit" ]; then
        rm -f "$unit_dir/$unit"
        say "Removed old unit:  $unit_dir/$unit"
    fi
done

# Wait for manual launches and Chromium children as well as service processes.
stop_app_processes

# The app moves these itself on first start too; doing it here means the
# Slack bridge finds its credentials when it is restarted below.
for legacy in timeparagon timeslay; do
    for base in "$config_home" "$data_home" "$state_home" "${XDG_CACHE_HOME:-$HOME/.cache}"; do
        old=$base/$legacy
        new=$base/zenosyne
        [ -d "$old" ] || continue
        if [ -e "$new" ]; then
            say "Left $old in place: $new already exists. Merge or delete it yourself."
        else
            mv "$old" "$new"
            say "Moved data:        $old -> $new"
        fi
    done
done
# Old browser native-host wrappers; the manifests pointing at them go below.
rm -f "$data_home/zenosyne/timeparagon-webextension" \
    "$data_home/zenosyne/timeslay-webextension" "$data_home/zenosyne/time-slay-webextension"

for old in \
    "$bin_dir/timeparagon" "$bin_dir/timeparagon-database-sync" \
    "$prefix/lib/timeparagon" \
    "$app_dir/timeparagon.desktop" "$icon_dir/timeparagon.png" \
    "$bin_dir/timeslay" "$bin_dir/timeslay-database-sync" "$bin_dir/timeslay-panel" \
    "$bin_dir/timeslay-dock" "$bin_dir/time-slay" \
    "$prefix/lib/timeslay" \
    "$app_dir/timeslay.desktop" "$app_dir/time-slay.desktop" \
    "$icon_dir/timeslay.png" "$icon_dir/time-slay.png"
do
    if [ -e "$old" ] || [ -L "$old" ]; then
        rm -rf "$old"
        say "Removed old file:  $old"
    fi
done

# The browser extension's native host was renamed, so its manifests are
# replaced once the new binary is installed (see the end of this script).
reregister_webextension=0
for old in \
    "$config_home/google-chrome/NativeMessagingHosts/com.timeparagon.webextension.json" \
    "$config_home/chromium/NativeMessagingHosts/com.timeparagon.webextension.json" \
    "$config_home/BraveSoftware/Brave-Browser/NativeMessagingHosts/com.timeparagon.webextension.json" \
    "$config_home/microsoft-edge/NativeMessagingHosts/com.timeparagon.webextension.json" \
    "$config_home/vivaldi/NativeMessagingHosts/com.timeparagon.webextension.json" \
    "$HOME/.mozilla/native-messaging-hosts/com.timeparagon.webextension.json" \
    "$config_home/google-chrome/NativeMessagingHosts/com.timeslay.webextension.json" \
    "$config_home/chromium/NativeMessagingHosts/com.timeslay.webextension.json" \
    "$config_home/BraveSoftware/Brave-Browser/NativeMessagingHosts/com.timeslay.webextension.json" \
    "$config_home/microsoft-edge/NativeMessagingHosts/com.timeslay.webextension.json" \
    "$config_home/vivaldi/NativeMessagingHosts/com.timeslay.webextension.json" \
    "$HOME/.mozilla/native-messaging-hosts/com.timeslay.webextension.json"
do
    if [ -e "$old" ]; then
        rm -f "$old"
        say "Removed old file:  $old"
        reregister_webextension=1
    fi
done

# kwriteconfig6 cannot delete a whole group, so cut it out of kwinrulesrc.
# (KWin has no "deleteRule" key: a group left in the file is still loaded as a
# rule, even when it is missing from Order.)
rules_file="$config_home/kwinrulesrc"
kwin_rule_drop_group() {
    [ -f "$rules_file" ] || return 0
    if awk -v header="[$1]" '/^\[/ { skip = ($0 == header) } !skip' "$rules_file" > "$rules_file.new"; then
        cat "$rules_file.new" > "$rules_file"
    fi
    rm -f "$rules_file.new"
}

for legacy_rule in "TimeParagon Sidebar" "TimeSlay Sidebar"; do
    if command -v kwriteconfig6 >/dev/null 2>&1 && grep -qxF "[$legacy_rule]" "$rules_file" 2>/dev/null; then
        current=$(sed -n 's/^Order=//p' "$rules_file" | tail -n 1)
        remaining=$(printf '%s' "$current" | tr ',' '\n' | grep -vxF "$legacy_rule" | paste -sd, -)
        kwin_rule_drop_group "$legacy_rule"
        kwriteconfig6 --file kwinrulesrc --group General --key Order "$remaining"
        kwriteconfig6 --file kwinrulesrc --group General --key rules "$remaining"
        say "Removed old KWin rule: $legacy_rule"
    fi
done

mkdir -p "$prefix/lib/zenosyne/cef"
# Never truncate libraries mapped by a running sidebar. Unlink each old
# destination first so existing mappings keep their original backing inode.
cp -aL --remove-destination "$cef_runtime/." "$prefix/lib/zenosyne/cef/"

# --- Install the binaries --------------------------------------------------
mkdir -p "$bin_dir"
install -m 0755 "$built" "$binary"
say "Installed binary:  $binary"
sync_binary=$bin_dir/zenosyne-database-sync
sync_built=$repo_root/target/debug/examples/sync_database
sync_installed=0
if [ -x "$sync_built" ]; then
    install -m 0755 "$sync_built" "$sync_binary.new"
    mv -f "$sync_binary.new" "$sync_binary"
    sync_installed=1
fi

# --- Install the desktop entry and icon ------------------------------------
mkdir -p "$app_dir" "$icon_dir"
sed "s|@EXEC@|$binary|g" "$resources_dir/zenosyne.desktop.in" \
    > "$app_dir/zenosyne.desktop"
chmod 0644 "$app_dir/zenosyne.desktop"
say "Installed desktop: $app_dir/zenosyne.desktop"

install -m 0644 "$repo_root/assets/noto-hourglass-done.png" "$icon_dir/zenosyne.png"
say "Installed icon:    $icon_dir/zenosyne.png"

# --- Install the systemd user services -------------------------------------
mkdir -p "$unit_dir"
sed "s|@EXEC@|$binary|g" "$resources_dir/zenosyne.service.in" \
    > "$unit_dir/zenosyne.service"
chmod 0644 "$unit_dir/zenosyne.service"
say "Installed unit:    $unit_dir/zenosyne.service"

sed "s|@EXEC@|$binary|g" "$resources_dir/zenosyne-shortcuts.service.in" \
    > "$unit_dir/zenosyne-shortcuts.service"
chmod 0644 "$unit_dir/zenosyne-shortcuts.service"
say "Installed unit:    $unit_dir/zenosyne-shortcuts.service"

install_slack

# The Slack .env may name the old credential paths and variables.
if [ -f "$slack_env" ] && grep -qiE 'timeparagon|timeslay' "$slack_env"; then
    sed -e 's#/\(timeparagon\|timeslay\)/#/zenosyne/#g' \
        -e 's#/\(timeparagon\|timeslay\)\(["'"'"']*\)$#/zenosyne\2#' \
        -e 's/\(TIMEPARAGON\|TIMESLAY\)_/ZENOSYNE_/g' \
        -e 's/`\(timeparagon\|timeslay\)`/`zenosyne`/g' \
        -e 's/\(TimeParagon\|TimeSlay\)/Zenosyne/g' \
        "$slack_env" > "$slack_env.new"
    chmod 0600 "$slack_env.new"
    mv -f "$slack_env.new" "$slack_env"
    say "Updated old paths: $slack_env"
fi

if [ "$sync_installed" -eq 1 ]; then
    sed "s|@SYNC_BINARY@|$(unit_value "$sync_binary")|g" \
        "$resources_dir/zenosyne-database-sync.service.in" > "$unit_dir/zenosyne-database-sync.service"
    chmod 0644 "$unit_dir/zenosyne-database-sync.service"
fi

# --- Pin the panel with a KWin window rule --------------------------------
# A Wayland client cannot position or raise its own window, so the panel is
# pinned to the left edge by KWin instead. The rule matches the panel's
# distinctive title ("Zenosyne Sidebar") and is added to KWin's ordered rule
# list so it is loaded. kwriteconfig6 edits the file in place, so any rules you
# already have are left alone.
rule="Zenosyne Sidebar"
if command -v kwriteconfig6 >/dev/null 2>&1; then
    # Start from a clean group so keys from an older install do not linger.
    kwin_rule_drop_group "$rule"
    for pair in \
        "Description=$rule" \
        "title=$rule" \
        "titlematch=2" \
        "position=0,0" \
        "positionrule=2" \
        "above=true" \
        "aboverule=2" \
        "noborder=true" \
        "noborderrule=2" \
        "skiptaskbar=true" \
        "skiptaskbarrule=2"
    do
        kwriteconfig6 --file kwinrulesrc --group "$rule" --key "${pair%%=*}" "${pair#*=}"
    done

    current=$(sed -n 's/^Order=//p' "$rules_file" 2>/dev/null | tail -n 1)
    case ",$current," in
        *",$rule,"*) ;;
        *)
            if [ -n "$current" ]; then new="$current,$rule"; else new="$rule"; fi
            kwriteconfig6 --file kwinrulesrc --group General --key Order "$new"
            kwriteconfig6 --file kwinrulesrc --group General --key rules "$new"
            ;;
    esac
    say "Installed KWin rule: $rule"

    if command -v qdbus6 >/dev/null 2>&1; then
        qdbus6 org.kde.KWin /KWin org.kde.KWin.reconfigure >/dev/null 2>&1 || true
    fi
else
    say "kwriteconfig6 not found; add a KWin window rule for '$rule' yourself"
    say "  (System Settings -> Window Management -> Window Rules)"
fi

# --- Refresh caches and (optionally) enable --------------------------------
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$app_dir" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f "$data_home/icons/hicolor" >/dev/null 2>&1 || true
fi

if [ "$enable" -eq 1 ]; then
    if command -v systemctl >/dev/null 2>&1; then
        systemctl --user daemon-reload
        if [ "$sync_installed" -eq 1 ]; then
            systemctl --user enable zenosyne-database-sync.service
            systemctl --user restart zenosyne-database-sync.service
        fi
        systemctl --user enable zenosyne.service
        systemctl --user enable zenosyne-shortcuts.service
        systemctl --user restart zenosyne-shortcuts.service
        enable_slack_service
        say "Enabled for the next graphical session: zenosyne.service"
        say "Enabled and restarted: zenosyne-shortcuts.service"
    else
        say "systemctl not found; enable the units yourself with:"
        say "  systemctl --user enable zenosyne.service zenosyne-shortcuts.service zenosyne-slack.service"
        say "  systemctl --user start zenosyne-shortcuts.service zenosyne-slack.service"
    fi
fi

# Restore services that the upgrade stopped, including the visible sidebar.
# The default enable flow above has already restarted these three services.
if [ -n "$active_units" ]; then
    systemctl --user daemon-reload
    for unit in $active_units; do
        if [ "$enable" -eq 1 ]; then
            case "$unit" in
                zenosyne-shortcuts.service|zenosyne-slack.service) continue ;;
                zenosyne-database-sync.service) [ "$sync_installed" -eq 0 ] || continue ;;
            esac
        fi
        systemctl --user restart "$unit"
    done
fi

# --- PATH hint -------------------------------------------------------------
case ":$PATH:" in
    *":$bin_dir:"*) ;;
    *)
        say ""
        say "Note: $bin_dir is not on your PATH."
        say "Add it so the desktop entry and the 'zenosyne' command resolve:"
        say "  export PATH=\"$bin_dir:\$PATH\""
        ;;
esac

if [ "$reregister_webextension" -eq 1 ]; then
    say ""
    say "Registering the renamed browser native host (it replaces the old TimeSlay one):"
    ZENOSYNE_BIN=$binary "$repo_root/webextension/install.sh"
    say "Reload the browser extension; its Firefox ID is now zenosyne@example.org."
fi

say ""
say "Done. Zenosyne is installed as a desktop application."
