//! Keenetic's RCI API: challenge-response login and rx/tx RRD samples.
use crate::{config::KeeneticConfig, platform::unprotect_password, telemetry::MAX_HISTORY};
use anyhow::{Context, Result, bail};
use reqwest::{StatusCode, Url, blocking::Client};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct Traffic {
    pub down: f32,
    pub up: f32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConnectionState {
    #[default]
    Unconfigured,
    Connecting,
    Connected,
    Unreachable,
    AuthFailed,
    InvalidResponse,
}
#[derive(Clone, Debug, Default)]
pub struct TrafficSnapshot {
    pub state: ConnectionState,
    pub history: VecDeque<Option<Traffic>>,
    pub current: Option<Traffic>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ConnectionConfig {
    url: String,
    login: String,
    password: Vec<u8>,
    interface: String,
}
impl From<&KeeneticConfig> for ConnectionConfig {
    fn from(c: &KeeneticConfig) -> Self {
        Self {
            url: c.url.clone(),
            login: c.login.clone(),
            password: c.encrypted_password.clone(),
            interface: c.interface.clone(),
        }
    }
}

pub struct KeeneticMonitor {
    pub config: ConnectionConfig,
    state: Arc<Mutex<TrafficSnapshot>>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl KeeneticMonitor {
    pub fn start(config: ConnectionConfig) -> Self {
        let state = Arc::new(Mutex::new(TrafficSnapshot::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let worker =
            if config.password.is_empty() || config.login.is_empty() || config.interface.is_empty()
            {
                None
            } else {
                let (state, stop, config) = (state.clone(), stop.clone(), config.clone());
                Some(thread::spawn(move || poll(config, state, stop)))
            };
        Self {
            config,
            state,
            stop,
            worker,
        }
    }
    pub fn snapshot(&self) -> TrafficSnapshot {
        self.state.lock().unwrap().clone()
    }
}
impl Drop for KeeneticMonitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
        }
    }
}

pub fn validate_url(value: &str) -> Result<String> {
    let url = Url::parse(value.trim()).context("invalid router URL")?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
    {
        bail!("use an HTTP(S) router origin without credentials or path");
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

fn poll(config: ConnectionConfig, state: Arc<Mutex<TrafficSnapshot>>, stop: Arc<AtomicBool>) {
    state.lock().unwrap().state = ConnectionState::Connecting;
    let Ok(url) = validate_url(&config.url) else {
        state.lock().unwrap().state = ConnectionState::InvalidResponse;
        return;
    };
    let Ok(password) = unprotect_password(&config.password) else {
        state.lock().unwrap().state = ConnectionState::AuthFailed;
        return;
    };
    let Ok(client) = Client::builder()
        .cookie_store(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(4))
        .build()
    else {
        return;
    };
    let mut authenticated = false;
    let mut retry = 0;
    while !stop.load(Ordering::Relaxed) {
        let mut sample = None;
        let status = if retry > 0 {
            retry -= 1;
            state.lock().unwrap().state
        } else {
            if !authenticated {
                match authenticate(&client, &url, &config.login, &password) {
                    Ok(()) => authenticated = true,
                    Err(status) => {
                        retry = 9;
                        state.lock().unwrap().state = status;
                    }
                }
            }
            if authenticated {
                match read_traffic(&client, &url, &config.interface) {
                    Ok(traffic) => {
                        sample = Some(traffic);
                        ConnectionState::Connected
                    }
                    Err(status) => {
                        authenticated = false;
                        retry = 4;
                        status
                    }
                }
            } else {
                state.lock().unwrap().state
            }
        };
        {
            let mut s = state.lock().unwrap();
            s.state = status;
            s.current = sample;
            s.history.push_back(sample);
            if s.history.len() > MAX_HISTORY {
                s.history.pop_front();
            }
        }
        thread::park_timeout(Duration::from_secs(1));
    }
    if authenticated {
        let _ = client.delete(format!("{url}/auth")).send();
    }
}
fn authenticate(
    client: &Client,
    url: &str,
    user: &str,
    password: &str,
) -> std::result::Result<(), ConnectionState> {
    let endpoint = format!("{url}/auth");
    let response = client
        .get(&endpoint)
        .send()
        .map_err(|_| ConnectionState::Unreachable)?;
    if response.status() == StatusCode::OK {
        return Ok(());
    }
    let header = |name| {
        response
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .ok_or(ConnectionState::AuthFailed)
    };
    let challenge = header("X-NDM-Challenge")?;
    let realm = header("X-NDM-Realm")?;
    let md5 = format!("{:x}", md5::compute(format!("{user}:{realm}:{password}")));
    let hash = format!("{:x}", Sha256::digest(format!("{challenge}{md5}")));
    let response = client
        .post(endpoint)
        .json(&json!({"login": user, "password": hash}))
        .send()
        .map_err(|_| ConnectionState::Unreachable)?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(ConnectionState::AuthFailed)
    }
}
fn read_traffic(
    client: &Client,
    url: &str,
    interface: &str,
) -> std::result::Result<Traffic, ConnectionState> {
    let response = client
        .post(format!("{url}/rci/show/interface/rrd"))
        .json(&json!([
            {"name": interface, "attribute": "rxspeed", "detail": 0},
            {"name": interface, "attribute": "txspeed", "detail": 0}
        ]))
        .send()
        .map_err(|_| ConnectionState::Unreachable)?;
    if response.status() == StatusCode::UNAUTHORIZED {
        return Err(ConnectionState::AuthFailed);
    }
    if !response.status().is_success() {
        return Err(ConnectionState::InvalidResponse);
    }
    let data: Value = response
        .json()
        .map_err(|_| ConnectionState::InvalidResponse)?;
    parse_traffic(&data).ok_or(ConnectionState::InvalidResponse)
}
fn parse_traffic(data: &Value) -> Option<Traffic> {
    let speed = |index: usize| {
        let entry = data.get(index)?;
        if entry
            .get("status")
            .and_then(Value::as_array)
            .is_some_and(|s| s.iter().any(|v| v["status"] == "error"))
        {
            return None;
        }
        let v = entry.get("data")?.get(0)?.get("v")?;
        let bits = v.as_f64().or_else(|| v.as_str()?.parse().ok())?;
        if bits.is_finite() && bits >= 0.0 {
            Some((bits / 1_000_000.0) as f32)
        } else {
            None
        }
    };
    Some(Traffic {
        down: speed(0)?,
        up: speed(1)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decodes_rrd_bits_per_second_to_mbps() {
        let data = json!([{"data":[{"v":125000000.0},{"v":8000}]},{"data":[{"v":"27500000"}]}]);
        let speed = parse_traffic(&data).unwrap();
        assert_eq!(speed.down, 125.0);
        assert_eq!(speed.up, 27.5);
    }
    #[test]
    fn reports_missing_or_failed_rci_fields() {
        let response = json!([{"data":[]},{"status":[{"status":"error"}],"data":[{"v":100}]}]);
        assert!(parse_traffic(&response).is_none());
        assert!(validate_url("ftp://192.168.1.1").is_err());
        assert!(validate_url("http://admin:secret@192.168.1.1").is_err());
        assert_eq!(
            validate_url("https://192.168.1.1/").unwrap(),
            "https://192.168.1.1"
        );
    }
}
