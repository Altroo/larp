//! The settings file: an ini of `key = value` lines under `[section]`
//! headers, with `;` or `#` comments. Kept as its lines, so that a value
//! changed from the menu replaces its one line and every comment stays.

use larp_game::settings::{Page, SETTINGS, Setting, When};
use std::borrow::Cow;

pub(super) struct File {
    lines: Vec<String>,
}

/// One `key = value` line: its number (from 1), the key and the value,
/// trimmed, without an inline comment.
pub(super) struct Entry<'a> {
    pub(super) line: usize,
    pub(super) key: &'a str,
    pub(super) value: Cow<'a, str>,
}

/// A `key = value` line's value (the text after `=`) split into the value
/// and where its inline comment starts, if it has one.
///
/// As before, a `;` or `#` anywhere in a plain value starts a comment
/// (`x;note`, `x ; note`). A value in double quotes is read up to its
/// closing quote, so it can hold either: `"D:\My #1 games\cache" ; mine` is
/// the folder and a comment. A doubled quote inside a quoted value means
/// one literal quote. Stop at the first closing quote so the comment can
/// contain any text. Without a closing quote, use the plain-value rule.
fn split_value(value: &str) -> (Cow<'_, str>, Option<usize>) {
    let start = value.len() - value.trim_start().len();
    if let Some(rest) = value[start..].strip_prefix('"') {
        let mut markers = rest.match_indices(['"', ';', '#']).peekable();
        let mut escaped = false;
        let mut bare_quote = false;
        while let Some((end, marker)) = markers.next() {
            if marker != "\"" {
                // Once an unescaped quote is followed by junk, a comment
                // ends the plain value. Never search inside that comment.
                if bare_quote {
                    break;
                }
                continue;
            }
            if markers.next_if(|&(next, s)| next == end + 1 && s == "\"").is_some() {
                escaped = true;
                continue;
            }
            let tail = rest[end + 1..].trim_start();
            if tail.is_empty() || tail.starts_with([';', '#']) {
                let raw = &rest[..end];
                let value_text = if escaped {
                    Cow::Owned(raw.replace("\"\"", "\""))
                } else {
                    Cow::Borrowed(raw)
                };
                let comment = (!tail.is_empty()).then_some(value.len() - tail.len());
                return (value_text, comment);
            }
            // Keep accepting a bare interior quote in e.g. `""a" b"`.
            bare_quote = true;
        }
    }
    let comment = value.find([';', '#']);
    (value[..comment.unwrap_or(value.len())].trim().into(), comment)
}

/// `value` as the menu's save writes it: in double quotes when, written
/// plain, it would not read back as itself (a `;` or `#` in it, spaces at
/// either end, or a leading quote).
fn written(value: &str) -> Cow<'_, str> {
    if value.contains([';', '#']) || value.trim() != value || value.starts_with('"') {
        format!("\"{}\"", value.replace('"', "\"\"")).into()
    } else {
        value.into()
    }
}

/// A line's key and value, if it is a `key = value` line.
fn entry(line: &str) -> Option<(&str, Cow<'_, str>)> {
    let t = line.trim();
    if t.is_empty() || t.starts_with([';', '#', '[']) {
        return None;
    }
    let (key, value) = t.split_once('=')?;
    Some((key.trim(), split_value(value).0))
}

/// A `key = value` line's inline comment, from its `;` or `#` on (what
/// [`entry`] leaves out of the value), trailing spaces left out.
fn inline_comment(line: &str) -> Option<&str> {
    let (_, value) = line.split_once('=')?;
    let at = split_value(value).1?;
    Some(value[at..].trim_end())
}

/// The section a page's options are in.
pub(super) fn section(page: Page) -> &'static str {
    match page {
        Page::Picture => "picture",
        Page::Untested => "untested",
    }
}

impl File {
    pub(super) fn parse(text: &str) -> File {
        // A byte order mark (an editor's "UTF-8 with BOM") would otherwise
        // stay on the first line and hide its key, as `controls.ini` skips it.
        File {
            lines: text
                .trim_start_matches('\u{FEFF}')
                .lines()
                .map(|l| match entry(l).and_then(|(k, _)| larp_game::settings::renamed_key(k).map(|new| (k, new))) {
                    // An option's old key is read, and saved again, as its current one.
                    Some((old, new)) => l.replacen(old, new, 1),
                    None => l.to_owned(),
                })
                .collect(),
        }
    }

