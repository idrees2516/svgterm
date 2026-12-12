//! OPT-F6 — the single arena scene graph.
//!
//! All producers (XML parser, Unlimited-SVG token stream, instant tracer,
//! AI patch ops) write into one SoA arena; consumers (raster, digest, export)
//! read it. No serialization on the hot path: XML text is produced only by
//! [`Arena::export_svg`]. See SPEC.md section "Fusion F6".
//!
//! Phase-0 scope: node storage, tree structure, id addressing, patch ops,
//! hard caps, and export. Geometry/bbox goes in Phase 4 (renderer).

use std::fmt;

pub const MAX_ELEMENTS: usize = 20_000;
pub const MAX_DEPTH: usize = 32;
pub const MAX_ATTRS_PER_NODE: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(pub u32);

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#n{}", self.0)
    }
}

/// Element kinds of the svgterm dialect (see svgterm-grammar for the tables).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Svg,
    G,
    Path,
    Rect,
    Circle,
    Ellipse,
    Line,
    Polyline,
    Polygon,
    Text,
    Tspan,
    Defs,
    Use,
    ClipPath,
    LinearGradient,
    RadialGradient,
    Stop,
    Pattern,
    Style,
    Metadata,
    Title,
    AnimateTransform,
    Animate,
    // CodeAudio (urn:audio-mdct)
    Audio,
    Cosine,
    Band,
}

/// Attribute values, compact. Numeric attrs keep the raw string too so that
/// export is lossless; typed accessors come with the renderer phase.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Str(String),
    Num(f32),
    Color([u8; 3]),
    /// Common attrs get interned later (Phase 3); a raw id keeps P0 honest.
    Raw(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attr {
    Id,
    Class,
    Fill,
    Stroke,
    StrokeWidth,
    Opacity,
    FillOpacity,
    Transform,
    D,
    ViewBox,
    Width,
    Height,
    X,
    Y,
    X1,
    Y1,
    X2,
    Y2,
    Cx,
    Cy,
    R,
    Rx,
    Ry,
    Points,
    Href,
    ClipPath,
    Style,
    /// animation
    At,
    Dur,
    Values,
    From,
    To,
    Type_,
    RepeatCount,
    /// CodeAudio
    GainDb,
    GainOffsetDb,
    Bins,
    Lo,
    Hi,
    Knots,
    Profile,
    Rate,
    Samples,
    Duration,
    NoiseGain,
    Peak,
    /// gradient / pattern
    Offset,
    GradientUnits,
    /// <text>
    FontFamily,
    FontSize,
    TextAnchor,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PatchOp<'a> {
    Append {
        parent: &'a str,
    },
    Remove {
        target: &'a str,
    },
    SetAttr {
        target: &'a str,
        attr: Attr,
        value: Value,
    },
}

#[derive(Debug)]
pub enum ArenaError {
    ElementCap,
    DepthCap,
    AttrCap,
    UnknownId(String),
    RemoveRoot,
    BadParent(String),
}

impl fmt::Display for ArenaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ArenaError::ElementCap => write!(f, "element cap {MAX_ELEMENTS} exceeded"),
            ArenaError::DepthCap => write!(f, "depth cap {MAX_DEPTH} exceeded"),
            ArenaError::AttrCap => write!(f, "attrs per node cap {MAX_ATTRS_PER_NODE} exceeded"),
            ArenaError::UnknownId(s) => write!(f, "unknown id {s}"),
            ArenaError::RemoveRoot => write!(f, "cannot remove the root"),
            ArenaError::BadParent(s) => write!(f, "invalid parent {s}"),
        }
    }
}

impl std::error::Error for ArenaError {}

struct Node {
    kind: Kind,
    parent: Option<NodeId>,
    first_child: Option<NodeId>,
    last_child: Option<NodeId>,
    next_sibling: Option<NodeId>,
    /// text content for <text>/<style>/<title>; empty otherwise
    text: String,
    depth: u8,
}

