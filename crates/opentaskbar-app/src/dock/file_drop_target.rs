//! OLE drop target for dock windows.
//!
//! `WM_DROPFILES` only reports the final drop, so the dock could never see a shell drag
//! hovering an app icon. Registering an `IDropTarget` gives the drag-over notifications the
//! Windows taskbar uses to bring a hovered app forward, and it delivers the drop itself.
//!
//! OLE calls these methods on the dock UI thread while it pumps messages. The object only
//! posts messages (and parks the dropped paths in a thread-local slot), so all `DockState`
//! work runs from the window procedure under its normal re-entrancy guard.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use windows::Win32::Foundation::{HWND, POINTL};
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE, IDropTarget, RegisterDragDrop,
    ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::core::{Ref, Result};
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::platform::win32;

/// `CF_HDROP` clipboard format id.
const CF_HDROP: u16 = 15;

/// A drop waiting for its `WM_APP_FILE_DROP` message.
pub(crate) struct PendingDrop {
    pub(crate) paths: Vec<String>,
    pub(crate) screen_point: POINT,
}

thread_local! {
    /// One slot per dock window. A newer drop overwrites a slot whose message was never
    /// handled, so a later message can never deliver an older drop's files.
    static PENDING_DROPS: RefCell<HashMap<usize, PendingDrop>> = RefCell::new(HashMap::new());
}

/// Takes the drop posted for `hwnd`, if any.
pub(crate) fn take_pending_drop(hwnd: usize) -> Option<PendingDrop> {
    PENDING_DROPS.with(|drops| drops.borrow_mut().remove(&hwnd))
}

/// The effect shown for a drag the dock can accept. The dock never reports a move: it
/// performs folder-stack moves itself, and a reported move would let the source delete
/// the originals a second time.
fn accepted_effect(has_files: bool, allowed: DROPEFFECT) -> DROPEFFECT {
    if !has_files {
        DROPEFFECT_NONE
    } else if allowed.0 & DROPEFFECT_COPY.0 != 0 {
        DROPEFFECT_COPY
    } else if allowed.0 & DROPEFFECT_LINK.0 != 0 {
        DROPEFFECT_LINK
    } else {
        DROPEFFECT_NONE
    }
}

fn hdrop_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn offers_files(data: &IDataObject) -> bool {
    // SAFETY: `data` is a live data object for the duration of the OLE callback.
    unsafe { data.QueryGetData(&hdrop_format()) }.is_ok()
}

fn dropped_paths(data: &IDataObject) -> Vec<String> {
    // SAFETY: `data` is live for the callback; the medium is released exactly once below and
    // its `HGLOBAL` is only read (never freed with `DragFinish`) before that.
    unsafe {
        let Ok(mut medium) = data.GetData(&hdrop_format()) else {
            return Vec::new();
        };
        let paths = if medium.tymed == TYMED_HGLOBAL.0 as u32 {
            win32::query_dropped_files(medium.u.hGlobal.0 as usize, usize::MAX)
        } else {
            Vec::new()
        };
        ReleaseStgMedium(&raw mut medium);
        paths
    }
}

mod target {
    // The `implement` expansion trips these pedantic lints in generated code.
    #![allow(clippy::inline_always, clippy::ref_as_ptr)]

    use super::{
        Cell, DROPEFFECT, IDataObject, IDropTarget, MODIFIERKEYS_FLAGS, PENDING_DROPS, POINT,
        POINTL, PendingDrop, PostMessageW, Ref, Result, accepted_effect, dropped_paths,
        offers_files,
    };
    use crate::dock::{WM_APP_FILE_DRAG_LEAVE, WM_APP_FILE_DRAG_OVER, WM_APP_FILE_DROP};
    use windows::Win32::System::Ole::IDropTarget_Impl;
    use windows::core::implement;

    #[implement(IDropTarget)]
    pub(super) struct DockDropTarget {
        pub(super) hwnd: usize,
        pub(super) has_files: Cell<bool>,
        /// Last reported point: OLE repeats `DragOver` while the pointer rests.
        pub(super) last_point: Cell<Option<(i32, i32)>>,
    }

    impl DockDropTarget {
        fn post(&self, msg: u32) {
            // SAFETY: posting to this thread's own dock window; a destroyed window only
            // makes the call fail.
            unsafe {
                PostMessageW(self.hwnd as _, msg, 0, 0);
            }
        }

        fn report(&self, pt: &POINTL, effect: *mut DROPEFFECT) {
            // SAFETY: OLE passes a valid in/out effect pointer; null is tolerated.
            if let Some(effect) = unsafe { effect.as_mut() } {
                *effect = accepted_effect(self.has_files.get(), *effect);
            }
            let point = (pt.x, pt.y);
            if self.last_point.replace(Some(point)) != Some(point) {
                self.post(WM_APP_FILE_DRAG_OVER);
            }
        }
    }

