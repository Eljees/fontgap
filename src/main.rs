use std::collections::{BTreeMap, BTreeSet};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use unicode_normalization::UnicodeNormalization;

mod font;
mod text;

use font::{Font, Has};

const HELP: &str = "\
fontgap finds the characters that your font cannot show.

  fontgap --font Game.ttf locales/

  --font FILE     the font. Give it again for each fallback font
  --upper         also check the capitals, for buttons that are written in CAPITALS
  --chars FILE    write every character that is used, for the font atlas of your engine
  --all           show every place and not only the first three
  --version, --help

Reads json arb po strings xml resx xliff csv tsv srt vtt ass properties ftl yaml ini lang and txt.
Ends with 1 when a character is missing, and with 2 when something could not be read.";

struct Place {
    file: usize,
    line: usize,
    key: String,
    around: String,
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}

fn files(path: &Path, given: bool, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    if path.is_dir() {
        let mut inside: Vec<_> = std::fs::read_dir(path).map_err(fail)?.filter_map(|e| Some(e.ok()?.path())).collect();
        inside.sort();
        for p in inside {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !name.starts_with('.') && name != "node_modules" && name != "target" {
                files(&p, false, out)?;
            }
        }
    } else if given || path.extension().and_then(|e| e.to_str()).is_some_and(|e| text::KNOWN.contains(&e.to_ascii_lowercase().as_str())) {
        out.push(path.into());
    }
    Ok(())
}

/// A few letters before and after, so that you see the word
fn around(text: &str, c: char) -> String {
    let all: Vec<char> = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let at = all.iter().position(|x| *x == c).unwrap_or(0);
    let (a, b) = (at.saturating_sub(14), (at + 15).min(all.len()));
    format!("{}{}{}", if a > 0 { "..." } else { "" }, all[a..b].iter().collect::<String>().trim(), if b < all.len() { "..." } else { "" })
}

fn many(n: usize, one: &str, more: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { more })
}