pub struct Arena {
    nodes: Vec<Node>,
    attrs: Vec<Vec<(Attr, Value)>>,
    by_id: std::collections::HashMap<String, NodeId>,
    /// name of every element carrying id=..., in insertion order
    id_order: Vec<NodeId>,
}

impl Default for Arena {
    fn default() -> Self {
        Self::new()
    }
}

impl Arena {
    pub fn new() -> Self {
        Arena {
            nodes: Vec::with_capacity(1024),
            attrs: Vec::with_capacity(1024),
            by_id: std::collections::HashMap::new(),
            id_order: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn root(&self) -> Option<NodeId> {
        self.nodes.first().map(|_| NodeId(0))
    }

    pub fn kind(&self, id: NodeId) -> Kind {
        self.nodes[id.0 as usize].kind
    }

    pub fn depth(&self, id: NodeId) -> u8 {
        self.nodes[id.0 as usize].depth
    }

    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id.0 as usize].parent
    }

    pub fn children(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let mut cur = self.nodes[id.0 as usize].first_child;
        std::iter::from_fn(move || {
            let c = cur?;
            cur = self.nodes[c.0 as usize].next_sibling;
            Some(c)
        })
    }

    pub fn text(&self, id: NodeId) -> &str {
        &self.nodes[id.0 as usize].text
    }

    pub fn set_text(&mut self, id: NodeId, text: impl Into<String>) {
        self.nodes[id.0 as usize].text = text.into();
    }

    pub fn attr(&self, id: NodeId, a: Attr) -> Option<&Value> {
        self.attrs[id.0 as usize]
            .iter()
            .find(|(k, _)| *k == a)
            .map(|(_, v)| v)
    }

    pub fn attrs(&self, id: NodeId) -> &[(Attr, Value)] {
        &self.attrs[id.0 as usize]
    }

    /// Create the root <svg>. Only valid once.
    pub fn create_root(&mut self, attrs: Vec<(Attr, Value)>) -> Result<NodeId, ArenaError> {
        debug_assert!(self.nodes.is_empty());
        self.nodes.push(Node {
            kind: Kind::Svg,
            parent: None,
            first_child: None,
            last_child: None,
            next_sibling: None,
            text: String::new(),
            depth: 0,
        });
        self.attrs.push(attrs);
        self.register_id(NodeId(0));
        Ok(NodeId(0))
    }

    pub fn append(
        &mut self,
        parent: NodeId,
        kind: Kind,
        attrs: Vec<(Attr, Value)>,
    ) -> Result<NodeId, ArenaError> {
        self.append_inner(parent, kind, attrs, String::new())
    }

    pub fn append_text(
        &mut self,
        parent: NodeId,
        kind: Kind,
        attrs: Vec<(Attr, Value)>,
        text: impl Into<String>,
    ) -> Result<NodeId, ArenaError> {
        self.append_inner(parent, kind, attrs, text.into())
    }

    fn append_inner(
        &mut self,
        parent: NodeId,
        kind: Kind,
        attrs: Vec<(Attr, Value)>,
        text: String,
    ) -> Result<NodeId, ArenaError> {
        if self.nodes.len() >= MAX_ELEMENTS {
            return Err(ArenaError::ElementCap);
        }
        if attrs.len() > MAX_ATTRS_PER_NODE {
            return Err(ArenaError::AttrCap);
        }
        let depth = self.nodes[parent.0 as usize].depth + 1;
        if depth as usize > MAX_DEPTH {
            return Err(ArenaError::DepthCap);
        }
        let id = NodeId(self.nodes.len() as u32);
        self.nodes.push(Node {
            kind,
            parent: Some(parent),
            first_child: None,
            last_child: None,
            next_sibling: None,
            text,
            depth,
        });
        self.attrs.push(attrs);
        let last = self.nodes[parent.0 as usize].last_child;
        match last {
            Some(l) => self.nodes[l.0 as usize].next_sibling = Some(id),
            None => self.nodes[parent.0 as usize].first_child = Some(id),
        }
        self.nodes[parent.0 as usize].last_child = Some(id);
        self.register_id(id);
        Ok(id)
    }

