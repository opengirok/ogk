use super::{body, client, json, network, portal_date, today};
use crate::{
    preview::{Attachment, Claim, Error, Result},
    schema::{BillRow, PortalBill},
};
use chrono::Utc;
use regex::Regex;
use reqwest::{header, Client, Method, Response};
use serde_json::Value;
use std::{
    collections::HashSet,
    sync::{Arc, LazyLock},
    time::{Duration, SystemTime},
};
use tokio::{
    sync::{Mutex, OwnedMutexGuard},
    time::{sleep_until, Instant},
};

const PORTAL: &str = "https://www.open.go.kr";
const LOGIN: &str = "/com/login/memberLogin.do";
const LIST: &str = "/rqestMlrd/rqestDtls/reqstDocSrchList.ajax";
const DETAIL: &str = "/rqestMlrd/rqestDtls/reqstDocDetail.do";
const NOTICE: &str = "/rqestMlrd/rqestDtls/reqstDocDecsnNotie.do";
const FORMAT: &str = "PORTAL_FORMAT_CHANGED";
static RESULT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bvar\s+result\s*=\s*").unwrap());
static SCUI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\b(?:const|let|var)\s+scui\s*=\s*['"]([A-Za-z0-9_+./=:-]{1,512})['"]\s*;"#)
        .unwrap()
});

#[derive(Clone)]
pub struct Portal {
    origin: String,
    interval: Duration,
    gate: Arc<Mutex<Gate>>,
}
#[derive(Default)]
struct Gate {
    next: Option<Instant>,
    blocked: Option<SystemTime>,
}

#[derive(Clone)]
pub struct Challenge {
    portal: Portal,
    client: Client,
    csrf: String,
}

#[derive(Clone)]
pub struct Session {
    portal: Portal,
    client: Client,
    login: String,
    scui: String,
}

pub struct Media {
    pub mime: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone)]
pub struct FileSource {
    pub name: String,
    pub bytes: u64,
    pub upload: String,
    pub sequence: String,
}

#[derive(Clone)]
pub struct Detail {
    pub claim: Claim,
    pub sources: Vec<FileSource>,
}

pub struct Download {
    response: Response,
    _gate: OwnedMutexGuard<Gate>,
}
impl Download {
    pub async fn chunk(&mut self) -> Result<Option<impl AsRef<[u8]>>> {
        self.response.chunk().await.map_err(network)
    }
}

impl Default for Portal {
    fn default() -> Self {
        Self::with_origin(PORTAL, Duration::from_secs(1))
    }
}

impl Portal {
    fn with_origin(origin: &str, interval: Duration) -> Self {
        Self {
            origin: origin.into(),
            interval,
            gate: Arc::default(),
        }
    }

    async fn request(
        &self,
        client: &Client,
        method: Method,
        path: &str,
        form: &[(&str, &str)],
        authenticated: bool,
    ) -> Result<(Response, OwnedMutexGuard<Gate>)> {
        let mut gate = self.gate.clone().lock_owned().await;
        if let Some(blocked) = gate.blocked.filter(|at| *at > SystemTime::now()) {
            return Err(rate_error(blocked));
        }
        gate.blocked = None;
        if let Some(next) = gate.next {
            sleep_until(next).await;
        }
        gate.next = Some(Instant::now() + self.interval);
        let mut request = client
            .request(method.clone(), format!("{}{path}", self.origin))
            .header(header::USER_AGENT, "Mozilla/5.0 OGK Desktop")
            .header(header::REFERER, format!("{}{LOGIN}", self.origin));
        if path != "/util/FileDownload.do" {
            request = request.timeout(Duration::from_secs(30));
        }
        if method == Method::POST {
            request = request.header(header::ORIGIN, &self.origin).form(form);
        }
        if path.ends_with(".ajax") {
            request = request.header("X-Requested-With", "XMLHttpRequest").header(
                header::ACCEPT,
                "application/json, text/javascript, */*; q=0.01",
            );
        }
        let response = request.send().await.map_err(network)?;
        let status = response.status();
        if status.as_u16() == 429
            || (status.as_u16() == 403 && response.headers().contains_key(header::RETRY_AFTER))
        {
            let now = SystemTime::now();
            let blocked = response
                .headers()
                .get(header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| {
                    value
                        .parse::<u64>()
                        .ok()
                        .and_then(|seconds| now.checked_add(Duration::from_secs(seconds)))
                        .or_else(|| httpdate::parse_http_date(value).ok())
                })
                .unwrap_or(now + Duration::from_secs(60));
            gate.blocked = Some(blocked);
            return Err(rate_error(blocked));
        }
        let error = match status.as_u16() {
            200..=299 => return Ok((response, gate)),
            301..=399
                if authenticated
                    && response
                        .headers()
                        .get(header::LOCATION)
                        .and_then(|value| value.to_str().ok())
                        .is_some_and(|path| path.contains(LOGIN)) =>
            {
                "AUTH_EXPIRED"
            }
            401 if authenticated => "AUTH_EXPIRED",
            401 => "AUTH_INVALID",
            403 | 404 => "PORTAL_FORBIDDEN",
            500..=599 => "UPSTREAM_5XX",
            _ => FORMAT,
        };
        Err(Error::new(error))
    }

