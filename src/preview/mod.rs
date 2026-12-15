mod model;
#[cfg(test)]
mod tests;
use crate::schema::BillRow;
use chrono::{NaiveDate, Utc};
pub use model::*;
use rusqlite::{params, Connection};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::Path,
};
use unicode_normalization::UnicodeNormalization;

#[derive(Deserialize)]
struct Seed {
    today: String,
    accounts: Vec<Account>,
    claims: Vec<Claim>,
}

pub struct Snapshot {
    id: String,
    claims: Vec<Claim>,
    tokens: HashMap<String, Vec<String>>,
    next_token: u64,
    selection: BTreeSet<String>,
}

pub struct Preview {
    db: Connection,
    today: String,
    accounts: Vec<Account>,
    snapshots: HashMap<String, Snapshot>,
    plans: HashMap<String, Plan>,
    operations: HashMap<(String, &'static str, String), (String, String)>,
    counter: u64,
    instance: String,
}

impl Preview {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }
    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut db: Connection) -> Result<Self> {
        let seed: Seed = serde_json::from_str(include_str!("../../fixtures/desktop-bills.json"))?;
        db.execute_batch(include_str!("schema.sql"))?;
        let tx = db.transaction()?;
        tx.execute("DELETE FROM preview_bills", [])?;
        for claim in &seed.claims {
            let b = &claim.row;
            let dept = b.dept_sn.as_deref().unwrap_or_default();
            tx.execute(
                "INSERT INTO preview_bills VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    b.user_id,
                    b.registration_proc_number,
                    dept,
                    b.registration_number,
                    b.group_id,
                    b.request_date,
                    b.request_subject,
                    serde_json::to_string(b)?,
                    claim.attachment_issue
                ],
            )?;
            for f in &claim.attachments {
                tx.execute(
                    "INSERT INTO preview_attachments VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        f.id,
                        b.user_id,
                        b.registration_proc_number,
                        dept,
                        f.name,
                        f.bytes
                    ],
                )?;
            }
        }
        tx.commit()?;
        let preview = Self {
            db,
            today: seed.today,
            accounts: seed.accounts,
            snapshots: HashMap::new(),
            plans: HashMap::new(),
            operations: HashMap::new(),
            counter: 0,
            instance: Utc::now().timestamp_nanos().to_string(),
        };
        let interrupted_jobs = preview.read_jobs(None)?;
        for mut job in interrupted_jobs
            .into_iter()
            .filter(|job| job.status == "running")
        {
            job.status = "interrupted".into();
            job.seq += 1;
            preview.save_job(&job)?;
        }
        Ok(preview)
    }

    pub fn bootstrap(&self) -> Value {
        json!({"contractVersion":1,"mode":"fixture","today":self.today,"accounts":self.accounts})
    }

    fn id(&mut self, prefix: &str) -> String {
        self.counter += 1;
        format!("{prefix}-{}-{}", self.instance, self.counter)
    }

    fn account(&self, account_id: &str) -> Result<()> {
        if self.accounts.iter().any(|a| a.id == account_id) {
            Ok(())
        } else {
            Err(Error::reference())
        }
    }

    pub fn query(&mut self, req: QueryRequest) -> Result<(String, Vec<Value>)> {
        self.account(&req.account_id)?;
        key(&req.idempotency_key)?;
        let from = date(&req.from)?;
        let to = date(&req.to)?;
        if from > to || to > date(&self.today)? {
            return Err(Error::input());
        }
        let mut claims = Vec::new();
        {
            let mut stmt = self.db.prepare("SELECT row_data, attachment_issue FROM preview_bills WHERE user_id=?1 AND request_date BETWEEN ?2 AND ?3 ORDER BY request_date DESC, registration_number DESC")?;
            let rows = stmt.query_map(params![req.account_id, req.from, req.to], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })?;
            let mut files = self.db.prepare("SELECT id, name, bytes FROM preview_attachments WHERE user_id=?1 AND registration_proc_number=?2 AND dept_sn=?3 ORDER BY id")?;
            for entry in rows {
                let (raw, attachment_issue) = entry?;
                let row: BillRow = serde_json::from_str(&raw)?;
                let attachments = files
                    .query_map(
                        params![
                            row.user_id,
                            row.registration_proc_number,
                            row.dept_sn.as_deref().unwrap_or_default()
                        ],
                        |r| {
                            Ok(Attachment {
                                id: r.get(0)?,
                                name: r.get(1)?,
                                bytes: r.get(2)?,
                            })
                        },
                    )?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                claims.push(Claim {
                    row,
                    attachment_issue,
                    attachments,
                });
            }
        }
        let job_id = self.id("query");
        let snapshot_id = self.id("snapshot");
        let count = claims.len();
        self.plans.retain(|_, p| p.account_id != req.account_id);
        self.snapshots.insert(
            req.account_id.clone(),
            Snapshot::new(snapshot_id.clone(), claims),
        );
        let events = vec![
            json!({"kind":"finished","jobId":job_id,"accountId":req.account_id,"seq":1,"status":"succeeded","result":{
                "kind":"query","snapshotId":snapshot_id,"generation":req.generation,"requestCount":count,"asOf":Utc::now().to_rfc3339()
            }}),
        ];
        Ok((job_id, events))
    }

    fn snapshot(&self, owner: &Owner) -> Result<&Snapshot> {
        self.snapshots
            .get(&owner.account_id)
            .filter(|s| s.id == owner.snapshot_id)
            .ok_or_else(|| {
                if self.snapshots.values().any(|s| s.id == owner.snapshot_id) {
                    Error::reference()
                } else {
                    Error::new("SNAPSHOT_EXPIRED")
                }
            })
    }

    pub fn list(&mut self, req: ListRequest) -> Result<Value> {
        self.snapshot(&req.owner)?;
        self.snapshots
            .get_mut(&req.owner.account_id)
            .ok_or_else(Error::reference)?
            .list(req)
    }
    pub fn select(&mut self, req: SelectRequest) -> Result<Value> {
        self.snapshot(&req.owner)?;
        self.snapshots
            .get_mut(&req.owner.account_id)
            .ok_or_else(Error::reference)?
            .select(req)
    }
    pub fn detail(&self, req: DetailRequest) -> Result<Value> {
        self.snapshot(&req.owner)?;
        self.snapshot(&req.owner)?.detail(req)
    }
    pub fn group(&self, req: GroupRequest) -> Result<Value> {
        self.snapshot(&req.owner)?;
        self.snapshot(&req.owner)?.group(req)
    }
    pub fn plan(&mut self, req: PlanRequest) -> Result<(String, Vec<Value>)> {
        key(&req.idempotency_key)?;
        if req.folder_ref != "preview" {
            return Err(Error::reference());
        }
        let s = self.snapshot(&req.owner)?;
        let chosen = s.scope(&req.scope)?;
        let saved = self.saved_files(&req.owner.account_id)?;
        let mut files = Vec::new();
        let mut skipped = 0;
        let mut excluded = Vec::new();
        for claim in &chosen {
            if claim.attachment_issue.is_some() || claim.attachments.is_empty() {
                excluded.push(Exclusion {
                    agency: claim.agency().into(),
                    registration_number: claim.row.registration_number.clone(),
                    reason: claim.attachment_reason().into(),
                });
                continue;
            }
            for file in &claim.attachments {
                if matches!(&req.scope, Scope::Attachment { attachment_id } if attachment_id != &file.id)
                {
                    continue;
                }
                if saved.contains(&file.id) {
                    skipped += 1;
                } else {
                    files.push(PlanFile {
                        id: file.id.clone(),
                        name: file.name.clone(),
                        bytes: file.bytes,
                        agency: claim.agency().into(),
                        registration_number: claim.row.registration_number.clone(),
                    });
                }
            }
        }
        let title = match req.scope {
            Scope::Group { .. } | Scope::Bill { .. } | Scope::Attachment { .. } => chosen
                .first()
                .map(|b| b.row.request_subject.clone())
                .unwrap_or_default(),
            Scope::Period => "조회 기간 전체".into(),
            Scope::Selection { .. } => "선택한 청구".into(),
        };
        let count = chosen.len();
        let plan_id = self.id("plan");
        let job_id = self.id("review");
        let plan = Plan {
            id: plan_id.clone(),
            account_id: req.owner.account_id.clone(),
            snapshot_id: req.owner.snapshot_id,
            title,
            folder: "미리보기 폴더".into(),
            bill_count: count,
            files,
            already_saved: skipped,
            excluded,
        };
        let event = json!({"kind":"finished","jobId":job_id,"accountId":plan.account_id,"seq":1,"status":"succeeded","result":{
            "kind":"download_plan","planId":plan_id,"counts":{"bills":count,"files":plan.files.len(),"alreadySaved":skipped}
        }});
        self.plans.insert(plan_id, plan);
        Ok((job_id, vec![event]))
    }

    pub fn get_plan(&self, req: PlanRef) -> Result<Plan> {
        self.plans
            .get(&req.plan_id)
            .filter(|p| p.account_id == req.account_id)
            .cloned()
            .ok_or_else(Error::reference)
    }

    pub fn start(&mut self, req: StartRequest) -> Result<(Job, bool)> {
        key(&req.idempotency_key)?;
        let op = (req.plan.account_id.clone(), "start", req.idempotency_key);
        if let Some((id, target)) = self.operations.get(&op) {
            if target != &req.plan.plan_id {
                return Err(Error::input());
            }
            return Ok((self.get_job(&req.plan.account_id, id)?, false));
        }
        let plan = self.get_plan(req.plan)?;
        self.snapshot(&Owner {
            account_id: plan.account_id.clone(),
            snapshot_id: plan.snapshot_id,
        })?;
        self.ensure_available()?;
        if plan.files.is_empty() {
            return Err(Error::new("NO_FILES"));
        }
        let saved = self.saved_files(&plan.account_id)?;
        if plan.files.iter().any(|f| saved.contains(&f.id)) {
            return Err(Error::new("PLAN_CHANGED"));
        }
        let job = self.create_job(
            plan.account_id,
            plan.title,
            plan.folder,
            plan.files,
            plan.already_saved,
        )?;
        self.operations
            .insert(op, (job.id.clone(), plan.id.clone()));
        self.plans.remove(&plan.id);
        Ok((job, true))
    }

    fn create_job(
        &mut self,
        account_id: String,
        title: String,
        folder: String,
        files: Vec<PlanFile>,
        skipped: usize,
    ) -> Result<Job> {
        let job = Job {
            id: self.id("save"),
            account_id,
            title,
            folder,
            files,
            saved: 0,
            skipped,
            status: "running".into(),
            kind: None,
            result: None,
            error: None,
            items: Vec::new(),
            failed: 0,
            seq: 0,
            created_at: Utc::now().to_rfc3339(),
        };
        self.save_job(&job)?;
        Ok(job)
    }

    pub fn invalidate_view(&mut self) {
        self.snapshots.clear();
        self.plans.clear();
    }

    pub fn ensure_available(&self) -> Result<()> {
        if self.read_jobs(None)?.iter().any(|j| j.status == "running") {
            Err(Error::new("JOB_RUNNING"))
        } else {
            Ok(())
        }
    }

    fn saved_files(&self, account_id: &str) -> Result<BTreeSet<String>> {
        Ok(self
            .read_jobs(Some(account_id))?
            .into_iter()
            .flat_map(|job| job.files.into_iter().take(job.saved).map(|f| f.id))
            .collect())
    }

    pub fn jobs(&self, account_id: &str) -> Result<Vec<Job>> {
        self.account(account_id)?;
        self.read_jobs(Some(account_id))
    }

    fn read_jobs(&self, account_id: Option<&str>) -> Result<Vec<Job>> {
        let mut s = self.db.prepare("SELECT data FROM preview_jobs WHERE (?1 IS NULL OR account_id=?1) ORDER BY created_at DESC, id DESC")?;
        let records = s.query_map([account_id], |r| r.get::<_, String>(0))?;
        records.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }

    fn save_job(&self, job: &Job) -> Result<()> {
        self.db.execute("INSERT INTO preview_jobs VALUES (?1, ?2, ?3, ?4) ON CONFLICT(id) DO UPDATE SET data=excluded.data",
            params![job.id,job.account_id,job.created_at,serde_json::to_string(job)?])?;
        Ok(())
    }

    pub fn get_job(&self, account_id: &str, id: &str) -> Result<Job> {
        self.jobs(account_id)?
            .into_iter()
            .find(|j| j.id == id)
            .ok_or_else(Error::reference)
    }

    pub fn tick(&self, account: &str, id: &str) -> Result<Option<Job>> {
        let mut job = self.get_job(account, id)?;
        if job.status != "running" {
            return Ok(None);
        }
        job.saved += 1;
        job.seq += 1;
        if job.saved == job.files.len() {
            job.status = "succeeded".into();
        }
        self.save_job(&job)?;
        Ok(Some(job))
    }

    pub fn cancel(&self, req: JobRef) -> Result<Job> {
        let mut job = self.get_job(&req.account_id, &req.job_id)?;
        if job.status == "running" {
            job.status = "cancelled".into();
            job.seq += 1;
            self.save_job(&job)?;
        }
        Ok(job)
    }

    pub fn retry(&mut self, req: RetryRequest) -> Result<(Job, bool)> {
        key(&req.idempotency_key)?;
        let op = (req.job.account_id.clone(), "retry", req.idempotency_key);
        if let Some((id, target)) = self.operations.get(&op) {
            if target != &req.job.job_id {
                return Err(Error::input());
            }
            return Ok((self.get_job(&req.job.account_id, id)?, false));
        }
        self.ensure_available()?;
        let previous = self.get_job(&req.job.account_id, &req.job.job_id)?;
        if !matches!(previous.status.as_str(), "cancelled" | "interrupted") {
            return Err(Error::input());
        }
        let completed = self.saved_files(&previous.account_id)?;
        let files: Vec<_> = previous
            .files
            .into_iter()
            .skip(previous.saved)
            .filter(|f| !completed.contains(&f.id))
            .collect();
        if files.is_empty() {
            return Err(Error::new("NO_FILES"));
        }
        let job = self.create_job(
            previous.account_id,
            previous.title,
            previous.folder,
            files,
            previous.saved,
        )?;
        self.operations.insert(op, (job.id.clone(), previous.id));
        Ok((job, true))
    }
}

