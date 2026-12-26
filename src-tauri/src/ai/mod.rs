//! Optional AI lookups. Each provider has its own module. To add one, give it a `Provider`, list
//! its models, and add it to the `match` in `define`. Its key needs a name of its own in
//! [`secrets`](crate::secrets).

mod claude;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Claude,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    provider: Provider,
}

const fn claude(id: &'static str, name: &'static str) -> Model {
    Model {
        id,
        name,
        provider: Provider::Claude,
    }
}

/// The first is the default.
pub const MODELS: [Model; 3] = [
    claude("claude-haiku-5-5", "Claude Haiku 5.5"),
    claude("claude-sonnet-5-6", "Claude Sonnet 5.6"),
    claude("claude-opus-5-6", "Claude Opus 5.6"),
];

pub fn model(id: &str) -> Option<Model> {
    MODELS.into_iter().find(|model| model.id == id)
}

/// The structured reply that the AI is asked for.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct Definition {
    pub part_of_speech: String,
    pub meaning: String,
    pub example: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiError {
    NoKey,
    InvalidKey,
    NotAllowed,
    NoCredit,
    Rejected,
    RateLimit,
    Busy,
    NoNetwork,
    Timeout,
    Refused,
    CutOff,
    Unexpected,
}

impl AiError {
    pub fn message(self) -> &'static str {
        match self {
            Self::NoKey => "Add an API key in Settings to use AI lookups.",
            Self::InvalidKey => "The AI service didn't accept your API key. Check it in Settings.",
            Self::NotAllowed => {
                "Your API key isn't allowed to use this AI model. Choose another in Settings."
            }
            Self::NoCredit => {
                "Your AI account needs credit. Check billing with the provider of your key."
            }
            Self::Rejected => {
                "The AI service rejected the request. Your account may be out of credit: \
                 check billing with the provider of your key."
            }
            Self::RateLimit => "You've reached your AI rate limit. Wait a minute and try again.",
            Self::Busy => "The AI service is busy or having a problem. Try again in a moment.",
            Self::NoNetwork => "Can't reach the AI service. Check your internet connection.",
            Self::Timeout => "The AI took too long to answer. Try again.",
            Self::Refused => "The AI declined to define this selection.",
            Self::CutOff => "The AI's answer was cut off. Try again, or select fewer words.",
            Self::Unexpected => "The AI sent an answer that Hover couldn't use. Try again.",
        }
    }

    /// Whether the settings window is where the user can fix it.
    pub fn fixed_in_settings(self) -> bool {
        matches!(self, Self::NoKey | Self::InvalidKey | Self::NotAllowed)
    }
}

/// Looks up `term` with the user's own key.
pub async fn define(key: &str, model: Model, term: &str) -> Result<Definition, AiError> {
    match model.provider {
        Provider::Claude => claude::define(key, model.id, term).await,
    }
}
