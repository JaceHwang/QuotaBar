//! Native Win32 Message Center window using a virtual `SysListView32` (`LVS_OWNERDATA`)
//! for O(1) instant rendering of 10,000+ local notification history records.

use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::mpsc;

use quotabar_model::{QuotaLocalization, TimeZoneOffset, UtcTimestamp};
use quotabar_policy::{
    MessageCenterKey, MessageCenterRecord, NotificationCategory, NotificationChannel,
};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, HBRUSH, HFONT, InvalidateRect,
};
use windows_sys::Win32::UI::Controls::{
    LVCF_SUBITEM, LVCF_TEXT, LVCF_WIDTH, LVCOLUMNW, LVIF_TEXT, LVM_INSERTCOLUMNW,
    LVM_SETEXTENDEDLISTVIEWSTYLE, LVM_SETITEMCOUNT, LVN_GETDISPINFOW, LVN_ITEMCHANGED,
    LVS_EX_DOUBLEBUFFER, LVS_EX_FULLROWSELECT, LVS_OWNERDATA, LVS_REPORT, LVS_SHOWSELALWAYS,
    LVS_SINGLESEL, NMHDR, NMLISTVIEW, NMLVDISPINFOW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BS_PUSHBUTTON, CreateWindowExW, DefWindowProcW, DestroyWindow, ES_MULTILINE, ES_READONLY,
    GWLP_USERDATA, GetClientRect, GetWindowLongPtrW, IDC_ARROW, LoadCursorW, MoveWindow,
    RegisterClassExW, SW_HIDE, SW_SHOW, SendMessageW, SetForegroundWindow, SetWindowLongPtrW,
    SetWindowTextW, ShowWindow, WM_CLOSE, WM_COMMAND, WM_NOTIFY, WM_SETFONT, WM_SIZE, WNDCLASSEXW,
    WS_BORDER, WS_CHILD, WS_EX_CLIENTEDGE, WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

use crate::view_model::AppCommand;
use crate::win32::platform::{
    apply_dark_titlebar, create_ui_font, current_hinstance, load_app_icon, to_wide,
};

const MESSAGES_CLASS: &str = "QuotaBarMessageCenterWindow";

const ID_LIST: isize = 2001;
const ID_ALL_READ: isize = 2002;
const ID_CLEAR_READ: isize = 2003;
const ID_RETRY: isize = 2004;
const ID_DETAIL_EDIT: isize = 2005;
const ID_OPEN_LATEST: isize = 2006;
const ID_MARK_READ: isize = 2007;
const ID_DELETE: isize = 2008;
const ID_UNREAD_LABEL: isize = 2009;
const ID_FOOTER_LABEL: isize = 2010;

struct MessageRowCache {
    key: MessageCenterKey,
    status_col: String,
    title_col: String,
    date_col: String,
    detail_text: String,
    is_unread: bool,
}

struct MessagesWindowState {
    tx: mpsc::Sender<AppCommand>,
    rows: Vec<MessageRowCache>,
    selected_index: Option<usize>,
    hwnd_unread: HWND,
    hwnd_all_read: HWND,
    hwnd_clear_read: HWND,
    hwnd_retry: HWND,
    hwnd_list: HWND,
    hwnd_detail: HWND,
    hwnd_open_latest: HWND,
    hwnd_mark_read: HWND,
    hwnd_delete: HWND,
    hwnd_footer: HWND,
    font: HFONT,
    bg_brush: HBRUSH,
}

/// Manages the native Win32 virtual-list Message Center window.
pub struct MessageCenterWindow {
    hwnd: HWND,
    state_ptr: *mut MessagesWindowState,
    visible: bool,
}

impl MessageCenterWindow {
    /// Creates the hidden Message Center window with virtual `LVS_OWNERDATA` list view.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn new(tx: mpsc::Sender<AppCommand>) -> Self {
        let hinst = current_hinstance();
        let class_name = to_wide(MESSAGES_CLASS);
        // SAFETY: Creating a solid background brush for the window class.
        let bg_brush = unsafe { CreateSolidBrush(0x00F6_F7F9) };

        // SAFETY: `WNDCLASSEXW` is a plain POD struct valid when zeroed.
        let mut wc: WNDCLASSEXW = unsafe { zeroed() };
        wc.cbSize = u32::try_from(size_of::<WNDCLASSEXW>()).unwrap_or(0);
        wc.lpfnWndProc = Some(messages_wnd_proc);
        wc.hInstance = hinst;
        wc.hIcon = load_app_icon(32);
        wc.hIconSm = load_app_icon(16);
        wc.hbrBackground = bg_brush;
        wc.lpszClassName = class_name.as_ptr();
        // SAFETY: Loading standard arrow cursor.
        wc.hCursor = unsafe { LoadCursorW(null_mut(), IDC_ARROW) };
        // SAFETY: Registering our unique message center window class.
        let _ = unsafe { RegisterClassExW(&raw const wc) };

        let title = to_wide("QuotaBar — Messages");
        // SAFETY: Creating the resizable Message Center top-level window.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                160,
                120,
                900,
                600,
                null_mut(),
                null_mut(),
                hinst,
                null_mut(),
            )
        };

        let font = create_ui_font(15, false, false);
        let hwnd_unread = create_child(
            hwnd,
            "STATIC",
            "Unread (0)",
            WS_CHILD | WS_VISIBLE,
            0,
            ID_UNREAD_LABEL,
            font,
        );
        let hwnd_all_read = create_child(
            hwnd,
            "BUTTON",
            "Mark all read",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_PUSHBUTTON as u32),
            0,
            ID_ALL_READ,
            font,
        );
        let hwnd_clear_read = create_child(
            hwnd,
            "BUTTON",
            "Clear read",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_PUSHBUTTON as u32),
            0,
            ID_CLEAR_READ,
            font,
        );
        let hwnd_retry = create_child(
            hwnd,
            "BUTTON",
            "Retry storage",
            WS_CHILD | WS_TABSTOP | (BS_PUSHBUTTON as u32),
            0,
            ID_RETRY,
            font,
        );
        let hwnd_list = create_child(
            hwnd,
            "SysListView32",
            "",
            WS_CHILD
                | WS_VISIBLE
                | WS_BORDER
                | WS_TABSTOP
                | LVS_REPORT
                | LVS_OWNERDATA
                | LVS_SINGLESEL
                | LVS_SHOWSELALWAYS,
            WS_EX_CLIENTEDGE,
            ID_LIST,
            font,
        );
        let hwnd_detail = create_child(
            hwnd,
            "EDIT",
            "",
            WS_CHILD
                | WS_VISIBLE
                | WS_BORDER
                | WS_VSCROLL
                | (ES_MULTILINE as u32)
                | (ES_READONLY as u32),
            WS_EX_CLIENTEDGE,
            ID_DETAIL_EDIT,
            font,
        );
        let hwnd_open_latest = create_child(
            hwnd,
            "BUTTON",
            "View current quota",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_PUSHBUTTON as u32),
            0,
            ID_OPEN_LATEST,
            font,
        );
        let hwnd_mark_read = create_child(
            hwnd,
            "BUTTON",
            "Mark as read",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_PUSHBUTTON as u32),
            0,
            ID_MARK_READ,
            font,
        );
        let hwnd_delete = create_child(
            hwnd,
            "BUTTON",
            "Delete",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_PUSHBUTTON as u32),
            0,
            ID_DELETE,
            font,
        );
        let hwnd_footer = create_child(
            hwnd,
            "STATIC",
            "",
            WS_CHILD | WS_VISIBLE,
            0,
            ID_FOOTER_LABEL,
            font,
        );

        if !hwnd_list.is_null() {
            let ex_style = LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER;
            // SAFETY: Setting extended ListView styles on our owned SysListView32 control.
            unsafe {
                SendMessageW(
                    hwnd_list,
                    LVM_SETEXTENDEDLISTVIEWSTYLE,
                    ex_style as WPARAM,
                    isize::try_from(ex_style).unwrap_or(0),
                )
            };
            insert_column(hwnd_list, 0, "", 32);
            insert_column(hwnd_list, 1, "Message", 210);
            insert_column(hwnd_list, 2, "Time", 120);
        }

        let state = Box::new(MessagesWindowState {
            tx,
            rows: Vec::new(),
            selected_index: None,
            hwnd_unread,
            hwnd_all_read,
            hwnd_clear_read,
            hwnd_retry,
            hwnd_list,
            hwnd_detail,
            hwnd_open_latest,
            hwnd_mark_read,
            hwnd_delete,
            hwnd_footer,
            font,
            bg_brush,
        });
        let state_ptr = Box::into_raw(state);
        if !hwnd.is_null() {
            // SAFETY: Storing `MessagesWindowState` pointer in `GWLP_USERDATA`.
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize) };
            layout_children(hwnd, state_ptr);
        }

        Self {
            hwnd,
            state_ptr,
            visible: false,
        }
    }

    /// Shows and activates the Message Center window.
    pub fn show(&mut self) {
        if self.hwnd.is_null() {
            return;
        }
        // SAFETY: Showing and focusing our owned Message Center window.
        unsafe { ShowWindow(self.hwnd, SW_SHOW) };
        // SAFETY: Bringing window to foreground on explicit user open.
        let _ = unsafe { SetForegroundWindow(self.hwnd) };
        self.visible = true;
    }

    /// Whether the Message Center window is currently open.
    #[must_use]
    pub const fn is_visible(&self) -> bool {
        self.visible
    }

    /// Synchronizes virtual list items, localized labels, unread count, and detail pane.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub fn refresh(
        &mut self,
        records: &[MessageCenterRecord],
        unread_count: usize,
        current_epoch: &str,
        storage_error: Option<&str>,
        has_unpersisted: bool,
        dark: bool,
        tz: TimeZoneOffset,
        copy: &QuotaLocalization,
    ) {
        if self.hwnd.is_null() || self.state_ptr.is_null() {
            return;
        }
        apply_dark_titlebar(self.hwnd, dark);

        let title = copy.text("Messages", "消息提醒", "訊息提醒");
        set_text(self.hwnd, &format!("QuotaBar — {title}"));

        // SAFETY: `state_ptr` is owned by `self` and accessed only on the UI thread.
        let state = unsafe { &mut *self.state_ptr };
        let prev_key = state
            .selected_index
            .and_then(|i| state.rows.get(i))
            .map(|r| r.key.clone());

        state.rows.clear();
        state.rows.reserve(records.len());
        for record in records {
            let is_unread = record.read_at_milliseconds.is_none();
            let ts = UtcTimestamp::from_millis(record.created_at_milliseconds).to_civil(tz);
            let date_col = format!(
                "{:04}/{:02}/{:02} {:02}:{:02}",
                ts.year, ts.month, ts.day, ts.hour, ts.minute
            );
            let status_col = if is_unread { "●" } else { "" }.to_owned();
            let detail_text = format_message_detail(record, &date_col, current_epoch, *copy);
            state.rows.push(MessageRowCache {
                key: record.key.clone(),
                status_col,
                title_col: record.title.clone(),
                date_col,
                detail_text,
                is_unread,
            });
        }

        state.selected_index = prev_key
            .and_then(|k| state.rows.iter().position(|r| r.key == k))
            .or_else(|| (!state.rows.is_empty()).then_some(0));

        set_text(
            state.hwnd_unread,
            &format!("{} ({unread_count})", copy.text("Unread", "未读", "未讀")),
        );
        set_text(
            state.hwnd_all_read,
            copy.text("Mark all read", "全部已读", "全部已讀"),
        );
        set_text(
            state.hwnd_clear_read,
            copy.text("Clear read", "清理已读", "清理已讀"),
        );
        set_text(
            state.hwnd_retry,
            copy.text("Retry storage", "重试存储", "重試儲存"),
        );
        set_text(
            state.hwnd_open_latest,
            copy.text("View current quota", "查看当前额度", "查看目前額度"),
        );
        set_text(
            state.hwnd_mark_read,
            copy.text("Mark as read", "标为已读", "標為已讀"),
        );
        set_text(state.hwnd_delete, copy.text("Delete", "删除", "刪除"));

        let footer_text = if let Some(err) = storage_error {
            format!(
                "{} {err}",
                copy.text(
                    "Message storage unavailable. Original file preserved;",
                    "消息存储不可用，原文件已保留；",
                    "訊息儲存無法使用，原檔案已保留；"
                )
            )
        } else if has_unpersisted {
            copy.text(
                "Some messages are temporary. Retry storage to save them.",
                "部分消息尚未保存，请重试存储。",
                "部分訊息尚未儲存，請重試儲存。",
            )
            .to_owned()
        } else {
            copy.text(
                "Saved locally · history is not automatically deleted",
                "保存在本机 · 历史消息不自动删除",
                "儲存在本機 · 歷史訊息不自動刪除",
            )
            .to_owned()
        };
        set_text(state.hwnd_footer, &footer_text);

        // SAFETY: Toggling retry button visibility based on storage error presence.
        unsafe {
            ShowWindow(
                state.hwnd_retry,
                if storage_error.is_some() {
                    SW_SHOW
                } else {
                    SW_HIDE
                },
            )
        };
        // SAFETY: Enabling/disabling Mark all read button.
        unsafe {
            EnableWindow(
                state.hwnd_all_read,
                i32::from(storage_error.is_none() && unread_count > 0),
            )
        };

        // Update virtual list item count in O(1) time (instant even for 10,000+ rows).
        let count = state.rows.len();
        // SAFETY: `LVM_SETITEMCOUNT` updates the virtual list count without allocating per-item memory.
        unsafe { SendMessageW(state.hwnd_list, LVM_SETITEMCOUNT, count, 0) };
        // SAFETY: Invalidating list view to repaint updated display strings.
        unsafe { InvalidateRect(state.hwnd_list, null(), 1) };

        sync_selected_detail(state, *copy);
    }

    /// Hides the Message Center window without destroying it.
    pub fn hide(&mut self) {
        if !self.hwnd.is_null() {
            // SAFETY: Hiding owned Message Center window.
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            self.visible = false;
        }
    }
}

