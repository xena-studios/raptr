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
# on Linux, a launchd agent on macOS (--no-service skips this). As root, or without
# systemd, it installs the command and says how to finish instead. It changes
# nothing else. Source: https://github.com/xena-studios/raptr
#
# Options:
#   --no-service       just install the command; don't set up the service
#   --service          require the service (fail rather than skip it)
#   --dir <path>       install raptr into <path> instead
#   --version <v>      install release v<v> (e.g. 1.0.0) instead of the latest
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
  --dir <path>     install raptr into <path> (default: ~/.local/bin, or
                   /usr/local/bin as root)
  --version <v>    install release v<v> (e.g. 1.0.0) instead of the latest
  -h, --help       show this help

Docs: https://raptr.dev/docs/headless/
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
	x86_64 | amd64) echo x64 ;;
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

write_launchd() {
	bin="$1"
	[ "$(id -u)" -ne 0 ] || die "the service runs as you: run the installer as the user who should own the servers, without sudo"
	plist="$HOME/Library/LaunchAgents/$LAUNCHD_LABEL.plist"
	logs="$HOME/Library/Logs"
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
	<key>StandardOutPath</key>
	<string>$(xml_escape "$logs/raptr.log")</string>
	<key>StandardErrorPath</key>
	<string>$(xml_escape "$logs/raptr.log")</string>
</dict>
</plist>
EOF
	step "Starting the service"
	uid="$(id -u)"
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

write_service() {
	bin="$1"
	if [ "$(uname -s)" = Darwin ]; then
		write_launchd "$bin"
		return
	fi
	[ "$(uname -s)" = Linux ] || die "the service needs Linux (systemd) or macOS (launchd)"
	[ "$(id -u)" -ne 0 ] || die "the service runs as you: run the installer as the user who should own the servers, without sudo"
	has systemctl || die "the service needs systemd (systemctl not found); use --no-service"

	unit_dir="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
	unit="$unit_dir/raptr.service"
	step "Writing $unit"
	mkdir -p "$unit_dir"
	cat >"$unit" <<EOF
[Unit]
Description=Raptr (raptr serve)
After=network-online.target

[Service]
ExecStart=$(systemd_quote "$bin") serve
Restart=on-failure

[Install]
WantedBy=default.target
EOF
	step "Starting the service"
	systemctl --user daemon-reload
	systemctl --user enable raptr.service
	# Restart, not just start: on a re-run the new binary takes over.
	systemctl --user restart raptr.service
	if has loginctl && loginctl enable-linger "$(id -un)" 2>/dev/null; then
		say "    Lingering is on, so raptr keeps running after you log out."
	else
		say "    To keep raptr running after you log out, run:"
		say "      sudo loginctl enable-linger $(id -un)"
	fi
}

main() {
	# auto: set up the service when this machine can (default); yes: required; no: skip.
	service=auto
	dir="${RAPTR_INSTALL_DIR:-}"
	version="${RAPTR_VERSION:-}"

	while [ $# -gt 0 ]; do
		case "$1" in
		--service) service=yes ;;
		--no-service) service=no ;;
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

	if [ -z "$dir" ]; then
		if [ "$(id -u)" -eq 0 ]; then
			dir=/usr/local/bin
		else
			dir="$HOME/.local/bin"
		fi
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

	step "Installing raptr to $dir"
	mkdir -p "$dir"
	# Copy then rename, so a running raptr is never left half-written.
	cp "$tmp/raptr" "$dir/.raptr.new"
	chmod 755 "$dir/.raptr.new"
	mv -f "$dir/.raptr.new" "$dir/raptr"
	bin="$dir/raptr"

	# The default sets the service up only where it can work, and says why when it can't.
	if [ "$service" = auto ]; then
		if [ "$(id -u)" -eq 0 ]; then
			service=no
			skipped="you ran this as root. Raptr runs your game servers as a normal user, not root"
		elif [ "$os" = linux ] && ! has systemctl; then
			service=no
			skipped="this machine has no systemd"
		elif [ "$os" = linux ] && ! systemctl --user show-environment >/dev/null 2>&1; then
			service=no
			skipped="there's no systemd user session here (log in over SSH as this user, not with su)"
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
	say "Raptr is installed: $("$bin" --version 2>/dev/null || echo "$bin")"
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
			if [ "$(id -u)" -eq 0 ]; then
				say "To have it start with the machine, make a user for it and install as that user:"
				say "  adduser raptr && su - raptr    # or log in as your own user over SSH"
				say "  curl -fsSL https://raptr.dev/install.sh | sh"
				say ""
			fi
		fi
		say "Next, start the engine (in tmux or screen):"
		say "  raptr serve"
	fi
	say "Then, in another terminal:"
	say "  raptr create smp --egg minecraft/paper --accept-eula"
	say "  raptr start smp"
	say "  raptr console smp --follow"
	say ""
	say "Docs: https://raptr.dev/docs/headless/"
}

# Everything runs from main, so a download cut short never runs half a script.
main "$@"
