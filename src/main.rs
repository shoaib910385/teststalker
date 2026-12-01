mod rate;
mod telegram;
mod ui;

use anyhow::{anyhow, Context, Result};
use serde_json::{json, Value};
use std::{
    env, fs,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};
use telegram::Api;

static START: OnceLock<Instant> = OnceLock::new();
static IMAGE: OnceLock<Vec<u8>> = OnceLock::new();
/// Telegram file_id of the start photo. After the first upload, every /start reuses it,
/// so no image bytes are sent again.
static PHOTO_ID: Mutex<Option<String>> = Mutex::new(None);
/// Bot API RTT in microseconds, refreshed in the background.
static PING_US: AtomicU64 = AtomicU64::new(0);

const START_IMAGE: &str = "assets/IMG_20261104_014431_321.jpg";

fn uptime() -> String {
    let seconds = START.get().map(|s| s.elapsed().as_secs()).unwrap_or(0);
    format!(
        "{}d {}h {}m {}s",
        seconds / 86_400,
        seconds % 86_400 / 3_600,
        seconds % 3_600 / 60,
        seconds % 60
    )
}

async fn send_start(api: &Api, chat_id: i64, russian: bool) -> Result<()> {
    let caption = ui::start_caption(russian);
    let keyboard = ui::start_keyboard();

    let cached = PHOTO_ID.lock().unwrap_or_else(|p| p.into_inner()).clone();
    if let Some(file_id) = cached {
        let body = json!({
            "chat_id": chat_id,
            "photo": file_id,
            "caption": caption,
            "parse_mode": "HTML",
            "reply_markup": keyboard,
        });
        if api.call("sendPhoto", body).await.is_ok() {
            return Ok(());
        }
        // Cached file_id was rejected; fall through to a fresh upload.
    }

    let image = IMAGE.get().ok_or_else(|| anyhow!("start image not loaded"))?;
    let result = api
        .send_photo_upload(chat_id, image, &caption, &keyboard)
        .await?;
    let id = result["photo"]
        .as_array()
        .and_then(|sizes| sizes.last())
        .and_then(|p| p["file_id"].as_str())
        .map(str::to_owned);
    if let Some(id) = id {
        *PHOTO_ID.lock().unwrap_or_else(|p| p.into_inner()) = Some(id);
    }
    Ok(())
}

async fn measure_rtt(api: &Api) {
    let started = Instant::now();
    if api.call("getMe", json!({})).await.is_ok() {
        PING_US.store(started.elapsed().as_micros() as u64, Ordering::Relaxed);
    }
}

fn fmt_ms(us: u64) -> String {
    if us == 0 {
        "…".to_string()
    } else {
        format!("{:.1} ms", us as f64 / 1000.0)
    }
}

fn ping_text(rtt_us: u64, reply: &str) -> String {
    format!(
        "🏓 <b>Pong!</b>\n⚡ Bot API RTT: <code>{}</code>\n⏳ Reply time: <code>{reply}</code>\n⏱ Uptime: <code>{}</code>",
        fmt_ms(rtt_us),
        uptime()
    )
}

async fn ping(api: &Api, chat_id: i64, received: Instant) -> Result<()> {
    let rtt = PING_US.load(Ordering::Relaxed);

    // Send right away with a placeholder so the user gets an instant reply.
    let sent = api
        .call(
            "sendMessage",
            json!({
                "chat_id": chat_id,
                "parse_mode": "HTML",
                "text": ping_text(rtt, "…"),
            }),
        )
        .await?;

    // Reply time = from the update arriving to the message being delivered.
    let reply = format!("{:.1} ms", received.elapsed().as_micros() as f64 / 1000.0);
    api.call(
        "editMessageText",
        json!({
            "chat_id": chat_id,
            "message_id": sent["message_id"],
            "parse_mode": "HTML",
            "text": ping_text(rtt, &reply),
        }),
    )
    .await?;
    Ok(())
}

async fn handle_message(api: &Api, msg: &Value, received: Instant) -> Result<()> {
    if msg["from"]["is_bot"].as_bool() == Some(true) {
        return Ok(());
    }
    let Some(chat_id) = msg["chat"]["id"].as_i64() else {
        return Ok(());
    };
    let text = msg["text"].as_str().unwrap_or("");
    // Accept "/cmd" and "/cmd@botname".
    let command = text
        .split_whitespace()
        .next()
        .unwrap_or("")
        .split('@')
        .next()
        .unwrap_or("");

    match command {
        "/start" => send_start(api, chat_id, false).await?,
        "/rstart" => send_start(api, chat_id, true).await?,
        "/ping" => ping(api, chat_id, received).await?,
        _ => {}
    }
    Ok(())
}

async fn handle_callback(api: &Api, cb: &Value) -> Result<()> {
    let id = cb["id"].as_str().unwrap_or_default();
    let data = cb["data"].as_str().unwrap_or("");

    // Reads only the in-memory cache, so the answer goes out immediately.
    let mut body = json!({ "callback_query_id": id });
    if let Some(label) = ui::button_label(data) {
        let text = match rate::current() {
            Some(r) => format!(
                "{label} · 1 TON = ${:.2} ({:+.2}% 24h)",
                r.usd, r.change_24h
            ),
            None => format!("{label} · TON rate unavailable, try again"),
        };
        body["text"] = json!(text);
    }
    api.call("answerCallbackQuery", body).await?;
    Ok(())
}

async fn handle_update(api: Arc<Api>, update: Value, received: Instant) -> Result<()> {
    if let Some(msg) = update.get("message") {
        handle_message(&api, msg, received).await
    } else if let Some(cb) = update.get("callback_query") {
        handle_callback(&api, cb).await
    } else {
        Ok(())
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    START.set(Instant::now()).ok();

    let token = env::var("BOT_TOKEN").context("BOT_TOKEN is missing")?;
    let image = fs::read(START_IMAGE)
        .with_context(|| format!("Could not read start image at `{START_IMAGE}`"))?;
    IMAGE.set(image).ok();

    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .pool_max_idle_per_host(4)
        .tcp_keepalive(Duration::from_secs(30))
        .build()?;

    let api = Arc::new(Api::new(http.clone(), &token));
    let me = api
        .call("getMe", json!({}))
        .await
        .context("bot token check failed")?;
    println!(
        "stalker is online as @{}",
        me["username"].as_str().unwrap_or("?")
    );

    measure_rtt(&api).await;
    let rtt_api = Arc::clone(&api);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(25)).await;
            measure_rtt(&rtt_api).await;
        }
    });

    rate::refresh(&http).await;
    tokio::spawn(rate::refresh_loop(http.clone()));

    let mut offset: i64 = 0;
    loop {
        match api.get_updates(offset).await {
            Ok(updates) => {
                for update in updates {
                    let received = Instant::now();
                    if let Some(id) = update["update_id"].as_i64() {
                        offset = id + 1;
                    }
                    let api = Arc::clone(&api);
                    tokio::spawn(async move {
                        if let Err(e) = handle_update(api, update, received).await {
                            eprintln!("update handler error: {e:#}");
                        }
                    });
                }
            }
            Err(e) => {
                eprintln!("getUpdates error: {e:#}");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
}
