#!/bin/sh
# Raptr installer: https://raptr.dev/install.sh
#
#   curl -fsSL https://raptr.dev/install.sh | sh
#
# Installs the `raptr` command (the engine without a window, for `raptr serve`)
# from the latest GitHub release of xena-studios/raptr:
#   1. works out your OS (Linux or macOS) and processor (x64 or arm64),
#   2. downloads raptr-cli-<os>-<arch>.tar.gz and the release's SHA256SUMS,
#   3. checks the archive's SHA-256 and stops if it doesn't match,
#   4. installs `raptr` to ~/.local/bin (or /usr/local/bin when run as root).
# Then it sets up `raptr serve` to start with the machine: a systemd user service
# on Linux, a launchd agent on macOS (--no-service skips this). As root, without
# systemd, or next to the desktop app (which runs the engine itself), it installs
# the command and says how to finish instead. As root on Linux, --user raptr makes
# a normal user for Raptr and sets it up there. It changes nothing else.
# Source: https://github.com/xena-studios/raptr
#
# Options:
#   --no-service       just install the command; don't set up the service
#   --service          require the service (fail rather than skip it)
#   --user <name>      as root on Linux: make user <name> (if needed), let root's
#                      SSH keys sign in as it, and install Raptr and its service
#                      for that user
#   --restart          restart a running service even when servers are running
#   --dir <path>       install raptr into <path> instead
#   --version <v>      install release v<v> (e.g. 1.0.0) instead of the latest
#   --uninstall        remove Raptr instead: runs `raptr uninstall` (the service, the
#                      command, Raptr in AI tools, the Cloud link); servers stay
#   --purge            with --uninstall: delete the servers, backups and settings too
#   --yes              with --uninstall: don't ask first
#   -h, --help         show this help
#
# Environment: RAPTR_INSTALL_DIR and RAPTR_VERSION do the same as --dir and
# --version.

set -eu

REPO="xena-studios/raptr"

say() {
	printf '%s\n' "$*"
}

step() {
	printf '==> %s\n' "$*"
}

die() {
	printf 'raptr install: %s\n' "$*" >&2
	exit 1
}

# The exit code for "ran as root with --service but no --user": the app reads it and
# offers to make a user for Raptr (crates/raptr-core/src/integrations/machines.rs).
ROOT_EXIT=20

usage() {
	cat <<'EOF'
Raptr installer: installs the `raptr` command from the latest GitHub release.

  curl -fsSL https://raptr.dev/install.sh | sh
  curl -fsSL https://raptr.dev/install.sh | sh -s -- [options]

Options:
  --no-service     just install the command; don't run `raptr serve` as a
                   service (it's set up by default: systemd on Linux,
                   launchd on macOS, so it starts with the machine)
  --service        require the service: fail instead of skipping it when it
                   can't be set up (as root, or without systemd)
  --user <name>    as root on Linux: make user <name> if it doesn't exist, let
                   root's SSH keys sign in as it, keep its services running
                   after logout, and install Raptr and its service for it:
                     curl -fsSL https://raptr.dev/install.sh | sh -s -- --user raptr
  --restart        restart the service on a re-run even when servers are
                   running (they're stopped and saved first)
  --dir <path>     install raptr into <path> (default: ~/.local/bin, or
                   /usr/local/bin as root)
  --version <v>    install release v<v> (e.g. 1.0.0) instead of the latest
  --uninstall      remove Raptr from this machine instead: the service, the raptr
                   command, Raptr in AI tools and the Raptr Cloud link. Servers,
                   backups and settings stay:
                     curl -fsSL https://raptr.dev/install.sh | sh -s -- --uninstall
  --purge          with --uninstall: also delete the servers, backups and settings
                   (and Raptr's containers)
  --yes            with --uninstall: don't ask first
                   (as root, --user <name> removes Raptr from that user)
  -h, --help       show this help

Docs: https://raptr.dev/docs/headless/ and https://raptr.dev/docs/uninstall/
EOF
}

has() {
	command -v "$1" >/dev/null 2>&1
}

# download <url> <file>
download() {
	if has curl; then
		curl -fsSL --proto '=https' --tlsv1.2 --retry 3 -o "$2" "$1"
	elif has wget; then
		wget -q --https-only -O "$2" "$1"
	else
		die "needs curl or wget to download Raptr"
	fi
}

# sha256 <file>: prints the file's SHA-256 in hex
sha256() {
	if has sha256sum; then
		sha256sum "$1" | cut -d ' ' -f 1
	elif has shasum; then
		shasum -a 256 "$1" | cut -d ' ' -f 1
	elif has openssl; then
		openssl dgst -sha256 "$1" | sed 's/^.*= *//'
	else
		die "needs sha256sum, shasum or openssl to check the download"
	fi
}

detect_os() {
	case "$(uname -s)" in
	Linux) echo linux ;;
	Darwin) echo macos ;;
	*) die "this script supports Linux and macOS. On Windows, download Raptr from https://raptr.dev/download" ;;
	esac
}

