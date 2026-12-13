use super::*;

fn def(table: &'static [Def], id: &str) -> &'static Def {
    table.iter().find(|d| d.id == id).unwrap()
}

fn program(table: &'static [Def], id: &str, path: &str) -> Found {
    let def = def(table, id);
    Found {
        id: def.id,
        name: def.name,
        launch: Launch::Program(PathBuf::from(path)),
        def,
    }
}

fn assistant(id: &str, path: &str) -> FoundAssistant {
    let def = ASSISTANTS.iter().find(|a| a.id == id).unwrap();
    FoundAssistant {
        id: def.id,
        name: def.name,
        path: PathBuf::from(path),
        def,
    }
}

#[test]
fn ask_ai_uses_the_preferred_assistant_else_the_first_installed() {
    let found = Detected {
        assistants: vec![
            assistant("codex", "/bin/codex"),
            assistant("gemini", "/bin/gemini"),
        ],
        ..Detected::default()
    };
    assert_eq!(found.assistant(None).unwrap().id, "codex");
    assert_eq!(found.assistant(Some("gemini")).unwrap().id, "gemini");
    // Not installed: automatic.
    assert_eq!(found.assistant(Some("claude")).unwrap().id, "codex");
    assert!(Detected::default().assistant(None).is_none());
}

#[test]
fn each_assistant_starts_with_the_prompt_as_its_first_message() {
    let p = "why did it crash?";
    assert_eq!(assistant("claude", "/c").with_prompt(p), ["/c", p]);
    assert_eq!(assistant("codex", "/x").with_prompt(p), ["/x", p]);
    // Gemini CLI would answer once and exit without -i.
    assert_eq!(assistant("gemini", "/g").with_prompt(p), ["/g", "-i", p]);
}

fn app(table: &'static [Def], id: &str, bundle: &str) -> Found {
    Found {
        launch: Launch::MacApp(PathBuf::from(bundle)),
        ..program(table, id, "")
    }
}

fn args(cmd: &Cmd) -> Vec<&str> {
    cmd.args.iter().map(String::as_str).collect()
}

const DIR: &str = "/srv/My Server";

fn run() -> Vec<String> {
    vec!["claude".to_string()]
}

#[test]
fn ids_are_unique() {
    let mut ids: Vec<&str> = known_editors()
        .chain(known_terminals())
        .map(|t| t.0)
        .collect();
    let count = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), count);
    assert!(EDITORS.iter().all(|d| d.term.is_none()));
    assert!(TERMINALS.iter().all(|d| d.term.is_some()));
}

#[test]
fn detection_finds_commands_bundles_and_install_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("bin");
    let apps = tmp.path().join("Applications");
    let local = tmp.path().join("local");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("code"), "").unwrap();
    std::fs::write(bin.join("nvim"), "").unwrap();
    std::fs::write(bin.join("claude"), "").unwrap();
    // Zed as a bundle with its CLI inside; Ghostty as a bundle without one.
    std::fs::create_dir_all(apps.join("Zed.app/Contents/MacOS")).unwrap();
    std::fs::write(apps.join("Zed.app/Contents/MacOS/cli"), "").unwrap();
    std::fs::create_dir_all(apps.join("Ghostty.app")).unwrap();
    std::fs::create_dir_all(apps.join("T3 Code (Beta).app")).unwrap();
    std::fs::create_dir_all(local.join("Microsoft/WindowsApps")).unwrap();
    std::fs::write(local.join("Microsoft/WindowsApps/wt.exe"), "").unwrap();
    let probe = Probe {
        dirs: vec![bin.clone()],
        mac_app_dirs: vec![apps.clone()],
        win_env: vec![(LOCAL, local.clone())],
        flatpak_dirs: vec![],
        suffixes: vec![""],
    };
    let found = probe.detect();
    let ids: Vec<&str> = found.editors.iter().map(|f| f.id).collect();
    assert_eq!(ids, ["zed", "vscode", "t3code", "nvim"]);
    assert_eq!(
        found.editors[0].launch,
        Launch::Program(apps.join("Zed.app/Contents/MacOS/cli"))
    );
    assert_eq!(found.editors[1].launch, Launch::Program(bin.join("code")));
    let terms: Vec<&str> = found.terminals.iter().map(|f| f.id).collect();
    assert_eq!(terms, ["ghostty", "windows-terminal"]);
    assert_eq!(
        found.terminals[0].launch,
        Launch::MacApp(apps.join("Ghostty.app"))
    );
    assert_eq!(
        found.assistant_path("claude"),
        Some(bin.join("claude").as_path())
    );
}