    pub async fn challenge(&self) -> Result<(Challenge, Media)> {
        let client = client(true)?;
        let csrf = {
            let (response, _permit) = self
                .request(&client, Method::GET, LOGIN, &[], false)
                .await?;
            script_result(&body(response, 2 * 1024 * 1024, FORMAT).await?)?
                .get("csrfToken")
                .and_then(Value::as_str)
                .filter(|csrf| {
                    !csrf.is_empty() && csrf.len() <= 512 && !csrf.chars().any(char::is_control)
                })
                .ok_or_else(format_error)?
                .to_owned()
        };
        let challenge = Challenge {
            portal: self.clone(),
            client,
            csrf,
        };
        let media = challenge.media(false).await?;
        Ok((challenge, media))
    }
}

impl Challenge {
    pub async fn media(&self, audio: bool) -> Result<Media> {
        let path = if audio {
            "/captchaAudio.do"
        } else {
            "/captcha.do"
        };
        let (response, _permit) = self
            .portal
            .request(&self.client, Method::GET, path, &[], false)
            .await?;
        let mime = content_type(&response);
        let valid = if audio {
            matches!(
                mime.as_str(),
                "audio/wave" | "audio/wav" | "audio/x-wav" | "audio/mpeg"
            )
        } else {
            matches!(mime.as_str(), "image/png" | "image/jpeg" | "image/gif")
        };
        if !valid {
            return Err(format_error());
        }
        let bytes = body(
            response,
            if audio { 1024 * 1024 } else { 256 * 1024 },
            FORMAT,
        )
        .await?;
        if bytes.is_empty() {
            return Err(format_error());
        }
        Ok(Media { mime, bytes })
    }

    pub async fn login(self, login: String, password: &str, captcha: &str) -> Result<Session> {
        if !(captcha.len() == 6 && captcha.bytes().all(|c| c.is_ascii_alphanumeric())) {
            return Err(Error::input());
        }
        let csrf = {
            let (response, _permit) = self
                .portal
                .request(
                    &self.client,
                    Method::POST,
                    "/com/login/memberLogin.ajax",
                    &[
                        ("mberId", &login),
                        ("pwd", password),
                        ("csrf", &self.csrf),
                        ("_csrf", &self.csrf),
                        ("captcha", captcha),
                        ("agent", "PC"),
                    ],
                    false,
                )
                .await?;
            check_login(&json(response, FORMAT).await?, &login, &self.csrf)?
        };
        let (response, _permit) = self
            .portal
            .request(
                &self.client,
                Method::POST,
                "/com/main/mainView.do",
                &[("csrf", &csrf), ("_csrf", &csrf)],
                true,
            )
            .await?;
        let bytes = body(response, 4 * 1024 * 1024, FORMAT).await?;
        let html = checked_html(&bytes)?;
        let scui = SCUI
            .captures(html)
            .and_then(|match_| match_.get(1))
            .ok_or_else(format_error)?
            .as_str()
            .to_owned();
        Ok(Session {
            portal: self.portal,
            client: self.client,
            login,
            scui,
        })
    }
}

