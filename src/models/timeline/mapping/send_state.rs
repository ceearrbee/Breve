use gettextrs::gettext;

use super::super::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, glib::Enum)]
#[enum_type(name = "BreveSendStatus")]
pub enum SendStatus {
    #[default]
    None,
    Sending,
    FailedRecoverable,
    FailedPermanent,
}

pub(crate) fn classify_send_state(state: Option<&EventSendState>) -> SendStatus {
    match state {
        None | Some(EventSendState::Sent { .. }) => SendStatus::None,
        Some(EventSendState::NotSentYet { .. }) => SendStatus::Sending,
        Some(EventSendState::SendingFailed { is_recoverable, .. }) => {
            if *is_recoverable {
                SendStatus::FailedRecoverable
            } else {
                SendStatus::FailedPermanent
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, glib::Enum)]
#[enum_type(name = "BreveAuxSend")]
pub enum AuxSend {
    #[default]
    None,
    EditFailed,
    RedactionFailed,
}

pub(crate) fn classify_aux_send(
    edit: Option<&EventSendState>,
    redaction: Option<&EventSendState>,
) -> AuxSend {
    let failed = |state: Option<&EventSendState>| {
        matches!(state, Some(EventSendState::SendingFailed { .. }))
    };
    if failed(redaction) {
        AuxSend::RedactionFailed
    } else if failed(edit) {
        AuxSend::EditFailed
    } else {
        AuxSend::None
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, glib::Enum)]
#[enum_type(name = "BreveSendFailure")]
pub enum SendFailure {
    #[default]
    None,
    Offline,
    Unverified,
    File,
    TooLarge,
    Refused,
    Busy,
    SignedOut,
    NotAllowed,
    Locked,
    Suspended,
    ServerFull,
}

fn refusal(reason: Option<crate::domain::error_text::Reason>) -> Option<SendFailure> {
    use crate::domain::error_text::Reason;
    Some(match reason? {
        Reason::Forbidden => SendFailure::NotAllowed,
        Reason::Locked => SendFailure::Locked,
        Reason::Suspended => SendFailure::Suspended,
        Reason::ServerFull => SendFailure::ServerFull,
        _ => return None,
    })
}

pub(crate) fn classify_send_failure(state: Option<&EventSendState>) -> SendFailure {
    use matrix_sdk::QueueWedgeError as Wedge;
    let Some(EventSendState::SendingFailed {
        error,
        is_recoverable,
    }) = state
    else {
        return SendFailure::None;
    };
    let other = if *is_recoverable {
        SendFailure::Offline
    } else {
        SendFailure::Refused
    };
    match &**error {
        matrix_sdk::Error::SendQueueWedgeError(wedge) => match &**wedge {
            Wedge::InsecureDevices { .. }
            | Wedge::IdentityViolations { .. }
            | Wedge::CrossVerificationRequired => SendFailure::Unverified,
            Wedge::MissingMediaContent | Wedge::InvalidMimeType { .. } => SendFailure::File,
            Wedge::GenericApiError { msg } if !*is_recoverable => {
                refusal(crate::domain::error_text::reason_in(msg)).unwrap_or(other)
            }
            Wedge::GenericApiError { .. } => other,
            Wedge::ExpiredAccessToken => SendFailure::SignedOut,
        },
        matrix_sdk::Error::Http(http) => match http.client_api_error_kind() {
            Some(matrix_sdk::ruma::api::error::ErrorKind::TooLarge) => SendFailure::TooLarge,
            Some(_) if *is_recoverable => SendFailure::Busy,
            Some(_) => refusal(crate::domain::error_text::of_error(&**error))
                .unwrap_or(SendFailure::Refused),
            None => SendFailure::Offline,
        },
        _ => other,
    }
}

pub(crate) fn send_said(state: Option<&EventSendState>) -> String {
    let Some(EventSendState::SendingFailed { error, .. }) = state else {
        return String::new();
    };
    let said = match &**error {
        matrix_sdk::Error::SendQueueWedgeError(wedge) => match &**wedge {
            matrix_sdk::QueueWedgeError::GenericApiError { msg } => {
                crate::domain::error_text::server_words(msg)
            }
            _ => None,
        },
        other => crate::domain::error_text::server_words(&crate::support::net::describe_sdk(other)),
    };
    said.unwrap_or_default()
}

pub(crate) fn send_failure_line(
    affordance: &SendAffordance,
    failure: SendFailure,
    said: &str,
) -> Option<String> {
    if !affordance.show_error() {
        return None;
    }
    let reason = match failure {
        SendFailure::Offline => gettext("Not sent. Make sure you're online."),
        SendFailure::Unverified => {
            gettext("Not sent. Someone in this room has a device or identity that isn't verified.")
        }
        SendFailure::File => gettext("Not sent. Couldn't read this file."),
        SendFailure::TooLarge => gettext("Not sent. The file is too large for your homeserver."),
        SendFailure::Refused => gettext("Not sent. The homeserver refused it."),
        SendFailure::Busy => gettext("Not sent. The homeserver is busy. Try again."),
        SendFailure::SignedOut => gettext("Not sent yet. Will send once you sign in again."),
        SendFailure::NotAllowed => {
            gettext("Not sent. You don't have permission to send messages here.")
        }
        SendFailure::Locked => {
            gettext("Not sent. Your homeserver administrator locked your account.")
        }
        SendFailure::Suspended => {
            gettext("Not sent. Your homeserver administrator suspended your account.")
        }
        SendFailure::ServerFull => {
            gettext("Not sent. Your homeserver has reached a resource limit.")
        }
        SendFailure::None => affordance.tooltip.clone(),
    };
    let refused = matches!(failure, SendFailure::NotAllowed | SendFailure::Refused);
    Some(if refused && !said.is_empty() {
        format!("{reason} {said}")
    } else {
        reason
    })
}

/// A normal send shows no indicator, as it would change the row height and make the timeline
/// jump.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SendIndicator {
    Hidden,
    Error { can_retry: bool, can_discard: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SendAffordance {
    pub indicator: SendIndicator,
    pub tooltip: String,
}

impl SendAffordance {
    pub(crate) fn show_error(&self) -> bool {
        matches!(self.indicator, SendIndicator::Error { .. })
    }

    pub(crate) fn show_retry(&self) -> bool {
        matches!(
            self.indicator,
            SendIndicator::Error {
                can_retry: true,
                ..
            }
        )
    }

    pub(crate) fn show_discard(&self) -> bool {
        matches!(
            self.indicator,
            SendIndicator::Error {
                can_discard: true,
                ..
            }
        )
    }
}

/// A failed dependent request can leave the echo in flight forever: `matrix-sdk-sqlite` writes a
/// media rename as a bare `UPDATE` that can collide.
pub(crate) const STALL_AFTER_MS: u64 = 30_000;

pub(crate) fn stall_persists(was: SendStatus, now: SendStatus) -> bool {
    was == SendStatus::Sending && now == SendStatus::Sending
}

pub(crate) fn send_has_stalled(status: SendStatus, in_flight_ms: u64) -> bool {
    status == SendStatus::Sending && in_flight_ms >= STALL_AFTER_MS
}

pub(crate) fn send_status_affordance(
    status: SendStatus,
    stalled: bool,
    aux: AuxSend,
) -> SendAffordance {
    if stalled && status == SendStatus::Sending {
        return SendAffordance {
            indicator: SendIndicator::Error {
                can_retry: true,
                can_discard: true,
            },
            tooltip: gettext("Not sent yet. Retry or discard"),
        };
    }
    let (indicator, tooltip) = match status {
        SendStatus::FailedRecoverable => (
            SendIndicator::Error {
                can_retry: true,
                can_discard: true,
            },
            gettext("Not sent. Retry or discard"),
        ),
        SendStatus::FailedPermanent => (
            SendIndicator::Error {
                can_retry: false,
                can_discard: true,
            },
            gettext("Not sent. Discard message"),
        ),
        // A failed edit or redaction blocks the room's queue until it is retried or discarded.
        SendStatus::None | SendStatus::Sending => match aux {
            AuxSend::None => (SendIndicator::Hidden, String::new()),
            AuxSend::EditFailed => (
                SendIndicator::Error {
                    can_retry: true,
                    can_discard: true,
                },
                gettext("Edit wasn't sent. Retry or discard"),
            ),
            AuxSend::RedactionFailed => (
                SendIndicator::Error {
                    can_retry: true,
                    can_discard: true,
                },
                gettext("Deletion wasn't sent. Retry or discard"),
            ),
        },
    };
    SendAffordance { indicator, tooltip }
}
