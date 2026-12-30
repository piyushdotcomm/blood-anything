//! Source-language plugins. Each module reads one language's signatures and
//! runs its recorder; all of them feed the shared type model in `unit::types`.

pub mod c;
pub mod csharp;
pub mod go;
pub mod java;
pub mod kotlin;
pub mod php;
pub mod powershell;
pub mod python;
pub mod ruby;
pub mod rust;
pub mod swift;
pub mod ts;