detect_arch() {
	case "$(uname -m)" in
	x86_64 | amd64)
		# A shell under Rosetta on Apple silicon says x86_64; the Mac is arm64.
		if [ "$(uname -s)" = Darwin ] && [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" = 1 ]; then
			echo arm64
		else
			echo x64
		fi
		;;
	aarch64 | arm64) echo arm64 ;;
	*) die "no Raptr build for this processor ($(uname -m)); see https://raptr.dev/download" ;;
	esac
}

# systemd_quote <path>: the path as one quoted word for ExecStart (\ and " escaped,
# % and $ doubled so systemd doesn't expand them).
systemd_quote() {
	printf '"%s"' "$(printf '%s' "$1" | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g' -e 's/%/%%/g' -e 's/\$/$$/g')"
}

# xml_escape <text>: the text with &, < and > escaped for a plist.
xml_escape() {
	printf '%s' "$1" | sed -e 's/&/\&amp;/g' -e 's/</\&lt;/g' -e 's/>/\&gt;/g'
}

LAUNCHD_LABEL=dev.raptr.serve

# With --user, the user Raptr is set up for (as root): its name, uid and home.
as=""
as_uid=""
as_home=""

# run_as <command...>: runs it as the --user user (with that user's systemd), or as
# whoever runs the installer.
run_as() {
	if [ -n "$as" ]; then
		runuser -u "$as" -- env HOME="$as_home" USER="$as" LOGNAME="$as" \
			XDG_RUNTIME_DIR="/run/user/$as_uid" \
			DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$as_uid/bus" "$@"
	else
		"$@"
	fi
}

# desktop_app: prints where the Raptr desktop app is installed, if it is.
desktop_app() {
	case "$(uname -s)" in
	Darwin)
		for app in /Applications/Raptr.app "$HOME/Applications/Raptr.app"; do
			if [ -d "$app" ]; then
				printf '%s' "$app"
				return 0
			fi
		done
		;;
	Linux)
		if has raptr-desktop; then
			command -v raptr-desktop
			return 0
		fi
		for app in /usr/bin/raptr-desktop "$HOME"/Applications/[Rr]aptr*.AppImage "$HOME"/.local/bin/[Rr]aptr*.AppImage; do
			if [ -e "$app" ]; then
				printf '%s' "$app"
				return 0
			fi
		done
		;;
	esac
	return 1
}

# may_restart <bin>: whether to restart the running service now. Restarting stops the
# servers it runs, so with servers up it asks first (or, with no terminal to ask in,
# leaves the old version running and says how to switch).
may_restart() {
	[ "$restart" = yes ] && return 0
	running="$(run_as "$1" list 2>/dev/null | grep -cE '\[ (RUNNING|STARTING) \]' || true)"
	[ "${running:-0}" -gt 0 ] || return 0
	say "    $running server(s) are running. Restarting the service stops them (they save first)."
	if [ -t 1 ] && answer="$(sh -c 'printf "    Restart it now? [y/N] " >/dev/tty && read -r a </dev/tty && printf %s "$a"' 2>/dev/null)"; then
		case "$answer" in
		[yY]*) return 0 ;;
		esac
	fi
	return 1
}

