//! A mail's text as a reader sees it, read from its (already sanitized) HTML, and the dates found
//! in it marked in place.
//!
//! Hidden text (preheaders, `display:none`, zero-size tricks) is left out; quoted replies and
//! signatures are read but reported as excluded. Whitespace collapses like HTML renders it, with a
//! map back to the text nodes so a hit can be wrapped exactly where it stands.
//!
//! The app does this on the browser's DOM; here `html5ever` (the parser `ammonia` builds on) parses
//! the markup the same way a browser does into a small tree of our own.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io;
use std::rc::{Rc, Weak};

use html5ever::interface::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::serialize::{Serialize, SerializeOpts, Serializer, TraversalScope};
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::TreeBuilderOpts;
use html5ever::{Attribute, ExpandedName, LocalName, ParseOpts, QualName, local_name, ns};
use serde::{Deserialize, Serialize as SerdeSerialize};

use super::parse::MAX_TEXT;
use super::structure::Range;
use super::words::is_js_space;

/// What a node of the tree is.
#[derive(Debug)]
pub enum NodeData {
    Document,
    Doctype,
    Text(RefCell<StrTendril>),
    Comment(StrTendril),
    Element { name: QualName, attrs: RefCell<Vec<Attribute>>, template_contents: Option<Handle>, mathml_point: bool },
    ProcessingInstruction,
}

/// A node of a parsed document.
pub struct Node {
    parent: Cell<Option<Weak<Node>>>,
    children: RefCell<Vec<Handle>>,
    pub data: NodeData,
}

pub type Handle = Rc<Node>;

impl std::fmt::Debug for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Node").field("data", &self.data).field("children", &self.children).finish()
    }
}

impl Drop for Node {
    /// Without recursion, so a deeply nested mail can't overflow the stack.
    fn drop(&mut self) {
        let mut nodes = std::mem::take(&mut *self.children.borrow_mut());
        while let Some(node) = nodes.pop() {
            nodes.extend(std::mem::take(&mut *node.children.borrow_mut()));
        }
    }
}

fn new_node(data: NodeData) -> Handle {
    Rc::new(Node { parent: Cell::new(None), children: RefCell::new(Vec::new()), data })
}

fn new_text(text: &str) -> Handle {
    new_node(NodeData::Text(RefCell::new(StrTendril::from_slice(text))))
}

fn append(parent: &Handle, child: Handle) {
    child.parent.set(Some(Rc::downgrade(parent)));
    parent.children.borrow_mut().push(child);
}

fn parent_and_index(target: &Handle) -> Option<(Handle, usize)> {
    let weak = target.parent.take()?;
    target.parent.set(Some(weak.clone()));
    let parent = weak.upgrade()?;
    let index = parent.children.borrow().iter().position(|child| Rc::ptr_eq(child, target))?;
    Some((parent, index))
}

fn detach(target: &Handle) {
    if let Some((parent, index)) = parent_and_index(target) {
        parent.children.borrow_mut().remove(index);
        target.parent.set(None);
    }
}

fn push_text(parent: &Handle, text: &str) -> bool {
    if let Some(last) = parent.children.borrow().last()
        && let NodeData::Text(contents) = &last.data
    {
        contents.borrow_mut().push_slice(text);
        return true;
    }
    false
}

impl Node {
    /// The element's local name (`p`, `span`); `None` for anything but an element.
    pub fn tag(&self) -> Option<&str> {
        match &self.data {
            NodeData::Element { name, .. } => Some(&name.local),
            _ => None,
        }
    }

    /// An attribute's value.
    pub fn attr(&self, name: &str) -> Option<String> {
        match &self.data {
            NodeData::Element { attrs, .. } => {
                attrs.borrow().iter().find(|attr| &*attr.name.local == name).map(|attr| attr.value.to_string())
            }
            _ => None,
        }
    }

    pub fn has_attr(&self, name: &str) -> bool {
        self.attr(name).is_some()
    }

    /// Sets an attribute, in place when it is there, else at the end.
    pub fn set_attr(&self, name: &str, value: &str) {
        if let NodeData::Element { attrs, .. } = &self.data {
            let mut attrs = attrs.borrow_mut();
            match attrs.iter_mut().find(|attr| &*attr.name.local == name) {
                Some(attr) => attr.value = StrTendril::from_slice(value),
                None => attrs.push(Attribute {
                    name: QualName::new(None, ns!(), LocalName::from(name)),
                    value: StrTendril::from_slice(value),
                }),
            }
        }
    }

