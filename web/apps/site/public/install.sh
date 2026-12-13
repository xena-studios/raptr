#!/bin/sh
# Raptr installer: https://raptr.dev/install.sh
#
#   curl -fsSL https://raptr.dev/install.sh | sh
#   curl -fsSL https://raptr.dev/install.sh | sh -s -- --service
#
# Installs the `raptr` command (the engine without a window, for `raptr serve`)
# from the latest GitHub release of xena-studios/raptr:
#   1. works out your OS (Linux or macOS) and processor (x64 or arm64),
#   2. downloads raptr-cli-<os>-<arch>.tar.gz and the release's SHA256SUMS,
#   3. checks the archive's SHA-256 and stops if it doesn't match,
#   4. installs `raptr` to ~/.local/bin (or /usr/local/bin when run as root).
# With --service it also sets up `raptr serve` to start with the machine: a
# systemd user service on Linux, a launchd agent on macOS.
# It changes nothing else. Source: https://github.com/xena-studios/raptr
#
# Options:
#   --service          also run `raptr serve` as a service (systemd or launchd)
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
  --service        also run `raptr serve` as a service (systemd on Linux,
                   launchd on macOS), so it starts with the machine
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
	[ "$(id -u)" -ne 0 ] || die "--service sets up a launchd agent for you: run the installer as the user who should own the servers, without sudo"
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
	[ "$(uname -s)" = Linux ] || die "--service supports Linux (systemd) and macOS (launchd)"
	[ "$(id -u)" -ne 0 ] || die "--service sets up a user service: run the installer as the user who should own the servers, without sudo"
	has systemctl || die "--service needs systemd (systemctl not found)"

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
	service=0
	dir="${RAPTR_INSTALL_DIR:-}"
	version="${RAPTR_VERSION:-}"

	while [ $# -gt 0 ]; do
		case "$1" in
		--service) service=1 ;;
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

	if [ "$service" -eq 1 ]; then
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
	if [ "$service" -eq 1 ] && [ "$os" = macos ]; then
		say "raptr serve is set up as a service. Next:"
		say "  launchctl print gui/$(id -u)/$LAUNCHD_LABEL    # is it up?"
		say "  tail -f ~/Library/Logs/raptr.log               # its log"
	elif [ "$service" -eq 1 ]; then
		say "raptr serve is running as a service. Next:"
		say "  systemctl --user status raptr    # is it up?"
		say "  journalctl --user -u raptr -f    # its log"
	else
		say "Next, start the engine (in tmux or screen, or re-run with --service):"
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
