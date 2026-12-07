//! The editors and terminals Raptr knows: where each lives per OS and how it takes a
//! path.

use super::{Flavor, Line};

#[derive(Debug)]
pub(super) struct Def {
    pub id: &'static str,
    pub name: &'static str,
    /// Commands looked for on PATH and in the usual bin folders (any OS).
    pub cli: &'static [&'static str],
    /// macOS app bundles (without `.app`) in /Applications and friends.
    pub mac_apps: &'static [&'static str],
    /// A command inside the bundle that takes paths like `cli` does.
    pub mac_bundle_cli: Option<&'static str>,
    /// Windows: (environment variable, path below it).
    pub win: &'static [(&'static str, &'static str)],
    /// Linux: a flatpak app id (exported to `…/flatpak/exports/bin/<id>`).
    pub flatpak: Option<&'static str>,
    pub line: Line,
    /// A terminal editor: runs inside the chosen terminal.
    pub in_terminal: bool,
    /// Opens folders only (T3 Code): not offered for files, never picked automatically.
    pub folder_only: bool,
    /// Words before the path for `cli` (`t3 app <dir>`).
    pub prefix: &'static [&'static str],
    pub term: Option<Flavor>,
}

const DEF: Def = Def {
    id: "",
    name: "",
    cli: &[],
    mac_apps: &[],
    mac_bundle_cli: None,
    win: &[],
    flatpak: None,
    line: Line::None,
    in_terminal: false,
    folder_only: false,
    prefix: &[],
    term: None,
};

pub(super) const LOCAL: &str = "LOCALAPPDATA";
pub(super) const PROGRAMS: &str = "ProgramFiles";

/// In the order "automatic" picks them: GUI editors first.
pub(super) static EDITORS: &[Def] = &[
    Def {
        id: "zed",
        name: "Zed",
        cli: &["zed", "zeditor"],
        mac_apps: &["Zed", "Zed Preview"],
        mac_bundle_cli: Some("Contents/MacOS/cli"),
        win: &[
            (LOCAL, "Programs/Zed/bin/zed.exe"),
            (LOCAL, "Programs/Zed/Zed.exe"),
        ],
        flatpak: Some("dev.zed.Zed"),
        line: Line::Colon,
        ..DEF
    },
    Def {
        id: "vscode",
        name: "VS Code",
        cli: &["code"],
        mac_apps: &["Visual Studio Code"],
        mac_bundle_cli: Some("Contents/Resources/app/bin/code"),
        win: &[
            (LOCAL, "Programs/Microsoft VS Code/bin/code.cmd"),
            (PROGRAMS, "Microsoft VS Code/bin/code.cmd"),
        ],
        flatpak: Some("com.visualstudio.code"),
        line: Line::Goto,
        ..DEF
    },
    Def {
        id: "cursor",
        name: "Cursor",
        cli: &["cursor"],
        mac_apps: &["Cursor"],
        mac_bundle_cli: Some("Contents/Resources/app/bin/cursor"),
        win: &[(LOCAL, "Programs/cursor/resources/app/bin/cursor.cmd")],
        line: Line::Goto,
        ..DEF
    },
    Def {
        id: "windsurf",
        name: "Windsurf",
        cli: &["windsurf"],
        mac_apps: &["Windsurf"],
        mac_bundle_cli: Some("Contents/Resources/app/bin/windsurf"),
        win: &[(LOCAL, "Programs/Windsurf/bin/windsurf.cmd")],
        line: Line::Goto,
        ..DEF
    },
    Def {
        id: "vscodium",
        name: "VSCodium",
        cli: &["codium"],
        mac_apps: &["VSCodium"],
        mac_bundle_cli: Some("Contents/Resources/app/bin/codium"),
        win: &[
            (LOCAL, "Programs/VSCodium/bin/codium.cmd"),
            (PROGRAMS, "VSCodium/bin/codium.cmd"),
        ],
        flatpak: Some("com.vscodium.codium"),
        line: Line::Goto,
        ..DEF
    },
    Def {
        id: "sublime",
        name: "Sublime Text",
        cli: &["subl"],
        mac_apps: &["Sublime Text"],
        mac_bundle_cli: Some("Contents/SharedSupport/bin/subl"),
        win: &[(PROGRAMS, "Sublime Text/subl.exe")],
        flatpak: Some("com.sublimetext.three"),
        line: Line::Colon,
        ..DEF
    },
    Def {
        id: "idea",
        name: "IntelliJ IDEA",
        cli: &["idea", "idea64"],
        mac_apps: &[
            "IntelliJ IDEA",
            "IntelliJ IDEA CE",
            "IntelliJ IDEA Ultimate",
        ],
        mac_bundle_cli: Some("Contents/MacOS/idea"),
        line: Line::Idea,
        ..DEF
    },
    Def {
        id: "nova",
        name: "Nova",
        mac_apps: &["Nova"],
        ..DEF
    },
    Def {
        id: "notepad-plus-plus",
        name: "Notepad++",
        win: &[(PROGRAMS, "Notepad++/notepad++.exe")],
        ..DEF
    },
    Def {
        id: "t3code",
        name: "T3 Code",
        // `t3 app <dir>` opens a folder as a project in the desktop app. Without the
        // command, the app is only launched: it takes no folder documented otherwise.
        cli: &["t3"],
        mac_apps: &["T3 Code", "T3 Code (Beta)"],
        folder_only: true,
        prefix: &["app"],
        ..DEF
    },
    Def {
        id: "nvim",
        name: "Neovim",
        cli: &["nvim"],
        line: Line::Plus,
        in_terminal: true,
        ..DEF
    },
    Def {
        id: "helix",
        name: "Helix",
        cli: &["hx", "helix"],
        line: Line::Colon,
        in_terminal: true,
        ..DEF
    },
    Def {
        id: "vim",
        name: "Vim",
        cli: &["vim"],
        line: Line::Plus,
        in_terminal: true,
        ..DEF
    },
    Def {
        id: "nano",
        name: "nano",
        cli: &["nano"],
        line: Line::Plus,
        in_terminal: true,
        ..DEF
    },
];