    pub fn set_attr(&mut self, id: NodeId, a: Attr, v: Value) -> Result<(), ArenaError> {
        let row = &mut self.attrs[id.0 as usize];
        match row.iter_mut().find(|(k, _)| *k == a) {
            Some(slot) => slot.1 = v,
            None => {
                if row.len() >= MAX_ATTRS_PER_NODE {
                    return Err(ArenaError::AttrCap);
                }
                row.push((a, v));
            }
        }
        if a == Attr::Id {
            self.rebuild_id_index();
        }
        Ok(())
    }

    /// Detach a subtree (patch op "remove"); children go with it.
    pub fn remove(&mut self, id: NodeId) -> Result<(), ArenaError> {
        if id.0 == 0 {
            return Err(ArenaError::RemoveRoot);
        }
        let parent = self.nodes[id.0 as usize]
            .parent
            .ok_or(ArenaError::RemoveRoot)?;
        let prev_sib = self.nodes[parent.0 as usize].first_child;
        let mut prev = None;
        let mut cur = prev_sib;
        while let Some(c) = cur {
            if c == id {
                break;
            }
            prev = Some(c);
            cur = self.nodes[c.0 as usize].next_sibling;
        }
        let next = self.nodes[id.0 as usize].next_sibling;
        match prev {
            Some(p) => self.nodes[p.0 as usize].next_sibling = next,
            None => self.nodes[parent.0 as usize].first_child = next,
        }
        if self.nodes[parent.0 as usize].last_child == Some(id) {
            self.nodes[parent.0 as usize].last_child = prev.or(next);
        }
        self.nodes[id.0 as usize].parent = None;
        self.rebuild_id_index();
        Ok(())
    }

    /// Apply one id-addressed patch op (§5 protocol).
    pub fn patch(&mut self, op: PatchOp<'_>) -> Result<(), ArenaError> {
        match op {
            PatchOp::SetAttr {
                target,
                attr,
                value,
            } => {
                let id = self.lookup(target)?;
                self.set_attr(id, attr, value)
            }
            PatchOp::Remove { target } => {
                let id = self.lookup(target)?;
                self.remove(id)
            }
            PatchOp::Append { parent } => {
                // The §5 wire form carries a fragment; the caller expands it
                // via the parser into append() calls. Kept explicit here so
                // the hot path never allocates hidden XML.
                let _ = self.lookup(parent)?;
                Err(ArenaError::BadParent(parent.to_string()))
            }
        }
    }

    pub fn lookup(&self, id: &str) -> Result<NodeId, ArenaError> {
        let key = id.strip_prefix('#').unwrap_or(id);
        self.by_id
            .get(key)
            .copied()
            .ok_or_else(|| ArenaError::UnknownId(id.to_string()))
    }

    fn rebuild_id_index(&mut self) {
        self.by_id.clear();
        self.id_order.clear();
        // only nodes reachable from the root stay addressable; detached
        // subtrees keep their storage but drop out of the id index.
        let mut order = Vec::with_capacity(self.nodes.len());
        if let Some(root) = self.root() {
            Self::collect_preorder(self, root, &mut order);
        }
        for n in order {
            self.register_id(n);
        }
    }

    fn collect_preorder(&self, n: NodeId, out: &mut Vec<NodeId>) {
        out.push(n);
        let mut c = self.nodes[n.0 as usize].first_child;
        while let Some(k) = c {
            Self::collect_preorder(self, k, out);
            c = self.nodes[k.0 as usize].next_sibling;
        }
    }

    /// All nodes carrying id=..., in insertion order.
    pub fn ids(&self) -> &[NodeId] {
        &self.id_order
    }