fn check_login(value: &Value, login: &str, csrf: &str) -> Result<String> {
    let response = if value.get("error_code").is_some() {
        value
    } else {
        value
            .pointer("/modelAndView/model/result")
            .ok_or_else(format_error)?
    };
    match response.get("error_code").and_then(Value::as_str) {
        Some("00") => {}
        Some("12") => return Err(Error::new("CAPTCHA_INVALID")),
        Some("55") => return Err(Error::new("AUTH_LOCKED")),
        Some("03") => return Err(Error::new("PORTAL_ACCOUNT_UNAVAILABLE")),
        Some("88") => return Err(Error::new("PORTAL_ACTION_REQUIRED")),
        Some(_) => return Err(Error::new("AUTH_INVALID")),
        None => return Err(format_error()),
    }
    let member = response
        .get("rtnVO")
        .filter(|member| member.is_object())
        .ok_or_else(format_error)?;
    if text(member, "mberId") != Some(login) || text(member, "zipCode").is_none() {
        return Err(format_error());
    }
    let agreement = text(member, "useAgreePot").filter(|date| !date.is_empty());
    let renew = agreement.is_some_and(|date| {
        let now = text(response, "today")
            .and_then(portal_date)
            .unwrap_or_else(today);
        portal_date(date).is_none_or(|date| now.signed_duration_since(date).num_days() > 730)
    });
    if renew
        || text(member, "zipCode").is_some_and(|zip| zip.len() == 7)
        || ["tmprPwdIssuPot", "redirectUrl"]
            .iter()
            .any(|key| text(member, key).is_some_and(|v| !v.is_empty()))
        || [response, member].iter().any(|value| {
            text(value, "changePwdYn") == Some("Y") || text(value, "crtfctLoginUseYn") == Some("Y")
        })
    {
        return Err(Error::new("PORTAL_ACTION_REQUIRED"));
    }
    Ok(text(response, "csrf")
        .filter(|value| !value.is_empty() && value.len() <= 512)
        .unwrap_or(csrf)
        .to_owned())
}

impl Session {
    pub async fn list(&self, account: &str, from: &str, to: &str) -> Result<Vec<Claim>> {
        let mut claims = Vec::new();
        let mut keys = HashSet::new();
        let mut pages = HashSet::new();
        let mut total = None;
        for page in 1..=101 {
            let page_string = page.to_string();
            let (response, _permit) = self
                .portal
                .request(
                    &self.client,
                    Method::POST,
                    LIST,
                    &[
                        ("stRceptDt", from),
                        ("edRceptDt", to),
                        ("viewPage", &page_string),
                        ("totalPage", "0"),
                        ("selRowPage", "10"),
                        ("rowPage", "10"),
                        ("sort", "rqestDtList"),
                        ("searchYn", "Y"),
                        ("moveStatus", "L"),
                        ("chkDate", "nonClass"),
                        ("scui", &self.scui),
                    ],
                    true,
                )
                .await?;
            let data = body(response, 16 * 1024 * 1024, FORMAT).await?;
            if looks_html(&data) {
                checked_html(&data)?;
                return Err(format_error());
            }
            let value: Value = serde_json::from_slice(&data).map_err(|_| format_error())?;
            let rows = value
                .get("list")
                .and_then(Value::as_array)
                .ok_or_else(format_error)?;
            let hint = value
                .pointer("/vo/totalPage")
                .and_then(integer)
                .ok_or_else(format_error)?;
            if total.replace(hint).is_some_and(|first| first != hint) {
                return Err(incomplete());
            }
            if rows.is_empty() {
                if hint != claims.len() as u64 && hint != page - 1 {
                    return Err(incomplete());
                }
                return Ok(claims);
            }
            if page > 100
                || rows.len() > 10
                || !pages.insert(
                    rows.clone()
                        .into_iter()
                        .map(|row| row.to_string())
                        .collect::<Vec<_>>(),
                )
            {
                return Err(incomplete());
            }
            for raw in rows {
                let bill = portal_bill(raw)?;
                if !bill.mberId.is_empty() && bill.mberId != self.login {
                    return Err(Error::new("PORTAL_FORBIDDEN"));
                }
                let mut row = mapped(&bill, raw, account)?;
                if row.request_date.as_str() < from || row.request_date.as_str() > to {
                    return Err(incomplete());
                }
                let attachment_issue = if !valid_key(&row.registration_proc_number)
                    || row.dept_sn.as_deref().is_none_or(|dept| !valid_key(dept))
                {
                    row.registration_proc_number = format!("unverified-{}", uuid::Uuid::new_v4());
                    row.dept_sn = None;
                    "원본 식별자 확인 필요"
                } else {
                    if !keys.insert((row.registration_proc_number.clone(), row.dept_sn.clone())) {
                        return Err(incomplete());
                    }
                    "첨부 미조회"
                };
                claims.push(Claim {
                    row,
                    attachment_issue: Some(attachment_issue.into()),
                    attachments: vec![],
                });
            }
        }
        Err(incomplete())
    }

