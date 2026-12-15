use super::{accounts::expire_on_error, *};
use ogk_core::preview::{Exclusion, StartRequest};
use tauri::State;

#[derive(Clone)]
pub(super) struct DbReview {
    rows: Vec<supabase::Row>,
    host: String,
    project: supabase::Project,
    summary: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DbConnect {
    account_id: String,
    project_url: String,
    publishable_key: String,
    email: String,
    password: String,
    remember: bool,
}

#[tauri::command]
pub async fn db_connect(app: State<'_, Shared>, request: Value) -> Result<Value> {
    let request: DbConnect = parse(request)?;
    let account = request.account_id.clone();
    let app = app.inner();
    let stamp = local(app, move |live| {
        live.free()?;
        live.stamp(&account)
    })
    .await?;
    let session = supabase::Session::connect(
        &request.project_url,
        request.publishable_key,
        request.email.trim(),
        &request.password,
        &stamp.account,
    )
    .await?;
    local(app, move |live| {
        live.free()?;
        live.validate(&stamp, None)?;
        let project = session.project.clone();
        let reference = request
            .remember
            .then(|| live.new_vault(&stamp.account, "supabase", &session.secret()))
            .transpose()?;
        let prior = live.db_vault(&stamp.account)?;
        live.adopt_vault("supabase", None, prior.as_deref())?;
        let checked = now();
        live.db.execute(
            "update settings set db_project=?1, db_vault=?2, db_checked=?3 where account_id=?4",
            params![serialize(&project)?, reference, checked, stamp.account],
        )?;
        live.adopt_vault("supabase", reference.as_deref(), None)?;
        live.db_sessions.insert(
            stamp.account.clone(),
            Arc::new(tokio::sync::Mutex::new(session)),
        );
        live.bump(&stamp.account)?;
        let _ = live.clean_vault(&stamp.account);
        Ok(db_status(&project, &checked))
    })
    .await
}

fn db_status(project: &supabase::Project, checked: &str) -> Value {
    json!({"state":"connected","host":project.host,"email":project.email,"ownerId":project.owner_id,
        "checkedAt":checked,"schemaVersion":1})
}

impl Live {
    fn db_vault(&self, account: &str) -> Result<Option<String>> {
        Ok(self.db.query_row(
            "select db_vault from settings where account_id=?1",
            [account],
            |r| r.get(0),
        )?)
    }

