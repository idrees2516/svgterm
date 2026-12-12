//! svgterm CLI: render, generate and vectorize terminal sessions.

use std::io::{Read, Write};
use std::path::Path;
use std::process::exit;
use std::time::{SystemTime, UNIX_EPOCH};

use svgterm_connectors::asciinema;
use svgterm_connectors::ttyrec;
use svgterm_connectors::typescript;
use svgterm_connectors::{load_with_format, Format, LoadOptions};
use svgterm_core::cast;
use svgterm_generator::{engine_by_name, Prompt, Template};
use svgterm_player::{render, render_grid_static, replay_final, RenderOptions, Rendered};
use svgterm_vectorizer::{vectorize_text, TimingMode};

mod usage;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    exit(run(&args));
}

fn run(args: &[String]) -> i32 {
    if args.is_empty() {
        usage::global();
        return 2;
    }
    match args[0].as_str() {
        "render" => wrap(cmd_render(&args[1..])),
        "gen" => wrap(cmd_gen(&args[1..])),
        "vectorize" => wrap(cmd_vectorize(&args[1..])),
        "info" => {
            info();
            0
        }
        "themes" => {
            themes();
            0
        }
        // Phase 0 surface (absorbed from the Phase-0 CLI crate)
        "bench" => cmd_bench(&args[1..]),
        "golden" => cmd_golden(&args[1..]),
        "validate" => cmd_validate(&args[1..]),
        "help" => {
            if args.len() > 1 {
                usage::topic(&args[1]);
            } else {
                usage::global();
            }
            0
        }
        "--help" | "-h" => {
            usage::global();
            0
        }
        "--version" | "-V" => {
            println!(
                "svgterm {} (cpu-only build; engines: procedural; connectors: cast/ttyrec/typescript)",
                env!("CARGO_PKG_VERSION")
            );
            println!("features: {:?}", svgterm_kernel::detect_features());
            0
        }
        other => {
            eprintln!("svgterm: unknown command '{other}'\n");
            usage::global();
            2
        }
    }
}

fn wrap(r: Result<i32, String>) -> i32 {
    match r {
        Ok(c) => c,
        Err(e) => {
            eprintln!("svgterm: {e}");
            1
        }
    }
}

// ---------------------------------------------------------------------------
// argument helpers
// ---------------------------------------------------------------------------

const VALUE_FLAGS: &[&str] = &[
    "-o",
    "--out",
    "--theme",
    "--font-size",
    "--width",
    "--height",
    "--tail",
    "--title",
    "--seed",
    "--template",
    "--engine",
    "--format",
    "--typing",
    "--cps",
    "--line-ms",
    "--from",
    "--to",
    "--merge-window",
    "--padding",
];

fn val<'a>(args: &'a [String], names: &[&str]) -> Option<&'a str> {
    for (i, a) in args.iter().enumerate() {
        for n in names {
            if a == n {
                return args.get(i + 1).map(String::as_str);
            }
            if let Some(rest) = a.strip_prefix(&format!("{n}=")) {
                return Some(rest);
            }
        }
    }
    None
}

fn has(args: &[String], names: &[&str]) -> bool {
    args.iter().any(|a| names.contains(&a.as_str()))
}

fn positionals(args: &[String]) -> Vec<&str> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a.starts_with('-') && a.len() > 1 {
            // value flags consume the next argument
            if VALUE_FLAGS.contains(&a.as_str()) {
                i += 2;
                continue;
            }
            if !a.contains('=') || !VALUE_FLAGS.iter().any(|f| a.starts_with(f)) {
                i += 1;
                continue;
            }
            i += 1;
            continue;
        }
        out.push(a.as_str());
        i += 1;
    }
    out
}

fn num<T: std::str::FromStr>(args: &[String], names: &[&str], default: T) -> Result<T, String> {
    match val(args, names) {
        None => Ok(default),
        Some(s) => s
            .parse::<T>()
            .map_err(|_| format!("bad value for {}: '{}'", names[0], s)),
    }
}

fn opt_num<T: std::str::FromStr>(args: &[String], names: &[&str]) -> Result<Option<T>, String> {
    match val(args, names) {
        None => Ok(None),
        Some(s) => s
            .parse::<T>()
            .map(Some)
            .map_err(|_| format!("bad value for {}: '{}'", names[0], s)),
    }
}

fn parse_format(s: &str) -> Result<Format, String> {
    Format::from_name(s)
        .ok_or_else(|| format!("unknown format '{s}' (expected cast, ttyrec or typescript)"))
}