    pub fn remove_attr(&self, name: &str) {
        if let NodeData::Element { attrs, .. } = &self.data {
            attrs.borrow_mut().retain(|attr| &*attr.name.local != name);
        }
    }

    pub fn children(&self) -> Vec<Handle> {
        self.children.borrow().clone()
    }

    /// The text of a text node.
    pub fn text(&self) -> Option<String> {
        match &self.data {
            NodeData::Text(contents) => Some(contents.borrow().to_string()),
            _ => None,
        }
    }

    /// Every element below this node, in document order.
    pub fn descendants(&self) -> Vec<Handle> {
        let mut out = Vec::new();
        let mut stack: Vec<Handle> = self.children.borrow().iter().rev().cloned().collect();
        while let Some(node) = stack.pop() {
            stack.extend(node.children.borrow().iter().rev().cloned());
            if node.tag().is_some() {
                out.push(node);
            }
        }
        out
    }

    /// All text below this node, like `textContent`.
    pub fn text_content(&self) -> String {
        let mut out = String::new();
        let mut stack: Vec<Handle> = self.children.borrow().iter().rev().cloned().collect();
        while let Some(node) = stack.pop() {
            if let NodeData::Text(contents) = &node.data {
                out.push_str(&contents.borrow());
            }
            stack.extend(node.children.borrow().iter().rev().cloned());
        }
        out
    }

    /// The markup of the children, like `innerHTML`.
    pub fn inner_html(self: &Rc<Self>) -> String {
        let mut out = Vec::new();
        let opts = SerializeOpts {
            scripting_enabled: false,
            traversal_scope: TraversalScope::ChildrenOnly(None),
            create_missing_parent: false,
        };
        // Writing into a Vec doesn't fail.
        let _ = html5ever::serialize(&mut out, &Children(self.clone()), opts);
        String::from_utf8_lossy(&out).into_owned()
    }
}

/// A node whose children are serialized.
struct Children(Handle);

impl Serialize for Children {
    fn serialize<S: Serializer>(&self, serializer: &mut S, _scope: TraversalScope) -> io::Result<()> {
        enum Op {
            Open(Handle),
            Close(QualName),
        }
        let mut ops: VecDeque<Op> = self.0.children.borrow().iter().cloned().map(Op::Open).collect();
        while let Some(op) = ops.pop_front() {
            match op {
                Op::Open(node) => match &node.data {
                    NodeData::Element { name, attrs, .. } => {
                        serializer
                            .start_elem(name.clone(), attrs.borrow().iter().map(|at| (&at.name, &at.value[..])))?;
                        ops.push_front(Op::Close(name.clone()));
                        for child in node.children.borrow().iter().rev() {
                            ops.push_front(Op::Open(child.clone()));
                        }
                    }
                    NodeData::Text(contents) => serializer.write_text(&contents.borrow())?,
                    NodeData::Comment(contents) => serializer.write_comment(contents)?,
                    _ => {}
                },
                Op::Close(name) => serializer.end_elem(name)?,
            }
        }
        Ok(())
    }
}

/// Builds the tree while html5ever parses.
struct Sink {
    document: Handle,
}

impl TreeSink for Sink {
    type Handle = Handle;
    type Output = Handle;
    type ElemName<'a> = ExpandedName<'a>;

    fn finish(self) -> Handle {
        self.document
    }