#[test]
fn automatic_picks_a_gui_editor_and_honours_the_preference() {
    let found = Detected {
        editors: vec![
            program(EDITORS, "t3code", "/t3"),
            program(EDITORS, "vim", "/usr/bin/vim"),
            program(EDITORS, "vscode", "/bin/code"),
        ],
        terminals: vec![program(TERMINALS, "kitty", "/bin/kitty")],
        assistants: Vec::new(),
    };
    assert_eq!(found.editor(None).unwrap().id, "vscode");
    assert_eq!(found.editor(Some("vim")).unwrap().id, "vim");
    // Uninstalled preference: automatic.
    assert_eq!(found.editor(Some("zed")).unwrap().id, "vscode");
    let order: Vec<&str> = found
        .editors_preferred_first(Some("vim"))
        .iter()
        .map(|f| f.id)
        .collect();
    assert_eq!(order, ["vim", "t3code", "vscode"]);
    // Only terminal editors: nothing automatic (the system opener is used).
    let only_vim = Detected {
        editors: vec![program(EDITORS, "vim", "/usr/bin/vim")],
        ..Default::default()
    };
    assert!(only_vim.editor(None).is_none());
}

#[test]
fn editors_take_paths_and_lines_their_own_way() {
    let file = Path::new("/srv/s/server.properties");
    let code = program(EDITORS, "vscode", "/bin/code");
    let cmd = editor_command(&code, file, Some(12), None).unwrap();
    assert_eq!(cmd.program, "/bin/code");
    assert_eq!(args(&cmd), ["-g", "/srv/s/server.properties:12"]);
    let zed = program(EDITORS, "zed", "/bin/zed");
    assert_eq!(
        args(&editor_command(&zed, file, Some(3), None).unwrap()),
        ["/srv/s/server.properties:3"]
    );
    let idea = program(EDITORS, "idea", "/bin/idea");
    assert_eq!(
        args(&editor_command(&idea, file, Some(3), None).unwrap()),
        ["--line", "3", "/srv/s/server.properties"]
    );
    assert_eq!(
        args(&editor_command(&zed, file, None, None).unwrap()),
        ["/srv/s/server.properties"]
    );
    let t3 = program(EDITORS, "t3code", "/bin/t3");
    assert_eq!(
        args(&editor_command(&t3, Path::new("/srv/s"), None, None).unwrap()),
        ["app", "/srv/s"]
    );
    let t3 = app(EDITORS, "t3code", "/Applications/T3 Code (Beta).app");
    assert_eq!(
        args(&editor_command(&t3, Path::new("/srv/s"), None, None).unwrap()),
        ["-a", "/Applications/T3 Code (Beta).app"]
    );
    let nova = app(EDITORS, "nova", "/Applications/Nova.app");
    let cmd = editor_command(&nova, file, Some(3), None).unwrap();
    assert_eq!(cmd.program, "open");
    assert_eq!(
        args(&cmd),
        ["-a", "/Applications/Nova.app", "/srv/s/server.properties"]
    );
}

#[test]
fn terminal_editors_run_in_the_terminal() {
    let file = Path::new("/srv/s/ops.json");
    let vim = program(EDITORS, "vim", "/usr/bin/vim");
    assert!(editor_command(&vim, file, None, None).is_none());
    let kitty = program(TERMINALS, "kitty", "/bin/kitty");
    let cmd = editor_command(&vim, file, Some(7), Some(&kitty)).unwrap();
    assert_eq!(cmd.program, "/bin/kitty");
    assert_eq!(
        args(&cmd),
        [
            "--directory",
            "/srv/s",
            "/usr/bin/vim",
            "+7",
            "/srv/s/ops.json"
        ]
    );
}