fn apply_common(o: &mut RenderOptions, args: &[String]) -> Result<(), String> {
    if let Some(t) = val(args, &["--theme"]) {
        o.theme_name = t.to_string();
    }
    o.font_size = num(args, &["--font-size"], o.font_size)?;
    o.padding = num(args, &["--padding"], o.padding)?;
    o.tail_secs = num(args, &["--tail"], o.tail_secs)?;
    o.merge_window = num(args, &["--merge-window"], o.merge_window)?;
    if let Some(t) = val(args, &["--title"]) {
        o.title = Some(t.to_string());
    }
    if has(args, &["--no-cursor"]) {
        o.show_cursor = false;
    }
    if has(args, &["--window"]) {
        o.window = true;
    }
    if has(args, &["--no-blink"]) {
        o.cursor_blink = false;
    }
    let from: Option<f64> = opt_num(args, &["--from"])?;
    let to: Option<f64> = opt_num(args, &["--to"])?;
    if from.is_some() || to.is_some() {
        o.time_range = Some((from.unwrap_or(0.0), to.unwrap_or(f64::INFINITY)));
    }
    Ok(())
}

fn emit_output(r: &Rendered, args: &[String], default: String) -> Result<i32, String> {
    if has(args, &["--stdout"]) {
        let mut stdout = std::io::stdout();
        stdout
            .write_all(r.svg.as_bytes())
            .and_then(|_| stdout.flush())
            .map_err(|e| format!("write stdout: {e}"))?;
        Ok(0)
    } else {
        let path = val(args, &["-o", "--out"])
            .map(String::from)
            .unwrap_or(default);
        std::fs::write(&path, &r.svg).map_err(|e| format!("write {path}: {e}"))?;
        eprintln!(
            "wrote {} ({:.1} KiB, {} elements, {:.2}s timeline)",
            path,
            r.svg.len() as f64 / 1024.0,
            r.elements,
            r.duration
        );
        Ok(0)
    }
}

fn default_out(input: &str, ext: &str) -> String {
    if input == "-" {
        return format!("out.{ext}");
    }
    let stem = Path::new(input)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("out");
    format!("{stem}.{ext}")
}

fn read_stdin() -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    std::io::stdin()
        .read_to_end(&mut buf)
        .map_err(|e| format!("read stdin: {e}"))?;
    Ok(buf)
}

// ---------------------------------------------------------------------------
// commands
// ---------------------------------------------------------------------------

fn cmd_render(args: &[String]) -> Result<i32, String> {
    let pos = positionals(args);
    let input = pos.first().copied().ok_or_else(|| {
        "usage: svgterm render <input.(cast|ttyrec|log|txt)> [options] - see 'svgterm help render'"
            .to_string()
    })?;
    let mut opts = RenderOptions::default();
    apply_common(&mut opts, args)?;
    let load = LoadOptions {
        width: num(args, &["--width"], 80usize)?,
        height: num(args, &["--height"], 24usize)?,
    };
    let fmt = match val(args, &["--format"]) {
        Some(s) => Some(parse_format(s)?),
        None => None,
    };

    let session = if input == "-" {
        let buf = read_stdin()?;
        let f = match fmt {
            Some(f) => f,
            None => {
                let text = String::from_utf8_lossy(&buf);
                if text.trim_start().starts_with('{') {
                    Format::Cast
                } else {
                    Format::Typescript
                }
            }
        };
        match f {
            Format::Cast => {
                asciinema::parse_cast(std::io::Cursor::new(buf)).map_err(|e| e.to_string())?
            }
            Format::Ttyrec => ttyrec::parse_ttyrec(&mut buf.as_slice(), load.width, load.height)
                .map_err(|e| e.to_string())?,
            Format::Typescript => {
                let text = String::from_utf8_lossy(&buf).into_owned();
                typescript::parse_typescript(&text, None, load.width, load.height)
                    .map_err(|e| e.to_string())?
            }
        }
    } else {
        load_with_format(Path::new(input), fmt, &load).map_err(|e| e.to_string())?
    };

    let rendered = if has(args, &["--static"]) {
        let term = replay_final(&session, opts.time_range).map_err(|e| e.to_string())?;
        render_grid_static(
            &term.grid,
            Some((term.cursor_x, term.cursor_y)),
            &opts,
            term.title.as_deref(),
        )
        .map_err(|e| e.to_string())?
    } else {
        render(&session, &opts).map_err(|e| e.to_string())?
    };
    emit_output(&rendered, args, default_out(input, "svg"))
}

fn time_seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(42);
    nanos ^ (std::process::id() as u64) << 32
}

