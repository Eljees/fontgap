//! Reads the texts that people see out of translation and subtitle files.

use std::path::Path;

/// One text and where it is: a line, and the key if the file has keys.
#[derive(Debug, PartialEq, Clone)]
pub struct Text {
    pub line: usize,
    pub key: String,
    pub text: String,
}

fn text(line: usize, key: &str, value: impl Into<String>) -> Text {
    Text { line, key: key.into(), text: value.into() }
}

/// The endings that are read when a folder is given.
pub const KNOWN: &[&str] = &[
    "json", "arb", "po", "pot", "strings", "xml", "resx", "xlf", "xliff", "csv", "tsv", "srt", "vtt", "ass", "ssa", "sbv", "properties", "ftl",
    "yaml", "yml", "ini", "lang", "txt",
];

pub fn read(path: &Path, bytes: &[u8]) -> Result<Vec<Text>, String> {
    let all = decode(bytes)?;
    let kind = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match kind.as_str() {
        "json" | "arb" => json(&all),
        "po" | "pot" => Ok(po(&all)),
        "strings" => Ok(strings(&all)),
        "xml" | "resx" | "xlf" | "xliff" => Ok(xml(&all, matches!(kind.as_str(), "xlf" | "xliff"))),
        "csv" => table(&all, if all.lines().next().is_some_and(|l| l.matches(';').count() > l.matches(',').count()) { b';' } else { b',' }),
        "tsv" => table(&all, b'\t'),
        "srt" | "vtt" | "sbv" => Ok(subtitles(&all)),
        "ass" | "ssa" => Ok(ass(&all)),
        "properties" | "ftl" | "ini" | "lang" => Ok(pairs(&all, &['='])),
        "yaml" | "yml" => Ok(pairs(&all, &[':'])),
        _ => Ok(all.lines().enumerate().map(|(i, l)| text(i + 1, "", l)).collect()),
    }
}

fn decode(bytes: &[u8]) -> Result<String, String> {
    let wide = |big: bool| {
        let units = bytes[2..].chunks_exact(2).map(|p| if big { u16::from_be_bytes([p[0], p[1]]) } else { u16::from_le_bytes([p[0], p[1]]) });
        char::decode_utf16(units).collect::<Result<String, _>>().map_err(|_| "is broken UTF-16".to_string())
    };
    match bytes {
        [0xff, 0xfe, ..] => wide(false),
        [0xfe, 0xff, ..] => wide(true),
        _ => {
            let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
            String::from_utf8(bytes.to_vec()).map_err(|e| {
                let line = bytes[..e.utf8_error().valid_up_to()].iter().filter(|b| **b == b'\n').count() + 1;
                format!("is not UTF-8 (line {line}). Save it as UTF-8, or its letters come out wrong everywhere")
            })
        }
    }
}

fn json(all: &str) -> Result<Vec<Text>, String> {
    use serde_json::Value;
    fn walk(v: &Value, key: &str, out: &mut Vec<Text>) {
        match v {
            Value::String(s) => out.push(text(0, key, s.as_str())),
            Value::Array(a) => a.iter().enumerate().for_each(|(i, v)| walk(v, &format!("{key}[{i}]"), out)),
            Value::Object(o) => {
                for (k, v) in o {
                    // In .arb files, @name explains name to the translator
                    if !k.starts_with('@') {
                        walk(v, &if key.is_empty() { k.clone() } else { format!("{key}.{k}") }, out)
                    }
                }
            }
            _ => {}
        }
    }
    let value = serde_json::from_str(all).map_err(|e| format!("is not valid JSON: {e}"))?;
    let mut out = vec![];
    walk(&value, "", &mut out);
    Ok(out)
}

/// \n, \", \u00e7 and the like
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s.chars();
    while let Some(c) = rest.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match rest.next() {
            Some('n' | 'r' | 't') => out.push(' '),
            Some(u @ ('u' | 'U')) => {
                let hex: String = rest.clone().take(if u == 'u' { 4 } else { 8 }).collect();
                // Apple writes \U with four digits
                let hex = if u == 'U' && u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).is_none() { hex.chars().take(4).collect() } else { hex };
                match u32::from_str_radix(&hex, 16) {
                    Ok(n) => {
                        rest.nth(hex.chars().count() - 1);
                        out.extend(char::from_u32(n));
                    }
                    Err(_) => out.push(u),
                }
            }
            Some(c) => out.push(c),
            None => {}
        }
    }
    out
}

/// The part of a line between its first and last quotation mark
fn quoted(line: &str) -> Option<&str> {
    let (a, b) = (line.find('"')?, line.rfind('"')?);
    (a < b).then(|| &line[a + 1..b])
}

fn po(all: &str) -> Vec<Text> {
    let mut out: Vec<Text> = vec![];
    let (mut key, mut state) = (String::new(), ' ');
    for (i, line) in all.lines().enumerate() {
        let line = line.trim();
        let part = quoted(line).map(unescape).unwrap_or_default();
        if line.starts_with("msgid_plural") || line.starts_with("msgctxt") || line.starts_with('#') {
            state = ' ';
        } else if line.starts_with("msgid") {
            key = part;
            state = 'k';
        } else if line.starts_with("msgstr") {
            out.push(text(i + 1, &key, part));
            state = 't';
        } else if line.starts_with('"') {
            match (state, out.last_mut()) {
                ('k', _) => key.push_str(&part),
                ('t', Some(last)) => last.text.push_str(&part),
                _ => {}
            }
        }
    }
    // The first one, without a key, is about the file
    out.retain(|t| !t.key.is_empty() && !t.text.is_empty());
    out
}