impl Drop for MessageCenterWindow {
    fn drop(&mut self) {
        if !self.hwnd.is_null() {
            // SAFETY: Clearing user data prior to destroying window.
            unsafe { SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0) };
            // SAFETY: Destroying owned window.
            unsafe { DestroyWindow(self.hwnd) };
            self.hwnd = null_mut();
        }
        if !self.state_ptr.is_null() {
            // SAFETY: Reclaiming boxed state and releasing GDI font/brush.
            let state = unsafe { Box::from_raw(self.state_ptr) };
            if !state.font.is_null() {
                // SAFETY: Deleting owned GDI font.
                unsafe { DeleteObject(state.font) };
            }
            if !state.bg_brush.is_null() {
                // SAFETY: Deleting owned background brush.
                unsafe { DeleteObject(state.bg_brush) };
            }
            self.state_ptr = null_mut();
        }
    }
}

fn format_message_detail(
    record: &MessageCenterRecord,
    date_col: &str,
    current_epoch: &str,
    copy: QuotaLocalization,
) -> String {
    let read_status = if record.read_at_milliseconds.is_none() {
        copy.text("Unread", "未读", "未讀")
    } else {
        copy.text("Read", "已读", "已讀")
    };
    let category = match record.category {
        NotificationCategory::QuotaExhausted => {
            copy.text("Quota exhausted", "额度耗尽", "額度耗盡")
        }
        NotificationCategory::QuotaRecovered => {
            copy.text("Quota recovered", "额度恢复", "額度恢復")
        }
        NotificationCategory::QuotaLow => copy.text("Quota low", "额度偏低", "額度偏低"),
        NotificationCategory::BankExpiring72h | NotificationCategory::BankExpiring24h => {
            copy.text("Bank expiry", "Bank 到期提醒", "Bank 到期提醒")
        }
        NotificationCategory::UpdateAvailable => {
            copy.text("Update available", "软件有新版本", "軟體有新版本")
        }
    };
    let channels: Vec<&str> = NotificationChannel::ALL
        .iter()
        .filter(|ch| record.channels.contains(ch))
        .map(|ch| match ch {
            NotificationChannel::Bubble => copy.text("Bubble", "气泡通知", "氣泡通知"),
            NotificationChannel::System => copy.text("System", "系统通知", "系統通知"),
            NotificationChannel::Mobile => copy.text("Mobile", "手机推送", "手機推播"),
        })
        .collect();
    let mut lines = vec![
        record.title.clone(),
        format!("{date_col} · {read_status}"),
        format!("{}{category}", copy.text("Category: ", "类别：", "類別：")),
        format!(
            "{}{}",
            copy.text("Configured channels: ", "提醒渠道：", "提醒管道："),
            channels.join(" · ")
        ),
    ];
    if record
        .key
        .epoch
        .as_deref()
        .is_some_and(|e| e != current_epoch)
    {
        lines.push(
            copy.text(
                "Earlier session · recorded quota snapshot",
                "历史会话 · 以下为当时的额度记录",
                "歷史工作階段 · 以下為當時的額度記錄",
            )
            .to_owned(),
        );
    }
    lines.push(String::new());
    lines.push(record.body.replace('\n', "\r\n"));
    lines.push(String::new());
    lines.push(
        copy.text(
            "This is the message as recorded at the time. View current quota for the latest status.",
            "以上为消息产生时的记录，最新状态请查看当前额度。",
            "以上為訊息產生時的記錄，最新狀態請查看目前額度。",
        )
        .to_owned(),
    );
    lines.join("\r\n")
}