    /// Lines that are not entries, comments, blank or a section header.
    pub(super) fn strays(&self) -> impl Iterator<Item = usize> + '_ {
        self.lines.iter().enumerate().filter_map(|(i, l)| {
            let t = l.trim();
            let plain = t.is_empty()
                || t.starts_with([';', '#'])
                || (t.starts_with('[') && t.ends_with(']'));
            (!plain && entry(l).is_none()).then_some(i + 1)
        })
    }

    pub(super) fn entries(&self) -> impl Iterator<Item = Entry<'_>> {
        self.lines.iter().enumerate().filter_map(|(i, l)| {
            entry(l).map(|(key, value)| Entry {
                line: i + 1,
                key,
                value,
            })
        })
    }

    /// `key = value` in place of the key's last line; a key the file does
    /// not have goes at the end of its section, a section it does not have
    /// at the end of the file. The replaced line's inline comment stays
    /// after the new value.
    pub(super) fn set(&mut self, key: &str, value: &str, page: Page) {
        let line = format!("{key} = {}", written(value));
        if let Some(i) = self
            .lines
            .iter()
            .rposition(|l| entry(l).is_some_and(|(k, _)| k == key))
        {
            self.lines[i] = match inline_comment(&self.lines[i]) {
                Some(comment) => format!("{line} {comment}"),
                None => line,
            };
            return;
        }
        let header = format!("[{}]", section(page));
        match self.lines.iter().position(|l| l.trim() == header) {
            Some(start) => {
                // After the section's last entry, or its header.
                let end = self.lines[start + 1..]
                    .iter()
                    .position(|l| l.trim().starts_with('['))
                    .map_or(self.lines.len(), |n| start + 1 + n);
                let after = (start + 1..end)
                    .rev()
                    .find(|&i| entry(&self.lines[i]).is_some())
                    .unwrap_or(start);
                self.lines.insert(after + 1, line);
            }
            None => {
                self.lines.push(String::new());
                self.lines.push(header);
                self.lines.push(line);
            }
        }
    }

    pub(super) fn text(&self) -> String {
        let mut text = self.lines.join("\n");
        text.push('\n');
        text
    }
}

/// The values an option takes, for its comment and for a warning.
pub(super) fn values(setting: &Setting) -> String {
    let numbers: Vec<Option<i64>> = setting
        .choices
        .iter()
        .map(|c| c.text.parse::<i64>().ok().filter(|&n| n as f64 == c.value))
        .collect();
    let consecutive = numbers.len() > 4
        && numbers.iter().all(Option::is_some)
        && numbers
            .windows(2)
            .all(|w| w[1].unwrap() == w[0].unwrap() + 1);
    if consecutive {
        return format!(
            "default, {} to {}",
            setting.choices[0].text,
            setting.choices[setting.choices.len() - 1].text
        );
    }
    let mut out = String::from("default");
    for c in setting.choices {
        out.push_str(", ");
        out.push_str(c.text);
    }
    out
}

/// When a change takes effect, as the file's comments say it (always English).
pub(super) fn when(when: When) -> String {
    match when {
        When::Now => "Takes effect at once.".into(),
        When::Reset => "Takes effect at once: the title makes its renderer's resources again.".into(),
        When::Start(why) => format!("Takes effect at the next start ({why})."),
    }
}

/// Localised version of [`when`] for the F10 overlay menu.
pub(super) fn when_localized(when: When) -> String {
    match when {
        When::Now => larp_core::i18n::text("menu.effect.now").to_owned(),
        When::Reset => larp_core::i18n::text("menu.effect.reset").to_owned(),
        When::Start(why) => larp_core::i18n::format("menu.effect.start", &[&localize_start_reason(why)]),
    }
}

fn localize_start_reason(why: &str) -> &str {
    let key = match why {
        "the title makes its window and back buffers at this size once, at start" => "setting.start_reason.resolution",
        "no hook of the condition of the settings manager's update" => "setting.start_reason.no_update_hook",
        "neither DLSS nor FSR is there, or no hook of the title's frame reset" => "setting.start_reason.no_upscaler_or_reset",
        _ => return why,
    };
    larp_core::i18n::text(key)
}

