//! Native Windows dialogs (TaskDialog). Needs the comctl32 v6 manifest embedded by build.rs.

use std::cell::Cell;
use std::ptr::null;

use windows_sys::Win32::Foundation::{HWND, LPARAM, S_OK, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{IDCANCEL, SendMessageW};
use windows_sys::core::{HRESULT, PCWSTR};

use crate::convert::Job;

/// Something long-running the progress dialog can watch and cancel.
pub trait Task {
    /// 0..=100, or None to show an indeterminate bar.
    fn percent(&self) -> Option<u32>;
    fn is_finished(&self) -> bool;
    fn cancel(&self);
}

impl Task for Job {
    fn percent(&self) -> Option<u32> {
        Job::percent(self)
    }
    fn is_finished(&self) -> bool {
        Job::is_finished(self)
    }
    fn cancel(&self) {
        Job::cancel(self)
    }
}

const TITLE: &str = "flipfile";

pub enum Icon {
    App,
    Error,
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Base config: window title, main icon, closable with Esc.
fn config(icon: &Icon, title: &[u16], heading: &[u16], body: &[u16]) -> TASKDIALOGCONFIG {
    // SAFETY: TASKDIALOGCONFIG is plain data; all-zero is its documented "unset" state.
    let mut c: TASKDIALOGCONFIG = unsafe { std::mem::zeroed() };
    c.cbSize = size_of::<TASKDIALOGCONFIG>() as u32;
    c.dwFlags = TDF_ALLOW_DIALOG_CANCELLATION;
    c.pszWindowTitle = title.as_ptr();
    c.pszMainInstruction = heading.as_ptr();
    c.pszContent = body.as_ptr();
    c.Anonymous1.pszMainIcon = match icon {
        Icon::App => {
            c.hInstance = unsafe { GetModuleHandleW(null()) };
            1 as PCWSTR // icon resource id 1, set by build.rs
        }
        Icon::Error => TD_ERROR_ICON,
    };
    c
}

fn show(c: &TASKDIALOGCONFIG) -> i32 {
    let mut button = 0;
    unsafe { TaskDialogIndirect(c, &mut button, std::ptr::null_mut(), std::ptr::null_mut()) };
    button
}

/// A message with a Close button and optional collapsible details.
pub fn message(icon: Icon, heading: &str, body: &str, details: Option<&str>) {
    let (title, heading, body) = (wide(TITLE), wide(heading), wide(body));
    let (details, more, less) = (
        wide(details.unwrap_or("")),
        wide("Details"),
        wide("Hide details"),
    );
    let mut c = config(&icon, &title, &heading, &body);
    c.dwCommonButtons = TDCBF_CLOSE_BUTTON;
    if !details.is_empty() && details[0] != 0 {
        c.pszExpandedInformation = details.as_ptr();
        c.pszCollapsedControlText = more.as_ptr();
        c.pszExpandedControlText = less.as_ptr();
    }
    show(&c);
}

/// Command-link buttons (`"Label\nNote"`) plus Close. Returns the chosen id, or IDCLOSE/IDCANCEL.
pub fn choose(heading: &str, body: &str, buttons: &[(i32, &str)]) -> i32 {
    let (title, heading, body) = (wide(TITLE), wide(heading), wide(body));
    let texts: Vec<Vec<u16>> = buttons.iter().map(|(_, t)| wide(t)).collect();
    let items: Vec<TASKDIALOG_BUTTON> = buttons
        .iter()
        .zip(&texts)
        .map(|((id, _), t)| TASKDIALOG_BUTTON {
            nButtonID: *id,
            pszButtonText: t.as_ptr(),
        })
        .collect();
    let mut c = config(&Icon::App, &title, &heading, &body);
    c.dwFlags |= TDF_USE_COMMAND_LINKS;
    c.dwCommonButtons = TDCBF_CLOSE_BUTTON;
    c.cButtons = items.len() as u32;
    c.pButtons = items.as_ptr();
    show(&c)
}

struct ProgressCtx<'a> {
    job: &'a dyn Task,
    shown: Cell<Option<u32>>,
}

/// Progress dialog for `job`. Returns when the job finishes, or right after the user cancels it.
pub fn progress(heading: &str, body: &str, job: &dyn Task) {
    let (title, heading, body) = (wide(TITLE), wide(heading), wide(body));
    let ctx = ProgressCtx {
        job,
        shown: Cell::new(None),
    };
    let mut c = config(&Icon::App, &title, &heading, &body);
    c.dwFlags |= TDF_SHOW_MARQUEE_PROGRESS_BAR | TDF_CALLBACK_TIMER;
    c.dwCommonButtons = TDCBF_CANCEL_BUTTON;
    c.pfCallback = Some(on_progress);
    c.lpCallbackData = &ctx as *const ProgressCtx as isize;
    c.cxWidth = 240; // dialog units: room for long file names
    show(&c);
}

unsafe extern "system" fn on_progress(
    hwnd: HWND,
    msg: u32,
    _: WPARAM,
    _: LPARAM,
    data: isize,
) -> HRESULT {
    // SAFETY: `data` is the ProgressCtx owned by `progress`, alive for the dialog's lifetime.
    let ctx = unsafe { &*(data as *const ProgressCtx) };
    let send =
        |m: TASKDIALOG_MESSAGES, w: usize, l: isize| unsafe { SendMessageW(hwnd, m as u32, w, l) };
    match msg as TASKDIALOG_NOTIFICATIONS {
        TDN_CREATED => {
            send(TDM_SET_PROGRESS_BAR_MARQUEE, 1, 30);
        }
        TDN_TIMER if ctx.job.is_finished() => {
            send(TDM_CLICK_BUTTON, IDCANCEL as usize, 0);
        }
        TDN_TIMER => {
            if let Some(p) = ctx.job.percent().filter(|p| ctx.shown.get() != Some(*p)) {
                if ctx.shown.get().is_none() {
                    send(TDM_SET_MARQUEE_PROGRESS_BAR, 0, 0);
                }
                ctx.shown.set(Some(p));
                send(TDM_SET_PROGRESS_BAR_POS, p as usize, 0);
                let text = wide(&format!("{p}%"));
                send(
                    TDM_SET_ELEMENT_TEXT,
                    TDE_CONTENT as usize,
                    text.as_ptr() as isize,
                );
            }
        }
        TDN_BUTTON_CLICKED if !ctx.job.is_finished() => ctx.job.cancel(),
        _ => {}
    }
    S_OK
}
