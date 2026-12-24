//! The local Atlas server syncs note text with the optional Cloudflare workspace.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use reqwest::{Client, Url};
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
    key: String,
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
        let key = std::fs::read_to_string(config.key_file)
            .context("Could not read the phone sync key file")?;
        let key = key.trim();
        if !(32..=128).contains(&key.len())
            || !key
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            bail!(
                "The phone sync key must contain 32–128 letters, digits, hyphens, or underscores"
            );
        }
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(20))
            .build()?;
        Ok(Self {
            endpoint,
            client,
            key: key.into(),
        })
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
                .bearer_auth(&self.key)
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
            .bearer_auth(&self.key)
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

async fn sync(cloud: &Cloud, state: &AppState) -> Result<()> {
    let root = state.store.root();
    let (workspace, mut remote) = cloud.snapshot().await?;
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
    Ok(())
}

pub fn start(state: AppState, config: PhoneSyncConfig) -> Result<()> {
    let cloud = Cloud::open(config)?;
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(20));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Err(error) = sync(&cloud, &state).await {
                tracing::warn!("phone Notes sync paused: {error}");
            }
        }
    });
    Ok(())
}
