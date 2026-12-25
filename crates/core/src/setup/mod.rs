//! UI-agnostic setup state machine.
//!
//! Both TUI and GUI frontends render this model and map their input events
//! to [`SetupInput`]. Validation, field navigation, and config persistence
//! live here so bugs are fixed once.
//!
//! JMAP-only: no IMAP/SMTP fields.
//!
//! A new account takes two steps: sign in (`verify`: connect, ask the
//! server who it is and what it sends as, refuse a duplicate), then confirm
//! the label and From addresses it suggested and save (`save`). The model
//! returns `SetupTransition::Verify` for the app to run `verify`, and takes
//! its answer back as `SetupInput::Verified`.
//!
//! `form` holds the fields and the input/output events, `request` what
//! prompted setup, `model` the state machine, `submit` the Submit action and
//! the other requests' saves, `validate` checking the fields. `credentials`
//! decides what a failed connect asks of the user. `transfer` signs in a
//! host with no browser from a desktop (#151).

mod credentials;
mod form;
mod model;
mod request;
mod save;
mod submit;
mod transfer;
mod validate;
mod verify;

pub use credentials::needs_input_after_connect_error;
pub use form::{FieldId, SetupFields, SetupInput, SetupOutcome, SetupTransition, SignsIn};
pub use model::{SetupModel, SetupStep};
pub use request::SetupRequest;
pub use save::{AccountChoices, save_new_account, save_reauth};
pub use submit::store_token;
pub use transfer::{GrantReceiver, Received, TransferError, key_fingerprint, seal_grant};
pub use validate::parse_email_list;
pub use verify::{
    Credential, OAuthGrant, SignIn, Verified, VerifiedReauth, VerifyError, verify, verify_reauth,
};