    pub(super) fn db_session(&mut self, account: &str) -> Result<DbSession> {
        self.active(account)?;
        if let Some(session) = self.db_sessions.get(account) {
            return Ok(session.clone());
        }
        let (project, reference): (Option<String>, Option<String>) = self.db.query_row(
            "select db_project, db_vault from settings where account_id=?1",
            [account],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let project = project.ok_or_else(|| Error::new("DB_NOT_CONNECTED"))?;
        let reference = reference.ok_or_else(|| Error::new("DB_AUTH_REQUIRED"))?;
        let secret = vault::get("supabase", &reference)?;
        let session = Arc::new(tokio::sync::Mutex::new(supabase::Session::restore(
            decode(&project)?,
            secret,
        )?));
        self.db_sessions.insert(account.into(), session.clone());
        Ok(session)
    }
}

async fn ensure(app: &Shared, stamp: &Stamp, session: &mut supabase::Session) -> Result<()> {
    let refreshed = session.ensure().await;
    if refreshed
        .as_ref()
        .is_err_and(|e| e.code == "DB_AUTH_REQUIRED")
    {
        let stamp = stamp.clone();
        let _ = local(app, move |live| {
            live.validate(&stamp, None)?;
            live.db_sessions.remove(&stamp.account);
            live.db.execute(
                "update settings set db_checked=null where account_id=?1",
                [&stamp.account],
            )?;
            Ok(())
        })
        .await;
    }
    if !refreshed? {
        return Ok(());
    }
    let stamp = stamp.clone();
    let secret = session.secret();
    local(app, move |live| {
        live.validate(&stamp, None)?;
        if let Some(prior) = live.db_vault(&stamp.account)? {
            let reference = live.new_vault(&stamp.account, "supabase", &secret)?;
            live.adopt_vault("supabase", None, Some(&prior))?;
            live.db.execute(
                "update settings set db_vault=?1 where account_id=?2",
                params![reference, stamp.account],
            )?;
            live.adopt_vault("supabase", Some(&reference), None)?;
            let _ = live.clean_vault(&stamp.account);
        }
        Ok(())
    })
    .await?;
    session.mark_refresh_saved();
    Ok(())
}

#[tauri::command]
pub async fn db_check(app: State<'_, Shared>, request: Value) -> Result<Value> {
    let request: AccountRef = parse(request)?;
    let app = app.inner();
    let (stamp, session) = local(app, move |live| {
        Ok((
            live.stamp(&request.account_id)?,
            live.db_session(&request.account_id)?,
        ))
    })
    .await?;
    let mut session = session.lock().await;
    ensure(app, &stamp, &mut session).await?;
    session.check(&stamp.account).await?;
    let project = session.project.clone();
    local(app, move |live| {
        live.validate(&stamp, None)?;
        let checked = now();
        live.db.execute(
            "update settings set db_checked=?1 where account_id=?2",
            params![checked, stamp.account],
        )?;
        Ok(db_status(&project, &checked))
    })
    .await
}

pub(super) async fn end_session(session: Option<DbSession>) -> bool {
    if let Some(session) = session {
        let mut session = session.lock().await;
        session.ensure().await.is_ok() && session.end().await.is_ok()
    } else {
        true
    }
}

#[tauri::command]
pub async fn db_disconnect(app: State<'_, Shared>, request: Value) -> Result<Value> {
    let request: AccountRef = parse(request)?;
    let app = app.inner();
    let (session, removed, persisted) = local(app, move |live| {
        live.free()?;
        live.active(&request.account_id)?;
        let prior = live.db_vault(&request.account_id)?;
        let session = live.db_session(&request.account_id).ok();
        live.adopt_vault("supabase", None, prior.as_deref())?;
        live.db.execute(
            "update settings set db_project=null,db_vault=null,db_checked=null where account_id=?1",
            [&request.account_id],
        )?;
        live.db_sessions.remove(&request.account_id);
        live.bump(&request.account_id)?;
        Ok((
            session,
            live.clean_vault(&request.account_id).is_ok(),
            prior.is_some(),
        ))
    })
    .await?;
    let had_session = session.is_some();
    let remote = end_session(session).await && (!persisted || had_session);
    Ok(
        json!({"state":"disconnected","warning":if !removed { Some("VAULT_UNAVAILABLE") }
        else if !remote { Some("DB_LOGOUT_UNCONFIRMED") } else { None }}),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlanDb {
    account_id: String,
    snapshot_id: Option<String>,
    kind: String,
    retry_job_id: Option<String>,
}

struct Target {
    number: String,
    dept: String,
    status: String,
    number_label: String,
    agency: String,
}

#[tauri::command]
pub async fn db_plan(app: State<'_, Shared>, request: Value) -> Result<Value> {
    let request: PlanDb = parse(request)?;
    let account = request.account_id;
    let kind = request.kind;
    if !matches!(kind.as_str(), "period" | "pending") {
        return Err(Error::input());
    }
    let snapshot_id = request.snapshot_id;
    let retry_id = request.retry_job_id;
    let app = app.inner();
    let initial = {
        let account = account.clone();
        let snapshot_id = snapshot_id.clone();
        let kind = kind.clone();
        local(app, move |live| {
            let stamp = live.stamp(&account)?;
            let mut targets = Vec::new();
            let mut excluded = Vec::new();
            let mut range = None;
            let mut retry = None;
            if let Some(job_id) = retry_id {
                let job = live.job(&JobRef {
                    account_id: account.clone(),
                    job_id,
                })?;
                if job.kind.as_deref() != Some("db_sync")
                    || !matches!(
                        job.status.as_str(),
                        "needsReview" | "partial" | "cancelled" | "failed"
                    )
                {
                    return Err(Error::reference());
                }
                let result = job.result.ok_or_else(Error::reference)?;
                if result["scope"] != kind {
                    return Err(Error::new("PLAN_CHANGED"));
                }
                let mut stmt = live.db.prepare(
                    "select item_id from job_items where account_id=?1 and job_id=?2
                    and json_extract(data,'$.state') <> 'confirmed'",
                )?;
                let keys = stmt
                    .query_map(params![account, job.id], |r| r.get::<_, String>(0))?
                    .collect::<rusqlite::Result<std::collections::BTreeSet<_>>>()?;
                retry = Some((
                    result["host"].clone(),
                    result["ownerId"].clone(),
                    result["from"].clone(),
                    result["to"].clone(),
                    keys,
                ));
            }
            if kind == "period" {
                let snapshot = live.snapshot(&Owner {
                    account_id: account.clone(),
                    snapshot_id: snapshot_id.ok_or_else(Error::reference)?,
                })?;
                range = Some((snapshot.from.clone(), snapshot.to.clone()));
                for claim in snapshot.data.claims() {
                    let row = &claim.row;
                    if let Some(dept) = row.dept_sn.clone() {
                        targets.push(Target {
                            number: row.registration_proc_number.clone(),
                            dept,
                            status: row.open_status_code.clone().unwrap_or_default(),
                            number_label: row.registration_number.clone(),
                            agency: claim.agency().into(),
                        });
                    } else {
                        excluded.push(Exclusion {
                            agency: claim.agency().into(),
                            registration_number: row.registration_number.clone(),
                            reason: "원본 식별자 확인 필요".into(),
                        });
                    }
                }
            }
            let database = live.db_session(&account)?;
            let portal = live.portal_session(&account)?;
            let (job, token) = live.begin_read(&stamp, "db_plan", &id(), &kind)?;
            Ok((
                stamp,
                database,
                portal,
                job,
                token.ok_or_else(local_error)?,
                targets,
                excluded,
                range,
                retry,
            ))
        })
        .await?
    };
    let (stamp, database, portal, job, token, mut targets, mut excluded, range, retry) = initial;
    let prepare = async {
        let project = {
            let mut db = database.lock().await;
            ensure(app, &stamp, &mut db).await?;
            if kind == "pending" {
                targets.extend(db.pending(&account).await?.into_iter().map(|row| {
                    Target {
                        number: row.registration_proc_number,
                        dept: row.dept_sn,
                        status: row.open_status_code.unwrap_or_default(),
                        number_label: row.registration_number,
                        agency: row
                            .proc_org_full_name
                            .or(row.proc_org_name)
                            .unwrap_or_default(),
                    }
                }));
            }
            db.project.clone()
        };
        if retry.as_ref().is_some_and(|(host, owner, from, to, _)| {
            host != &project.host
                || owner != &project.owner_id
                || range
                    .as_ref()
                    .is_some_and(|(start, end)| from != start || to != end)
        }) {
            return Err(Error::new("PLAN_CHANGED"));
        }
        let mut rows = Vec::new();
        if let Some((_, _, _, _, keys)) = &retry {
            targets.retain(|target| keys.contains(&digest(&[&target.number, &target.dept])));
            excluded.clear();
        }
        for target in targets {
            let detail = portal
                .detail(&account, &target.number, &target.dept, &target.status)
                .await;
            expire_on_error(app, &stamp, &detail).await;
            let row = match detail {
                Ok(detail) => supabase::Row::from_claim(detail.claim, &project.owner_id, &account),
                Err(error)
                    if matches!(
                        error.code.as_ref(),
                        "PORTAL_FORBIDDEN" | "PORTAL_FORMAT_CHANGED" | "REF_OUT_OF_SCOPE"
                    ) =>
                {
                    None
                }
                Err(error) => return Err(error),
            };
            if let Some(row) = row {
                if retry.is_some() && database.lock().await.matches(&account, &row).await? {
                    excluded.push(Exclusion {
                        agency: target.agency,
                        registration_number: target.number_label,
                        reason: "이미 반영됨".into(),
                    });
                } else {
                    rows.push(row);
                }
            } else {
                excluded.push(Exclusion {
                    agency: target.agency,
                    registration_number: target.number_label,
                    reason: "청구 상세 확인 필요".into(),
                });
            }
        }
        let plan_id = id();
        let summary = json!({"kind":"db_plan","planId":plan_id,"host":project.host,"ownerId":project.owner_id,"email":project.email,
            "table":supabase::TABLE,"columns":supabase::COLUMNS.split(',').collect::<Vec<_>>(),"count":rows.len(),
            "excluded":excluded,"asOf":now(),"scope":kind,"from":range.as_ref().map(|r|&r.0),"to":range.as_ref().map(|r|&r.1)});
        Ok(DbReview {
            rows,
            host: project.host.clone(),
            project,
            summary,
        })
    };
    let result = tokio::select! {
        biased;
        _ = token.cancelled() => Err(Error::new("CANCELLED")),
        result = prepare => result,
    };
    let result = match result {
        Ok(review) => {
            local(app, move |live| {
                if token.is_cancelled() {
                    return Err(Error::new("CANCELLED"));
                }
                live.validate(&stamp, snapshot_id.as_deref())?;
                let summary = review.summary.clone();
                let id = summary["planId"]
                    .as_str()
                    .ok_or_else(local_error)?
                    .to_owned();
                live.remember_plan(stamp, snapshot_id, id, Review::Database(review));
                Ok(summary)
            })
            .await
        }
        Err(error) => Err(error),
    };
    finish_read(app, job.id, result.clone()).await;
    result
}

#[tauri::command]
pub async fn review_cancel(app: State<'_, Shared>, request: Value) -> Result<()> {
    let request: AccountRef = parse(request)?;
    local(&app, move |live| {
        live.active(&request.account_id)?;
        for (job, token) in live.read_jobs.values() {
            if job.account_id == request.account_id
                && job.status == "running"
                && matches!(
                    job.kind.as_deref(),
                    Some("db_plan" | "git_plan" | "download_plan")
                )
            {
                token.cancel();
            }
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn db_start(app: State<'_, Shared>, request: Value) -> Result<Value> {
    let request: StartRequest = parse(request)?;
    let app = app.inner();
    let (job, launch) = local(app, move |live| {
        let account = request.plan.account_id;
        let plan_id = request.plan.plan_id;
        if let Some(job) = live.existing(&account,"db_sync",&request.idempotency_key,&plan_id)? { return Ok((job,None)); }
        let reviewed = live.reviewed(&account,&plan_id)?;
        let Review::Database(review) = &reviewed.review else { return Err(Error::reference()); };
        if review.rows.is_empty() { return Err(Error::input()); }
        let stamp = reviewed.stamp.clone();
        let review = review.clone();
        let db = live.db_session(&account)?;
        let mut job = new_job(&account,"db_sync","DB 동기화".into(),review.host.clone());
        job.result = Some(json!({"kind":"db_sync","host":review.host,"ownerId":review.project.owner_id,
            "scope":review.summary["scope"],"from":review.summary["from"],"to":review.summary["to"],"total":review.rows.len(),"confirmed":0}));
        let items = row_fingerprints(&review.rows)?;
        let token = live.begin_write(&job,&request.idempotency_key,&plan_id,&items)?;
        live.plans.remove(&plan_id);
        Ok((job,Some((stamp,review,db,token))))
    }).await?;
    let response = accepted(&job);
    if let Some((stamp, review, db, token)) = launch {
        let app = app.clone();
        task(async move {
            let mut job = job;
            let result = sync_rows(&app, &stamp, &review, db, &token, &mut job).await;
            complete(&app, job, result, token.is_cancelled()).await;
        });
    }
    Ok(response)
}

async fn sync_rows(
    app: &Shared,
    stamp: &Stamp,
    review: &DbReview,
    db: DbSession,
    token: &CancellationToken,
    job: &mut Job,
) -> Result<()> {
    let mut db = db.lock().await;
    if db.project.host != review.project.host || db.project.owner_id != review.project.owner_id {
        return Err(Error::new("PLAN_CHANGED"));
    }
    for batch in review.rows.chunks(50) {
        if token.is_cancelled() {
            return Ok(());
        }
        ensure(app, stamp, &mut db).await?;
        let entries = row_fingerprints(batch)?;
        journal(app, job, &entries, "inFlight").await?;
        db.upsert(&stamp.account, batch).await?;
        job.seq += 1;
        job.saved += batch.len();
        job.result.as_mut().ok_or_else(local_error)?["confirmed"] = json!(job.saved);
        journal(app, job, &entries, "confirmed")
            .await
            .map_err(|_| Error::new("REMOTE_OUTCOME_UNKNOWN"))?;
        publish_progress(app, job)
            .await
            .map_err(|_| Error::new("REMOTE_OUTCOME_UNKNOWN"))?;
    }
    Ok(())
}

fn row_fingerprints(rows: &[supabase::Row]) -> Result<Vec<(String, String)>> {
    rows.iter()
        .map(|row| {
            let key = digest(&[&row.registration_proc_number, &row.dept_sn]);
            Ok((key, digest(&[&serialize(row)?])))
        })
        .collect()
}

async fn journal(
    app: &Shared,
    job: &Job,
    entries: &[(String, String)],
    state: &'static str,
) -> Result<()> {
    let entries = entries.to_vec();
    let job = job.clone();
    local(app, move |live| {
        let tx = live.db.transaction()?;
        for (key,hash) in entries {
            tx.execute("insert into job_items values (?1,?2,?3,?4) on conflict(account_id,job_id,item_id) do update set data=excluded.data",
                params![job.account_id,job.id,key,serialize(&json!({"sha256":hash,"state":state}))?])?;
        }
        tx.commit()?;
        Ok(())
    }).await
}