write_launchd() {
	bin="$1"
	[ "$(id -u)" -ne 0 ] || die "on macOS the service runs as you: run the installer as the user who should own the servers, without sudo"
	plist="$HOME/Library/LaunchAgents/$LAUNCHD_LABEL.plist"
	logs="$HOME/Library/Logs"
	uid="$(id -u)"
	loaded=""
	for domain in "gui/$uid" "user/$uid"; do
		if launchctl print "$domain/$LAUNCHD_LABEL" >/dev/null 2>&1; then
			loaded="$domain"
			break
		fi
	done
	step "Writing $plist"
	mkdir -p "$HOME/Library/LaunchAgents" "$logs"
	cat >"$plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>$LAUNCHD_LABEL</string>
	<key>ProgramArguments</key>
	<array>
		<string>$(xml_escape "$bin")</string>
		<string>serve</string>
	</array>
	<key>EnvironmentVariables</key>
	<dict>
		<key>PATH</key>
		<string>$(xml_escape "$(dirname "$bin")"):/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin</string>
	</dict>
	<key>RunAtLoad</key>
	<true/>
	<key>KeepAlive</key>
	<dict>
		<key>SuccessfulExit</key>
		<false/>
	</dict>
	<key>ExitTimeOut</key>
	<integer>150</integer>
	<key>StandardOutPath</key>
	<string>$(xml_escape "$logs/raptr.log")</string>
	<key>StandardErrorPath</key>
	<string>$(xml_escape "$logs/raptr.log")</string>
</dict>
</plist>
EOF
	if [ -n "$loaded" ] && ! may_restart "$bin"; then
		say "    The service keeps running the old version for now. When the servers can stop, run:"
		say "      launchctl kickstart -k $loaded/$LAUNCHD_LABEL"
		return
	fi
	step "Starting the service"
	# The login session's domain, or over SSH with nobody logged in at the screen,
	# the user's background domain.
	for domain in "gui/$uid" "user/$uid"; do
		# Bootout first: on a re-run the new binary takes over.
		launchctl bootout "$domain/$LAUNCHD_LABEL" >/dev/null 2>&1 || true
		if launchctl bootstrap "$domain" "$plist" 2>/dev/null; then
			say "    raptr serve runs while you're logged in, and starts when you log in."
			say "    To keep it running with nobody logged in, turn on automatic login"
			say "    (System Settings, Users & Groups) for this user."
			return
		fi
	done
	say "    Couldn't start it now; it starts the next time you log in. To start it now:"
	say "      launchctl bootstrap gui/$uid $plist"
}

# lingering <user>: whether systemd keeps <user>'s services running after they log out.
lingering() {
	[ -e "/var/lib/systemd/linger/$1" ] ||
		loginctl show-user "$1" -p Linger 2>/dev/null | grep -qx 'Linger=yes'
}

# ensure_linger <user>: turns lingering on when it can, or says the one command that does.
ensure_linger() {
	if lingering "$1"; then
		say "    Lingering is on, so raptr keeps running after $1 logs out."
	elif has loginctl && loginctl enable-linger "$1" 2>/dev/null && lingering "$1"; then
		say "    Turned lingering on, so raptr keeps running after $1 logs out."
	else
		say ""
		say "Warning: raptr stops when $1 logs out. To keep it running, run this once:"
		say "  sudo loginctl enable-linger $1"
	fi
}

write_systemd() {
	bin="$1"
	[ "$(uname -s)" = Linux ] || die "the service needs Linux (systemd) or macOS (launchd)"
	has systemctl || die "the service needs systemd (systemctl not found); use --no-service"

	if [ -n "$as" ]; then
		owner="$as"
		unit_dir="$as_home/.config/systemd/user"
	else
		owner="$(id -un)"
		unit_dir="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
	fi
	unit="$unit_dir/raptr.service"
	step "Writing $unit"
	run_as mkdir -p "$unit_dir"
	# KillMode=mixed: stopping sends SIGTERM to raptr alone, which stops the game servers
	# so they save; whatever is left after TimeoutStopSec is killed.
	run_as tee "$unit" >/dev/null <<EOF
[Unit]
Description=Raptr (raptr serve)

[Service]
ExecStart=$(systemd_quote "$bin") serve
Restart=on-failure
KillMode=mixed
TimeoutStopSec=150

[Install]
WantedBy=default.target
EOF
	step "Starting the service"
	run_as systemctl --user daemon-reload
	run_as systemctl --user enable raptr.service
	# Restart, not just start: on a re-run the new binary takes over.
	if run_as systemctl --user is-active --quiet raptr.service && ! may_restart "$bin"; then
		say "    The service keeps running the old version for now. When the servers can stop, run:"
		say "      systemctl --user restart raptr"
	else
		run_as systemctl --user restart raptr.service
	fi
	ensure_linger "$owner"
}

