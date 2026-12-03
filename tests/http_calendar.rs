mod common;

use axum::http::{header, StatusCode};
use common::*;

#[tokio::test]
async fn add_event_dialog_validates_and_saves_without_redirecting() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let url = "/calendar/new?dashboard=true&date=2026-11-25&dialog=true";
    let form = body_string(get(&state, url).await).await;
    assert!(form.contains("value=\"2026-11-25\""));
    assert!(form.contains("dialog=true") && form.contains("data-event-dismiss"));
    assert!(!form.contains("<html"));

    let invalid = post_form(&state, url, "title=Keep+this+title&date=2026-02-30").await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let invalid_form = body_string(invalid).await;
    assert!(invalid_form.contains("Enter a valid date."));
    assert!(invalid_form.contains("value=\"Keep this title\"") && !invalid_form.contains("<html"));

    let saved = post_form(&state, url, "title=Appointment&date=2026-11-25").await;
    assert_eq!(saved.status(), StatusCode::NO_CONTENT);
    assert!(saved.headers().get(header::LOCATION).is_none());
    assert!(read(dir.path(), "calendar/2026.md").contains("2026-11-25 | Appointment"));
}

fn link(html: &str, prefix: &str, query_part: &str) -> String {
    html.split('"')
        .find(|part| part.starts_with(prefix) && part.contains(query_part))
        .unwrap_or_else(|| panic!("missing {prefix} with {query_part}"))
        .replace("&#38;", "&")
        .replace("&amp;", "&")
}

#[tokio::test]
async fn month_and_week_views_preserve_period_and_render_event_details() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    put(
        dir.path(),
        "calendar/2026.md",
        concat!(
            "- 2026-12-31 07:30 | Drop-off | location: Main St\n",
            "- 2026-12-31 | All-day reminder\n",
            "- 2026-12-31 10:00 | Appointment\n",
            "- 2026-12-31 13:00 | Lunch\n",
            "- 2026-13-01 | Error\n",
        ),
    );
    put(
        dir.path(),
        "calendar/2027.md",
        "- 2027-01-01 | New Year\n- 2027-01-03 | Outside the range\n",
    );

    let month = body_string(get(&state, "/calendar?view=month&date=2026-12-31").await).await;
    assert!(month.contains("December 2026") && month.contains("+1 more"));
    assert_eq!(
        link(&month, "/calendar/period?", "2026-12-31"),
        "/calendar/period?view=month&date=2026-12-31"
    );
    assert!(month.contains("New Year") && month.contains("Calendar file problems"));
    assert!(month.contains("calendar/2026.md") && month.contains("line 5: bad date"));
    assert_eq!(
        link(&month, "/calendar?", "date=2027-01-31"),
        "/calendar?view=month&date=2027-01-31"
    );

    let week = body_string(get(&state, "/calendar/period?view=week&date=2026-12-31").await).await;
    assert_eq!(week.matches("class=\"calendar-agenda-day\"").count(), 7);
    assert!(week.contains("Dec 27, 2026 – Jan 2, 2027"));
    assert!(week.find("All-day reminder").unwrap() < week.find("Drop-off").unwrap());
    assert!(week.contains("Main St") && week.contains("7:30 AM") && week.contains("Lunch"));
    assert!(week.contains("New Year") && !week.contains("Outside the range"));
    assert_eq!(
        link(&week, "/calendar/new?", "date=2027-01-01"),
        "/calendar/new?view=week&date=2027-01-01"
    );
}