    impl IDropTarget_Impl for DockDropTarget_Impl {
        fn DragEnter(
            &self,
            data: Ref<'_, IDataObject>,
            _keys: MODIFIERKEYS_FLAGS,
            pt: &POINTL,
            effect: *mut DROPEFFECT,
        ) -> Result<()> {
            self.has_files.set(data.as_ref().is_some_and(offers_files));
            self.last_point.set(None);
            self.report(pt, effect);
            Ok(())
        }

        fn DragOver(
            &self,
            _keys: MODIFIERKEYS_FLAGS,
            pt: &POINTL,
            effect: *mut DROPEFFECT,
        ) -> Result<()> {
            self.report(pt, effect);
            Ok(())
        }

        fn DragLeave(&self) -> Result<()> {
            self.last_point.set(None);
            self.post(WM_APP_FILE_DRAG_LEAVE);
            Ok(())
        }

        fn Drop(
            &self,
            data: Ref<'_, IDataObject>,
            _keys: MODIFIERKEYS_FLAGS,
            pt: &POINTL,
            effect: *mut DROPEFFECT,
        ) -> Result<()> {
            // SAFETY: OLE passes a valid in/out effect pointer; null is tolerated.
            if let Some(effect) = unsafe { effect.as_mut() } {
                *effect = accepted_effect(self.has_files.get(), *effect);
            }
            self.last_point.set(None);
            let paths = data.as_ref().map(dropped_paths).unwrap_or_default();
            if paths.is_empty() {
                self.post(WM_APP_FILE_DRAG_LEAVE);
                return Ok(());
            }
            let pending = PendingDrop {
                paths,
                screen_point: POINT { x: pt.x, y: pt.y },
            };
            PENDING_DROPS.with(|drops| drops.borrow_mut().insert(self.hwnd, pending));
            self.post(WM_APP_FILE_DROP);
            Ok(())
        }
    }
}

/// Registers the dock window as an OLE drop target. The thread must have called
/// `OleInitialize`. On failure the window keeps its `WM_DROPFILES` drops, without hover.
pub(crate) fn register(hwnd: usize) {
    let target: IDropTarget = target::DockDropTarget {
        hwnd,
        has_files: Cell::new(false),
        last_point: Cell::new(None),
    }
    .into();
    // SAFETY: `hwnd` is a live window owned by this OLE-initialized thread; OLE keeps its
    // own reference to `target` until `revoke`.
    if let Err(error) = unsafe { RegisterDragDrop(HWND(hwnd as _), &target) } {
        opentaskbar_core::log::warn(format!("Dock drop target registration failed: {error}"));
    }
}

/// Revokes the drop target registered by [`register`] and forgets its pending drop.
pub(crate) fn revoke(hwnd: usize) {
    PENDING_DROPS.with(|drops| drops.borrow_mut().remove(&hwnd));
    // SAFETY: `hwnd` is the window passed to `register` on this thread. A window that never
    // registered only returns `DRAGDROP_E_NOTREGISTERED`, which needs no handling.
    let _ = unsafe { RevokeDragDrop(HWND(hwnd as _)) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Ole::DROPEFFECT_MOVE;

    #[test]
    fn non_file_drags_are_refused_but_still_hover() {
        assert_eq!(
            accepted_effect(false, DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0)),
            DROPEFFECT_NONE
        );
    }

    #[test]
    fn file_drags_never_report_a_move() {
        let all = DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | DROPEFFECT_LINK.0);
        assert_eq!(accepted_effect(true, all), DROPEFFECT_COPY);
        assert_eq!(
            accepted_effect(true, DROPEFFECT(DROPEFFECT_MOVE.0 | DROPEFFECT_LINK.0)),
            DROPEFFECT_LINK
        );
        assert_eq!(accepted_effect(true, DROPEFFECT_MOVE), DROPEFFECT_NONE);
    }

    #[test]
    fn a_newer_drop_replaces_an_unhandled_one() {
        let hwnd = 0x1234;
        for name in ["old", "new"] {
            let pending = PendingDrop {
                paths: vec![name.to_owned()],
                screen_point: POINT { x: 0, y: 0 },
            };
            PENDING_DROPS.with(|drops| drops.borrow_mut().insert(hwnd, pending));
        }
        let drop = take_pending_drop(hwnd).map(|drop| drop.paths);
        assert_eq!(drop, Some(vec!["new".to_owned()]));
        assert!(take_pending_drop(hwnd).is_none());
    }
}
