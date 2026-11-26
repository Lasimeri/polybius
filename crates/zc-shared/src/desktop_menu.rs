//! Port of `packages/shared/src/desktopMenu.ts`: the localized labels of the native desktop
//! menus, dock and tray.
//!
//! `desktopMenuMessageIds` is the [`DesktopMenuMessageId`] enum (its `as_str` is the message id,
//! its variant is the object key); `desktopMenuMessages` is one table per locale indexed in id
//! order. The tables were generated from the TypeScript (zero-width non-joiners written as
//! `\u{200c}`) and are pinned by `lanes/q1/pin_menu.ts` (SHA-256 over every row). The
//! `?? desktopMenuMessages[DEFAULT_LOCALE]` fallback has no Rust counterpart: `Locale` is closed
//! and every locale has a table.

use crate::protocol::Locale;

crate::wire_string_enum! {
    /// A desktop menu message id.
    pub enum DesktopMenuMessageId {
        /// `file`
        File = "titleBar.menu.file",
        /// `edit`
        Edit = "titleBar.menu.edit",
        /// `view`
        View = "titleBar.menu.view",
        /// `window`
        Window = "titleBar.menu.window",
        /// `help`
        Help = "titleBar.menu.help",
        /// `fileNewTask`
        FileNewTask = "titleBar.menu.file.newTask",
        /// `fileOpenWorkspace`
        FileOpenWorkspace = "titleBar.menu.file.openWorkspace",
        /// `fileCloseWindow`
        FileCloseWindow = "titleBar.menu.file.closeWindow",
        /// `editUndo`
        EditUndo = "titleBar.menu.edit.undo",
        /// `editRedo`
        EditRedo = "titleBar.menu.edit.redo",
        /// `editCut`
        EditCut = "titleBar.menu.edit.cut",
        /// `editCopy`
        EditCopy = "titleBar.menu.edit.copy",
        /// `editPaste`
        EditPaste = "titleBar.menu.edit.paste",
        /// `editDelete`
        EditDelete = "titleBar.menu.edit.delete",
        /// `editSelectAll`
        EditSelectAll = "titleBar.menu.edit.selectAll",
        /// `viewToggleFullScreen`
        ViewToggleFullScreen = "titleBar.menu.view.toggleFullScreen",
        /// `viewActualSize`
        ViewActualSize = "titleBar.menu.view.actualSize",
        /// `viewZoomIn`
        ViewZoomIn = "titleBar.menu.view.zoomIn",
        /// `viewZoomOut`
        ViewZoomOut = "titleBar.menu.view.zoomOut",
        /// `windowMinimize`
        WindowMinimize = "titleBar.menu.window.minimize",
        /// `windowZoom`
        WindowZoom = "titleBar.menu.window.zoom",
        /// `windowBringAllToFront`
        WindowBringAllToFront = "titleBar.menu.window.bringAllToFront",
        /// `appServices`
        AppServices = "titleBar.menu.app.services",
        /// `appHide`
        AppHide = "titleBar.menu.app.hide",
        /// `appHideOthers`
        AppHideOthers = "titleBar.menu.app.hideOthers",
        /// `appShowAll`
        AppShowAll = "titleBar.menu.app.showAll",
        /// `appQuit`
        AppQuit = "titleBar.menu.app.quit",
        /// `helpAbout`
        HelpAbout = "titleBar.menu.help.about",
        /// `helpWhatsNew`
        HelpWhatsNew = "titleBar.menu.help.whatsNew",
        /// `helpCheckForUpdates`
        HelpCheckForUpdates = "titleBar.menu.help.checkForUpdates",
        /// `helpToggleDevTools`
        HelpToggleDevTools = "titleBar.menu.help.toggleDevTools",
        /// `helpResourceManager`
        HelpResourceManager = "titleBar.menu.help.resourceManager",
        /// `helpToggleZCodeStdioTap`
        HelpToggleZCodeStdioTap = "titleBar.menu.help.toggleZCodeStdioTap",
        /// `helpZCodeEndpoint`
        HelpZCodeEndpoint = "titleBar.menu.help.zcodeEndpoint",
        /// `helpZCodeEndpointProduction`
        HelpZCodeEndpointProduction = "titleBar.menu.help.zcodeEndpoint.production",
        /// `helpZCodeEndpointTest`
        HelpZCodeEndpointTest = "titleBar.menu.help.zcodeEndpoint.test",
        /// `helpZCodeEndpointCustom`
        HelpZCodeEndpointCustom = "titleBar.menu.help.zcodeEndpoint.custom",
        /// `helpZCodeEndpointReset`
        HelpZCodeEndpointReset = "titleBar.menu.help.zcodeEndpoint.reset",
        /// `helpFeedback`
        HelpFeedback = "titleBar.menu.help.feedback",
        /// `helpExportLogs`
        HelpExportLogs = "titleBar.menu.help.exportLogs",
        /// `helpClearAllData`
        HelpClearAllData = "titleBar.menu.help.clearAllData",
        /// `helpCheckingForUpdates`
        HelpCheckingForUpdates = "desktopMenu.help.checkingForUpdates",
        /// `helpUpdateAvailableVersion`
        HelpUpdateAvailableVersion = "desktopMenu.help.updateAvailableVersion",
        /// `helpDownloadingUpdateVersion`
        HelpDownloadingUpdateVersion = "desktopMenu.help.downloadingUpdateVersion",
        /// `helpDownloadingUpdateProgress`
        HelpDownloadingUpdateProgress = "desktopMenu.help.downloadingUpdateProgress",
        /// `helpRestartToUpdate`
        HelpRestartToUpdate = "desktopMenu.help.restartToUpdate",
        /// `dockShowCurrentWindow`
        DockShowCurrentWindow = "dock.menu.showCurrentWindow",
        /// `trayTooltip`
        TrayTooltip = "tray.tooltip",
        /// `trayOpenZCode`
        TrayOpenZCode = "tray.menu.openZCode",
        /// `trayQuit`
        TrayQuit = "tray.menu.quit",
    }
}

