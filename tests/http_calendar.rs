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
    assert!(form.contains("role=\"switch\" data-repeat-toggle aria-controls=\"recurrence-options\""));
    assert!(form.contains("aria-label=\"Recurrence options\" disabled hidden"));
    assert!(form.find("recurrence-options").unwrap() < form.find("event-location").unwrap());
    assert!(!form.contains("class=\"atlas-dialog recurrence-dialog\""));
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

async fn edit_link(state: &atlas::server::AppState, calendar: &str, query_part: &str) -> String {
    let details = link(calendar, "/calendar/event?", query_part);
    let details = body_string(get(state, &details).await).await;
    link(&details, "/calendar/edit?", query_part)
}

#[tokio::test]
async fn event_details_dialog_can_edit_and_delete_without_leaving_calendar() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let file = "calendar/2026.md";
    put(dir.path(), file, "- 2026-11-25 09:30 | Checkup | location: Main St | end time: 10:00\n");
    let calendar = body_string(get(&state, "/calendar?view=week&date=2026-11-25").await).await;
    assert!(calendar.contains("data-event-dialog=\"Event details\""));
    assert!(!calendar.contains("/calendar/edit?"));
    let details_url = link(&calendar, "/calendar/event?", "line=1");
    let details = body_string(get(&state, &format!("{details_url}&dialog=true")).await).await;
    for text in ["Checkup", "Wednesday, November 25, 2026", "9:30 AM – 10:00 AM", "Main St"] {
        assert!(details.contains(text), "missing {text}");
    }
    assert!(!details.contains("<html") && !details.contains("<form"));
    let edit = link(&details, "/calendar/edit?", "line=1");
    let edit_url = format!("{edit}&dialog=true");
    let editor = body_string(get(&state, &edit_url).await).await;
    assert!(editor.contains("Save event") && !editor.contains("<html"));
    let invalid = post_form(&state, &edit_url, "title=Updated+checkup&date=2026-02-30").await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body_string(invalid).await.contains("value=\"Updated checkup\""));
    let saved = post_form(&state, &edit_url, "title=Updated+checkup&date=2026-11-25").await;
    assert_eq!(saved.status(), StatusCode::NO_CONTENT);
    assert!(read(dir.path(), file).contains("Updated checkup"));
    assert_eq!(get(&state, &details_url).await.status(), StatusCode::CONFLICT);

    let calendar = body_string(get(&state, "/calendar?view=week&date=2026-11-25").await).await;
    let edit = edit_link(&state, &calendar, "line=1").await;
    let editor = body_string(get(&state, &format!("{edit}&dialog=true")).await).await;
    let delete = link(&editor, "/calendar/delete?", "line=1");
    let confirmation = body_string(get(&state, &format!("{delete}&dialog=true")).await).await;
    assert!(confirmation.contains("Delete <strong>Updated checkup</strong>") && !confirmation.contains("<html"));
    let action = link(&confirmation, "/calendar/delete?", "dialog=true");
    assert_eq!(post_form(&state, &action, "").await.status(), StatusCode::NO_CONTENT);
    assert!(!read(dir.path(), file).contains("Updated checkup"));
}

const FRIDAY_SERIES: &str = "title=Friday+Reminder&date=2026-11-27&time=09%3A00&end_time=09%3A30&repeat_mode=rule&repeat_frequency=weekly&repeat_interval=1&repeat_days=16&repeat_end=never";

