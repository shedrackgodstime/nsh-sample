//! The one generic bridge from core wire values to JS.
//!
//! There is no per-section DTO and no per-field converter here: a
//! `Wire<T, K>` serialises `T` with `serde_json` and hands the resulting
//! JSON to NSH. Field names exist only in the core type. `K` supplies the
//! generated TypeScript name; `generated::TS_DECLS` supplies its
//! declaration from the same schema.

use nsh_core::element::{JsHost, JsIn, JsOwned, JsValue, PropError, TsTypes};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::marker::PhantomData;

/// The generated TypeScript name of a section snapshot.
pub trait WireKind: 'static {
    const NAME: &'static str;
}

/// A core value on the wire, tagged with its generated TS declaration.
pub struct Wire<T, K>(T, PhantomData<K>);

impl<T: Clone, K> Clone for Wire<T, K> {
    fn clone(&self) -> Self {
        Wire(self.0.clone(), PhantomData)
    }
}

impl<T: PartialEq, K> PartialEq for Wire<T, K> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<T, K> Wire<T, K> {
    pub fn new(value: T) -> Self {
        Wire(value, PhantomData)
    }
}

impl<T, K: WireKind> JsValue for Wire<T, K>
where
    T: Serialize + DeserializeOwned,
{
    fn ts_type(types: &mut TsTypes) -> String {
        declare(types);
        K::NAME.to_string()
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        let json = value.to_json()?;
        let data = serde_json::from_value(json).map_err(|error| PropError(error.to_string()))?;
        Ok(Wire::new(data))
    }

    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        let json =
            serde_json::to_value(&self.0).map_err(|error| PropError(error.to_string()))?;
        Ok(JsOwned::new(host, host.json(&json)?))
    }
}

/// Declare every generated wire type exactly once in this module's
/// `.nsh/types` output. Called from `ts_type`; the declarations are
/// top-level exports, so `WireKind::NAME` always resolves.
pub fn declare(types: &mut TsTypes) {
    for (name, declaration) in crate::generated::TS_DECLS {
        types.declare(name, |_| (*declaration).to_string());
    }
}