    fn parse_error(&self, _msg: Cow<'static, str>) {}

    fn get_document(&self) -> Handle {
        self.document.clone()
    }

    fn elem_name<'a>(&'a self, target: &'a Handle) -> ExpandedName<'a> {
        match &target.data {
            NodeData::Element { name, .. } => name.expanded(),
            _ => unreachable!("html5ever only asks elements for their name"),
        }
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> Handle {
        new_node(NodeData::Element {
            name,
            attrs: RefCell::new(attrs),
            template_contents: flags.template.then(|| new_node(NodeData::Document)),
            mathml_point: flags.mathml_annotation_xml_integration_point,
        })
    }

    fn create_comment(&self, text: StrTendril) -> Handle {
        new_node(NodeData::Comment(text))
    }

    fn create_pi(&self, _target: StrTendril, _data: StrTendril) -> Handle {
        new_node(NodeData::ProcessingInstruction)
    }

    fn append(&self, parent: &Handle, child: NodeOrText<Handle>) {
        match child {
            NodeOrText::AppendText(text) => {
                if !push_text(parent, &text) {
                    append(parent, new_node(NodeData::Text(RefCell::new(text))));
                }
            }
            NodeOrText::AppendNode(node) => append(parent, node),
        }
    }

    fn append_based_on_parent_node(&self, element: &Handle, prev_element: &Handle, child: NodeOrText<Handle>) {
        let parent = element.parent.take();
        let has_parent = parent.is_some();
        element.parent.set(parent);
        if has_parent {
            self.append_before_sibling(element, child);
        } else {
            self.append(prev_element, child);
        }
    }

    fn append_doctype_to_document(&self, _name: StrTendril, _public_id: StrTendril, _system_id: StrTendril) {
        append(&self.document, new_node(NodeData::Doctype));
    }

    fn get_template_contents(&self, target: &Handle) -> Handle {
        match &target.data {
            NodeData::Element { template_contents: Some(contents), .. } => contents.clone(),
            _ => unreachable!("html5ever only asks templates for their contents"),
        }
    }

    fn same_node(&self, x: &Handle, y: &Handle) -> bool {
        Rc::ptr_eq(x, y)
    }

    fn set_quirks_mode(&self, _mode: QuirksMode) {}

    fn append_before_sibling(&self, sibling: &Handle, child: NodeOrText<Handle>) {
        let Some((parent, index)) = parent_and_index(sibling) else { return };
        let node = match child {
            NodeOrText::AppendText(text) => {
                if index > 0
                    && let NodeData::Text(contents) = &parent.children.borrow()[index - 1].data
                {
                    contents.borrow_mut().push_tendril(&text);
                    return;
                }
                new_node(NodeData::Text(RefCell::new(text)))
            }
            NodeOrText::AppendNode(node) => node,
        };
        detach(&node);
        node.parent.set(Some(Rc::downgrade(&parent)));
        parent.children.borrow_mut().insert(index, node);
    }

    fn add_attrs_if_missing(&self, target: &Handle, new: Vec<Attribute>) {
        if let NodeData::Element { attrs, .. } = &target.data {
            let mut attrs = attrs.borrow_mut();
            for attr in new {
                if !attrs.iter().any(|known| known.name == attr.name) {
                    attrs.push(attr);
                }
            }
        }
    }

    fn remove_from_parent(&self, target: &Handle) {
        detach(target);
    }

    fn reparent_children(&self, node: &Handle, new_parent: &Handle) {
        let children = std::mem::take(&mut *node.children.borrow_mut());
        for child in &children {
            child.parent.set(Some(Rc::downgrade(new_parent)));
        }
        new_parent.children.borrow_mut().extend(children);
    }

    fn is_mathml_annotation_xml_integration_point(&self, target: &Handle) -> bool {
        matches!(&target.data, NodeData::Element { mathml_point: true, .. })
    }
}

/// A parsed body. Holds the whole document, so the body's ancestors stay alive with it.
pub struct Body {
    _document: Handle,
    body: Handle,
}

impl std::ops::Deref for Body {
    type Target = Handle;

    fn deref(&self) -> &Handle {
        &self.body
    }
}

/// The body of an inert document holding `html`; nothing in it loads or runs.
pub fn parse_body(html: &str) -> Body {
    let opts = ParseOpts {
        tree_builder: TreeBuilderOpts { scripting_enabled: false, ..Default::default() },
        ..Default::default()
    };
    let sink = Sink { document: new_node(NodeData::Document) };
    let document =
        html5ever::parse_document(sink, opts).one(format!("<!doctype html><html><body>{html}</body></html>"));
    let element = |parent: &Handle, tag: &str| parent.children().into_iter().find(|node| node.tag() == Some(tag));
    let body = element(&document, "html").and_then(|html| element(&html, "body")).unwrap_or_else(|| {
        // A document always gets a body; this only keeps the type honest.
        let body = new_node(NodeData::Element {
            name: QualName::new(None, ns!(html), local_name!("body")),
            attrs: RefCell::new(Vec::new()),
            template_contents: None,
            mathml_point: false,
        });
        append(&document, body.clone());
        body
    });
    Body { _document: document, body }
}

/// A text node's part of the collected text.
#[derive(Debug, Clone)]
pub struct TextPiece {
    pub node: Handle,
    /// Where the node's text sits in the collected text (bytes); `to` exclusive.
    pub from: usize,
    pub to: usize,
    /// For each collected byte, where the character it comes from starts in the node; `None` when
    /// they are the same.
    pub offsets: Option<Vec<usize>>,
    /// Inside a link: clicking it opens the link, so it isn't marked.
    pub linked: bool,
}

/// The visible text of a body.
#[derive(Debug, Clone, Default)]
pub struct CollectedText {
    pub text: String,
    pub pieces: Vec<TextPiece>,
    /// Quoted replies and signatures, by their markup.
    pub excluded: Vec<Range>,
}

const SKIPPED: &[&str] = &[
    "style", "script", "title", "head", "template", "noscript", "svg", "math", "img", "video", "audio", "object",
    "iframe",
];
const BLOCKS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "br",
    "caption",
    "center",
    "dd",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "li",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "table",
    "tbody",
    "tfoot",
    "thead",
    "tr",
    "ul",
];
const HIDDEN_CLASSES: &[&str] = &[
    "preheader",
    "preview-text",
    "previewtext",
    "preview",
    "mcnpreviewtext",
    "hidden",
    "hide",
    "visually-hidden",
    "sr-only",
    "mso-hide",
];
const QUOTE_CLASSES: &[&str] = &["gmail_quote", "gmail_extra", "moz-cite-prefix", "yahoo_quoted", "protonmail_quote"];
const QUOTE_IDS: &[&str] = &["divrplyfwdmsg", "appendonsend", "mail-editor-reference-message-container"];
const SIGNATURE_CLASSES: &[&str] = &["gmail_signature", "moz-signature", "signature"];
const SIGNATURE_IDS: &[&str] = &["signature", "divtagdefaultwrapper-signature"];
const MAX_DEPTH: usize = 256;

fn trim(text: &str) -> &str {
    text.trim_matches(is_js_space)
}

/// The declarations of a `style` attribute, names and values lower case.
fn style_of(node: &Node) -> Vec<(String, String)> {
    let Some(raw) = node.attr("style") else { return Vec::new() };
    let raw = &raw[..raw.floor_char_boundary(4000)];
    let mut style: Vec<(String, String)> = Vec::new();
    for declaration in raw.split(';') {
        let Some((name, value)) = declaration.split_once(':') else { continue };
        let lower = value.to_ascii_lowercase();
        let value = match lower.find("!important") {
            Some(at) => format!("{}{}", &value[..at], &value[at + "!important".len()..]),
            None => value.to_string(),
        };
        let name = trim(name).to_lowercase();
        let value = trim(&value).to_lowercase();
        // Later declarations win, like a Map's set.
        match style.iter_mut().find(|(known, _)| *known == name) {
            Some(entry) => entry.1 = value,
            None => style.push((name, value)),
        }
    }
    style
}

fn get<'a>(style: &'a [(String, String)], name: &str) -> Option<&'a str> {
    style.iter().find(|(known, _)| known == name).map(|(_, value)| value.as_str())
}

