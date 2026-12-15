mod accounts;
mod database;
mod downloads;
mod files;
mod git;
mod publishing;
mod vault;

pub use accounts::{
    account_activate, accounts_connect, accounts_disconnect, accounts_logout, accounts_reauth,
    accounts_update, detail as bill_detail, portal_challenge, query, settings_get,
    vault_retry_cleanup,
};
pub use database::*;
pub use downloads::{
    folders_pick, get_plan as get_download_plan, plan as download_plan, retry as retry_download,
    start as start_download,
};
pub use publishing::*;

use crate::Shared;
use chrono::Utc;
use ogk_core::{
    integrations::{
        portal::{self, Portal},
        supabase,
    },
    preview::{self, Account, Error, Job, JobRef, Owner, Result, Snapshot},
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

const PLAN_AGE: Duration = Duration::from_secs(600);
const CHALLENGE_AGE: Duration = Duration::from_secs(300);

type DbSession = Arc<tokio::sync::Mutex<supabase::Session>>;

pub struct Live {
    db: Connection,
    pub root: PathBuf,
    pub portal: Portal,
    pub active: Option<String>,
    pub mode: String,
    epoch: u64,
    sessions: HashMap<String, portal::Session>,
    db_sessions: HashMap<String, DbSession>,
    snapshot: Option<LiveSnapshot>,
    challenges: HashMap<String, ChallengeSlot>,
    challenge_ticket: Option<String>,
    read_jobs: HashMap<String, (Job, CancellationToken)>,
    read_keys: HashMap<(String, String, String), (String, String)>,
    writer: Option<(String, CancellationToken)>,
    plans: HashMap<String, Reviewed>,
    checks: HashMap<String, (Stamp, Instant, git::Check)>,
    connection_keys: HashMap<String, (String, Account)>,
}

struct LiveSnapshot {
    data: Snapshot,
    from: String,
    to: String,
    details: HashMap<String, portal::Detail>,
}

struct ChallengeSlot {
    epoch: u64,
    account: Option<String>,
    at: Instant,
    challenge: portal::Challenge,
}

#[derive(Clone, PartialEq)]
struct Stamp {
    account: String,
    epoch: u64,
    version: i64,
}

enum Review {
    Download(downloads::DownloadReview),
    Database(database::DbReview),
    Git(publishing::GitReview),
}

struct Reviewed {
    at: Instant,
    stamp: Stamp,
    snapshot: Option<String>,
    review: Review,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountRef {
    account_id: String,
}

fn parse<T: DeserializeOwned>(request: Value) -> Result<T> {
    serde_json::from_value(request).map_err(|_| Error::input())
}

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}
fn now() -> String {
    Utc::now().to_rfc3339()
}
fn valid_id(value: &str) -> bool {
    uuid::Uuid::parse_str(value).is_ok_and(|id| id.to_string() == value)
}
fn input_key(key: &str) -> Result<()> {
    if key.is_empty() || key.len() > 100 {
        Err(Error::input())
    } else {
        Ok(())
    }
}
fn digest(parts: &[&str]) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part);
    }
    hex(&hash.finalize())
}
fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(char::from(DIGITS[usize::from(byte >> 4)]));
        text.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    text
}
fn serialize<T: Serialize>(value: &T) -> Result<String> {
    Ok(serde_json::to_string(value)?)
}
fn decode<T: DeserializeOwned>(value: &str) -> Result<T> {
    Ok(serde_json::from_str(value)?)
}
fn local_error() -> Error {
    Error::new("LOCAL_DATA_ERROR")
}

async fn local<T: Send + 'static>(
    app: &Shared,
    operation: impl FnOnce(&mut Live) -> Result<T> + Send + 'static,
) -> Result<T> {
    let app = app.clone();
    tokio::task::spawn_blocking(move || app.live(operation))
        .await
        .map_err(|_| local_error())?
}

fn task(future: impl std::future::Future<Output = ()> + Send + 'static) {
    tauri::async_runtime::spawn(future);
}

