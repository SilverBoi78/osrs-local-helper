//! A wiki page's rendered HTML as plain text a model can read.
//!
//! Tables stay tables (one row per line, cells split by `|`), so location
//! lists, requirement tables and drop tables keep their meaning. Headings
//! become `## Heading` lines, so a page can be cut into sections. Images,
//! map links, navigation boxes, references and the infobox's "advanced data"
//! are left out.

/// Elements whose class says they're noise for a reader.
const SKIP_CLASSES: &[&str] = &[
    "navbox",
    "reference",
    "references",
    "mw-references-wrap",
    "mw-editsection",
    "noprint",
    "noexcerpt",
    "advanced-data",
    "toc",
    "gallery",
    "mw-kartographer-maplink",
    "infobox-padding",
    "mw-empty-elt",
    "hidden",
    "navigation-not-searchable",
    "infobox-switch-resources",
    "infobox-switch-buttons-caption",
    "dps-calc",
    "dps-calc-button",
];

/// Elements whose content is never text.
const SKIP_TAGS: &[&str] = &["style", "script", "noscript", "audio", "video", "map"];

const VOID_TAGS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

/// Tags that start a new line outside a table cell.
const BLOCK_TAGS: &[&str] = &[
    "p",
    "div",
    "table",
    "ul",
    "ol",
    "dl",
    "dd",
    "dt",
    "blockquote",
    "pre",
    "caption",
    "center",
];

/// The page's text, with `## ` headings and `|`-separated table cells.
pub fn html_to_text(html: &str) -> String {
    let mut w = Writer::default();
    // While skipping: the tag that started it, and how deep inside it we are.
    let mut skipping: Option<(String, usize)> = None;
    let mut rest = html;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            if skipping.is_none() {
                w.text(rest);
            }
            break;
        };
        if skipping.is_none() {
            w.text(&rest[..lt]);
        }
        rest = &rest[lt..];
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = after.find("-->").map_or("", |end| &after[end + 3..]);
            continue;
        }
        let Some(gt) = rest.find('>') else { break };
        let tag = Tag::parse(&rest[1..gt]);
        rest = &rest[gt + 1..];
        let Some(tag) = tag else { continue };

        if let Some((name, depth)) = &mut skipping {
            if tag.name == *name && !tag.self_closing && !VOID_TAGS.contains(&tag.name.as_str()) {
                if tag.closing {
                    *depth -= 1;
                    if *depth == 0 {
                        skipping = None;
                    }
                } else {
                    *depth += 1;
                }
            }
            continue;
        }
        let void = tag.self_closing || VOID_TAGS.contains(&tag.name.as_str());
        if !tag.closing && !void && tag.skipped() {
            skipping = Some((tag.name.clone(), 1));
            continue;
        }
        w.tag(&tag, void);
    }
    w.finish()
}

/// One section of text made by [`html_to_text`]: from the heading that
/// best matches `name` up to the next heading of the same or a higher level.
pub fn section(text: &str, name: &str) -> Option<String> {
    let want = name.trim().trim_start_matches('#').trim().to_lowercase();
    if want.is_empty() {
        return None;
    }
    let lines: Vec<&str> = text.lines().collect();
    let headings: Vec<(usize, usize, String)> = lines
        .iter()
        .enumerate()
        .filter_map(|(i, l)| heading(l).map(|(level, h)| (i, level, h.to_lowercase())))
        .collect();
    let (start, level, _) = headings
        .iter()
        .find(|(_, _, h)| *h == want)
        .or_else(|| headings.iter().find(|(_, _, h)| h.contains(&want)))
        .or_else(|| headings.iter().find(|(_, _, h)| want.contains(h.as_str())))?;
    let end = headings
        .iter()
        .find(|(i, l, _)| i > start && l <= level)
        .map_or(lines.len(), |(i, _, _)| *i);
    Some(lines[*start..end].join("\n").trim().to_string())
}

