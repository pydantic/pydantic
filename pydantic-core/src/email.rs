use idna::domain_to_unicode;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use unicode_normalization::UnicodeNormalization;

use imf_parser::{Config, parse};

/// Parse and validate a single email address, optionally prefixed by a display
/// name (e.g. `John Doe <john@example.com>`), returning `(name, email)`.
///
/// `name` is the display name when one is present, otherwise the (normalized)
/// local part of the address. `email` is the normalized `local-part@domain`.
///
/// Validation uses modern RFC 5322 syntax only (no obsolete or discouraged
/// forms), but allows internationalized (UTF-8) local parts and display names
/// per RFC 6532.
///
/// The returned address is normalized to a canonical form:
///  - the local part is Unicode NFC-normalized (a no-op for plain ASCII);
///  - the domain is IDNA-decoded to its Unicode (U-label) form, which also
///    lowercases it (so `xn--` A-labels become Unicode and `EXAMPLE.com`
///    becomes `example.com`).
#[pyfunction]
pub fn validate_email(input: &str) -> PyResult<(String, String)> {
    let mut config = Config::strict();
    config.allow_utf8 = true;

    let mailbox = parse(input, &config).map_err(|e| PyValueError::new_err(e.message))?;
    let address = mailbox.address;

    let local_part: String = address.local_part.nfc().collect();
    let (decoded, idna_result) = domain_to_unicode(&address.domain);
    // On IDNA failure keep the parsed domain (just lowercased) rather than the
    // best-effort decode, so normalization never turns a parsed address into a
    // garbled one.
    let domain = if idna_result.is_ok() {
        decoded
    } else {
        address.domain.to_ascii_lowercase()
    };

    let email = format!("{local_part}@{domain}");
    let name = mailbox.display_name.unwrap_or(local_part);
    Ok((name, email))
}
