use super::{
    accounts::{claim_detail, expire_on_error},
    files::{self, Destination, PlannedFile, SavedFile},
    *,
};
use ogk_core::preview::{
    Claim, Exclusion, Plan, PlanRef, PlanRequest, RetryRequest, Scope, StartRequest,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use tauri::State;

#[derive(Clone)]
pub(super) struct DownloadReview {
    plan: Plan,
    folder: Destination,
    files: Vec<DownloadTarget>,
}

#[derive(Clone)]
struct DownloadTarget {
    file: PlannedFile,
    retry: FileRetry,
}

#[derive(Clone, Deserialize, Serialize)]
struct FileRetry {
    number: String,
    dept: String,
    status: String,
    fingerprint: String,
    path: String,
    bytes: u64,
}

#[derive(Deserialize, Serialize)]
struct Item {
    retry: FileRetry,
    outcome: String,
    saved: Option<SavedFile>,
    temporary: Option<files::TemporaryFile>,
}

impl Live {
    pub(super) fn destination(&self, account: &str) -> Result<Option<Destination>> {
        let raw: Option<String> = self
            .db
            .query_row(
                "select data from destinations where account_id=?1",
                [account],
                |r| r.get(0),
            )
            .optional()?;
        raw.map(|raw| decode(&raw)).transpose()
    }

    fn saved_match(
        &self,
        account: &str,
        folder: &Destination,
        fingerprint: &str,
    ) -> Result<Option<SavedFile>> {
        let raw: Option<String> = self
            .db
            .query_row(
                "select data from saved_files where account_id=?1 and folder_ref=?2
            and fingerprint=?3 order by rowid desc limit 1",
                params![account, folder.folder_ref, fingerprint],
                |r| r.get(0),
            )
            .optional()?;
        raw.map(|raw| decode(&raw)).transpose()
    }

    pub(super) fn saved_for_job(&self, account: &str, job: &str) -> Result<Vec<SavedFile>> {
        let mut stmt = self.db.prepare(
            "select data from saved_files where account_id=?1 and job_id=?2 order by rowid",
        )?;
        let rows = stmt.query_map(params![account, job], |r| r.get::<_, String>(0))?;
        rows.map(|row| decode(&row?)).collect()
    }

    fn item(&self, job: &Job, item: &Item) -> Result<()> {
        self.db.execute(
            "insert into job_items values (?1,?2,?3,?4)
            on conflict(account_id,job_id,item_id) do update set data=excluded.data",
            params![
                job.account_id,
                job.id,
                item.retry.fingerprint,
                serialize(item)?
            ],
        )?;
        Ok(())
    }

    fn save_manifest(&mut self, job: &Job, item: &Item) -> Result<()> {
        let saved = item.saved.as_ref().ok_or_else(local_error)?;
        let transaction = self.db.transaction()?;
        transaction.execute(
            "insert or ignore into saved_files values (?1,?2,?3,?4,?5,?6)",
            params![
                job.account_id,
                job.id,
                saved.id,
                saved.destination.folder_ref,
                saved.fingerprint,
                serialize(saved)?
            ],
        )?;
        transaction.execute(
            "update job_items set data=?1 where account_id=?2 and job_id=?3 and item_id=?4",
            params![
                serialize(item)?,
                job.account_id,
                job.id,
                item.retry.fingerprint
            ],
        )?;
        transaction.execute(
            "update jobs set data=?1 where account_id=?2 and id=?3",
            params![serialize(job)?, job.account_id, job.id],
        )?;
        transaction.commit()?;
        Ok(())
    }

    fn work_items(&self, job: &Job) -> Result<Vec<Item>> {
        let mut stmt = self.db.prepare(
            "select data from job_items where account_id=?1 and job_id=?2 order by rowid",
        )?;
        let rows = stmt.query_map(params![job.account_id, job.id], |r| r.get::<_, String>(0))?;
        rows.map(|row| decode(&row?)).collect()
    }

    fn download_job(
        &mut self,
        job: &Job,
        key: &str,
        target: &str,
        files: &[DownloadTarget],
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
        for file in files {
            let item = Item {
                retry: file.retry.clone(),
                outcome: "pending".into(),
                saved: None,
                temporary: None,
            };
            transaction.execute(
                "insert into job_items values (?1,?2,?3,?4)",
                params![
                    job.account_id,
                    job.id,
                    item.retry.fingerprint,
                    serialize(&item)?
                ],
            )?;
        }
        transaction.commit()?;
        let token = CancellationToken::new();
        self.writer = Some((job.id.clone(), token.clone()));
        Ok(token)
    }
}

#[tauri::command]
pub async fn folders_pick(app: State<'_, Shared>, request: Value) -> Result<Value> {
    let request: AccountRef = parse(request)?;
    let app = app.inner();
    let (stamp, root, current) = local(app, move |live| {
        live.free()?;
        Ok((
            live.stamp(&request.account_id)?,
            live.root.clone(),
            live.destination(&request.account_id)?,
        ))
    })
    .await?;
    let mut dialog = rfd::AsyncFileDialog::new().set_title("첨부를 저장할 폴더");
    if let Some(current) = current {
        dialog = dialog.set_directory(current.path);
    }
    let Some(folder) = dialog.pick_folder().await else {
        return Ok(Value::Null);
    };
    let path = folder.path().to_owned();
    local(app, move |live| {
        live.free()?;
        live.validate(&stamp, None)?;
        let mut folder = Destination::pick(&path, &root)?;
        if let Some(old) = live.destination(&stamp.account)? {
            folder.keep_reference(&old);
        }
        live.db.execute(
            "insert into destinations values (?1,?2)
            on conflict(account_id) do update set data=excluded.data",
            params![stamp.account, serialize(&folder)?],
        )?;
        live.bump(&stamp.account)?;
        Ok(json!({"folderRef":folder.folder_ref,"displayPath":folder.display()}))
    })
    .await
}

pub async fn plan(app: &Shared, request: PlanRequest) -> Result<Value> {
    let owner = request.owner;
    let snapshot_id = owner.snapshot_id.clone();
    let (job, token, stamp, session, folder, claims, attachment) = local(app, move |live| {
        let stamp = live.stamp(&owner.account_id)?;
        let folder = live
            .destination(&stamp.account)?
            .filter(|folder| folder.folder_ref == request.folder_ref)
            .ok_or_else(Error::reference)?;
        let snapshot = live.snapshot(&owner)?;
        let scope = request.scope;
        let (claims, attachment) = if let Scope::Attachment { attachment_id } = &scope {
            let bill_id = snapshot
                .details
                .iter()
                .find(|(_, detail)| {
                    detail
                        .claim
                        .attachments
                        .iter()
                        .any(|a| &a.id == attachment_id)
                })
                .map(|(bill, _)| bill)
                .ok_or_else(Error::reference)?;
            (
                vec![snapshot
                    .data
                    .claims()
                    .iter()
                    .find(|claim| &claim.id() == bill_id)
                    .cloned()
                    .ok_or_else(Error::reference)?],
                Some(attachment_id.clone()),
            )
        } else {
            (
                snapshot.data.scope(&scope)?.into_iter().cloned().collect(),
                None,
            )
        };
        let fingerprint = digest(&[
            &owner.account_id,
            &owner.snapshot_id,
            &request.folder_ref,
            &claims.iter().map(Claim::id).collect::<Vec<_>>().join("|"),
            attachment.as_deref().unwrap_or_default(),
        ]);
        let session = live.portal_session(&stamp.account)?;
        let (job, token) = live.begin_read(
            &stamp,
            "download_plan",
            &request.idempotency_key,
            &fingerprint,
        )?;
        Ok((job, token, stamp, session, folder, claims, attachment))
    })
    .await?;
    let accepted = accepted(&job);
    if let Some(token) = token {
        let app = app.clone();
        task(async move {
            let prepared = tokio::select! {
                biased;
                _ = token.cancelled() => Err(Error::new("CANCELLED")),
                prepared = build_review(&app,&stamp,&session,&snapshot_id,folder,claims,attachment) => prepared,
            };
            let result = match prepared {
                Ok(review) => {
                    local(&app, move |live| {
                        if token.is_cancelled() {
                            return Err(Error::new("CANCELLED"));
                        }
                        live.validate(&stamp, Some(&snapshot_id))?;
                        let id = review.plan.id.clone();
                        live.remember_plan(
                            stamp,
                            Some(snapshot_id),
                            id.clone(),
                            Review::Download(review),
                        );
                        Ok(json!({"kind":"download_plan","planId":id}))
                    })
                    .await
                }
                Err(error) => Err(error),
            };
            finish_read(&app, job.id, result).await;
        });
    }
    Ok(accepted)
}

async fn build_review(
    app: &Shared,
    stamp: &Stamp,
    session: &portal::Session,
    snapshot_id: &str,
    folder: Destination,
    claims: Vec<Claim>,
    attachment: Option<String>,
) -> Result<DownloadReview> {
    let mut plan = Plan {
        id: id(),
        account_id: stamp.account.clone(),
        snapshot_id: snapshot_id.into(),
        title: if claims.len() == 1 {
            claims[0].row.request_subject.clone()
        } else {
            "첨부 파일 저장".into()
        },
        folder: folder.display(),
        bill_count: claims.len(),
        files: Vec::new(),
        already_saved: 0,
        excluded: Vec::new(),
    };
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    for claim in &claims {
        if claim.row.dept_sn.is_none() {
            plan.excluded
                .push(exclusion(claim, "원본 식별자 확인 필요"));
            continue;
        }
        let query_stamp = stamp.clone();
        let bill_id = claim.id();
        let snapshot = snapshot_id.to_owned();
        let cached = local(app, move |live| {
            live.validate(&query_stamp, Some(&snapshot))?;
            Ok(live
                .snapshot
                .as_ref()
                .unwrap()
                .details
                .get(&bill_id)
                .cloned())
        })
        .await?;
        let detail = match cached {
            Some(detail) => detail,
            None => match claim_detail(app, stamp, session, claim).await {
                Ok(detail) => {
                    let query_stamp = stamp.clone();
                    let snapshot = snapshot_id.to_owned();
                    let bill_id = claim.id();
                    local(app, move |live| {
                        live.validate(&query_stamp, Some(&snapshot))?;
                        Ok(live
                            .snapshot
                            .as_mut()
                            .unwrap()
                            .details
                            .entry(bill_id)
                            .or_insert(detail)
                            .clone())
                    })
                    .await?
                }
                Err(error)
                    if matches!(
                        error.code.as_ref(),
                        "PORTAL_FORBIDDEN" | "PORTAL_FORMAT_CHANGED"
                    ) =>
                {
                    plan.excluded.push(exclusion(
                        claim,
                        if error.code == "PORTAL_FORBIDDEN" {
                            "접근 제한"
                        } else {
                            "첨부 유형 확인 필요"
                        },
                    ));
                    continue;
                }
                Err(error) => return Err(error),
            },
        };
        if detail.claim.attachment_issue.is_some() || detail.sources.is_empty() {
            plan.excluded
                .push(exclusion(&detail.claim, detail.claim.attachment_reason()));
        }
        for (file, source) in detail.claim.attachments.iter().zip(&detail.sources) {
            if attachment.as_ref().is_some_and(|target| &file.id != target) {
                continue;
            }
            let target = match download_target(&stamp.account, &detail.claim, source) {
                Ok(target) => target,
                Err(_) => {
                    plan.excluded
                        .push(exclusion(&detail.claim, "파일 이름 확인 필요"));
                    continue;
                }
            };
            if !seen.insert(target.file.fingerprint.clone()) {
                continue;
            }
            let account = stamp.account.clone();
            let planned = target.file.clone();
            let check_folder = folder.clone();
            let check = local(app, move |live| {
                check_target(live, &account, &check_folder, &planned)
            })
            .await;
            match check {
                Ok(true) => plan.already_saved += 1,
                Ok(false) => {
                    plan.files.push(target.file.display.clone());
                    files.push(target);
                }
                Err(error) => plan.excluded.push(exclusion(
                    &detail.claim,
                    if error.code == "NAME_COLLISION" {
                        "같은 이름의 파일 있음"
                    } else {
                        "저장 경로 확인 필요"
                    },
                )),
            }
        }
    }
    Ok(DownloadReview {
        plan,
        folder,
        files,
    })
}

fn exclusion(claim: &Claim, reason: &str) -> Exclusion {
    Exclusion {
        agency: claim.agency().into(),
        registration_number: claim.row.registration_number.clone(),
        reason: reason.into(),
    }
}
fn download_target(
    account: &str,
    claim: &Claim,
    source: &portal::FileSource,
) -> Result<DownloadTarget> {
    let row = &claim.row;
    let dept = row.dept_sn.as_deref().ok_or_else(Error::reference)?;
    let file = PlannedFile::new(
        source,
        account,
        &row.registration_proc_number,
        dept,
        &row.request_date,
        &row.request_subject,
        claim.agency(),
        &row.registration_number,
    )?;
    let retry = FileRetry {
        number: row.registration_proc_number.clone(),
        dept: dept.into(),
        status: row.open_status_code.clone().unwrap_or_default(),
        fingerprint: file.fingerprint.clone(),
        path: file.display.name.clone(),
        bytes: source.bytes,
    };
    Ok(DownloadTarget { file, retry })
}

fn check_target(
    live: &Live,
    account: &str,
    folder: &Destination,
    file: &PlannedFile,
) -> Result<bool> {
    let known = live.saved_match(account, folder, &file.fingerprint)?;
    if let Some(saved) = known {
        if saved.bytes == file.source.bytes
            && saved.directory == file.directory
            && saved.filename == file.filename
            && saved.verified(false).is_ok()
        {
            return Ok(true);
        }
    }
    if file.existing(folder)? {
        return Err(Error::new("NAME_COLLISION"));
    }
    Ok(false)
}

pub async fn get_plan(app: &Shared, request: PlanRef) -> Result<Plan> {
    local(app, move |live| {
        match &live.reviewed(&request.account_id, &request.plan_id)?.review {
            Review::Download(review) => Ok(review.plan.clone()),
            _ => Err(Error::reference()),
        }
    })
    .await
}

pub async fn start(app: &Shared, request: StartRequest) -> Result<Value> {
    let (job, launch) = local(app, move |live| {
        let account = request.plan.account_id;
        let id = request.plan.plan_id;
        if let Some(job) = live.existing(&account, "download", &request.idempotency_key, &id)? {
            return Ok((job, None));
        }
        live.free()?;
        let reviewed = live.reviewed(&account, &id)?;
        let stamp = reviewed.stamp.clone();
        let Review::Download(review) = &reviewed.review else {
            return Err(Error::reference());
        };
        let review = review.clone();
        if review.files.is_empty() {
            return Err(Error::new("NO_FILES"));
        }
        for file in &review.files {
            if check_target(live, &account, &review.folder, &file.file)? {
                return Err(Error::new("PLAN_CHANGED"));
            }
        }
        let session = live.portal_session(&account)?;
        let mut job = new_job(&account, "download", review.plan.title, review.plan.folder);
        job.files = review.plan.files;
        job.skipped = review.plan.already_saved;
        job.result = Some(json!({"kind":"download","folderRef":review.folder.folder_ref}));
        let token = live.download_job(&job, &request.idempotency_key, &id, &review.files)?;
        live.plans.remove(&id);
        Ok((
            job,
            Some((stamp, session, review.folder, review.files, token)),
        ))
    })
    .await?;
    let response = accepted(&job);
    if let Some((stamp, session, folder, files, token)) = launch {
        run(app, job, stamp, session, folder, files, token);
    }
    Ok(response)
}

fn run(
    app: &Shared,
    mut job: Job,
    stamp: Stamp,
    session: portal::Session,
    folder: Destination,
    files: Vec<DownloadTarget>,
    token: CancellationToken,
) {
    let app = app.clone();
    task(async move {
        let mut outcome = Ok(());
        for target in files {
            if token.is_cancelled() {
                break;
            }
            let retry = target.retry;
            let to_stage = target.file.clone();
            let write_folder = folder.clone();
            let stored = job.clone();
            let staged_retry = retry.clone();
            let prepared = local(&app, move |live| {
                let (stage, output) = files::stage(write_folder, to_stage)?;
                live.item(
                    &stored,
                    &Item {
                        retry: staged_retry,
                        outcome: "receiving".into(),
                        saved: Some(stage.saved.clone()),
                        temporary: Some(stage.temporary.clone()),
                    },
                )?;
                Ok((stage, output))
            })
            .await;
            let result = match prepared {
                Ok((stage, output)) => tokio::select! {
                    biased;
                    _ = token.cancelled() => break,
                    result = files::download(&session,&target.file.source,stage,output) => result,
                },
                Err(error) => Err(error),
            };
            expire_on_error(&app, &stamp, &result).await;
            let stored_job = job.clone();
            let status = match result {
                Ok(stage) => {
                    let retry = retry.clone();
                    let result = local(&app, move |live| {
                        let staged = Item { retry, outcome: "staged".into(), saved: Some(stage.saved.clone()),
                            temporary: Some(stage.temporary.clone()) };
                        live.item(&stored_job, &staged)?;
                        stage.finish()?;
                        let mut saved = staged;
                        saved.outcome = "saved".into();
                        saved.temporary = None;
                        let mut job = stored_job;
                        job.seq += 1;
                        job.saved += 1;
                        job.items.push(json!({"name":saved.retry.path,"state":"saved","fileId":stage.saved.id,"bytes":stage.saved.bytes}));
                        live.save_manifest(&job,&saved)?;
                        Ok(job)
                    }).await;
                    match result {
                        Ok(update) => {
                            job = update;
                            app.emit_job(&job);
                            continue;
                        }
                        Err(error) => error,
                    }
                }
                Err(error) => error,
            };
            if status.code == "LOCAL_DATA_ERROR" {
                outcome = Err(status);
                break;
            }
            job.seq += 1;
            job.failed += 1;
            job.items
                .push(json!({"name":retry.path,"state":"failed","code":status.code}));
            let stored = job.clone();
            if let Err(error) = local(&app, move |live| {
                let prior = live
                    .work_items(&stored)?
                    .into_iter()
                    .find(|item| item.retry.fingerprint == retry.fingerprint);
                if !prior.is_some_and(|item| item.outcome == "staged") {
                    live.item(
                        &stored,
                        &Item {
                            retry,
                            outcome: "failed".into(),
                            saved: None,
                            temporary: None,
                        },
                    )?;
                }
                live.update_job(&stored)
            })
            .await
            {
                outcome = Err(error);
                break;
            }
            app.emit_job(&job);
            if matches!(
                status.code.as_ref(),
                "AUTH_EXPIRED" | "RATE_LIMITED" | "UPSTREAM_5XX" | "NETWORK_TIMEOUT" | "DISK_FULL"
            ) {
                outcome = Err(status);
                break;
            }
        }
        job.result = Some(json!({"kind":"download","folderRef":folder.folder_ref,
                "counts":{"saved":job.saved,"skipped":job.skipped,"failed":job.failed}}));
        complete(&app, job, outcome, token.is_cancelled()).await;
    });
}

pub(super) fn recover_files(live: &mut Live, job: &mut Job) -> Result<()> {
    if job.kind.as_deref() != Some("download") {
        return Ok(());
    }
    for mut item in live.work_items(job)? {
        let Some((temporary, file)) = item.temporary.take().zip(item.saved.as_ref()) else {
            continue;
        };
        if temporary.recover(file, item.outcome == "staged") {
            job.items.retain(|entry| entry["name"] != item.retry.path);
            job.seq += 1;
            job.saved += 1;
            job.items.push(
                json!({"name":item.retry.path,"state":"saved","fileId":file.id,"bytes":file.bytes}),
            );
            item.outcome = "saved".into();
            live.save_manifest(job, &item)?;
        } else {
            item.outcome = "pending".into();
            item.saved = None;
            live.item(job, &item)?;
        }
    }
    Ok(())
}

pub async fn retry(app: &Shared, request: RetryRequest) -> Result<Value> {
    let account = request.job.account_id;
    let old_id = request.job.job_id;
    let key = request.idempotency_key;
    let target = format!("retry:{old_id}");
    let account_copy = account.clone();
    let key_copy = key.clone();
    let target_copy = target.clone();
    let (existing, state) = local(app, move |live| {
        if let Some(job) = live.existing(&account_copy, "download", &key_copy, &target_copy)? {
            return Ok((Some(job), None));
        }
        live.free()?;
        let mut job = live.job(&JobRef {
            account_id: account_copy.clone(),
            job_id: old_id,
        })?;
        if job.kind.as_deref() != Some("download")
            || matches!(job.status.as_str(), "running" | "succeeded")
        {
            return Err(Error::input());
        }
        recover_files(live, &mut job)?;
        let items = live
            .work_items(&job)?
            .into_iter()
            .filter(|i| i.outcome != "saved")
            .collect::<Vec<_>>();
        if items.is_empty() {
            return Err(Error::new("NO_FILES"));
        }
        let folder = live
            .destination(&account_copy)?
            .filter(|f| {
                job.result
                    .as_ref()
                    .is_some_and(|result| result["folderRef"] == f.folder_ref)
            })
            .ok_or_else(|| Error::new("PLAN_CHANGED"))?;
        Ok((
            None,
            Some((
                live.stamp(&account_copy)?,
                live.portal_session(&account_copy)?,
                folder,
                items,
                job.title,
            )),
        ))
    })
    .await?;
    if let Some(existing) = existing {
        return Ok(accepted(&existing));
    }
    let (stamp, session, folder, items, title) = state.ok_or_else(local_error)?;
    let mut details = HashMap::new();
    let mut files = Vec::new();
    for item in items {
        let retry = item.retry;
        let key = (retry.number.clone(), retry.dept.clone());
        if !details.contains_key(&key) {
            let detail = session
                .detail(&account, &retry.number, &retry.dept, &retry.status)
                .await;
            expire_on_error(app, &stamp, &detail).await;
            details.insert(key.clone(), detail?);
        }
        let detail = &details[&key];
        let approved = detail
            .sources
            .iter()
            .find_map(|source| {
                let target = download_target(&account, &detail.claim, source).ok()?;
                (target.retry.fingerprint == retry.fingerprint
                    && target.retry.path == retry.path
                    && target.retry.bytes == retry.bytes)
                    .then_some(target)
            })
            .ok_or_else(|| Error::new("PLAN_CHANGED"))?;
        files.push(approved);
    }
    let write_stamp = stamp.clone();
    let write_files = files.clone();
    let current_folder = folder.clone();
    let (job, token) = local(app, move |live| {
        live.validate(&write_stamp, None)?;
        let mut job = new_job(
            &write_stamp.account,
            "download",
            title,
            current_folder.display(),
        );
        for file in &write_files {
            if check_target(live, &write_stamp.account, &current_folder, &file.file)? {
                return Err(Error::new("PLAN_CHANGED"));
            }
            job.files.push(file.file.display.clone());
        }
        job.result = Some(json!({"kind":"download","folderRef":current_folder.folder_ref}));
        let token = live.download_job(&job, &key, &target, &write_files)?;
        Ok((job, token))
    })
    .await?;
    let result = accepted(&job);
    run(app, job, stamp, session, folder, files, token);
    Ok(result)
}
