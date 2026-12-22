//! Announcements to people who opted in to them. Nothing else is ever emailed.
//! Every message can be unsubscribed from in one click, with no sign-in.

use lettre::message::header::{HeaderName, HeaderValue};
use lettre::message::{Mailbox, Message};
use lettre::{AsyncSmtpTransport, AsyncTransport, Tokio1Executor};

use crate::api::UNSUBSCRIBE;
use crate::state::AppState;

pub struct Announcement {
    pub subject: String,
    /// Plain text.
    pub body: String,
}

/// The message for one recipient, with their own unsubscribe link in the body and the headers.
pub fn compose(
    app: &AppState,
    from: &Mailbox,
    user_id: &str,
    email: &str,
    announcement: &Announcement,
) -> anyhow::Result<Message> {
    let (cfg, operator) = (&app.cfg, &app.cfg.operator);
    let (Some(name), Some(address)) = (&operator.name, &operator.address) else {
        anyhow::bail!(
            "set OPERATOR_NAME and OPERATOR_ADDRESS first: marketing email must say who sent it and from where"
        );
    };
    let token = app.crypto.sign(UNSUBSCRIBE, user_id);
    let body = format!(
        "{}\n\n-- \nYou are receiving this because you chose to get product news from {}.\n\
         Unsubscribe: {}/unsubscribe?token={token}\n{name}, {address}\n",
        announcement.body.trim_end(),
        cfg.brand,
        cfg.public_url
    );
    let header = |name: &str, value: String| {
        Ok::<_, anyhow::Error>(HeaderValue::new(HeaderName::new_from_ascii(name.to_owned())?, value))
    };
    Ok(Message::builder()
        .from(from.clone())
        .to(email.parse()?)
        .subject(announcement.subject.trim())
        .raw_header(header("List-Unsubscribe", format!("<{}/api/unsubscribe?token={token}>", cfg.public_url))?)
        .raw_header(header("List-Unsubscribe-Post", "List-Unsubscribe=One-Click".to_owned())?)
        .body(body)?)
}

/// Sends an announcement to everyone who has opted in. Returns (sent, failed).
pub async fn broadcast(app: &AppState, announcement: &Announcement) -> anyhow::Result<(usize, usize)> {
    let (Some(smtp), Some(from)) = (&app.cfg.smtp_url, &app.cfg.mail_from) else {
        anyhow::bail!("set SMTP_URL and MAIL_FROM to send email");
    };
    anyhow::ensure!(
        !app.cfg.is_local(),
        "set PUBLIC_URL to the site's address first: unsubscribe links are built from it"
    );
    let from: Mailbox = from.parse()?;
    let mailer = AsyncSmtpTransport::<Tokio1Executor>::from_url(smtp)?.build();
    let recipients: Vec<(String, String)> =
        sqlx::query_as("SELECT id, email FROM users WHERE marketing_opt_in = 1").fetch_all(&app.store.db).await?;
    let (mut sent, mut failed) = (0, 0);
    for (user_id, email) in recipients {
        match mailer.send(compose(app, &from, &user_id, &email, announcement)?).await {
            Ok(_) => sent += 1,
            Err(e) => {
                tracing::warn!("could not send to one recipient: {e}");
                failed += 1;
            }
        }
    }
    Ok((sent, failed))
}