/// The headings in text made by [`html_to_text`], in order.
pub fn headings(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(heading)
        .map(|(_, h)| h.to_string())
        .collect()
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let hashes = line.len() - line.trim_start_matches('#').len();
    let title = line[hashes..].strip_prefix(' ')?;
    (hashes >= 2).then_some((hashes, title.trim()))
}

struct Tag {
    name: String,
    closing: bool,
    self_closing: bool,
    class: String,
    style: String,
}

impl Tag {
    fn parse(inner: &str) -> Option<Tag> {
        let (closing, inner) = match inner.strip_prefix('/') {
            Some(rest) => (true, rest),
            None => (false, inner),
        };
        let self_closing = inner.trim_end().ends_with('/');
        let name: String = inner
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        if name.is_empty() {
            return None;
        }
        Some(Tag {
            closing,
            self_closing,
            class: attr(inner, "class"),
            style: attr(inner, "style"),
            name,
        })
    }

    fn skipped(&self) -> bool {
        SKIP_TAGS.contains(&self.name.as_str())
            || self
                .class
                .split_whitespace()
                .any(|c| SKIP_CLASSES.contains(&c))
            || self.style.replace(' ', "").contains("display:none")
    }
}

/// The value of `name="..."` in a tag.
fn attr(inner: &str, name: &str) -> String {
    let needle = format!("{name}=\"");
    let mut search = inner;
    while let Some(at) = search.find(&needle) {
        // Not the tail of a longer attribute name (`data-class=`).
        let before = search[..at].chars().last();
        let value = &search[at + needle.len()..];
        if before.is_none_or(char::is_whitespace) {
            return value.split('"').next().unwrap_or_default().to_string();
        }
        search = value;
    }
    String::new()
}

/// Builds the text, line by line.
#[derive(Default)]
struct Writer {
    out: String,
    /// How many table cells we're inside (tables nest).
    in_cell: usize,
    /// Cells started on the current table row.
    cells_in_row: usize,
    /// Heading level being written, if any.
    heading: Option<usize>,
}

impl Writer {
    fn text(&mut self, raw: &str) {
        let text = decode_entities(raw);
        for (i, part) in text.split(char::is_whitespace).enumerate() {
            if i > 0 {
                self.space();
            }
            self.out.push_str(part);
        }
    }

    fn space(&mut self) {
        if !self.out.ends_with([' ', '\n']) && !self.out.is_empty() {
            self.out.push(' ');
        }
    }

    fn newline(&mut self) {
        if self.in_cell > 0 {
            self.space();
            return;
        }
        while self.out.ends_with(' ') {
            self.out.pop();
        }
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
    }

    fn blank_line(&mut self) {
        self.newline();
        if self.in_cell == 0 && !self.out.is_empty() && !self.out.ends_with("\n\n") {
            self.out.push('\n');
        }
    }

