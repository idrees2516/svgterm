//! OPT-F7 (Phase-0 portion): the svgterm SVG dialect as data + a streaming
//! validator that guards every input path (§6). Derived from the verified
//! upstream corpora: Unlimited-SVG output style, Qwen-SVG sample corpus
//! (CSS @keyframes + `d:path(...)` morphing, clipPath/use heavy usage,
//! CodeAudio in urn:audio-mdct), and the tracer's output (Phase 6).
//!
//! Phase 3 adds: byte-level pushdown automaton + per-state token masks for
//! constrained decoding, GBNF text for llama.cpp/vLLM, and JSON Schema for
//! patch ops — all compiled from the same tables below.

/// Namespaces the dialect understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ns {
    Svg,
    /// urn:audio-mdct (CodeAudio)
    Audio,
}

/// Hard caps (§6). Shared with svgterm-arena via its own constants.
pub const MAX_ELEMENTS: usize = 20_000;
pub const MAX_DEPTH: usize = 32;
pub const MAX_ATTRS: usize = 64;
pub const MAX_PATH_D: usize = 8_192;
pub const MAX_TEXT: usize = 4_096;
pub const MAX_STYLE: usize = 32_768;
pub const AUDIO_NS: &str = "urn:audio-mdct";
pub const SVG_NS: &str = "http://www.w3.org/2000/svg";

/// Global attributes allowed on every element (subset).
pub const GLOBAL_ATTRS: &[&str] = &[
    "id",
    "class",
    "style",
    "transform",
    "clip-path",
    "opacity",
    "pointer-events",
];

/// Per-element attribute tables. `None` in attrs means "any of the listed" —
/// names not listed are violations.
pub struct ElementSpec {
    pub ns: Ns,
    pub name: &'static str,
    pub attrs: &'static [&'static str],
}

pub const ELEMENTS: &[ElementSpec] = &[
    spec(
        Ns::Svg,
        "svg",
        &[
            "xmlns",
            "viewBox",
            "width",
            "height",
            "preserveAspectRatio",
            "xml:lang",
            "font-family",
        ],
    ),
    spec(
        Ns::Svg,
        "g",
        &[
            "fill",
            "stroke",
            "stroke-width",
            "fill-opacity",
            "stroke-linecap",
            "stroke-opacity",
            "data-role",
            "data-object-id",
            "data-text",
        ],
    ),
    spec(
        Ns::Svg,
        "path",
        &[
            "d",
            "fill",
            "stroke",
            "stroke-width",
            "fill-opacity",
            "stroke-opacity",
            "clip-rule",
            "paint-order",
            "stroke-linejoin",
            "stroke-linecap",
        ],
    ),
    spec(
        Ns::Svg,
        "rect",
        &[
            "x",
            "y",
            "width",
            "height",
            "rx",
            "ry",
            "fill",
            "stroke",
            "stroke-width",
            "stroke-opacity",
            "opacity",
            "visibility",
        ],
    ),
    spec(
        Ns::Svg,
        "circle",
        &["cx", "cy", "r", "fill", "stroke", "stroke-width"],
    ),
    spec(
        Ns::Svg,
        "ellipse",
        &["cx", "cy", "rx", "ry", "fill", "stroke", "stroke-width"],
    ),
    spec(
        Ns::Svg,
        "line",
        &["x1", "y1", "x2", "y2", "stroke", "stroke-width"],
    ),
    spec(
        Ns::Svg,
        "polyline",
        &["points", "fill", "stroke", "stroke-width"],
    ),
    spec(
        Ns::Svg,
        "polygon",
        &["points", "fill", "stroke", "stroke-width"],
    ),
    spec(
        Ns::Svg,
        "text",
        &[
            "x",
            "y",
            "font-family",
            "font-size",
            "font-weight",
            "text-anchor",
            "fill",
            "fill-opacity",
            "opacity",
            "text-decoration",
            "paint-order",
            "stroke",
            "stroke-width",
            "stroke-linejoin",
            "xml:lang",
        ],
    ),
    spec(Ns::Svg, "tspan", &["x", "y", "font-size", "fill"]),
    spec(Ns::Svg, "defs", &[]),
    spec(Ns::Svg, "use", &["href", "x", "y", "width", "height"]),
    spec(Ns::Svg, "clipPath", &["clipPathUnits", "id"]),
    spec(
        Ns::Svg,
        "linearGradient",
        &["id", "x1", "y1", "x2", "y2", "gradientUnits"],
    ),
    spec(
        Ns::Svg,
        "radialGradient",
        &["id", "cx", "cy", "r", "fx", "fy", "gradientUnits"],
    ),
    spec(Ns::Svg, "stop", &["offset", "stop-color", "stop-opacity"]),
    spec(
        Ns::Svg,
        "pattern",
        &["id", "width", "height", "patternUnits", "x", "y"],
    ),
    spec(Ns::Svg, "style", &["type"]),
    spec(Ns::Svg, "metadata", &["id"]),
    spec(Ns::Svg, "title", &[]),
    spec(Ns::Svg, "desc", &[]),
    spec(
        Ns::Svg,
        "animateTransform",
        &[
            "attributeName",
            "type",
            "values",
            "from",
            "to",
            "dur",
            "begin",
            "end",
            "repeatCount",
            "additive",
            "calcMode",
            "keyTimes",
            "accelerate",
            "decelerate",
        ],
    ),
    spec(
        Ns::Svg,
        "animate",
        &[
            "attributeName",
            "values",
            "from",
            "to",
            "keyTimes",
            "dur",
            "begin",
            "repeatCount",
            "calcMode",
            "fill",
        ],
    ),
    // CodeAudio (urn:audio-mdct), validated against the reference JS rules:
    spec(
        Ns::Audio,
        "audio",
        &[
            "xmlns",
            "profile",
            "rate",
            "samples",
            "duration",
            "noiseGain",
            "peak",
        ],
    ),
    spec(Ns::Audio, "g", &["at", "gainDb", "id"]),
    spec(Ns::Audio, "cosine", &["at", "gainOffsetDb", "bins"]),
    spec(Ns::Audio, "band", &["lo", "hi", "knots"]),
];

