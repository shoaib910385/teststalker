use serde_json::{json, Value};

fn custom_emoji(id: &str, fallback: &str) -> String {
    format!("<tg-emoji emoji-id=\"{id}\">{fallback}</tg-emoji>")
}

pub fn start_caption(russian: bool) -> String {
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

pub fn start_keyboard() -> Value {
    // Telegram supports one style per button. Buy Stars uses the success style;
    // the remaining buttons intentionally omit style.
    json!({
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
}

/// Maps a callback_data value to the label shown in the TON rate popup.
pub fn button_label(data: &str) -> Option<&'static str> {
    match data {
        "buy_stars" => Some("Buy Stars"),
        "premium" => Some("Premium"),
        "ton" => Some("Ton"),
        "nfts" => Some("NFTs"),
        "history" => Some("History"),
        "funds" => Some("Funds"),
        "support" => Some("Support"),
        _ => None,
    }
}