write_service() {
	if [ "$(uname -s)" = Darwin ]; then
		write_launchd "$1"
	else
		write_systemd "$1"
	fi
}

# setup_user <name>: as root, makes the user Raptr runs as, lets root's SSH keys sign
# in as it and starts its systemd (lingering), so the service can be set up there.
setup_user() {
	name="$1"
	if ! has systemctl || ! has loginctl; then
		die "--user needs systemd (systemctl and loginctl)"
	fi
	has runuser || die "--user needs the runuser command (util-linux)"

	if ! id -u "$name" >/dev/null 2>&1; then
		step "Making a user called $name"
		shell=/bin/sh
		[ ! -x /bin/bash ] || shell=/bin/bash
		if has useradd; then
			useradd --create-home --shell "$shell" "$name"
		elif has adduser; then
			adduser --disabled-password --gecos "" "$name"
		else
			die "couldn't make the user $name (no useradd or adduser here). Make it, then run this again"
		fi
	fi
	as="$name"
	as_uid="$(id -u "$name")"
	as_home="$(awk -F: -v u="$name" '$1 == u { print $6; exit }' /etc/passwd)"
	[ -n "$as_home" ] || as_home="$(getent passwd "$name" 2>/dev/null | cut -d: -f6)"
	[ "$as_uid" -ne 0 ] || die "$name is another name for root; pick a different user"
	[ -n "$as_home" ] && [ -d "$as_home" ] || die "$name has no home folder; give it one, then run this again"

	keys="$HOME/.ssh/authorized_keys"
	if [ -s "$keys" ]; then
		step "Letting the SSH keys that sign in as root sign in as $name"
		run_as mkdir -p "$as_home/.ssh"
		run_as chmod 700 "$as_home/.ssh"
		# Theirs first, then root's, each line once.
		{
			[ ! -f "$as_home/.ssh/authorized_keys" ] || cat "$as_home/.ssh/authorized_keys"
			cat "$keys"
		} | awk 'NF && !seen[$0]++' >"$tmp/authorized_keys"
		run_as tee "$as_home/.ssh/authorized_keys" >/dev/null <"$tmp/authorized_keys"
		run_as chmod 600 "$as_home/.ssh/authorized_keys"
	else
		say "    root has no SSH keys in $keys. To sign in as $name, add your public key"
		say "    to $as_home/.ssh/authorized_keys."
	fi

	step "Keeping $name's services running when nobody is logged in"
	loginctl enable-linger "$name" || die "couldn't turn on lingering for $name (loginctl enable-linger $name)"
	# Lingering starts the user's systemd; wait for it.
	tries=0
	while [ ! -S "/run/user/$as_uid/bus" ] && [ "$tries" -lt 15 ]; do
		sleep 1
		tries=$((tries + 1))
	done
	[ -S "/run/user/$as_uid/bus" ] ||
		die "$name's systemd didn't start (no /run/user/$as_uid/bus). Check: systemctl status user@$as_uid"
}

# ask <question>: a yes from the terminal (also when the script comes through a pipe).
# No terminal means no.
ask() {
	[ "$yes" = yes ] && return 0
	if answer="$(sh -c 'printf "%s [y/N] " "$1" >/dev/tty && read -r a </dev/tty && printf %s "$a"' sh "$1" 2>/dev/null)"; then
		case "$answer" in
		[yY]*) return 0 ;;
		esac
		return 1
	fi
	die "no terminal to ask on. Run it again with --yes to go ahead"
}

