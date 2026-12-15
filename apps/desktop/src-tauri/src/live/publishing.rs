use super::{
    git::{self, Config, Settings, Workspace},
    *,
};
use ogk_core::preview::StartRequest;
use std::collections::BTreeSet;
use tauri::State;

#[derive(Clone)]
pub(super) struct GitReview {
    workspace: Workspace,
    config: Config,
    base: Option<String>,
    changes: Vec<git::Change>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CheckGit {
    account_id: String,
    interactive: bool,
    #[serde(flatten)]
    settings: Settings,
}

#[tauri::command]
pub async fn git_tools(app: State<'_, Shared>, request: Value) -> Result<Value> {
    let request: AccountRef = parse(request)?;
    let root = local(&app, move |live| {
        live.active(&request.account_id)?;
        Ok(live.root.clone())
    })
    .await?;
    git::installed(&root).await
}

#[tauri::command]
pub async fn git_check(app: State<'_, Shared>, request: Value) -> Result<Value> {
    let request: CheckGit = parse(request)?;
    let app = app.inner();
    let (root, stamp) = local(app, move |live| {
        live.free()?;
        Ok((live.root.clone(), live.stamp(&request.account_id)?))
    })
    .await?;
    let check = git::check(&root, request.settings, request.interactive).await?;
    local(app, move |live| {
        live.validate(&stamp, None)?;
        let id = id();
        let mut result = check.info.clone();
        result["checkId"] = json!(id);
        result["remote"] = json!(check.settings.remote);
        result["branch"] = json!(check.settings.branch);
        live.checks
            .retain(|_, (_, start, _)| start.elapsed() < PLAN_AGE);
        live.checks.insert(id, (stamp, Instant::now(), check));
        Ok(result)
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveGit {
    account_id: String,
    check_id: String,
    allow_empty: Option<bool>,
}

#[tauri::command]
pub async fn git_save(app: State<'_, Shared>, request: Value) -> Result<Value> {
    let request: SaveGit = parse(request)?;
    let app = app.inner();
    let (root, stamp, config) = local(app, move |live| {
        live.free()?;
        let (stamp, at, checked) = live
            .checks
            .get(&request.check_id)
            .ok_or_else(|| Error::new("PLAN_CHANGED"))?;
        if stamp.account != request.account_id {
            return Err(Error::reference());
        }
        live.validate(stamp, None)?;
        if at.elapsed() >= PLAN_AGE {
            return Err(Error::new("PLAN_CHANGED"));
        }
        if checked.empty && request.allow_empty != Some(true) {
            return Err(Error::new("GIT_EMPTY_CONFIRM_REQUIRED"));
        }
        let mut settings = checked.settings.clone();
        settings.allow_empty = checked.empty && request.allow_empty == Some(true);
        Ok((live.root.clone(), stamp.clone(), Config::new(settings)))
    })
    .await?;
    Workspace::open(&root, &stamp.account, &config).await?;
    local(app, move |live| {
        live.free()?;
        live.validate(&stamp, None)?;
        live.db.execute(
            "update settings set git_config=?1 where account_id=?2",
            params![serialize(&config)?, stamp.account],
        )?;
        live.bump(&stamp.account)?;
        Ok(config.public())
    })
    .await
}

#[tauri::command]
pub async fn git_disconnect(app: State<'_, Shared>, request: Value) -> Result<Value> {
    let request: AccountRef = parse(request)?;
    local(&app, move |live| {
        live.free()?;
        live.active(&request.account_id)?;
        live.db.execute(
            "update settings set git_config=null where account_id=?1",
            [&request.account_id],
        )?;
        live.bump(&request.account_id)?;
        Ok(json!({"state":"disconnected"}))
    })
    .await
}

impl Live {
    pub(super) fn git_config(&self, account: &str) -> Result<Option<Config>> {
        let data: Option<String> = self
            .db
            .query_row(
                "select git_config from settings where account_id=?1",
                [account],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        data.map(|data| decode(&data)).transpose()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlanGit {
    account_id: String,
    job_id: String,
    file_ids: Vec<String>,
}

#[tauri::command]
pub async fn git_plan(app: State<'_, Shared>, request: Value) -> Result<Value> {
    let request: PlanGit = parse(request)?;
    let account = request.account_id;
    let app = app.inner();
    let (stamp, root, config, files, job, token) = local(app, move |live| {
        live.free()?;
        let stamp = live.stamp(&account)?;
        let config = live
            .git_config(&account)?
            .ok_or_else(|| Error::new("GIT_NOT_CONNECTED"))?;
        let job = live.job(&JobRef {
            account_id: account.clone(),
            job_id: request.job_id,
        })?;
        if job.kind.as_deref() != Some("download") || job.status == "running" {
            return Err(Error::input());
        }
        let ids: BTreeSet<_> = request.file_ids.iter().collect();
        if ids.is_empty() || ids.len() != request.file_ids.len() {
            return Err(Error::input());
        }
        let files: Vec<_> = live
            .saved_for_job(&account, &job.id)?
            .into_iter()
            .filter(|file| ids.contains(&file.id))
            .collect();
        if files.len() != ids.len() {
            return Err(Error::reference());
        }
        let (job, token) = live.begin_read(&stamp, "git_plan", &id(), &job.id)?;
        Ok((
            stamp,
            live.root.clone(),
            config,
            files,
            job,
            token.ok_or_else(local_error)?,
        ))
    })
    .await?;
    let prepare = async {
        let workspace = Workspace::open(&root, &stamp.account, &config).await?;
        let base = workspace.fetch().await?;
        let changes = workspace.changes(base.as_deref(), files).await?;
        Ok(GitReview {
            workspace,
            config,
            base,
            changes,
        })
    };
    let result = tokio::select! {
        biased;
        _ = token.cancelled() => Err(Error::new("CANCELLED")),
        result = prepare => result,
    };
    let result = match result {
        Ok(review) => local(app, move |live| {
            if token.is_cancelled() { return Err(Error::new("CANCELLED")); }
            live.validate(&stamp,None)?;
            let plan_id = id();
            let settings = &review.config.settings;
            let changes: Vec<_> = review.changes.iter().map(|change| json!({"fileId":change.file.id,
                "path":change.path,"state":change.state,"bytes":change.file.bytes})).collect();
            let bytes = review.changes.iter().filter(|change| change.state == "add").map(|change| change.file.bytes).sum::<u64>();
            let summary = json!({"kind":"git_plan","planId":plan_id,"remote":settings.remote,"branch":settings.branch,
                "authorName":settings.author_name,"authorEmail":settings.author_email,"baseOid":review.base,"changes":changes,"bytes":bytes});
            live.remember_plan(stamp,None,plan_id,Review::Git(review));
            Ok(summary)
        }).await,
        Err(error) => Err(error),
    };
    finish_read(app, job.id, result.clone()).await;
    result
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartGit {
    #[serde(flatten)]
    request: StartRequest,
    confirmed: bool,
}

#[tauri::command]
pub async fn git_start(app: State<'_, Shared>, request: Value) -> Result<Value> {
    let request: StartGit = parse(request)?;
    if !request.confirmed {
        return Err(Error::input());
    }
    let app = app.inner();
    let (job,launch) = local(app, move |live| {
        let request = request.request;
        let account = &request.plan.account_id;
        if let Some(job) = live.existing(account,"git_publish",&request.idempotency_key,&request.plan.plan_id)? {
            return Ok((job,None));
        }
        let reviewed = live.reviewed(account,&request.plan.plan_id)?;
        let Review::Git(review) = &reviewed.review else { return Err(Error::reference()); };
        if review.changes.iter().any(|change| change.state == "conflict") { return Err(Error::new("GIT_PATH_CONFLICT")); }
        if !review.changes.iter().any(|change| change.state == "add") { return Err(Error::new("NO_FILES")); }
        let review = review.clone();
        let mut job = new_job(account,"git_publish","Git 게시".into(),review.config.settings.remote.clone());
        job.result = Some(json!({"kind":"git_publish","remote":review.config.settings.remote,"branch":review.config.settings.branch,
            "workspaceId":review.config.instance,"baseOid":review.base,"commitOid":null,"remoteConfirmed":false,
            "changes":review.changes.iter().filter(|change| change.state == "add").count()}));
        let token = live.begin_write(&job,&request.idempotency_key,&request.plan.plan_id,&[])?;
        live.plans.remove(&request.plan.plan_id);
        Ok((job,Some((review,token))))
    }).await?;
    let response = accepted(&job);
    if let Some((review, token)) = launch {
        let app = app.clone();
        task(async move {
            let mut job = job;
            let result = publish(&app, &mut job, review, &token).await;
            complete(&app, job, result, token.is_cancelled()).await;
        });
    }
    Ok(response)
}

async fn publish(
    app: &Shared,
    job: &mut Job,
    review: GitReview,
    token: &CancellationToken,
) -> Result<()> {
    let workspace = review.workspace;
    let base = review.base;
    let preflight = async {
        if workspace.base().await? != base {
            return Err(Error::new("GIT_DIVERGED"));
        }
        workspace
            .commit(base.as_deref(), &review.changes, &job.id)
            .await
    };
    let commit = tokio::select! {
        biased;
        _ = token.cancelled() => return Err(Error::new("CANCELLED")),
        result = preflight => result?,
    };
    let work = job.result.as_mut().ok_or_else(local_error)?;
    work["commitOid"] = json!(commit);
    job.seq += 1;
    publish_progress(app, job).await?;
    push_confirm(&workspace, job, &commit, &base, token).await
}

async fn push_confirm(
    workspace: &Workspace,
    job: &mut Job,
    commit: &str,
    base: &Option<String>,
    token: &CancellationToken,
) -> Result<()> {
    match reconcile(workspace, commit, base).await? {
        Remote::Commit => {
            confirmed(job);
            return Ok(());
        }
        Remote::Base => {}
    }
    if token.is_cancelled() {
        return Err(Error::new("CANCELLED"));
    }
    let push = workspace.push(commit, base.as_deref()).await;
    match reconcile(workspace, commit, base).await? {
        Remote::Commit => {
            confirmed(job);
            Ok(())
        }
        Remote::Base if token.is_cancelled() => Err(Error::new("CANCELLED")),
        Remote::Base => Err(push.err().unwrap_or_else(|| Error::new("GIT_PUSH_FAILED"))),
    }
}

enum Remote {
    Commit,
    Base,
}

async fn reconcile(workspace: &Workspace, commit: &str, base: &Option<String>) -> Result<Remote> {
    let (actual, empty) = workspace
        .remote_state()
        .await
        .map_err(|_| Error::new("REMOTE_OUTCOME_UNKNOWN"))?;
    if actual.as_deref() == Some(commit) {
        Ok(Remote::Commit)
    } else if &actual == base && (actual.is_some() || empty) {
        Ok(Remote::Base)
    } else {
        Err(Error::new("GIT_DIVERGED"))
    }
}

fn confirmed(job: &mut Job) {
    if let Some(result) = &mut job.result {
        result["remoteConfirmed"] = json!(true);
        job.saved = result["changes"].as_u64().unwrap_or(0) as usize;
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Resume {
    account_id: String,
    job_id: String,
    push: bool,
}

#[tauri::command]
pub async fn git_resume(app: State<'_, Shared>, request: Value) -> Result<Value> {
    let request: Resume = parse(request)?;
    let app = app.inner();
    let (mut job, config, root, commit, base, token) = local(app, move |live| {
        live.free()?;
        let mut job = live.job(&JobRef {
            account_id: request.account_id.clone(),
            job_id: request.job_id,
        })?;
        if job.kind.as_deref() != Some("git_publish")
            || !matches!(job.status.as_str(), "failed" | "needsReview" | "cancelled")
        {
            return Err(Error::input());
        }
        let result = job.result.as_ref().ok_or_else(Error::reference)?;
        let config = live
            .git_config(&request.account_id)?
            .filter(|cfg| result["workspaceId"] == cfg.instance)
            .ok_or_else(|| Error::new("PLAN_CHANGED"))?;
        let commit = result["commitOid"]
            .as_str()
            .ok_or_else(|| Error::new("PLAN_CHANGED"))?
            .to_owned();
        let base = result["baseOid"].as_str().map(str::to_owned);
        let token = CancellationToken::new();
        job.status = "running".into();
        job.error = None;
        job.seq += 1;
        live.update_job(&job)?;
        live.writer = Some((job.id.clone(), token.clone()));
        Ok((job, config, live.root.clone(), commit, base, token))
    })
    .await?;
    let response = accepted(&job);
    let app = app.clone();
    task(async move {
        let outcome = async {
            let workspace = Workspace::open(&root, &job.account_id, &config).await?;
            workspace.verify_commit(&job.id, &commit).await?;
            if request.push {
                push_confirm(&workspace, &mut job, &commit, &base, &token).await
            } else {
                match reconcile(&workspace, &commit, &base).await? {
                    Remote::Commit => {
                        confirmed(&mut job);
                        Ok(())
                    }
                    Remote::Base => Err(Error::new("GIT_PUSH_FAILED")),
                }
            }
        }
        .await;
        complete(&app, job, outcome, token.is_cancelled()).await;
    });
    Ok(response)
}
