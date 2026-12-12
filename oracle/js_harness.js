#!/usr/bin/env node
/* Execute the REAL Qwen-SVG reference decoder JS (extracted from the sample
 * SVGs) under Node + linkedom, and dump the synthesized PCM.
 *
 * usage: node js_harness.js <audio-svg-file> <decoder-js-file> <out-prefix>
 *
 * The script text is patched minimally so that the IIFE exposes
 * globalThis.__run and short-circuits right after synthesizeAudio() returns
 * (no DOM playback, no AudioContext). Parsing still goes through the
 * reference code's own DOMParser path.
 */
"use strict";
const fs = require("fs");
const path = require("path");
// NOTE: the linkedom parser is bound as LinkedomParser so that the direct
// eval() below cannot lexically shadow globalThis.DOMParser (MiniDOMParser).
const { DOMParser: LinkedomParser } = require(require("path").join(
  process.env.LINKEDOM_PATH || path.dirname(process.argv[1]),
  "node_modules", "linkedom"));

// Minimal XMLSerializer polyfill (linkedom has none). Faithful for elements,
// attributes and text; the audio subtree uses no prefixes beyond the explicit
// xmlns declarations that already exist as attributes in the source text.
function escText(s) { return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;"); }
function escAttr(s) { return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;"); }
function serializeNode(n) {
  if (n.nodeType === 3) return escText(String(n.data ?? n.textContent));
  if (n.nodeType === 8) return "<!--" + String(n.data) + "-->";
  let out = "<" + n.localName;
  for (const a of n.attributes || []) out += " " + a.name + '="' + escAttr(String(a.value)) + '"';
  out += ">";
  for (const c of n.childNodes || []) out += serializeNode(c);
  out += "</" + n.localName + ">";
  return out;
}
if (typeof globalThis.XMLSerializer === "undefined") {
  globalThis.XMLSerializer = class XMLSerializer { serializeToString(n) { return serializeNode(n); } };
}

// ---- MiniDOM: tiny namespace-aware XML parser for the decoder's inner
// parseSvg() (linkedom does not compute namespaceURI for XML documents).
// Implements exactly the surface the reference decoder touches: element tree,
// attributes, getAttribute/hasAttribute, id, children, childNodes, textContent,
// getElementsByTagNameNS, documentElement, querySelector('parsererror').
function miniParseXml(text) {
  const doc = { nodeType: 9, children: [], querySelector(sel) {
      if (sel === "parsererror") return null;
      throw new Error("mini DOM: unsupported selector " + sel);
    }, getElementsByTagNameNS(ns, name) {
      const out = [];
      (function walk(n) { for (const c of n.children || []) {
        if (c.namespaceURI === ns && c.localName === name) out.push(c); walk(c); } })(this);
      return out;
    } };
  const stack = [{ children: doc.children, namespaceURI: null, _doc: true }];
  let ns = [null]; // default namespace stack
  const rx = /<(\/?)([A-Za-z_][\w.:-]*)((?:\s+[\w.:-]+="[^"]*")*)\s*(\/)?>/g;
  let m, last = 0;
  function unesc(s) { return s.replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, '"').replace(/&amp;/g, "&"); }
  while ((m = rx.exec(text))) {
    if (m.index > last) { // text node
      const raw = text.slice(last, m.index);
      if (raw.trim().length) stack[0].children.push({ nodeType: 3, data: unesc(raw), get textContent() { return this.data; } });
    }
    const [_, close, rawName, attrText, selfClose] = m;
    const prefix = rawName.includes(":") ? rawName.slice(0, rawName.indexOf(":")) : null;
    const localName = rawName.includes(":") ? rawName.slice(rawName.indexOf(":") + 1) : rawName;
    if (close) { stack.shift(); ns.shift(); last = rx.lastIndex; continue; }
    const attrs = [];
    const arx = /([\w.:-]+)="([^"]*)"/g; let am;
    const nsMap = {};
    while ((am = arx.exec(attrText))) {
      attrs.push({ name: am[1], value: unesc(am[2]) });
      if (am[1] === "xmlns") nsMap[""] = am[2];
      else if (am[1].startsWith("xmlns:")) nsMap[am[1].slice(6)] = am[2];
    }
    const inherit = ns[0];
    const nodeNS = (prefix == null) ? (nsMap[""] !== undefined ? nsMap[""] : inherit)
                                    : (nsMap[prefix] !== undefined ? nsMap[prefix] : "http://www.w3.org/2000/xmlns/undecided-" + prefix);
    const node = {
      nodeType: 1, localName, namespaceURI: nodeNS,
      attributes: attrs, childNodes: [],
      get children() { return this.childNodes; },
      getAttribute(n) { const a = this.attributes.find(x => x.name === n); return a ? a.value : null; },
      hasAttribute(n) { return this.attributes.some(x => x.name === n); },
      get id() { return this.getAttribute("id") || ""; },
      get textContent() { let s = ""; (function w(n) { for (const c of n.children || []) {
        s += c.nodeType === 3 ? c.data : (c.textContent || ""); w(c); } })(this); return s; },
      getElementsByTagNameNS(ns2, name2) {
        const out = [];
        (function walk(n) { for (const c of n.children || []) {
          if (c.namespaceURI === ns2 && c.localName === name2) out.push(c); walk(c); } })(this);
        return out;
      },
    };
    stack[0].children.push(node);
    if (selfClose) { last = rx.lastIndex; continue; }
    node.childNodes = [];
    node.parentNode = stack[0] === doc.children ? null : stack[0];
    stack.unshift({ children: node.childNodes });
    ns.unshift(nsMap[""] !== undefined ? nsMap[""] : ns[0]);
    last = rx.lastIndex;
  }
  const rootEl = doc.children.find(c => c.nodeType === 1);
  doc.documentElement = rootEl || null;
  return doc;
}
class MiniDOMParser {
  parseFromString(src, mime) {
    if (!/^image\/svg\+xml|text\/xml$/.test(mime)) throw new Error("mini DOM: mime " + mime);
    return miniParseXml(String(src));
  }
}