#[tokio::test]
async fn calendar_series_projects_across_years_and_checks_off_one_date() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let response = post_form(&state, "/calendar/new?dialog=true", FRIDAY_SERIES).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let path = "calendar/2026.md";
    let original = read(dir.path(), path);
    assert_eq!(original.matches("Friday Reminder").count(), 1);
    assert!(original.contains("recurrence: repeat ") && original.contains("end time: 09:30"));
    let index = read(dir.path(), "INDEX.md");
    assert!(index.contains("2026-12-04 09:00 Friday Reminder"));
    assert!(!index.contains("2026-12-26 09:00 Friday Reminder"));

    let dashboard = body_string(get(&state, "/").await).await;
    let check = link(&dashboard, "/calendar/complete?", "occurrence=2026-11-27");
    assert_eq!(post_form(&state, &check, "").await.status(), StatusCode::NO_CONTENT);
    let checked = read(dir.path(), path);
    assert!(checked.contains("completed occurrences: 2026-11-27=2026-11-25"));
    assert_eq!(checked.matches("Friday Reminder").count(), 1);
    let dashboard = body_string(get(&state, "/").await).await;
    assert!(!dashboard.contains(&check));
    let week = body_string(get(&state, "/calendar?view=week&date=2026-11-27").await).await;
    let details = link(&week, "/calendar/event?", "occurrence=2026-11-27");
    let details = body_string(get(&state, &format!("{details}&dialog=true")).await).await;
    assert!(details.contains("Every week on Fri") && details.contains("Checked off on 2026-11-25"));
    let edit = edit_link(&state, &week, "occurrence=2026-11-27").await;
    let page = body_string(get(&state, &edit).await).await;
    let reopen = link(&page, "/calendar/reopen?", "occurrence=2026-11-27");
    assert_eq!(post_form(&state, &reopen, "").await.status(), StatusCode::SEE_OTHER);
    assert_eq!(read(dir.path(), path), original);

    let future = body_string(get(&state, "/calendar?view=week&date=2099-01-02").await).await;
    assert_eq!(future.matches("Friday Reminder").count(), 1);
    assert!(future.contains("9:00 AM – 9:30 AM"));
    assert!(!dir.path().join("calendar/2099.md").exists());
    let edit = edit_link(&state, &future, "occurrence=2099-").await;
    let page = body_string(get(&state, &edit).await).await;
    assert!(page.contains("Series start") && page.contains("value=\"2026-11-27\""));
    assert!(page.contains("aria-controls=\"recurrence-options\" checked"));
    assert!(!page.contains("aria-label=\"Recurrence options\" disabled hidden"));
    let delete = link(&page, "/calendar/delete?", "occurrence=2099-");
    let confirmation = body_string(get(&state, &delete).await).await;
    assert!(confirmation.contains("including all its occurrences"));
    assert_eq!(post_form(&state, &delete, "").await.status(), StatusCode::SEE_OTHER);
    assert!(!read(dir.path(), path).contains("Friday Reminder"));
}

#[tokio::test]
async fn calendar_recurrence_validates_and_editing_the_series_can_remove_it() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let invalid = FRIDAY_SERIES.replace("repeat_days=16", "repeat_days=0");
    let result = post_form(&state, "/calendar/new", &invalid).await;
    assert_eq!(result.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body_string(result).await.contains("Select at least one weekday."));
    assert!(!dir.path().join("calendar/2026.md").exists());

    let finite = FRIDAY_SERIES.replace("repeat_end=never", "repeat_end=on&repeat_until=2026-12-04");
    assert_eq!(post_form(&state, "/calendar/new", &finite).await.status(), StatusCode::SEE_OTHER);
    let month = body_string(get(&state, "/calendar?date=2026-12-04").await).await;
    assert!(month.contains("occurrence=2026-12-04"));
    assert!(!month.contains("occurrence=2026-12-11"));
    let edit = edit_link(&state, &month, "occurrence=2026-12-04").await;
    let one_time = "title=Friday+Reminder&date=2026-11-27&repeat_mode=none";
    assert_eq!(post_form(&state, &edit, one_time).await.status(), StatusCode::SEE_OTHER);
    let saved = read(dir.path(), "calendar/2026.md");
    assert!(saved.contains("2026-11-27 | Friday Reminder"));
    assert!(!saved.contains("recurrence:"));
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
    let edit = edit_link(&state, &month, "line=3").await;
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
    let form = body_string(get(&state, &edit_link(&state, &week, "line=4").await).await).await;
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
    let edit = edit_link(&state, &month, "line=2").await;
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
    let edit = edit_link(&state, &month, "line=2").await;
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
    let edit = edit_link(&state, &month, "line=1").await;
    std::fs::create_dir(dir.path().join("calendar/2026.md.tmp")).unwrap();

    let resp = post_form(&state, &edit, "title=Move&date=2027-01-01").await;
    assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(read(dir.path(), "calendar/2026.md"), source);
    assert_eq!(read(dir.path(), "calendar/2027.md"), destination);
}