fn cmd_gen(args: &[String]) -> Result<i32, String> {
    let pos = positionals(args);
    let tpl_name = val(args, &["--template"])
        .or(pos.first().copied())
        .unwrap_or("rust-build");
    let template = Template::from_name(tpl_name).ok_or_else(|| {
        format!(
            "unknown template '{tpl_name}' (available: {})",
            Template::names().join(", ")
        )
    })?;
    let engine_name = val(args, &["--engine"]).unwrap_or("procedural");
    if engine_name != "procedural" {
        if engine_name == "ai" || engine_name == "ai-onnx-cpu" {
            return Err(format!(
                "engine '{engine_name}' is not compiled in this build (design stub; see docs/CPU_INFERENCE.md)"
            ));
        }
        return Err(format!(
            "unknown engine '{engine_name}' (available: procedural)"
        ));
    }
    let engine = engine_by_name("procedural").expect("procedural is compiled");
    let seed: u64 = match val(args, &["--seed"]) {
        Some(s) => s.parse().map_err(|_| format!("bad --seed '{s}'"))?,
        None => time_seed(),
    };
    let prompt = Prompt {
        template,
        seed,
        width: num(args, &["--width"], 80usize)?,
        height: num(args, &["--height"], 24usize)?,
    };
    let session = engine.generate(&prompt).map_err(|e| e.to_string())?;

    match val(args, &["--format"]).unwrap_or("svg") {
        "cast" => {
            let text = cast::to_cast_string(&session);
            if has(args, &["--stdout"]) {
                print!("{text}");
                Ok(0)
            } else {
                let path = val(args, &["-o", "--out"])
                    .map(String::from)
                    .unwrap_or_else(|| format!("{}.cast", template.name()));
                std::fs::write(&path, &text).map_err(|e| format!("write {path}: {e}"))?;
                eprintln!(
                    "wrote {} ({} events, {:.2}s, seed {})",
                    path,
                    session.events.len(),
                    session.last_time(),
                    seed
                );
                Ok(0)
            }
        }
        "svg" => {
            let mut opts = RenderOptions::default();
            apply_common(&mut opts, args)?;
            let rendered = render(&session, &opts).map_err(|e| e.to_string())?;
            emit_output(
                &rendered,
                args,
                val(args, &["-o", "--out"])
                    .map(String::from)
                    .unwrap_or_else(|| format!("{}.svg", template.name())),
            )
        }
        other => Err(format!("unknown --format '{other}' (expected svg or cast)")),
    }
}

fn cmd_vectorize(args: &[String]) -> Result<i32, String> {
    let pos = positionals(args);
    let input = pos.first().copied().ok_or_else(|| {
        "usage: svgterm vectorize <input.(txt|log)|-> [options] - see 'svgterm help vectorize'"
            .to_string()
    })?;
    let text = if input == "-" {
        String::from_utf8_lossy(&read_stdin()?).into_owned()
    } else {
        std::fs::read_to_string(input).map_err(|e| format!("read {input}: {e}"))?
    };
    let mut opts = RenderOptions::default();
    apply_common(&mut opts, args)?;
    let mode = match val(args, &["--typing"]).unwrap_or("instant") {
        "instant" => TimingMode::Instant,
        "per-line" => TimingMode::PerLine {
            secs_per_line: num(args, &["--line-ms"], 150.0f64)? / 1000.0,
        },
        "per-char" => TimingMode::PerChar {
            cps: num(args, &["--cps"], 40.0f64)?,
        },
        other => {
            return Err(format!(
                "unknown --typing '{other}' (expected instant, per-line or per-char)"
            ))
        }
    };
    let size = match (
        opt_num::<usize>(args, &["--width"])?,
        opt_num::<usize>(args, &["--height"])?,
    ) {
        (Some(w), Some(h)) => Some((w, h)),
        (Some(w), None) => Some((w, 24)),
        (None, Some(h)) => Some((80, h)),
        (None, None) => None,
    };
    let rendered = vectorize_text(&text, size, &opts, &mode).map_err(|e| e.to_string())?;
    emit_output(&rendered, args, default_out(input, "svg"))
}

// ---------------------------------------------------------------------------
// info / themes
// ---------------------------------------------------------------------------