/// `0`, `0px`, `.0em`, `0%` … (and an empty value).
fn is_zero(value: Option<&str>) -> bool {
    let Some(value) = value else { return false };
    let number = ["px", "pt", "em", "rem", "%"].iter().find_map(|unit| value.strip_suffix(unit)).unwrap_or(value);
    let number = number.trim_start_matches('0');
    let number = number.strip_prefix('.').unwrap_or(number);
    number.bytes().all(|b| b == b'0')
}

/// `1px`, `.5pt` …: too small to read.
fn is_tiny(value: &str) -> bool {
    let Some(number) = value.strip_suffix("px").or_else(|| value.strip_suffix("pt")) else { return false };
    if number == "1" {
        return true;
    }
    let fraction = number.strip_prefix("0.").or_else(|| number.strip_prefix('.'));
    fraction.is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

fn classes(node: &Node) -> Vec<String> {
    node.attr("class").unwrap_or_default().to_lowercase().split(is_js_space).map(str::to_string).collect()
}

/// What a reader never sees: hidden by attribute, style or a class the mail's own CSS hides.
fn is_hidden(node: &Node, style: &[(String, String)]) -> bool {
    if node.has_attr("hidden") || node.attr("aria-hidden").as_deref() == Some("true") {
        return true;
    }
    if get(style, "display") == Some("none")
        || get(style, "visibility") == Some("hidden")
        || get(style, "mso-hide") == Some("all")
    {
        return true;
    }
    if is_zero(get(style, "opacity")) {
        return true;
    }
    if let Some(size) = get(style, "font-size")
        && (is_zero(Some(size)) || is_tiny(size))
    {
        return true;
    }
    if is_zero(get(style, "max-height")) || is_zero(get(style, "max-width")) {
        return true;
    }
    if (is_zero(get(style, "height")) || is_zero(get(style, "width"))) && get(style, "overflow") == Some("hidden") {
        return true;
    }
    classes(node).iter().any(|name| HIDDEN_CLASSES.contains(&name.as_str()))
}

fn id_of(node: &Node) -> String {
    node.attr("id").unwrap_or_default().to_lowercase()
}

fn is_quote(node: &Node, forward: bool) -> bool {
    if forward {
        return false;
    }
    node.tag() == Some("blockquote")
        || classes(node).iter().any(|name| QUOTE_CLASSES.contains(&name.as_str()))
        || QUOTE_IDS.contains(&id_of(node).as_str())
}

fn is_signature(node: &Node) -> bool {
    classes(node).iter().any(|name| SIGNATURE_CLASSES.contains(&name.as_str()))
        || SIGNATURE_IDS.contains(&id_of(node).as_str())
}

struct Collector {
    forward: bool,
    out: CollectedText,
}

impl Collector {
    fn ends_in_space(&self) -> bool {
        self.out.text.chars().next_back().is_none_or(is_js_space)
    }

    fn break_line(&mut self) {
        if !self.out.text.is_empty() && !self.out.text.ends_with('\n') {
            self.out.text.push('\n');
        }
    }

    fn visit(&mut self, node: &Handle, depth: usize, linked: bool, pre: bool) {
        if self.out.text.len() > MAX_TEXT || depth > MAX_DEPTH {
            return;
        }
        if let NodeData::Text(contents) = &node.data {
            let contents = contents.borrow();
            // Past the cap nothing is read anyway; a huge text node shouldn't be walked to its end.
            let data = &contents[..contents.floor_char_boundary(MAX_TEXT + 1 - self.out.text.len())];
            let from = self.out.text.len();
            if pre {
                self.out.pieces.push(TextPiece {
                    node: node.clone(),
                    from,
                    to: from + data.len(),
                    offsets: None,
                    linked,
                });
                self.out.text.push_str(data);
                return;
            }
            let mut out = String::new();
            let mut offsets = Vec::new();
            let mut space = self.ends_in_space();
            for (index, c) in data.char_indices() {
                if is_js_space(c) {
                    if space {
                        continue;
                    }
                    out.push(' ');
                    offsets.push(index);
                    space = true;
                } else {
                    out.push(c);
                    offsets.extend(std::iter::repeat_n(index, c.len_utf8()));
                    space = false;
                }
            }
            if out.is_empty() {
                return;
            }
            self.out.pieces.push(TextPiece {
                node: node.clone(),
                from,
                to: from + out.len(),
                offsets: Some(offsets),
                linked,
            });
            self.out.text.push_str(&out);
            return;
        }
        let Some(name) = node.tag() else { return };
        if SKIPPED.contains(&name) {
            return;
        }
        let style = style_of(node);
        if is_hidden(node, &style) {
            return;
        }
        if name == "br" {
            self.out.text.push('\n');
            return;
        }
        let block = BLOCKS.contains(&name);
        let cell = name == "td" || name == "th";
        if block {
            self.break_line();
        } else if cell && !self.ends_in_space() {
            self.out.text.push(' ');
        }
        let start = self.out.text.len();
        let in_pre = pre || name == "pre" || get(&style, "white-space").is_some_and(|value| value.starts_with("pre"));
        let in_link = linked || (name == "a" && node.has_attr("href"));
        for child in node.children() {
            self.visit(&child, depth + 1, in_link, in_pre);
        }
        if block {
            self.break_line();
        } else if cell && !self.ends_in_space() {
            self.out.text.push(' ');
        }
        if self.out.text.len() > start && (is_quote(node, self.forward) || is_signature(node)) {
            self.out.excluded.push((start, self.out.text.len()));
        }
    }
}

/// Reads the visible text below `root`. `forward`: the mail forwards another; quotes are its content.
pub fn collect_text(root: &Handle, forward: bool) -> CollectedText {
    let mut collector = Collector { forward, out: CollectedText::default() };
    for child in root.children() {
        collector.visit(&child, 0, false, false);
    }
    collector.out
}

/// A hit to mark in the text the reader shows.
#[derive(Debug, Clone, PartialEq, Eq, SerdeSerialize, Deserialize)]
pub struct Mark {
    /// Where in the collected text (bytes), `to` exclusive.
    pub from: usize,
    pub to: usize,
    /// Which hit, for the click.
    pub index: usize,
    /// What a screen reader says for it.
    pub label: String,
}

/// Where collected byte `local` of a piece starts in its node, and where the character ends.
fn node_span(piece: &TextPiece, data: &str, local: usize) -> (usize, usize) {
    let start = match &piece.offsets {
        Some(offsets) => offsets.get(local).copied().unwrap_or(data.len()),
        None => local,
    };
    let end = data.get(start..).and_then(|rest| rest.chars().next()).map_or(start, |c| start + c.len_utf8());
    (start, end)
}

fn span_for(mark: &Mark, text: &str) -> Handle {
    let span = new_node(NodeData::Element {
        name: QualName::new(None, ns!(html), local_name!("span")),
        attrs: RefCell::new(Vec::new()),
        template_contents: None,
        mathml_point: false,
    });
    span.set_attr("class", "uwu-date");
    span.set_attr("data-uwu-date", &mark.index.to_string());
    append(&span, new_text(text));
    span
}

/// A part of a mark in one text node: its byte range there and the mark.
type Part<'a> = (usize, usize, &'a Mark);

