use anyhow::{anyhow, Result};
use serde_json::Value;
use std::{sync::RwLock, time::Duration};

#[derive(Clone, Copy)]
pub struct Rate {
    pub usd: f64,
    pub change_24h: f64,
}

static RATE: RwLock<Option<Rate>> = RwLock::new(None);

/// Latest cached TON rate. Button handlers read this, so they never wait on the network.
pub fn current() -> Option<Rate> {
    *RATE.read().unwrap_or_else(|p| p.into_inner())
}

async fn get_json(http: &reqwest::Client, url: &str) -> Result<Value> {
    let text = http.get(url).send().await?.error_for_status()?.text().await?;
    Ok(serde_json::from_str(&text)?)
}

/// Primary source: TonAPI rates endpoint.
async fn fetch_tonapi(http: &reqwest::Client) -> Result<Rate> {
    let v = get_json(http, "https://tonapi.io/v2/rates?tokens=ton&currencies=usd").await?;
    let usd = v["rates"]["TON"]["prices"]["USD"]
        .as_f64()
        .ok_or_else(|| anyhow!("tonapi: missing USD price"))?;
    // diff_24h is a string like "+1.25%"
    let change = v["rates"]["TON"]["diff_24h"]["USD"]
        .as_str()
        .map(|s| s.trim_end_matches('%').replace('+', "").parse::<f64>().unwrap_or(0.0))
        .unwrap_or(0.0);
    Ok(Rate { usd, change_24h: change })
}

/// Fallback source: CoinGecko.
async fn fetch_coingecko(http: &reqwest::Client) -> Result<Rate> {
    let v = get_json(
        http,
        "https://api.coingecko.com/api/v3/simple/price?ids=the-open-network&vs_currencies=usd&include_24hr_change=true",
    )
    .await?;
    let usd = v["the-open-network"]["usd"]
        .as_f64()
        .ok_or_else(|| anyhow!("coingecko: missing USD price"))?;
    let change = v["the-open-network"]["usd_24h_change"].as_f64().unwrap_or(0.0);
    Ok(Rate { usd, change_24h: change })
}

pub async fn refresh(http: &reqwest::Client) {
    let result = match fetch_tonapi(http).await {
        Ok(r) => Ok(r),
        Err(e) => {
            eprintln!("tonapi rate failed, trying coingecko: {e:#}");
            fetch_coingecko(http).await
        }
    };
    match result {
        Ok(rate) => {
            *RATE.write().unwrap_or_else(|p| p.into_inner()) = Some(rate);
        }
        Err(e) => eprintln!("rate refresh failed, keeping last value: {e:#}"),
    }
}

/// Refreshes the cache every 15 seconds in the background.
pub async fn refresh_loop(http: reqwest::Client) {
    loop {
        tokio::time::sleep(Duration::from_secs(15)).await;
        refresh(&http).await;
    }
}
