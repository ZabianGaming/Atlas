//! The picture that stands for an attached file: a page with its type, and its name below.
//! `fileIcon` in `phone/public/note-photos.mjs` draws the same one, because the phone has no files.

const LINE: usize = 14;

fn color(extension: &str) -> &'static str {
    match extension {
        "pdf" => "#c8394f",
        "doc" | "docx" | "odt" | "rtf" | "txt" | "md" => "#3b6fc9",
        "xls" | "xlsx" | "ods" | "csv" => "#2b8a57",
        "ppt" | "pptx" | "odp" => "#c4632a",
        "zip" | "7z" | "rar" | "gz" | "tar" => "#94721d",
        "mp3" | "wav" | "m4a" | "flac" | "mp4" | "mov" | "mkv" | "avi" | "webm" => "#8a4fc4",
        "htm" | "html" | "url" | "eml" | "msg" => "#1f8389",
        _ => "#59618a",
    }
}

/// Breaks a name into at most two lines, between words where possible.
fn label(name: &str) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in name.split_whitespace() {
        let mut rest: Vec<char> = word.chars().collect();
        while !rest.is_empty() {
            let line = lines.last_mut().unwrap();
            let used = line.chars().count();
            if used > 0 && used + 1 + rest.len() <= LINE {
                line.push(' ');
                line.extend(rest.drain(..));
            } else if used == 0 {
                line.extend(rest.drain(..rest.len().min(LINE)));
            } else {
                lines.push(String::new());
            }
        }
    }
    if lines.len() > 2 {
        lines.truncate(2);
        let short: String = lines[1].chars().take(LINE - 1).collect();
        lines[1] = format!("{}…", short.trim_end());
    }
    lines
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub(crate) fn file_icon(name: &str) -> String {
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() && (1..=5).contains(&extension.chars().count()) => (stem, extension.to_lowercase()),
        _ => (name, String::new()),
    };
    let badge = if extension.is_empty() { "FILE".into() } else { escape(&extension.to_uppercase()) };
    let text: String = label(stem).iter().enumerate()
        .map(|(i, line)| format!("<text x=\"48\" y=\"{}\" font-size=\"12\" fill=\"#eceefb\">{}</text>", 64 + 15 * i, escape(line)))
        .collect();
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"96\" height=\"86\" viewBox=\"0 0 96 86\" text-anchor=\"middle\" font-family=\"Inter,'Segoe UI',system-ui,sans-serif\">\
         <path d=\"M33 3h20l12 12v31a3 3 0 0 1-3 3H33a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3Z\" fill=\"#eceefb\"/><path d=\"M53 3v9a3 3 0 0 0 3 3h9Z\" fill=\"#a2aac9\"/>\
         <rect x=\"25\" y=\"25\" width=\"45\" height=\"16\" rx=\"3\" fill=\"{}\"/><text x=\"47.5\" y=\"37\" font-size=\"11\" font-weight=\"700\" fill=\"#fff\">{badge}</text>{text}</svg>",
        color(&extension)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_wrap_between_words_and_are_shortened() {
        assert_eq!(label("Car Seat Order"), ["Car Seat Order"]);
        assert_eq!(label("Car Seat Order Form"), ["Car Seat Order", "Form"]);
        assert_eq!(label("a_very_long_name_without_any_spaces"), ["a_very_long_na", "me_without_an…"]);
    }

    #[test]
    fn names_cannot_add_markup() {
        let icon = file_icon("<script>&.a<b");
        assert!(icon.contains("&lt;script&gt;&amp;") && icon.contains("A&lt;B") && !icon.contains("<script"));
        assert!(file_icon("Makefile").contains(">FILE<"));
    }
}
