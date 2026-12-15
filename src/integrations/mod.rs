pub mod portal;
pub mod supabase;

use crate::preview::{Error, Result};
use chrono::{FixedOffset, NaiveDate, Utc};
use reqwest::{Client, Response};
use serde::de::DeserializeOwned;
use std::time::Duration;

fn client(cookies: bool) -> Result<Client> {
    Client::builder()
        .cookie_store(cookies)
        .redirect(reqwest::redirect::Policy::none())
        .http1_only()
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .no_proxy()
        .build()
        .map_err(network)
}

fn network(error: reqwest::Error) -> Error {
    Error::new(if error.is_timeout() {
        "NETWORK_TIMEOUT"
    } else {
        "NETWORK_ERROR"
    })
}

async fn body(mut response: Response, limit: usize, format: &'static str) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(network)? {
        if chunk.len() > limit.saturating_sub(bytes.len()) {
            return Err(Error::new(format));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn json<T: DeserializeOwned>(response: Response, format: &'static str) -> Result<T> {
    let bytes = body(response, 16 * 1024 * 1024, format).await?;
    serde_json::from_slice(&bytes).map_err(|_| Error::new(format))
}

pub fn today() -> NaiveDate {
    Utc::now()
        .with_timezone(&FixedOffset::east_opt(9 * 3600).unwrap())
        .naive_local()
        .date()
}

pub fn portal_date(value: &str) -> Option<NaiveDate> {
    let text = value.trim();
    let date = text.split_whitespace().next()?;
    ["%Y-%m-%d", "%Y.%m.%d", "%Y/%m/%d", "%Y%m%d"]
        .iter()
        .find_map(|format| NaiveDate::parse_from_str(date, format).ok())
}

#[cfg(test)]
mod test_http;
