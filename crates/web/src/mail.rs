use std::time::Duration;

use store::log;

/// Replies to what we send reach us.
const FROM: &str = "Fetih Online <gm@fetihoyun.com>";

/// Sends a mail without keeping the visitor waiting. Without a `key` it is only printed.
pub fn send(key: &str, to: &str, subject: &str, text: String) {
    if key.is_empty() {
        eprintln!("mail to {to}: {subject}\n{text}");
        return;
    }
    let mail = ureq::json!({ "from": FROM, "to": [to], "subject": subject, "text": text });
    let key = format!("Bearer {key}");
    std::thread::spawn(move || {
        let sent = ureq::post("https://api.resend.com/emails")
            .timeout(Duration::from_secs(20))
            .set("Authorization", &key)
            .send_json(mail);
        match sent {
            Ok(_) => {}
            Err(ureq::Error::Status(status, reply)) => {
                let why = reply.into_string().unwrap_or_default();
                // It may name an address, which the log never does.
                let ends = |c: char| c.is_whitespace() || "\"'<>()[]{},;:".contains(c);
                let parts = why
                    .split_inclusive(ends)
                    .map(|part| match part.contains('@') {
                        true => "(address) ",
                        false => part,
                    });
                let why: String = parts.collect();
                log::error("mail_failed", why).with("status", status).send();
            }
            Err(e) => log::error("mail_failed", e).send(),
        }
    });
}
