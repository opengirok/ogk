use super::{client, json, network, portal_date};
use crate::preview::{Claim, Error, Result};
use chrono::Utc;
use reqwest::{Client, Method, RequestBuilder, Response, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use uuid::Uuid;

pub const TABLE: &str = "ogk_bills_v1";
pub const COLUMNS: &str = "owner_id,account_id,registration_proc_number,dept_sn,registration_number,request_date,request_subject,request_description,proc_org_name,proc_org_full_name,proc_org_dept_name,open_status,open_status_code,notice_date,result_description,notice_state";
const KEYS: &str = "owner_id,account_id,registration_proc_number,dept_sn";
const REST: &str = "/rest/v1/ogk_bills_v1";
const FORMAT: &str = "DB_RESPONSE_INVALID";

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub host: String,
    pub owner_id: String,
    pub email: String,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Secret {
    key: String,
    refresh: String,
}

pub struct Session {
    client: Client,
    origin: String,
    pub project: Project,
    secret: Secret,
    access: String,
    expires_at: i64,
    refresh_dirty: bool,
}

#[derive(Deserialize)]
struct Auth {
    access_token: String,
    refresh_token: String,
    expires_in: i64,
    user: Option<User>,
}
#[derive(Deserialize)]
struct User {
    id: Uuid,
    email: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Row {
    pub owner_id: String,
    pub account_id: String,
    pub registration_proc_number: String,
    pub dept_sn: String,
    pub registration_number: String,
    pub request_date: String,
    pub request_subject: String,
    pub request_description: String,
    pub proc_org_name: Option<String>,
    pub proc_org_full_name: Option<String>,
    pub proc_org_dept_name: Option<String>,
    pub open_status: Option<String>,
    pub open_status_code: Option<String>,
    pub notice_date: Option<String>,
    pub result_description: Option<String>,
    pub notice_state: String,
}

#[derive(Deserialize, PartialOrd, Ord, PartialEq, Eq)]
struct RowKey {
    owner_id: String,
    account_id: String,
    registration_proc_number: String,
    dept_sn: String,
}

impl Row {
    pub fn from_claim(claim: Claim, owner: &str, account: &str) -> Option<Self> {
        let notice_state = claim.notice_state().to_owned();
        let row = claim.row;
        let number = row.registration_proc_number;
        let dept = row.dept_sn?;
        if !valid_key(&number) || !valid_key(&dept) {
            return None;
        }
        Some(Self {
            owner_id: owner.into(),
            account_id: account.into(),
            registration_proc_number: number,
            dept_sn: dept,
            registration_number: row.registration_number,
            request_date: portal_date(&row.request_date)?.to_string(),
            request_subject: row.request_subject,
            request_description: row.request_description,
            proc_org_name: row.proc_org_name,
            proc_org_full_name: row.proc_org_full_name,
            proc_org_dept_name: row.proc_org_dept_name,
            open_status: row.open_status,
            open_status_code: row.open_status_code,
            notice_date: row
                .notice_date
                .as_deref()
                .and_then(portal_date)
                .map(|d| d.to_string()),
            result_description: row.result_description,
            notice_state,
        })
    }

    fn key(&self) -> RowKey {
        RowKey {
            owner_id: self.owner_id.clone(),
            account_id: self.account_id.clone(),
            registration_proc_number: self.registration_proc_number.clone(),
            dept_sn: self.dept_sn.clone(),
        }
    }
}

fn validate_project(url: &str, key: &str) -> Result<String> {
    let input = url.trim();
    let tail = input.strip_prefix("https://").ok_or_else(Error::input)?;
    let hostname = tail.strip_suffix('/').unwrap_or(tail);
    let reference = hostname
        .strip_suffix(".supabase.co")
        .ok_or_else(Error::input)?;
    if reference.is_empty()
        || reference.len() > 63
        || !reference
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        || reference.starts_with('-')
        || reference.ends_with('-')
        || key.len() > 256
        || !key.strip_prefix("sb_publishable_").is_some_and(|tail| {
            !tail.is_empty()
                && tail
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
    {
        return Err(Error::input());
    }
    Ok(hostname.into())
}

impl Session {
    pub async fn connect(
        url: &str,
        key: String,
        email: &str,
        password: &str,
        account: &str,
    ) -> Result<Self> {
        let host = validate_project(url, &key)?;
        Self::connect_to(
            host.clone(),
            format!("https://{host}"),
            key,
            email,
            password,
            account,
        )
        .await
    }

    async fn connect_to(
        host: String,
        origin: String,
        key: String,
        email: &str,
        password: &str,
        account: &str,
    ) -> Result<Self> {
        if email.is_empty()
            || email.len() > 320
            || !email.contains('@')
            || password.is_empty()
            || password.len() > 4096
        {
            return Err(Error::input());
        }
        let mut session = Self {
            client: client(false)?,
            origin,
            project: Project {
                host,
                owner_id: String::new(),
                email: String::new(),
            },
            secret: Secret {
                key,
                refresh: String::new(),
            },
            access: String::new(),
            expires_at: 0,
            refresh_dirty: false,
        };
        let auth = session
            .token("password", json!({"email":email,"password":password}))
            .await?;
        session.set_auth(auth)?;
        let user = session.user().await?;
        session.project.owner_id = user.id.to_string();
        session.project.email = user.email.unwrap_or_else(|| email.to_owned());
        session.check(account).await?;
        Ok(session)
    }

    pub fn restore(project: Project, secret: Secret) -> Result<Self> {
        let origin = format!("https://{}", project.host);
        validate_project(&origin, &secret.key)?;
        Uuid::parse_str(&project.owner_id).map_err(|_| Error::new("DB_AUTH_REQUIRED"))?;
        Ok(Self {
            client: client(false)?,
            origin,
            project,
            secret,
            access: String::new(),
            expires_at: 0,
            refresh_dirty: false,
        })
    }

    pub fn secret(&self) -> Secret {
        self.secret.clone()
    }

    pub fn mark_refresh_saved(&mut self) {
        self.refresh_dirty = false;
    }

    pub async fn ensure(&mut self) -> Result<bool> {
        if self.expires_at > Utc::now().timestamp().saturating_add(60) {
            return Ok(self.refresh_dirty);
        }
        let auth = self
            .token(
                "refresh_token",
                json!({"refresh_token":self.secret.refresh}),
            )
            .await?;
        self.set_auth(auth)?;
        if self.user().await?.id.to_string() != self.project.owner_id {
            self.access.clear();
            self.expires_at = 0;
            return Err(Error::new("DB_AUTH_REQUIRED"));
        }
        self.refresh_dirty = true;
        Ok(true)
    }

    async fn token(&self, grant: &str, payload: Value) -> Result<Auth> {
        let response = self
            .request(Method::POST, "/auth/v1/token")
            .query(&[("grant_type", grant)])
            .json(&payload)
            .send()
            .await
            .map_err(network)?;
        if matches!(response.status().as_u16(), 400 | 401 | 403 | 422) {
            return Err(Error::new("DB_AUTH_REQUIRED"));
        }
        json(check_response(response).await?, FORMAT).await
    }

    fn set_auth(&mut self, auth: Auth) -> Result<()> {
        if auth.access_token.is_empty()
            || auth.refresh_token.is_empty()
            || auth.access_token.len() > 64 * 1024
            || auth.refresh_token.len() > 4096
            || auth.expires_in <= 0
            || (!self.project.owner_id.is_empty()
                && auth
                    .user
                    .is_some_and(|user| user.id.to_string() != self.project.owner_id))
        {
            return Err(Error::new("DB_AUTH_REQUIRED"));
        }
        self.access = auth.access_token;
        self.secret.refresh = auth.refresh_token;
        self.expires_at = Utc::now().timestamp().saturating_add(auth.expires_in);
        Ok(())
    }

    async fn user(&self) -> Result<User> {
        let response = self
            .request(Method::GET, "/auth/v1/user")
            .send()
            .await
            .map_err(network)?;
        json(check_response(response).await?, FORMAT).await
    }

    pub async fn end(&self) -> Result<()> {
        check_response(
            self.request(Method::POST, "/auth/v1/logout")
                .query(&[("scope", "local")])
                .send()
                .await
                .map_err(network)?,
        )
        .await?;
        Ok(())
    }

    pub async fn check(&self, account: &str) -> Result<()> {
        self.read(account, &[("limit", "1")]).await?;
        Ok(())
    }

    pub async fn pending(&self, account: &str) -> Result<Vec<Row>> {
        let mut rows = Vec::new();
        let mut seen = BTreeSet::new();
        for page in 0..=100 {
            let offset = (page * 100).to_string();
            let next = self
                .read(
                    account,
                    &[
                        ("notice_state", "eq.pending"),
                        ("order", "registration_proc_number.asc,dept_sn.asc"),
                        ("offset", &offset),
                        ("limit", "100"),
                    ],
                )
                .await?;
            if next.is_empty() {
                return Ok(rows);
            }
            if page == 100
                || next
                    .iter()
                    .any(|row| row.notice_state != "pending" || !seen.insert(row.key()))
            {
                return Err(Error::new("DB_PAGE_INCOMPLETE"));
            }
            rows.extend(next);
        }
        Err(Error::new("DB_PAGE_INCOMPLETE"))
    }

    pub async fn matches(&self, account: &str, row: &Row) -> Result<bool> {
        if !valid_key(&row.registration_proc_number) || !valid_key(&row.dept_sn) {
            return Err(Error::input());
        }
        let found = self
            .read(
                account,
                &[
                    (
                        "registration_proc_number",
                        &format!("eq.{}", row.registration_proc_number),
                    ),
                    ("dept_sn", &format!("eq.{}", row.dept_sn)),
                    ("limit", "2"),
                ],
            )
            .await?;
        Ok(found.as_slice() == std::slice::from_ref(row))
    }

    pub async fn upsert(&self, account: &str, rows: &[Row]) -> Result<()> {
        if rows.is_empty() || rows.len() > 50 || rows.iter().any(|row| !self.in_scope(row, account))
        {
            return Err(Error::input());
        }
        let expected: BTreeSet<_> = rows.iter().map(Row::key).collect();
        if expected.len() != rows.len() {
            return Err(Error::input());
        }
        let response = self
            .request(Method::POST, REST)
            .query(&[("on_conflict", KEYS), ("select", KEYS)])
            .header(
                "Prefer",
                "resolution=merge-duplicates,return=representation",
            )
            .json(rows)
            .send()
            .await;
        match response {
            Ok(response) if response.status().is_success() => {
                if let Ok(confirmed) = json::<Vec<RowKey>>(response, FORMAT).await {
                    if confirmed.len() == rows.len()
                        && confirmed.into_iter().collect::<BTreeSet<_>>() == expected
                    {
                        return Ok(());
                    }
                }
            }
            Ok(response) if response.status().is_client_error() => {
                check_response(response).await?;
            }
            _ => {}
        }
        for row in rows {
            if !matches!(self.matches(account, row).await, Ok(true)) {
                return Err(Error::new("REMOTE_OUTCOME_UNKNOWN"));
            }
        }
        Ok(())
    }

    async fn read(&self, account: &str, extra: &[(&str, &str)]) -> Result<Vec<Row>> {
        Uuid::parse_str(account).map_err(|_| Error::input())?;
        let response = self
            .request(Method::GET, REST)
            .query(&[
                ("select", COLUMNS),
                ("owner_id", &format!("eq.{}", self.project.owner_id)),
                ("account_id", &format!("eq.{account}")),
            ])
            .query(extra)
            .send()
            .await
            .map_err(network)?;
        let rows: Vec<Row> = json(check_response(response).await?, FORMAT).await?;
        if rows.iter().any(|row| !self.in_scope(row, account)) {
            return Err(Error::new("DB_FORBIDDEN"));
        }
        Ok(rows)
    }

    fn in_scope(&self, row: &Row, account: &str) -> bool {
        row.account_id == account && row.owner_id == self.project.owner_id
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let url = Url::parse(&format!("{}{path}", self.origin)).expect("validated project origin");
        let request = self
            .client
            .request(method, url)
            .header("apikey", &self.secret.key);
        if self.access.is_empty() {
            request
        } else {
            request.bearer_auth(&self.access)
        }
    }
}

async fn check_response(response: Response) -> Result<Response> {
    let status = response.status().as_u16();
    if (200..300).contains(&status) {
        return Ok(response);
    }
    if (500..600).contains(&status) {
        return Err(Error::new("UPSTREAM_5XX"));
    }
    let error = json::<Value>(response, FORMAT).await.unwrap_or(Value::Null);
    let code = match (status, error.get("code").and_then(Value::as_str)) {
        (401, _) => "DB_AUTH_REQUIRED",
        (403, _) | (_, Some("42501")) => "DB_FORBIDDEN",
        (404, _) | (_, Some("42P01" | "42703" | "42P10" | "PGRST204" | "PGRST205")) => {
            "DB_SCHEMA_MISMATCH"
        }
        (429, _) => "RATE_LIMITED",
        _ => FORMAT,
    };
    Err(Error::new(code))
}
fn valid_key(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 128
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integrations::test_http::{serve, Response};
    use std::sync::{Arc, Mutex};

    #[test]
    fn restricts_project_urls_and_keys() {
        assert!(validate_project("https://abc.supabase.co/", "sb_publishable_xyz").is_ok());
        for invalid in [
            "http://abc.supabase.co",
            "https://user@abc.supabase.co",
            "https://abc.supabase.co:443",
            "https://abc.supabase.co/#x",
            "https://abc.supabase.co.evil.test",
            "https://a.b.supabase.co",
            "https://abc.supabase.co/rest/v1",
            "https://abc.supabase.co?token=1",
        ] {
            assert!(
                validate_project(invalid, "sb_publishable_xyz").is_err(),
                "{invalid}"
            );
        }
        assert!(validate_project("https://abc.supabase.co", "sb_secret_xyz").is_err());
        assert!(validate_project("https://abc.supabase.co", "eyJ.foo.bar").is_err());
    }

    #[tokio::test]
    async fn scoped_read_and_upsert_reconciles_missing_response() {
        let owner = Uuid::new_v4().to_string();
        let account = Uuid::new_v4().to_string();
        let other_account = Uuid::new_v4().to_string();
        let remote_rows = Arc::new(Mutex::new(Vec::<Row>::new()));
        let store = remote_rows.clone();
        let user = owner.clone();
        let expected_account = account.clone();
        let other = other_account.clone();
        let server = serve(move |request| {
            assert_eq!(request.headers["apikey"], "sb_publishable_fixture");
            let target = Url::parse(&format!("http://fixture{}", request.target)).unwrap();
            if target.path() == "/auth/v1/token" {
                let input: Value = serde_json::from_slice(&request.body).unwrap();
                assert_eq!(request.method, "POST");
                match target.query() {
                    Some("grant_type=password") => assert_eq!(input["password"], "test-password"),
                    Some("grant_type=refresh_token") => {
                        assert_eq!(input["refresh_token"], "fixture-refresh")
                    }
                    _ => panic!("unexpected grant"),
                }
                return Response::json(
                    200,
                    json!({"access_token":"fixture-user-token","refresh_token":"fixture-refresh",
                    "expires_in":3600,"user":{"id":user,"email":"test@example.test"}}),
                );
            }
            assert_eq!(
                request.headers["authorization"],
                "Bearer fixture-user-token"
            );
            if target.path() == "/auth/v1/user" {
                return Response::json(200, json!({"id":user,"email":"test@example.test"}));
            }
            assert_eq!(target.path(), REST);
            let query: std::collections::HashMap<_, _> =
                target.query_pairs().into_owned().collect();
            let mut rows = store.lock().unwrap();
            if request.method == "POST" {
                assert_eq!(query["on_conflict"], KEYS);
                assert_eq!(
                    request.headers["prefer"],
                    "resolution=merge-duplicates,return=representation"
                );
                for row in serde_json::from_slice::<Vec<Row>>(&request.body).unwrap() {
                    assert_eq!(row.owner_id, user);
                    assert_eq!(row.account_id, expected_account);
                    rows.retain(|old| old.key() != row.key());
                    rows.push(row);
                }
                return Response::new(201, "application/json", Vec::new());
            }
            assert_eq!(query["owner_id"], format!("eq.{user}"));
            assert!(
                query["account_id"] == format!("eq.{expected_account}")
                    || query["account_id"] == format!("eq.{other}")
            );
            let filtered = rows
                .iter()
                .filter(|row| {
                    query["account_id"] == format!("eq.{}", row.account_id)
                        && query.get("registration_proc_number").is_none_or(|key| {
                            key == &format!("eq.{}", row.registration_proc_number)
                        })
                        && query
                            .get("dept_sn")
                            .is_none_or(|key| key == &format!("eq.{}", row.dept_sn))
                        && query
                            .get("notice_state")
                            .is_none_or(|state| state == &format!("eq.{}", row.notice_state))
                })
                .collect::<Vec<_>>();
            Response::json(
                200,
                json!(if query.get("offset").is_some_and(|n| n != "0") {
                    vec![]
                } else {
                    filtered
                }),
            )
        })
        .await;
        let mut session = Session::connect_to(
            "test.supabase.co".into(),
            server.url.clone(),
            "sb_publishable_fixture".into(),
            "test@example.test",
            "test-password",
            &account,
        )
        .await
        .unwrap();
        session.expires_at = 0;
        assert!(session.ensure().await.unwrap());
        session.mark_refresh_saved();
        let row = Row {
            owner_id: owner,
            account_id: account.clone(),
            registration_proc_number: "123".into(),
            dept_sn: "1".into(),
            registration_number: "1234".into(),
            request_subject: "test".into(),
            request_date: "2026-12-15".into(),
            request_description: "fixture text".into(),
            proc_org_name: None,
            proc_org_full_name: None,
            proc_org_dept_name: None,
            open_status: Some("접수".into()),
            open_status_code: None,
            notice_date: None,
            result_description: None,
            notice_state: "pending".into(),
        };
        let mut second = row.clone();
        second.dept_sn = "2".into();
        let batch = [row, second];
        session.upsert(&account, &batch).await.unwrap();
        session.upsert(&account, &batch).await.unwrap();
        assert_eq!(session.pending(&account).await.unwrap().len(), 2);
        assert!(session.pending(&other_account).await.unwrap().is_empty());
        assert!(session.upsert(&other_account, &batch).await.is_err());
        assert_eq!(remote_rows.lock().unwrap().len(), 2);
    }
}