/// In the order "automatic" picks them: the person's chosen default on Linux, then
/// terminals someone installed on purpose, then the ones every system has.
pub(super) static TERMINALS: &[Def] = &[
    Def {
        id: "x-terminal-emulator",
        name: "Default terminal",
        cli: &["x-terminal-emulator"],
        term: Some(Flavor::XTerm),
        ..DEF
    },
    Def {
        id: "ghostty",
        name: "Ghostty",
        cli: &["ghostty"],
        mac_apps: &["Ghostty"],
        flatpak: Some("com.mitchellh.ghostty"),
        term: Some(Flavor::Ghostty),
        ..DEF
    },
    Def {
        id: "wezterm",
        name: "WezTerm",
        cli: &["wezterm"],
        mac_apps: &["WezTerm"],
        mac_bundle_cli: Some("Contents/MacOS/wezterm"),
        win: &[(PROGRAMS, "WezTerm/wezterm.exe")],
        flatpak: Some("org.wezfurlong.wezterm"),
        term: Some(Flavor::WezTerm),
        ..DEF
    },
    Def {
        id: "kitty",
        name: "kitty",
        cli: &["kitty"],
        mac_apps: &["kitty"],
        mac_bundle_cli: Some("Contents/MacOS/kitty"),
        term: Some(Flavor::Kitty),
        ..DEF
    },
    Def {
        id: "alacritty",
        name: "Alacritty",
        cli: &["alacritty"],
        mac_apps: &["Alacritty"],
        mac_bundle_cli: Some("Contents/MacOS/alacritty"),
        win: &[(PROGRAMS, "Alacritty/alacritty.exe")],
        term: Some(Flavor::Alacritty),
        ..DEF
    },
    Def {
        id: "iterm",
        name: "iTerm2",
        mac_apps: &["iTerm"],
        term: Some(Flavor::ITerm),
        ..DEF
    },
    Def {
        id: "warp",
        name: "Warp",
        mac_apps: &["Warp"],
        term: Some(Flavor::Warp),
        ..DEF
    },
    Def {
        id: "foot",
        name: "foot",
        cli: &["foot"],
        term: Some(Flavor::Foot),
        ..DEF
    },
    Def {
        id: "gnome-terminal",
        name: "GNOME Terminal",
        cli: &["gnome-terminal"],
        term: Some(Flavor::Gnome),
        ..DEF
    },
    Def {
        id: "konsole",
        name: "Konsole",
        cli: &["konsole"],
        term: Some(Flavor::Konsole),
        ..DEF
    },
    Def {
        id: "xfce4-terminal",
        name: "Xfce Terminal",
        cli: &["xfce4-terminal"],
        term: Some(Flavor::Xfce),
        ..DEF
    },
    Def {
        id: "terminal",
        name: "Terminal",
        mac_apps: &["Terminal"],
        term: Some(Flavor::MacTerminal),
        ..DEF
    },
    Def {
        id: "windows-terminal",
        name: "Windows Terminal",
        win: &[(LOCAL, "Microsoft/WindowsApps/wt.exe")],
        term: Some(Flavor::WindowsTerminal),
        ..DEF
    },
    Def {
        id: "pwsh",
        name: "PowerShell 7",
        win: &[(PROGRAMS, "PowerShell/7/pwsh.exe")],
        term: Some(Flavor::PowerShell),
        ..DEF
    },
    Def {
        id: "powershell",
        name: "Windows PowerShell",
        win: &[(
            "SystemRoot",
            "System32/WindowsPowerShell/v1.0/powershell.exe",
        )],
        term: Some(Flavor::PowerShell),
        ..DEF
    },
    Def {
        id: "cmd",
        name: "Command Prompt",
        win: &[("SystemRoot", "System32/cmd.exe")],
        term: Some(Flavor::Cmd),
        ..DEF
    },
];