# find_raptr: prints the raptr command install.sh put in place (or the one on the
# PATH), if there is one that runs.
find_raptr() {
	# /usr/local/bin is where it goes as root.
	root_bin=""
	[ "$(id -u)" -ne 0 ] || [ -n "$as" ] || root_bin=/usr/local/bin/raptr
	for candidate in ${dir:+"$dir/raptr"} "$home/.local/bin/raptr" ${root_bin:+"$root_bin"}; do
		if [ -x "$candidate" ] && "$candidate" --version >/dev/null 2>&1; then
			printf '%s' "$candidate"
			return 0
		fi
	done
	if [ -z "$as" ] && has raptr && raptr --version >/dev/null 2>&1; then
		command -v raptr
		return 0
	fi
	return 1
}

# data_folder: Raptr's data folder for the user being removed.
data_folder() {
	if [ -z "$as" ] && [ -n "${RAPTR_HOME:-}" ]; then
		printf '%s' "$RAPTR_HOME"
	elif [ "$(uname -s)" = Darwin ]; then
		printf '%s' "$home/Library/Application Support/Raptr"
	elif [ -z "$as" ] && [ -n "${XDG_DATA_HOME:-}" ]; then
		printf '%s' "$XDG_DATA_HOME/raptr"
	else
		printf '%s' "$home/.local/share/raptr"
	fi
}

# remove_data <folder>: deletes a data folder (and Raptr's parts of the folder servers
# were moved to), after checking it is one.
remove_data() {
	data="$1"
	[ -d "$data" ] || return 0
	if [ "$data" = / ] || [ "$data" = "$home" ] ||
		{ [ ! -e "$data/version.toml" ] && [ ! -e "$data/settings.toml" ] && [ ! -d "$data/servers" ]; }; then
		say "    $data doesn't look like Raptr's data folder, so it was left alone."
		return 0
	fi
	moved="$(sed -n 's/^root = "\(.*\)"$/\1/p' "$data/storage.toml" 2>/dev/null | head -n 1)"
	if [ -n "$moved" ] && [ -e "$moved/raptr-storage.toml" ]; then
		step "Deleting the servers and backups in $moved"
		run_as rm -rf "$moved/servers" "$moved/backups" "$moved/trash" "$moved/tmp" "$moved/raptr-storage.toml"
		run_as rmdir "$moved" 2>/dev/null || true
	fi
	step "Deleting $data"
	run_as rm -rf "$data"
}

# uninstall_by_hand: what `raptr uninstall` does, for when there's no raptr to run: the
# service, the command and (with --purge) the data. AI tools' entries and the Raptr
# Cloud link need raptr; it says so.
uninstall_by_hand() {
	data="$(data_folder)"
	say "There's no raptr command here to remove Raptr with, so this removes what"
	say "install.sh set up: the raptr service and the raptr command."
	if [ "$purge" = yes ]; then
		say "With --purge it also DELETES, for good, every server, backup and setting in:"
		say "  $data"
	fi
	ask "Go ahead?" || {
		say "Nothing was removed."
		return 0
	}
	if [ "$(uname -s)" = Darwin ]; then
		uid="$(id -u)"
		for domain in "gui/$uid" "user/$uid"; do
			launchctl bootout "$domain/$LAUNCHD_LABEL" >/dev/null 2>&1 || true
		done
		plist="$home/Library/LaunchAgents/$LAUNCHD_LABEL.plist"
		if [ -e "$plist" ]; then
			step "Removing $plist"
			rm -f "$plist" "$home/Library/Logs/raptr.log"
		fi
	else
		if [ -n "$as" ]; then
			unit="$home/.config/systemd/user/raptr.service"
		else
			unit="${XDG_CONFIG_HOME:-$home/.config}/systemd/user/raptr.service"
		fi
		if [ -e "$unit" ]; then
			step "Removing $unit"
			if has systemctl; then
				run_as systemctl --user disable --now raptr.service >/dev/null 2>&1 || true
			fi
			run_as rm -f "$unit"
			if has systemctl; then
				run_as systemctl --user daemon-reload >/dev/null 2>&1 || true
			fi
		fi
	fi
	root_bin=""
	[ "$(id -u)" -ne 0 ] || [ -n "$as" ] || root_bin=/usr/local/bin/raptr
	for candidate in ${dir:+"$dir/raptr"} "$home/.local/bin/raptr" ${root_bin:+"$root_bin"}; do
		# Never the one an app package put there (raptr-desktop beside it).
		if [ -f "$candidate" ] && [ ! -e "$(dirname "$candidate")/raptr-desktop" ]; then
			step "Removing $candidate"
			rm -f "$candidate"
		fi
	done
	if [ "$purge" = yes ]; then
		remove_data "$data"
		say ""
		say "Raptr's containers and database volumes, if it made any, are still there. To see them:"
		say "  docker ps -a --filter label=dev.raptr.server; docker volume ls --filter label=raptr.data"
	elif [ -d "$data" ]; then
		say ""
		say "Your servers, backups and settings are still in $data."
	fi
	say ""
	say "If you set up Raptr in an AI tool, remove its \"raptr\" entry there. If this machine"
	say "was linked to Raptr Cloud, remove it under Machines in the Raptr app."
}