    fn tag(&mut self, tag: &Tag, void: bool) {
        let name = tag.name.as_str();
        match name {
            "br" => {
                if self.in_cell > 0 {
                    self.out.push_str("; ");
                } else {
                    self.newline();
                }
            }
            "tr" => {
                self.cells_in_row = 0;
                if self.in_cell == 0 {
                    self.newline();
                }
            }
            "td" | "th" if !tag.closing => {
                if self.cells_in_row > 0 {
                    while self.out.ends_with(' ') {
                        self.out.pop();
                    }
                    self.out.push_str(" | ");
                }
                self.cells_in_row += 1;
                self.in_cell += 1;
            }
            "td" | "th" => {
                // A cell ending in a line break ("5 (ground floor)<br>").
                let trimmed = self.out.trim_end_matches([' ', ';']).len();
                self.out.truncate(trimmed);
                self.in_cell = self.in_cell.saturating_sub(1);
            }
            "li" if !tag.closing => {
                if self.in_cell > 0 {
                    self.out.push_str(" • ");
                } else {
                    self.newline();
                    self.out.push_str("- ");
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" if self.in_cell == 0 => {
                let level = (name.as_bytes()[1] - b'0') as usize;
                if tag.closing {
                    self.heading = None;
                    self.newline();
                } else {
                    self.blank_line();
                    self.out.push_str(&"#".repeat(level.max(2)));
                    self.out.push(' ');
                    self.heading = Some(level);
                }
            }
            _ if BLOCK_TAGS.contains(&name) && !void => {
                if name == "p" || name == "table" {
                    self.blank_line();
                } else {
                    self.newline();
                }
            }
            _ => {}
        }
    }

    fn finish(self) -> String {
        let mut lines: Vec<String> = Vec::new();
        for line in self.out.lines() {
            let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
            // A row whose first cells were images.
            let line = line.trim_start_matches(['|', ' ']).to_string();
            // A row of nothing but separators (an image-only row).
            if !line.is_empty() && line.chars().all(|c| c == '|' || c == ' ') {
                continue;
            }
            if line.is_empty() && lines.last().is_none_or(|l| l.is_empty()) {
                continue;
            }
            lines.push(line);
        }
        while lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }
        lines.join("\n")
    }
}

fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let Some(semi) = rest[..rest.len().min(12)].find(';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..semi];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            "ndash" => Some('–'),
            "mdash" => Some('—'),
            "times" => Some('×'),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"<div class="mw-parser-output"><p><b>Fire giants</b> are found in many places &amp; dungeons.
</p><div class="mw-heading mw-heading2"><h2 id="Locations">Locations</h2></div>
<table class="wikitable"><tbody><tr><th>Location</th><th>Maplink</th><th>Notes</th></tr>
<tr><td><a href="/w/Waterfall_Dungeon">Waterfall Dungeon</a></td><td><a class="mw-kartographer-maplink" data-x="1">Show map</a></td><td><ul><li>Requires the <a>Waterfall Quest</a></li><li>Bring a rope</li></ul></td></tr>
<tr><td>Brimhaven Dungeon</td><td></td><td>875 coins<br>or 1,000,000 once</td></tr>
</tbody></table>
<div class="mw-heading mw-heading3"><h3>Safespots</h3></div><p>North wall.</p>
<div class="mw-heading mw-heading2"><h2>Drops</h2></div><p>Rune scimitar<sup class="reference">[1]</sup></p>
<style>.x{}</style><div class="navbox">Nav <div>inner</div> stuff</div><p>End.<img src="a.png"/></p></div>"#;

    #[test]
    fn tables_headings_and_lists_read_cleanly() {
        let text = html_to_text(PAGE);
        assert_eq!(
            text,
            "Fire giants are found in many places & dungeons.\n\
             \n\
             ## Locations\n\
             \n\
             Location | Maplink | Notes\n\
             Waterfall Dungeon | | • Requires the Waterfall Quest • Bring a rope\n\
             Brimhaven Dungeon | | 875 coins; or 1,000,000 once\n\
             \n\
             ### Safespots\n\
             \n\
             North wall.\n\
             \n\
             ## Drops\n\
             \n\
             Rune scimitar\n\
             \n\
             End."
        );
    }

    #[test]
    fn sections_are_cut_at_the_next_heading_of_the_same_level() {
        let text = html_to_text(PAGE);
        let locations = section(&text, "locations").unwrap();
        assert!(locations.starts_with("## Locations"));
        assert!(locations.contains("### Safespots"));
        assert!(!locations.contains("Drops"));
        assert_eq!(
            section(&text, "safe").unwrap(),
            "### Safespots\n\nNorth wall."
        );
        assert!(section(&text, "Strategy").is_none());
        assert_eq!(headings(&text), vec!["Locations", "Safespots", "Drops"]);
    }

    #[test]
    fn entities_are_decoded() {
        assert_eq!(
            decode_entities("a&#39;s &#x41; &nbsp;&foo; &"),
            "a's A  &foo; &"
        );
    }
}