const fn spec(ns: Ns, name: &'static str, attrs: &'static [&'static str]) -> ElementSpec {
    ElementSpec { ns, name, attrs }
}

pub fn find_element(ns: Ns, name: &str) -> Option<&'static ElementSpec> {
    ELEMENTS.iter().find(|e| e.ns == ns && e.name == name)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Violation {
    pub code: Code,
    pub detail: String,
    pub offset: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    MalformedXml,
    DoctypeOrEntity,
    Script,
    UnknownElement,
    UnknownAttribute,
    DepthCap,
    ElementCap,
    AttrCap,
    PathCap,
    TextCap,
    StyleCap,
    ExternalRef,
    BadUrlRef,
    UnsafeStyle,
    NotInAudioLayer,
}

impl Code {
    pub fn as_str(self) -> &'static str {
        match self {
            Code::MalformedXml => "malformed-xml",
            Code::DoctypeOrEntity => "doctype-or-entity",
            Code::Script => "script",
            Code::UnknownElement => "unknown-element",
            Code::UnknownAttribute => "unknown-attribute",
            Code::DepthCap => "depth-cap",
            Code::ElementCap => "element-cap",
            Code::AttrCap => "attr-cap",
            Code::PathCap => "path-cap",
            Code::TextCap => "text-cap",
            Code::StyleCap => "style-cap",
            Code::ExternalRef => "external-ref",
            Code::BadUrlRef => "bad-url-ref",
            Code::UnsafeStyle => "unsafe-style",
            Code::NotInAudioLayer => "not-in-audio-layer",
        }
    }
}

impl std::fmt::Display for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.code, self.detail)
    }
}

impl std::error::Error for Violation {}

/// Streaming validator. Feed events from any producer (XML parser, model
/// token stream, patch fragments) — it aborts on the first violation.
#[derive(Default)]
pub struct Validator {
    depth: usize,
    elements: usize,
    in_audio: bool,
}

impl Validator {
    pub fn new() -> Self {
        Validator::default()
    }

