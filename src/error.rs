//! Errors that never carry task text, tokens or server messages.

use std::fmt;

/// Why a call to Kakao gave no usable answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiError {
    /// The date range is reversed or longer than a year.
    InvalidRange,
    /// Kakao refused the token, also after one refresh.
    LoginRequired,
    /// The stored login is damaged or cannot be read or written.
    StorageFailed,
    /// The user has not granted the task scope.
    ScopeMissing,
    /// The app has no permission for the call.
    PermissionMissing,
    /// The request allowance is used up.
    QuotaExceeded,
    /// Kakao rejected the request with another error code.
    Rejected { code: i64 },
    /// An HTTP status without a clear verdict on the request.
    UnexpectedStatus { status: u16 },
    /// The connection failed or the answer came too late.
    Unreachable,
    /// The answer does not have the documented shape.
    InvalidResponse,
    /// The pages of a listing never come to an end.
    EndlessPaging,
}

impl ApiError {
    /// Tells whether Kakao certainly did not carry out the request. For
    /// every other error a write may have happened.
    pub fn is_definite_rejection(self) -> bool {
        matches!(
            self,
            Self::LoginRequired
                // Tokens are fetched before Kakao accepts a request.
                | Self::StorageFailed
                | Self::ScopeMissing
                | Self::PermissionMissing
                | Self::QuotaExceeded
                | Self::Rejected { .. }
        )
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRange => {
                write!(f, "the date range is reversed or over a year")
            }
            Self::LoginRequired => write!(f, "a new login is needed"),
            Self::StorageFailed => {
                write!(f, "the stored login cannot be used, log in again")
            }
            Self::ScopeMissing => {
                write!(f, "the task scope is not granted, log in again")
            }
            Self::PermissionMissing => {
                write!(f, "the app has no permission for this call")
            }
            Self::QuotaExceeded => {
                write!(f, "the request limit is used up, try later")
            }
            Self::Rejected { code } => {
                write!(f, "Kakao rejected the request with code {code}")
            }
            Self::UnexpectedStatus { status } => {
                write!(f, "Kakao answered with HTTP status {status}")
            }
            Self::Unreachable => write!(f, "no answer from Kakao"),
            Self::InvalidResponse => {
                write!(f, "the answer from Kakao has an unknown shape")
            }
            Self::EndlessPaging => {
                write!(f, "the task list from Kakao does not end")
            }
        }
    }
}

impl std::error::Error for ApiError {}
