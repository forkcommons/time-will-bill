//! A small XML writer: escapes text and attributes and writes the declaration once.

pub struct Xml {
    out: String,
}

fn escape(text: &str) -> String {
    let mut s = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => s.push_str("&amp;"),
            '<' => s.push_str("&lt;"),
            '>' => s.push_str("&gt;"),
            '"' => s.push_str("&quot;"),
            _ => s.push(c),
        }
    }
    s
}

impl Xml {
    pub fn new() -> Xml {
        Xml {
            out: String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"),
        }
    }

    pub fn open(&mut self, tag: &str, attrs: &[(&str, &str)]) -> &mut Self {
        self.out.push('<');
        self.out.push_str(tag);
        for (name, value) in attrs {
            self.out.push(' ');
            self.out.push_str(name);
            self.out.push_str("=\"");
            self.out.push_str(&escape(value));
            self.out.push('"');
        }
        self.out.push('>');
        self
    }

    pub fn close(&mut self, tag: &str) -> &mut Self {
        self.out.push_str("</");
        self.out.push_str(tag);
        self.out.push('>');
        self
    }

    /// `<tag>text</tag>`; empty text becomes a closed empty element? The old writer wrote the text as it was.
    pub fn leaf(&mut self, tag: &str, text: &str, attrs: &[(&str, &str)]) -> &mut Self {
        self.open(tag, attrs);
        self.out.push_str(&escape(text));
        self.close(tag)
    }

    pub fn leaf_opt(&mut self, tag: &str, text: Option<&str>, attrs: &[(&str, &str)]) -> &mut Self {
        if let Some(value) = text {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                self.leaf(tag, trimmed, attrs);
            }
        }
        self
    }

    pub fn text(&mut self, text: &str) -> &mut Self {
        self.out.push_str(&escape(text));
        self
    }

    pub fn finish(self) -> String {
        self.out
    }
}

impl Default for Xml {
    fn default() -> Self {
        Xml::new()
    }
}