#[test]
fn each_terminal_gets_its_own_flags() {
    let dir = Path::new(DIR);
    let run = run();
    let cases: &[(&str, &[&str], &[&str])] = &[
        (
            "ghostty",
            &["--working-directory=/srv/My Server"],
            &["--working-directory=/srv/My Server", "-e", "claude"],
        ),
        (
            "wezterm",
            &["start", "--cwd", DIR],
            &["start", "--cwd", DIR, "--", "claude"],
        ),
        (
            "kitty",
            &["--directory", DIR],
            &["--directory", DIR, "claude"],
        ),
        (
            "alacritty",
            &["--working-directory", DIR],
            &["--working-directory", DIR, "-e", "claude"],
        ),
        (
            "gnome-terminal",
            &["--working-directory=/srv/My Server"],
            &["--working-directory=/srv/My Server", "--", "claude"],
        ),
        (
            "konsole",
            &["--workdir", DIR],
            &["--workdir", DIR, "-e", "claude"],
        ),
        (
            "xfce4-terminal",
            &["--working-directory=/srv/My Server"],
            &["--working-directory=/srv/My Server", "-x", "claude"],
        ),
        (
            "foot",
            &["--working-directory=/srv/My Server"],
            &["--working-directory=/srv/My Server", "claude"],
        ),
        ("x-terminal-emulator", &[], &["-e", "claude"]),
        ("windows-terminal", &["-d", DIR], &["-d", DIR, "claude"]),
        ("cmd", &[], &["/K", "claude"]),
    ];
    for (id, plain, running) in cases {
        let t = program(TERMINALS, id, "/bin/t");
        let cmd = terminal_command(&t, dir, None).unwrap();
        assert_eq!(args(&cmd), *plain, "{id}");
        assert_eq!(cmd.program, "/bin/t");
        assert_eq!(cmd.cwd.as_deref(), Some(dir), "{id}");
        let cmd = terminal_command(&t, dir, Some(&run)).unwrap();
        assert_eq!(args(&cmd), *running, "{id}");
    }
}

#[test]
fn shells_and_mac_terminals() {
    let dir = Path::new(DIR);
    let ps = program(TERMINALS, "powershell", "powershell.exe");
    let cmd = terminal_command(&ps, dir, Some(&["C:\\it's\\claude.exe".into()])).unwrap();
    assert_eq!(
        args(&cmd),
        ["-NoExit", "-Command", "& 'C:\\it''s\\claude.exe'"]
    );
    assert!(cmd.new_console);

    let wt = program(TERMINALS, "windows-terminal", "wt.exe");
    let cmd = terminal_command(&wt, dir, Some(&["echo".into(), "a;b".into()])).unwrap();
    assert_eq!(args(&cmd), ["-d", DIR, "echo", "a\\;b"]);
    // A `;` in the folder can't start another wt command either.
    let odd = Path::new("/srv/a;new-tab cmd");
    let cmd = terminal_command(&wt, odd, None).unwrap();
    assert_eq!(args(&cmd)[1], "/srv/a\\;new-tab cmd");

    let terminal = app(
        TERMINALS,
        "terminal",
        "/System/Applications/Utilities/Terminal.app",
    );
    let cmd = terminal_command(&terminal, dir, None).unwrap();
    assert_eq!(cmd.program, "open");
    assert_eq!(
        args(&cmd),
        ["-a", "/System/Applications/Utilities/Terminal.app", DIR]
    );
    // Running a command: AppleScript gets the shell line as an argument, quoted.
    let cmd = terminal_command(&terminal, dir, Some(&run())).unwrap();
    assert_eq!(cmd.program, "osascript");
    assert_eq!(cmd.args.last().unwrap(), "cd '/srv/My Server' && claude");
    assert!(
        !cmd.args
            .iter()
            .any(|a| a.contains("My Server") && a.contains("tell"))
    );

    let warp = app(TERMINALS, "warp", "/Applications/Warp.app");
    assert!(terminal_command(&warp, dir, None).is_some());
    assert!(terminal_command(&warp, dir, Some(&run())).is_none());

    let ghostty = app(TERMINALS, "ghostty", "/Applications/Ghostty.app");
    let cmd = terminal_command(&ghostty, dir, Some(&run())).unwrap();
    assert_eq!(cmd.program, "open");
    assert_eq!(
        args(&cmd),
        [
            "-na",
            "/Applications/Ghostty.app",
            "--args",
            "--working-directory=/srv/My Server",
            "-e",
            "claude"
        ]
    );
}

#[test]
fn shell_quoting() {
    assert_eq!(sh_quote("plain/path-1.2"), "plain/path-1.2");
    assert_eq!(sh_quote("two words"), "'two words'");
    assert_eq!(sh_quote("it's"), r"'it'\''s'");
    assert_eq!(sh_quote("$(rm -rf ~)"), "'$(rm -rf ~)'");
    assert_eq!(sh_quote(""), "''");
}

/// What `-EncodedCommand` runs: the base64 decoded, as UTF-16LE.
fn decode_ps(args: &[String]) -> String {
    let b64 = args.last().unwrap();
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bits = 0u32;
    let mut count = 0;
    let mut bytes = Vec::new();
    for c in b64.bytes().filter(|&c| c != b'=') {
        let v = alphabet.iter().position(|&a| a == c).unwrap() as u32;
        bits = (bits << 6) | v;
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
        }
    }
    let units: Vec<u16> = bytes
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16(&units).unwrap()
}

