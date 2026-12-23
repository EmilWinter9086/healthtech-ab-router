use reqwest::{Client, StatusCode};
use serde::Deserialize;
use std::{env, fmt};

const BASE_URL: &str = "https://api.infrai.cc";

#[derive(Debug, Deserialize)]
struct Envelope<T> { ok: bool, data: Option<T>, error: Option<ApiError> }
#[derive(Debug, Deserialize)]
struct ApiError { code: Option<String>, message: Option<String> }
#[derive(Debug, Deserialize)]
struct FlagData { value: serde_json::Value }
#[derive(Debug)]
pub enum InfraiError { Transport(String), Api(String), FlagNotFound, MissingData }
impl fmt::Display for InfraiError { fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f, "{self:?}") } }
impl std::error::Error for InfraiError {}

#[derive(Clone)]
struct Infrai { http: Client, key: String }
impl Infrai {
    fn from_env() -> Result<Self, InfraiError> { Ok(Self { http: Client::new(), key: env::var("INFRAI_API_KEY").map_err(|_| InfraiError::Api("INFRAI_API_KEY is required".into()))? }) }
    async fn get<T: for<'de> Deserialize<'de>>(&self, path: &str) -> Result<T, InfraiError> {
        let mut delay = 200;
        for attempt in 0..3 {
            let response = self.http.get(format!("{BASE_URL}{path}")).header("Authorization", format!("Bearer {}", self.key)).send().await.map_err(|e| InfraiError::Transport(e.to_string()))?;
            let status = response.status();
            let env: Envelope<T> = response.json().await.map_err(|e| InfraiError::Transport(e.to_string()))?;
            if env.ok { return env.data.ok_or(InfraiError::MissingData); }
            if status == StatusCode::TOO_MANY_REQUESTS && attempt < 2 { tokio::time::sleep(std::time::Duration::from_millis(delay)).await; delay *= 2; continue; }
            let e = env.error.unwrap_or(ApiError { code: None, message: None });
            if e.code.as_deref() == Some("FLAG_NOT_FOUND") { return Err(InfraiError::FlagNotFound); }
            return Err(InfraiError::Api(format!("{}: {}", e.code.unwrap_or_default(), e.message.unwrap_or_default())));
        }
        Err(InfraiError::Api("request retries exhausted".into()))
    }
    // Infrai capability: flags.get_value
    async fn flag_value(&self, key: &str) -> Result<serde_json::Value, InfraiError> { flag_or_default(self.get::<FlagData>(&format!("/v1/flags/get_value/{key}")).await.map(|data| data.value)) }
    async fn user(&self, user_id: &str) -> Result<serde_json::Value, InfraiError> { self.get(&format!("/v1/auth/user/get/{user_id}")).await }
}

// A missing rollout configuration uses one stable baseline until the flag is set.
// Authentication, transport, and other API failures must still reach the caller.
fn flag_or_default(result: Result<serde_json::Value, InfraiError>) -> Result<serde_json::Value, InfraiError> {
    match result {
        Err(InfraiError::FlagNotFound) => Ok(serde_json::Value::Bool(false)),
        other => other,
    }
}

fn assign_bucket(user_id: &str, flag_value: &str) -> &'static str {
    let hash = user_id.bytes().chain(flag_value.bytes()).fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    if hash % 2 == 0 { "control" } else { "care-team" }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let user_id = env::args().nth(1).unwrap_or_else(|| "patient-42".into());
    let client = Infrai::from_env()?;
    let flag = client.flag_value("appointment-notifications") .await?;
    let _patient = client.user(&user_id).await?;
    let variant = assign_bucket(&user_id, &flag.to_string());
    println!("appointment workflow for {user_id}: {variant} notifications");
    Ok(())
}

#[cfg(test)]
mod tests { use super::*; #[test] fn bucket_is_stable_for_patient() { assert_eq!(assign_bucket("patient-42", "enabled"), assign_bucket("patient-42", "enabled")); assert_ne!(assign_bucket("patient-42", "enabled"), assign_bucket("patient-43", "enabled")); } }

#[cfg(test)]
mod flag_tests {
    use super::*;

    #[test]
    fn flag_response_hashes_only_the_value() {
        for value in [serde_json::json!(true), serde_json::json!("enabled"), serde_json::json!({"enabled": true})] {
            for variant in [None, Some("control"), Some("care-team")] {
                let mut data = serde_json::json!({"value": value});
                if let Some(variant) = variant { data["variant"] = serde_json::json!(variant); }
                let decoded: FlagData = serde_json::from_value(data).unwrap();
                let flag = flag_or_default(Ok(decoded.value)).unwrap();
                assert_eq!(flag.to_string(), value.to_string());
                assert_eq!(assign_bucket("patient-42", &flag.to_string()), assign_bucket("patient-42", &value.to_string()));
            }
        }
    }

    #[test]
    fn missing_flag_uses_stable_baseline() {
        assert_eq!(flag_or_default(Err(InfraiError::FlagNotFound)).unwrap(), serde_json::json!(false));
        assert_eq!(flag_or_default(Ok(serde_json::json!("enabled"))).unwrap(), serde_json::json!("enabled"));
    }

    #[test]
    fn other_failures_are_not_defaulted() {
        assert!(matches!(flag_or_default(Err(InfraiError::Api("UNAUTHORIZED".into()))), Err(InfraiError::Api(_))));
        assert!(matches!(flag_or_default(Err(InfraiError::Transport("offline".into()))), Err(InfraiError::Transport(_))));
    }
}
