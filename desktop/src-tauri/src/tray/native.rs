//! Windows tracks the menu, handles dismissal, keyboard navigation and scrolling.
//! Only the appearance of its rows is custom.
use super::{Row, draw};
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Gdi::{CreateSolidBrush, DeleteObject},
        UI::{
            Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_SELECTED, ODT_MENU},
            HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
    w,
};

struct Menu<'a> {
    rows: &'a [Row],
    scale: f64,
}

impl<'a> Menu<'a> {
    fn row(&self, id: u32) -> Option<&'a Row> {
        self.rows.get(id.checked_sub(1)? as usize)
    }
}

unsafe extern "system" fn owner(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: show keeps the immutable menu alive until the subclass is removed.
    // Windows supplies the corresponding item structure for each message.
    unsafe {
        let menu = &*(data as *const Menu);
        match msg {
            WM_MEASUREITEM if wp == 0 && lp != 0 => {
                let item = &mut *(lp as *mut MEASUREITEMSTRUCT);
                if item.CtlType == ODT_MENU
                    && let Some(row) = menu.row(item.itemID)
                {
                    // Windows adds a checkmark gutter to the requested width.
                    let gutter = GetSystemMetricsForDpi(SM_CXMENUCHECK, GetDpiForWindow(hwnd));
                    item.itemWidth = (draw::WIDTH * menu.scale).round() as u32 - gutter as u32;
                    item.itemHeight = (draw::height(row) * menu.scale).round() as u32;
                    return 1;
                }
            }
            WM_DRAWITEM if wp == 0 && lp != 0 => {
                let item = &*(lp as *const DRAWITEMSTRUCT);
                if item.CtlType == ODT_MENU
                    && let Some(row) = menu.row(item.itemID)
                {
                    draw::paint(
                        item.hDC,
                        item.rcItem,
                        menu.scale,
                        row,
                        item.itemState & ODS_SELECTED != 0,
                    );
                    return 1;
                }
            }
            WM_MENUCHAR => {
                // Ctrl+Shift+H translates to the control character 0x08.
                if matches!(wp as u16, 8 | 72 | 104)
                    && let Some(index) = menu
                        .rows
                        .iter()
                        .position(|row| matches!(row, Row::Dashboard))
                {
                    return (MNC_EXECUTE << 16) as isize | index as isize;
                }
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

pub(super) fn show(rows: &[Row], x: i32, y: i32) -> Option<&Row> {
    // SAFETY: all handles belong to this thread. TrackPopupMenu runs synchronously,
    // and the owner is detached and destroyed before any borrowed data goes away.
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!("Hibiki Link"),
            WS_POPUP,
            x,
            y,
            1,
            1,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        if hwnd.is_null() {
            return None;
        }
        let menu = Menu {
            rows,
            scale: GetDpiForWindow(hwnd) as f64 / 96.0,
        };
        let handle = CreatePopupMenu();
        let background = CreateSolidBrush(draw::BACKGROUND);
        let info = MENUINFO {
            cbSize: size_of::<MENUINFO>() as u32,
            fMask: MIM_STYLE | MIM_BACKGROUND,
            dwStyle: MNS_NOCHECK,
            hbrBack: background,
            ..Default::default()
        };
        let mut command = 0;
        if !handle.is_null()
            && SetMenuInfo(handle, &info) != 0
            && SetWindowSubclass(hwnd, Some(owner), 1, &raw const menu as usize) != 0
        {
            for (i, row) in rows.iter().enumerate() {
                // Also provide text for accessibility clients.
                let mut label: Vec<_> = row.label().encode_utf16().chain([0]).collect();
                let item = MENUITEMINFOW {
                    cbSize: size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_FTYPE | MIIM_ID | MIIM_STATE | MIIM_STRING,
                    fType: MFT_OWNERDRAW,
                    fState: if row.enabled() {
                        MFS_ENABLED
                    } else {
                        MFS_DISABLED
                    },
                    wID: i as u32 + 1,
                    dwTypeData: label.as_mut_ptr(),
                    ..Default::default()
                };
                InsertMenuItemW(handle, i as u32, 1, &item);
            }
            SetForegroundWindow(hwnd);
            command = TrackPopupMenu(
                handle,
                TPM_RETURNCMD | TPM_BOTTOMALIGN | TPM_RIGHTALIGN | TPM_RIGHTBUTTON,
                x,
                y,
                0,
                hwnd,
                null(),
            );
            RemoveWindowSubclass(hwnd, Some(owner), 1);
        }
        DestroyMenu(handle);
        DeleteObject(background);
        DestroyWindow(hwnd);
        menu.row(command as u32)
    }
}
