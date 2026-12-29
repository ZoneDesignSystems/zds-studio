//! Requests to the few services that this program knows. No address comes from a model.

use crate::input;
use serde_json::Value;
use zds_core::{Control, Error};
#[cfg(not(target_family = "wasm"))]
use std::{sync::OnceLock, time::Duration};

/// More than any answer should have.
#[cfg(not(target_family = "wasm"))]
const MOST_BYTES: usize = 200 << 20;

#[cfg(not(target_family = "wasm"))]
fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent("zds-studio")
            .https_only(true)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .build()
            .expect("the settings are fixed")
    })
}

/// Tools run in threads of their own, and wait there. The connections belong
/// to one runtime, which stays, so that they can be used again.
#[cfg(not(target_family = "wasm"))]
fn wait<T>(work: impl Future<Output = T>) -> T {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().expect("a thread can be started")).block_on(work)
}

#[cfg(not(target_family = "wasm"))]
pub(crate) fn get(url: &str, query: &[(&str, &str)], control: &Control) -> Result<Vec<u8>, Error> {
    fetch(client().get(url).query(query), control)
}

/// For questions that are too long for an address.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn post(url: &str, form: &[(&str, &str)], control: &Control) -> Result<Vec<u8>, Error> {
    fetch(client().post(url).form(form), control)
}

pub(crate) fn json(bytes: &[u8]) -> Result<Value, Error> {
    serde_json::from_slice(bytes).or_else(|_| input("the data service gave an answer that cannot be read; try again later"))
}

#[cfg(not(target_family = "wasm"))]
fn fetch(request: reqwest::RequestBuilder, control: &Control) -> Result<Vec<u8>, Error> {
    let work = async {
        // One more try, since these services are busy at times.
        let second = request.try_clone();
        match read(request).await {
            Err((true, _)) if second.is_some() => {
                tokio::time::sleep(Duration::from_secs(2)).await;
                read(second.expect("just checked")).await
            }
            other => other,
        }
    };
    let stopped = async {
        while !control.is_cancelled() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    let answer = wait(async {
        tokio::select! {
            answer = work => answer.map_err(|(_, message)| message),
            _ = stopped => Err("cancelled".to_owned()),
        }
    });
    answer.or_else(input)
}

#[cfg(target_family = "wasm")]
pub(crate) fn get(url: &str, query: &[(&str, &str)], control: &Control) -> Result<Vec<u8>, Error> {
    // Without parameters, not even a question mark is added.
    let whole = if query.is_empty() { url.to_owned() } else { format!("{url}?{}", form(query)) };
    fetch(&whole, None, control)
}

/// For questions that are too long for an address.
#[cfg(target_family = "wasm")]
pub(crate) fn post(url: &str, query: &[(&str, &str)], control: &Control) -> Result<Vec<u8>, Error> {
    fetch(url, Some(form(query)), control)
}

#[cfg(target_family = "wasm")]
fn form(query: &[(&str, &str)]) -> String {
    url::form_urlencoded::Serializer::new(String::new()).extend_pairs(query).finish()
}

/// The page asks a second time by itself if a service is busy.
#[cfg(target_family = "wasm")]
fn fetch(url: &str, form: Option<String>, _: &Control) -> Result<Vec<u8>, Error> {
    let place = url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_else(|| "this website".into());
    match crate::host::fetch(url, form) {
        (0, _) => input(unreached(&place)),
        (200..300, bytes) => Ok(bytes),
        (status, _) => input(refused(&place, status)),
    }
}

fn unreached(place: &str) -> String {
    format!("{place} cannot be reached; check the internet connection")
}

fn refused(place: &str, status: u16) -> String {
    if status == 429 { format!("{place} has had too many requests; try again in a few minutes") } else { format!("{place} answered with error {status}") }
}

/// On failure, says whether another try may help.
#[cfg(not(target_family = "wasm"))]
async fn read(request: reqwest::RequestBuilder) -> Result<Vec<u8>, (bool, String)> {
    let lost = |e: reqwest::Error| {
        let place = e.url().and_then(|u| u.host_str()).unwrap_or("the data service").to_owned();
        (true, unreached(&place))
    };
    let mut answer = request.send().await.map_err(lost)?;
    let (status, place) = (answer.status(), answer.url().host_str().unwrap_or_default().to_owned());
    if !status.is_success() {
        return Err((status.is_server_error(), refused(&place, status.as_u16())));
    }
    let mut bytes = Vec::new();
    while let Some(part) = answer.chunk().await.map_err(lost)? {
        bytes.extend_from_slice(&part);
        if bytes.len() > MOST_BYTES {
            return Err((false, format!("the file at {place} is too large")));
        }
    }
    Ok(bytes)
}
