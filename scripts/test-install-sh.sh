#!/bin/sh
# Tests install.sh's --uninstall against a made-up home folder (nothing outside it is
# touched): with a raptr command it hands over to `raptr uninstall`; without one it
# removes the service and the command itself, and with --purge the data folder (and
# Raptr's parts of the folder servers were moved to), never anything else.
#
#   sh scripts/test-install-sh.sh
#
# CI runs it with the runner's sh (dash) and in a BusyBox container.

set -eu

here="$(cd "$(dirname "$0")" && pwd)"
script="$here/../web/apps/site/public/install.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

failures=0
check() {
	if eval "$2"; then
		printf 'ok    %s\n' "$1"
	else
		printf 'FAIL  %s\n' "$1"
		failures=$((failures + 1))
	fi
}

# fresh: a new home with the service install.sh writes and a data folder whose servers
# were moved to another folder.
fresh() {
	home="$work/$1"
	mkdir -p "$home"
	if [ "$(uname -s)" = Darwin ]; then
		service="$home/Library/LaunchAgents/dev.raptr.serve.plist"
		data="$home/Library/Application Support/Raptr"
	else
		service="$home/.config/systemd/user/raptr.service"
		data="$home/.local/share/raptr"
	fi
	mkdir -p "$(dirname "$service")" "$data" "$work/$1-drive/servers/smp" "$work/$1-drive/backups"
	printf 'service\n' >"$service"
	printf 'theme = "dark"\n' >"$data/settings.toml"
	printf 'root = "%s"\n' "$work/$1-drive" >"$data/storage.toml"
	: >"$work/$1-drive/raptr-storage.toml"
	printf 'world\n' >"$work/$1-drive/servers/smp/level.dat"
	printf 'mine\n' >"$work/$1-drive/notes.txt"
	# shellcheck disable=SC2034 # read by the checks (eval)
	drive="$work/$1-drive"
}

# run_installer <args...>: install.sh in the made-up home, with no raptr on the PATH and
# no terminal to ask on.
run_installer() {
	env -i HOME="$home" PATH="$work/bin:/usr/bin:/bin" sh "$script" "$@" </dev/null >"$home.out" 2>&1
}

# Tools the script may call, made harmless.
mkdir -p "$work/bin"
for tool in systemctl launchctl loginctl; do
	printf '#!/bin/sh\nexit 0\n' >"$work/bin/$tool"
	chmod +x "$work/bin/$tool"
done

# 1. A raptr command is there: install.sh hands over to `raptr uninstall`.
fresh handover
mkdir -p "$home/.local/bin"
cat >"$home/.local/bin/raptr" <<EOF
#!/bin/sh
case "\$1" in
--version) echo "raptr 0.1.0" ;;
uninstall) [ "\${2:-}" = --help ] || echo "\$*" >"$home/called" ;;
esac
EOF
chmod +x "$home/.local/bin/raptr"
run_installer --uninstall --purge --yes
check "it runs raptr uninstall --purge --yes" '[ "$(cat "$home/called" 2>/dev/null)" = "uninstall --purge --yes" ]'
check "and leaves the rest to it" '[ -e "$service" ] && [ -d "$data" ]'

# 2. No raptr: the service and the command go, the data stays.
fresh by-hand
run_installer --uninstall --yes
check "without raptr, the service goes" '[ ! -e "$service" ]'
check "the data stays" '[ -f "$data/settings.toml" ] && [ -f "$drive/servers/smp/level.dat" ]'
check "and it says where" 'grep -q "still in" "$home.out"'

# 3. No raptr, --purge: the data folder and Raptr's parts of the drive go; the rest stays.
fresh purge
run_installer --purge --yes
check "--purge deletes the data folder" '[ ! -e "$data" ]'
check "and the servers on the other drive" '[ ! -e "$drive/servers" ] && [ ! -e "$drive/raptr-storage.toml" ]'
check "but not the drive's other files" '[ -f "$drive/notes.txt" ]'

# 4. Never a folder that isn't Raptr's data folder.
fresh guard
rm -f "$data/settings.toml" "$data/storage.toml"
printf 'thesis\n' >"$data/thesis.docx"
run_installer --purge --yes
check "a folder without Raptr's files is left alone" '[ -f "$data/thesis.docx" ]'

# 5. Without --yes and no terminal, nothing happens.
fresh ask
if command -v setsid >/dev/null 2>&1; then
	setsid sh -c 'env -i HOME="$1" PATH="$2:/usr/bin:/bin" sh "$3" --uninstall </dev/null >"$1.out" 2>&1' sh "$home" "$work/bin" "$script" || true
	check "with no terminal to ask on, nothing is removed" '[ -e "$service" ] && grep -q -- "--yes" "$home.out"'
fi

[ "$failures" -eq 0 ] || {
	printf '%s failed\n' "$failures"
	exit 1
}
printf 'all passed\n'
