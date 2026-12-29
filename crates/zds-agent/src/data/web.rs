//! Requests to the few services that this program knows. No address comes from a model.

use crate::input;
use serde_json::Value;
use std::{sync::OnceLock, time::Duration};
use zds_core::{Control, Error};

/// More than any answer should have.
const MOST_BYTES: usize = 200 << 20;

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
fn wait<T>(work: impl Future<Output = T>) -> T {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().expect("a thread can be started")).block_on(work)
}

pub(crate) fn get(url: &str, query: &[(&str, &str)], control: &Control) -> Result<Vec<u8>, Error> {
    fetch(client().get(url).query(query), control)
}

/// For questions that are too long for an address.
pub(crate) fn post(url: &str, form: &[(&str, &str)], control: &Control) -> Result<Vec<u8>, Error> {
    fetch(client().post(url).form(form), control)
}

pub(crate) fn json(bytes: &[u8]) -> Result<Value, Error> {
    serde_json::from_slice(bytes).or_else(|_| input("the data service gave an answer that cannot be read; try again later"))
}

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

/// On failure, says whether another try may help.
async fn read(request: reqwest::RequestBuilder) -> Result<Vec<u8>, (bool, String)> {
    let lost = |e: reqwest::Error| {
        let place = e.url().and_then(|u| u.host_str()).unwrap_or("the data service").to_owned();
        (true, format!("{place} cannot be reached; check the internet connection"))
    };
    let mut answer = request.send().await.map_err(lost)?;
    let (status, place) = (answer.status(), answer.url().host_str().unwrap_or_default().to_owned());
    if status.as_u16() == 429 {
        return Err((false, format!("{place} has had too many requests; try again in a few minutes")));
    }
    if !status.is_success() {
        return Err((status.is_server_error(), format!("{place} answered with error {}", status.as_u16())));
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
