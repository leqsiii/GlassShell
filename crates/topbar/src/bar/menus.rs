//! Menus of the Top Bar: app menus, the logo menu and right clicks.

use super::*;

/// Executes an authentic macOS dropdown menu for the active application.
/// Returns `true` if window visibility changed (e.g. window hidden to TopBar Tray).
pub(super) fn execute_preset_menu(
    cmd: PresetMenuCmd,
    exe_stem: &str,
    anchor_x_px: i32,
    anchor_y_px: i32,
    fg_hwnd: isize,
    media_source: &str,
    lang: UiLang,
    theme: &ThemeConfig,
) -> bool {
    let item = |id: usize, key: &'static str| PopoverEntry::Item {
        id,
        label: lang.t(key).into(),
        danger: false,
    };

    match cmd {
        PresetMenuCmd::BrowserFile => {
            let is_gecko = matches!(exe_stem, "firefox" | "zen" | "waterfox" | "librewolf");
            let entries = vec![
                item(1, "menu.new_tab"),
                item(2, "menu.new_window"),
                item(
                    3,
                    if is_gecko {
                        "menu.new_private_gecko"
                    } else {
                        "menu.new_private"
                    },
                ),
                PopoverEntry::Separator,
                item(4, "menu.reopen_tab"),
                item(5, "menu.save_page"),
                item(6, "menu.print"),
                PopoverEntry::Separator,
                item(7, "menu.close_tab"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'T' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'N' as u16),
                    3 => focus_and_send_shortcut(
                        fg_hwnd,
                        true,
                        true,
                        false,
                        if is_gecko { b'P' as u16 } else { b'N' as u16 },
                    ),
                    4 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'T' as u16),
                    5 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'S' as u16),
                    6 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'P' as u16),
                    7 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'W' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::BrowserEdit | PresetMenuCmd::GenericEdit => {
            let entries = vec![
                item(1, "menu.undo"),
                item(2, "menu.redo"),
                PopoverEntry::Separator,
                item(3, "menu.cut"),
                item(4, "menu.copy"),
                item(5, "menu.paste"),
                item(6, "menu.select_all"),
                PopoverEntry::Separator,
                item(7, "menu.find_dots"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'Z' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'Y' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'X' as u16),
                    4 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'C' as u16),
                    5 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'V' as u16),
                    6 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'A' as u16),
                    7 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'F' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::BrowserView => {
            let entries = vec![
                item(1, "menu.reload"),
                item(2, "menu.hard_reload"),
                PopoverEntry::Separator,
                item(3, "menu.zoom_in"),
                item(4, "menu.zoom_out"),
                item(5, "menu.actual_size"),
                PopoverEntry::Separator,
                item(6, "menu.devtools"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'R' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'R' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xBB),
                    4 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xBD),
                    5 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'0' as u16),
                    6 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'I' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::BrowserHistory => {
            let entries = vec![
                item(1, "menu.back"),
                item(2, "menu.forward"),
                PopoverEntry::Separator,
                item(3, "menu.show_history"),
                item(4, "menu.reopen_tab"),
                PopoverEntry::Separator,
                item(5, "menu.clear_browsing"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, false, false, true, 0x25),
                    2 => focus_and_send_shortcut(fg_hwnd, false, false, true, 0x27),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'H' as u16),
                    4 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'T' as u16),
                    5 => focus_and_send_shortcut(fg_hwnd, true, true, false, 0x2E),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::BrowserDownloads => {
            let entries = vec![
                item(1, "menu.browser_downloads"),
                item(2, "menu.open_downloads"),
                PopoverEntry::Separator,
                item(3, "menu.open_explorer"),
                item(4, "menu.reopen_tab"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'J' as u16),
                    2 => open_user_folder("Downloads"),
                    3 => WinXAction::FileExplorer.execute(),
                    4 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'T' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::BrowserBookmarks => {
            let entries = vec![
                item(1, "menu.bookmark_tab"),
                item(2, "menu.bookmark_mgr"),
                item(3, "menu.bookmarks_bar"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'D' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'O' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'B' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::CodeFile => {
            let entries = vec![
                item(1, "menu.new_file"),
                item(2, "menu.new_win_shift"),
                PopoverEntry::Separator,
                item(3, "menu.open_file"),
                item(4, "menu.save"),
                item(5, "menu.save_as"),
                PopoverEntry::Separator,
                item(6, "menu.close_editor"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'N' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'N' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'O' as u16),
                    4 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'S' as u16),
                    5 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'S' as u16),
                    6 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'W' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::CodeEdit => {
            let entries = vec![
                item(1, "menu.undo"),
                item(2, "menu.redo"),
                PopoverEntry::Separator,
                item(3, "menu.cut"),
                item(4, "menu.copy"),
                item(5, "menu.paste"),
                PopoverEntry::Separator,
                item(6, "menu.find"),
                item(7, "menu.replace"),
                item(8, "menu.find_workspace"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'Z' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'Y' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'X' as u16),
                    4 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'C' as u16),
                    5 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'V' as u16),
                    6 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'F' as u16),
                    7 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'H' as u16),
                    8 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'F' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::CodeSelection => {
            let entries = vec![
                item(1, "menu.select_all"),
                item(2, "menu.add_next_occ"),
                item(3, "menu.select_all_occ"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'A' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'D' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'L' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::CodeView => {
            let entries = vec![
                item(1, "menu.cmd_palette"),
                PopoverEntry::Separator,
                item(2, "menu.code_explorer"),
                item(3, "menu.code_search"),
                item(4, "menu.source_control"),
                item(5, "menu.toggle_sidebar"),
                PopoverEntry::Separator,
                item(6, "menu.zoom_in"),
                item(7, "menu.zoom_out"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'P' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'E' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'F' as u16),
                    4 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'G' as u16),
                    5 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'B' as u16),
                    6 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xBB),
                    7 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xBD),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::CodeGo => {
            let entries = vec![
                item(1, "menu.go_to_file"),
                item(2, "menu.go_to_symbol"),
                item(3, "menu.go_to_line"),
                item(4, "menu.problems_panel"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'P' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'O' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'G' as u16),
                    4 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'M' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::CodeTerminal => {
            let entries = vec![
                item(1, "menu.toggle_terminal"),
                item(2, "menu.new_terminal"),
                PopoverEntry::Separator,
                item(3, "menu.win_terminal"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xC0),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, 0xC0),
                    3 => WinXAction::PowerShell.execute(),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::ExplorerFile => {
            let entries = vec![
                item(1, "menu.new_finder_win"),
                item(2, "menu.new_folder"),
                PopoverEntry::Separator,
                item(3, "menu.open_terminal"),
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: 4,
                    label: lang.t("tb.empty_trash").into(),
                    danger: true,
                },
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => WinXAction::FileExplorer.execute(),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'N' as u16),
                    3 => WinXAction::PowerShell.execute(),
                    4 => {
                        let _ = empty_recycle_bin(false);
                        return true;
                    }
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::ExplorerEdit => {
            let entries = vec![
                item(1, "menu.undo"),
                PopoverEntry::Separator,
                item(2, "menu.cut"),
                item(3, "menu.copy"),
                item(4, "menu.paste"),
                item(5, "menu.select_all"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'Z' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'X' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'C' as u16),
                    4 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'V' as u16),
                    5 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'A' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::ExplorerView => {
            let entries = vec![
                item(1, "dock.control_panel"),
                item(2, "menu.win_settings_plain"),
                item(3, "display.settings"),
                PopoverEntry::Separator,
                item(4, "menu.refresh_f5"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => WinXAction::ControlPanel.execute(),
                    2 => WinXAction::WindowsSettings.execute(),
                    3 => WinXAction::DisplaySettings.execute(),
                    4 => focus_and_send_shortcut(fg_hwnd, false, false, false, 0x74),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::ExplorerGo => {
            let entries = vec![
                item(1, "menu.this_pc"),
                item(2, "dock.desktop"),
                item(3, "menu.downloads"),
                item(4, "menu.documents"),
                item(5, "menu.pictures"),
                PopoverEntry::Separator,
                item(6, "dock.task_manager"),
                item(7, "menu.run_cmd"),
                item(8, "menu.system_info"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => WinXAction::FileExplorer.execute(),
                    2 => open_user_folder("Desktop"),
                    3 => open_user_folder("Downloads"),
                    4 => open_user_folder("Documents"),
                    5 => open_user_folder("Pictures"),
                    6 => WinXAction::TaskManager.execute(),
                    7 => WinXAction::RunDialog.execute(),
                    8 => WinXAction::System.execute(),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::ExplorerWindow => {
            let entries = vec![
                item(1, "menu.min_all_win"),
                item(2, "menu.restore_hidden_tray"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => {
                        let _ = force_toggle_show_desktop();
                        return true;
                    }
                    2 => {
                        restore_all_hidden_tray_windows();
                        return true;
                    }
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::BrowserWindow => {
            let entries = vec![
                item(1, "menu.next_tab"),
                item(2, "menu.prev_tab"),
                PopoverEntry::Separator,
                item(3, "menu.snap_left"),
                item(4, "menu.snap_right"),
                item(5, "menu.min_win"),
                item(6, "tb.zoom_max"),
                PopoverEntry::Separator,
                item(7, "dock.hide_to_tray"),
                item(8, "menu.restore_hidden_tray"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0x09),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, 0x09),
                    3 => snap_window_left(fg_hwnd),
                    4 => snap_window_right(fg_hwnd),
                    5 => {
                        minimize_target_window(fg_hwnd);
                        return true;
                    }
                    6 => {
                        toggle_window_maximize_state(fg_hwnd);
                        return true;
                    }
                    7 => {
                        if hide_to_tray_or_say(fg_hwnd, lang) {
                            return true;
                        }
                    }
                    8 => {
                        restore_all_hidden_tray_windows();
                        return true;
                    }
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::CodeWindow | PresetMenuCmd::GenericWindow => {
            let entries = vec![
                item(1, "menu.min_win"),
                item(2, "tb.zoom_max"),
                PopoverEntry::Separator,
                item(3, "dock.hide_to_tray"),
                item(4, "menu.restore_hidden_tray"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => {
                        minimize_target_window(fg_hwnd);
                        return true;
                    }
                    2 => {
                        toggle_window_maximize_state(fg_hwnd);
                        return true;
                    }
                    3 => {
                        if hide_to_tray_or_say(fg_hwnd, lang) {
                            return true;
                        }
                    }
                    4 => {
                        restore_all_hidden_tray_windows();
                        return true;
                    }
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::ChatMain => {
            let entries = vec![
                item(1, "menu.search_chats"),
                item(2, "menu.find_in_chat"),
                PopoverEntry::Separator,
                item(3, "menu.settings_ctrl_comma"),
                item(4, "menu.emoji_picker"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'K' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'F' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xBC),
                    4 => open_emoji_picker(),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::ChatView => {
            let entries = vec![
                item(1, "menu.zoom_in"),
                item(2, "menu.zoom_out"),
                item(3, "menu.actual_size"),
                PopoverEntry::Separator,
                item(4, "menu.open_downloads"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xBB),
                    2 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xBD),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'0' as u16),
                    4 => open_user_folder("Downloads"),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::TermShell => {
            let entries = vec![
                item(1, "menu.new_tab_shift_t"),
                item(2, "menu.new_win_shift"),
                item(3, "menu.close_pane"),
                PopoverEntry::Separator,
                item(4, "menu.open_pwsh"),
                item(5, "dock.task_manager"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'T' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'N' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'W' as u16),
                    4 => WinXAction::PowerShell.execute(),
                    5 => WinXAction::TaskManager.execute(),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::TermEdit => {
            let entries = vec![
                item(1, "menu.copy_shift"),
                item(2, "menu.paste_shift"),
                item(3, "menu.find_shift"),
                PopoverEntry::Separator,
                item(4, "menu.clipboard_win_v"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'C' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'V' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'F' as u16),
                    4 => open_clipboard_history(),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::TermView => {
            let entries = vec![
                item(1, "menu.cmd_palette"),
                PopoverEntry::Separator,
                item(2, "menu.zoom_in"),
                item(3, "menu.zoom_out"),
                item(4, "menu.default_size"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'P' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xBB),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xBD),
                    4 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'0' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::FallbackExplorer => {
            let entries = vec![
                item(1, "menu.open_explorer"),
                PopoverEntry::Separator,
                item(2, "dock.desktop"),
                item(3, "menu.downloads"),
                item(4, "menu.documents"),
                item(5, "menu.pictures"),
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: 6,
                    label: lang.t("tb.empty_trash").into(),
                    danger: true,
                },
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => WinXAction::FileExplorer.execute(),
                    2 => open_user_folder("Desktop"),
                    3 => open_user_folder("Downloads"),
                    4 => open_user_folder("Documents"),
                    5 => open_user_folder("Pictures"),
                    6 => {
                        let _ = empty_recycle_bin(false);
                        return true;
                    }
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::FallbackTools => {
            let entries = vec![
                item(1, "menu.screenshot"),
                item(2, "menu.clipboard_win_v"),
                PopoverEntry::Separator,
                item(3, "menu.open_terminal"),
                item(4, "dock.task_manager"),
                item(5, "menu.run_cmd"),
                PopoverEntry::Separator,
                item(6, "menu.win_settings_plain"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => open_snipping_tool(),
                    2 => open_clipboard_history(),
                    3 => WinXAction::PowerShell.execute(),
                    4 => WinXAction::TaskManager.execute(),
                    5 => WinXAction::RunDialog.execute(),
                    6 => WinXAction::WindowsSettings.execute(),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::FallbackWindow => {
            let entries = vec![
                item(1, "menu.snap_left"),
                item(2, "menu.snap_right"),
                PopoverEntry::Separator,
                item(3, "menu.min_win"),
                item(4, "tb.zoom_max"),
                PopoverEntry::Separator,
                item(5, "dock.hide_to_tray"),
                item(6, "menu.restore_hidden_tray"),
                item(7, "menu.show_desktop"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => snap_window_left(fg_hwnd),
                    2 => snap_window_right(fg_hwnd),
                    3 => {
                        minimize_target_window(fg_hwnd);
                        return true;
                    }
                    4 => {
                        toggle_window_maximize_state(fg_hwnd);
                        return true;
                    }
                    5 => {
                        if hide_to_tray_or_say(fg_hwnd, lang) {
                            return true;
                        }
                    }
                    6 => {
                        restore_all_hidden_tray_windows();
                        return true;
                    }
                    7 => {
                        let _ = force_toggle_show_desktop();
                        return true;
                    }
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::GenericFile => {
            let entries = vec![
                item(1, "menu.new_ctrl_n"),
                item(2, "menu.open_ctrl_o"),
                item(3, "menu.save"),
                PopoverEntry::Separator,
                item(4, "menu.close_ctrl_w"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'N' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'O' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'S' as u16),
                    4 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'W' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::MediaPlayback => {
            let entries = vec![
                item(1, "ctx.play_pause"),
                item(2, "ctx.prev_track"),
                item(3, "ctx.next_track"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => {
                        control_media_session_async(media_source, MediaControlCmd::TogglePlayPause)
                    }
                    2 => control_media_session_async(media_source, MediaControlCmd::Previous),
                    3 => control_media_session_async(media_source, MediaControlCmd::Next),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::MediaPrev => {
            control_media_session_async(media_source, MediaControlCmd::Previous);
            false
        }
        PresetMenuCmd::MediaNext => {
            control_media_session_async(media_source, MediaControlCmd::Next);
            false
        }
    }
}

/// Opens the decoupled GlassShell System Logo Menu at a clean anchor (works even when TopBar is hidden/disabled!).
pub fn open_system_logo_menu() {
    let meta = TOPBAR.with(|c| {
        c.try_borrow().ok().and_then(|g| {
            let st = g.as_ref()?;
            let mon = glass_gfx::monitor_from_cursor();
            let s = mon.dpi / 96.0;
            let rtl = st.lang.is_rtl();
            let (ax, ay) = if st.config.topbar.enabled && !st.is_fullscreen_hidden {
                let x = if rtl {
                    st.bar_left_px() + st.screen_w_px - (18.0 * s).round() as i32
                } else {
                    st.bar_left_px() + (18.0 * s).round() as i32
                };
                (
                    x,
                    st.monitor_rect.top + dip_to_px(st.height_dip + TOPBAR_POPOVER_GAP_DIP, st.dpi),
                )
            } else {
                let x = if rtl {
                    mon.work_rect.right - (12.0 * s).round() as i32
                } else {
                    mon.work_rect.left + (12.0 * s).round() as i32
                };
                (x, mon.work_rect.top + (12.0 * s).round() as i32)
            };
            Some((ax, ay))
        })
    });
    let _popup_bounds_guard = active_bar_popup_bounds();
    if let Some((ax, ay)) = meta {
        open_system_logo_menu_at(ax, ay, false);
    } else {
        let cfg = AppConfig::load_or_create();
        let lang = detect_os_lang(&cfg.general.language);
        let mon = glass_gfx::monitor_from_cursor();
        let s = mon.dpi / 96.0;
        let ax = if lang.is_rtl() {
            mon.work_rect.right - (12.0 * s).round() as i32
        } else {
            mon.work_rect.left + (12.0 * s).round() as i32
        };
        let ay = mon.work_rect.top + (12.0 * s).round() as i32;
        open_system_logo_menu_at(ax, ay, false);
    }
}

pub(super) fn open_system_logo_menu_at(anchor_x_px: i32, anchor_y_px: i32, from_topbar: bool) {
    if LOGO_MENU_OPEN.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    let _logo_guard = LogoMenuOpenGuard;
    let mut preempted_l3 = false;
    let info = TOPBAR.with(|c| {
        c.try_borrow_mut().ok().and_then(|mut g| {
            let st = g.as_mut()?;
            if !from_topbar {
                preempted_l3 = st
                    .popover_mgr
                    .begin_open_exclusive(PopoverId::LogoMenu)
                    .is_some();
            }
            Some((st.lang, st.effective_theme(), st.config.topbar.enabled))
        })
    });
    if preempted_l3 {
        let _ = dismiss_active_modal();
    }
    let (lang, theme, topbar_enabled) = match info {
        Some(v) => v,
        None => {
            let cfg = AppConfig::load_or_create();
            (
                detect_os_lang(&cfg.general.language),
                ThemeConfig {
                    blur_enabled: cfg.effective_blur(is_energy_saver_effective()),
                    ..cfg.theme.clone()
                },
                cfg.topbar.enabled,
            )
        }
    };
    struct PopoverEndGuard(bool);
    impl Drop for PopoverEndGuard {
        fn drop(&mut self) {
            if self.0 {
                TOPBAR.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.popover_mgr.end_open(PopoverId::LogoMenu);
                        }
                    }
                });
            }
        }
    }
    let _pop_guard = PopoverEndGuard(!from_topbar);

    let toggle_tb_lbl = if topbar_enabled {
        lang.t("tb_cfg.disable_topbar")
    } else {
        lang.t("tb_cfg.enable_topbar")
    };
    let entries = vec![
        PopoverEntry::action(SYS_ABOUT, lang.t("tb.about_pc"), None, false, false),
        PopoverEntry::action(
            SYS_SETTINGS,
            lang.t("dock.settings_menu"),
            None,
            false,
            false,
        ),
        PopoverEntry::action(SYS_WIDGETS, lang.t("widgets.menu_open"), None, false, false),
        PopoverEntry::Separator,
        PopoverEntry::action(
            SYS_SPOTLIGHT,
            lang.t("common.search"),
            Some("Alt+Space"),
            false,
            false,
        ),
        PopoverEntry::action(
            SYS_RUN_DIALOG,
            lang.t("logo.run"),
            Some("Win+R"),
            false,
            false,
        ),
        PopoverEntry::action(
            SYS_TASKMGR,
            lang.t("dock.task_manager"),
            Some("Ctrl+Shift+Esc"),
            false,
            false,
        ),
        PopoverEntry::action(
            SYS_WIN_SETTINGS,
            lang.t("tb.win_settings_dots"),
            None,
            false,
            false,
        ),
        PopoverEntry::action(
            SYS_RECENT_ITEMS,
            lang.t("logo.recent_items"),
            None,
            false,
            false,
        ),
        PopoverEntry::Separator,
        PopoverEntry::action(
            SYS_POWER_MENU,
            format!("{}…", lang.t("power.title")),
            None,
            false,
            false,
        ),
        PopoverEntry::action(SYS_DISABLE_TOPBAR, toggle_tb_lbl, None, false, false),
        PopoverEntry::action(
            SYS_RESTART_APP,
            lang.t("dock.restart_app"),
            None,
            false,
            false,
        ),
        PopoverEntry::action(SYS_QUIT, lang.t("dock.quit_app"), None, false, true),
    ];
    let anchor = PopoverAnchor::BelowTopBar;
    if let Some(cmd) = show_glass_popover_themed_rtl(
        anchor_x_px,
        anchor_y_px,
        anchor,
        &theme,
        lang.is_rtl(),
        entries,
    ) {
        let cancel_lbl = lang.t("common.cancel");
        let confirm_action = |icon: ConfirmDialogIcon,
                              title: &str,
                              message: &str,
                              confirm_label: &str,
                              danger: bool|
         -> bool {
            show_macos_confirm_dialog(&ConfirmDialogOptions {
                icon,
                title,
                message,
                confirm_label,
                cancel_label: cancel_lbl,
                danger,
                rtl: lang.is_rtl(),
                theme: &theme,
            })
        };
        match cmd {
            SYS_WIN_SETTINGS => WinXAction::WindowsSettings.execute(),
            SYS_RUN_DIALOG => WinXAction::RunDialog.execute(),
            SYS_TASKMGR => WinXAction::TaskManager.execute(),
            SYS_POWER_MENU => {
                show_power_menu(Some(anchor_x_px), Some(anchor_y_px), lang, &theme);
            }
            SYS_RECENT_ITEMS => {
                let recent = list_recent_items(8);
                let sub_entries = if recent.is_empty() {
                    vec![PopoverEntry::Item {
                        id: 0,
                        label: lang.t("logo.no_recent").into(),
                        danger: false,
                    }]
                } else {
                    recent
                        .iter()
                        .enumerate()
                        .map(|(i, item)| PopoverEntry::Item {
                            id: i + 1,
                            label: item.name.clone(),
                            danger: false,
                        })
                        .collect()
                };
                if let Some(pick) = show_glass_popover_themed_rtl(
                    anchor_x_px,
                    anchor_y_px,
                    anchor,
                    &theme,
                    lang.is_rtl(),
                    sub_entries,
                ) {
                    if let Some(item) = pick.checked_sub(1).and_then(|idx| recent.get(idx)) {
                        open_recent_item(&item.path);
                    }
                }
            }
            SYS_RESTART_APP => {
                if confirm_action(
                    ConfirmDialogIcon::AppRestart,
                    lang.t("tb.restart_confirm_title"),
                    lang.t("tb.restart_confirm_body"),
                    lang.t("dock.restart_app"),
                    false,
                ) {
                    TOPBAR.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                (st.callback)(TopBarAction::RestartApp);
                            }
                        }
                    });
                }
            }
            SYS_QUIT => {
                if confirm_action(
                    ConfirmDialogIcon::AppQuit,
                    lang.t("tb.quit_confirm_title"),
                    lang.t("tb.quit_confirm_body"),
                    lang.t("dock.quit_app"),
                    true,
                ) {
                    TOPBAR.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                (st.callback)(TopBarAction::Quit);
                            }
                        }
                    });
                }
            }
            _ => TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        match cmd {
                            SYS_ABOUT => (st.callback)(TopBarAction::OpenAbout),
                            SYS_SETTINGS => (st.callback)(TopBarAction::OpenSettings),
                            SYS_DISABLE_TOPBAR => {
                                st.config.topbar.enabled = !st.config.topbar.enabled;
                                let cfg = st.config.clone();
                                st.apply_config(cfg.clone());
                                (st.callback)(TopBarAction::ConfigChanged(cfg));
                            }
                            SYS_WIDGETS => (st.callback)(TopBarAction::OpenWidgetGallery),
                            SYS_SPOTLIGHT => (st.callback)(TopBarAction::OpenSpotlight),
                            SYS_RELOAD_UI => {
                                let fresh = AppConfig::load_or_create();
                                st.apply_config(fresh.clone());
                                (st.callback)(TopBarAction::ConfigChanged(fresh));
                            }
                            _ => {}
                        }
                    }
                }
            }),
        }
    }
}

pub(super) fn run_context_menu(
    anchor_x_px: i32,
    anchor_y_px: i32,
    theme: &ThemeConfig,
    entries: Vec<PopoverEntry>,
) -> Option<usize> {
    let _popup_bounds_guard = active_bar_popup_bounds();
    let _guard = ActiveZoneGuard {
        clear_rect: false,
        popover_id: Some(PopoverId::ContextMenu),
    };
    let rtl = TOPBAR.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                st.popover_mgr.begin_open(PopoverId::ContextMenu);
                return st.lang.is_rtl();
            }
        }
        false
    });
    show_glass_popover_themed_rtl(
        anchor_x_px,
        anchor_y_px,
        PopoverAnchor::BelowTopBar,
        theme,
        rtl,
        entries,
    )
}

pub(super) fn handle_topbar_rclick_safe(x_px: i32) {
    let _popup_bounds_guard = active_bar_popup_bounds();
    hide_tray_tooltip();
    let screen_x_px = TOPBAR.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.bar_left_px() + x_px))
            .unwrap_or(x_px)
    });
    // Collapse any open Notch on right-click so TopBar context menus never overlap it.
    let mut collapsed_notch = false;
    TOPBAR.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                if st.notch.is_open_or_pending() {
                    st.notch.snap_collapsed();
                    st.sync_notch_geometry();
                    st.render();
                    collapsed_notch = true;
                }
            }
        }
    });
    let _ = collapsed_notch;
    // Right-clicking a System Tray icon dispatches the app's REAL native Windows tray context menu!
    // (Hold Shift + Right-Click to toggle "Hide under Arrow" / "Always Show in TopBar".)
    if let Some((key, ay, lang, theme)) = hit_topbar_tray_icon(x_px) {
        let shift_held = unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 };
        if shift_held {
            let is_promoted = TOPBAR.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| {
                        g.as_ref().and_then(|s| {
                            s.telemetry
                                .tray_icons
                                .iter()
                                .find(|it| it.key == key)
                                .map(|it| it.is_promoted)
                        })
                    })
                    .unwrap_or(true)
            });
            let toggle_label = if is_promoted {
                lang.t("tray.hide_under_arrow")
            } else {
                lang.t("tray.always_show")
            };
            let entries = vec![
                PopoverEntry::Item {
                    id: 1,
                    label: toggle_label.into(),
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: 2,
                    label: lang.t("tray.manage_icons").into(),
                    danger: false,
                },
            ];
            match run_context_menu(screen_x_px, ay, &theme, entries) {
                Some(1) => {
                    set_topbar_tray_pin_state(key, !is_promoted);
                }
                Some(2) => {
                    let all_icons = TOPBAR.with(|c| {
                        c.try_borrow()
                            .ok()
                            .and_then(|g| {
                                g.as_ref().map(|s| {
                                    s.telemetry
                                        .tray_icons
                                        .iter()
                                        .filter(|it| !it.is_hidden)
                                        .cloned()
                                        .collect::<Vec<_>>()
                                })
                            })
                            .unwrap_or_default()
                    });
                    let dispatcher = Box::new(
                        |k: TrayIconKey, ev: TrayMouseEvent, sx: i32, sy: i32, rect: [i32; 4]| {
                            TOPBAR.with(|c2| {
                                if let Ok(g2) = c2.try_borrow() {
                                    if let Some(s2) = g2.as_ref() {
                                        if rect != [0, 0, 0, 0] {
                                            s2.tray_mirror.set_single_icon_rect(k, rect);
                                        }
                                        s2.tray_mirror.dispatch_mouse_event(k, ev, sx, sy);
                                    }
                                }
                            });
                        },
                    );
                    if let FlyoutOutcome::PinTrayIcon { key: pk } =
                        show_tray_flyout(screen_x_px, ay, all_icons, lang, &theme, dispatcher)
                    {
                        set_topbar_tray_pin_state(pk, true);
                    }
                }
                _ => {}
            }
        } else {
            let (sx, sy) = current_cursor_screen_pos(screen_x_px, ay);
            TOPBAR.with(|c| {
                if let Ok(guard) = c.try_borrow() {
                    if let Some(st) = guard.as_ref() {
                        st.tray_mirror
                            .dispatch_mouse_event(key, TrayMouseEvent::RightUp, sx, sy);
                    }
                }
            });
        }
        return;
    }

    let info = TOPBAR.with(|c| {
        let Ok(guard) = c.try_borrow() else {
            return None;
        };
        let st = guard.as_ref()?;
        let x_dip = x_px as f32 * 96.0 / st.dpi;
        let hit_kind = st
            .zones
            .iter()
            .find(|z| x_dip >= z.left && x_dip <= z.right)
            .map(|z| z.kind.clone());
        Some((
            hit_kind,
            st.bar_left_px() + x_px,
            st.monitor_rect.top + dip_to_px(st.height_dip + TOPBAR_POPOVER_GAP_DIP, st.dpi),
            st.effective_theme(),
            st.lang,
            st.telemetry.wifi_on,
            st.telemetry.bt_on,
            st.telemetry.muted,
            st.telemetry.mic_muted,
            st.config.powertools.awake,
            st.modules_cfg.is_clock_centered(),
            st.config.topbar.show_system_tray,
        ))
    });

    let Some((
        hit_kind,
        screen_x_px,
        anchor_y_px,
        theme,
        lang,
        wifi_on,
        bt_on,
        muted,
        mic_muted,
        awake_now,
        clock_centered,
        show_tray,
    )) = info
    else {
        return;
    };
    let x_px = screen_x_px;

    // Contextual quick right-click menus for TopBar system/status widgets
    match hit_kind {
        Some(HitZoneKind::SystemLogo) => {
            show_power_menu(Some(x_px), Some(anchor_y_px), lang, &theme);
            return;
        }
        Some(HitZoneKind::Volume) => {
            let devices = list_audio_output_devices();
            let mut entries = Vec::new();
            for (idx, dev) in devices.iter().take(6).enumerate() {
                entries.push(PopoverEntry::action(
                    100 + idx,
                    dev.name.as_str(),
                    None,
                    dev.is_default,
                    false,
                ));
            }
            if !entries.is_empty() {
                entries.push(PopoverEntry::Separator);
            }
            entries.push(PopoverEntry::action(
                1,
                lang.t("ctx.toggle_mute"),
                None,
                muted,
                false,
            ));
            entries.push(PopoverEntry::Item {
                id: 2,
                label: lang.t("ctx.sound_settings").into(),
                danger: false,
            });
            entries.push(PopoverEntry::Separator);
            entries.push(PopoverEntry::Item {
                id: TOP_EDIT_MODULES,
                label: lang.t("topbar.edit_modules").into(),
                danger: false,
            });
            if let Some(cmd) = run_context_menu(x_px, anchor_y_px, &theme, entries) {
                match cmd {
                    1 => {
                        toggle_master_mute();
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(s) = g.as_mut() {
                                    s.refresh_telemetry(true, false);
                                }
                            }
                        });
                    }
                    2 => WinXAction::SoundSettings.execute(),
                    TOP_EDIT_MODULES => TOPBAR.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(s) = g.as_mut() {
                                s.edit_modules();
                            }
                        }
                    }),
                    idx_id if idx_id >= 100 => {
                        if let Some(dev) = devices.get(idx_id - 100) {
                            let _ = set_default_audio_output_device(&dev.id);
                            TOPBAR.with(|c| {
                                if let Ok(mut g) = c.try_borrow_mut() {
                                    if let Some(s) = g.as_mut() {
                                        s.refresh_telemetry(true, false);
                                    }
                                }
                            });
                        }
                    }
                    _ => {}
                }
            }
            return;
        }
        Some(HitZoneKind::Wifi) => {
            let entries = vec![
                PopoverEntry::Item {
                    id: 1,
                    label: format!(
                        "{} ({})",
                        lang.t("ctx.toggle_wifi"),
                        if wifi_on {
                            lang.t("common.on")
                        } else {
                            lang.t("common.off")
                        }
                    ),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: 2,
                    label: lang.t("ctx.network_settings").into(),
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: TOP_EDIT_MODULES,
                    label: lang.t("topbar.edit_modules").into(),
                    danger: false,
                },
            ];
            if let Some(cmd) = run_context_menu(x_px, anchor_y_px, &theme, entries) {
                match cmd {
                    1 => {
                        let _ = set_wifi_radio_enabled(!wifi_on);
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(s) = g.as_mut() {
                                    s.refresh_telemetry(true, false);
                                }
                            }
                        });
                    }
                    2 => WinXAction::WifiSettings.execute(),
                    TOP_EDIT_MODULES => TOPBAR.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(s) = g.as_mut() {
                                s.edit_modules();
                            }
                        }
                    }),
                    _ => {}
                }
            }
            return;
        }
        Some(HitZoneKind::Bluetooth) => {
            let entries = vec![
                PopoverEntry::Item {
                    id: 1,
                    label: format!(
                        "{} ({})",
                        lang.t("ctx.toggle_bt"),
                        if bt_on {
                            lang.t("common.on")
                        } else {
                            lang.t("common.off")
                        }
                    ),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: 2,
                    label: lang.t("ctx.bluetooth_settings").into(),
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: TOP_EDIT_MODULES,
                    label: lang.t("topbar.edit_modules").into(),
                    danger: false,
                },
            ];
            if let Some(cmd) = run_context_menu(x_px, anchor_y_px, &theme, entries) {
                match cmd {
                    1 => {
                        let _ = set_bluetooth_radio_enabled(!bt_on);
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(s) = g.as_mut() {
                                    s.refresh_telemetry(true, false);
                                }
                            }
                        });
                    }
                    2 => WinXAction::BluetoothSettings.execute(),
                    TOP_EDIT_MODULES => TOPBAR.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(s) = g.as_mut() {
                                s.edit_modules();
                            }
                        }
                    }),
                    _ => {}
                }
            }
            return;
        }
        Some(HitZoneKind::Microphone) => {
            let entries = vec![
                PopoverEntry::Item {
                    id: 1,
                    label: if mic_muted {
                        format!("✓  {}", lang.t("ctx.toggle_mic_mute"))
                    } else {
                        lang.t("ctx.toggle_mic_mute").to_string()
                    },
                    danger: false,
                },
                PopoverEntry::Item {
                    id: 2,
                    label: lang.t("ctx.sound_settings").into(),
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: TOP_EDIT_MODULES,
                    label: lang.t("topbar.edit_modules").into(),
                    danger: false,
                },
            ];
            if let Some(cmd) = run_context_menu(x_px, anchor_y_px, &theme, entries) {
                match cmd {
                    1 => {
                        toggle_master_mic_mute();
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(s) = g.as_mut() {
                                    s.refresh_telemetry(true, false);
                                }
                            }
                        });
                    }
                    2 => WinXAction::SoundSettings.execute(),
                    TOP_EDIT_MODULES => TOPBAR.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(s) = g.as_mut() {
                                s.edit_modules();
                            }
                        }
                    }),
                    _ => {}
                }
            }
            return;
        }
        Some(HitZoneKind::Battery) => {
            let entries = vec![
                PopoverEntry::Item {
                    id: 1,
                    label: if awake_now {
                        lang.t("awake.disable").into()
                    } else {
                        lang.t("awake.enable").into()
                    },
                    danger: false,
                },
                PopoverEntry::Item {
                    id: 2,
                    label: lang.t("ctx.battery_settings").into(),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: 3,
                    label: lang.t("ctx.power_settings").into(),
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: TOP_EDIT_MODULES,
                    label: lang.t("topbar.edit_modules").into(),
                    danger: false,
                },
            ];
            if let Some(cmd) = run_context_menu(x_px, anchor_y_px, &theme, entries) {
                match cmd {
                    1 => TOPBAR.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(s) = g.as_mut() {
                                s.config.powertools.awake = !s.config.powertools.awake;
                                let cfg = s.config.clone();
                                s.refresh_telemetry(true, false);
                                (s.callback)(TopBarAction::ConfigChanged(cfg));
                            }
                        }
                    }),
                    2 => TOPBAR.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(s) = g.as_mut() {
                                (s.callback)(TopBarAction::OpenBatterySettings);
                            }
                        }
                    }),
                    3 => open_battery_settings(),
                    TOP_EDIT_MODULES => TOPBAR.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(s) = g.as_mut() {
                                s.edit_modules();
                            }
                        }
                    }),
                    _ => {}
                }
            }
            return;
        }
        Some(HitZoneKind::KeepAwake) => {
            let entries = vec![
                PopoverEntry::Item {
                    id: 1,
                    label: if awake_now {
                        lang.t("awake.disable").into()
                    } else {
                        lang.t("awake.enable").into()
                    },
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: TOP_EDIT_MODULES,
                    label: lang.t("topbar.edit_modules").into(),
                    danger: false,
                },
            ];
            if let Some(cmd) = run_context_menu(x_px, anchor_y_px, &theme, entries) {
                TOPBAR.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(s) = g.as_mut() {
                            match cmd {
                                1 => {
                                    s.config.powertools.awake = !s.config.powertools.awake;
                                    let cfg = s.config.clone();
                                    s.refresh_telemetry(true, false);
                                    (s.callback)(TopBarAction::ConfigChanged(cfg));
                                }
                                TOP_EDIT_MODULES => s.edit_modules(),
                                _ => {}
                            }
                        }
                    }
                });
            }
            return;
        }
        Some(HitZoneKind::TrayOverflow) => {
            type TrayMenuState = (bool, bool, Vec<TrayAppIcon>, Vec<TrayAppIcon>);
            let (tray_expanded, inline, all_tray, overflow_icons): TrayMenuState =
                TOPBAR.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| {
                            g.as_ref().map(|s| {
                                (
                                    s.tray_expanded,
                                    s.tray_fits_inline || s.tray_expanded,
                                    s.telemetry
                                        .tray_icons
                                        .iter()
                                        .filter(|it| !it.is_hidden)
                                        .cloned()
                                        .collect(),
                                    s.telemetry
                                        .tray_icons
                                        .iter()
                                        .filter(|it| s.is_under_tray_arrow(it))
                                        .cloned()
                                        .collect(),
                                )
                            })
                        })
                        .unwrap_or((false, true, Vec::new(), Vec::new()))
                });
            let mut entries = vec![
                PopoverEntry::Item {
                    id: 1,
                    label: if tray_expanded {
                        lang.t("tray.collapse_hidden")
                    } else {
                        lang.t("tray.expand_hidden")
                    }
                    .into(),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: 2,
                    label: lang.t("tray.manage_icons").into(),
                    danger: false,
                },
            ];
            if !all_tray.is_empty() {
                entries.push(PopoverEntry::Separator);
                for (i, item) in all_tray.iter().take(12).enumerate() {
                    let title = if !item.name.trim().is_empty() {
                        item.name.trim()
                    } else if !item.tooltip.trim().is_empty() {
                        item.tooltip.trim()
                    } else {
                        "App"
                    };
                    let state_tag = if item.is_promoted {
                        lang.t("tray.section_always_visible")
                    } else {
                        lang.t("tray.section_under_arrow")
                    };
                    entries.push(PopoverEntry::action(
                        100 + i,
                        format!("{title}  ·  {state_tag}"),
                        None,
                        item.is_promoted,
                        false,
                    ));
                }
            }
            if let Some(cmd) = run_context_menu(x_px, anchor_y_px, &theme, entries) {
                match cmd {
                    1 if inline => {
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(s) = g.as_mut() {
                                    s.toggle_tray_expanded();
                                }
                            }
                        });
                    }
                    1 | 2 => {
                        let dispatcher = Box::new(
                            |key: TrayIconKey,
                             ev: TrayMouseEvent,
                             sx: i32,
                             sy: i32,
                             rect: [i32; 4]| {
                                TOPBAR.with(|c2| {
                                    if let Ok(g2) = c2.try_borrow() {
                                        if let Some(s2) = g2.as_ref() {
                                            if rect != [0, 0, 0, 0] {
                                                s2.tray_mirror.set_single_icon_rect(key, rect);
                                            }
                                            s2.tray_mirror.dispatch_mouse_event(key, ev, sx, sy);
                                        }
                                    }
                                });
                            },
                        );
                        match show_tray_flyout(
                            x_px,
                            anchor_y_px,
                            overflow_icons,
                            lang,
                            &theme,
                            dispatcher,
                        ) {
                            FlyoutOutcome::TrayRightClick {
                                key,
                                screen_x,
                                screen_y,
                                icon_rect,
                            } => {
                                TOPBAR.with(|c2| {
                                    if let Ok(g2) = c2.try_borrow() {
                                        if let Some(s2) = g2.as_ref() {
                                            s2.tray_mirror.dispatch_right_click_sequence(
                                                key, screen_x, screen_y, icon_rect,
                                            );
                                        }
                                    }
                                });
                            }
                            FlyoutOutcome::PinTrayIcon { key } => {
                                set_topbar_tray_pin_state(key, true);
                            }
                            FlyoutOutcome::HiddenShelfChanged => {
                                TOPBAR.with(|c2| {
                                    if let Ok(mut g2) = c2.try_borrow_mut() {
                                        if let Some(s2) = g2.as_mut() {
                                            s2.refresh_telemetry(true, false);
                                            (s2.callback)(TopBarAction::WindowsChanged);
                                        }
                                    }
                                });
                            }
                            _ => {}
                        }
                    }
                    idx_id if idx_id >= 100 => {
                        if let Some(item) = all_tray.get(idx_id - 100) {
                            let next_promoted = !item.is_promoted;
                            set_topbar_tray_pin_state(item.key, next_promoted);
                            let toast_msg = if next_promoted {
                                lang.t("tray.always_show")
                            } else {
                                lang.t("tray.hide_under_arrow")
                            };
                            let _ = emit_system_status(StatusNoticePayload {
                                kind: StatusEventKind::System,
                                title: toast_msg,
                                subtitle: "",
                                dwell_ms: 1_900,
                                theme: &theme,
                                rtl: lang.is_rtl(),
                                suppressed: false,
                            });
                        }
                    }
                    _ => {}
                }
            }
            return;
        }
        Some(
            HitZoneKind::MediaPopup
            | HitZoneKind::MediaPrev
            | HitZoneKind::MediaPlayPause
            | HitZoneKind::MediaNext,
        ) => {
            let entries = vec![
                PopoverEntry::Item {
                    id: 1,
                    label: lang.t("ctx.play_pause").into(),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: 2,
                    label: lang.t("ctx.prev_track").into(),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: 3,
                    label: lang.t("ctx.next_track").into(),
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: TOP_EDIT_MODULES,
                    label: lang.t("topbar.edit_modules").into(),
                    danger: false,
                },
            ];
            if let Some(cmd) = run_context_menu(x_px, anchor_y_px, &theme, entries) {
                match cmd {
                    1 => control_media_session_async("", MediaControlCmd::TogglePlayPause),
                    2 => control_media_session_async("", MediaControlCmd::Previous),
                    3 => control_media_session_async("", MediaControlCmd::Next),
                    TOP_EDIT_MODULES => TOPBAR.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(s) = g.as_mut() {
                                s.edit_modules();
                            }
                        }
                    }),
                    _ => {}
                }
            }
            return;
        }
        _ => {}
    }

    let dark_mode = theme.dark_mode;

    // Empty TopBar background menu: logical groups (Top Bar -> Desktop & Appearance -> Quick Access -> GlassShell)
    let mut entries = vec![
        PopoverEntry::Item {
            id: TOP_CUSTOMIZE_TOPBAR,
            label: lang.t("topbar.arrange_icons").into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: TOP_TOGGLE_CLOCK_POS,
            label: if clock_centered {
                lang.t("tb.clock_right")
            } else {
                lang.t("tb_cfg.center_clock")
            }
            .into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: TOP_EDIT_MODULES,
            label: lang.t("topbar.topbar_settings").into(),
            danger: false,
        },
        PopoverEntry::Separator,
        PopoverEntry::Item {
            id: SYS_WIDGETS,
            label: lang.t("widgets.menu_open").into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: TOP_TOGGLE_THEME,
            label: if dark_mode {
                lang.t("tb.switch_light")
            } else {
                lang.t("tb.switch_dark")
            }
            .into(),
            danger: false,
        },
    ];
    if show_tray {
        entries.push(PopoverEntry::Item {
            id: TOP_OPEN_TRAY_OVERFLOW,
            label: lang.t("tb.hidden_tray_title").into(),
            danger: false,
        });
    }
    entries.extend([
        PopoverEntry::Separator,
        PopoverEntry::Item {
            id: SYS_SPOTLIGHT,
            label: lang.t("dock.spotlight_menu").into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: SYS_TASKMGR,
            label: lang.t("dock.task_manager").into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: SYS_POWER_MENU,
            label: format!("{}…", lang.t("power.title")),
            danger: false,
        },
        PopoverEntry::Separator,
        PopoverEntry::Item {
            id: SYS_SETTINGS,
            label: lang.t("dock.settings_menu").into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: SYS_DISABLE_TOPBAR,
            label: lang.t("tb_cfg.disable_topbar").into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: SYS_RESTART_APP,
            label: lang.t("dock.restart_app").into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: SYS_QUIT,
            label: lang.t("dock.quit_app").into(),
            danger: true,
        },
    ]);

    if let Some(cmd) = run_context_menu(x_px, anchor_y_px, &theme, entries) {
        match cmd {
            SYS_TASKMGR => WinXAction::TaskManager.execute(),
            SYS_POWER_MENU => {
                show_power_menu(Some(x_px), Some(anchor_y_px), lang, &theme);
            }
            TOP_OPEN_TRAY_OVERFLOW => {
                let overflow_icons: Vec<TrayAppIcon> = TOPBAR.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| {
                            g.as_ref().map(|st| {
                                st.telemetry
                                    .tray_icons
                                    .iter()
                                    .filter(|it| st.is_under_tray_arrow(it))
                                    .cloned()
                                    .collect()
                            })
                        })
                        .unwrap_or_default()
                });
                let dispatcher = Box::new(
                    |key: TrayIconKey, ev: TrayMouseEvent, sx: i32, sy: i32, rect: [i32; 4]| {
                        TOPBAR.with(|c2| {
                            if let Ok(guard2) = c2.try_borrow() {
                                if let Some(st2) = guard2.as_ref() {
                                    if rect != [0, 0, 0, 0] {
                                        st2.tray_mirror.set_single_icon_rect(key, rect);
                                    }
                                    st2.tray_mirror.dispatch_mouse_event(key, ev, sx, sy);
                                }
                            }
                        });
                    },
                );
                let out =
                    show_tray_flyout(x_px, anchor_y_px, overflow_icons, lang, &theme, dispatcher);
                let mut cb_action: Option<TopBarAction> = None;
                match out {
                    FlyoutOutcome::TrayRightClick {
                        key,
                        screen_x,
                        screen_y,
                        icon_rect,
                    } => {
                        TOPBAR.with(|c2| {
                            if let Ok(g2) = c2.try_borrow() {
                                if let Some(s2) = g2.as_ref() {
                                    s2.tray_mirror.dispatch_right_click_sequence(
                                        key, screen_x, screen_y, icon_rect,
                                    );
                                }
                            }
                        });
                    }
                    FlyoutOutcome::PinTrayIcon { key } => {
                        set_topbar_tray_pin_state(key, true);
                    }
                    FlyoutOutcome::HiddenShelfChanged => {
                        TOPBAR.with(|c2| {
                            if let Ok(mut g2) = c2.try_borrow_mut() {
                                if let Some(s2) = g2.as_mut() {
                                    s2.refresh_telemetry(true, false);
                                    cb_action = Some(TopBarAction::WindowsChanged);
                                }
                            }
                        });
                    }
                    _ => {}
                }
                if let Some(action) = cb_action {
                    invoke_topbar_callback_unlocked(action);
                }
            }
            _ => {
                // Mutate state under `TOPBAR`, drop borrow, THEN invoke `callback` (zero RefCell re-entrancy!).
                let mut enter_edit = false;
                let mut pending_action: Option<TopBarAction> = None;
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            match cmd {
                                TOP_CUSTOMIZE_TOPBAR => enter_edit = true,
                                TOP_EDIT_MODULES => {
                                    pending_action = Some(TopBarAction::OpenTopBarSettings);
                                }
                                SYS_SETTINGS => {
                                    pending_action = Some(TopBarAction::OpenSettings);
                                }
                                SYS_DISABLE_TOPBAR => {
                                    st.config.topbar.enabled = !st.config.topbar.enabled;
                                    let cfg = st.config.clone();
                                    st.apply_config(cfg.clone());
                                    pending_action = Some(TopBarAction::ConfigChanged(cfg));
                                }
                                SYS_SPOTLIGHT => {
                                    pending_action = Some(TopBarAction::OpenSpotlight);
                                }
                                SYS_WIDGETS => {
                                    pending_action = Some(TopBarAction::OpenWidgetGallery);
                                }
                                SYS_EXPORT => {
                                    pending_action = Some(TopBarAction::ExportBackup);
                                }
                                SYS_IMPORT => {
                                    pending_action = Some(TopBarAction::ImportBackup);
                                }
                                SYS_RESTART_APP => {
                                    pending_action = Some(TopBarAction::RestartApp);
                                }
                                SYS_QUIT => pending_action = Some(TopBarAction::Quit),
                                TOP_TOGGLE_THEME => {
                                    pending_action = Some(TopBarAction::ToggleTheme);
                                }
                                TOP_TOGGLE_CLOCK_POS => {
                                    st.config.topbar.clock_centered =
                                        !st.config.topbar.clock_centered;
                                    st.modules_cfg
                                        .sync_clock_centered(st.config.topbar.clock_centered);
                                    let _ = st.modules_cfg.save_for_screen(st.screen_index());
                                    let cfg = st.config.clone();
                                    st.refresh_telemetry(true, false);
                                    pending_action = Some(TopBarAction::ConfigChanged(cfg));
                                }
                                TOP_TOGGLE_DESKTOP_STRIP => {
                                    st.config.topbar.show_desktop_strip =
                                        !st.config.topbar.show_desktop_strip;
                                    let cfg = st.config.clone();
                                    st.refresh_telemetry(true, false);
                                    pending_action = Some(TopBarAction::ConfigChanged(cfg));
                                }
                                TOP_TOGGLE_ADAPTIVE => {
                                    st.config.topbar.adaptive_color =
                                        !st.config.topbar.adaptive_color;
                                    let cfg = st.config.clone();
                                    st.refresh_telemetry(true, false);
                                    pending_action = Some(TopBarAction::ConfigChanged(cfg));
                                }
                                TOP_TOGGLE_ADAPTIVE_SOLID => {
                                    st.config.topbar.adaptive_disable_glass =
                                        !st.config.topbar.adaptive_disable_glass;
                                    let cfg = st.config.clone();
                                    st.refresh_telemetry(true, false);
                                    pending_action = Some(TopBarAction::ConfigChanged(cfg));
                                }
                                TOP_TOGGLE_MEDIA_BAR => {
                                    st.config.media.show_in_topbar =
                                        !st.config.media.show_in_topbar;
                                    let next_mode = if st.config.media.show_in_topbar {
                                        ModuleVisibility::Contextual
                                    } else {
                                        ModuleVisibility::Hidden
                                    };
                                    st.modules_cfg
                                        .set_mode(TopBarModuleId::MediaPlayer.as_str(), next_mode);
                                    let _ = st.modules_cfg.save_for_screen(st.screen_index());
                                    let cfg = st.config.clone();
                                    st.refresh_telemetry(true, false);
                                    pending_action = Some(TopBarAction::ConfigChanged(cfg));
                                }
                                TOP_TOGGLE_GLOBAL_MENU => {
                                    st.config.topbar.show_global_menu =
                                        !st.config.topbar.show_global_menu;
                                    let cfg = st.config.clone();
                                    st.refresh_telemetry(true, true);
                                    pending_action = Some(TopBarAction::ConfigChanged(cfg));
                                }
                                TOP_TOGGLE_TRAY => {
                                    st.config.topbar.show_system_tray =
                                        !st.config.topbar.show_system_tray;
                                    let next_mode = if st.config.topbar.show_system_tray {
                                        ModuleVisibility::Contextual
                                    } else {
                                        ModuleVisibility::Hidden
                                    };
                                    st.modules_cfg
                                        .set_mode(TopBarModuleId::SystemTray.as_str(), next_mode);
                                    let _ = st.modules_cfg.save_for_screen(st.screen_index());
                                    let cfg = st.config.clone();
                                    st.refresh_telemetry(true, false);
                                    pending_action = Some(TopBarAction::ConfigChanged(cfg));
                                }
                                _ => {}
                            }
                        }
                    }
                });
                if enter_edit {
                    TOPBAR.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.enter_edit_mode();
                            }
                        }
                    });
                }
                if let Some(action) = pending_action {
                    invoke_topbar_callback_unlocked(action);
                }
            }
        }
    }
}
