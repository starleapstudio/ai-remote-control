use iremote_core::{
    ApiErrorBody, ClientRole, DeviceListResponse, DeviceSummary, PresenceResponse, TokenPair,
};
use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ApiError {
    #[error("{message} ({code})")]
    Api { code: String, message: String },
    #[error("network: {0}")]
    Network(String),
    #[error("decode: {0}")]
    Decode(String),
}

impl ApiError {
    pub fn code(&self) -> &str {
        match self {
            Self::Api { code, .. } => code,
            Self::Network(_) => "network_error",
            Self::Decode(_) => "decode_error",
        }
    }

    pub fn message(&self) -> String {
        self.to_string()
    }
}

#[derive(Debug, Clone)]
pub struct ApiClient {
    base_url: String,
    access_token: Option<String>,
    refresh_token: Option<String>,
    agent: ureq::Agent,
}

impl ApiClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        let base = base_url.into().trim_end_matches('/').to_string();
        Self {
            base_url: base,
            access_token: None,
            refresh_token: None,
            agent: ureq::Agent::new(),
        }
    }

    pub fn set_tokens(&mut self, pair: &TokenPair) {
        self.access_token = Some(pair.access_token.clone());
        self.refresh_token = Some(pair.refresh_token.clone());
    }

    pub fn clear_tokens(&mut self) {
        self.access_token = None;
        self.refresh_token = None;
    }

    pub fn access_token(&self) -> Option<&str> {
        self.access_token.as_deref()
    }

    pub fn refresh_token(&self) -> Option<&str> {
        self.refresh_token.as_deref()
    }

    pub fn register(&mut self, username: &str, password: &str) -> Result<TokenPair, ApiError> {
        #[derive(Serialize)]
        struct Body<'a> {
            username: &'a str,
            password: &'a str,
        }
        let pair: TokenPair =
            self.post_json("/api/v1/auth/register", &Body { username, password })?;
        self.set_tokens(&pair);
        Ok(pair)
    }

    pub fn login(
        &mut self,
        username: &str,
        password: &str,
        role: ClientRole,
        device_id: &str,
    ) -> Result<TokenPair, ApiError> {
        #[derive(Serialize)]
        struct Body<'a> {
            username: &'a str,
            password: &'a str,
            client_type: &'a str,
            device_id: &'a str,
        }
        let pair: TokenPair = self.post_json(
            "/api/v1/auth/login",
            &Body {
                username,
                password,
                client_type: role.client_type(),
                device_id,
            },
        )?;
        self.set_tokens(&pair);
        Ok(pair)
    }

    pub fn refresh(&mut self) -> Result<TokenPair, ApiError> {
        let Some(refresh) = self.refresh_token.clone() else {
            return Err(ApiError::Api {
                code: "unauthorized".into(),
                message: "missing refresh_token".into(),
            });
        };
        #[derive(Serialize)]
        struct Body {
            refresh_token: String,
        }
        let pair: TokenPair = self.post_json(
            "/api/v1/auth/refresh",
            &Body {
                refresh_token: refresh,
            },
        )?;
        self.set_tokens(&pair);
        Ok(pair)
    }

    pub fn change_password(&self, old_password: &str, new_password: &str) -> Result<(), ApiError> {
        #[derive(Serialize)]
        struct Body<'a> {
            old_password: &'a str,
            new_password: &'a str,
        }
        self.post_json_empty(
            "/api/v1/auth/change-password",
            &Body {
                old_password,
                new_password,
            },
        )
    }

    pub fn heartbeat(
        &self,
        device_id: &str,
        hostname: &str,
        role: ClientRole,
    ) -> Result<(), ApiError> {
        #[derive(Serialize)]
        struct Body<'a> {
            device_id: &'a str,
            hostname: &'a str,
            os_version: &'a str,
            arch: &'a str,
            client_type: &'a str,
            candidates: [(); 0],
            timestamp_ms: i64,
        }
        let _: serde_json::Value = self.post_json(
            "/api/v1/devices/heartbeat",
            &Body {
                device_id,
                hostname,
                os_version: std::env::consts::OS,
                arch: std::env::consts::ARCH,
                client_type: role.client_type(),
                candidates: [],
                timestamp_ms: now_ms(),
            },
        )?;
        Ok(())
    }

    pub fn list_devices(&self) -> Result<Vec<DeviceSummary>, ApiError> {
        let resp: DeviceListResponse = self.get_json("/api/v1/devices")?;
        Ok(resp.devices)
    }

    pub fn presence(&self, target_device_id: &str) -> Result<PresenceResponse, ApiError> {
        self.get_json(&format!("/api/v1/devices/{target_device_id}/presence"))
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    fn auth_request(&self, method: &str, path: &str) -> Result<ureq::Request, ApiError> {
        let mut req = match method {
            "GET" => self.agent.get(&self.url(path)),
            "POST" => self.agent.post(&self.url(path)),
            _ => {
                return Err(ApiError::Network(format!("unsupported method {method}")));
            }
        };
        if let Some(token) = &self.access_token {
            req = req.set("Authorization", &format!("Bearer {token}"));
        }
        Ok(req)
    }

    fn post_json<B: Serialize, T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, ApiError> {
        let req = self.auth_request("POST", path)?;
        match req.send_json(body) {
            Ok(resp) => resp
                .into_json()
                .map_err(|e| ApiError::Decode(e.to_string())),
            Err(ureq::Error::Status(code, resp)) => Err(map_status(code, resp)),
            Err(e) => Err(ApiError::Network(e.to_string())),
        }
    }

    fn post_json_empty<B: Serialize>(&self, path: &str, body: &B) -> Result<(), ApiError> {
        let req = self.auth_request("POST", path)?;
        match req.send_json(body) {
            Ok(_) => Ok(()),
            Err(ureq::Error::Status(code, resp)) => Err(map_status(code, resp)),
            Err(e) => Err(ApiError::Network(e.to_string())),
        }
    }

    fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        let req = self.auth_request("GET", path)?;
        match req.call() {
            Ok(resp) => resp
                .into_json()
                .map_err(|e| ApiError::Decode(e.to_string())),
            Err(ureq::Error::Status(code, resp)) => Err(map_status(code, resp)),
            Err(e) => Err(ApiError::Network(e.to_string())),
        }
    }
}

fn map_status(status: u16, resp: ureq::Response) -> ApiError {
    if let Ok(body) = resp.into_json::<ApiErrorBody>() {
        return ApiError::Api {
            code: body.code,
            message: body.message,
        };
    }
    ApiError::Api {
        code: "http_error".into(),
        message: format!("HTTP {status}"),
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_builds() {
        let c = ApiClient::new("http://127.0.0.1:8080");
        assert!(c.access_token().is_none());
        assert_eq!(ClientRole::Controller.as_label(), "控制端");
        assert_eq!(ClientRole::Agent.client_type(), "windows");
    }
}
