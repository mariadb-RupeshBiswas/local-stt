//! The focused text box through Windows UI Automation, which needs no permission.
//! Read only: nothing is typed, and a password box is never read.

use super::watch::{Look, TextBox};
use windows::core::Interface;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomation2, IUIAutomationElement, IUIAutomationTextPattern,
    IUIAutomationValuePattern, UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_TextPatternId,
    UIA_ValuePatternId,
};

// A longer box is a document; copying it every half second would cost the app it belongs to.
const MAX_CHARS: i32 = 20_000;
// A slow app gets this long to answer, then the look fails and the watch stops.
const CONNECTION_TIMEOUT_MS: u32 = 500;
const TRANSACTION_TIMEOUT_MS: u32 = 1_000;

/// The text box that had keyboard focus when the paste went in.
pub struct Focused {
    auto: IUIAutomation,
    element: IUIAutomationElement,
}

/// The focused text box; None in a terminal or when focus is not in a box people type into.
pub fn focused() -> Option<Focused> {
    let exe = crate::focus::app_name();
    if exe.is_some_and(|exe| crate::editvoice::is_terminal(&exe)) {
        return None;
    }
    // SAFETY: COM is set up for this thread before any call; S_FALSE (already set up) is fine, another apartment model is not.
    let auto: IUIAutomation = unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return None;
        }
        CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?
    };
    if let Ok(timeouts) = auto.cast::<IUIAutomation2>() {
        // SAFETY: plain setters on a live client object; a failure keeps the defaults.
        unsafe {
            let _ = timeouts.SetConnectionTimeout(CONNECTION_TIMEOUT_MS);
            let _ = timeouts.SetTransactionTimeout(TRANSACTION_TIMEOUT_MS);
        }
    }
    // SAFETY: a live client; a focus that vanished meanwhile comes back as an error.
    let element = unsafe { auto.GetFocusedElement() }.ok()?;
    // local-stt's own window (Settings, the Words list) is never watched.
    // SAFETY: a plain property read on a live element.
    let owner = unsafe { element.CurrentProcessId() }.ok()?;
    if u32::try_from(owner).ok() == Some(std::process::id()) {
        return None;
    }
    // SAFETY: a plain property read on a live element.
    let kind = unsafe { element.CurrentControlType() }.ok()?;
    let types_text = kind == UIA_EditControlTypeId || kind == UIA_DocumentControlTypeId;
    types_text.then_some(Focused { auto, element })
}

// The box's own Value when it has one, else its whole text; None past the size cap.
fn text_of(element: &IUIAutomationElement) -> Option<String> {
    // SAFETY: a live element; a box without this pattern returns an error.
    let value =
        unsafe { element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) };
    let raw = match value {
        // SAFETY: a live pattern on a live element.
        Ok(value) => unsafe { value.CurrentValue() }.ok()?,
        // SAFETY: a live element; the read stops one past the cap, so an oversized box is seen without copying it all.
        Err(_) => unsafe {
            let pattern = element
                .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                .ok()?;
            pattern.DocumentRange().ok()?.GetText(MAX_CHARS + 1).ok()?
        },
    };
    let text = raw.display().to_string();
    (text.chars().count() <= MAX_CHARS as usize).then_some(text)
}

impl TextBox for Focused {
    fn look(&mut self) -> Look {
        // SAFETY: live interfaces; a focus that moved or an app past the timeout comes back as an error.
        let same = unsafe {
            self.auto
                .GetFocusedElement()
                .and_then(|now| self.auto.CompareElements(&now, &self.element))
        };
        if !same.is_ok_and(|same| same.as_bool()) {
            return Look::Gone;
        }
        // Checked on every look and before any text is read: a password box's text is never asked for.
        // SAFETY: a plain property read on a live element.
        let password = unsafe { self.element.CurrentIsPassword() };
        if password.map_or(true, |p| p.as_bool()) {
            return Look::Gone;
        }
        text_of(&self.element).map_or(Look::Gone, Look::Text)
    }
}
