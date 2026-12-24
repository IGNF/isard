//! The console natively, the standard error: what isard says to whoever develops with it, as the browser's console
//! does (`web::console`). A message that cannot be written (the standard error closed) is dropped

use std::io::Write;

/// A warning for whoever develops with isard
pub fn warn(message: &str) {
    let _ = writeln!(std::io::stderr(), "warning: {message}");
}

/// An error for whoever develops with isard
pub fn error(message: &str) {
    let _ = writeln!(std::io::stderr(), "error: {message}");
}
