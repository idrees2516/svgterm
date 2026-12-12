//! Procedural session templates.
//!
//! Every template is pure deterministic code driven by a seed: no AI, no
//! network, no recorded data. Chunks are emitted with realistic typing
//! jitter and command-output cadence so the rendered animation feels like a
//! real session.

use crate::rng::Rng;
use crate::{Prompt, Template};
use svgterm_core::{CastEvent, Result, Session};

pub(crate) fn build(p: &Prompt) -> Result<Session> {
    let mut b = ScriptBuilder::new(p.seed, p.width, p.height);
    match p.template {
        Template::RustBuild => rust_build(&mut b),
        Template::GitGraph => git_graph(&mut b),
        Template::HttpServer => http_server(&mut b),
        Template::SysMon => sysmon(&mut b),
        Template::Matrix => matrix(&mut b),
    }
    let mut s = Session::new(p.width, p.height);
    s.events = b.finish();
    Ok(s)
}

struct ScriptBuilder {
    t: f64,
    out: Vec<CastEvent>,
    rng: Rng,
    w: usize,
    h: usize,
}

impl ScriptBuilder {
    fn new(seed: u64, w: usize, h: usize) -> ScriptBuilder {
        ScriptBuilder {
            t: 0.0,
            out: Vec::new(),
            rng: Rng::new(seed),
            w: w.clamp(20, 500),
            h: h.clamp(6, 500),
        }
    }

    fn push(&mut self, s: impl Into<String>) {
        self.out.push(CastEvent::output(self.t, s.into()));
    }

    fn sleep(&mut self, secs: f64) {
        self.t += secs;
    }

    fn jitter(&mut self, lo: f64, hi: f64) -> f64 {
        self.rng.range_f64(lo, hi)
    }

    /// Sleep for a jittered duration in `[lo, hi)` seconds.
    fn pause(&mut self, lo: f64, hi: f64) {
        let d = self.rng.range_f64(lo, hi);
        self.t += d;
    }

    /// Type a string character by character with human-ish jitter.
    fn type_str(&mut self, s: &str) {
        for c in s.chars() {
            let cs = c.to_string();
            self.push(cs);
            self.pause(0.02, 0.10);
        }
    }

    /// A line of command output: appears at once.
    fn out_line(&mut self, s: &str) {
        let l = format!("{s}\r\n");
        self.push(l);
        self.pause(0.02, 0.10);
    }

    fn enter(&mut self) {
        self.push("\r\n");
        self.pause(0.05, 0.15);
    }

    fn prompt(&mut self) {
        self.push("\u{1b}[1;32m$\u{1b}[0m ");
        self.pause(0.15, 0.35);
    }

    fn finish(self) -> Vec<CastEvent> {
        self.out
    }
}

fn rust_build(b: &mut ScriptBuilder) {
    b.prompt();
    b.type_str("cargo build --release");
    b.enter();
    b.sleep(0.3);

    let crates = [
        "svgterm-core",
        "svgterm-player",
        "svgterm-generator",
        "svgterm-vectorizer",
        "svgterm-connectors",
        "svgterm-cli",
    ];
    let n = 4 + b.rng.below(3) as usize;
    let mut idx: Vec<usize> = (0..crates.len()).collect();
    for i in (1..idx.len()).rev() {
        let j = b.rng.below(i as u32 + 1) as usize;
        idx.swap(i, j);
    }
    let mut total = 0.0f64;
    for &i in &idx[..n] {
        let c = crates[i];
        b.out_line(&format!("   Compiling {c} v0.1.0 (/home/dev/svgterm)"));
        let d = b.jitter(0.15, 0.85);
        total += d;
        b.sleep(d);
    }

    if b.rng.chance(60) {
        b.sleep(0.2);
        let line = 40 + b.rng.below(30) as usize;
        let col = 9 + b.rng.below(10) as usize;
        b.out_line("\u{1b}[33mwarning\u{1b}[0m[\u{1b}[33munused_variables\u{1b}[0m]: unused variable: `ctx`");
        b.out_line(&format!(
            "  --> crates/svgterm-player/src/emit.rs:{line}:{col}"
        ));
        b.out_line("   |");
        b.out_line(&format!("{line} |     let ctx = build_context(&opts);"));
        b.out_line("   |         \u{1b}[33m^^\u{1b}[0m help: if this is intentional, prefix it with an underscore: `_ctx`");
        b.out_line("   |");
        b.out_line("   = note: `#[warn(unused_variables)]` on by default");
        b.out_line("");
        b.out_line("\u{1b}[33mwarning\u{1b}[0m: `svgterm-player` (lib) generated 1 warning");
        b.sleep(0.3);
    }

    b.sleep(0.4);
    b.out_line(&format!(
        "\u{1b}[32m    Finished\u{1b}[0m `release` [optimized] target(s) in {total:.2}s"
    ));
    b.sleep(0.5);
    b.prompt();
    b.sleep(1.2);
}