uninstall_main() {
	home="$HOME"
	if [ -n "$user" ]; then
		id -u "$user" >/dev/null 2>&1 || die "there's no user called $user"
		as="$user"
		as_uid="$(id -u "$user")"
		as_home="$(awk -F: -v u="$user" '$1 == u { print $6; exit }' /etc/passwd)"
		[ -n "$as_home" ] || as_home="$(getent passwd "$user" 2>/dev/null | cut -d: -f6)"
		[ -n "$as_home" ] || die "$user has no home folder"
		home="$as_home"
	elif [ "$(id -u)" -eq 0 ] && [ "$(uname -s)" = Linux ]; then
		say "You're root: this removes Raptr for root. For the user Raptr runs as, add"
		say "--user <name> (for example --user raptr)."
	fi

	if bin="$(find_raptr)" && run_as "$bin" uninstall --help >/dev/null 2>&1; then
		set -- uninstall
		[ "$purge" = no ] || set -- "$@" --purge
		[ "$yes" = no ] || set -- "$@" --yes
		run_as "$bin" "$@" </dev/null || exit $?
	else
		uninstall_by_hand
	fi

	if [ -n "$as" ] && lingering "$as" && has loginctl; then
		step "Turning lingering off for $as"
		loginctl disable-linger "$as" || true
		say "    To delete the user too: userdel -r $as"
	fi
	say ""
	say "Docs: https://raptr.dev/docs/uninstall/"
}