fn sync_selected_detail(state: &MessagesWindowState, copy: QuotaLocalization) {
    if let Some(row) = state.selected_index.and_then(|i| state.rows.get(i)) {
        set_text(state.hwnd_detail, &row.detail_text);
        // SAFETY: Enabling open-latest action button for the selected row.
        unsafe { EnableWindow(state.hwnd_open_latest, 1) };
        // SAFETY: Toggling mark-read button based on row unread status.
        unsafe { EnableWindow(state.hwnd_mark_read, i32::from(row.is_unread)) };
        // SAFETY: Enabling delete action button for the selected row.
        unsafe { EnableWindow(state.hwnd_delete, 1) };
    } else {
        set_text(
            state.hwnd_detail,
            copy.text(
                "Select a message to view details",
                "选择消息查看详情",
                "選取訊息查看詳細內容",
            ),
        );
        // SAFETY: Disabling open-latest button when nothing is selected.
        unsafe { EnableWindow(state.hwnd_open_latest, 0) };
        // SAFETY: Disabling mark-read button when nothing is selected.
        unsafe { EnableWindow(state.hwnd_mark_read, 0) };
        // SAFETY: Disabling delete button when nothing is selected.
        unsafe { EnableWindow(state.hwnd_delete, 0) };
    }
}