/// The file as it is written when there is none: every option at its
/// default, which leaves the title's own values.
pub(super) fn default_text() -> String {
    let mut out = String::from(
        "; The compatibility layer's settings for this title: the title's graphics settings, which the
; console build has no menu for, and the layer's own options.
;
; `default` leaves the title's own value (the layer's, for one of the layer's options): with every key at
; default this file changes nothing. The menu over the game (F10) shows the same options and writes
; each change here at once, keeping these comments. An environment variable that sets the same thing
; (each option's comment names it) wins over this file. Unknown keys and values not listed are
; reported in the log and ignored.
",
    );
    for page in [Page::Picture, Page::Untested] {
        out.push('\n');
        match page {
            Page::Picture => out.push_str("; Settings whose effect was read in the title's code.\n"),
            Page::Untested => out.push_str(
                "; Untested: settings the title reads whose effect on this host is not known. Quality levels:\n\
                 ; low, medium, high, ultra.\n",
            ),
        }
        out.push_str(&format!("[{}]\n", section(page)));
        for s in SETTINGS.iter().filter(|s| s.page == page) {
            out.push('\n');
            out.push_str(&format!("; {}. {}\n", s.label, s.about));
            let mut tail = format!("Values: {}. {}", values(s), when(s.when));
            if let Some(var) = s.env {
                tail.push_str(&format!(" {var} wins over it."));
            }
            out.push_str(&format!("; {tail}\n"));
            out.push_str(&format!("{} = default\n", s.key));
        }
    }
    // The layer's own keys (`super::LAYER_KEYS`), not in the menu.
    out.push_str(
        "\n; Layer settings read at startup.\n\
         [layer]\n\
         \n\
         ; Pipeline cache folder. Where compiled pipelines (the driver's blobs) and the lists of the title's\n\
         ; pipelines are kept, in place of the `pipelines` folder of the cache. A path with `;` or `#` in it\n\
         ; goes in double quotes.\n\
         ; Values: default, a folder's path. Takes effect at the next start. LARP_PIPELINE_CACHE_DIR wins over it.\n\
         pipeline_cache_dir = default\n\
         \n\
         ; Keep warmed graphics pipelines resident in system RAM. Enable only on PCs with 64 GB\n\
         ; or more of installed system RAM and sufficient commit headroom.\n\
         ; Values: default (off), off, on. Takes effect at the next start. LARP_KEEP_GRAPHICS_PIPELINES wins.\n\
         keep_graphics_pipelines = default\n",
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_entries(file: &File, expected: &[(&str, &str)]) {
        let entries: Vec<_> = file.entries().collect();
        let values: Vec<_> = entries.iter().map(|e| (e.key, e.value.as_ref())).collect();
        assert_eq!(values, expected);
    }

    #[test]
    fn a_byte_order_mark_does_not_hide_the_first_line() {
        // Notepad's "UTF-8 with BOM" and PowerShell 5's `-Encoding UTF8`
        // start the file with U+FEFF.
        let file = File::parse("\u{FEFF}upscaler = fsr ; comment\n[picture]\nreflex = on\n");
        assert_entries(&file, &[("upscaler", "fsr"), ("reflex", "on")]);
        assert_eq!(file.strays().count(), 0);

        let commented = File::parse("\u{FEFF}; The settings\n[picture]\n");
        assert_eq!(commented.strays().count(), 0);
    }

    #[test]
    fn an_old_key_is_read_and_saved_as_the_current_one() {
        let mut file = File::parse("[untested]\ntex_lod_scale_buildings = 0.75 ; mine\nlod_scale = 2\n");
        assert_entries(&file, &[("texture_distance_buildings", "0.75"), ("object_detail_distance", "2")]);
        file.set("texture_distance_buildings", "1", Page::Untested);
        assert_eq!(
            file.text(),
            "[untested]\ntexture_distance_buildings = 1 ; mine\nobject_detail_distance = 2\n"
        );
    }

    #[test]
    fn a_plain_value_ends_at_its_first_semicolon_or_hash_as_before() {
        let file = File::parse("[picture]\na = x;note\nb = x#note\nc = x ; note\nd = ; nothing\ne = D:\\C# games\n");
        assert_entries(&file, &[("a", "x"), ("b", "x"), ("c", "x"), ("d", ""), ("e", "D:\\C")]);
    }

    #[test]
    fn a_quoted_value_keeps_its_semicolons_and_hashes() {
        let file = File::parse(concat!(
            "[untested]\n",
            "a = \"D:\\My #1 games\\cache\" ; mine\n",
            "b = \"E:\\a ; b\"#note\n",
            "c = \"D:\\C# games\"\n",
            "d = \" padded \"\n",
            "e = \"no end ; cut\n",
            "f = \"\"a\" b\" ; q\n",
            "g = \"a\"junk ; j\n",
            "h = a\"b\n",
        ));
        assert_entries(
            &file,
            &[
                ("a", "D:\\My #1 games\\cache"),
                ("b", "E:\\a ; b"),
                ("c", "D:\\C# games"),
                ("d", " padded "),
                ("e", "\"no end"),
                ("f", "\"a\" b"),
                ("g", "\"a\"junk"),
                ("h", "a\"b"),
            ]
        );
        let comments: Vec<Option<&str>> = file.lines.iter().skip(1).map(|l| inline_comment(l)).collect();
        assert_eq!(comments, [Some("; mine"), Some("#note"), None, None, Some("; cut"), Some("; q"), Some("; j"), None]);
    }

    #[test]
    fn saving_a_cache_folder_preserves_quotes_in_the_existing_comment() {
        let key = "pipeline_cache_dir";
        let folder = r"D:\My #1 games\cache";
        for comment in [r#"; keep "fast""#, r#"# use "SSD" ; spare"#] {
            let mut file = File::parse(&format!("[layer]\n{key} = default {comment}\n"));
            for _ in 0..2 {
                file.set(key, folder, Page::Untested);
                let saved = file.text();
                assert_eq!(saved, format!("[layer]\n{key} = \"{folder}\" {comment}\n"));
                assert_eq!(super::super::layer_value_in(&saved, key).as_deref(), Some(folder));
                file = File::parse(&saved);
            }
        }
    }

    #[test]
    fn a_malformed_quoted_value_does_not_consume_its_comment() {
        for value in [r#""a"junk"#, r#""a"junk """#] {
            let mut file = File::parse(&format!("upscaler = {value} ; keep \"fast\"\n"));
            assert_entries(&file, &[("upscaler", value)]);
            file.set("upscaler", "fsr", Page::Picture);
            let saved = file.text();
            assert_eq!(saved, "upscaler = fsr ; keep \"fast\"\n");
            assert_entries(&File::parse(&saved), &[("upscaler", "fsr")]);
        }
    }

    #[test]
    fn a_folder_saved_from_the_menu_reads_back_whole() {
        for (folder, encoded) in [
            (r"D:\My #1 games\cache", r#""D:\My #1 games\cache""#),
            (r"D:\My ; archive\cache", r#""D:\My ; archive\cache""#),
            (r"D:\C# games", r#""D:\C# games""#),
            (r"E:\a;b", r#""E:\a;b""#),
            ("\"foo", r#""""foo""#),
            ("\"a\" ; b\"", r#""""a"" ; b""""#),
            (" x\" ", r#"" x"" ""#),
        ] {
            let mut file = File::parse("[untested]\npipeline_cache_dir = D:\\old ; moved\n");
            file.set("pipeline_cache_dir", folder, Page::Untested);
            assert_eq!(file.text(), format!("[untested]\npipeline_cache_dir = {encoded} ; moved\n"));
            assert_entries(&file, &[("pipeline_cache_dir", folder)]);
            // Saved again, the comment is still found after the quotes.
            file.set("pipeline_cache_dir", folder, Page::Untested);
            assert_eq!(file.text(), format!("[untested]\npipeline_cache_dir = {encoded} ; moved\n"));
        }
        // A value that needs no quotes is written plain, as before.
        let mut file = File::parse("[untested]\npipeline_cache_dir = \"D:\\x #1\"\n");
        file.set("pipeline_cache_dir", "D:\\larp cache", Page::Untested);
        assert_eq!(file.text(), "[untested]\npipeline_cache_dir = D:\\larp cache\n");
    }

    #[test]
    fn a_value_changed_from_the_menu_keeps_its_lines_comment() {
        let mut file = File::parse("[picture]\nupscaler = fsr ; best on my card\nreflex = on # boost stutters\nsharpening = 0.5\n");
        file.set("upscaler", "dlss", Page::Picture);
        file.set("reflex", "off", Page::Picture);
        file.set("sharpening", "0.2", Page::Picture);
        assert_eq!(
            file.text(),
            "[picture]\nupscaler = dlss ; best on my card\nreflex = off # boost stutters\nsharpening = 0.2\n"
        );
        assert_entries(&file, &[("upscaler", "dlss"), ("reflex", "off"), ("sharpening", "0.2")]);
    }
}
