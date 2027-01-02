//! Right-click and power menus.

use super::*;

/// Shows a popup menu at a client point. Must be called with the state not borrowed.
pub(super) fn popup(hwnd: HWND, x_px: i32, y_px: i32, entries: Vec<PopoverEntry>) -> Option<usize> {
    let (theme, rtl) = with_state(|s| {
        // The frame loop stands still under the popup: show the selected row before it opens.
        s.render();
        (s.theme.clone(), s.lang.is_rtl())
    })?;
    let mut point = POINT { x: x_px, y: y_px };
    if !unsafe { ClientToScreen(hwnd, &mut point) }.as_bool() {
        return None;
    }
    IN_POPUP.set(true);
    let choice = show_glass_popover_themed_rtl(
        point.x,
        point.y,
        PopoverAnchor::AboveDock,
        &theme,
        rtl,
        entries,
    );
    IN_POPUP.set(false);
    force_foreground_window(hwnd);
    choice
}

pub(super) fn power_menu(hwnd: HWND, x_px: i32, y_px: i32) {
    let Some((show, lang, theme)) = with_state(|s| {
        s.render();
        (s.show_power, s.lang, s.theme.clone())
    }) else {
        return;
    };
    let mut point = POINT { x: x_px, y: y_px };
    if !unsafe { ClientToScreen(hwnd, &mut point) }.as_bool() {
        return;
    }
    IN_POPUP.set(true);
    let chosen = show(Some(point.x), Some(point.y), lang, &theme);
    IN_POPUP.set(false);
    if chosen {
        with_state(|st| {
            st.request_close();
            st.refresh();
        });
    } else {
        force_foreground_window(hwnd);
    }
}

/// Right click on a row of the side column.
pub(super) fn link_menu(hwnd: HWND, index: usize, x_px: i32, y_px: i32) {
    let Some(lang) = with_state(|s| s.lang) else {
        return;
    };
    let open = vec![PopoverEntry::Item {
        id: 1,
        label: lang.t("common.open_verb").into(),
        danger: false,
    }];
    if popup(hwnd, x_px, y_px, open).is_some() {
        with_state(|st| {
            st.activate_link(index);
            st.refresh();
        });
    }
}

/// The app of a menu and its row for the Dock.
struct DockRow {
    pins: DockPins,
    name: String,
    path: String,
    label: &'static str,
    done: &'static str,
}

impl DockRow {
    fn new(st: &StartState, name: &str, path: &str) -> Self {
        let pinned = (st.dock_pins.is_pinned)(path);
        Self {
            pins: st.dock_pins,
            name: name.to_string(),
            path: path.to_string(),
            label: st.lang.t(if pinned { "dock.unpin" } else { "lp.pin_dock" }),
            done: st.lang.t(if pinned {
                "sm.dock_unpinned_toast"
            } else {
                "sm.dock_pinned_toast"
            }),
        }
    }

    fn entry(&self, id: usize) -> PopoverEntry {
        PopoverEntry::Item {
            id,
            label: self.label.into(),
            danger: false,
        }
    }

    /// The Dock may be hidden behind Start, so Start says what happened.
    fn toggle(&self) {
        (self.pins.toggle)(&self.name, &self.path);
        with_state(|st| st.show_toast(self.done));
    }
}

pub(super) fn context_menu(hwnd: HWND, index: usize, x_px: i32, y_px: i32) {
    let Some((actions, dock)) = with_state(|s| {
        let Some((_, entry)) = s.entries.get(index) else {
            return (Vec::new(), None);
        };
        let dock = match entry {
            Entry::App(a) => Some(DockRow::new(s, &a.name, &a.launch_path)),
            _ => None,
        };
        (s.actions_for(entry), dock)
    }) else {
        return;
    };
    if actions.is_empty() {
        return;
    }
    let mut entries: Vec<_> = actions
        .iter()
        .enumerate()
        .map(|(i, (_, label))| PopoverEntry::Item {
            id: i + 1,
            label: (*label).into(),
            danger: false,
        })
        .collect();
    let dock_id = actions.len() + 1;
    entries.extend(dock.as_ref().map(|d| d.entry(dock_id)));
    let id = popup(hwnd, x_px, y_px, entries);
    if let Some(dock) = dock.filter(|_| id == Some(dock_id)) {
        dock.toggle();
    }
    let chosen = id.and_then(|id| actions.get(id.wrapping_sub(1)).copied());
    with_state(|st| {
        if let Some((action, _)) = chosen {
            st.activate(index, action);
        }
        st.render();
    });
}

