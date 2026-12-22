//! A small editable XML tree.
//!
//! Parsing is roxmltree's (strict, no DTD unless asked for); this adds what
//! it does not do: changing the tree and writing it back. The output keeps
//! the text between elements, so a libvirt domain comes out looking as it
//! went in, minus comments.

use std::collections::BTreeMap;

/// A name with its namespace URI ("" = none).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
    pub ns: String,
    pub local: String,
}

impl From<&str> for Name {
    fn from(s: &str) -> Name {
        Name { ns: String::new(), local: s.to_string() }
    }
}

pub fn qn(ns: &str, local: &str) -> Name {
    Name { ns: ns.to_string(), local: local.to_string() }
}

#[derive(Clone, Debug)]
pub struct El {
    pub name: Name,
    pub attrs: Vec<(Name, String)>,
    /// before the first child
    pub text: String,
    /// after this element, inside its parent
    pub tail: String,
    pub kids: Vec<El>,
}

pub const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

impl El {
    pub fn new(name: impl Into<Name>) -> El {
        El { name: name.into(), attrs: Vec::new(), text: String::new(), tail: String::new(), kids: Vec::new() }
    }

    pub fn with(mut self, attrs: &[(&str, &str)]) -> El {
        for (k, v) in attrs {
            self.set(k, v);
        }
        self
    }

    pub fn parse(src: &str, allow_dtd: bool) -> Result<El, String> {
        let opt = roxmltree::ParsingOptions { allow_dtd, ..Default::default() };
        let doc = roxmltree::Document::parse_with_options(src, opt).map_err(|e| e.to_string())?;
        Ok(convert(doc.root_element()))
    }

    pub fn is(&self, tag: &str) -> bool {
        self.name.ns.is_empty() && self.name.local == tag
    }

    pub fn get(&self, k: &str) -> Option<&str> {
        self.attr(&Name::from(k))
    }

    /// An attribute, "" when it is not there.
    pub fn at(&self, k: &str) -> &str {
        self.get(k).unwrap_or("")
    }

    pub fn attr(&self, k: &Name) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == *k).map(|a| a.1.as_str())
    }

    pub fn set(&mut self, k: &str, v: &str) {
        self.set_name(k.into(), v)
    }

    pub fn set_name(&mut self, k: Name, v: &str) {
        match self.attrs.iter_mut().find(|a| a.0 == k) {
            Some(a) => a.1 = v.to_string(),
            None => self.attrs.push((k, v.to_string())),
        }
    }

    pub fn unset(&mut self, k: &str) {
        self.attrs.retain(|a| a.0 != Name::from(k));
    }

    pub fn find(&self, tag: &str) -> Option<&El> {
        self.kids.iter().find(|e| e.is(tag))
    }

    pub fn find_mut(&mut self, tag: &str) -> Option<&mut El> {
        self.kids.iter_mut().find(|e| e.is(tag))
    }

    pub fn find_all<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = &'a El> + 'a {
        self.kids.iter().filter(move |e| e.is(tag))
    }

    pub fn find_all_mut<'a>(&'a mut self, tag: &'a str) -> impl Iterator<Item = &'a mut El> + 'a {
        self.kids.iter_mut().filter(move |e| e.is(tag))
    }

    pub fn has(&self, tag: &str) -> bool {
        self.find(tag).is_some()
    }

    /// The child `tag`, created at the end when there is none.
    pub fn ensure(&mut self, tag: &str) -> &mut El {
        self.ensure_name(tag.into())
    }

    pub fn ensure_name(&mut self, name: Name) -> &mut El {
        let i = match self.kids.iter().position(|e| e.name == name) {
            Some(i) => i,
            None => {
                self.kids.push(El::new(name));
                self.kids.len() - 1
            }
        };
        &mut self.kids[i]
    }

    pub fn push(&mut self, e: El) -> &mut El {
        self.kids.push(e);
        self.kids.last_mut().unwrap()
    }

    /// Remove the children that match (and the text after each).
    pub fn remove_if(&mut self, f: impl Fn(&El) -> bool) {
        self.kids.retain(|e| !f(e));
    }

    pub fn remove_all(&mut self, tag: &str) {
        self.remove_if(|e| e.is(tag));
    }

    /// Text of a child, trimmed, "" without it.
    pub fn child_text(&self, tag: &str) -> String {
        self.find(tag).map(|e| e.text.trim().to_string()).unwrap_or_default()
    }

    pub fn text_of(&self, name: &Name) -> Option<&str> {
        self.kids.iter().find(|e| e.name == *name).map(|e| e.text.as_str())
    }

    /// This element and everything below it, in document order.
    pub fn walk<'a>(&'a self, out: &mut Vec<&'a El>) {
        out.push(self);
        for k in &self.kids {
            k.walk(out);
        }
    }

    pub fn all(&self) -> Vec<&El> {
        let mut v = Vec::new();
        self.walk(&mut v);
        v
    }

    /// Serialise. `prefixes` gives the prefix of each namespace URI ("" = the
    /// default namespace); one that is not listed gets ns0, ns1…
    pub fn write(&self, prefixes: &[(&str, &str)]) -> String {
        let mut used: BTreeMap<String, String> = BTreeMap::new(); // uri -> prefix
        let mut add = |ns: &str| {
            if ns.is_empty() || ns == XML_NS || used.contains_key(ns) {
                return;
            }
            let p = match prefixes.iter().find(|p| p.0 == ns) {
                Some(p) => p.1.to_string(),
                None => format!("ns{}", used.len()),
            };
            used.insert(ns.to_string(), p);
        };
        for e in self.all() {
            add(&e.name.ns);
            for a in &e.attrs {
                add(&a.0.ns);
            }
        }
        let mut o = String::new();
        self.emit(&mut o, &used, true);
        o
    }

    fn emit(&self, o: &mut String, ns: &BTreeMap<String, String>, root: bool) {
        let tag = qname(&self.name, ns);
        o.push('<');
        o.push_str(&tag);
        if root {
            let mut l: Vec<_> = ns.iter().collect();
            l.sort_by(|a, b| a.1.cmp(b.1));
            for (uri, p) in l {
                o.push_str(if p.is_empty() { " xmlns" } else { " xmlns:" });
                o.push_str(p);
                o.push_str("=\"");
                esc_attr(o, uri);
                o.push('"');
            }
        }
        for (k, v) in &self.attrs {
            o.push(' ');
            o.push_str(&qname(k, ns));
            o.push_str("=\"");
            esc_attr(o, v);
            o.push('"');
        }
        if self.text.is_empty() && self.kids.is_empty() {
            o.push_str(" />");
        } else {
            o.push('>');
            esc_text(o, &self.text);
            for k in &self.kids {
                k.emit(o, ns, false);
            }
            o.push_str("</");
            o.push_str(&tag);
            o.push('>');
        }
        esc_text(o, &self.tail);
    }
}

