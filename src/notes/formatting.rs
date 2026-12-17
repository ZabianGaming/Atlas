use pulldown_cmark::{CowStr, Event};

/// Recognize only the inline formatting that the Atlas editor writes. Match
/// tags before rendering so stray or unclosed markup cannot affect the page.
pub(super) fn render(events: Vec<Event<'_>>) -> String {
    let mut allowed = vec![None; events.len()];
    let mut pending = Vec::new();
    for (i, event) in events.iter().enumerate() {
        if matches!(event, Event::End(end) if !matches!(end, pulldown_cmark::TagEnd::Emphasis | pulldown_cmark::TagEnd::Strong | pulldown_cmark::TagEnd::Strikethrough | pulldown_cmark::TagEnd::Link | pulldown_cmark::TagEnd::Image)) {
            pending.clear();
        }
        let Event::InlineHtml(raw) = event else { continue };
        if let Some(closing) = raw.strip_prefix("</").and_then(|raw| raw.strip_suffix('>')) {
            if pending.last().is_some_and(|(_, tag, _)| *tag == closing) {
                let (start, tag, opening) = pending.pop().unwrap();
                allowed[start] = Some(opening);
                allowed[i] = Some(format!("</{tag}>"));
            }
        } else if let Some((tag, html)) = opening(raw) {
            pending.push((i, tag, html));
        }
    }
    let events = events.into_iter().zip(allowed).map(|(event, html)| {
        html.map_or_else(|| super::safe_markdown_event(event), |html| Event::InlineHtml(CowStr::from(html)))
    });
    let mut html = String::new();
    pulldown_cmark::html::push_html(&mut html, events);
    html
}

fn opening(raw: &str) -> Option<(&'static str, String)> {
    match raw {
        "<u>" => return Some(("u", raw.into())),
        "<sub>" => return Some(("sub", raw.into())),
        "<sup>" => return Some(("sup", raw.into())),
        _ => {}
    }
    if let Some(photo) = raw.strip_prefix("<span class=\"note-photo-").and_then(|tag| tag.strip_suffix("\">")) {
        let (placement, width) = photo.split_once("\" style=\"--note-photo-width:")
            .map_or((photo, None), |(placement, width)| (placement, Some(width)));
        if matches!(placement, "inline" | "wrap" | "margin") && width.is_none_or(|width| bounded_unit(width, "px", 24..=1200)) {
            return Some(("span", raw.into()));
        }
        if let ("free", Some(style)) = (placement, width) {
            let (width, offsets) = style.split_once(";--note-photo-x:")?;
            let (x, y) = offsets.split_once(";--note-photo-y:")?;
            if bounded_unit(width, "px", 24..=1200) && valid_photo_offset(x) && valid_photo_offset(y) {
                return Some(("span", raw.into()));
            }
        }
        if let (Some(style), "free-wrap" | "free-wrap note-photo-wrap-left") = (width, placement) {
            let (width, offsets) = style.split_once(";--note-photo-x:")?;
            let (x, rest) = offsets.split_once(";--note-photo-y:")?;
            let (y, ratio) = rest.split_once(";--note-photo-ratio:").map_or((rest, None), |(y, ratio)| (y, Some(ratio)));
            if bounded_unit(width, "px", 24..=1200) && valid_photo_offset(x) && valid_photo_offset(y)
                && ratio.is_none_or(|ratio| ratio.parse::<u32>().is_ok_and(|ratio| (1..=1_000_000).contains(&ratio)))
            {
                return Some(("span", raw.into()));
            }
        }
    }
    let style = raw.strip_prefix("<span style=\"")?.strip_suffix("\">")?;
    let mut safe = Vec::new();
    for declaration in style.split(';').filter(|declaration| !declaration.trim().is_empty()) {
        let (property, value) = declaration.split_once(':')?;
        let value = value.trim();
        let property = property.trim();
        let valid = match property {
            "font-size" => bounded_unit(value, "pt", 8..=72),
            "color" | "background-color" => {
                value.len() == 7 && value.strip_prefix('#').is_some_and(|hex| hex.bytes().all(|b| b.is_ascii_hexdigit()))
            }
            "text-align" => matches!(value, "left" | "center" | "right" | "justify"),
            "display" => value == "block",
            "margin-left" => bounded_unit(value, "px", 0..=240),
            _ => false,
        };
        if !valid {
            return None;
        }
        safe.push(format!("{property}:{value}"));
    }
    (!safe.is_empty()).then(|| ("span", format!("<span style=\"{}\">", safe.join(";"))))
}

fn bounded_unit(value: &str, unit: &str, range: std::ops::RangeInclusive<u16>) -> bool {
    value.strip_suffix(unit).and_then(|value| value.parse().ok()).is_some_and(|number| range.contains(&number))
}

fn valid_photo_offset(value: &str) -> bool {
    value.strip_suffix("px").and_then(|value| value.parse::<i32>().ok())
        .is_some_and(|value| (-100_000..=100_000).contains(&value))
}
