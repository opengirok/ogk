use super::*;
use chrono::NaiveDate;
use ogk_core::preview::{Claim, DetailRequest, QueryRequest};
use tauri::State;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Activate {
    mode: String,
    account_id: Option<String>,
}

#[tauri::command]
pub async fn account_activate(app: State<'_, Shared>, request: Value) -> Result<Value> {
    let request: Activate = parse(request)?;
    let preview = app.run(|preview| Ok(preview.bootstrap()))?;
    let shared = app.inner().clone();
    local(&app, move |live| {
        live.free()?;
        shared.reset_fixture()?;
        let active = match request.mode.as_str() {
            "live" => {
                let requested = request.account_id.or(live.db.query_row(
                    "select default_account from preferences",
                    [],
                    |r| r.get(0),
                )?);
                if let Some(id) = &requested {
                    live.version(id)?;
                }
                requested
            }
            "fixture" if request.account_id.is_none() => live.active.clone(),
            _ => return Err(Error::input()),
        };
        live.db.execute(
            "update preferences set mode=?1, active_account=?2",
            params![request.mode, active],
        )?;
        live.mode = request.mode;
        live.active = active;
        live.invalidate();
        live.bootstrap(preview)
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsRequest {
    account_id: Option<String>,
}

#[tauri::command]
pub async fn settings_get(app: State<'_, Shared>, request: Value) -> Result<Value> {
    let request: SettingsRequest = parse(request)?;
    local(&app, move |live| {
        live.settings(request.account_id.as_deref())
    })
    .await
}

impl Live {
    pub(super) fn settings(&self, requested: Option<&str>) -> Result<Value> {
        let default: Option<String> =
            self.db
                .query_row("select default_account from preferences", [], |r| r.get(0))?;
        let id = requested.or(self.active.as_deref()).or(default.as_deref());
        let account = if let Some(id) = id {
            let (name, remembered, portal_checked): (String, bool, Option<String>) = self
                .db
                .query_row(
                    "select name, portal_vault is not null, portal_checked from accounts where id=?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?
                .ok_or_else(Error::reference)?;
            let folder = self
                .destination(id)?
                .map(|d| json!({"folderRef":d.folder_ref,"displayPath":d.display()}));
            let (project, db_vault, checked): (Option<String>, Option<String>, Option<String>) =
                self.db.query_row(
                    "select db_project, db_vault, db_checked from settings where account_id=?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )?;
            let db = if let Some(project) = project {
                let project: supabase::Project = decode(&project)?;
                json!({"state":if self.db_sessions.contains_key(id) {"connected"} else if db_vault.is_some() {"saved"} else {"needsAuth"},
                    "host":project.host,"email":project.email,"ownerId":project.owner_id,"checkedAt":checked,"schemaVersion":1})
            } else {
                json!({"state":"disconnected"})
            };
            let git = self.git_config(id)?.map(|config| config.public());
            json!({"id":id,"name":name,"authenticated":self.sessions.contains_key(id),"remembered":remembered,
                "portalCheckedAt":portal_checked,"folder":folder,"db":db,"git":git})
        } else {
            Value::Null
        };
        let pending: bool =
            self.db
                .query_row("select exists (select 1 from vault_cleanup)", [], |r| {
                    r.get(0)
                })?;
        Ok(
            json!({"accounts":self.accounts()?,"account":account,"defaultAccountId":default,
            "mode":self.mode,"activeAccountId":self.active,"busy":self.writer.is_some(),"vaultCleanupPending":pending}),
        )
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChallengeRequest {
    account_id: Option<String>,
    challenge_id: Option<String>,
    action: String,
}

#[tauri::command]
pub async fn portal_challenge(app: State<'_, Shared>, request: Value) -> Result<Value> {
    let request: ChallengeRequest = parse(request)?;
    let app = app.inner();
    let action = request.action.clone();
    let target = request.account_id.clone();
    let (epoch, portal, challenge, new_ref) = local(app, move |live| {
        let existing = request.challenge_id.as_deref();
        if let Some(account) = request.account_id.as_deref() {
            live.active(account)?;
        }
        if matches!(request.action.as_str(), "new" | "refresh") {
            live.free()?;
            live.challenges.clear();
            let reference = id();
            // A ticket also invalidates an earlier challenge still waiting for its HTTP response.
            live.challenges_ticket(reference.clone());
            return Ok((live.epoch, live.portal.clone(), None, reference));
        }
        let reference = existing.ok_or_else(Error::reference)?;
        let slot = live.challenges.get(reference).filter(|slot| {
            slot.epoch == live.epoch
                && slot.account == request.account_id
                && slot.at.elapsed() < CHALLENGE_AGE
        });
        let challenge = match request.action.as_str() {
            "audio" => Some(
                slot.ok_or_else(|| Error::new("CHALLENGE_EXPIRED"))?
                    .challenge
                    .clone(),
            ),
            "cancel" => {
                if slot.is_some() || live.challenge_ticket.as_deref() == Some(reference) {
                    live.challenges.remove(reference);
                    live.challenge_ticket = None;
                }
                None
            }
            _ => return Err(Error::input()),
        };
        Ok((live.epoch, live.portal.clone(), challenge, reference.into()))
    })
    .await?;
    let media = if let Some(challenge) = challenge {
        let media = challenge.media(true).await?;
        let reference = new_ref.clone();
        local(app, move |live| {
            if live.epoch != epoch || !live.challenges.contains_key(&reference) {
                return Err(Error::new("CHALLENGE_EXPIRED"));
            }
            Ok(())
        })
        .await?;
        media
    } else if action == "cancel" {
        return Ok(Value::Null);
    } else {
        let (challenge, media) = portal.challenge().await?;
        let reference = new_ref.clone();
        local(app, move |live| {
            if live.epoch != epoch || live.challenge_ticket.as_deref() != Some(&reference) {
                return Err(Error::new("CHALLENGE_EXPIRED"));
            }
            live.challenges.insert(
                reference,
                ChallengeSlot {
                    epoch,
                    account: target,
                    at: Instant::now(),
                    challenge,
                },
            );
            Ok(())
        })
        .await?;
        media
    };
    Ok(json!({"challengeId":new_ref,"mime":media.mime,"bytes":media.bytes}))
}

impl Live {
    fn challenges_ticket(&mut self, ticket: String) {
        self.challenge_ticket = Some(ticket);
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Connect {
    name: String,
    login: String,
    password: String,
    remember: bool,
    challenge_id: String,
    captcha: String,
    idempotency_key: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reauth {
    account_id: String,
    use_saved: bool,
    login: Option<String>,
    password: Option<String>,
    remember: Option<bool>,
    challenge_id: String,
    captcha: String,
    idempotency_key: String,
}

#[derive(Deserialize, Serialize)]
struct LoginSecret {
    login: String,
    password: String,
}

fn validate_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        Err(Error::input())
    } else {
        Ok(name.into())
    }
}

fn validate_login(secret: &LoginSecret) -> Result<()> {
    if secret.login.is_empty()
        || secret.login.len() > 256
        || secret.login.chars().any(char::is_control)
        || secret.password.is_empty()
        || secret.password.len() > 4096
    {
        Err(Error::input())
    } else {
        Ok(())
    }
}

impl Live {
    fn take_challenge(&mut self, reference: &str, account: Option<&str>) -> Result<ChallengeSlot> {
        self.free()?;
        if let Some(account) = account {
            self.active(account)?;
        }
        let slot = self
            .challenges
            .remove(reference)
            .filter(|slot| {
                slot.epoch == self.epoch
                    && slot.account.as_deref() == account
                    && slot.at.elapsed() < CHALLENGE_AGE
            })
            .ok_or_else(|| Error::new("CHALLENGE_EXPIRED"))?;
        Ok(slot)
    }
    pub(super) fn new_vault<T: Serialize>(
        &self,
        account: &str,
        service: &str,
        value: &T,
    ) -> Result<String> {
        let reference = format!("{account}.{}", id());
        self.db.execute(
            "insert into vault_cleanup values (?1,?2)",
            params![service, reference],
        )?;
        vault::save(service, &reference, value)?;
        Ok(reference)
    }
    pub(super) fn adopt_vault(
        &self,
        service: &str,
        new: Option<&str>,
        old: Option<&str>,
    ) -> Result<()> {
        if let Some(new) = new {
            self.db.execute(
                "delete from vault_cleanup where service=?1 and reference=?2",
                params![service, new],
            )?;
        }
        if let Some(old) = old {
            self.db.execute(
                "insert or ignore into vault_cleanup values (?1,?2)",
                params![service, old],
            )?;
        }
        Ok(())
    }
    pub(super) fn clean_vault(&self, account: &str) -> Result<()> {
        let mut stmt = self.db.prepare(
            "select service, reference from vault_cleanup where reference like (?1 || '.%')
            and reference not in (select portal_vault from accounts where portal_vault is not null)
            and reference not in (select db_vault from settings where db_vault is not null)",
        )?;
        let rows = stmt.query_map([account], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let entries: Vec<_> = rows.collect::<rusqlite::Result<_>>()?;
        let mut failed = false;
        for (service, reference) in entries {
            if vault::delete(&service, &reference).is_ok() {
                self.db.execute(
                    "delete from vault_cleanup where service=?1 and reference=?2",
                    params![service, reference],
                )?;
            } else {
                failed = true;
            }
        }
        if failed {
            Err(Error::new("VAULT_UNAVAILABLE"))
        } else {
            Ok(())
        }
    }
    fn portal_vault(&self, account: &str) -> Result<Option<String>> {
        self.db
            .query_row(
                "select portal_vault from accounts where id=?1",
                [account],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(Error::reference)
    }
}

#[tauri::command]
pub async fn accounts_connect(app: State<'_, Shared>, request: Value) -> Result<Account> {
    let request: Connect = parse(request)?;
    let name = validate_name(&request.name)?;
    let secret = LoginSecret {
        login: request.login.trim().into(),
        password: request.password,
    };
    validate_login(&secret)?;
    input_key(&request.idempotency_key)?;
    let key = request.idempotency_key;
    let fingerprint = digest(&[
        &name,
        &secret.login,
        if request.remember { "saved" } else { "session" },
    ]);
    let app = app.inner();
    app.check_preview_idle()?;
    let reference = request.challenge_id;
    let ticket = reference.clone();
    let preflight_key = key.clone();
    let preflight_print = fingerprint.clone();
    let (prior, slot) = local(app, move |live| {
        if let Some((old, account)) = live.connection_keys.get(&preflight_key) {
            if old != &preflight_print {
                return Err(Error::input());
            }
            return Ok((Some(account.clone()), None));
        }
        Ok((None, Some(live.take_challenge(&reference, None)?)))
    })
    .await?;
    if let Some(account) = prior {
        return Ok(account);
    }
    let slot = slot.ok_or_else(local_error)?;
    let session = slot
        .challenge
        .login(secret.login.clone(), &secret.password, &request.captcha)
        .await?;
    let shared = app.clone();
    local(app, move |live| {
        live.free()?;
        shared.reset_fixture()?;
        if live.epoch != slot.epoch || live.challenge_ticket.as_deref() != Some(&ticket) {
            return Err(Error::new("CHALLENGE_EXPIRED"));
        }
        let account = Account { id: id(), name };
        let reference = request.remember.then(|| live.new_vault(&account.id, "portal", &secret)).transpose()?;
        let tx = live.db.transaction()?;
        tx.execute("insert into accounts(id,name,login_hash,portal_vault,created_at,portal_checked) values (?1,?2,?3,?4,?5,?5)",
            params![account.id, account.name, digest(&[&account.id, &secret.login]), reference, now()])?;
        tx.execute("insert into settings(account_id) values (?1)", [&account.id])?;
        tx.execute("update preferences set mode='live', active_account=?1, default_account=coalesce(default_account,?1)", [&account.id])?;
        if let Some(reference) = &reference {
            tx.execute("delete from vault_cleanup where service='portal' and reference=?1", [reference])?;
        }
        tx.commit()?;
        live.mode = "live".into();
        live.active = Some(account.id.clone());
        live.invalidate();
        live.sessions.insert(account.id.clone(), session);
        live.connection_keys.insert(key, (fingerprint, account.clone()));
        Ok(account)
    }).await
}

#[tauri::command]
pub async fn accounts_reauth(app: State<'_, Shared>, request: Value) -> Result<Account> {
    let request: Reauth = parse(request)?;
    input_key(&request.idempotency_key)?;
    let app = app.inner();
    let account = request.account_id.clone();
    let ticket = request.challenge_id.clone();
    let op = format!("reauth:{}:{}", account, request.idempotency_key);
    let fingerprint = digest(&[
        &account,
        request.login.as_deref().unwrap_or_default().trim(),
        if request.use_saved {
            "saved"
        } else if request.remember == Some(true) {
            "remember"
        } else {
            "session"
        },
    ]);
    let existing_key = op.clone();
    let existing_fingerprint = fingerprint.clone();
    let (existing, data) = local(app, move |live| {
        live.active(&account)?;
        if let Some((saved, account)) = live.connection_keys.get(&existing_key) {
            if saved != &existing_fingerprint {
                return Err(Error::input());
            }
            return Ok((Some(account.clone()), None));
        }
        let stamp = live.stamp(&account)?;
        let prior = live.portal_vault(&account)?;
        let secret = if request.use_saved && request.login.is_none() && request.password.is_none() {
            vault::get(
                "portal",
                prior
                    .as_deref()
                    .ok_or_else(|| Error::new("VAULT_UNAVAILABLE"))?,
            )?
        } else if !request.use_saved {
            LoginSecret {
                login: request.login.unwrap_or_default().trim().into(),
                password: request.password.unwrap_or_default(),
            }
        } else {
            return Err(Error::input());
        };
        validate_login(&secret)?;
        let expected: String = live.db.query_row(
            "select login_hash from accounts where id=?1",
            [&account],
            |r| r.get(0),
        )?;
        if digest(&[&account, &secret.login]) != expected {
            return Err(Error::new("PORTAL_ID_MISMATCH"));
        }
        let slot = live.take_challenge(&request.challenge_id, Some(&account))?;
        Ok((None, Some((stamp, slot, secret, prior))))
    })
    .await?;
    if let Some(account) = existing {
        return Ok(account);
    }
    let (stamp, slot, secret, prior) = data.ok_or_else(local_error)?;
    let session = slot
        .challenge
        .login(secret.login.clone(), &secret.password, &request.captcha)
        .await?;
    local(app, move |live| {
        live.free()?;
        live.validate(&stamp, None)?;
        if live.challenge_ticket.as_deref() != Some(&ticket) {
            return Err(Error::new("CHALLENGE_EXPIRED"));
        }
        if !request.use_saved {
            let reference = request
                .remember
                .unwrap_or(false)
                .then(|| live.new_vault(&stamp.account, "portal", &secret))
                .transpose()?;
            live.adopt_vault("portal", None, prior.as_deref())?;
            live.db.execute(
                "update accounts set portal_vault=?1 where id=?2",
                params![reference, stamp.account],
            )?;
            live.adopt_vault("portal", reference.as_deref(), None)?;
            let _ = live.clean_vault(&stamp.account);
        }
        live.db.execute(
            "update accounts set portal_checked=?1 where id=?2",
            params![now(), stamp.account],
        )?;
        let name = live.db.query_row(
            "select name from accounts where id=?1",
            [&stamp.account],
            |r| r.get(0),
        )?;
        live.sessions.insert(stamp.account.clone(), session);
        live.invalidate();
        let account = Account {
            id: stamp.account,
            name,
        };
        live.connection_keys
            .insert(op, (fingerprint, account.clone()));
        Ok(account)
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AccountUpdate {
    account_id: String,
    name: Option<String>,
    make_default: Option<bool>,
}

#[tauri::command]
pub async fn accounts_update(app: State<'_, Shared>, request: Value) -> Result<Value> {
    let request: AccountUpdate = parse(request)?;
    local(&app, move |live| {
        live.free()?;
        live.active(&request.account_id)?;
        let tx = live.db.transaction()?;
        if let Some(name) = request.name {
            tx.execute(
                "update accounts set name=?1 where id=?2",
                params![validate_name(&name)?, request.account_id],
            )?;
        }
        if request.make_default == Some(true) {
            tx.execute(
                "update preferences set default_account=?1",
                [&request.account_id],
            )?;
        }
        tx.commit()?;
        live.settings(Some(&request.account_id))
    })
    .await
}

#[tauri::command]
pub async fn accounts_logout(app: State<'_, Shared>, request: Value) -> Result<Value> {
    let request: AccountRef = parse(request)?;
    local(&app, move |live| {
        live.free()?;
        live.active(&request.account_id)?;
        let prior = live.portal_vault(&request.account_id)?;
        live.adopt_vault("portal", None, prior.as_deref())?;
        live.db.execute(
            "update accounts set portal_vault=null where id=?1",
            [&request.account_id],
        )?;
        live.sessions.remove(&request.account_id);
        live.invalidate();
        let removed = live.clean_vault(&request.account_id).is_ok();
        let mut settings = live.settings(Some(&request.account_id))?;
        if !removed {
            settings["warning"] = json!("VAULT_UNAVAILABLE");
        }
        Ok(settings)
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Disconnect {
    account_id: String,
    confirmed: bool,
}

#[tauri::command]
pub async fn accounts_disconnect(app: State<'_, Shared>, request: Value) -> Result<Value> {
    let request: Disconnect = parse(request)?;
    if !request.confirmed {
        return Err(Error::input());
    }
    let app = app.inner();
    let id = request.account_id;
    let account = id.clone();
    let (mut settings, session, clean, available) = local(app, move |live| {
        live.free()?;
        live.active(&account)?;
        let session = live.db_session(&account).ok();
        let portal = live.portal_vault(&id)?;
        let db: Option<String> = live.db.query_row("select db_vault from settings where account_id=?1", [&id], |r| r.get(0))?;
        live.adopt_vault("portal", None, portal.as_deref())?;
        live.adopt_vault("supabase", None, db.as_deref())?;
        let tx = live.db.transaction()?;
        tx.execute("delete from accounts where id=?1", [&id])?;
        tx.execute("update preferences set default_account=coalesce(default_account,(select id from accounts order by created_at limit 1))", [])?;
        tx.execute("update preferences set active_account=default_account", [])?;
        tx.commit()?;
        live.active = live.db.query_row("select active_account from preferences", [], |r| r.get(0))?;
        live.sessions.remove(&id);
        live.db_sessions.remove(&id);
        live.invalidate();
        let clean = live.clean_vault(&id).is_ok();
        let has_session = db.is_none() || session.is_some();
        Ok((live.settings(None)?,session,clean,has_session))
    }).await?;
    let remote = super::database::end_session(session).await && available;
    if !clean {
        settings["warning"] = json!("VAULT_UNAVAILABLE");
    } else if !remote {
        settings["warning"] = json!("DB_LOGOUT_UNCONFIRMED");
    }
    Ok(settings)
}

#[tauri::command]
pub async fn vault_retry_cleanup(app: State<'_, Shared>) -> Result<()> {
    local(&app, |live| {
        live.free()?;
        let accounts = {
            let mut stmt = live
                .db
                .prepare("select distinct substr(reference,1,36) from vault_cleanup")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for account in accounts {
            live.clean_vault(&account)?;
        }
        Ok(())
    })
    .await
}

pub async fn query(app: &Shared, request: QueryRequest) -> Result<Value> {
    let from = NaiveDate::parse_from_str(&request.from, "%Y-%m-%d").map_err(|_| Error::input())?;
    let to = NaiveDate::parse_from_str(&request.to, "%Y-%m-%d").map_err(|_| Error::input())?;
    if from > to
        || to > ogk_core::integrations::today()
        || from.to_string() != request.from
        || to.to_string() != request.to
    {
        return Err(Error::input());
    }
    let generation = request.generation;
    let account = request.account_id;
    let from = request.from;
    let to = request.to;
    let key = request.idempotency_key;
    let fingerprint = digest(&[&account, &from, &to, &generation.to_string()]);
    let account_copy = account.clone();
    let (job, token, stamp, session) = local(app, move |live| {
        let stamp = live.stamp(&account_copy)?;
        let session = live.portal_session(&account_copy)?;
        let (job, token) = live.begin_read(&stamp, "query", &key, &fingerprint)?;
        Ok((job, token, stamp, session))
    })
    .await?;
    let accepted = accepted(&job);
    if let Some(token) = token {
        let app = app.clone();
        task(async move {
            let result = tokio::select! {
                biased;
                _ = token.cancelled() => Err(Error::new("CANCELLED")),
                result = session.list(&account, &from, &to) => result,
            };
            expire_on_error(&app, &stamp, &result).await;
            let result =
                match result {
                    Ok(claims) => local(&app, move |live| {
                        if token.is_cancelled() {
                            return Err(Error::new("CANCELLED"));
                        }
                        live.validate(&stamp, None)?;
                        let snapshot_id = id();
                        let count = claims.len();
                        live.snapshot = Some(LiveSnapshot {
                            data: Snapshot::new(snapshot_id.clone(), claims),
                            from: from.clone(),
                            to: to.clone(),
                            details: HashMap::new(),
                        });
                        live.plans.retain(|_, p| p.snapshot.is_none());
                        Ok(
                            json!({"kind":"query","snapshotId":snapshot_id,"generation":generation,
                        "requestCount":count,"asOf":now(),"from":from,"to":to}),
                        )
                    })
                    .await,
                    Err(error) => Err(error),
                };
            finish_read(&app, job.id, result).await;
        });
    }
    Ok(accepted)
}

pub async fn detail(app: &Shared, request: DetailRequest) -> Result<Value> {
    let owner = request.owner;
    let bill_id = request.bill_id;
    let (claim, detail) = {
        let owner = owner.clone();
        let bill_id = bill_id.clone();
        local(app, move |live| {
            let snapshot = live.snapshot(&owner)?;
            let claim = snapshot
                .data
                .claims()
                .iter()
                .find(|claim| claim.id() == bill_id)
                .cloned()
                .ok_or_else(Error::reference)?;
            Ok((claim, snapshot.details.get(&bill_id).cloned()))
        })
        .await?
    };
    if let Some(detail) = detail {
        return Ok(metadata_only(&detail.claim));
    }
    if claim.row.dept_sn.is_none() {
        return Ok(metadata_only(&claim));
    }
    let owner_copy = owner.clone();
    let (stamp, session) = local(app, move |live| {
        Ok((
            live.stamp(&owner_copy.account_id)?,
            live.portal_session(&owner_copy.account_id)?,
        ))
    })
    .await?;
    let built = claim_detail(app, &stamp, &session, &claim).await?;
    let detail = local(app, move |live| {
        live.validate(&stamp, Some(&owner.snapshot_id))?;
        let details = &mut live.snapshot.as_mut().unwrap().details;
        Ok(details.entry(bill_id).or_insert(built).clone())
    })
    .await?;
    Ok(metadata_only(&detail.claim))
}

pub(super) async fn claim_detail(
    app: &Shared,
    stamp: &Stamp,
    session: &portal::Session,
    claim: &Claim,
) -> Result<portal::Detail> {
    let dept = claim.row.dept_sn.as_deref().ok_or_else(Error::reference)?;
    let result = session
        .detail(
            &stamp.account,
            &claim.row.registration_proc_number,
            dept,
            claim.row.open_status_code.as_deref().unwrap_or_default(),
        )
        .await;
    expire_on_error(app, stamp, &result).await;
    result
}

pub(super) async fn expire_on_error<T>(app: &Shared, stamp: &Stamp, result: &Result<T>) {
    if result.as_ref().is_err_and(|e| e.code == "AUTH_EXPIRED") {
        let stamp = stamp.clone();
        let _ = local(app, move |live| {
            live.validate(&stamp, None)?;
            live.sessions.remove(&stamp.account);
            Ok(())
        })
        .await;
    }
}
