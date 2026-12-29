//! The local Atlas server syncs notes and their photos with Cloudflare.

mod calendar;
mod dashboard;
pub use calendar::{preview_calendar, publish_calendar, start_calendar};

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION};
use reqwest::{Client, StatusCode, Url};
use serde::{Deserialize, Serialize};

use crate::config::PhoneSyncConfig;
use crate::notes::{
    phone_sync::{self as files, Content, LocalNote},
    NoteError,
};
use crate::server::AppState;

#[derive(Deserialize)]
struct CloudNote {
    id: String,
    revision: u64,
    #[serde(flatten)]
    content: Content,
}

impl CloudNote {
    fn validate(&self) -> Result<()> {
        if !valid_id(&self.id) || self.revision == 0 || !valid_content(&self.content) {
            bail!("The phone Notes service returned an invalid note");
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct Page {
    workspace: String,
    notes: Vec<CloudNote>,
    next: Option<String>,
}

#[derive(Deserialize)]
struct Saved {
    note: CloudNote,
    conflict: Option<CloudNote>,
}

#[derive(Serialize)]
struct Mutation<'a> {
    base: Option<u64>,
    #[serde(flatten)]
    content: &'a Content,
}

#[derive(Deserialize, Serialize)]
struct Checkpoint {
    revision: u64,
    local: String,
}

struct Cloud {
    endpoint: Url,
    client: Client,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AccessCredentials {
    client_id: String,
    client_secret: String,
}

fn credential_headers(config: &PhoneSyncConfig) -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    match (&config.access_credentials_file, &config.key_file) {
        (Some(file), None) => {
            let contents = std::fs::read_to_string(file)
                .context("Could not read the phone Access credentials file")?;
            let credentials: AccessCredentials = serde_json::from_str(&contents).map_err(|_| {
                anyhow::anyhow!(
                    "The phone Access credentials file must contain client_id and client_secret"
                )
            })?;
            for (header, credential) in [
                ("cf-access-client-id", credentials.client_id),
                ("cf-access-client-secret", credentials.client_secret),
            ] {
                if credential.is_empty()
                    || !credential
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
                {
                    bail!("Invalid Cloudflare Access service credential");
                }
                let mut value = HeaderValue::from_str(&credential)?;
                value.set_sensitive(true);
                headers.insert(header, value);
            }
        }
        (None, Some(file)) => {
            let key =
                std::fs::read_to_string(file).context("Could not read the phone sync key file")?;
            let key = key.trim();
            if !(32..=128).contains(&key.len())
                || !key
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            {
                bail!("The phone sync key must contain 32–128 letters, digits, hyphens, or underscores");
            }
            let mut value = HeaderValue::from_str(&format!("Bearer {key}"))?;
            value.set_sensitive(true);
            headers.insert(AUTHORIZATION, value);
        }
        _ => bail!("Configure one phone sync credential file"),
    }
    Ok(headers)
}

fn valid_id(id: &str) -> bool {
    matches!(id.len(), 16 | 32) && id.bytes().all(|byte| b"0123456789abcdef".contains(&byte))
}

fn valid_content(content: &Content) -> bool {
    content.title.encode_utf16().count() <= 240
        && !content.title.contains(['\r', '\n'])
        && content.body.len() <= 256 * 1024
        && content.folder.encode_utf16().count() <= 512
        && !content.folder.contains(['\r', '\n'])
}

fn file_error(error: NoteError) -> anyhow::Error {
    anyhow::anyhow!("Local note operation failed: {error:?}")
}

impl Cloud {
    fn open(config: PhoneSyncConfig) -> Result<Self> {
        let mut endpoint =
            Url::parse(&config.url).map_err(|_| anyhow::anyhow!("Invalid phone sync URL"))?;
        let local = matches!(
            endpoint.host_str(),
            Some("localhost" | "127.0.0.1" | "[::1]")
        );
        if (endpoint.scheme() != "https" && !(local && endpoint.scheme() == "http"))
            || endpoint.host_str().is_none()
            || !endpoint.username().is_empty()
            || endpoint.password().is_some()
            || endpoint.query().is_some()
            || endpoint.fragment().is_some()
            || endpoint.path() != "/"
        {
            bail!(
                "Phone sync URL must be an HTTPS site root (loopback HTTP is allowed for testing)"
            );
        }
        endpoint.set_path("/api/notes");
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .default_headers(credential_headers(&config)?)
            .timeout(Duration::from_secs(20))
            .build()?;
        Ok(Self { endpoint, client })
    }

    async fn snapshot(&self) -> Result<(String, BTreeMap<String, CloudNote>)> {
        let mut cursor = None::<String>;
        let mut workspace = None;
        let mut notes = BTreeMap::new();
        loop {
            let mut url = self.endpoint.clone();
            if let Some(after) = &cursor {
                url.query_pairs_mut().append_pair("after", after);
            }
            let page: Page = self
                .client
                .get(url)
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            if !valid_id(&page.workspace)
                || workspace.as_ref().is_some_and(|id| id != &page.workspace)
            {
                bail!("The cloud workspace changed during sync");
            }
            workspace = Some(page.workspace);
            for note in page.notes {
                note.validate()?;
                notes.insert(note.id.clone(), note);
            }
            let Some(next) = page.next else { break };
            if !valid_id(&next) || cursor.as_ref().is_some_and(|last| last >= &next) {
                bail!("The phone Notes service returned an invalid page cursor");
            }
            cursor = Some(next);
        }
        Ok((workspace.context("Missing workspace ID")?, notes))
    }

    async fn save(&self, workspace: &str, local: &LocalNote, base: Option<u64>) -> Result<Saved> {
        let url = format!("{}/{}", self.endpoint, local.id);
        let saved: Saved = self
            .client
            .put(url)
            .header("X-Atlas-Workspace", workspace)
            .json(&Mutation {
                base,
                content: &local.content,
            })
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        saved.note.validate()?;
        if saved.note.id != local.id {
            bail!("The phone Notes service returned the wrong note");
        }
        if let Some(conflict) = &saved.conflict {
            conflict.validate()?;
            if conflict.id == local.id {
                bail!("The phone Notes service returned an invalid conflict ID");
            }
        }
        Ok(saved)
    }

    async fn sync_photos(
        &self,
        root: &Path,
        workspace: &str,
        ids: BTreeSet<String>,
        uploaded: &mut BTreeSet<(String, String)>,
    ) -> Result<()> {
        for id in ids {
            let identity = (workspace.to_owned(), id.clone());
            if uploaded.contains(&identity) {
                continue;
            }
            let root = root.to_owned();
            let bytes = tokio::task::spawn_blocking(move || crate::notes::load_attachment(&root, &id)).await?;
            let bytes = match bytes {
                Ok(bytes) => bytes,
                Err(NoteError::NotFound) => continue,
                Err(error) => {
                    tracing::warn!("phone Notes skipped an unreadable photo: {}", file_error(error));
                    continue;
                }
            };
            let Some(content_type) = crate::notes::attachment_image_type(&bytes) else { continue };
            let mut url = self.endpoint.clone();
            url.set_path(&format!("/api/photos/{}", identity.1));
            match self.client.head(url.clone()).send().await?.status() {
                StatusCode::OK => {}
                StatusCode::NOT_FOUND => {
                    let response = self.client.put(url)
                        .header("X-Atlas-Workspace", workspace)
                        .header(reqwest::header::CONTENT_TYPE, content_type)
                        .body(bytes)
                        .send().await?;
                    if response.status() != StatusCode::NO_CONTENT {
                        bail!("Cloud photo upload returned {}", response.status());
                    }
                }
                status => bail!("Cloud photo check returned {status}"),
            }
            uploaded.insert(identity);
        }
        Ok(())
    }
}

fn photo_ids(body: &str) -> impl Iterator<Item = String> + '_ {
    use pulldown_cmark::{Event, Parser, Tag};
    Parser::new(body).filter_map(|event| {
        let Event::Start(Tag::Image { dest_url, .. }) = event else { return None };
        let (id, name) = dest_url.strip_prefix("/notes/attachments/")?.split_once('/')?;
        (id.len() == 32 && valid_id(id) && !name.is_empty() && !name.contains(['/', '?'])).then(|| id.to_owned())
    })
}

fn load(path: &Path) -> Result<BTreeMap<String, Checkpoint>> {
    match std::fs::read_to_string(path) {
        Ok(json) => {
            Ok(serde_json::from_str(&json).context("Phone Notes checkpoint is unreadable")?)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(error.into()),
    }
}

fn record(
    path: &Path,
    checkpoints: &mut BTreeMap<String, Checkpoint>,
    cloud: &CloudNote,
    local: &Content,
) -> Result<()> {
    let item = Checkpoint {
        revision: cloud.revision,
        local: local.fingerprint(),
    };
    if checkpoints
        .get(&cloud.id)
        .is_some_and(|old| old.revision == item.revision && old.local == item.local)
    {
        return Ok(());
    }
    checkpoints.insert(cloud.id.clone(), item);
    crate::store::write_atomic(path, &serde_json::to_string(checkpoints)?)?;
    Ok(())
}

async fn sync(cloud: &Cloud, state: &AppState, uploaded: &mut BTreeSet<(String, String)>) -> Result<()> {
    let root = state.store.root();
    let (workspace, mut remote) = cloud.snapshot().await?;
    let photos = remote.values().flat_map(|note| photo_ids(&note.content.body)).collect();
    let checkpoint = root.join(format!(".phone-notes-{workspace}.json"));
    let mut checkpoints = load(&checkpoint)?;
    let local = files::snapshot(root).map_err(file_error)?;
    let mut ids = BTreeSet::new();
    if local.iter().any(|note| !ids.insert(note.id.as_str())) {
        bail!("Two desktop notes have the same ID. Phone sync stopped without overwriting either.");
    }

    let mut changed = false;
    let mut skipped = 0;
    for local in &local {
        let current = remote.remove(&local.id);
        if !valid_id(&local.id) || !valid_content(&local.content) {
            skipped += 1;
            continue;
        }
        let old = checkpoints.get(&local.id);
        let matches_remote = current
            .as_ref()
            .is_some_and(|note| note.content == local.content);
        let unchanged = old.is_some_and(|old| old.local == local.content.fingerprint());
        if unchanged
            && current
                .as_ref()
                .zip(old)
                .is_some_and(|(cloud, old)| cloud.revision == old.revision)
        {
            continue;
        }
        let saved = if matches_remote || unchanged {
            let Some(note) = current else { continue };
            Saved {
                note,
                conflict: None,
            }
        } else {
            cloud
                .save(&workspace, local, old.map(|old| old.revision))
                .await?
        };
        if let Some(copy) = saved.conflict {
            remote.remove(&copy.id);
            if !ids.contains(copy.id.as_str()) && !checkpoints.contains_key(&copy.id) {
                let imported = files::import(root, &copy.id, &copy.content).map_err(file_error)?;
                changed = true;
                record(&checkpoint, &mut checkpoints, &copy, &imported)?;
            }
        }
        let result = if local.content == saved.note.content {
            local.content.clone()
        } else {
            match files::apply(root, local, &saved.note.content) {
                Ok(content) => {
                    changed = true;
                    content
                }
                Err(NoteError::Conflict | NoteError::NotFound) => continue,
                Err(error) => return Err(file_error(error)),
            }
        };
        record(&checkpoint, &mut checkpoints, &saved.note, &result)?;
    }
    for note in remote.into_values() {
        // A note previously seen on this PC may have been moved to Trash. Keep
        // its cloud copy, but don't recreate the local file behind the user.
        if checkpoints.contains_key(&note.id) {
            continue;
        }
        let imported = files::import(root, &note.id, &note.content).map_err(file_error)?;
        changed = true;
        record(&checkpoint, &mut checkpoints, &note, &imported)?;
    }
    if changed {
        state.notify_changed();
    }
    if skipped != 0 {
        tracing::warn!(
            skipped,
            "phone Notes sync skipped notes with unsupported IDs or content limits"
        );
    }
    if let Err(error) = cloud.sync_photos(root, &workspace, photos, uploaded).await {
        tracing::warn!("phone Notes photo sync paused: {error}");
    }
    Ok(())
}

/// Populate photo storage for notes already in the cloud without changing note text.
pub async fn upload_existing_photos(root: &Path, config: PhoneSyncConfig) -> Result<usize> {
    let cloud = Cloud::open(config)?;
    let (workspace, notes) = cloud.snapshot().await?;
    let photos = notes.values().flat_map(|note| photo_ids(&note.content.body)).collect();
    let mut uploaded = BTreeSet::new();
    cloud.sync_photos(root, &workspace, photos, &mut uploaded).await?;
    Ok(uploaded.len())
}

pub fn start(state: AppState, config: PhoneSyncConfig) -> Result<()> {
    let cloud = Cloud::open(config)?;
    tokio::spawn(async move {
        let mut uploaded = BTreeSet::new();
        let mut tick = tokio::time::interval(Duration::from_secs(20));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Err(error) = sync(&cloud, &state, &mut uploaded).await {
                tracing::warn!("phone Notes sync paused: {error}");
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photo_references_include_positioned_images_and_skip_code_and_downloads() {
        let id = "0123456789abcdef0123456789abcdef";
        let body = format!(
            "<span class=\"note-photo-free-wrap\" style=\"--note-photo-x:360px\">![Photo](/notes/attachments/{id}/image.png)</span>Text\n\n`![Example](/notes/attachments/{}/image.png)`\n\n[File](/notes/attachments/{}/file.pdf) ![Icon](/notes/attachments/{}/file.pdf?icon)",
            "1".repeat(32), "2".repeat(32), "3".repeat(32)
        );
        assert_eq!(photo_ids(&body).collect::<Vec<_>>(), [id]);
    }

    #[test]
    fn access_credentials_are_used_as_sensitive_headers() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("desktop.json");
        std::fs::write(
            &file,
            r#"{"client_id":"desktop.access","client_secret":"dummy_value"}"#,
        )
        .unwrap();
        let mut config = PhoneSyncConfig {
            url: "https://atlas.example.com".into(),
            access_credentials_file: Some(file),
            key_file: None,
        };
        let headers = credential_headers(&config).unwrap();
        assert_eq!(headers["CF-Access-Client-Id"], "desktop.access");
        assert_eq!(headers["CF-Access-Client-Secret"], "dummy_value");
        assert!(headers["CF-Access-Client-Secret"].is_sensitive());
        assert!(!headers.contains_key(AUTHORIZATION));
        config.key_file = Some(tmp.path().join("legacy.key"));
        assert!(credential_headers(&config).is_err());
    }
}
