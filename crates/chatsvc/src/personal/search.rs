//! Personal Teams Free message search (`POST https://msgsearch.skype.com/v3/query`).
//!
//! Live-captured from `teams.live.com`: authenticates with `X-Skypetoken` via
//! [`PersonalCookieTransport`] (ADR 0031) and returns a JSON array of message hits.

use serde_json::{Value, json};
use session::{Method, Request, Session};

use super::cookie_fetch::PersonalCookieTransport;
use super::hosts::MSGSEARCH_QUERY_URL;
use crate::error::Result as ChatResult;
use crate::messages::{MessageTransport, ensure_success};

/// One message hit returned by `msgsearch.skype.com/v3/query`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonalSearchHit {
    pub conversation_id: String,
    pub message_id: String,
    pub sender_name: String,
    pub content: String,
    pub created_at: String,
}

/// Queries personal Teams Free server-side message history (including unsynced older messages).
pub async fn search_messages(
    session: &Session,
    query: &str,
    limit: usize,
) -> ChatResult<Vec<PersonalSearchHit>> {
    let query = query.trim();
    if query.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    let body = json!({
        "OPTION": {
            "RESULTBASE": 0,
            "RESULTCOUNT": limit.min(50),
        },
        "QUERYSTRING": {
            "and": [
                { "Content": query }
            ]
        }
    });
    let transport = PersonalCookieTransport::new(session);
    let answer = transport
        .send(Request::with_body(
            Method::Post,
            MSGSEARCH_QUERY_URL.to_owned(),
            body,
        ))
        .await?;
    ensure_success(&answer)?;
    Ok(parse_search_hits(&answer.body))
}

fn parse_search_hits(body: &Value) -> Vec<PersonalSearchHit> {
    let Some(items) = body.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let conversation_id = item
                .get("ConversationId")
                .or_else(|| item.get("ThreadId"))
                .and_then(Value::as_str)?
                .trim();
            let message_id = item
                .get("ServerMessageId")
                .or_else(|| item.get("MessageId"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim();
            if conversation_id.is_empty() || message_id.is_empty() {
                return None;
            }
            let sender_name = item
                .get("SenderDisplayName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_owned();
            let content = item
                .get("Content")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let created_at = item
                .get("CreationDate")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            Some(PersonalSearchHit {
                conversation_id: conversation_id.to_owned(),
                message_id: message_id.to_owned(),
                sender_name,
                content,
                created_at,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_msgsearch_hits() {
        let body = json!([
            {
                "ConversationId": "19:example@thread.v2",
                "ServerMessageId": "1700000000000",
                "SenderDisplayName": "Ada Lovelace",
                "Content": "Hello from archive",
                "CreationDate": "2026-12-01T10:00:00.000Z"
            },
            {
                "ConversationId": "",
                "MessageId": ""
            }
        ]);
        let hits = parse_search_hits(&body);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].conversation_id, "19:example@thread.v2");
        assert_eq!(hits[0].sender_name, "Ada Lovelace");
        assert_eq!(hits[0].content, "Hello from archive");
    }
}
