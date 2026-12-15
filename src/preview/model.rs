use crate::schema::BillRow;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Error {
    pub code: std::borrow::Cow<'static, str>,
    #[serde(alias = "retry_at", skip_serializing_if = "Option::is_none")]
    pub retry_at: Option<String>,
}
impl Error {
    pub fn new(code: &'static str) -> Self {
        Self {
            code: code.into(),
            retry_at: None,
        }
    }
    pub fn input() -> Self {
        Self::new("INVALID_INPUT")
    }
    pub fn reference() -> Self {
        Self::new("REF_OUT_OF_SCOPE")
    }
}
impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Self::new("LOCAL_DATA_ERROR")
    }
}
impl From<serde_json::Error> for Error {
    fn from(_: serde_json::Error) -> Self {
        Self::new("LOCAL_DATA_ERROR")
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Account {
    pub id: String,
    pub name: String,
}
#[derive(Clone, Deserialize, Serialize)]
pub struct Attachment {
    pub id: String,
    pub name: String,
    pub bytes: i64,
}
#[derive(Clone, Deserialize)]
pub struct Claim {
    pub row: BillRow,
    pub attachment_issue: Option<String>,
    pub attachments: Vec<Attachment>,
}

impl Claim {
    pub fn id(&self) -> String {
        format!(
            "{}:{}",
            self.row.registration_proc_number,
            self.row.dept_sn.as_deref().unwrap_or_default()
        )
    }
    pub fn agency(&self) -> &str {
        self.row
            .proc_org_full_name
            .as_deref()
            .or(self.row.proc_org_name.as_deref())
            .unwrap_or("기관 미확인")
    }
    pub fn status(&self) -> &'static str {
        let decision = self.row.open_type.as_deref().map(str::trim);
        let label = if self
            .row
            .notice_date
            .as_ref()
            .is_some_and(|date| !date.trim().is_empty())
            && matches!(decision, Some("공개" | "부분 공개" | "부분공개" | "비공개"))
        {
            decision
        } else {
            self.row.open_status.as_deref().map(str::trim)
        };
        match label {
            Some("공개" | "공개완료") => "open",
            Some("부분 공개" | "부분공개" | "부분공개완료") => "partial",
            Some("비공개" | "비공개완료") => "closed",
            Some("처리 중" | "처리중" | "처리기관 접수") => "in_progress",
            Some("접수" | "접수완료") => "received",
            _ => "unknown",
        }
    }
    pub fn notice_state(&self) -> &'static str {
        if self
            .row
            .notice_date
            .as_ref()
            .is_some_and(|d| !d.trim().is_empty())
        {
            "notified"
        } else if matches!(self.status(), "in_progress" | "received") {
            "pending"
        } else {
            "unknown"
        }
    }
    pub fn matches(&self, term: &str) -> bool {
        [
            &*self.row.request_subject,
            self.agency(),
            &self.row.registration_number,
            self.row.proc_org_dept_name.as_deref().unwrap_or_default(),
        ]
        .iter()
        .any(|s| s.to_lowercase().contains(term))
    }
    pub fn attachment_reason(&self) -> &str {
        self.attachment_issue
            .as_deref()
            .unwrap_or(if self.notice_state() == "pending" {
                "미통지"
            } else {
                "첨부 없음"
            })
    }
    pub fn summary(&self) -> Value {
        let state = match self.attachment_issue.as_deref() {
            Some("접근 제한") => "restricted",
            Some("첨부 미조회") if self.notice_state() == "pending" => "pending_notice",
            Some("첨부 미조회") => "unqueried",
            _ if !self.attachments.is_empty() => "available",
            Some(_) => "unavailable",
            None if self.notice_state() == "pending" => "pending_notice",
            None => "none",
        };
        json!({"billId":self.id(),"registrationNumber":self.row.registration_number,
            "title":self.row.request_subject,"agency":self.agency(),"receivedDate":self.row.request_date,
            "status":self.status(),"statusLabel":self.row.open_status.as_deref().unwrap_or("확인 필요"),
            "noticeDate":self.row.notice_date,"noticeState":self.notice_state(),"resultSummary":self.row.result_description,
            "attachments":{"state":state,"count":if state=="available"||state=="none" {Some(self.attachments.len())} else {None}} })
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Owner {
    pub account_id: String,
    pub snapshot_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryRequest {
    pub account_id: String,
    pub from: String,
    pub to: String,
    pub generation: u64,
    pub idempotency_key: String,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    ReceivedAsc,
    ReceivedDesc,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListRequest {
    #[serde(flatten)]
    pub owner: Owner,
    pub search: String,
    pub status: String,
    pub sort: Sort,
    pub page: usize,
    pub page_size: usize,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionOp {
    Select,
    Deselect,
    Clear,
}
#[derive(Deserialize)]
pub struct SelectRequest {
    #[serde(flatten)]
    pub owner: Owner,
    pub operation: SelectionOp,
    pub token: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetailRequest {
    #[serde(flatten)]
    pub owner: Owner,
    pub bill_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupRequest {
    #[serde(flatten)]
    pub owner: Owner,
    pub row_id: String,
    pub status: String,
    pub page: usize,
    pub page_size: usize,
}
#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Scope {
    Period,
    Selection { selection_id: String },
    Group { row_id: String },
    Bill { bill_id: String },
    Attachment { attachment_id: String },
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanRequest {
    #[serde(flatten)]
    pub owner: Owner,
    pub folder_ref: String,
    pub scope: Scope,
    pub idempotency_key: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanRef {
    pub account_id: String,
    pub plan_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartRequest {
    #[serde(flatten)]
    pub plan: PlanRef,
    pub idempotency_key: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobRef {
    pub account_id: String,
    pub job_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetryRequest {
    #[serde(flatten)]
    pub job: JobRef,
    pub idempotency_key: String,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanFile {
    pub id: String,
    pub name: String,
    pub bytes: i64,
    pub agency: String,
    pub registration_number: String,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Exclusion {
    pub agency: String,
    pub registration_number: String,
    pub reason: String,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub id: String,
    pub account_id: String,
    #[serde(skip)]
    pub snapshot_id: String,
    pub title: String,
    pub folder: String,
    pub bill_count: usize,
    pub files: Vec<PlanFile>,
    pub already_saved: usize,
    pub excluded: Vec<Exclusion>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub account_id: String,
    pub title: String,
    pub folder: String,
    pub files: Vec<PlanFile>,
    pub saved: usize,
    pub skipped: usize,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<Error>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<Value>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub failed: usize,
    pub seq: u64,
    pub created_at: String,
}

fn is_zero(value: &usize) -> bool {
    *value == 0
}
