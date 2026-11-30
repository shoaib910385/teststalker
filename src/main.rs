use anyhow::Result;
use grammers_client::{button, reply_markup, Client, Config, InputMessage, Update};
use grammers_session::Session;
use grammers_tl_types as tl;
use std::{
    env,
    sync::{
        atomic::{AtomicU64, Ordering},
        OnceLock,
    },
    time::{Duration, Instant},
};

static START: OnceLock<Instant> = OnceLock::new();
// Latest round-trip time to Telegram, measured with a raw Ping RPC.
static PING: AtomicU64 = AtomicU64::new(0);

const IMG: &str = "assets/IMG_20261104_014431_321.jpg";

#[derive(Clone, Copy)]
enum Lang {
    En,
    Ru,
}

fn uptime() -> String {
    let s = START.get().unwrap().elapsed().as_secs();
    format!("{}d {}h {}m {}s", s / 86400, s % 86400 / 3600, s % 3600 / 60, s % 60)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn emo(id: i64, ch: &str) -> String {
    format!("<tg-emoji emoji-id=\"{id}\">{ch}</tg-emoji>")
}

async fn measure(c: &Client) {
    let t = Instant::now();
    if c.invoke(&tl::functions::Ping { ping_id: 0 }).await.is_ok() {
        PING.store(t.elapsed().as_millis() as u64, Ordering::Relaxed);
    }
}

// ---------- /start and /rstart caption ----------

fn welcome_text(lang: Lang) -> String {
    let title_emoji = emo(5222108309795908493, "✨");
    let bolt = emo(5219943216781995020, "⚡️");
    let heart = emo(5321376647662828540, "❤️");
    let star = emo(5321485469249198987, "⭐️");
    match lang {
        Lang::En => format!(
            "{title_emoji} <b>Welcome!</b>\n\
             <blockquote>{bolt} <b>Buy Stars, Premium, and Telegram balance with just a few clicks!</b> {heart}\n\n\
             {star} <b>11,630,500 Stars have been purchased through our service (~$197,340).</b></blockquote>"
        ),
        Lang::Ru => format!(
            "{title_emoji} <b>Добро пожаловать!</b>\n\
             <blockquote>{bolt} <b>Покупайте Stars, Premium и баланс Telegram всего в несколько кликов!</b> {heart}\n\n\
             {star} <b>Через наш сервис куплено 11 630 500 Stars (~$197 340).</b></blockquote>"
        ),
    }
}

// ---------- buttons ----------

// Inline button with optional style (success = green) and custom emoji icon.
// Built as a raw TL object so style/icon can be set.
fn btn(text: &str, data: &str, icon: i64, success: bool) -> tl::enums::KeyboardButton {
    tl::enums::KeyboardButton::Callback(tl::types::KeyboardButtonCallback {
        requires_password: false,
        style: if success {
            Some(tl::enums::KeyboardButtonStyle::Style(tl::types::KeyboardButtonStyle {
                bg_primary: false,
                bg_danger: false,
                bg_success: true,
                icon: Some(icon),
            }))
        } else {
            Some(tl::enums::KeyboardButtonStyle::Style(tl::types::KeyboardButtonStyle {
                bg_primary: false,
                bg_danger: false,
                bg_success: false,
                icon: Some(icon),
            }))
        },
        text: text.to_string(),
        data: data.as_bytes().to_vec(),
    })
}

fn welcome_kb(lang: Lang) -> reply_markup::Inline {
    let (buy, prem, ton, nfts, hist, funds, supp) = match lang {
        Lang::En => ("Buy Stars", "Premium", "Ton", "NFTs", "History", "Funds", "Support"),
        Lang::Ru => ("Купить Stars", "Premium", "Ton", "NFTs", "История", "Средства", "Поддержка"),
    };
    reply_markup::inline(vec![
        vec![btn(buy, "buy", 5321485469249198987, true)],
        vec![btn(prem, "premium", 5983399041197675256, false)],
        vec![
            btn(ton, "ton", 5359839518612564329, false),
            btn(nfts, "nfts", 6030561664758191905, false),
        ],
        vec![btn(hist, "history", 6021708083598727674, false)],
        vec![
            btn(funds, "funds", 5258204546391351475, false),
            btn(supp, "support", 5260535596941582167, false),
        ],
    ])
}

// ---------- handler ----------

async fn send_welcome(m: &grammers_client::types::Message, lang: Lang) -> Result<()> {
    let input = InputMessage::html(welcome_text(lang))
        .photo(m.client().upload_file(IMG).await?)
        .reply_markup(&welcome_kb(lang));
    m.respond(input).await?;
    Ok(())
}

async fn handle(c: Client, update: Update) -> Result<()> {
    match update {
        Update::NewMessage(m) if !m.outgoing() => {
            let text = m.text();
            if text.starts_with("/start") {
                send_welcome(&m, Lang::En).await?;
            } else if text.starts_with("/rstart") {
                send_welcome(&m, Lang::Ru).await?;
            } else if text.starts_with("/ping") {
                // One send, using the cached RTT: no extra round trip before replying.
                let ms = PING.load(Ordering::Relaxed);
                m.respond(InputMessage::html(format!(
                    "🏓 <b>Pong!</b>\n⚡ Latency: <code>{} ms</code>\n⏱ Uptime: <code>{}</code>",
                    ms,
                    uptime()
                )))
                .await?;
            }
        }
        Update::CallbackQuery(q) => {
            let data = q.data().to_vec();
            q.answer().send().await?;
            let _ = c; // client kept for future handlers
            let _ = data;
        }
        _ => {}
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    START.set(Instant::now()).ok();

    let client = Client::connect(Config {
        session: Session::new(),
        api_id: env::var("API_ID")?.parse()?,
        api_hash: env::var("API_HASH")?,
        params: Default::default(),
    })
    .await?;

    if !client.is_authorized().await? {
        client.bot_sign_in(&env::var("BOT_TOKEN")?).await?;
    }

    measure(&client).await;

    // Refresh the RTT every 2s so /ping answers instantly from the cache.
    let pc = client.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            measure(&pc).await;
        }
    });

    println!("stalker is online");

    loop {
        let update = client.next_update().await?;
        let c = client.clone();
        tokio::spawn(async move {
            if let Err(e) = handle(c, update).await {
                eprintln!("error: {e}");
            }
        });
    }
}