fn strings(all: &str) -> Vec<Text> {
    let mut out = vec![];
    for (i, line) in all.lines().enumerate() {
        let line = line.trim();
        if !line.starts_with('"') {
            continue;
        }
        if let Some((k, v)) = line.split_once("\" =").or_else(|| line.split_once("\"=")) {
            if let Some(v) = quoted(v) {
                out.push(text(i + 1, &k[1..], unescape(v)));
            }
        }
    }
    out
}

fn entities(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').filter(|e| *e < 12);
        let c = end.and_then(|e| match &rest[1..e] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            n => n.strip_prefix("#x").or(n.strip_prefix("#X")).map(|h| u32::from_str_radix(h, 16)).or(n.strip_prefix('#').map(str::parse)).and_then(|n| char::from_u32(n.ok()?)),
        });
        match (c, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// Texts between tags. The nearest name="..." or id="..." is the key.
fn xml(all: &str, only_target: bool) -> Vec<Text> {
    let mut out = vec![];
    let (mut key, mut at, mut line, mut target) = (String::new(), 0, 1, false);
    let bytes = all.as_bytes();
    while at < bytes.len() {
        let rest = &all[at..];
        let len;
        if rest.starts_with("<!--") {
            len = rest.find("-->").map_or(rest.len(), |e| e + 3);
        } else if let Some(data) = rest.strip_prefix("<![CDATA[") {
            len = rest.find("]]>").map_or(rest.len(), |e| e + 3);
            if !only_target || target {
                out.push(text(line, &key, data.split("]]>").next().unwrap_or("")));
            }
        } else if rest.starts_with('<') {
            len = rest.find('>').map_or(rest.len(), |e| e + 1);
            let tag = &rest[..len];
            for name in [" name=\"", " id=\""] {
                if let Some(i) = tag.find(name) {
                    key = tag[i + name.len()..].split('"').next().unwrap_or("").into();
                }
            }
            if tag.starts_with("<target") {
                target = !tag.ends_with("/>");
            } else if tag.starts_with("</target") {
                target = false;
            }
        } else {
            len = rest.find('<').unwrap_or(rest.len());
            let inside = &rest[..len];
            if !inside.trim().is_empty() && (!only_target || target) {
                let before = inside.len() - inside.trim_start().len();
                out.push(text(line + inside[..before].matches('\n').count(), &key, unescape(&entities(inside.trim()))));
            }
        }
        line += rest[..len].matches('\n').count();
        at += len;
    }
    out
}

/// The first column has the keys, the first row the languages
fn table(all: &str, sign: u8) -> Result<Vec<Text>, String> {
    let mut reader = csv::ReaderBuilder::new().delimiter(sign).has_headers(false).flexible(true).from_reader(all.as_bytes());
    let mut out = vec![];
    let mut head: Vec<String> = vec![];
    for row in reader.records() {
        let row = row.map_err(|e| format!("is not a table that can be read: {e}"))?;
        let line = row.position().map_or(0, |p| p.line() as usize);
        if head.is_empty() {
            head = row.iter().map(String::from).collect();
            if head.len() > 1 {
                continue;
            }
        }
        for (i, cell) in row.iter().enumerate().skip(usize::from(row.len() > 1)) {
            let key = match head.get(i) {
                Some(h) if row.len() > 1 => format!("{} ({h})", &row[0]),
                _ => String::new(),
            };
            out.push(text(line, &key, cell));
        }
    }
    Ok(out)
}

fn without_tags(line: &str, open: char, close: char) -> String {
    let (mut out, mut rest) = (String::new(), line);
    while let Some(a) = rest.find(open) {
        let Some(b) = rest[a..].find(close) else { break };
        out.push_str(&rest[..a]);
        rest = &rest[a + b + close.len_utf8()..];
    }
    out + rest
}

fn subtitles(all: &str) -> Vec<Text> {
    let mut out = vec![];
    for (i, line) in all.lines().enumerate() {
        let l = line.trim();
        let time = l.contains("-->") || (l.starts_with(|c: char| c.is_ascii_digit()) && l.contains(':') && l.chars().all(|c| c.is_ascii_digit() || ":.,".contains(c)));
        if l.is_empty() || time || l.chars().all(|c| c.is_ascii_digit()) || l.starts_with("WEBVTT") {
            continue;
        }
        out.push(text(i + 1, "", entities(&without_tags(&without_tags(l, '{', '}'), '<', '>'))));
    }
    out
}

fn ass(all: &str) -> Vec<Text> {
    let mut out = vec![];
    for (i, line) in all.lines().enumerate() {
        if let Some(l) = line.strip_prefix("Dialogue:") {
            let t = l.splitn(10, ',').nth(9).unwrap_or("");
            out.push(text(i + 1, "", without_tags(t, '{', '}').replace("\\N", " ").replace("\\n", " ").replace("\\h", "\u{a0}")));
        }
    }
    out
}

fn pairs(all: &str, signs: &[char]) -> Vec<Text> {
    let mut out: Vec<Text> = vec![];
    for (i, line) in all.lines().enumerate() {
        let l = line.trim();
        if l.is_empty() || l.starts_with(['#', '!', ';', '[']) {
            continue;
        }
        match l.split_once(signs) {
            Some((k, v)) if !line.starts_with([' ', '\t']) || signs == [':'] => out.push(text(i + 1, k.trim(), unescape(v.trim()))),
            _ => out.push(text(i + 1, "", unescape(l))),
        }
    }
    out
}