fn git_graph(b: &mut ScriptBuilder) {
    b.prompt();
    b.type_str("git log --oneline --graph --decorate -n 8");
    b.enter();
    b.sleep(0.35);

    let lines: &[(&str, &str, &str, &str)] = &[
        // (graph, sha, refs, message)
        (
            "* ",
            "a3f9c21",
            " \u{1b}[32m(HEAD -> main)\u{1b}[0m",
            "feat(player): diff-based SMIL runs, -62% svg size",
        ),
        (
            "* ",
            "9d4e8b7",
            "",
            "feat(connectors): ttyrec LE/BE autodetect",
        ),
        (
            "*   ",
            "7c2f1a4",
            " \u{1b}[32m(tag: v0.1.0)\u{1b}[0m",
            "merge: fusion optimizations",
        ),
        ("|\\ ", "", "", ""),
        (
            "| * ",
            "1b8d9f0",
            "",
            "feat(core): merge-window collapses full redraws",
        ),
        ("|/ ", "", "", ""),
        ("* ", "f04a221", "", "test(core): VT parser suite, 38 cases"),
        ("* ", "c9910de", "", "chore: scaffold workspace + CI"),
    ];
    for (g, sha, refs, msg) in lines {
        let mut l = format!("\u{1b}[36m{g}\u{1b}[0m");
        if !sha.is_empty() {
            l += &format!("\u{1b}[33m{sha}\u{1b}[0m{refs} {msg}");
        }
        b.out_line(&l);
    }
    b.sleep(0.3);
    b.prompt();
    b.type_str("git status -sb");
    b.enter();
    b.sleep(0.25);
    b.out_line("\u{1b}[32m## main...origin/main [ahead 1]\u{1b}[0m");
    b.out_line(" M docs/BENCHMARKS.md");
    b.sleep(0.4);
    b.prompt();
    b.sleep(1.0);
}

fn http_server(b: &mut ScriptBuilder) {
    b.prompt();
    b.type_str("python3 -m http.server 8000");
    b.enter();
    b.sleep(0.45);
    b.out_line("Serving HTTP on 0.0.0.0 port 8000 (http://0.0.0.0:8000/) ...");

    let paths = [
        "/",
        "/index.html",
        "/static/app.js",
        "/static/style.css",
        "/favicon.ico",
        "/api/health",
        "/logo.svg",
        "/robots.txt",
    ];
    let n = 12 + b.rng.below(7);
    for i in 0..n {
        let p = *b.rng.pick(&paths);
        let code = match b.rng.below(10) {
            0..=6 => "200",
            7 | 8 => "304",
            _ => "404",
        };
        let size = if code == "200" {
            format!("{}", 200 + b.rng.below(4000))
        } else {
            "-".to_string()
        };
        b.out_line(&format!(
            "127.0.0.1 - - [12/Dec/2026 10:{:02}:{:02}] \"GET {p} HTTP/1.1\" {code} {size}",
            24 + (i / 60),
            (17 + i * 7) % 60
        ));
        let d = b.jitter(0.15, 0.55);
        b.sleep(d);
    }
    b.sleep(0.4);
    b.push("\u{1b}[31mKeyboardInterrupt\u{1b}[0m\r\n");
    b.sleep(0.3);
    b.prompt();
    b.sleep(1.0);
}