impl Snapshot {
    pub fn new(id: String, claims: Vec<Claim>) -> Self {
        Self {
            id,
            claims,
            tokens: HashMap::new(),
            next_token: 0,
            selection: BTreeSet::new(),
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn claims(&self) -> &[Claim] {
        &self.claims
    }

    pub fn scope(&self, scope: &Scope) -> Result<Vec<&Claim>> {
        Ok(match scope {
            Scope::Period => self.claims.iter().collect(),
            Scope::Selection { selection_id } if selection_id == &self.id => self
                .claims
                .iter()
                .filter(|b| self.selection.contains(&b.id()))
                .collect(),
            Scope::Group { row_id } => self
                .groups()
                .remove(row_id)
                .filter(|r| r.len() > 1)
                .ok_or_else(Error::reference)?,
            Scope::Bill { bill_id } => vec![self
                .claims
                .iter()
                .find(|b| b.id() == *bill_id)
                .ok_or_else(Error::reference)?],
            Scope::Attachment { attachment_id } => vec![self
                .claims
                .iter()
                .find(|b| b.attachments.iter().any(|f| f.id == *attachment_id))
                .ok_or_else(Error::reference)?],
            Scope::Selection { .. } => return Err(Error::reference()),
        })
    }

    pub fn list(&mut self, req: ListRequest) -> Result<Value> {
        paging(req.page, req.page_size)?;
        let s = self;
        if s.tokens.len() > 2500 {
            s.tokens.clear();
        }
        let first_token = s.next_token;
        let search = req.search.trim().to_lowercase();
        let groups = s.groups();
        let mut list: Vec<_> = groups
            .into_iter()
            .filter_map(|(row_id, members)| {
                let mut matches: Vec<_> = members
                    .iter()
                    .copied()
                    .filter(|b| {
                        (req.status == "all" || req.status == b.status()) && b.matches(&search)
                    })
                    .collect();
                matches.sort_by(|a, b| sort_bills(a, b, req.sort));
                (!matches.is_empty()).then_some((row_id, members, matches))
            })
            .collect();
        list.sort_by(|a, b| sort_bills(a.2[0], b.2[0], req.sort).then_with(|| a.0.cmp(&b.0)));
        let total = list.len();
        let matched: usize = list.iter().map(|r| r.2.len()).sum();
        let selection = &s.selection;
        let mut tokens = Vec::new();
        let mut page_ids = Vec::new();
        let mut rows = Vec::new();
        for (row_id, members, matches) in list
            .into_iter()
            .skip((req.page - 1) * req.page_size)
            .take(req.page_size)
        {
            let bill = matches[0];
            let ids: Vec<_> = matches.iter().map(|b| b.id()).collect();
            let token = format!("{}:{}", s.id, first_token + tokens.len() as u64);
            let selected = ids.iter().filter(|id| selection.contains(*id)).count();
            page_ids.extend(ids.iter().cloned());
            tokens.push((token.clone(), ids));
            rows.push(if members.len() == 1 {
                let mut row = bill.summary();
                row["kind"] = json!("single"); row["rowId"] = json!(row_id);
                row["matchToken"] = json!(token); row["matchCount"] = json!(1);
                row["selectedCount"] = json!(selected);
                row
            } else {
                json!({"kind":"multi","rowId":row_id,"title":bill.row.request_subject,"receivedDate":bill.row.request_date,
                    "billCount":members.len(),"agencyCount":members.iter().map(|b| b.agency()).collect::<BTreeSet<_>>().len(),
                    "matchCount":matches.len(),"matchToken":token,"selectedCount":selected,"notice":notice(&members)})
            });
        }
        let page_token = format!("{}:{}", s.id, first_token + tokens.len() as u64);
        tokens.push((page_token.clone(), page_ids));
        s.next_token += tokens.len() as u64;
        s.tokens.extend(tokens);
        Ok(
            json!({"rows":rows,"rowCount":total,"matchedBillCount":matched,"pageToken":page_token,"selectedBillCount":s.selection.len()}),
        )
    }

    pub fn select(&mut self, req: SelectRequest) -> Result<Value> {
        let s = self;
        if matches!(req.operation, SelectionOp::Clear) {
            s.selection.clear();
        } else {
            let ids = req
                .token
                .as_ref()
                .and_then(|token| s.tokens.get(token))
                .ok_or_else(Error::reference)?;
            for id in ids {
                match req.operation {
                    SelectionOp::Select => {
                        s.selection.insert(id.clone());
                    }
                    SelectionOp::Clear | SelectionOp::Deselect => {
                        s.selection.remove(id);
                    }
                }
            }
        }
        Ok(json!({"selectionId": s.id, "selectedBillCount":s.selection.len()}))
    }

    pub fn detail(&self, req: DetailRequest) -> Result<Value> {
        let claim = self
            .claims
            .iter()
            .find(|b| b.id() == req.bill_id)
            .ok_or_else(Error::reference)?;
        let mut result = claim.summary();
        result["body"] = json!(claim.row.request_description);
        result["deptName"] = json!(claim.row.proc_org_dept_name);
        result["files"] = json!(claim.attachments);
        Ok(result)
    }

    pub fn group(&self, req: GroupRequest) -> Result<Value> {
        paging(req.page, req.page_size)?;
        let s = self;
        let mut rows = s
            .groups()
            .remove(&req.row_id)
            .filter(|r| r.len() > 1)
            .ok_or_else(Error::reference)?;
        rows.sort_by(|a, b| a.id().cmp(&b.id()));
        let first = rows[0];
        let body = rows
            .iter()
            .all(|b| b.row.request_description == first.row.request_description)
            .then_some(&first.row.request_description)
            .filter(|b| !b.is_empty());
        let found: Vec<_> = rows
            .iter()
            .filter(|b| match req.status.as_str() {
                "all" => true,
                "pending" | "notified" => b.notice_state() == req.status,
                _ => b.status() == req.status,
            })
            .collect();
        let decision_counts: BTreeMap<_, _> = ["open", "partial", "closed"]
            .into_iter()
            .map(|status| {
                (
                    status,
                    rows.iter()
                        .filter(|bill| bill.status() == status && bill.notice_state() == "notified")
                        .count(),
                )
            })
            .collect();
        let other_decisions = rows
            .iter()
            .filter(|bill| bill.notice_state() == "notified")
            .count()
            - decision_counts.values().sum::<usize>();
        Ok(
            json!({"rowId":req.row_id,"title":first.row.request_subject,"billCount":rows.len(),
            "agencyCount":rows.iter().map(|b| b.agency()).collect::<BTreeSet<_>>().len(),"notice":notice(&rows),
                "commonBody":body,"filteredBillCount":found.len(),"decisionCounts":decision_counts,"otherDecisions":other_decisions,
            "attachmentCount":rows.iter().map(|b| if b.attachment_issue.is_none() { b.attachments.len() } else { 0 }).sum::<usize>(),
            "rows":found.iter().skip((req.page-1)*req.page_size).take(req.page_size).map(|b| b.summary()).collect::<Vec<_>>() }),
        )
    }

    fn groups(&self) -> BTreeMap<String, Vec<&Claim>> {
        let mut titles: BTreeMap<String, Vec<&Claim>> = BTreeMap::new();
        for claim in &self.claims {
            let title: String = claim.row.request_subject.trim().nfc().collect();
            let key = if title.is_empty() {
                format!("id:{}", claim.id())
            } else {
                format!("title:{title}")
            };
            titles.entry(key).or_default().push(claim);
        }
        titles
            .into_values()
            .map(|mut rows| {
                rows.sort_by_key(|b| b.id());
                let id = if rows.len() > 1 {
                    format!("group:{}", rows[0].id())
                } else {
                    rows[0].id()
                };
                (id, rows)
            })
            .collect()
    }
}

fn sort_bills(a: &Claim, b: &Claim, sort: Sort) -> std::cmp::Ordering {
    let ord = a.row.request_date.cmp(&b.row.request_date);
    match sort {
        Sort::ReceivedAsc => ord,
        Sort::ReceivedDesc => ord.reverse(),
    }
    .then_with(|| b.row.registration_number.cmp(&a.row.registration_number))
}
fn notice(rows: &[&Claim]) -> Value {
    let count = |status| rows.iter().filter(|b| b.notice_state() == status).count();
    json!({"completed":count("notified"),"pending":count("pending"),"unknown":count("unknown")})
}
fn key(v: &str) -> Result<()> {
    if v.is_empty() || v.len() > 100 {
        Err(Error::input())
    } else {
        Ok(())
    }
}
fn date(v: &str) -> Result<NaiveDate> {
    let date = NaiveDate::parse_from_str(v, "%Y-%m-%d").map_err(|_| Error::input())?;
    if date.format("%Y-%m-%d").to_string() != v {
        return Err(Error::input());
    }
    Ok(date)
}
fn paging(page: usize, size: usize) -> Result<()> {
    if page == 0 || page > 10000 || size == 0 || size > 100 {
        Err(Error::input())
    } else {
        Ok(())
    }
}