fn layout_children(hwnd: HWND, state_ptr: *mut MessagesWindowState) {
    if state_ptr.is_null() {
        return;
    }
    let mut rc = windows_sys::Win32::Foundation::RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Querying client rectangle of our owned window.
    if unsafe { GetClientRect(hwnd, &raw mut rc) } == 0 {
        return;
    }
    let w = (rc.right - rc.left).max(400);
    let h = (rc.bottom - rc.top).max(320);
    // SAFETY: `state_ptr` is valid on the UI thread.
    let s = unsafe { &*state_ptr };

    let pad = 14;
    let top_h = 30;
    let footer_h = 22;
    let body_top = pad + top_h + 10;
    let body_h = (h - body_top - footer_h - pad * 2).max(120);
    let list_w = ((w - pad * 3) * 42) / 100;
    let detail_x = pad * 2 + list_w;
    let detail_w = (w - detail_x - pad).max(160);
    let action_h = 30;

    move_ctl(s.hwnd_unread, pad, pad + 5, 160, 22);
    move_ctl(s.hwnd_all_read, w - pad - 240, pad, 115, top_h);
    move_ctl(s.hwnd_clear_read, w - pad - 115, pad, 115, top_h);
    move_ctl(s.hwnd_retry, pad + 170, pad, 120, top_h);

    move_ctl(s.hwnd_list, pad, body_top, list_w, body_h);
    move_ctl(
        s.hwnd_detail,
        detail_x,
        body_top,
        detail_w,
        (body_h - action_h - 10).max(80),
    );
    let btn_y = body_top + body_h - action_h;
    move_ctl(s.hwnd_open_latest, detail_x, btn_y, 145, action_h);
    move_ctl(s.hwnd_mark_read, detail_x + 155, btn_y, 110, action_h);
    move_ctl(s.hwnd_delete, detail_x + 275, btn_y, 85, action_h);

    move_ctl(
        s.hwnd_footer,
        pad,
        h - pad - footer_h,
        w - pad * 2,
        footer_h,
    );
}