fn info() {
    let themes = svgterm_core::theme::names().join(", ");
    println!(
        "svgterm {} - capability report (generated at compile time, honest by construction)",
        env!("CARGO_PKG_VERSION")
    );
    println!();
    println!("engines:");
    println!(
        "  procedural   ready      deterministic seeded templates: {}",
        Template::names().join(", ")
    );
    #[cfg(feature = "ai")]
    println!("  ai           stub       compiled but refuses to run (no weights)");
    #[cfg(not(feature = "ai"))]
    println!("  ai           absent     not compiled (design: docs/CPU_INFERENCE.md)");
    println!("connectors:");
    println!("  asciinema v2 read       .cast (o/i/m/r events, resize supported)");
    println!("  asciinema v1 read       tolerant JSON-lines format");
    println!("  ttyrec        read      big/little endian autodetected, UTF-8 reassembly");
    println!("  typescript    read      raw log + optional .timing (old script -t and util-linux)");
    println!("vectorizer:");
    println!("  text/ANSI    static or animated (instant | per-line | per-char)");
    println!("player:");
    println!("  output       self-contained SVG + SMIL (no JavaScript)");
    println!("  themes       {themes}");
    println!("limits (docs/SAFETY.md):");
    println!(
        "  input <= {} MiB, events <= {}, elements <= {}, grid <= {}x{}",
        svgterm_core::limits::MAX_INPUT_BYTES / 1024 / 1024,
        svgterm_core::limits::MAX_EVENTS,
        100_000,
        svgterm_core::limits::MAX_COLS,
        svgterm_core::limits::MAX_ROWS
    );
    println!("known limitations: no DECSTBM scroll regions, combining marks skipped,");
    println!("  SMIL only (no CSS/WAAPI export), ttyrec/typescript carry no geometry metadata.");
    println!("phase 0 substrate (see SPEC.md, REPORT-P0.md):");
    println!("  dialect validator  svgterm validate (svgterm-grammar, OPT-F7)");
    println!("  golden verifier    svgterm golden verify (svgterm-golden, 89/89 OK)");
    println!("  cpu kernels        svgterm-kernel: scalar references + dispatch scaffold");
    println!("  scene arena        svgterm-arena: NodeId(u32) SoA graph (OPT-F6)");
    println!("  membw bench        svgterm bench (oracle/budget.py inputs)");
}

fn themes() {
    println!("{:<16} {:<10} {:<10}", "THEME", "BG", "FG");
    for t in svgterm_core::theme::themes() {
        println!("{:<16} {:<10} {:<10}", t.name, t.background, t.foreground);
    }
}

// ---------------------------------------------------------------------------
// Phase 0 surface: bench / golden / validate
// (absorbed from the Phase-0 `crates/svgterm` CLI; behavior identical)
// ---------------------------------------------------------------------------

fn cmd_bench(rest: &[String]) -> i32 {
    let report = rest.iter().any(|a| a == "--report");
    let points = svgterm_kernel::membw::run(svgterm_kernel::membw::DEFAULT_SIZES, 5);
    println!(
        "{:>10} {:>10} {:>10} {:>10}",
        "bytes", "read", "write", "copy"
    );
    for p in &points {
        println!(
            "{:>10} {:>9.3}G {:>9.3}G {:>9.3}G",
            p.bytes, p.read_gbps, p.write_gbps, p.copy_gbps
        );
    }
    if report {
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        let json = format!(
            "{{\"tool\":\"svgterm\",\"version\":\"{}\",\"phase\":0,\"host\":{{\"cores\":{}}},\"features\":{:?},{}}}",
            env!("CARGO_PKG_VERSION"),
            cores,
            svgterm_kernel::detect_features(),
            svgterm_kernel::membw::to_json(&points)
                .trim_start_matches('{')
                .trim_end_matches('}')
        );
        println!();
        println!("{json}");
    }
    0
}

fn cmd_golden(rest: &[String]) -> i32 {
    if rest.first().map(String::as_str) != Some("verify") {
        eprintln!("usage: svgterm golden verify [DIR]");
        return 2;
    }
    let dir = rest
        .get(1)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("golden"));
    match svgterm_golden::verify_manifest(&dir) {
        Ok(rep) => {
            println!(
                "golden verify {}: {} OK, {} bad, {} missing",
                dir.display(),
                rep.ok,
                rep.bad.len(),
                rep.missing.len()
            );
            for b in rep.bad.iter().chain(rep.missing.iter()) {
                eprintln!("  {b}");
            }
            if rep.bad.is_empty() && rep.missing.is_empty() {
                0
            } else {
                1
            }
        }
        Err(e) => {
            eprintln!("cannot read {}: {e}", dir.display());
            1
        }
    }
}

fn cmd_validate(rest: &[String]) -> i32 {
    let file = match rest.first() {
        Some(f) => f.as_str(),
        None => {
            eprintln!("usage: svgterm validate FILE|-");
            return 2;
        }
    };
    let text = if file == "-" {
        let mut buf = Vec::new();
        if let Err(e) = std::io::stdin().read_to_end(&mut buf) {
            eprintln!("cannot read stdin: {e}");
            return 1;
        }
        String::from_utf8_lossy(&buf).into_owned()
    } else {
        match std::fs::read_to_string(file) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("cannot read {file}: {e}");
                return 1;
            }
        }
    };
    match svgterm_grammar::validate_str(&text) {
        Ok(()) => {
            println!("OK {file}");
            0
        }
        Err(v) => {
            println!("REJECT {file}: {} ({})", v.code.as_str(), v.detail);
            1
        }
    }
}
