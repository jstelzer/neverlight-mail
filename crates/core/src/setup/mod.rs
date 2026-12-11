//! UI-agnostic setup state machine.
//!
//! Both TUI and GUI frontends render this model and map their input events
//! to [`SetupInput`]. Validation, field navigation, and config persistence
//! live here so bugs are fixed once.
//!
//! JMAP-only: no IMAP/SMTP fields.
//!
//! `form` holds the fields and the input/output events, `request` what
//! prompted setup, `model` the state machine, `submit` saving an account and
//! `validate` checking the fields. `credentials` decides what a failed
//! connect asks of the user.

mod credentials;
mod form;
mod model;
mod request;
mod submit;
mod validate;

pub use credentials::needs_input_after_connect_error;
pub use form::{FieldId, SetupFields, SetupInput, SetupOutcome, SetupTransition};
pub use model::SetupModel;
pub use request::SetupRequest;
pub use submit::store_token;
pub use validate::parse_email_list;