#[tokio::test]
async fn events_create_move_and_delete_with_existing_markdown_intact() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let source = "calendar/2026.md";
    let destination = "calendar/2027.md";
    let original = "\u{feff}- 2026-12-03 | Earlier\r\n\r\n* 2026-12-31 09:15 | Dentist | location: Old St | tag: family  | remind: 3d | done: 2026-11-25\r\nA note";
    put(dir.path(), source, original);
    put(
        dir.path(),
        destination,
        "# 2027 calendar\n\n- 2027-01-02 | Later\n",
    );

    let month = body_string(get(&state, "/calendar?date=2026-12-31").await).await;
    let edit = link(&month, "/calendar/edit?", "line=3");
    let form = body_string(get(&state, &edit).await).await;
    assert!(form.contains("value=\"Dentist\"") && form.contains("value=\"09:15\""));
    assert!(form.contains("value=\"Old St\"") && form.contains("value=\"3\""));
    let resp = post_form(
        &state,
        &edit,
        "title=Dentist&date=2027-01-01&time=10%3A30&location=New+St&remind=0",
    )
    .await;
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        resp.headers()[header::LOCATION],
        "/calendar?view=month&date=2027-01-01"
    );
    assert_eq!(
        read(dir.path(), source),
        "\u{feff}- 2026-12-03 | Earlier\r\n\r\nA note"
    );
    assert_eq!(
        read(dir.path(), destination),
        "# 2027 calendar\n\n* 2027-01-01 10:30 | Dentist | tag: family | done: 2026-11-25 | location: New St | remind: 0d\n- 2027-01-02 | Later\n"
    );

    let add = "/calendar/new?view=week&date=2027-01-01";
    let form = body_string(get(&state, add).await).await;
    assert!(form.contains("value=\"2027-01-01\""));
    let resp = post_form(&state, add, "title=Day+off&date=2027-01-01&remind=12").await;
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        resp.headers()[header::LOCATION],
        "/calendar?view=week&date=2027-01-01"
    );
    assert!(read(dir.path(), destination)
        .contains("- 2027-01-01 | Day off | remind: 12d\n* 2027-01-01 10:30"));

    let week = body_string(get(&state, "/calendar?view=week&date=2027-01-01").await).await;
    let form = body_string(get(&state, &link(&week, "/calendar/edit?", "line=4")).await).await;
    let delete = link(&form, "/calendar/delete?", "line=4");
    let confirm = body_string(get(&state, &delete).await).await;
    assert!(confirm.contains("Delete <strong>Dentist</strong>"));
    assert!(read(dir.path(), destination).contains("Dentist"));
    assert_eq!(
        post_form(&state, &delete, "").await.status(),
        StatusCode::SEE_OTHER
    );
    assert!(!read(dir.path(), destination).contains("Dentist"));
    assert!(read(dir.path(), "INDEX.md").contains("Earlier"));
}

#[tokio::test]
async fn stale_edits_preserve_duplicates_and_validation_keeps_input() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let file = "calendar/2026 # appointments.md";
    let text = "- 2026-11-25 | Duplicate\n- 2026-11-25 | Duplicate\n";
    put(dir.path(), file, text);
    let month = body_string(get(&state, "/calendar").await).await;
    let edit = link(&month, "/calendar/edit?", "line=2");
    assert!(edit.contains("%23"));
    let form = body_string(get(&state, &edit).await).await;
    let delete = link(&form, "/calendar/delete?", "line=2");

    let bad = post_form(&state, &edit, "title=Kept+in+form&date=2026-02-30").await;
    assert_eq!(bad.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body_string(bad).await.contains("value=\"Kept in form\""));
    assert_eq!(read(dir.path(), file), text);

    assert_eq!(
        post_form(&state, &edit, "title=Second&date=2026-11-25")
            .await
            .status(),
        StatusCode::SEE_OTHER
    );
    let expected = "- 2026-11-25 | Duplicate\n- 2026-11-25 | Second\n";
    assert_eq!(read(dir.path(), file), expected);
    assert_eq!(
        post_form(&state, &delete, "").await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        post_form(&state, &edit, "title=Stale&date=2026-11-25")
            .await
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(read(dir.path(), file), expected);
    assert!(read(dir.path(), "INDEX.md").contains("Second"));

    let month = body_string(get(&state, "/calendar").await).await;
    let edit = link(&month, "/calendar/edit?", "line=2");
    let external_edit = format!("{expected}\nAn external note\n");
    put(dir.path(), file, &external_edit);
    assert_eq!(
        post_form(&state, &edit, "title=Stale&date=2026-11-25")
            .await
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(read(dir.path(), file), external_edit);

    let outside = "/calendar/edit?file=..%2FREADME.md&line=1&revision=0000000000000000";
    assert_eq!(get(&state, outside).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn year_move_restores_destination_if_source_write_fails() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let source = "- 2026-12-15 | Keep original\n";
    let destination = "- 2027-01-01 | Keep destination\n";
    put(dir.path(), "calendar/2026.md", source);
    put(dir.path(), "calendar/2027.md", destination);
    let month = body_string(get(&state, "/calendar?date=2026-12-15").await).await;
    let edit = link(&month, "/calendar/edit?", "line=1");
    std::fs::create_dir(dir.path().join("calendar/2026.md.tmp")).unwrap();

    let resp = post_form(&state, &edit, "title=Move&date=2027-01-01").await;
    assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(read(dir.path(), "calendar/2026.md"), source);
    assert_eq!(read(dir.path(), "calendar/2027.md"), destination);
}
