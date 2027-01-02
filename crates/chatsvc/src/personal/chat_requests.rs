//! Accepting the chat of somebody new on a personal account (#934).
//!
//! From the worker bundle of Teams web on `teams.live.com/v2/` (2027-01-02, `inner~2`
//! `accept-block-chat-worker-resolver`): it does not use `acceptlist` there. The person of a 1:1
//! chat joins the `TflContacts` group; a group or meeting chat is accepted on its own member.

use serde_json::json;
use session::{Method, Request, Session};

use super::cookie_fetch::PersonalCookieTransport;
use super::hosts::thread_member_url;
use super::presence::mri_for_user_id;
use super::protocol::{PersonalOperation, PersonalProtocol};
use crate::error::Result;
use crate::messages::{MessageTransport, ensure_success};

const ADD_CONTACT_URL: &str = "https://teams.live.com/api/mt/beta/contacts/buddylist/TflContacts/managebuddies?migrationRequested=true&federatedContactsSupported=true&ggEnabled=true&skipBuddylistFetch=true";

pub async fn accept_person(session: &Session, user_id: &str, display_name: &str) -> Result<()> {
    send(session, accept_person_request(user_id, display_name)).await
}

pub async fn accept_group(session: &Session, chat_id: &str, own_user_id: &str) -> Result<()> {
    send(session, accept_group_request(chat_id, own_user_id)).await
}

async fn send(session: &Session, request: Request) -> Result<()> {
    PersonalProtocol::new().ensure_researched(PersonalOperation::AcceptChat)?;
    ensure_success(&PersonalCookieTransport::new(session).send(request).await?)
}

pub fn accept_person_request(user_id: &str, display_name: &str) -> Request {
    Request::with_body(
        Method::Post,
        ADD_CONTACT_URL.to_owned(),
        json!({ "add": [{ "mri": mri_for_user_id(user_id), "displayName": display_name }] }),
    )
}

pub fn accept_group_request(chat_id: &str, own_user_id: &str) -> Request {
    Request::with_body(
        Method::Put,
        thread_member_url(chat_id, &mri_for_user_id(own_user_id)),
        json!({ "relationshipState": "Accepted" }),
    )
}