    fn register_id(&mut self, id: NodeId) {
        if let Some((_, Value::Str(s))) = self.attrs[id.0 as usize]
            .iter()
            .find(|(k, _)| *k == Attr::Id)
        {
            self.by_id.insert(s.clone(), id);
            self.id_order.push(id);
        }
    }

    /// Export to SVG text (the only place XML is produced; §OPT-F6).
    pub fn export_svg(&self) -> String {
        let mut out = String::with_capacity(4096);
        if let Some(root) = self.root() {
            self.export_node(root, &mut out);
        }
        out
    }

    fn export_node(&self, id: NodeId, out: &mut String) {
        out.push('<');
        out.push_str(kind_name(self.nodes[id.0 as usize].kind));
        for (a, v) in &self.attrs[id.0 as usize] {
            out.push(' ');
            out.push_str(attr_name(*a));
            out.push_str("=\"");
            out.push_str(&value_str(v));
            out.push('"');
        }
        let text = &self.nodes[id.0 as usize].text;
        let mut child = self.nodes[id.0 as usize].first_child;
        if child.is_none() && text.is_empty() {
            out.push_str("/>");
            return;
        }
        out.push('>');
        out.push_str(text);
        while let Some(c) = child {
            self.export_node(c, out);
            child = self.nodes[c.0 as usize].next_sibling;
        }
        out.push_str("</");
        out.push_str(kind_name(self.nodes[id.0 as usize].kind));
        out.push('>');
    }
}

pub fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Svg => "svg",
        Kind::G => "g",
        Kind::Path => "path",
        Kind::Rect => "rect",
        Kind::Circle => "circle",
        Kind::Ellipse => "ellipse",
        Kind::Line => "line",
        Kind::Polyline => "polyline",
        Kind::Polygon => "polygon",
        Kind::Text => "text",
        Kind::Tspan => "tspan",
        Kind::Defs => "defs",
        Kind::Use => "use",
        Kind::ClipPath => "clipPath",
        Kind::LinearGradient => "linearGradient",
        Kind::RadialGradient => "radialGradient",
        Kind::Stop => "stop",
        Kind::Pattern => "pattern",
        Kind::Style => "style",
        Kind::Metadata => "metadata",
        Kind::Title => "title",
        Kind::AnimateTransform => "animateTransform",
        Kind::Animate => "animate",
        Kind::Audio => "audio",
        Kind::Cosine => "cosine",
        Kind::Band => "band",
    }
}

pub fn attr_name(a: Attr) -> &'static str {
    match a {
        Attr::Id => "id",
        Attr::Class => "class",
        Attr::Fill => "fill",
        Attr::Stroke => "stroke",
        Attr::StrokeWidth => "stroke-width",
        Attr::Opacity => "opacity",
        Attr::FillOpacity => "fill-opacity",
        Attr::Transform => "transform",
        Attr::D => "d",
        Attr::ViewBox => "viewBox",
        Attr::Width => "width",
        Attr::Height => "height",
        Attr::X | Attr::X1 => "x",
        Attr::Y | Attr::Y1 => "y",
        Attr::X2 => "x2",
        Attr::Y2 => "y2",
        Attr::Cx => "cx",
        Attr::Cy => "cy",
        Attr::R => "r",
        Attr::Rx => "rx",
        Attr::Ry => "ry",
        Attr::Points => "points",
        Attr::Href => "href",
        Attr::ClipPath => "clip-path",
        Attr::Style => "style",
        Attr::At => "at",
        Attr::Dur => "dur",
        Attr::Values => "values",
        Attr::From => "from",
        Attr::To => "to",
        Attr::Type_ => "type",
        Attr::RepeatCount => "repeatCount",
        Attr::GainDb => "gainDb",
        Attr::GainOffsetDb => "gainOffsetDb",
        Attr::Bins => "bins",
        Attr::Lo => "lo",
        Attr::Hi => "hi",
        Attr::Knots => "knots",
        Attr::Profile => "profile",
        Attr::Rate => "rate",
        Attr::Samples => "samples",
        Attr::Duration => "duration",
        Attr::NoiseGain => "noiseGain",
        Attr::Peak => "peak",
        Attr::Offset => "offset",
        Attr::GradientUnits => "gradientUnits",
        Attr::FontFamily => "font-family",
        Attr::FontSize => "font-size",
        Attr::TextAnchor => "text-anchor",
    }
}