const HOSTILE: &str =
    "it's \u{2018}a\u{2019} \u{201A}b\u{201B} \"q\" & calc | x % ^ ; $(y)\nnext line";

#[test]
fn powershell_quoting_covers_curly_quotes() {
    assert_eq!(ps_quote("it's"), "'it''s'");
    assert_eq!(
        ps_quote("\u{2018}x\u{2019}\u{201A}\u{201B}"),
        "'\u{2018}\u{2018}x\u{2019}\u{2019}\u{201A}\u{201A}\u{201B}\u{201B}'"
    );
    // Every quote inside comes doubled, so none can end the literal.
    let quoted = ps_quote(HOSTILE);
    let inner = &quoted[1..quoted.len() - 1];
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        if matches!(c, '\'' | '\u{2018}'..='\u{201B}') {
            assert_eq!(chars.next(), Some(c), "{quoted}");
        }
    }
    assert_eq!(powershell_encoded("a")[3], "YQA=");
    assert_eq!(decode_ps(&powershell_encoded(HOSTILE)), HOSTILE);
}

#[test]
fn windows_prompts_go_through_a_file_never_a_command_line() {
    let tmp = tempfile::tempdir().unwrap();
    let file = write_prompt_file(tmp.path(), HOSTILE).unwrap();
    let saved = std::fs::read_to_string(&file).unwrap();
    assert_eq!(
        saved,
        "it's \u{2018}a\u{2019} \u{201A}b\u{201B} 'q' & calc | x % ^ ; $(y) / next line"
    );
    let claude = assistant("claude", r"C:\Program Files\it's\claude.cmd");
    let run = reading_prompt(&claude, &file);
    assert_eq!(
        run[..3],
        ["powershell.exe", "-NoProfile", "-EncodedCommand"]
    );
    assert!(run.iter().all(|w| cmd_safe(w)), "{run:?}");
    let script = decode_ps(&run);
    assert!(
        script.contains("& 'C:\\Program Files\\it''s\\claude.cmd' $p"),
        "{script}"
    );
    assert!(script.contains("Remove-Item -LiteralPath $f"), "{script}");
    let gemini = reading_prompt(&assistant("gemini", r"C:\npm\gemini.cmd"), &file);
    assert!(
        decode_ps(&gemini).contains("& 'C:\\npm\\gemini.cmd' '-i' $p"),
        "{}",
        decode_ps(&gemini)
    );
    assert!(!script.contains("calc"));

    // Each Windows terminal gets only those safe words.
    let dir = Path::new(r"C:\srv\My Server");
    for id in ["cmd", "powershell", "windows-terminal"] {
        let t = program(TERMINALS, id, "t.exe");
        let cmd = terminal_command(&t, dir, Some(&run)).unwrap();
        assert!(
            cmd.args
                .iter()
                .all(|a| !a.contains("calc") && !a.contains('"')),
            "{id}: {:?}",
            cmd.args
        );
    }
}

#[test]
fn cmd_runs_words_it_would_misread_through_powershell() {
    let dir = Path::new(r"C:\srv");
    let cmd_exe = program(TERMINALS, "cmd", "cmd.exe");
    let run = vec![
        r"C:\Program Files\Vim\vim.exe".to_string(),
        r"C:\srv\a&calc.txt".to_string(),
    ];
    let cmd = terminal_command(&cmd_exe, dir, Some(&run)).unwrap();
    assert_eq!(
        args(&cmd)[..4],
        ["/K", "powershell.exe", "-NoProfile", "-EncodedCommand"]
    );
    assert!(cmd.args.iter().all(|w| cmd_safe(w)), "{:?}", cmd.args);
    assert_eq!(
        decode_ps(&cmd.args),
        r"& 'C:\Program Files\Vim\vim.exe' 'C:\srv\a&calc.txt'"
    );
}

#[test]
fn the_editor_fallback_never_runs_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("run.bat");
    std::fs::write(&script, "echo hi").unwrap();
    let cmd = editor_fallback_command(&script);
    if cfg!(windows) {
        assert_eq!(cmd.program, "notepad.exe");
    } else if cfg!(target_os = "macos") {
        assert_eq!(args(&cmd)[0], "-t");
    }
    // A folder still opens in the file manager.
    assert_eq!(
        editor_fallback_command(dir.path()).program,
        system_open_command(dir.path()).program
    );
}
