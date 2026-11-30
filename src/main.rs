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
static PING: AtomicU64 = AtomicU64::new(0);

fn uptime() -> String {
    let s = START.get().unwrap().elapsed().as_secs();
    format!("{}d {}h {}m {}s", s / 86400, s % 86400 / 3600, s % 3600 / 60, s % 60)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

async fn measure(c: &Client) {
    let t = Instant::now();
    if c.invoke(&tl::functions::Ping { ping_id: 0 }).await.is_ok() {
        PING.store(t.elapsed().as_millis() as u64, Ordering::Relaxed);
    }
}

fn home_text(id: i64, name: &str) -> String {
    format!(
        "Hey <a href=\"tg://user?id={}\">{}</a>\nHow are you?\n\n\
         This bot is made by <b>Stalker</b>\n\
         ⚡ Reply speed: <code>{} ms</code>\n\
         ⏱ Uptime: <code>{}</code>",
        id,
        esc(name),
        PING.load(Ordering::Relaxed),
        uptime()
    )
}

fn home_kb() -> reply_markup::Inline {
    reply_markup::inline(vec![vec![button::inline("Menu", "menu")]])
}

fn menu_kb() -> reply_markup::Inline {
    reply_markup::inline(vec![
        vec![
            button::inline("Button 1", "b1"),
            button::inline("Button 2", "b2"),
        ],
        vec![button::inline("⬅️ Back", "home")],
    ])
}

async fn handle(_c: Client, update: Update) -> Result<()> {
    match update {
        Update::NewMessage(m) if !m.outgoing() => {
            let text = m.text();
            if text.starts_with("/start") {
                if let Some(u) = m.sender() {
                    m.respond(
                        InputMessage::html(home_text(u.id(), u.name())).reply_markup(&home_kb()),
                    )
                    .await?;
                }
            } else if text.starts_with("/ping") {
                let t = Instant::now();
                let sent = m.respond(InputMessage::html("🏓 <b>Pong!</b>")).await?;
                let ms = t.elapsed().as_millis();
                sent.edit(InputMessage::html(format!(
                    "🏓 <b>Pong!</b>\n⚡ Latency: <code>{} ms</code>\n⏱ Uptime: <code>{}</code>",
                    ms,
                    uptime()
                )))
                .await?;
            }
        }
        Update::CallbackQuery(q) => {
            let data = q.data().to_vec();
            q.answer().send().await?; // answer first = instant button feedback
            let msg = q.load_message().await?;
            let u = q.sender();
            let (text, kb) = match data.as_slice() {
                b"menu" => ("Choose a button".to_string(), menu_kb()),
                b"b1" => ("You pressed Button 1".to_string(), menu_kb()),
                b"b2" => ("You pressed Button 2".to_string(), menu_kb()),
                _ => (home_text(u.id(), u.name()), home_kb()),
            };
            msg.edit(InputMessage::html(text).reply_markup(&kb)).await?;
        }
        _ => {}
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    START.set(Instant::now()).ok();

    let client = Client::connect(Config {
        session: Session::new(), // in-memory, Heroku disk is ephemeral
        api_id: env::var("API_ID")?.parse()?,
        api_hash: env::var("API_HASH")?,
        params: Default::default(),
    })
    .await?;

    if !client.is_authorized().await? {
        client.bot_sign_in(&env::var("BOT_TOKEN")?).await?;
    }

    measure(&client).await;

    // background ping: keeps the socket warm and the cached value fresh
    let pc = client.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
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