pub(super) fn tab_app_menu(hwnd: HWND, x_px: i32, y_px: i32, group_idx: usize, app_idx: usize) {
    let Some((lang, dock)) = with_state(|st| {
        st.commit_rename();
        let page = st.prefs.active_page();
        let app = page.groups.get(group_idx).and_then(|g| g.apps.get(app_idx));
        (
            st.lang,
            app.map(|a| DockRow::new(st, &a.name, &a.launch_path)),
        )
    }) else {
        return;
    };
    let mut entries = vec![
        PopoverEntry::Item {
            id: 1,
            label: lang.t("common.open_verb").to_string(),
            danger: false,
        },
        PopoverEntry::Item {
            id: 2,
            label: lang.t("lp.run_admin").to_string(),
            danger: false,
        },
        PopoverEntry::Item {
            id: 3,
            label: lang.t("lp.open_location").to_string(),
            danger: false,
        },
        PopoverEntry::Item {
            id: 4,
            label: lang.t("start.unpin").to_string(),
            danger: false,
        },
    ];
    entries.extend(dock.as_ref().map(|d| d.entry(5)));
    let Some(chosen) = popup(hwnd, x_px, y_px, entries) else {
        return;
    };
    if let Some(dock) = dock.filter(|_| chosen == 5) {
        dock.toggle();
    }
    with_state(|st| {
        match chosen {
            1 => st.run_tab_app_action(group_idx, app_idx, Action::Open),
            2 => st.run_tab_app_action(group_idx, app_idx, Action::Admin),
            3 => st.run_tab_app_action(group_idx, app_idx, Action::Location),
            4 => st.remove_tab_app(group_idx, app_idx),
            _ => {}
        }
        st.refresh();
    });
}

/// Asks before a delete that takes pinned apps with it. Call with no state borrow held.
pub(super) fn confirm_delete(hwnd: HWND, label_key: &'static str, name: &str) -> bool {
    let Some((lang, theme)) = with_state(|s| {
        s.render();
        (s.lang, s.theme.clone())
    }) else {
        return false;
    };
    let label = lang.t(label_key);
    let title = if name.is_empty() {
        label.to_string()
    } else {
        format!("{label}: {name}")
    };
    IN_POPUP.set(true);
    let confirmed = show_macos_confirm_dialog(&ConfirmDialogOptions {
        icon: ConfirmDialogIcon::AppQuit,
        title: &title,
        message: lang.t("sm.delete_lost"),
        confirm_label: label,
        cancel_label: lang.t("common.cancel"),
        danger: true,
        rtl: lang.is_rtl(),
        theme: &theme,
    });
    IN_POPUP.set(false);
    force_foreground_window(hwnd);
    confirmed
}

pub(super) fn tab_menu(hwnd: HWND, x_px: i32, y_px: i32, group_idx: usize) {
    let Some(lang) = with_state(|st| {
        st.commit_rename();
        st.lang
    }) else {
        return;
    };
    let entries = vec![
        PopoverEntry::Item {
            id: 1,
            label: lang.t("sm.rename_tab").into(),
            danger: false,
        },
        PopoverEntry::Separator,
        PopoverEntry::Item {
            id: 2,
            label: lang.t("sm.delete_tab").into(),
            danger: true,
        },
    ];
    let Some(chosen) = popup(hwnd, x_px, y_px, entries) else {
        return;
    };
    if chosen == 2 {
        // `Some` only when the group holds apps: an empty one goes without a question.
        let lost = with_state(|st| {
            let group = st.prefs.active_page().groups.get(group_idx)?;
            (!group.apps.is_empty()).then(|| group.name.clone())
        })
        .flatten();
        if lost.is_some_and(|name| !confirm_delete(hwnd, "sm.delete_tab", &name)) {
            return;
        }
    }
    with_state(|st| {
        match chosen {
            1 => {
                if let Some(id) = st
                    .prefs
                    .active_page()
                    .groups
                    .get(group_idx)
                    .map(|g| g.id.clone())
                {
                    st.begin_rename_group(&id);
                }
            }
            2 => st.delete_tab_group(group_idx),
            _ => {}
        }
        st.refresh();
    });
}

pub(super) fn home_menu(hwnd: HWND, x_px: i32, y_px: i32) {
    let Some((lang, can_delete)) = with_state(|st| {
        st.commit_rename();
        (st.lang, st.prefs.pages.len() > 1)
    }) else {
        return;
    };
    let mut entries = vec![
        PopoverEntry::Item {
            id: 1,
            label: lang.t("sm.add_tab_group").into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: 2,
            label: lang.t("sm.add_page").into(),
            danger: false,
        },
    ];
    if can_delete {
        entries.push(PopoverEntry::Separator);
        entries.push(PopoverEntry::Item {
            id: 3,
            label: lang.t("sm.delete_page").into(),
            danger: true,
        });
    }
    let Some(chosen) = popup(hwnd, x_px, y_px, entries) else {
        return;
    };
    if chosen == 3 {
        let lost = with_state(|st| {
            let page = st.prefs.active_page();
            let has_apps =
                !page.pinned.is_empty() || page.groups.iter().any(|g| !g.apps.is_empty());
            has_apps.then(|| page.name.clone())
        })
        .flatten();
        if lost.is_some_and(|name| !confirm_delete(hwnd, "sm.delete_page", &name)) {
            return;
        }
    }
    with_state(|st| {
        match chosen {
            1 => st.add_tab_group(),
            2 => st.add_page_action(),
            3 => st.delete_page_action(),
            _ => {}
        }
        st.refresh();
    });
}
