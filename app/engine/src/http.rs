//! Web requests with a timeout and polite retries.

use std::{sync::OnceLock, thread::sleep, time::Duration};

use anyhow::{anyhow, Result};
use serde_json::Value;
use ureq::Agent;

fn agent() -> &'static Agent {
    static AGENT: OnceLock<Agent> = OnceLock::new();
    AGENT.get_or_init(|| Agent::config_builder().timeout_global(Some(Duration::from_secs(90))).user_agent("parking-signal/1.0").build().into())
}

fn retry(tries: u32, call: impl Fn() -> Result<Value, ureq::Error>) -> Result<Value> {
    let mut wait = 1;
    for left in (0..tries).rev() {
        match call() {
            Ok(value) => return Ok(value),
            // Asking again will not fix a bad request, only a busy or broken service.
            Err(ureq::Error::StatusCode(code)) if code < 429 && code != 424 => return Err(anyhow!("the service answered {code}")),
            Err(e) if left == 0 => return Err(anyhow!("the service did not answer: {e}")),
            Err(_) => sleep(Duration::from_secs(wait)),
        }
        wait *= 2;
    }
    unreachable!("the last try returns")
}

const LIMIT: u64 = 60_000_000;

pub fn get(url: &str, tries: u32) -> Result<Value> {
    retry(tries, || agent().get(url).call()?.body_mut().with_config().limit(LIMIT).read_json())
}

pub fn post(url: &str, body: &Value, tries: u32) -> Result<Value> {
    retry(tries, || agent().post(url).send_json(body)?.body_mut().with_config().limit(LIMIT).read_json())
}

pub fn post_form(url: &str, field: &str, value: &str, tries: u32) -> Result<Value> {
    retry(tries, || agent().post(url).send_form([(field, value)])?.body_mut().with_config().limit(LIMIT).read_json())
}

/// Makes text safe to put in a web address.
pub fn encode(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