/// Wraps each hit in `<span class="uwu-date" data-uwu-date="index">`; the first piece of each can
/// take the focus and is announced as a button. Nothing inside a link: that click is the link's.
pub fn mark_text(root: &Handle, collected: &CollectedText, marks: &[Mark]) {
    let mut by_node: Vec<(Handle, Vec<Part<'_>>)> = Vec::new();
    for mark in marks {
        for piece in &collected.pieces {
            if piece.to <= mark.from || piece.from >= mark.to || piece.linked {
                continue;
            }
            let local_from = mark.from.max(piece.from) - piece.from;
            let local_to = mark.to.min(piece.to) - piece.from;
            if local_to <= local_from {
                continue;
            }
            let Some(data) = piece.node.text() else { continue };
            let (start, _) = node_span(piece, &data, local_from);
            let (_, end) = node_span(piece, &data, local_to - 1);
            match by_node.iter_mut().find(|(node, _)| Rc::ptr_eq(node, &piece.node)) {
                Some((_, parts)) => parts.push((start, end, mark)),
                None => by_node.push((piece.node.clone(), vec![(start, end, mark)])),
            }
        }
    }
    for (node, mut parts) in by_node {
        let NodeData::Text(contents) = &node.data else { continue };
        let data = contents.borrow().to_string();
        let Some((parent, index)) = parent_and_index(&node) else { continue };
        // From the end, so splitting never moves the offsets still to come.
        parts.sort_by_key(|part| std::cmp::Reverse(part.0));
        let mut limit = data.len();
        let mut after: Vec<Handle> = Vec::new();
        for (start, end, mark) in parts {
            if end > limit || start >= end || !data.is_char_boundary(start) || !data.is_char_boundary(end) {
                continue;
            }
            if end < limit {
                after.push(new_text(&data[end..limit]));
            }
            after.push(span_for(mark, &data[start..end]));
            limit = start;
        }
        *contents.borrow_mut() = StrTendril::from_slice(&data[..limit]);
        let mut children = parent.children.borrow_mut();
        for (offset, new) in after.into_iter().rev().enumerate() {
            new.parent.set(Some(Rc::downgrade(&parent)));
            children.insert(index + 1 + offset, new);
        }
    }
    let elements = root.descendants();
    for mark in marks {
        let index = mark.index.to_string();
        let Some(first) = elements.iter().find(|node| node.attr("data-uwu-date").as_deref() == Some(index.as_str()))
        else {
            continue;
        };
        first.set_attr("tabindex", "0");
        first.set_attr("role", "button");
        first.set_attr("aria-haspopup", "dialog");
        first.set_attr("aria-label", &mark.label);
    }
}
