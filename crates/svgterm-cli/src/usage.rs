//! CLI help texts.

pub fn global() {
    println!(
        "svgterm {} - animated terminal sessions as self-contained SVG (CPU-only)

USAGE:
    svgterm <COMMAND> [OPTIONS]

COMMANDS:
    render <input>      Render a recording (.cast, .ttyrec, .log/.txt) as animated SVG
    gen [template]      Generate a synthetic session and render it (or emit .cast)
    vectorize <input>   Turn plain text / ANSI output into static or animated SVG
    validate <file>     Check an SVG file against the svgterm dialect (OPT-F7)
    golden verify [DIR] Verify golden/manifest.tsv checksums (Phase 0 gate)
    bench [--report]    Memory-bandwidth microbenchmark (Phase 0 gate)
    info                Honest capability report
    themes              List built-in color themes
    help [command]      Detailed help for a command

OPTIONS:
    --version           Print version
    --help              Print this help

Run 'svgterm help <command>' for command-specific options.",
        env!("CARGO_PKG_VERSION")
    );
}

pub fn topic(command: &str) {
    match command {
        "render" => render(),
        "gen" => gen(),
        "vectorize" => vectorize(),
        "validate" => println!(
            "svgterm validate - check an SVG against the svgterm dialect

USAGE:
    svgterm validate FILE

The dialect (svgterm-grammar, OPT-F7) is the single source of truth for
what svgterm accepts and emits: allowed elements/attributes, hard caps
(20,000 elements, depth 32, path data 8 KiB), no <script>, no external
references. Player output should validate: try
`svgterm render examples/demo.cast -o x.svg && svgterm validate x.svg`."
        ),
        "golden" => println!(
            "svgterm golden - verify golden data checksums (Phase 0 gate)

USAGE:
    svgterm golden verify [DIR]   (default DIR: golden)

Re-hashes every file in manifest.tsv (SHA-256, dependency-free) and
reports OK/bad/missing. Exit code 0 only when everything verifies."
        ),
        "bench" => println!(
            "svgterm bench - memory bandwidth microbenchmark (Phase 0 gate)

USAGE:
    svgterm bench [--report]

Measures read/write/copy bandwidth at 64 KiB..256 MiB (best of 5).
--report appends a JSON line for the budget arithmetic in oracle/budget.py."
        ),
        "info" | "themes" => println!("No extra options; just run 'svgterm {command}'."),
        other => {
            eprintln!("no help topic for '{other}'");
            global();
        }
    }
}

fn common() -> &'static str {
    "COMMON RENDER OPTIONS:
    -o, --out <FILE>     Output path (default: <input-stem>.svg)
    --stdout             Write SVG to stdout instead of a file
    --theme <NAME>       Color theme (see 'svgterm themes'; default dracula)
    --window             Draw terminal window chrome (title bar + traffic lights)
    --title <TEXT>       SVG title (default: session OSC title)
    --font-size <PX>     Font size (default 14)
    --padding <PX>       Canvas padding (default 12)
    --tail <SECS>        Idle hold after the last event (default 2)
    --no-cursor          Hide the cursor block
    --no-blink           Steady cursor (no blink animation)
    --merge-window <S>   Full-redraw merge window in seconds (default 0.12)
    --from/--to <SECS>   Render only a slice of the timeline"
}

fn render() {
    println!(
        "svgterm render - render a terminal recording as animated SVG

USAGE:
    svgterm render <input.(cast|ttyrec|log|txt|typescript)> [options]
    cat x.cast | svgterm render - --stdout

FORMATS:
    .cast               asciinema v2 (and tolerant v1)
    .ttyrec             ttyrec (endianness autodetected; no geometry metadata)
    .log/.txt/.typescript  raw typescript; a sibling .timing file is used when present
    Use --format cast|ttyrec|typescript to override detection.

EXTRA OPTIONS:
    --static            Render a single frame (the final screen) with no animation
    --width/--height <N>  Grid size for formats without metadata (default 80x24)
    --format <FMT>      Force input format

{}",
        common()
    );
}

fn gen() {
    println!(
        "svgterm gen - generate a synthetic terminal session

USAGE:
    svgterm gen [template] [options]

TEMPLATES:
    rust-build    cargo build with typing, compiles and a warning
    git-graph     git log --graph with colors and git status
    http-server   python http.server access log scrolling
    sysmon        full-screen system monitor redraws (stress merge window)
    matrix        matrix-style character rain (stress element count)

OPTIONS:
    --seed <N>          RNG seed (default: time-based; printed so you can reproduce)
    --engine <NAME>     procedural (default). 'ai' exists as a design stub only.
    --format svg|cast   Output format (default svg; cast writes an asciinema v2 file)
    --width/--height <N>  Grid size (default 80x24)

{}",
        common()
    );
}

fn vectorize() {
    println!(
        "svgterm vectorize - instantly turn text into SVG (no AI)

USAGE:
    svgterm vectorize <input.(txt|log)|-> [options]
    echo '$ hello' | svgterm vectorize - --typing per-char --stdout

The input may contain ANSI escape sequences; they are replayed through the
same VT engine used for recordings, so colors and cursor movement work.

OPTIONS:
    --typing instant    Static snapshot of the final screen (default)
    --typing per-line   One line appears per interval (--line-ms, default 150)
    --typing per-char   Typing effect (--cps characters per second, default 40)
    --width/--height <N>  Grid size (default: auto-sized from the content)

{}",
        common()
    );
}