fn create_child(
    parent: HWND,
    class: &str,
    text: &str,
    style: u32,
    ex_style: u32,
    id: isize,
    font: HFONT,
) -> HWND {
    let cls = to_wide(class);
    let wide_text = to_wide(text);
    // SAFETY: Creating a child Win32 control inside `parent`.
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            cls.as_ptr(),
            wide_text.as_ptr(),
            style,
            0,
            0,
            100,
            24,
            parent,
            id as *mut core::ffi::c_void,
            current_hinstance(),
            null_mut(),
        )
    };
    if !hwnd.is_null() && !font.is_null() {
        // SAFETY: Assigning UI font to the child control.
        unsafe { SendMessageW(hwnd, WM_SETFONT, font as WPARAM, 1) };
    }
    hwnd
}

fn insert_column(list: HWND, idx: i32, title: &str, width: i32) {
    let mut wide = to_wide(title);
    // SAFETY: `LVCOLUMNW` is a plain POD struct valid when zeroed.
    let mut col: LVCOLUMNW = unsafe { zeroed() };
    col.mask = LVCF_TEXT | LVCF_WIDTH | LVCF_SUBITEM;
    col.cx = width;
    col.iSubItem = idx;
    col.pszText = wide.as_mut_ptr();
    // SAFETY: Inserting a report-mode column into our owned ListView.
    unsafe {
        SendMessageW(
            list,
            LVM_INSERTCOLUMNW,
            usize::try_from(idx).unwrap_or(0),
            (&raw const col) as LPARAM,
        )
    };
}

