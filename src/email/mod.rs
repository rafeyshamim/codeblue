//! Writing and sending emails.

pub mod message;
pub mod outbox;
pub mod smtp;

/// An email, before it knows its sender and receiver.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub subject: String,
    pub text: String,
    pub html: String,
}