/// The number of message ids.
pub const DESKTOP_MENU_MESSAGE_COUNT: usize = DesktopMenuMessageId::ALL.len();

const ZH_CN: [&str; DESKTOP_MENU_MESSAGE_COUNT] = [
    "文件",
    "编辑",
    "视图",
    "窗口",
    "帮助",
    "新建任务",
    "打开工作区",
    "关闭窗口",
    "撤销",
    "重做",
    "剪切",
    "复制",
    "粘贴",
    "删除",
    "全选",
    "切换全屏",
    "实际大小",
    "放大",
    "缩小",
    "最小化",
    "缩放",
    "全部置于前台",
    "服务",
    "隐藏 {appName}",
    "隐藏其他",
    "全部显示",
    "退出 {appName}",
    "关于 ZCodium",
    "更新日志",
    "检查更新",
    "切换开发者工具",
    "资源管理器",
    "抓取 Agent stdio 通信",
    "ZCode Endpoint",
    "Production（默认）",
    "Test",
    "自定义...",
    "恢复默认",
    "问题上报",
    "导出日志",
    "清除所有数据",
    "正在检查更新...",
    "发现新版本 {version}",
    "正在下载更新 {version}...",
    "正在下载更新... {progress}",
    "重启以更新（{version}）",
    "显示当前窗口",
    "ZCodium",
    "打开 ZCodium",
    "退出",
];

const EN_US: [&str; DESKTOP_MENU_MESSAGE_COUNT] = [
    "File",
    "Edit",
    "View",
    "Window",
    "Help",
    "New task",
    "Open workspace",
    "Close window",
    "Undo",
    "Redo",
    "Cut",
    "Copy",
    "Paste",
    "Delete",
    "Select all",
    "Toggle full screen",
    "Actual size",
    "Zoom in",
    "Zoom out",
    "Minimize",
    "Zoom",
    "Bring all to front",
    "Services",
    "Hide {appName}",
    "Hide others",
    "Show all",
    "Quit {appName}",
    "About ZCodium",
    "What's new",
    "Check for updates",
    "Toggle developer tools",
    "Resource manager",
    "Capture agent stdio traffic",
    "ZCode Endpoint",
    "Production (default)",
    "Test",
    "Custom...",
    "Reset to default",
    "Feedback",
    "Export logs",
    "Clear all data",
    "Checking for updates...",
    "Update available {version}",
    "Downloading update {version}...",
    "Downloading update... {progress}",
    "Restart to update ({version})",
    "Show current window",
    "ZCodium",
    "Open ZCodium",
    "Quit",
];