fn move_ctl(hwnd: HWND, x: i32, y: i32, w: i32, h: i32) {
    if !hwnd.is_null() {
        // SAFETY: Repositioning an owned child control.
        unsafe { MoveWindow(hwnd, x, y, w, h, 1) };
    }
}

fn set_text(hwnd: HWND, text: &str) {
    if !hwnd.is_null() {
        let wide = to_wide(text);
        // SAFETY: Setting text on an owned Win32 window/control.
        unsafe { SetWindowTextW(hwnd, wide.as_ptr()) };
    }
}

#[allow(clippy::too_many_lines)]
unsafe extern "system" fn messages_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Reading `GWLP_USERDATA` stored by `MessageCenterWindow::new`.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut MessagesWindowState;
    if ptr.is_null() {
        // SAFETY: Default window procedure prior to state attachment.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `ptr` is valid while `MessageCenterWindow` is alive on the UI thread.
    let state = unsafe { &mut *ptr };

    match msg {
        WM_SIZE => {
            layout_children(hwnd, ptr);
            0
        }
        WM_CLOSE => {
            // Hide instead of destroying so reopening is instantaneous.
            // SAFETY: Hiding our owned Message Center window on close button.
            unsafe { ShowWindow(hwnd, SW_HIDE) };
            0
        }
        WM_COMMAND => {
            let id = isize::try_from(wparam & 0xFFFF).unwrap_or(0);
            match id {
                ID_ALL_READ => {
                    let _ = state.tx.send(AppCommand::MarkAllMessagesRead);
                }
                ID_CLEAR_READ => {
                    let _ = state.tx.send(AppCommand::ClearReadMessages);
                }
                ID_RETRY => {
                    let _ = state.tx.send(AppCommand::RetryMessageStorage);
                }
                ID_OPEN_LATEST => {
                    if let Some(row) = state.selected_index.and_then(|i| state.rows.get(i)) {
                        let _ = state
                            .tx
                            .send(AppCommand::OpenMessageLatest(row.key.clone()));
                    }
                }
                ID_MARK_READ => {
                    if let Some(row) = state.selected_index.and_then(|i| state.rows.get(i)) {
                        let _ = state.tx.send(AppCommand::MarkMessageRead(row.key.clone()));
                    }
                }
                ID_DELETE => {
                    if let Some(row) = state.selected_index.and_then(|i| state.rows.get(i)) {
                        let _ = state.tx.send(AppCommand::DeleteMessage(row.key.clone()));
                    }
                }
                _ => {}
            }
            0
        }
        WM_NOTIFY => {
            if lparam == 0 {
                return 0;
            }
            // SAFETY: `lparam` points to a valid `NMHDR` in `WM_NOTIFY`.
            let hdr = unsafe { *(lparam as *const NMHDR) };
            if hdr.hwndFrom == state.hwnd_list {
                if hdr.code == LVN_GETDISPINFOW {
                    // SAFETY: `LVN_GETDISPINFOW` passes a mutable `NMLVDISPINFOW` pointer.
                    let info = unsafe { &mut *(lparam as *mut NMLVDISPINFOW) };
                    if (info.item.mask & LVIF_TEXT) != 0
                        && !info.item.pszText.is_null()
                        && info.item.cchTextMax > 0
                        && let Ok(row_idx) = usize::try_from(info.item.iItem)
                        && let Some(row) = state.rows.get(row_idx)
                    {
                        let text = match info.item.iSubItem {
                            0 => row.status_col.as_str(),
                            1 => row.title_col.as_str(),
                            _ => row.date_col.as_str(),
                        };
                        let max_units = usize::try_from(info.item.cchTextMax).unwrap_or(1);
                        // SAFETY: `pszText` points to a writable buffer of `cchTextMax` UTF-16 units.
                        let dst =
                            unsafe { std::slice::from_raw_parts_mut(info.item.pszText, max_units) };
                        dst.fill(0);
                        for (slot, unit) in dst
                            .iter_mut()
                            .take(max_units.saturating_sub(1))
                            .zip(text.encode_utf16())
                        {
                            *slot = unit;
                        }
                    }
                    return 0;
                }
                if hdr.code == LVN_ITEMCHANGED {
                    // SAFETY: `LVN_ITEMCHANGED` passes a valid `NMLISTVIEW` pointer.
                    let lv = unsafe { *(lparam as *const NMLISTVIEW) };
                    if (lv.uNewState & 0x0002) != 0
                        && let Ok(idx) = usize::try_from(lv.iItem)
                        && idx < state.rows.len()
                    {
                        state.selected_index = Some(idx);
                        if let Some(row) = state.rows.get(idx) {
                            set_text(state.hwnd_detail, &row.detail_text);
                            // SAFETY: Enabling open-latest action button for selected row.
                            unsafe { EnableWindow(state.hwnd_open_latest, 1) };
                            // SAFETY: Enabling mark-read button when selected row is unread.
                            unsafe { EnableWindow(state.hwnd_mark_read, i32::from(row.is_unread)) };
                            // SAFETY: Enabling delete button for selected row.
                            unsafe { EnableWindow(state.hwnd_delete, 1) };
                            if row.is_unread {
                                let _ = state.tx.send(AppCommand::MarkMessageRead(row.key.clone()));
                            }
                        }
                    }
                    return 0;
                }
            }
            0
        }
        _ => {
            // SAFETY: Default window procedure for unhandled messages.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
