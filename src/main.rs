use anyhow::{anyhow, Context, Result};
use grammers_client::{
    message::InputMessage,
    sender::{SenderPool, UpdatesConfiguration},
    session::storages::MemorySession,
    tl,
    update::Update,
    Client,
};
use reqwest::multipart::{Form, Part};
use std::{
    env,
    fs,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, OnceLock,
    },
    time::{Duration, Instant},
};

static START: OnceLock<Instant> = OnceLock::new();
static PING_MS: AtomicU64 = AtomicU64::new(0);
static PING_ID: AtomicU64 = AtomicU64::new(1);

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

async fn measure_mtproto(client: &Client) {
    let started = Instant::now();
    let ping_id = PING_ID.fetch_add(1, Ordering::Relaxed) as i64;
    if client
        .invoke(&tl::functions::Ping { ping_id })
        .await
        .is_ok()
    {
        PING_MS.store(started.elapsed().as_millis() as u64, Ordering::Relaxed);
    }
}

fn custom_emoji(id: &str, fallback: &str) -> String {
    format!("<tg-emoji emoji-id=\"{id}\">{fallback}</tg-emoji>")
}

fn start_caption(russian: bool) -> String {
    let sparkle = custom_emoji("5222108309795908493", "✨");
    let lightning = custom_emoji("5219943216781995020", "⚡");
    let heart = custom_emoji("5321376647662828540", "❤️");
    let star = custom_emoji("5321485469249198987", "⭐️");

    if russian {
        format!(
            "{sparkle} <b>Добро пожаловать!</b>\n\n\
             {lightning} Покупайте Stars, Premium и баланс Telegram всего за несколько кликов! {heart}\n\n\
             <blockquote><b>{star} 11,630,500 Stars уже куплено через наш сервис (~$197,340).</b></blockquote>"
        )
    } else {
        format!(
            "{sparkle} <b>Welcome!</b>\n\n\
             {lightning} Buy Stars, Premium, and Telegram balance with just a few clicks! {heart}\n\n\
             <blockquote><b>{star} 11,630,500 Stars have been purchased through our service (~$197,340).</b></blockquote>"
        )
    }
}

fn start_keyboard() -> String {
    // Telegram supports one style per button. Buy Stars uses the success style;
    // the remaining buttons intentionally omit style.
    serde_json::json!({
        "inline_keyboard": [
            [{
                "text": "Buy Stars",
                "callback_data": "buy_stars",
                "icon_custom_emoji_id": "5321485469249198987",
                "style": "success"
            }],
            [{
                "text": "Premium",
                "callback_data": "premium",
                "icon_custom_emoji_id": "5983399041197675256"
            }],
            [
                {
                    "text": "Ton",
                    "callback_data": "ton",
                    "icon_custom_emoji_id": "5359839518612564329"
                },
                {
                    "text": "NFTs",
                    "callback_data": "nfts",
                    "icon_custom_emoji_id": "6030561664758191905"
                }
            ],
            [{
                "text": "History",
                "callback_data": "history",
                "icon_custom_emoji_id": "6021708083598727674"
            }],
            [
                {
                    "text": "Funds",
                    "callback_data": "funds",
                    "icon_custom_emoji_id": "5258204546391351475"
                },
                {
                    "text": "Support",
                    "callback_data": "support",
                    "icon_custom_emoji_id": "5260535596941582167"
                }
            ]
        ]
    })
    .to_string()
}

async fn send_start(
    http: &reqwest::Client,
    bot_token: &str,
    chat_id: i64,
    russian: bool,
) -> Result<()> {
    let image = fs::read(START_IMAGE)
        .with_context(|| format!("Could not read start image at `{START_IMAGE}`"))?;
    let photo = Part::bytes(image)
        .file_name("start.jpg")
        .mime_str("image/jpeg")?;

    let form = Form::new()
        .text("chat_id", chat_id.to_string())
        .text("caption", start_caption(russian))
        .text("parse_mode", "HTML")
        .text("reply_markup", start_keyboard())
        .part("photo", photo);

    let url = format!("https://api.telegram.org/bot{bot_token}/sendPhoto");
    let response = http.post(url).multipart(form).send().await?;
    let status = response.status();
    let body = response.text().await?;
    if !status.is_success() || !body.contains("\"ok\":true") {
        return Err(anyhow!("Telegram Bot API sendPhoto failed ({status}): {body}"));
    }
    Ok(())
}

async fn handle(
    client: Client,
    http: reqwest::Client,
    bot_token: String,
    update: Update,
) -> Result<()> {
    match update {
        Update::NewMessage(message) if !message.outgoing() => {
            let command = message.text().split_whitespace().next().unwrap_or("");

            if command == "/start" || command.starts_with("/start@") {
                if let Some(chat_id) = message.peer_id().bot_api_dialog_id() {
                    send_start(&http, &bot_token, chat_id, false).await?;
                }
            } else if command == "/rstart" || command.starts_with("/rstart@") {
                if let Some(chat_id) = message.peer_id().bot_api_dialog_id() {
                    send_start(&http, &bot_token, chat_id, true).await?;
                }
            } else if command == "/ping" || command.starts_with("/ping@") {
                measure_mtproto(&client).await;
                let latency = PING_MS.load(Ordering::Relaxed);
                message
                    .respond(InputMessage::new().html(format!(
                        "🏓 <b>Pong!</b>\n⚡ MTProto API RTT: <code>{latency} ms</code>\n⏱ Uptime: <code>{}</code>",
                        uptime()
                    )))
                    .await?;
            }
        }
        Update::CallbackQuery(query) => {
            // Acknowledge immediately to stop Telegram's button loading indicator.
            query.answer().send().await?;
        }
        _ => {}
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    START.set(Instant::now()).ok();

    let bot_token = env::var("BOT_TOKEN").context("BOT_TOKEN is missing")?;
    let api_id: i32 = env::var("API_ID")
        .context("API_ID is missing")?
        .parse()
        .context("API_ID must be an integer")?;
    let api_hash = env::var("API_HASH").context("API_HASH is missing")?;

    let http = reqwest::Client::builder()
        .pool_max_idle_per_host(4)
        .tcp_keepalive(Duration::from_secs(30))
        .build()?;

    // Grammers 0.12 builds its client around a SenderPool.
    let session = Arc::new(MemorySession::default());
    let pool = SenderPool::new(Arc::clone(&session), api_id);
    let client = Client::new(pool.handle);
    tokio::spawn(pool.runner.run());

    if !client.is_authorized().await? {
        client.bot_sign_in(&bot_token, &api_hash).await?;
    }

    let mut updates = client
        .stream_updates(pool.updates, UpdatesConfiguration { catch_up: true })
        .await
        .map_err(|error| anyhow!("failed to start Grammers update stream: {error}"))?;

    measure_mtproto(&client).await;

    // Keep the connection warm and refresh the measured MTProto RTT periodically.
    let ping_client = client.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(25)).await;
            measure_mtproto(&ping_client).await;
        }
    });

    println!("stalker is online (Grammers 0.12.0)");

    loop {
        let update = updates.next().await?;
        let client = client.clone();
        let http = http.clone();
        let token = bot_token.clone();
        tokio::spawn(async move {
            if let Err(error) = handle(client, http, token, update).await {
                eprintln!("update handler error: {error:#}");
            }
        });
    }
}