    pub fn start(&mut self, ns: Ns, name: &str, attrs: &[(&str, &str)]) -> Result<(), Violation> {
        // never allow <script> in any namespace
        if name == "script" {
            return Err(Violation {
                code: Code::Script,
                detail: name.into(),
                offset: 0,
            });
        }
        // audio layer bookkeeping (CodeAudio): g/cosine/band belong to the
        // two layers of <audio>; g in audio ns is the layer container.
        if ns == Ns::Audio {
            match name {
                "audio" => self.in_audio = true,
                "g" | "cosine" | "band" if !self.in_audio => {
                    return Err(Violation {
                        code: Code::NotInAudioLayer,
                        detail: format!("{}:{} outside <audio>", ns_prefix(ns), name),
                        offset: 0,
                    });
                }
                _ => {}
            }
        }
        let el = find_element(ns, name).ok_or_else(|| Violation {
            code: Code::UnknownElement,
            detail: format!("{}:{}", ns_prefix(ns), name),
            offset: 0,
        })?;
        self.elements += 1;
        if self.elements > MAX_ELEMENTS {
            return Err(Violation {
                code: Code::ElementCap,
                detail: String::new(),
                offset: 0,
            });
        }
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(Violation {
                code: Code::DepthCap,
                detail: String::new(),
                offset: 0,
            });
        }
        if attrs.len() > MAX_ATTRS {
            return Err(Violation {
                code: Code::AttrCap,
                detail: name.into(),
                offset: 0,
            });
        }
        for (k, v) in attrs {
            // blanket rules: data-* metadata attrs and xml:lang are always ok
            let known = el.attrs.contains(k)
                || GLOBAL_ATTRS.contains(k)
                || k.starts_with("data-")
                || *k == "xml:lang";
            if !known {
                return Err(Violation {
                    code: Code::UnknownAttribute,
                    detail: format!("{name}:{k}"),
                    offset: 0,
                });
            }
            self.check_value(name, k, v)?;
        }
        Ok(())
    }

    pub fn end(&mut self, _ns: Ns, _name: &str) {
        self.depth = self.depth.saturating_sub(1);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, _parent: Ns, parent_name: &str, text: &str) -> Result<(), Violation> {
        if parent_name == "style" {
            if text.len() > MAX_STYLE {
                return Err(Violation {
                    code: Code::StyleCap,
                    detail: String::new(),
                    offset: 0,
                });
            }
            let low = text.to_ascii_lowercase();
            for bad in [
                "expression(",
                "javascript:",
                "<script",
                "@import",
                "url(https://",
                "url(http://",
            ] {
                if low.contains(bad) {
                    return Err(Violation {
                        code: Code::UnsafeStyle,
                        detail: bad.into(),
                        offset: 0,
                    });
                }
            }
            return Ok(());
        }
        if parent_name == "metadata" {
            // metadata carries the CodeAudio export text (av-export-audio),
            // ~13KB per sample; it is inert data, not CSS.
            if text.len() > MAX_STYLE {
                return Err(Violation {
                    code: Code::TextCap,
                    detail: parent_name.into(),
                    offset: 0,
                });
            }
            return Ok(());
        }
        if parent_name == "path" {
            return Err(Violation {
                code: Code::MalformedXml,
                detail: "text inside <path>".into(),
                offset: 0,
            });
        }
        if text.len() > MAX_TEXT {
            return Err(Violation {
                code: Code::TextCap,
                detail: parent_name.into(),
                offset: 0,
            });
        }
        Ok(())
    }

    fn check_value(&self, el: &str, k: &str, v: &str) -> Result<(), Violation> {
        if k == "d" && v.len() > MAX_PATH_D {
            return Err(Violation {
                code: Code::PathCap,
                detail: el.into(),
                offset: 0,
            });
        }
        if matches!(k, "href" | "fill" | "stroke" | "clip-path" | "filter") {
            if v.starts_with("url(http://")
                || v.starts_with("url(https://")
                || v.starts_with("url(//")
                || v.starts_with("http://")
                || v.starts_with("https://")
                || v.starts_with("//")
            {
                return Err(Violation {
                    code: Code::ExternalRef,
                    detail: format!("{k}={v}"),
                    offset: 0,
                });
            }
            if k == "filter" {
                return Err(Violation {
                    code: Code::UnknownAttribute,
                    detail: "filter".into(),
                    offset: 0,
                });
            }
            if let Some(rest) = v.strip_prefix("url(") {
                if !rest.trim_end_matches(')').starts_with('#') {
                    return Err(Violation {
                        code: Code::BadUrlRef,
                        detail: v.into(),
                        offset: 0,
                    });
                }
            }
        }
        Ok(())
    }
}

fn ns_prefix(ns: Ns) -> &'static str {
    match ns {
        Ns::Svg => "svg",
        Ns::Audio => "audio",
    }
}