    pub async fn detail(
        &self,
        account: &str,
        number: &str,
        dept: &str,
        status: &str,
    ) -> Result<Detail> {
        if !valid_key(number) || !valid_key(dept) {
            return Err(Error::reference());
        }
        let path = if matches!(
            status,
            "141" | "143" | "1411" | "1413" | "1415" | "1421" | "163" | "165" | "1861"
        ) {
            NOTICE
        } else {
            DETAIL
        };
        let first = self.detail_response(path, number, dept, status).await?;
        let value = match text(&first, "redirectUrl") {
            Some(alt) if (alt == DETAIL || alt == NOTICE) && alt != path => {
                self.detail_response(alt, number, dept, status).await?
            }
            _ => first,
        };
        let raw = value.get("dtlVo").ok_or_else(format_error)?;
        let bill = portal_bill(raw)?;
        if bill.rqestProcRegstrNo != number || bill.deptSn != dept || bill.mberId != self.login {
            return Err(Error::new("PORTAL_FORBIDDEN"));
        }
        if raw.get("rqestCn").and_then(Value::as_str).is_none() {
            return Err(format_error());
        }
        let row = mapped(&bill, raw, account)?;
        let mut sources = Vec::new();
        let mut attachments = Vec::new();
        let mut keys = HashSet::new();
        let mut unresolved = false;
        if let Some(files) = value.get("atchFileList").and_then(Value::as_array) {
            for file in files {
                let Some(source) = file_source(file) else {
                    unresolved = true;
                    continue;
                };
                if !keys.insert((source.upload.clone(), source.sequence.clone())) {
                    unresolved = true;
                    continue;
                }
                attachments.push(Attachment {
                    id: uuid::Uuid::new_v4().to_string(),
                    name: source.name.clone(),
                    bytes: source.bytes as i64,
                });
                sources.push(source);
            }
        } else if value.get("atchFileList").is_some_and(|v| !v.is_null()) {
            unresolved = true;
        } else if value.get("atchFileList").is_none() && value.get("dntcFileList").is_none() {
            unresolved = true;
        }
        unresolved |= value
            .get("dntcFileList")
            .and_then(Value::as_array)
            .is_some_and(|files| !files.is_empty());
        Ok(Detail {
            claim: Claim {
                row,
                attachment_issue: unresolved.then(|| "첨부 유형 확인 필요".into()),
                attachments,
            },
            sources,
        })
    }

    async fn detail_response(
        &self,
        path: &str,
        number: &str,
        dept: &str,
        status: &str,
    ) -> Result<Value> {
        let (response, _permit) = self
            .portal
            .request(
                &self.client,
                Method::POST,
                path,
                &[
                    ("rqestRceptNo", ""),
                    ("rqestProcRegstrNo", number),
                    ("procRegstrNo", number),
                    ("insttRqestProcStCd", status),
                    ("deptSn", dept),
                    ("hash", "true"),
                    ("multiDeptProcYn", "N"),
                    ("scui", &self.scui),
                ],
                true,
            )
            .await?;
        let bytes = body(response, 16 * 1024 * 1024, FORMAT).await?;
        checked_html(&bytes)?;
        script_result(&bytes)
    }

