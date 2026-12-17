//! The auto-reply (#178) for Swift: core's `vacation`.

use super::error::guarded;
use neverlight_mail_core::vacation::{
    self, AutoReply, VacationError, VacationForm, VacationResponse,
};

use super::declarations::{FfiAutoReply, FfiVacationForm};
use super::ffi::FfiError;
use super::types::FfiJmapSession;

/// An account's auto-reply; `None` where its server doesn't offer one.
pub struct FfiVacation {
    found: Option<VacationResponse>,
}

impl FfiVacation {
    pub(super) fn new(found: Option<VacationResponse>) -> Self {
        Self { found }
    }

    pub fn vacation_form(&self) -> Option<FfiVacationForm> {
        let form = VacationForm::new(self.found.as_ref()?);
        Some(FfiVacationForm {
            reply: match form.reply {
                AutoReply::On => FfiAutoReply::On,
                AutoReply::Off => FfiAutoReply::Off,
            },
            from: form.from,
            back: form.back,
            subject: form.subject,
            text: form.text,
        })
    }

    pub fn vacation_summary(&self) -> Option<String> {
        self.found.as_ref()?.summary()
    }

    pub fn vacation_edited(&self, form: FfiVacationForm) -> Result<FfiVacation, FfiError> {
        let Some(was) = self.found.as_ref() else {
            return Err(VacationError::NotOffered.to_string().into());
        };
        let form = VacationForm {
            reply: match form.reply {
                FfiAutoReply::On => AutoReply::On,
                FfiAutoReply::Off => AutoReply::Off,
            },
            from: form.from,
            back: form.back,
            subject: form.subject,
            text: form.text,
        };
        let edited = form.response(was).map_err(|e| e.to_string())?;
        Ok(FfiVacation {
            found: Some(edited),
        })
    }
}

impl FfiJmapSession {
    pub async fn vacation(&self) -> Result<FfiVacation, FfiError> {
        guarded(async move {
            Ok(FfiVacation {
                found: vacation::get(&self.client).await?,
            })
        })
        .await
    }

    pub async fn save_vacation(&self, vacation: FfiVacation) -> Result<FfiVacation, FfiError> {
        guarded(async move {
            let Some(response) = vacation.found.as_ref() else {
                return Err(VacationError::NotOffered.to_string().into());
            };
            vacation::set(&self.client, response)
                .await
                .map_err(|e| match e {
                    VacationError::Server(e) => FfiError::from(e),
                    refused => FfiError::from(refused.to_string()),
                })?;
            Ok(vacation)
        })
        .await
    }
}

#[cfg(test)]
#[path = "vacation_tests.rs"]
mod tests;