fn run() -> Result<bool, String> {
    let (mut fonts, mut paths, mut chars_to) = (vec![], vec![], None);
    let (mut upper, mut all_places) = (false, false);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or(format!("{a} needs a file"));
        match a.as_str() {
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(true);
            }
            "-V" | "--version" => {
                println!("fontgap {}", env!("CARGO_PKG_VERSION"));
                return Ok(true);
            }
            "-f" | "--font" => {
                let name = value()?;
                let data = std::fs::read(&name).map_err(|e| format!("{name}: {e}"))?;
                let short = Path::new(&name).file_name().map_or(name.clone(), |n| n.to_string_lossy().into());
                fonts.push(Font::new(&short, data).map_err(|e| format!("{name} {e}"))?);
            }
            "--chars" => chars_to = Some(value()?),
            "--upper" => upper = true,
            "--all" => all_places = true,
            _ if a.starts_with('-') && a.len() > 1 => return Err(format!("There is no {a}. Try --help")),
            _ => paths.push(a.clone()),
        }
    }
    if paths.is_empty() || (fonts.is_empty() && chars_to.is_none()) {
        return Err(HELP.into());
    }

    let mut list = vec![];
    for p in &paths {
        files(Path::new(p), true, &mut list)?;
    }
    if list.is_empty() {
        return Err(format!("No texts found in {}", paths.join(", ")));
    }

    // Every character with all its places
    let mut used: BTreeMap<char, Vec<Place>> = BTreeMap::new();
    let mut in_file: Vec<BTreeSet<char>> = vec![];
    let mut broken = vec![];
    for (i, path) in list.iter().enumerate() {
        in_file.push(BTreeSet::new());
        let read = std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| text::read(path, &b));
        let texts = match read {
            Ok(t) => t,
            Err(e) => {
                broken.push(format!("{} {e}", path.display()));
                continue;
            }
        };
        for t in texts {
            // é may be written as e and an accent. Programs put them together first.
            let mut words: Vec<String> = vec![t.text.nfc().collect()];
            if upper {
                let turkish = path.to_string_lossy().split(|c: char| !c.is_ascii_alphanumeric()).any(|p| ["tr", "az", "TR", "AZ"].contains(&p));
                words.push(if turkish { words[0].replace('i', "İ").to_uppercase() } else { words[0].to_uppercase() });
            }
            let mut seen = BTreeSet::new();
            for word in &words {
                for c in word.chars().filter(|c| !font::steers(*c)) {
                    if seen.insert(c) {
                        used.entry(c).or_default().push(Place { file: i, line: t.line, key: t.key.clone(), around: around(word, c) });
                        in_file[i].insert(c);
                    }
                }
            }
        }
    }

    let chars: Vec<char> = used.keys().copied().collect();
    if let Some(file) = chars_to {
        std::fs::write(&file, chars.iter().collect::<String>()).map_err(|e| format!("{file}: {e}"))?;
        println!("Wrote {} to {file}", many(chars.len(), "character", "characters"));
    }

    // The first font that has it wins, as in a chain of fallbacks
    let mut state = vec![Has::No; chars.len()];
    for f in &fonts {
        for (s, h) in state.iter_mut().zip(f.has(&chars)) {
            if *s != Has::Yes && h != Has::No {
                *s = h;
            }
        }
    }
    let missing: BTreeMap<char, Has> = chars.iter().copied().zip(state).filter(|(_, h)| *h != Has::Yes).collect();
    let mut out = std::io::stdout().lock();
    let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    let paint = |code: &str, s: &str| if color { format!("\x1b[{code}m{s}\x1b[0m") } else { s.to_string() };
    let mut say = |s: String| writeln!(out, "{s}").map_err(|e| e.to_string());

    if !fonts.is_empty() {
        let names = fonts.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(" + ");
        if missing.is_empty() {
            say(paint("32", &format!("{names} can show all {} in {}.", many(chars.len(), "character", "characters"), many(list.len(), "file", "files"))))?;
        } else {
            say(paint("1;31", &format!("{names} cannot show {} of {}", many(missing.len(), "character", "characters"), chars.len())))?;
        }
        for (c, has) in &missing {
            let name = unicode_names2::name(*c).map_or(String::new(), |n| n.to_string().to_lowercase());
            let places = &used[c];
            // A lone accent needs something to sit on
            let shown = if unicode_normalization::char::is_combining_mark(*c) { format!("\u{25cc}{c}") } else { c.to_string() };
            say(String::new())?;
            say(format!("  {}  U+{:04X}  {name}{}", paint("1", &shown), *c as u32, if *has == Has::Empty { "  (the font has it, but empty)" } else { "" }))?;
            let show = if all_places { places.len() } else { 3 };
            for p in places.iter().take(show) {
                let line = if p.line > 0 { format!(":{}", p.line) } else { String::new() };
                let key = if p.key.is_empty() { String::new() } else { format!("  {}", p.key.chars().take(40).collect::<String>()) };
                say(format!("      {}{line}{}  {}", list[p.file].display(), paint("2", &key), p.around))?;
            }
            if places.len() > show {
                say(paint("2", &format!("      and {}", many(places.len() - show, "more text", "more texts"))))?;
            }
        }
        if !missing.is_empty() && list.len() > 1 {
            say(String::new())?;
            for (i, path) in list.iter().enumerate() {
                let gone: String = in_file[i].iter().filter(|c| missing.contains_key(c)).collect();
                let n = gone.chars().count();
                let first: String = gone.chars().take(30).collect();
                let end = if n > 30 { " ..." } else { "" };
                say(if n == 0 { format!("  {}  {}", paint("32", "ok        "), path.display()) } else { format!("  {}  {}  {first}{end}", paint("31", &format!("{n:>2} missing")), path.display()) })?;
            }
        }
    }
    for b in &broken {
        eprintln!("{b}");
    }
    if !broken.is_empty() {
        return Err(format!("{} could not be read", many(broken.len(), "file", "files")));
    }
    Ok(missing.is_empty() || fonts.is_empty())
}