main() {
	# Files and folders it makes are readable by others but writable only by their owner.
	umask 022
	# auto: set up the service when this machine can (default); yes: required; no: skip.
	service=auto
	restart=no
	user=""
	dir="${RAPTR_INSTALL_DIR:-}"
	version="${RAPTR_VERSION:-}"
	uninstall=no
	purge=no
	yes=no

	while [ $# -gt 0 ]; do
		case "$1" in
		--service) service=yes ;;
		--no-service) service=no ;;
		--restart) restart=yes ;;
		--uninstall) uninstall=yes ;;
		--purge)
			uninstall=yes
			purge=yes
			;;
		--yes | -y) yes=yes ;;
		--user)
			[ $# -ge 2 ] || die "--user needs a user name, like raptr"
			user="$2"
			shift
			;;
		--user=*) user="${1#--user=}" ;;
		--dir)
			[ $# -ge 2 ] || die "--dir needs a folder"
			dir="$2"
			shift
			;;
		--dir=*) dir="${1#--dir=}" ;;
		--version)
			[ $# -ge 2 ] || die "--version needs a version, like 1.0.0"
			version="$2"
			shift
			;;
		--version=*) version="${1#--version=}" ;;
		-h | --help)
			usage
			exit 0
			;;
		*) die "unknown option: $1 (try --help)" ;;
		esac
		shift
	done

	if [ "$uninstall" = yes ]; then
		if [ -n "$user" ]; then
			[ "$(id -u)" -eq 0 ] || die "--user is for root"
			case "$user" in
			"" | -* | *[!a-z0-9_-]* | root) die "--user needs a plain user name other than root, like raptr" ;;
			esac
		fi
		uninstall_main
		return
	fi

	if [ -n "$user" ]; then
		[ "$(id -u)" -eq 0 ] || die "--user is for root: it makes a user. Without it, Raptr is set up for you ($(id -un))"
		[ "$(uname -s)" = Linux ] || die "--user works on Linux. On macOS, run the installer as the user who should own the servers, without sudo"
		case "$user" in
		"" | -* | *[!a-z0-9_-]*) die "--user needs a plain user name, like raptr" ;;
		root) die "--user needs a user other than root, like raptr" ;;
		esac
	fi

	# The service runs game servers as a normal user. Asked for it as root, say exactly
	# how to get one (the app reads ROOT_EXIT and offers to do it).
	if [ "$(id -u)" -eq 0 ] && [ -z "$user" ] && [ "$service" = yes ]; then
		if [ "$(uname -s)" = Linux ]; then
			printf '%s\n' \
				"raptr install: you're signed in as root, and Raptr runs game servers as a normal user." \
				"To make a user called raptr for it and install there, run:" \
				"  curl -fsSL https://raptr.dev/install.sh | sh -s -- --user raptr" \
				"It lets the SSH keys that sign in as root sign in as raptr too; then use raptr@this-machine." >&2
		else
			printf '%s\n' "raptr install: you're signed in as root. Sign in as the user who should own the servers and run the installer again, without sudo." >&2
		fi
		exit "$ROOT_EXIT"
	fi

	os="$(detect_os)"
	arch="$(detect_arch)"
	asset="raptr-cli-$os-$arch.tar.gz"
	if [ -n "$version" ]; then
		base="https://github.com/$REPO/releases/download/v${version#v}"
	else
		base="https://github.com/$REPO/releases/latest/download"
	fi

	tmp="$(mktemp -d 2>/dev/null || mktemp -d -t raptr)"
	trap 'rm -rf "$tmp"' EXIT
	trap 'exit 130' INT TERM

	step "Downloading $asset"
	download "$base/$asset" "$tmp/$asset" ||
		die "couldn't download $base/$asset. Is there a release yet? See https://raptr.dev/download"
	download "$base/SHA256SUMS" "$tmp/SHA256SUMS" ||
		die "couldn't download the release's SHA256SUMS, so the download can't be checked"

	step "Checking its SHA-256"
	expected="$(awk -v f="$asset" '{ name = $2; sub(/^\*/, "", name) } name == f { print $1; exit }' "$tmp/SHA256SUMS")"
	[ -n "$expected" ] || die "SHA256SUMS has no entry for $asset"
	actual="$(sha256 "$tmp/$asset")"
	[ "$actual" = "$expected" ] || die "checksum mismatch for $asset (expected $expected, got $actual). Nothing was installed."

	tar -xzf "$tmp/$asset" -C "$tmp"
	[ -f "$tmp/raptr" ] || die "the archive has no raptr binary"
	chmod 755 "$tmp/raptr"
	# Run it once before installing: a build this system can't run stops here.
	if ! new_version="$("$tmp/raptr" --version 2>&1)"; then
		die "the downloaded raptr doesn't run on this system, so nothing was installed. It said: $new_version"
	fi

	if [ -n "$user" ]; then
		setup_user "$user"
		[ "$service" != auto ] || service=yes
		[ -n "$dir" ] || dir="$as_home/.local/bin"
	fi

	if [ -z "$dir" ]; then
		if [ "$(id -u)" -eq 0 ]; then
			dir=/usr/local/bin
		else
			dir="$HOME/.local/bin"
		fi
	fi

	step "Installing raptr to $dir"
	if [ -n "$as" ]; then
		run_as mkdir -p "$dir" 2>/dev/null || mkdir -p "$dir"
	else
		mkdir -p "$dir"
	fi
	# Copy then rename, so a running raptr is never left half-written.
	cp "$tmp/raptr" "$dir/.raptr.new"
	chmod 755 "$dir/.raptr.new"
	# The user owns its copy, so `raptr update` can replace it.
	[ -z "$as" ] || chown "$as" "$dir/.raptr.new"
	mv -f "$dir/.raptr.new" "$dir/raptr"
	bin="$dir/raptr"

	# The default sets the service up only where it can work, and says why when it can't.
	if [ "$service" = auto ]; then
		if [ "$(id -u)" -eq 0 ]; then
			service=no
			skipped="you ran this as root, and Raptr runs your game servers as a normal user"
		elif app="$(desktop_app)"; then
			service=no
			skipped="the Raptr app is installed here ($app). The app runs the engine itself while it's open, and a service would keep it from opening. To run servers with no window instead, quit the app and run this again with --service"
		elif [ "$os" = linux ] && ! has systemctl; then
			service=no
			skipped="this machine has no systemd"
		elif [ "$os" = linux ] && ! systemctl --user show-environment >/dev/null 2>&1; then
			service=no
			skipped="there's no systemd user session here. Sign in as this user over SSH (ssh $(id -un)@this-machine) or with machinectl shell $(id -un)@ (not su), then run this again"
		else
			service=yes
		fi
	fi

	if [ "$service" = yes ]; then
		write_service "$bin"
	elif has systemctl && systemctl --user is-active --quiet raptr.service 2>/dev/null; then
		say "    The raptr service is still running the old version. To switch, run:"
		say "      systemctl --user restart raptr"
	elif [ -f "$HOME/Library/LaunchAgents/$LAUNCHD_LABEL.plist" ]; then
		say "    The raptr service may still be running the old version. To switch, run:"
		say "      launchctl kickstart -k gui/$(id -u)/$LAUNCHD_LABEL"
	fi

	say ""
	say "Raptr is installed: $new_version"
	if [ -n "$as" ]; then
		say ""
		say "raptr serve is running as a service for $as. Use Raptr as $as from now on:"
		say "  ssh $as@this-machine         (or: machinectl shell $as@)"
		say "  systemctl --user status raptr    # is it up?"
		say "  journalctl --user -u raptr -f    # its log"
		say "In the Raptr app, add the machine as $as@<its address>."
		say ""
		say "Docs: https://raptr.dev/docs/headless/"
		return
	fi
	case ":${PATH:-}:" in
	*":$dir:"*) ;;
	*)
		say ""
		say "$dir isn't on your PATH. Add it, for example:"
		say "  echo 'export PATH=\"$dir:\$PATH\"' >> ~/.profile && . ~/.profile"
		;;
	esac
	say ""
	if [ "$service" = yes ] && [ "$os" = macos ]; then
		say "raptr serve is set up as a service. Next:"
		say "  launchctl print gui/$(id -u)/$LAUNCHD_LABEL    # is it up?"
		say "  tail -f ~/Library/Logs/raptr.log               # its log"
	elif [ "$service" = yes ]; then
		say "raptr serve is running as a service. Next:"
		say "  systemctl --user status raptr    # is it up?"
		say "  journalctl --user -u raptr -f    # its log"
	else
		if [ -n "${skipped:-}" ]; then
			say "Not set up as a service: $skipped."
			if [ "$(id -u)" -eq 0 ] && [ "$os" = linux ]; then
				say ""
				say "To have it start with the machine, run the installer again with a user for Raptr:"
				say "  curl -fsSL https://raptr.dev/install.sh | sh -s -- --user raptr"
				say "It makes the user raptr, lets the SSH keys that sign in as root sign in as"
				say "raptr, and runs Raptr there. Then use it as raptr: ssh raptr@this-machine"
			elif [ "$(id -u)" -eq 0 ]; then
				say "To have it start with the machine, sign in as your own user and run the"
				say "installer again, without sudo."
			fi
			say ""
		fi
		if [ -n "${app:-}" ]; then
			say "Open the Raptr app to run your servers. While it's open, these work too:"
		else
			say "Next, start the engine (in tmux or screen):"
			say "  raptr serve"
			say "Then, in another terminal:"
		fi
	fi
	[ "$service" != yes ] || say "Then:"
	say "  raptr create smp --egg minecraft/paper --accept-eula"
	say "  raptr start smp"
	say "  raptr console smp --follow"
	say ""
	say "Docs: https://raptr.dev/docs/headless/"
}

# Everything runs from main, so a download cut short never runs half a script.
main "$@"
