//! CLI integration tests: run the real binary end to end.

use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_svgterm"))
}

fn demo_cast() -> String {
    format!("{}/../../examples/demo.cast", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn renders_demo_cast() {
    let out = bin()
        .args(["render", &demo_cast(), "--stdout"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let svg = String::from_utf8(out.stdout).unwrap();
    assert!(svg.starts_with("<svg"));
    assert!(svg.ends_with("</svg>"));
    assert!(svg.contains("svgterm render demo.cast"));
    assert!(svg.contains("<animate"));
}

#[test]
fn render_writes_file() {
    let tmp = std::env::temp_dir().join("svgterm_cli_demo.svg");
    let out = bin()
        .args(["render", &demo_cast(), "-o"])
        .arg(tmp.to_str().unwrap())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let svg = std::fs::read_to_string(&tmp).unwrap();
    assert!(svg.starts_with("<svg"));
    std::fs::remove_file(&tmp).ok();
}

#[test]
fn gen_rust_build_svg() {
    let out = bin()
        .args(["gen", "--template", "rust-build", "--seed", "7", "--stdout"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let svg = String::from_utf8(out.stdout).unwrap();
    assert!(svg.contains("cargo build --release"));
    assert!(svg.contains("Finished"));
}

#[test]
fn gen_cast_output() {
    let out = bin()
        .args([
            "gen", "sysmon", "--seed", "3", "--format", "cast", "--stdout",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    let cast = String::from_utf8(out.stdout).unwrap();
    assert!(cast.starts_with("{\"version\": 2"));
    assert!(cast.contains("["));
    assert!(cast.contains("svgterm-sysmon"));
}

#[test]
fn gen_is_reproducible() {
    let a = bin()
        .args([
            "gen",
            "git-graph",
            "--seed",
            "11",
            "--format",
            "cast",
            "--stdout",
        ])
        .output()
        .unwrap();
    let b = bin()
        .args([
            "gen",
            "git-graph",
            "--seed",
            "11",
            "--format",
            "cast",
            "--stdout",
        ])
        .output()
        .unwrap();
    assert_eq!(a.stdout, b.stdout);
}

#[test]
fn gen_ai_engine_is_honest() {
    let out = bin()
        .args(["gen", "--engine", "ai", "--stdout"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("not compiled"), "err: {err}");
}

#[test]
fn vectorize_stdin_per_char() {
    use std::io::Write;
    let mut child = bin()
        .args(["vectorize", "-", "--typing", "per-char", "--stdout"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"$ svgterm vectorize --typing per-char\nhello world")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let svg = String::from_utf8(out.stdout).unwrap();
    assert!(svg.contains("hello world"));
    assert!(svg.contains("<animate"));
}

#[test]
fn vectorize_ansi_static() {
    let dir = std::env::temp_dir().join("svgterm_cli");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("ansi.txt");
    std::fs::write(
        &p,
        "\u{1b}[32mgreen\u{1b}[0m and \u{1b}[1;31mbold red\u{1b}[0m\n",
    )
    .unwrap();
    let out = bin()
        .args(["vectorize"])
        .arg(p.to_str().unwrap())
        .arg("--stdout")
        .output()
        .unwrap();
    assert!(out.status.success());
    let svg = String::from_utf8(out.stdout).unwrap();
    assert!(svg.contains("#50fa7b")); // dracula green
    assert!(!svg.contains("<animate")); // instant mode is static
    std::fs::remove_file(&p).ok();
}

#[test]
fn info_reports_capabilities() {
    let out = bin().arg("info").output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("procedural"));
    assert!(text.contains("ttyrec"));
    assert!(text.contains("not compiled")); // ai engine honesty
}

#[test]
fn themes_lists_builtin() {
    let out = bin().arg("themes").output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    for t in [
        "dracula",
        "gruvbox-dark",
        "nord",
        "solarized-dark",
        "classic",
        "paper",
    ] {
        assert!(text.contains(t), "missing theme {t}");
    }
}

#[test]
fn unknown_command_fails() {
    let out = bin().arg("frobnicate").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn unknown_theme_fails_with_list() {
    let out = bin()
        .args([
            "render",
            &demo_cast(),
            "--theme",
            "neon-dreamcore",
            "--stdout",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("dracula"));
}

#[test]
fn version_prints() {
    let out = bin().arg("--version").output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains(env!("CARGO_PKG_VERSION")));
    assert!(text.contains("cpu-only"));
}

#[test]
fn player_output_passes_dialect_validator() {
    // Fusion guarantee end to end: our own SVG must satisfy the
    // svgterm dialect (svgterm-grammar, OPT-F7).
    for template in ["rust-build", "git-graph", "sysmon"] {
        let out = bin()
            .args(["gen", template, "--seed", "7", "--stdout"])
            .output()
            .unwrap();
        assert!(out.status.success(), "gen {template} failed");
        let svg = String::from_utf8(out.stdout).unwrap();
        let verdict = bin()
            .args(["validate", "-"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .and_then(|mut c| {
                use std::io::Write;
                c.stdin.as_mut().unwrap().write_all(svg.as_bytes())?;
                c.wait_with_output()
            })
            .unwrap();
        let text = String::from_utf8(verdict.stdout.clone()).unwrap();
        assert!(
            verdict.status.success() && text.contains("OK"),
            "{template}: validator said: {text}"
        );
    }
}

#[test]
fn validator_rejects_scripts() {
    let dir = std::env::temp_dir().join("svgterm_cli");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("bad.svg");
    std::fs::write(
        &p,
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>",
    )
    .unwrap();
    let out = bin()
        .args(["validate"])
        .arg(p.to_str().unwrap())
        .output()
        .unwrap();
    assert!(!out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("REJECT"), "text: {text}");
    std::fs::remove_file(&p).ok();
}

#[test]
fn golden_verify_runs() {
    let out = bin()
        .args(["golden", "verify"])
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("89 OK"), "text: {text}");
    assert!(out.status.success());
}
