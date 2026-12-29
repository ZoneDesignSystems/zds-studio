//! Requests to the service that runs the model. The answer arrives in parts.

use std::time::Duration;

pub(super) struct Ask {
    pub url: String,
    pub key: Option<String>,
    /// JSON to send. Without it, something is only read.
    pub body: Option<String>,
    /// For the whole answer, if it should be quick.
    pub limit: Option<Duration>,
}

pub(super) enum Lost {
    /// Nobody answered.
    Unreached,
    /// It stopped in the middle.
    Broken,
}

impl Ask {
    pub fn read(url: String, key: &Option<String>, seconds: u64) -> Self {
        Self { url, key: key.clone(), body: None, limit: Some(Duration::from_secs(seconds)) }
    }
}

impl Reply {
    pub fn is_good(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub async fn text(mut self) -> Result<String, Lost> {
        let mut bytes = Vec::new();
        while let Some(part) = self.part().await? {
            bytes.extend_from_slice(&part);
        }
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

#[cfg(not(target_family = "wasm"))]
mod here {
    use super::{Ask, Lost};
    use std::{sync::OnceLock, time::Duration};

    pub struct Reply {
        pub status: u16,
        answer: reqwest::Response,
    }

    fn client() -> &'static reqwest::Client {
        static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
        // A local model may first have to be loaded, which takes minutes.
        CLIENT.get_or_init(|| reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).read_timeout(Duration::from_secs(600)).build().expect("the settings are fixed"))
    }

    fn lost(e: reqwest::Error) -> Lost {
        if e.is_connect() || e.is_timeout() { Lost::Unreached } else { Lost::Broken }
    }

    pub async fn send(ask: Ask) -> Result<Reply, Lost> {
        let mut request = match ask.body {
            Some(body) => client().post(ask.url).header("Content-Type", "application/json").body(body),
            None => client().get(ask.url),
        };
        if let Some(key) = ask.key {
            request = request.bearer_auth(key);
        }
        if let Some(limit) = ask.limit {
            request = request.timeout(limit);
        }
        let answer = request.send().await.map_err(lost)?;
        Ok(Reply { status: answer.status().as_u16(), answer })
    }

    impl Reply {
        pub async fn part(&mut self) -> Result<Option<Vec<u8>>, Lost> {
            Ok(self.answer.chunk().await.map_err(lost)?.map(|b| b.to_vec()))
        }
    }
}

#[cfg(target_family = "wasm")]
mod here {
    use super::{Ask, Lost};
    use crate::host::{self, Stream};

    pub struct Reply {
        pub status: u16,
        stream: Stream,
    }

    pub async fn send(ask: Ask) -> Result<Reply, Lost> {
        let seconds = ask.limit.map(|l| l.as_secs());
        let mut stream = host::ask(&serde_json::json!({ "url": ask.url, "key": ask.key, "body": ask.body, "seconds": seconds }));
        let status = stream.status().await.ok_or(Lost::Unreached)?;
        Ok(Reply { status, stream })
    }

    impl Reply {
        pub async fn part(&mut self) -> Result<Option<Vec<u8>>, Lost> {
            self.stream.part().await.map_err(|_| Lost::Broken)
        }
    }
}

pub(super) use here::{Reply, send};
