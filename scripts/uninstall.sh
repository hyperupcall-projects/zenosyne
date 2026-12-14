#!/bin/sh
# Remove the Zenosyne desktop application installed by install.sh.
#
# Usage:
#   scripts/uninstall.sh [--prefix DIR] [--purge] [--help]
#
#   --prefix DIR   The prefix the binary was installed under (default: ~/.local)
#   --purge        Also delete the user's config, cache, and Slack data
#   --help         Show this message

set -eu

prefix=${PREFIX:-$HOME/.local}
purge=0

while [ $# -gt 0 ]; do
    case $1 in
        --prefix)
            [ $# -ge 2 ] || { echo "uninstall.sh: --prefix needs a directory" >&2; exit 2; }
            prefix=$2
            shift 2
            ;;
        --prefix=*)
            prefix=${1#--prefix=}
            shift
            ;;
        --purge)
            purge=1
            shift
            ;;
        --help|-h)
            sed -n '2,/^[^#]/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "uninstall.sh: unknown option: $1" >&2
            exit 2
            ;;
    esac
done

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
slack_dir=$data_home/zenosyne/slack
slack_state=$state_home/zenosyne/slack

say() { printf '%s\n' "$*"; }

# --- Stop and disable the service ------------------------------------------
if command -v systemctl >/dev/null 2>&1; then
    systemctl --user disable --now zenosyne-database-sync.service >/dev/null 2>&1 || true
    systemctl --user disable --now zenosyne.service >/dev/null 2>&1 || true
    systemctl --user disable --now zenosyne-shortcuts.service >/dev/null 2>&1 || true
    systemctl --user disable --now zenosyne-slack.service >/dev/null 2>&1 || true
fi

# --- Remove installed files ------------------------------------------------
rm -f "$config_home/systemd/user/zenosyne.service"
rm -f "$config_home/systemd/user/zenosyne-shortcuts.service"
rm -f "$config_home/systemd/user/zenosyne-slack.service"
rm -rf "$slack_dir/src" "$slack_dir/node_modules"
rm -f "$slack_dir/package.json" "$slack_dir/pnpm-lock.yaml" "$slack_dir/package-lock.json"
rmdir "$slack_dir" 2>/dev/null || true
rm -f "$data_home/applications/zenosyne.desktop"
rm -f "$data_home/icons/hicolor/512x512/apps/zenosyne.png"
rm -f "$prefix/bin/zenosyne"
rm -f "$prefix/bin/zenosyne-database-sync"
rm -f "$config_home/systemd/user/zenosyne-database-sync.service"
rm -rf "$prefix/lib/zenosyne/cef"
say "Removed binaries, desktop entry, icon and systemd units."

# --- Remove the KWin window rule -------------------------------------------
rule="Zenosyne Sidebar"
if command -v kwriteconfig6 >/dev/null 2>&1; then
    rules_file="$config_home/kwinrulesrc"
    current=$(sed -n 's/^Order=//p' "$rules_file" 2>/dev/null | tail -n 1)
    remaining=$(printf '%s' "$current" | tr ',' '\n' | grep -vxF "$rule" | paste -sd, -)
    # kwriteconfig6 cannot delete a group, and KWin has no "deleteRule" key: a
    # group left in the file is still loaded, so cut it out of the file.
    if [ -f "$rules_file" ]; then
        if awk -v header="[$rule]" '/^\[/ { skip = ($0 == header) } !skip' "$rules_file" > "$rules_file.new"; then
            cat "$rules_file.new" > "$rules_file"
        fi
        rm -f "$rules_file.new"
    fi
    kwriteconfig6 --file kwinrulesrc --group General --key Order "$remaining"
    kwriteconfig6 --file kwinrulesrc --group General --key rules "$remaining"
    if command -v qdbus6 >/dev/null 2>&1; then
        qdbus6 org.kde.KWin /KWin org.kde.KWin.reconfigure >/dev/null 2>&1 || true
    fi
    say "Removed KWin rule: $rule"
fi

if command -v systemctl >/dev/null 2>&1; then
    systemctl --user daemon-reload || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$data_home/applications" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f "$data_home/icons/hicolor" >/dev/null 2>&1 || true
fi

# --- Optionally remove user data -------------------------------------------
if [ "$purge" -eq 1 ]; then
    rm -rf "$config_home/zenosyne"
    rm -rf "${XDG_CACHE_HOME:-$HOME/.cache}/zenosyne"
    rm -rf "$slack_dir" "$slack_state"
    say "Purged config, cache, and Slack data."
fi

say "Done."