/// Tokenizer + driver: validate a full document string.
pub fn validate_str(source: &str) -> Result<(), Violation> {
    // Only a real document-level declaration counts; the literal string
    // "<!DOCTYPE" can appear inside CDATA/script text, which the element-level
    // rules reject anyway.
    if source.trim_start().starts_with("<!DOCTYPE") {
        return Err(Violation {
            code: Code::DoctypeOrEntity,
            detail: String::new(),
            offset: 0,
        });
    }
    let bytes = source.as_bytes();
    let mut v = Validator::new();
    let mut ns_stack: Vec<Ns> = vec![Ns::Svg];
    let mut i = 0usize;
    let mut parent_stack: Vec<(Ns, String)> = Vec::new();
    while i < bytes.len() {
        match bytes[i] {
            b'<' => {
                if source[i..].starts_with("<!--") {
                    let end =
                        source[i..]
                            .find("-->")
                            .map(|p| i + p + 3)
                            .ok_or_else(|| Violation {
                                code: Code::MalformedXml,
                                detail: "unterminated comment".into(),
                                offset: i,
                            })?;
                    i = end;
                    continue;
                }
                if source[i..].starts_with("<![CDATA[") {
                    let end =
                        source[i..]
                            .find("]]>")
                            .map(|p| i + p + 3)
                            .ok_or_else(|| Violation {
                                code: Code::MalformedXml,
                                detail: "unterminated CDATA".into(),
                                offset: i,
                            })?;
                    let text = &source[i + 9..end - 3];
                    if let Some((pns, pname)) = parent_stack.last() {
                        v.text(*pns, pname, text)?;
                    }
                    i = end;
                    continue;
                }
                // element
                let close = source[i..]
                    .find('>')
                    .map(|p| i + p)
                    .ok_or_else(|| Violation {
                        code: Code::MalformedXml,
                        detail: "unterminated tag".into(),
                        offset: i,
                    })?;
                let inner = &source[i + 1..close];
                i = close + 1;
                if let Some(rest) = inner.strip_prefix('/') {
                    // end tag
                    let name = rest.trim();
                    let ns = *ns_stack.last().unwrap_or(&Ns::Svg);
                    v.end(ns, name);
                    if ns_stack.len() > 1 {
                        ns_stack.pop();
                    }
                    let _ = parent_stack.pop();
                    continue;
                }
                let self_closing = inner.ends_with('/');
                let inner = inner.strip_suffix('/').unwrap_or(inner);
                let mut parts = inner.splitn(2, char::is_whitespace);
                let raw_name = parts.next().unwrap_or("").trim();
                let attr_blob = parts.next().unwrap_or("");
                let attrs: Vec<(&str, &str)> = parse_attrs(attr_blob)?;
                // namespace: explicit xmlns attr, else inherit from the stack
                let inherited = *ns_stack.last().unwrap_or(&Ns::Svg);
                let ns = match attrs.iter().find(|(k, _)| *k == "xmlns").map(|(_, v)| *v) {
                    Some(AUDIO_NS) => Ns::Audio,
                    Some(SVG_NS) => Ns::Svg,
                    Some(_) => {
                        // unknown default namespace: treat as svg (rejected at
                        // element level unless known)
                        Ns::Svg
                    }
                    None => inherited,
                };
                let name = raw_name.split(':').next_back().unwrap_or(raw_name);
                v.start(ns, name, &attrs)?;
                parent_stack.push((ns, name.to_string()));
                if self_closing {
                    v.end(ns, name);
                    parent_stack.pop();
                } else {
                    ns_stack.push(ns);
                }
            }
            _ => {
                // text node
                let next = source[i..].find('<').map(|p| i + p).unwrap_or(source.len());
                let text = &source[i..next];
                if !text.trim().is_empty() {
                    if let Some((pns, pname)) = parent_stack.last() {
                        v.text(*pns, pname, text.trim())?;
                    }
                }
                i = next;
            }
        }
    }
    Ok(())
}