    pub async fn download(&self, file: &FileSource) -> Result<Download> {
        let (response, gate) = self
            .portal
            .request(
                &self.client,
                Method::POST,
                "/util/FileDownload.do",
                &[("fileUploadNo", &file.upload), ("fileSn", &file.sequence)],
                true,
            )
            .await?;
        let mime = content_type(&response);
        if mime == "text/html" || mime == "application/json" || mime == "application/xhtml+xml" {
            let bytes = body(response, 1024 * 1024, FORMAT).await?;
            if looks_html(&bytes) {
                checked_html(&bytes)?;
            }
            return Err(Error::new("ATTACHMENT_INVALID"));
        }
        if response
            .content_length()
            .is_some_and(|length| length != file.bytes)
        {
            return Err(Error::new("ATTACHMENT_LENGTH"));
        }
        Ok(Download {
            response,
            _gate: gate,
        })
    }
}

fn portal_bill(value: &Value) -> Result<PortalBill> {
    let mut object = value.as_object().ok_or_else(format_error)?.clone();
    object.retain(|_, value| !value.is_null());
    serde_json::from_value(Value::Object(object)).map_err(|_| format_error())
}

fn file_source(value: &Value) -> Option<FileSource> {
    let name = text(value, "uploadFileOrginlNm")?.trim();
    let upload = text(value, "fileUploadNo")?;
    let sequence = value.get("fileSn")?;
    let number = integer(sequence)?;
    let sequence = sequence
        .as_str()
        .map_or_else(|| number.to_string(), str::to_owned);
    if sequence.len() > 32 || !sequence.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let bytes = value.get("atchmnflByteCo").and_then(integer)?;
    if name.is_empty()
        || name.len() > 1024
        || upload.is_empty()
        || upload.len() > 4096
        || upload.chars().any(char::is_control)
        || bytes > i64::MAX as u64
    {
        return None;
    }
    Some(FileSource {
        name: name.into(),
        bytes,
        upload: upload.into(),
        sequence,
    })
}

fn mapped(bill: &PortalBill, value: &Value, account: &str) -> Result<BillRow> {
    if value.get("rqestSj").and_then(Value::as_str).is_none() || bill.rqestRceptNo.trim().is_empty()
    {
        return Err(format_error());
    }
    let mut row = BillRow::from_portal(
        bill,
        text(value, "group_id")
            .or_else(|| text(value, "groupId"))
            .map(str::to_owned),
    );
    row.request_date = portal_date(&bill.rqestDt)
        .or_else(|| portal_date(&bill.rceptDt))
        .ok_or_else(format_error)?
        .to_string();
    row.notice_date = portal_date(&bill.nticeDt).map(|date| date.to_string());
    row.user_id = account.into();
    if row.proc_org_full_name.as_deref() == Some("") {
        row.proc_org_full_name = None;
    }
    if row.proc_org_name.as_deref() == Some("") {
        row.proc_org_name = None;
    }
    if bill.insttRqestProcStNm.trim().is_empty() {
        row.open_status = None;
    }
    Ok(row)
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 128
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str()
}
fn integer(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}
fn format_error() -> Error {
    Error::new(FORMAT)
}
fn incomplete() -> Error {
    Error::new("PORTAL_PAGE_INCOMPLETE")
}
fn rate_error(blocked: SystemTime) -> Error {
    let mut result = Error::new("RATE_LIMITED");
    result.retry_at = Some(chrono::DateTime::<Utc>::from(blocked).to_rfc3339());
    result
}
fn content_type(response: &Response) -> String {
    response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}
