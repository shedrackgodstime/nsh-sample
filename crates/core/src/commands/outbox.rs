pub use sample_storage::OutboxRecord;

/// Durable delivery intent created by a local-first command.
/// This is not a delivery attempt log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryIntent {
    pub operation_id: String,
    pub command: String,
    pub payload: String,
}

impl DeliveryIntent {
    pub fn new(
        operation_id: impl Into<String>,
        command: impl Into<String>,
        payload: impl Into<String>,
    ) -> Self {
        Self {
            operation_id: operation_id.into(),
            command: command.into(),
            payload: payload.into(),
        }
    }

    pub fn into_record(self, created_at_ms: i64) -> OutboxRecord {
        OutboxRecord {
            operation_id: self.operation_id,
            command: self.command,
            payload: self.payload,
            created_at_ms,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutboxError(pub String);

/// Read-side outbox port used by delivery workers / tests.
/// Not used by command success path after local commit.
pub trait Outbox: Send + Sync {
    fn pending(&self) -> Result<Vec<OutboxRecord>, OutboxError>;
}
