use anyhow::{anyhow, Result};
use reqwest::multipart::{Form, Part};
use serde_json::{json, Value};

/// Thin wrapper around the Telegram Bot API over a shared keep-alive HTTP client.
pub struct Api {
    http: reqwest::Client,
    base: String,
}

impl Api {
    pub fn new(http: reqwest::Client, token: &str) -> Self {
        Self {
            http,
            base: format!("https://api.telegram.org/bot{token}"),
        }
    }

    async fn parse(method: &str, resp: reqwest::Response) -> Result<Value> {
        let status = resp.status();
        let text = resp.text().await?;
        let value: Value = serde_json::from_str(&text)
            .map_err(|e| anyhow!("{method}: invalid JSON ({status}): {e}"))?;
        if value["ok"].as_bool() != Some(true) {
            return Err(anyhow!("{method} failed ({status}): {text}"));
        }
        Ok(value["result"].clone())
    }

    pub async fn call(&self, method: &str, body: Value) -> Result<Value> {
        let resp = self
            .http
            .post(format!("{}/{method}", self.base))
            .json(&body)
            .send()
            .await?;
        Self::parse(method, resp).await
    }

    /// Long-polls for updates. The server holds the request until something arrives.
    pub async fn get_updates(&self, offset: i64) -> Result<Vec<Value>> {
        let result = self
            .call(
                "getUpdates",
                json!({
                    "offset": offset,
                    "timeout": 25,
                    "allowed_updates": ["message", "callback_query"]
                }),
            )
            .await?;
        Ok(result.as_array().cloned().unwrap_or_default())
    }

    /// Uploads the photo as multipart. Used once; afterwards we reuse the cached file_id.
    pub async fn send_photo_upload(
        &self,
        chat_id: i64,
        photo: &[u8],
        caption: &str,
        keyboard: &Value,
    ) -> Result<Value> {
        let part = Part::bytes(photo.to_vec())
            .file_name("start.jpg")
            .mime_str("image/jpeg")?;
        let form = Form::new()
            .text("chat_id", chat_id.to_string())
            .text("caption", caption.to_string())
            .text("parse_mode", "HTML")
            .text("reply_markup", keyboard.to_string())
            .part("photo", part);
        let resp = self
            .http
            .post(format!("{}/sendPhoto", self.base))
            .multipart(form)
            .send()
            .await?;
        Self::parse("sendPhoto", resp).await
    }
}