fn script_result(bytes: &[u8]) -> Result<Value> {
    let html = std::str::from_utf8(bytes).map_err(|_| format_error())?;
    let suffix = &html[RESULT.find(html).ok_or_else(format_error)?.end()..];
    let mut parser = serde_json::Deserializer::from_str(suffix);
    serde::Deserialize::deserialize(&mut parser).map_err(|_| format_error())
}
fn checked_html(bytes: &[u8]) -> Result<&str> {
    let html = std::str::from_utf8(bytes).map_err(|_| format_error())?;
    if html.contains("id=\"captchaImg\"")
        || html.contains("id='captchaImg'")
        || (html.contains(LOGIN)
            && (html.contains("loginSubmit_callBack") || html.contains("로그인 후")))
    {
        return Err(Error::new("AUTH_EXPIRED"));
    }
    Ok(html)
}
pub fn looks_html(bytes: &[u8]) -> bool {
    let start = bytes
        .iter()
        .copied()
        .skip_while(|b| b.is_ascii_whitespace())
        .take(16)
        .map(|b| b.to_ascii_lowercase())
        .collect::<Vec<_>>();
    [
        b"<!doctype html".as_slice(),
        b"<html",
        b"<script",
        b"<head",
        b"<body",
    ]
    .iter()
    .any(|tag| start.starts_with(tag))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        integrations::test_http::{serve, Response},
        preview::{ListRequest, Owner, Snapshot, Sort},
    };
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn claim(number: &str, dept: Value) -> Value {
        json!({"rqestRceptNo":number,"rqestProcRegstrNo":number,"mberId":"fixture","deptSn":dept,
            "rqestDt":"2026.12.15","rqestSj":if number == "5" {"  가  "} else {"가"},
            "rqestCn":"가상 청구 본문","nticeDt":"2026.12.15","insttRqestProcStCd":"143","insttRqestProcStNm":"공개완료",
            "group_id":"original"})
    }

    #[tokio::test]
    async fn cookie_captcha_paged_claim_details_and_attachment() {
        let requests = Arc::new(AtomicUsize::new(0));
        let count = requests.clone();
        let server = serve(move |request| {
            count.fetch_add(1,Ordering::SeqCst);
            if request.target == LOGIN {
                let mut response = Response::new(200,"text/html",r#"var result = {"csrfToken":"fixture-csrf"};"#);
                response.headers.push(("Set-Cookie","JSESSIONID=fixture-cookie; Path=/; HttpOnly"));
                return response;
            }
            assert_eq!(request.headers.get("cookie").map(String::as_str),Some("JSESSIONID=fixture-cookie"));
            let form = std::str::from_utf8(&request.body).unwrap();
            match request.target.as_str() {
                "/captcha.do" => {
                    assert_eq!(request.method,"GET");
                    Response::new(200,"image/png;charset=UTF-8",b"fixture-png".to_vec())
                }
                "/captchaAudio.do" => Response::new(200,"audio/wave;charset=UTF-8",b"fixture-wave".to_vec()),
                "/com/login/memberLogin.ajax" => {
                    assert_eq!(request.method,"POST");
                    assert!(form.contains("mberId=fixture") && form.contains("pwd=+fixture+")
                        && form.contains("csrf=fixture-csrf") && form.contains("captcha=123456") && form.contains("agent=PC"));
                    Response::json(200,json!({"error_code":"00","csrf":"new-csrf","rtnVO":{"mberId":"fixture","zipCode":"01234"}}))
                }
                "/com/main/mainView.do" => {
                    assert!(form.contains("csrf=new-csrf"));
                    Response::new(200,"text/html","const scui = 'captured-value';")
                }
                LIST => {
                    assert!(form.contains("scui=captured-value") && form.contains("selRowPage=10") && form.contains("rowPage=10"));
                    let list = if form.contains("viewPage=1") { vec![claim("1",json!("1"))] }
                    else if form.contains("viewPage=2") { vec![claim("5",json!("2")),claim("7",Value::Null)] }
                    else { vec![] };
                    Response::json(200,json!({"list":list,"vo":{"totalPage":3}}))
                }
                NOTICE => {
                    assert!(form.contains("rqestProcRegstrNo=1") && form.contains("deptSn=1"));
                    Response::new(200,"text/html",format!("<html><script>var result = {};</script>",json!({
                        "dtlVo":claim("1",json!("1")),"atchFileList":[{"fileUploadNo":"attachment","fileSn":"1",
                            "uploadFileOrginlNm":"가상.txt","atchmnflByteCo":"4"}],
                        "dntcFileList":[{"fileUploadNo":"notice-only"}]
                    })))
                }
                "/util/FileDownload.do" => {
                    assert_eq!(form,"fileUploadNo=attachment&fileSn=1");
                    Response::new(200,"application/octet-stream",b"data".to_vec())
                }
                _ => panic!("unexpected endpoint"),
            }
        }).await;
        let portal = Portal::with_origin(&server.url, Duration::ZERO);
        let (challenge, image) = portal.challenge().await.unwrap();
        assert_eq!(image.mime, "image/png");
        assert_eq!(challenge.media(true).await.unwrap().mime, "audio/wave");
        let login = challenge
            .login("fixture".into(), " fixture ", "123456")
            .await
            .unwrap();
        let claims = login
            .list("account", "2026-12-15", "2026-12-15")
            .await
            .unwrap();
        assert_eq!(claims.len(), 3);
        assert_eq!(claims[0].row.group_id.as_deref(), Some("original"));
        assert!(claims[2].row.dept_sn.is_none());
        let mut snapshot = Snapshot::new("snapshot".into(), claims);
        let list = snapshot
            .list(ListRequest {
                owner: Owner {
                    account_id: "account".into(),
                    snapshot_id: "snapshot".into(),
                },
                search: String::new(),
                status: "all".into(),
                sort: Sort::ReceivedDesc,
                page: 1,
                page_size: 10,
            })
            .unwrap();
        assert_eq!(list["rows"][0]["kind"], "multi");
        let detail = login.detail("account", "1", "1", "143").await.unwrap();
        assert_eq!(detail.sources.len(), 1);
        assert_eq!(
            detail.claim.attachment_issue.as_deref(),
            Some("첨부 유형 확인 필요")
        );
        let mut download = login.download(&detail.sources[0]).await.unwrap();
        assert_eq!(download.chunk().await.unwrap().unwrap().as_ref(), b"data");
        assert_eq!(requests.load(Ordering::SeqCst), 10);
    }

    #[test]
    fn login_actions_are_not_successes() {
        for (code, expected) in [
            ("12", "CAPTCHA_INVALID"),
            ("55", "AUTH_LOCKED"),
            ("03", "PORTAL_ACCOUNT_UNAVAILABLE"),
            ("88", "PORTAL_ACTION_REQUIRED"),
            ("01", "AUTH_INVALID"),
        ] {
            assert_eq!(
                check_login(&json!({"error_code":code}), "fixture", "csrf")
                    .unwrap_err()
                    .code,
                expected
            );
        }
        let value = json!({"modelAndView":{"model":{"result":{"error_code":"00","today":"2026/12/15",
            "rtnVO":{"mberId":"fixture","zipCode":"12345","useAgreePot":"2022/12/01"}}}}});
        assert_eq!(
            check_login(&value, "fixture", "csrf").unwrap_err().code,
            "PORTAL_ACTION_REQUIRED"
        );
        assert_eq!(
            check_login(&json!({"error_code":"00"}), "fixture", "csrf")
                .unwrap_err()
                .code,
            FORMAT
        );
    }

    #[tokio::test]
    async fn rate_limit_blocks_new_requests_without_automatic_retry() {
        let requests = Arc::new(AtomicUsize::new(0));
        let count = requests.clone();
        let server = serve(move |_| {
            count.fetch_add(1, Ordering::SeqCst);
            let mut response = Response::new(429, "text/html", "blocked");
            response.headers.push(("Retry-After", "60"));
            response
        })
        .await;
        let portal = Portal::with_origin(&server.url, Duration::ZERO);
        for _ in 0..2 {
            let error = portal.challenge().await.err().unwrap();
            assert_eq!(error.code, "RATE_LIMITED");
            assert!(error.retry_at.is_some());
        }
        assert_eq!(requests.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn repeated_portal_page_fails_as_incomplete() {
        let server = serve(|_| {
            Response::json(
                200,
                json!({"list":[claim("1",json!("1"))],"vo":{"totalPage":2}}),
            )
        })
        .await;
        let session = Session {
            portal: Portal::with_origin(&server.url, Duration::ZERO),
            client: client(true).unwrap(),
            login: "fixture".into(),
            scui: "test".into(),
        };
        let error = session
            .list("account", "2026-12-15", "2026-12-15")
            .await
            .err()
            .unwrap();
        assert_eq!(error.code, "PORTAL_PAGE_INCOMPLETE");
    }
}