const FA_IR: [&str; DESKTOP_MENU_MESSAGE_COUNT] = [
    "فایل",
    "ویرایش",
    "نمایش",
    "پنجره",
    "راهنما",
    "وظیفه جدید",
    "باز کردن فضای کاری",
    "بستن پنجره",
    "واگرد",
    "ازنو",
    "برش",
    "کپی",
    "چسباندن",
    "حذف",
    "انتخاب همه",
    "تغییر حالت تمام\u{200c}صفحه",
    "اندازه واقعی",
    "بزرگ\u{200c}نمایی",
    "کوچک\u{200c}نمایی",
    "کوچک کردن",
    "زوم",
    "آوردن همه به جلو",
    "خدمات",
    "پنهان کردن {appName}",
    "پنهان کردن بقیه",
    "نمایش همه",
    "خروج از {appName}",
    "درباره ZCodium",
    "تازه\u{200c}ها",
    "بررسی به\u{200c}روزرسانی\u{200c}ها",
    "نمایش/پنهان\u{200c}سازی ابزارهای توسعه\u{200c}دهنده",
    "مدیر منابع",
    "ضبط ترافیک stdio ایجنت",
    "ZCode Endpoint",
    "Production (پیش\u{200c}فرض)",
    "Test",
    "سفارشی...",
    "بازگردانی به پیش\u{200c}فرض",
    "بازخورد",
    "برون\u{200c}برد گزارش\u{200c}ها",
    "پاک کردن همه داده\u{200c}ها",
    "در حال بررسی به\u{200c}روزرسانی...",
    "نسخه {version} موجود است",
    "در حال دانلود به\u{200c}روزرسانی {version}...",
    "در حال دانلود به\u{200c}روزرسانی... {progress}",
    "برای به\u{200c}روزرسانی، دوباره راه\u{200c}اندازی کنید ({version})",
    "نمایش پنجره فعلی",
    "ZCodium",
    "باز کردن ZCodium",
    "خروج",
];

/// `desktopMenuMessages[locale]`: the messages of a locale, indexed by
/// `DesktopMenuMessageId as usize`.
pub fn desktop_menu_messages(
    locale: Locale,
) -> &'static [&'static str; DESKTOP_MENU_MESSAGE_COUNT] {
    match locale {
        Locale::ZhCn => &ZH_CN,
        Locale::EnUs => &EN_US,
        Locale::FaIr => &FA_IR,
    }
}

/// The message of an id in a locale.
pub fn get_desktop_menu_message(locale: Locale, id: DesktopMenuMessageId) -> &'static str {
    desktop_menu_messages(locale)[id as usize]
}

/// A placeholder value: `string | number`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DesktopMenuValue<'a> {
    /// A string.
    Text(&'a str),
    /// A number (formatted as `String(value)`).
    Number(f64),
}

/// The message with every `{key}` replaced, in the order the values are given.
pub fn format_desktop_menu_message(
    locale: Locale,
    id: DesktopMenuMessageId,
    values: Option<&[(&str, DesktopMenuValue<'_>)]>,
) -> String {
    let mut message = get_desktop_menu_message(locale, id).to_owned();
    let Some(values) = values else {
        return message;
    };
    for (key, value) in values {
        let text = match value {
            DesktopMenuValue::Text(text) => (*text).to_owned(),
            DesktopMenuValue::Number(number) => zc_json::number::to_js_string(*number),
        };
        message = message.replace(&format!("{{{key}}}"), &text);
    }
    message
}

#[cfg(test)]
mod tests {
    use ring::digest::{Context, SHA256};

    use super::*;

    // Pinned by lanes/q1/pin_menu.ts (rows 150, sha256 6625d12c...df60).
    #[test]
    fn tables_match_the_typescript_byte_for_byte() {
        let mut context = Context::new(&SHA256);
        let mut rows = 0;
        for locale in [Locale::ZhCn, Locale::EnUs, Locale::FaIr] {
            let tag = match locale {
                Locale::ZhCn => "zh-CN",
                Locale::EnUs => "en-US",
                Locale::FaIr => "fa-IR",
            };
            for id in DesktopMenuMessageId::ALL {
                let row = format!(
                    "{tag}\t{}\t{}\n",
                    id.as_str(),
                    get_desktop_menu_message(locale, *id)
                );
                context.update(row.as_bytes());
                rows += 1;
            }
        }
        assert_eq!(rows, 150);
        assert_eq!(
            zc_libs::codec::hex_encode(context.finish().as_ref()),
            "6625d12ca715ba1be90f3db1031f1100cdb926208b54e0f1a757d6cceba4df60"
        );
    }

    #[test]
    fn formats_placeholders() {
        assert_eq!(
            format_desktop_menu_message(
                Locale::EnUs,
                DesktopMenuMessageId::HelpDownloadingUpdateProgress,
                Some(&[("progress", DesktopMenuValue::Number(42.5))]),
            ),
            "Downloading update... 42.5"
        );
        assert_eq!(
            format_desktop_menu_message(
                Locale::ZhCn,
                DesktopMenuMessageId::AppQuit,
                Some(&[
                    ("appName", DesktopMenuValue::Text("Z")),
                    ("unused", DesktopMenuValue::Number(1.0))
                ]),
            ),
            "退出 Z"
        );
        assert_eq!(
            format_desktop_menu_message(Locale::FaIr, DesktopMenuMessageId::AppQuit, None),
            "خروج از {appName}"
        );
    }
}