impl Live {
    pub fn open(root: &Path) -> Result<Self> {
        let db = Connection::open(root.join("ogk.sqlite3"))?;
        db.execute_batch("pragma foreign_keys = on; pragma secure_delete = on;")?;
        let version = db.query_row("pragma user_version", [], |r| r.get::<_, i64>(0))?;
        match version {
            0 => db.execute_batch(include_str!("schema.sql"))?,
            1 => {}
            _ => return Err(local_error()),
        }
        let (mode, active): (String, Option<String>) =
            db.query_row("select mode, active_account from preferences", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        let mut live = Self {
            db,
            root: root.into(),
            portal: Portal::default(),
            mode,
            active,
            epoch: 0,
            sessions: HashMap::new(),
            db_sessions: HashMap::new(),
            snapshot: None,
            challenges: HashMap::new(),
            challenge_ticket: None,
            read_jobs: HashMap::new(),
            read_keys: HashMap::new(),
            writer: None,
            plans: HashMap::new(),
            checks: HashMap::new(),
            connection_keys: HashMap::new(),
        };
        live.recover()?;
        Ok(live)
    }

    fn recover(&mut self) -> Result<()> {
        let running = self.read_job_data(
            "select data from jobs where json_extract(data, '$.status') = 'running'",
            [],
        )?;
        for mut job in running {
            downloads::recover_files(self, &mut job)?;
            job.status = if matches!(job.kind.as_deref(), Some("db_sync" | "git_publish")) {
                "needsReview"
            } else {
                "interrupted"
            }
            .into();
            job.seq += 1;
            self.update_job(&job)?;
        }
        Ok(())
    }

    pub fn bootstrap(&self, preview: Value) -> Result<Value> {
        let accounts = if self.mode == "live" {
            json!(self.accounts()?)
        } else {
            preview["accounts"].clone()
        };
        let default: Option<String> =
            self.db
                .query_row("select default_account from preferences", [], |row| {
                    row.get(0)
                })?;
        Ok(json!({
            "contractVersion":1,"mode":self.mode,"features":["integrations"],"accounts":accounts,
            "today":if self.mode == "live" { ogk_core::integrations::today().to_string() } else { preview["today"].as_str().unwrap_or_default().into() },
            "activeAccountId":if self.mode == "live" { self.active.as_deref() } else { None },
            "defaultAccountId":default,
        }))
    }

    fn accounts(&self) -> Result<Vec<Account>> {
        let mut stmt = self
            .db
            .prepare("select id, name from accounts order by created_at, id")?;
        let rows = stmt.query_map([], |r| {
            Ok(Account {
                id: r.get(0)?,
                name: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    fn free(&self) -> Result<()> {
        if self.writer.is_some() {
            Err(Error::new("JOB_BUSY"))
        } else {
            Ok(())
        }
    }
    fn version(&self, account: &str) -> Result<i64> {
        self.db
            .query_row("select version from accounts where id=?1", [account], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or_else(Error::reference)
    }
    fn active(&self, account: &str) -> Result<()> {
        if self.mode == "live" && self.active.as_deref() == Some(account) {
            Ok(())
        } else {
            Err(Error::reference())
        }
    }
    fn stamp(&self, account: &str) -> Result<Stamp> {
        self.active(account)?;
        Ok(Stamp {
            account: account.into(),
            epoch: self.epoch,
            version: self.version(account)?,
        })
    }
    fn validate(&self, stamp: &Stamp, snapshot: Option<&str>) -> Result<()> {
        if &self.stamp(&stamp.account)? != stamp {
            return Err(Error::new("PLAN_CHANGED"));
        }
        if let Some(id) = snapshot {
            self.snapshot(&Owner {
                account_id: stamp.account.clone(),
                snapshot_id: id.into(),
            })?;
        }
        Ok(())
    }
    fn invalidate(&mut self) {
        self.epoch += 1;
        self.snapshot = None;
        self.challenges.clear();
        self.challenge_ticket = None;
        self.plans.clear();
        self.checks.clear();
        self.connection_keys.clear();
        for (_, token) in self.read_jobs.values() {
            token.cancel();
        }
    }
    fn bump(&mut self, account: &str) -> Result<()> {
        self.db.execute(
            "update accounts set version=version+1 where id=?1",
            [account],
        )?;
        self.plans.retain(|_, plan| plan.stamp.account != account);
        self.checks
            .retain(|_, (stamp, _, _)| stamp.account != account);
        if let Some((_, token)) = self
            .read_jobs
            .values()
            .find(|(j, _)| j.status == "running" && j.account_id == account)
        {
            token.cancel();
        }
        Ok(())
    }
    fn snapshot(&self, owner: &Owner) -> Result<&LiveSnapshot> {
        self.active(&owner.account_id)?;
        self.snapshot
            .as_ref()
            .filter(|s| s.data.id() == owner.snapshot_id)
            .ok_or_else(|| Error::new("SNAPSHOT_EXPIRED"))
    }
    pub fn list(&mut self, request: preview::ListRequest) -> Result<Value> {
        self.snapshot(&request.owner)?;
        self.snapshot.as_mut().unwrap().data.list(request)
    }
    pub fn select(&mut self, request: preview::SelectRequest) -> Result<Value> {
        self.snapshot(&request.owner)?;
        self.snapshot.as_mut().unwrap().data.select(request)
    }
    pub fn group(&self, request: preview::GroupRequest) -> Result<Value> {
        let snapshot = self.snapshot(&request.owner)?;
        let mut group = snapshot.data.group(request)?;
        let rows = group["rows"].as_array_mut().ok_or_else(local_error)?;
        for row in rows {
            if let Some(detail) = row["billId"]
                .as_str()
                .and_then(|id| snapshot.details.get(id))
            {
                row["attachments"] = detail.claim.summary()["attachments"].clone();
            }
        }
        Ok(group)
    }
    fn portal_session(&self, account: &str) -> Result<portal::Session> {
        self.active(account)?;
        self.sessions
            .get(account)
            .cloned()
            .ok_or_else(|| Error::new("AUTH_EXPIRED"))
    }

    fn remember_plan(
        &mut self,
        stamp: Stamp,
        snapshot: Option<String>,
        plan_id: String,
        review: Review,
    ) {
        self.plans.retain(|_, plan| plan.at.elapsed() < PLAN_AGE);
        self.plans.insert(
            plan_id,
            Reviewed {
                at: Instant::now(),
                stamp,
                snapshot,
                review,
            },
        );
    }
    fn reviewed(&self, account: &str, plan_id: &str) -> Result<&Reviewed> {
        self.active(account)?;
        let plan = self
            .plans
            .get(plan_id)
            .filter(|plan| plan.at.elapsed() < PLAN_AGE)
            .ok_or_else(|| Error::new("PLAN_CHANGED"))?;
        if plan.stamp.account != account {
            return Err(Error::reference());
        }
        self.validate(&plan.stamp, plan.snapshot.as_deref())?;
        Ok(plan)
    }

    fn begin_read(
        &mut self,
        stamp: &Stamp,
        kind: &str,
        key: &str,
        fingerprint: &str,
    ) -> Result<(Job, Option<CancellationToken>)> {
        input_key(key)?;
        self.validate(stamp, None)?;
        let operation = (stamp.account.clone(), kind.into(), key.into());
        if let Some((id, target)) = self.read_keys.get(&operation) {
            if target != fingerprint {
                return Err(Error::input());
            }
            if let Some((job, _)) = self
                .read_jobs
                .get(id)
                .filter(|(j, _)| j.account_id == stamp.account)
            {
                return Ok((job.clone(), None));
            }
        }
        if self.read_jobs.values().any(|(j, token)| {
            j.status == "running" && j.account_id == stamp.account && !token.is_cancelled()
        }) {
            return Err(Error::new("JOB_BUSY"));
        }
        self.read_jobs.retain(|_, (j, _)| {
            j.status == "running"
                || chrono::DateTime::parse_from_rfc3339(&j.created_at)
                    .is_ok_and(|time| Utc::now().timestamp() - time.timestamp() < 900)
        });
        self.read_keys
            .retain(|_, (id, _)| self.read_jobs.contains_key(id));
        let job = new_job(&stamp.account, kind, String::new(), String::new());
        let token = CancellationToken::new();
        self.read_jobs
            .insert(job.id.clone(), (job.clone(), token.clone()));
        self.read_keys
            .insert(operation, (job.id.clone(), fingerprint.into()));
        Ok((job, Some(token)))
    }
    fn finish_read(&mut self, job_id: &str, result: Result<Value>) -> Result<Job> {
        let (job, token) = self
            .read_jobs
            .get_mut(job_id)
            .ok_or_else(Error::reference)?;
        job.seq += 1;
        match result {
            Ok(result) => {
                job.status = "succeeded".into();
                job.result = Some(result);
            }
            Err(error) => {
                let cancelled = token.is_cancelled() || error.code == "CANCELLED";
                job.status = if cancelled { "cancelled" } else { "failed" }.into();
                job.error = Some(if cancelled {
                    Error::new("CANCELLED")
                } else {
                    error
                });
            }
        }
        Ok(job.clone())
    }
    fn existing(&self, account: &str, kind: &str, key: &str, target: &str) -> Result<Option<Job>> {
        self.active(account)?;
        input_key(key)?;
        let result: Option<(String, String)> = self.db.query_row(
            "select target, data from jobs where account_id=?1 and kind=?2 and operation_key=?3",
            params![account, kind, key], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        match result {
            Some((old, _)) if old != target => Err(Error::input()),
            Some((_, data)) => Ok(Some(decode(&data)?)),
            None => Ok(None),
        }
    }
    fn begin_write(
        &mut self,
        job: &Job,
        key: &str,
        target: &str,
        items: &[(String, String)],
    ) -> Result<CancellationToken> {
        self.free()?;
        let transaction = self.db.transaction()?;
        transaction.execute(
            "insert into jobs values (?1,?2,?3,?4,?5,?6)",
            params![
                job.account_id,
                job.id,
                job.kind,
                key,
                target,
                serialize(job)?
            ],
        )?;
        for (key, hash) in items {
            transaction.execute(
                "insert into job_items values (?1,?2,?3,?4)",
                params![
                    job.account_id,
                    job.id,
                    key,
                    serialize(&json!({"sha256":hash,"state":"planned"}))?
                ],
            )?;
        }
        transaction.commit()?;
        let token = CancellationToken::new();
        self.writer = Some((job.id.clone(), token.clone()));
        Ok(token)
    }
    fn update_job(&self, job: &Job) -> Result<()> {
        self.db.execute(
            "update jobs set data=?1 where account_id=?2 and id=?3",
            params![serialize(job)?, job.account_id, job.id],
        )?;
        Ok(())
    }
    fn finish_write(&mut self, job: &Job) -> Result<()> {
        let stored = self.update_job(job);
        if self.writer.as_ref().is_some_and(|(id, _)| id == &job.id) {
            self.writer = None;
        }
        stored
    }
    fn read_job_data<P: rusqlite::Params>(&self, sql: &str, params: P) -> Result<Vec<Job>> {
        let mut stmt = self.db.prepare(sql)?;
        let rows = stmt.query_map(params, |r| r.get::<_, String>(0))?;
        rows.map(|row| decode(&row?)).collect()
    }
    pub fn jobs(&self, account: &str) -> Result<Vec<Job>> {
        self.active(account)?;
        self.read_job_data(
            "select data from jobs where account_id=?1 order by rowid desc",
            [account],
        )
    }
    pub fn job(&self, request: &JobRef) -> Result<Job> {
        self.active(&request.account_id)?;
        if let Some((job, _)) = self
            .read_jobs
            .get(&request.job_id)
            .filter(|(j, _)| j.account_id == request.account_id)
        {
            return Ok(job.clone());
        }
        let raw: String = self
            .db
            .query_row(
                "select data from jobs where account_id=?1 and id=?2",
                params![request.account_id, request.job_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(Error::reference)?;
        decode(&raw)
    }
    pub fn cancel(&mut self, request: &JobRef) -> Result<Job> {
        let job = self.job(request)?;
        if job.status == "running" {
            if let Some((_, token)) = self.read_jobs.get(&job.id) {
                token.cancel();
            }
            if let Some((_, token)) = self.writer.as_ref().filter(|(id, _)| id == &job.id) {
                token.cancel();
            }
        }
        Ok(job)
    }
}

fn new_job(account: &str, kind: &str, title: String, folder: String) -> Job {
    Job {
        id: id(),
        account_id: account.into(),
        title,
        folder,
        files: Vec::new(),
        saved: 0,
        skipped: 0,
        failed: 0,
        status: "running".into(),
        seq: 0,
        created_at: now(),
        kind: Some(kind.into()),
        result: None,
        error: None,
        items: Vec::new(),
    }
}

fn accepted(job: &Job) -> Value {
    json!({"jobId":job.id})
}

async fn publish_progress(app: &Shared, job: &Job) -> Result<()> {
    let stored = job.clone();
    local(app, move |live| live.update_job(&stored)).await?;
    app.emit_job(job);
    Ok(())
}

async fn complete(app: &Shared, mut job: Job, outcome: Result<()>, cancelled: bool) {
    job.seq += 1;
    if let Err(error) = outcome {
        job.status = match error.code.as_ref() {
            "REMOTE_OUTCOME_UNKNOWN" => "needsReview",
            "CANCELLED" => "cancelled",
            _ if job.saved > 0 => "partial",
            _ => "failed",
        }
        .into();
        job.error = Some(error);
    } else if cancelled
        && !job.result.as_ref().is_some_and(|result| {
            result["remoteConfirmed"] == true
                || (result["kind"] == "db_sync" && result["confirmed"] == result["total"])
                || (result["kind"] == "download" && job.saved == job.files.len())
        })
    {
        job.status = "cancelled".into();
    } else if job.failed == 0 {
        job.status = "succeeded".into();
    } else if job.saved > 0 || job.skipped > 0 {
        job.status = "partial".into();
    } else {
        job.status = "failed".into();
    }
    let stored = job.clone();
    match local(app, move |live| live.finish_write(&stored)).await {
        Ok(()) => app.emit_job(&job),
        Err(error) => app.emit(json!({"kind":"error","jobId":job.id,"accountId":job.account_id,"seq":job.seq,"code":error.code})),
    }
}

async fn finish_read(app: &Shared, job_id: String, result: Result<Value>) {
    if let Ok(job) = local(app, move |live| live.finish_read(&job_id, result)).await {
        app.emit_job(&job);
    }
}

fn metadata_only(claim: &preview::Claim) -> Value {
    let mut value = claim.summary();
    value["body"] = json!(claim.row.request_description);
    value["deptName"] = json!(claim.row.proc_org_dept_name);
    value["files"] = json!(claim.attachments);
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_jobs_and_idempotency_recover_by_account() {
        let root = tempfile::tempdir().unwrap();
        let one = id();
        let two = id();
        let mut live = Live::open(root.path()).unwrap();
        for (account, name) in [(&one, "One"), (&two, "Two")] {
            live.db.execute("insert into accounts(id,name,login_hash,created_at) values (?1,?2,'mock','fixture')",params![account,name]).unwrap();
            live.db
                .execute("insert into settings(account_id) values (?1)", [account])
                .unwrap();
        }
        assert_eq!(live.mode, "fixture");
        live.db
            .execute(
                "update preferences set mode='live',active_account=?1,default_account=?1",
                [&one],
            )
            .unwrap();
        live.mode = "live".into();
        live.active = Some(one.clone());
        let first = live.stamp(&one).unwrap();
        let job = new_job(&one, "git_publish", "fixture".into(), String::new());
        let token = live
            .begin_write(&job, "request-id", "plan-one", &[])
            .unwrap();
        assert_eq!(live.free().unwrap_err().code, "JOB_BUSY");
        assert_eq!(
            live.existing(&one, "git_publish", "request-id", "plan-one")
                .unwrap()
                .unwrap()
                .id,
            job.id
        );
        assert_eq!(
            live.existing(&one, "git_publish", "request-id", "plan-two")
                .err()
                .unwrap()
                .code,
            "INVALID_INPUT"
        );
        assert_eq!(live.jobs(&two).err().unwrap().code, "REF_OUT_OF_SCOPE");
        live.cancel(&JobRef {
            account_id: one.clone(),
            job_id: job.id.clone(),
        })
        .unwrap();
        assert!(token.is_cancelled());
        drop(live);
        let mut live = Live::open(root.path()).unwrap();
        assert_eq!(live.bootstrap(json!({})).unwrap()["activeAccountId"], one);
        assert_eq!(live.jobs(&one).unwrap()[0].status, "needsReview");
        live.active = Some(two.clone());
        live.invalidate();
        assert!(live.validate(&first, None).is_err());
        assert!(live.jobs(&two).unwrap().is_empty());
    }
}