fn sysmon(b: &mut ScriptBuilder) {
    b.prompt();
    b.type_str("./svgterm-sysmon --refresh 200ms");
    b.enter();
    b.sleep(0.35);

    let mut cpu = 30.0 + b.rng.range_f64(0.0, 40.0);
    let mut mem = 40.0 + b.rng.range_f64(0.0, 20.0);
    let frames = 24;
    for f in 0..frames {
        cpu = (cpu + b.rng.range_f64(-6.0, 6.0)).clamp(3.0, 99.0);
        mem = (mem + b.rng.range_f64(-2.0, 2.0)).clamp(10.0, 95.0);
        // Real full-screen apps write the clear and the repaint as separate
        // chunks; emit them as separate events to exercise the merge window.
        b.push("\u{1b}[H\u{1b}[J");
        b.sleep(0.03);
        let mut s = String::new();
        s.push_str(&format!(
            "\u{1b}[1m svgterm-sysmon\u{1b}[0m  \u{1b}[2mrefresh 200ms  frame {}/{}\u{1b}[0m\r\n\r\n",
            f + 1,
            frames
        ));
        s.push_str(&bar_line("cpu", cpu as usize, "\u{1b}[32m"));
        s.push_str(&bar_line("mem", mem as usize, "\u{1b}[36m"));
        let net = 0.4 + b.rng.range_f64(0.0, 2.2);
        s.push_str(&format!(
            "net  down {net:.1} MB/s   up {:.0} KB/s\r\n",
            net * 180.0
        ));
        let l1 = 0.8 + b.rng.range_f64(0.0, 1.4);
        s.push_str(&format!(
            "\r\nprocs {}   load {l1:.2} {:.2} {:.2}\r\n",
            180 + b.rng.below(60),
            l1 * 0.8,
            l1 * 0.6
        ));
        b.push(s);
        b.sleep(0.2);
    }
    b.push("\r\n\u{1b}[2m^C\u{1b}[0m\r\n");
    b.sleep(0.3);
    b.prompt();
    b.sleep(1.0);
}

fn bar_line(label: &str, pct: usize, color: &str) -> String {
    let width = 26;
    let filled = pct * width / 100;
    format!(
        "{label} [{color}{}{}\u{1b}[0m] {pct:3}%\r\n",
        "|".repeat(filled),
        " ".repeat(width - filled)
    )
}

fn matrix(b: &mut ScriptBuilder) {
    b.push("\u{1b}[2J\u{1b}[H\u{1b}[?25l");
    let chars: Vec<char> = "01abcdefghijklmnopqrstuvwxyz$#%&*+-".chars().collect();
    let frames = 120;
    for _ in 0..frames {
        let mut s = String::new();
        for _ in 0..14 {
            let col = 2 + b.rng.below(b.w as u32 - 4);
            let row = 1 + b.rng.below(b.h as u32 - 2);
            let bright = b.rng.chance(20);
            let c = *b.rng.pick(&chars);
            s.push_str(&format!(
                "\u{1b}[{};{}H\u{1b}[{}m{c}",
                row + 1,
                col + 1,
                if bright { "1;92" } else { "32" }
            ));
        }
        b.push(s);
        b.sleep(1.0 / 30.0);
    }
    b.push("\u{1b}[?25h\u{1b}[0m");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prompt(t: Template, seed: u64) -> Prompt {
        Prompt {
            template: t,
            seed,
            width: 80,
            height: 24,
        }
    }

    #[test]
    fn all_templates_build_valid_sessions() {
        for t in Template::ALL {
            let p = prompt(*t, 42);
            let s = build(&p).unwrap();
            assert!(!s.events.is_empty(), "{t:?} produced no events");
            assert!(
                s.events.iter().all(|e| e.time >= 0.0),
                "{t:?} has negative times"
            );
            assert!(
                s.events.windows(2).all(|w| w[0].time <= w[1].time),
                "{t:?} times not monotonic"
            );
        }
    }

    #[test]
    fn rust_build_mentions_cargo() {
        let s = build(&prompt(Template::RustBuild, 7)).unwrap();
        let all = s.events.iter().map(|e| e.data.as_str()).collect::<String>();
        assert!(all.contains("cargo build --release"));
        assert!(all.contains("Finished"));
    }

    #[test]
    fn sysmon_uses_full_redraws() {
        let s = build(&prompt(Template::SysMon, 3)).unwrap();
        let all = s.events.iter().map(|e| e.data.as_str()).collect::<String>();
        assert!(all.contains("\u{1b}[H\u{1b}[J"));
        assert!(all.contains("svgterm-sysmon"));
    }

    #[test]
    fn seeds_change_output() {
        let a = build(&prompt(Template::GitGraph, 1)).unwrap();
        let b = build(&prompt(Template::GitGraph, 2)).unwrap();
        let sa = svgterm_core::cast::to_cast_string(&a);
        let sb = svgterm_core::cast::to_cast_string(&b);
        assert_ne!(sa, sb);
    }
}
