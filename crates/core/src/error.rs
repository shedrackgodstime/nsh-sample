//! Honest errors: an operation error is returned to its caller and is
//! never disguised as a query-state success (or vice versa).

use sample_storage::StoreError;
use std::fmt;

#[derive(Debug)]
pub enum RepoError {
    Store(StoreError),
}

impl fmt::Display for RepoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RepoError::Store(e) => write!(f, "store operation failed: {e}"),
        }
    }
}

impl std::error::Error for RepoError {}

impl From<StoreError> for RepoError {
    fn from(e: StoreError) -> Self {
        RepoError::Store(e)
    }
}

pub type RepoResult<T> = Result<T, RepoError>;

#[derive(Debug)]
pub enum AppError {
    LessonNotFound(String),
    /// A background commit failed after a successful fetch. The
    /// query snapshot carries the same message; data is retained.
    CommitFailed(String),
    /// A one-off internal read (`execute`) failed.
    QueryFailed(String),
    /// The operation requires a signed-in session (writes gate
    /// exactly like reads: signed-out means authoritatively no
    /// user data to mutate, whatever an earlier session left).
    NotSignedIn,
    /// Input failed a core validation rule. Message is the rule,
    /// stated by core — presentation shows it verbatim.
    Validation(String),
    Repo(RepoError),
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppError::LessonNotFound(id) => {
                write!(f, "lesson '{id}' is not in the local store")
            }
            AppError::NotSignedIn => write!(f, "sign in to continue"),
            AppError::CommitFailed(msg)
            | AppError::QueryFailed(msg)
            | AppError::Validation(msg) => write!(f, "{msg}"),
            AppError::Repo(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for AppError {}

impl From<RepoError> for AppError {
    fn from(e: RepoError) -> Self {
        AppError::Repo(e)
    }
}

pub type AppResult<T> = Result<T, AppError>;
