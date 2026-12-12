//! svgterm-generator: native procedural terminal-session generation.
//!
//! The crate centers on the [`Engine`] trait. The only compiled backend is
//! [`ProceduralEngine`]: deterministic, seeded, template-driven generation
//! that runs instantly on any CPU. An AI backend (Qwen-SVG-style code
//! generation) exists as a design stub behind the optional `ai` feature -
//! see docs/CPU_INFERENCE.md for the honest status.

pub mod rng;
mod templates;

use svgterm_core::{Result, Session};

/// Available session templates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Template {
    RustBuild,
    GitGraph,
    HttpServer,
    SysMon,
    Matrix,
}

impl Template {
    pub const ALL: &'static [Template] = &[
        Template::RustBuild,
        Template::GitGraph,
        Template::HttpServer,
        Template::SysMon,
        Template::Matrix,
    ];

    pub fn from_name(s: &str) -> Option<Template> {
        match s {
            "rust-build" => Some(Template::RustBuild),
            "git-graph" => Some(Template::GitGraph),
            "http-server" => Some(Template::HttpServer),
            "sysmon" => Some(Template::SysMon),
            "matrix" => Some(Template::Matrix),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Template::RustBuild => "rust-build",
            Template::GitGraph => "git-graph",
            Template::HttpServer => "http-server",
            Template::SysMon => "sysmon",
            Template::Matrix => "matrix",
        }
    }

    pub fn describe(&self) -> &'static str {
        match self {
            Template::RustBuild => "cargo build with typing, compiles and a warning",
            Template::GitGraph => "git log --graph with colors and git status",
            Template::HttpServer => "python http.server access log scrolling",
            Template::SysMon => "full-screen system monitor redraws (stress merge window)",
            Template::Matrix => "matrix-style character rain (stress element count)",
        }
    }

    pub fn names() -> Vec<&'static str> {
        Template::ALL.iter().map(|t| t.name()).collect()
    }
}

/// A generation request.
#[derive(Debug, Clone)]
pub struct Prompt {
    pub template: Template,
    pub seed: u64,
    pub width: usize,
    pub height: usize,
}

impl Default for Prompt {
    fn default() -> Self {
        Prompt {
            template: Template::RustBuild,
            seed: 42,
            width: 80,
            height: 24,
        }
    }
}

/// A session-generation engine.
///
/// Implementations must be deterministic for a given prompt (the procedural
/// engine is; a future AI engine must pin decoding parameters and document
/// whatever nondeterminism remains).
pub trait Engine: std::fmt::Debug {
    /// Stable engine identifier (used by the CLI `--engine` flag).
    fn name(&self) -> &'static str;
    /// Honest, human-readable description of what this engine can do.
    fn describe(&self) -> String;
    /// Generate a session for the prompt.
    fn generate(&self, prompt: &Prompt) -> Result<Session>;
}

/// The native, deterministic, CPU-only generator (no AI involved).
#[derive(Debug, Clone, Copy, Default)]
pub struct ProceduralEngine;

impl Engine for ProceduralEngine {
    fn name(&self) -> &'static str {
        "procedural"
    }

    fn describe(&self) -> String {
        format!(
            "deterministic seeded templates (no AI): {}",
            Template::names().join(", ")
        )
    }

    fn generate(&self, prompt: &Prompt) -> Result<Session> {
        templates::build(prompt)
    }
}

/// Look up a compiled engine by name. Unknown names (including the design
/// stub "ai") return `None`; the CLI maps that to an honest error message.
pub fn engine_by_name(name: &str) -> Option<Box<dyn Engine>> {
    match name {
        "procedural" => Some(Box::new(ProceduralEngine)),
        _ => None,
    }
}

/// Optional AI engine design stub (see docs/CPU_INFERENCE.md).
///
/// Even when compiled in, it refuses to run: no model weights ship with
/// svgterm and pretending otherwise would violate the project's honesty
/// rules.
#[cfg(feature = "ai")]
pub mod ai {
    use super::{Engine, Prompt};
    use svgterm_core::{Error, Result, Session};

    /// Placeholder ONNX/CPU engine. Not functional; returns `Unsupported`.
    #[derive(Debug, Clone, Copy, Default)]
    pub struct OnnxCpuEngine;

    impl Engine for OnnxCpuEngine {
        fn name(&self) -> &'static str {
            "ai-onnx-cpu"
        }

        fn describe(&self) -> String {
            "design stub only - no model weights are shipped (docs/CPU_INFERENCE.md)".to_string()
        }

        fn generate(&self, _prompt: &Prompt) -> Result<Session> {
            Err(Error::Unsupported(
                "the AI engine is a design stub: no weights ship with svgterm. \
                 Use --engine procedural, or read docs/CPU_INFERENCE.md"
                    .into(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_lookup() {
        assert_eq!(Template::from_name("rust-build"), Some(Template::RustBuild));
        assert_eq!(Template::from_name("nope"), None);
        assert_eq!(Template::ALL.len(), 5);
    }

    #[test]
    fn engine_lookup() {
        assert!(engine_by_name("procedural").is_some());
        assert!(engine_by_name("ai").is_none());
    }

    #[test]
    fn deterministic_generation() {
        let p = Prompt::default();
        let e = ProceduralEngine;
        let a = svgterm_core::cast::to_cast_string(&e.generate(&p).unwrap());
        let b = svgterm_core::cast::to_cast_string(&e.generate(&p).unwrap());
        assert_eq!(a, b);
    }

    #[test]
    fn describe_is_honest() {
        let d = ProceduralEngine.describe();
        assert!(d.contains("no AI"));
    }
}