const svgFile = process.argv[2];
const jsFile = process.argv[3];
const outPrefix = process.argv[4];

const svgText = fs.readFileSync(svgFile, "utf8");
let code = fs.readFileSync(jsFile, "utf8");
code = code.replace(/^\s*<!\[CDATA\[/, "").replace(/\]\]>\s*$/, "");
if (!code.includes("__decoded")) {
  const m = /const (decoded|audio) = synthesizeAudio\((input|original)\);/.exec(code);
  if (!m) { console.error("no synthesizeAudio call site found"); process.exit(4); }
  code = code.replace(m[0],
    m[0] + " globalThis.__decoded = " + m[1] + "; globalThis.__inputText = String(" + m[2] + ");" +
    " if (globalThis.__captureOnly) return;");
}

globalThis.DOMParser = MiniDOMParser;
globalThis.document = new LinkedomParser().parseFromString(svgText, "image/svg+xml");
if (process.env.MINIDOM_TEST) {
  const el = globalThis.document.getElementById("av-export-audio")
    || globalThis.document.getElementById("play") && {textContent: ""};
  const inner = el ? el.textContent : globalThis.document.querySelector("g");
  let original2 = "";
  if (inner) { original2 = inner; }
  else { const g = globalThis.document.querySelector("g");
    original2 = '<svg xmlns="http://www.w3.org/2000/svg">' + new XMLSerializer().serializeToString(g) + '</svg>'; }
  const d2 = new MiniDOMParser().parseFromString(original2.replace(/<!\[CDATA\[[\s\S]*?\]\]>/g, ""), "image/svg+xml");
  const r = d2.documentElement;
  console.log("MINIDOM_TEST root:", r && r.localName, r && r.namespaceURI);
  const tracks = d2.getElementsByTagNameNS("urn:audio-mdct", "audio");
  console.log("audio tracks:", tracks.length);
  if (tracks.length) {
    console.log("track children:", tracks[0].children.length,
      "first:", tracks[0].children[0] && tracks[0].children[0].id,
      tracks[0].children[0] && tracks[0].children[0].localName,
      tracks[0].children[0] && tracks[0].children[0].namespaceURI);
  }
  process.exit(0);
}
globalThis.window = globalThis;
// Run the "load" handler synchronously during eval; the __captureOnly
// early-return then stops the handler right after synthesizeAudio().
globalThis.addEventListener = (type, fn) => { if (type === "load") fn(); };
globalThis.removeEventListener = () => {};
globalThis.requestAnimationFrame = () => 0;
globalThis.cancelAnimationFrame = () => {};
globalThis.performance = globalThis.performance || { now: () => 0 };
globalThis.__captureOnly = true;

try {
  eval(code);
} catch (e) {
  console.error("EVAL FAILED:", e && e.message);
  const it = globalThis.__inputText;
  if (it !== undefined) {
    console.error("input length:", it.length, "head:", JSON.stringify(it.slice(0, 100)));
  } else {
    console.error("input never captured (handler died before synthesize call)");
  }
  process.exit(1);
}
const d = globalThis.__decoded;
if (!d) {
  console.error("capture failed: __decoded missing");
  process.exit(2);
}
const f32 = new Float32Array(d.samples);
const buf = Buffer.from(f32.buffer, f32.byteOffset, f32.byteLength);
fs.writeFileSync(outPrefix + ".f32", buf);
fs.writeFileSync(outPrefix + ".json", JSON.stringify({
  engine: "node " + process.version,
  rate: d.rate,
  duration: d.duration,
  samples: d.samples.length,
  peak: f32.reduce((m, s) => Math.max(m, Math.abs(s)), 0),
}, null, 1));
console.log(`JS synth: ${outPrefix}.f32  ${d.samples.length} samples @ ${d.rate} Hz`);