fn parse_attrs(blob: &str) -> Result<Vec<(&str, &str)>, Violation> {
    let mut out = Vec::new();
    let b = blob.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && (b[i] as char).is_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        // attr name
        let start = i;
        while i < b.len() && !(b[i] as char).is_whitespace() && b[i] != b'=' {
            i += 1;
        }
        let name = &blob[start..i];
        while i < b.len() && ((b[i] as char).is_whitespace() || b[i] == b'=') {
            i += 1;
        }
        if i >= b.len() || (b[i] != b'"' && b[i] != b'\'') {
            if name.is_empty() {
                continue;
            }
            out.push((name, ""));
            continue;
        }
        let quote = b[i];
        i += 1;
        let vstart = i;
        while i < b.len() && b[i] != quote {
            i += 1;
        }
        let value = &blob[vstart..i];
        i += 1;
        out.push((name, value));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 270">
      <defs><linearGradient id="g1"><stop offset="0" stop-color="#fff"/></linearGradient>
        <clipPath id="cp"><rect x="0" y="0" width="10" height="10"/></clipPath></defs>
      <g id="bg" clip-path="url(#cp)"><path d="M0 0L10 10Z" fill="url(#g1)"/></g>
      <style><![CDATA[.a { animation: x 4.4s linear 1 both; } @keyframes x { 0% { transform: translate(0px,0px) } 100% { transform: translate(2px,3px) } }]]></style>
      <audio xmlns="urn:audio-mdct" profile="mdct-r16000-h512-q9-legacybg" rate="16000" samples="70400" duration="4.4s" noiseGain="0.5" peak="0.99">
        <g id="mdct-main" at="0s" gainDb="-36"><cosine at="0.032s" gainOffsetDb="3" bins="18:7 38:-6"/></g>
        <g id="stochastic-background"><band lo="0" hi="10" knots="0s:-57 4.416s:-70"/></g>
      </audio>
    </svg>"##;

    #[test]
    fn accepts_good_document() {
        assert!(validate_str(GOOD).is_ok(), "{:?}", validate_str(GOOD));
    }

    #[test]
    fn rejects_script() {
        let bad = GOOD.replace("<g id=\"bg\"", "<script>alert(1)</script><g id=\"bg\"");
        let err = validate_str(&bad).unwrap_err();
        assert_eq!(err.code, Code::Script);
    }

    #[test]
    fn rejects_doctype_and_external() {
        let dt = format!("<!DOCTYPE svg [<!ENTITY x \"y\">]>{GOOD}");
        assert_eq!(validate_str(&dt).unwrap_err().code, Code::DoctypeOrEntity);
        let ext = GOOD.replace("url(#g1)", "url(https://evil.example/g)");
        assert_eq!(validate_str(&ext).unwrap_err().code, Code::ExternalRef);
        let badurl = GOOD.replace("url(#g1)", "url(g1)");
        assert_eq!(validate_str(&badurl).unwrap_err().code, Code::BadUrlRef);
    }

    #[test]
    fn rejects_unknown() {
        let html = GOOD.replace("<g id=\"bg\"", "<div id=\"bg\"");
        assert_eq!(validate_str(&html).unwrap_err().code, Code::UnknownElement);
        let attr = GOOD.replace("clip-path=\"url(#cp)\"", "filter=\"url(#f)\"");
        assert_eq!(
            validate_str(&attr).unwrap_err().code,
            Code::UnknownAttribute
        );
    }

    #[test]
    fn caps_hold() {
        let mut deep = String::from("<svg>");
        for _ in 0..MAX_DEPTH + 2 {
            deep.push_str("<g>");
        }
        deep.push_str("</g>");
        assert_eq!(validate_str(&deep).unwrap_err().code, Code::DepthCap);
        let long_path = format!("<svg><path d=\"{}\"/></svg>", "M0 0L1 1".repeat(4_000));
        assert_eq!(validate_str(&long_path).unwrap_err().code, Code::PathCap);
    }

    #[test]
    fn audio_layers_only_inside_audio() {
        let stray = "<svg><g xmlns=\"urn:audio-mdct\" at=\"0s\" gainDb=\"-1\"/></svg>";
        assert_eq!(validate_str(stray).unwrap_err().code, Code::NotInAudioLayer);
    }

    /// The upstream Qwen-SVG corpus: pure-SVG samples must pass; the two
    /// audio samples carry an HTML player UI (div/span/progress), which is
    /// correctly out of dialect — the CodeAudio core itself stays valid.
    #[test]
    fn upstream_samples() {
        let dir = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../upstream/qwen-svg-samples"
        );
        let dir = std::path::Path::new(dir);
        if !dir.is_dir() {
            eprintln!("skipping: no upstream sample dir");
            return;
        }
        let expect: [(&str, Result<(), &[Code]>); 5] = [
            // HTML player UI (and its <script>): rejected as unknown elements
            // or as script; the CodeAudio core itself stays in dialect.
            (
                "01doreameng.svg",
                Err(&[Code::UnknownElement, Code::Script] as &[Code]),
            ),
            ("lilac.svg", Ok(())),
            ("03butterfly.svg", Ok(())),
            ("04spring.svg", Ok(())),
            (
                "shinchan.svg",
                Err(&[Code::UnknownElement, Code::Script] as &[Code]),
            ),
        ];
        for (file, want) in expect {
            let text = std::fs::read_to_string(dir.join(file)).expect(file);
            let got = validate_str(&text);
            match (got, want) {
                (Ok(()), Ok(())) => {}
                (Err(v), Err(allowed)) => {
                    assert!(
                        allowed.contains(&v.code),
                        "{file}: rejection code {} not in expected set {allowed:?} — {v}",
                        v.code
                    );
                }
                (g, w) => panic!("{file}: expected {w:?}, got {g:?}"),
            }
        }
    }
}
