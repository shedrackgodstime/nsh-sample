//! Blob store port (design §4): the `session_blob` domain,
//! distinct from the plan store, keyed by (session, digest) so
//! re-delivery after crash is idempotent (I4.2′). Same
//! snapshot-transaction discipline as §3; executors never receive
//! raw `BlobTx` handles (§7.4).

use super::plan_store::PlanError;

pub trait BlobTx {
    fn get_chunk(&self, session_id: &str, digest: &str) -> Option<Vec<u8>>;
    fn put_chunk(&mut self, session_id: &str, digest: &str, bytes: &[u8]) -> Result<(), ()>;
    fn delete_chunk(&mut self, session_id: &str, digest: &str) -> Result<(), ()>;
    /// (session_id, digest) pairs; orphan-scan input (§4).
    fn chunk_keys(&self) -> Vec<(String, String)>;
}

pub trait BlobStore {
    type Tx: BlobTx;
    fn transact<T, F>(&self, f: F) -> Result<T, PlanError>
    where
        F: FnOnce(&mut Self::Tx) -> Result<T, PlanError>;
}

/// Object-safe blob store surface (domain-object erasure, §1):
/// `BlobStore::transact` is generic and therefore not itself
/// object-safe, so production wiring carries the blob store as
/// `Arc<dyn BlobStoreDyn>`; any `BlobStore` adapter (in-memory,
/// SQLite, host) implements it via the blanket impl below.
pub trait BlobStoreDyn: Send + Sync {
    fn transact_dyn(
        &self,
        f: &dyn Fn(&mut dyn BlobTx) -> Result<(), PlanError>,
    ) -> Result<(), PlanError>;
}

struct BlobTxAdapter<'a, T: BlobTx>(&'a mut T);

impl<T: BlobTx> BlobTx for BlobTxAdapter<'_, T> {
    fn get_chunk(&self, session_id: &str, digest: &str) -> Option<Vec<u8>> {
        self.0.get_chunk(session_id, digest)
    }
    fn put_chunk(&mut self, session_id: &str, digest: &str, bytes: &[u8]) -> Result<(), ()> {
        self.0.put_chunk(session_id, digest, bytes)
    }
    fn delete_chunk(&mut self, session_id: &str, digest: &str) -> Result<(), ()> {
        self.0.delete_chunk(session_id, digest)
    }
    fn chunk_keys(&self) -> Vec<(String, String)> {
        self.0.chunk_keys()
    }
}

impl<B: BlobStore + Send + Sync> BlobStoreDyn for B {
    fn transact_dyn(
        &self,
        f: &dyn Fn(&mut dyn BlobTx) -> Result<(), PlanError>,
    ) -> Result<(), PlanError> {
        self.transact(|tx| {
            let mut adapter = BlobTxAdapter(tx);
            f(&mut adapter)
        })
    }
}