fn value_str(v: &Value) -> String {
    match v {
        Value::Str(s) | Value::Raw(s) => s.clone(),
        Value::Num(n) => format_num(*n),
        Value::Color(c) => format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]),
    }
}

fn format_num(n: f32) -> String {
    if n == n.trunc() && n.abs() < 1e7 {
        format!("{}", n as i64)
    } else {
        format!("{:.3}", n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene() -> (Arena, NodeId, NodeId) {
        let mut a = Arena::new();
        let root = a
            .create_root(vec![
                (Attr::ViewBox, Value::Str("0 0 480 270".into())),
                (Attr::Width, Value::Num(480.0)),
                (Attr::Height, Value::Num(270.0)),
            ])
            .unwrap();
        let bg = a
            .append(root, Kind::G, vec![(Attr::Id, Value::Str("bg".into()))])
            .unwrap();
        a.append(
            bg,
            Kind::Rect,
            vec![
                (Attr::X, Value::Num(0.0)),
                (Attr::Y, Value::Num(0.0)),
                (Attr::Width, Value::Num(480.0)),
                (Attr::Height, Value::Num(270.0)),
                (Attr::Fill, Value::Color([20, 24, 34])),
            ],
        )
        .unwrap();
        let title = a
            .append_text(
                root,
                Kind::Text,
                vec![
                    (Attr::Id, Value::Str("t1".into())),
                    (Attr::X, Value::Num(16.0)),
                    (Attr::Y, Value::Num(32.0)),
                    (Attr::Fill, Value::Color([240, 240, 240])),
                ],
                "svgterm",
            )
            .unwrap();
        (a, root, title)
    }

    #[test]
    fn tree_shape_and_ids() {
        let (a, root, t1) = scene();
        assert_eq!(a.len(), 4);
        assert_eq!(a.depth(t1), 1);
        let children: Vec<NodeId> = a.children(root).collect();
        assert_eq!(children.len(), 2);
        assert_eq!(a.lookup("#t1").unwrap(), t1);
        assert_eq!(a.lookup("bg").unwrap(), children[0]);
    }

    #[test]
    fn patch_ops() {
        let (mut a, _root, t1) = scene();
        a.patch(PatchOp::SetAttr {
            target: "#t1",
            attr: Attr::Fill,
            value: Value::Color([255, 0, 0]),
        })
        .unwrap();
        assert_eq!(a.attr(t1, Attr::Fill), Some(&Value::Color([255, 0, 0])));
        a.patch(PatchOp::Remove { target: "bg" }).unwrap();
        assert!(a.lookup("bg").is_err());
        assert!(a.patch(PatchOp::Remove { target: "#n0" }).is_err());
    }

    #[test]
    fn caps_hold() {
        let mut a = Arena::new();
        let root = a.create_root(vec![]).unwrap();
        let mut parent = root;
        for _ in 0..MAX_DEPTH + 3 {
            match a.append(parent, Kind::G, vec![]) {
                Ok(id) => parent = id,
                Err(ArenaError::DepthCap) => {
                    assert!(a.depth(parent) as usize <= MAX_DEPTH);
                    return;
                }
                Err(e) => panic!("unexpected {e:?}"),
            }
        }
        panic!("depth cap never fired");
    }

    #[test]
    fn export_roundtrip_shape() {
        let (a, _r, _t) = scene();
        let xml = a.export_svg();
        assert!(xml.starts_with("<svg"));
        assert!(xml.contains("id=\"t1\""));
        assert!(xml.ends_with("</svg>"));
        assert!(xml.contains(">svgterm<"));
    }
}