fn qname(n: &Name, ns: &BTreeMap<String, String>) -> String {
    if n.ns == XML_NS {
        return format!("xml:{}", n.local);
    }
    match ns.get(&n.ns) {
        Some(p) if !p.is_empty() => format!("{p}:{}", n.local),
        _ => n.local.clone(),
    }
}

pub fn esc_text(o: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            c => o.push(c),
        }
    }
}

pub fn esc_attr(o: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\r' => o.push_str("&#13;"),
            '\n' => o.push_str("&#10;"),
            '\t' => o.push_str("&#09;"),
            c => o.push(c),
        }
    }
}

fn convert(n: roxmltree::Node) -> El {
    let mut e = El::new(qn(n.tag_name().namespace().unwrap_or(""), n.tag_name().name()));
    for a in n.attributes() {
        e.attrs.push((qn(a.namespace().unwrap_or(""), a.name()), a.value().to_string()));
    }
    for c in n.children() {
        if c.is_element() {
            e.kids.push(convert(c));
        } else if c.is_text() {
            let t = c.text().unwrap_or("");
            match e.kids.last_mut() {
                Some(k) => k.tail.push_str(t),
                None => e.text.push_str(t),
            }
        }
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let src = "<a x=\"1 &amp; &quot;2&quot;\">\n  <b />\n  t&lt;<c>é</c>\n</a>";
        assert_eq!(El::parse(src, false).unwrap().write(&[]), src);
    }

    #[test]
    fn namespaces_are_declared_once_at_the_root() {
        let e = El::parse("<d><m><v:vm xmlns:v=\"urn:x\" os=\"l\"/></m></d>", false).unwrap();
        assert_eq!(
            e.write(&[("urn:x", "vexyon")]),
            "<d xmlns:vexyon=\"urn:x\"><m><vexyon:vm os=\"l\" /></m></d>"
        );
    }

    #[test]
    fn a_dtd_is_refused_unless_asked_for() {
        assert!(El::parse("<!DOCTYPE a [<!ENTITY x 'y'>]><a>&x;</a>", false).is_err());
    }
}
