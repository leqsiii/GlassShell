//! Persistent Start Menu preferences (`Data/Config/startmenu.json`).
//!
//! The file is user-editable and therefore treated as untrusted input: every loaded field is
//! length-clamped, control characters are stripped, duplicates are dropped and lists are capped
//! so a malformed file can never exhaust memory or inject terminal control sequences.
//!
//! Schema v1 stores manual pages; each page owns its pinned apps, tab groups and active tab.

use crate::config::AppConfig;
use crate::json::{parse_json, to_json_string_pretty, JsonValue};
use crate::logging::log_msg;
use crate::paths;
use crate::LogLevel;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

pub const START_MENU_SCHEMA_VERSION: u32 = 1;
pub const MAX_START_MENU_PAGES: usize = 8;
pub const MAX_START_MENU_GROUPS: usize = 4;
pub const MAX_START_MENU_GROUP_APPS: usize = 12;
pub const MAX_START_MENU_GROUP_NAME_CHARS: usize = 20;
pub const MAX_START_MENU_PAGE_NAME_CHARS: usize = 32;
pub const MAX_START_MENU_APP_NAME_CHARS: usize = 80;
pub const MAX_START_MENU_LAUNCH_PATH_CHARS: usize = 512;
pub const MAX_START_MENU_PINNED: usize = 48;
pub const BASE_START_MENU_PAGE_ID: &str = "page-1";

/// One manually-managed Start Menu page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartMenuPage {
    pub id: String,
    pub name: String,
    pub active_group: String,
    pub groups: Vec<StartMenuGroup>,
    pub pinned: Vec<StartMenuGroupApp>,
    /// Rows of pinned apps above the tab block; `None` keeps it after all pinned rows.
    pub tabs_row: Option<usize>,
}

impl StartMenuPage {
    fn empty(id: String) -> Self {
        Self {
            id,
            name: String::new(),
            active_group: String::new(),
            groups: Vec::new(),
            pinned: Vec::new(),
            tabs_row: None,
        }
    }

    fn fresh_group_id(&self) -> String {
        let mut n = self.groups.len() + 1;
        loop {
            let candidate = format!("group-{n}");
            if !self.groups.iter().any(|g| g.id == candidate) {
                return candidate;
            }
            n += 1;
        }
    }

    fn validate_and_clamp(&mut self) {
        self.name = sanitize_start_menu_name(&self.name, MAX_START_MENU_PAGE_NAME_CHARS);
        let mut seen_ids: HashSet<String> = HashSet::new();
        let mut next_auto_id = self.groups.len() + 1;
        let mut clean_groups: Vec<StartMenuGroup> = Vec::new();
        for group in self.groups.drain(..) {
            if clean_groups.len() >= MAX_START_MENU_GROUPS {
                break;
            }
            let name = sanitize_start_menu_name(&group.name, MAX_START_MENU_GROUP_NAME_CHARS);
            let mut id = sanitize_group_id(&group.id);
            if id.is_empty() || !seen_ids.insert(id.clone()) {
                loop {
                    let candidate = format!("group-{next_auto_id}");
                    next_auto_id += 1;
                    if seen_ids.insert(candidate.clone()) {
                        id = candidate;
                        break;
                    }
                }
            }
            let apps = clean_apps(group.apps, MAX_START_MENU_GROUP_APPS);
            clean_groups.push(StartMenuGroup { id, name, apps });
        }
        self.groups = clean_groups;
        if self.groups.is_empty() {
            self.active_group.clear();
        } else if !self.groups.iter().any(|g| g.id == self.active_group) {
            self.active_group = self
                .groups
                .first()
                .map(|g| g.id.clone())
                .unwrap_or_default();
        }

        self.pinned = clean_apps(std::mem::take(&mut self.pinned), MAX_START_MENU_PINNED);
        let max_rows = self.pinned.len();
        self.tabs_row = self.tabs_row.map(|row| row.min(max_rows));
    }
}

fn clean_apps(apps: Vec<StartMenuGroupApp>, cap: usize) -> Vec<StartMenuGroupApp> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for app in apps {
        if out.len() >= cap {
            break;
        }
        let name = sanitize_start_menu_name(&app.name, MAX_START_MENU_APP_NAME_CHARS);
        let launch_path = sanitize_start_menu_launch_path(&app.launch_path);
        if name.is_empty() || launch_path.is_empty() {
            continue;
        }
        if !seen.insert(launch_path.to_lowercase()) {
            continue;
        }
        out.push(StartMenuGroupApp { name, launch_path });
    }
    out
}

/// Groups every tab in a tab group; persisted per page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartMenuGroup {
    pub id: String,
    pub name: String,
    pub apps: Vec<StartMenuGroupApp>,
}

/// A single app inside a Start Menu tab or pinned to a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartMenuGroupApp {
    pub name: String,
    pub launch_path: String,
}

/// User-managed Start Menu state persisted to `Data/Config/startmenu.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartMenuPrefs {
    pub schema_version: u32,
    pub active_page: String,
    pub pages: Vec<StartMenuPage>,
}

impl Default for StartMenuPrefs {
    fn default() -> Self {
        let page = StartMenuPage::empty(BASE_START_MENU_PAGE_ID.to_string());
        Self {
            schema_version: START_MENU_SCHEMA_VERSION,
            active_page: page.id.clone(),
            pages: vec![page],
        }
    }
}

/// Sanitizes a user-provided Start Menu tab/group name.
pub fn sanitize_start_menu_name(raw: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut prev_space = false;
    let mut count = 0usize;
    for ch in raw.chars() {
        if ch.is_control() {
            continue;
        }
        if ch.is_whitespace() {
            if prev_space {
                continue;
            }
            prev_space = true;
            if count < max_chars {
                out.push(' ');
                count += 1;
            }
            continue;
        }
        prev_space = false;
        if count >= max_chars {
            continue;
        }
        out.push(ch);
        count += 1;
    }
    out.trim().to_string()
}

/// Sanitizes a Start Menu launch path (drive, UNC, or packaged app `shell:AppsFolder\`).
pub fn sanitize_start_menu_launch_path(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_START_MENU_LAUNCH_PATH_CHARS)
        .collect();
    let trim = cleaned.trim();
    let bytes = trim.as_bytes();
    let has_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let has_unc = trim.starts_with("\\\\");
    let has_packaged = trim
        .get(.."shell:AppsFolder\\".len())
        .is_some_and(|p| p.eq_ignore_ascii_case("shell:AppsFolder\\"));
    if !has_drive && !has_unc && !has_packaged {
        return String::new();
    }
    trim.to_string()
}

fn sanitize_group_id(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(40)
        .collect()
}

fn fallback_app_name(launch_path: &str) -> String {
    let tail = launch_path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(launch_path)
        .split('!')
        .next()
        .unwrap_or(launch_path);
    let stem = Path::new(tail)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(tail);
    sanitize_start_menu_name(stem, MAX_START_MENU_APP_NAME_CHARS)
}

impl StartMenuPrefs {
    /// Returns the currently selected page index (falls back to 0 if the id is stale).
    pub fn active_page_index(&self) -> usize {
        self.pages
            .iter()
            .position(|p| p.id == self.active_page)
            .unwrap_or(0)
    }

    /// Returns the currently selected page (the base page exists after validation).
    pub fn active_page(&self) -> &StartMenuPage {
        &self.pages[self.active_page_index()]
    }

    pub fn active_page_mut(&mut self) -> &mut StartMenuPage {
        let idx = self.active_page_index();
        &mut self.pages[idx]
    }

    /// Selects the page with `id`; returns false when it does not exist.
    pub fn set_active_page(&mut self, id: &str) -> bool {
        if self.pages.iter().any(|p| p.id == id) {
            self.active_page = id.to_string();
            true
        } else {
            false
        }
    }

    /// Drops every pinned or grouped app whose launch path fails `keep`.
    pub(crate) fn retain_apps(&mut self, keep: impl Fn(&str) -> bool) {
        for page in &mut self.pages {
            page.pinned.retain(|a| keep(&a.launch_path));
            for group in &mut page.groups {
                group.apps.retain(|a| keep(&a.launch_path));
            }
        }
        self.validate_and_clamp();
    }

    /// Removes the active page and selects the nearest remaining page. Never removes the last page.
    pub fn remove_active_page(&mut self) -> bool {
        if self.pages.len() <= 1 {
            return false;
        }
        let idx = self.active_page_index().min(self.pages.len() - 1);
        self.pages.remove(idx);
        let next = idx.min(self.pages.len() - 1);
        self.active_page = self.pages[next].id.clone();
        true
    }

    fn fresh_page_id(&self) -> String {
        let mut n = self.pages.len() + 1;
        loop {
            let candidate = format!("page-{n}");
            if !self.pages.iter().any(|p| p.id == candidate) {
                return candidate;
            }
            n += 1;
        }
    }

    /// Adds a new empty manual page, activates it, and returns its id. `None` at the cap.
    pub fn add_page(&mut self) -> Option<String> {
        if self.pages.len() >= MAX_START_MENU_PAGES {
            return None;
        }
        let id = self.fresh_page_id();
        self.pages.push(StartMenuPage::empty(id.clone()));
        self.active_page = id.clone();
        self.validate_and_clamp();
        Some(id)
    }

    pub fn validate_and_clamp(&mut self) {
        self.schema_version = START_MENU_SCHEMA_VERSION;
        let mut seen_ids: HashSet<String> = HashSet::new();
        let mut next_auto_id = self.pages.len() + 1;
        let mut clean_pages: Vec<StartMenuPage> = Vec::new();
        for mut page in self.pages.drain(..) {
            if clean_pages.len() >= MAX_START_MENU_PAGES {
                break;
            }
            let mut id = sanitize_group_id(&page.id);
            if id.is_empty() || !seen_ids.insert(id.clone()) {
                loop {
                    let candidate = format!("page-{next_auto_id}");
                    next_auto_id += 1;
                    if seen_ids.insert(candidate.clone()) {
                        id = candidate;
                        break;
                    }
                }
            }
            page.id = id;
            page.validate_and_clamp();
            clean_pages.push(page);
        }
        if clean_pages.is_empty() {
            clean_pages.push(StartMenuPage::empty(BASE_START_MENU_PAGE_ID.to_string()));
        }
        self.pages = clean_pages;
        if !self.pages.iter().any(|p| p.id == self.active_page) {
            self.active_page = self.pages[0].id.clone();
        }
    }

    pub fn remove_group(&mut self, id: &str) -> bool {
        let page = self.active_page_mut();
        let Some(idx) = page.groups.iter().position(|g| g.id == id) else {
            return false;
        };
        page.groups.remove(idx);
        if page.active_group == id {
            page.active_group = if page.groups.is_empty() {
                String::new()
            } else {
                page.groups[idx.min(page.groups.len() - 1)].id.clone()
            };
        }
        self.validate_and_clamp();
        true
    }

    /// Removes every tab in the active page's tab group widget.
    pub fn clear_groups(&mut self) -> bool {
        let page = self.active_page_mut();
        if page.groups.is_empty() && page.active_group.is_empty() {
            return false;
        }
        page.groups.clear();
        page.active_group.clear();
        true
    }

    /// Sets how many pinned rows sit above the tab block on the active page.
    pub fn set_tabs_row(&mut self, row: Option<usize>) -> bool {
        let max_rows = self.active_page().pinned.len();
        let next = row.map(|r| r.min(max_rows));
        let page = self.active_page_mut();
        if page.tabs_row == next {
            return false;
        }
        page.tabs_row = next;
        true
    }
    /// Moves the group with `id` within the active page so it ends at `target_index`.
    pub fn reorder_group(&mut self, id: &str, target_index: usize) -> bool {
        let groups = &mut self.active_page_mut().groups;
        let Some(from) = groups.iter().position(|g| g.id == id) else {
            return false;
        };
        let target = target_index.min(groups.len().saturating_sub(1));
        if from == target {
            return false;
        }
        let group = groups.remove(from);
        groups.insert(target, group);
        true
    }

    /// Moves a pinned app within the active page so it ends at `target_index`.
    pub fn reorder_pinned(&mut self, launch_path: &str, target_index: usize) -> bool {
        let path = sanitize_start_menu_launch_path(launch_path);
        if path.is_empty() {
            return false;
        }
        let pinned = &mut self.active_page_mut().pinned;
        let Some(from) = pinned
            .iter()
            .position(|a| a.launch_path.eq_ignore_ascii_case(&path))
        else {
            return false;
        };
        let target = target_index.min(pinned.len().saturating_sub(1));
        if from == target {
            return false;
        }
        let app = pinned.remove(from);
        pinned.insert(target, app);
        true
    }

    /// Moves an app within the active page's group so it ends at `target_index`.
    pub fn reorder_group_app(
        &mut self,
        group_id: &str,
        launch_path: &str,
        target_index: usize,
    ) -> bool {
        let path = sanitize_start_menu_launch_path(launch_path);
        if path.is_empty() {
            return false;
        }
        let page = self.active_page_mut();
        let Some(group) = page.groups.iter_mut().find(|g| g.id == group_id) else {
            return false;
        };
        let Some(from) = group
            .apps
            .iter()
            .position(|a| a.launch_path.eq_ignore_ascii_case(&path))
        else {
            return false;
        };
        let target = target_index.min(group.apps.len().saturating_sub(1));
        if from == target {
            return false;
        }
        let app = group.apps.remove(from);
        group.apps.insert(target, app);
        true
    }

    /// Moves a pinned app from the active page into the group with `group_id`.
    pub fn move_pinned_to_group(&mut self, launch_path: &str, group_id: &str) -> bool {
        let path = sanitize_start_menu_launch_path(launch_path);
        if path.is_empty() {
            return false;
        }
        let page = self.active_page_mut();
        let Some(pinned_idx) = page
            .pinned
            .iter()
            .position(|a| a.launch_path.eq_ignore_ascii_case(&path))
        else {
            return false;
        };
        let app = page.pinned[pinned_idx].clone();
        let Some(group_idx) = page.groups.iter().position(|g| g.id == group_id) else {
            return false;
        };
        let group = &mut page.groups[group_idx];
        if group.apps.len() >= MAX_START_MENU_GROUP_APPS
            || group
                .apps
                .iter()
                .any(|a| a.launch_path.eq_ignore_ascii_case(&app.launch_path))
        {
            return false;
        }
        group.apps.push(app);
        page.pinned.remove(pinned_idx);
        page.active_group = group_id.to_string();
        self.validate_and_clamp();
        true
    }
    /// Removes an app from the group with `group_id` on the active page.
    pub fn remove_group_app(&mut self, group_id: &str, launch_path: &str) -> bool {
        let path = sanitize_start_menu_launch_path(launch_path);
        if path.is_empty() {
            return false;
        }
        let page = self.active_page_mut();
        let Some(group) = page.groups.iter_mut().find(|g| g.id == group_id) else {
            return false;
        };
        let Some(idx) = group
            .apps
            .iter()
            .position(|a| a.launch_path.eq_ignore_ascii_case(&path))
        else {
            return false;
        };
        group.apps.remove(idx);
        true
    }
    /// Moves an app from the group with `group_id` into the active page's pinned apps.
    pub fn move_group_app_to_pinned(
        &mut self,
        group_id: &str,
        launch_path: &str,
        target_index: usize,
    ) -> bool {
        let path = sanitize_start_menu_launch_path(launch_path);
        if path.is_empty() {
            return false;
        }
        let page = self.active_page_mut();
        let Some(group_idx) = page.groups.iter().position(|g| g.id == group_id) else {
            return false;
        };
        let Some(app_idx) = page.groups[group_idx]
            .apps
            .iter()
            .position(|a| a.launch_path.eq_ignore_ascii_case(&path))
        else {
            return false;
        };
        if page.pinned.len() >= MAX_START_MENU_PINNED
            || page
                .pinned
                .iter()
                .any(|a| a.launch_path.eq_ignore_ascii_case(&path))
        {
            return false;
        }
        let app = page.groups[group_idx].apps.remove(app_idx);
        let target = target_index.min(page.pinned.len());
        page.pinned.insert(target, app);
        self.validate_and_clamp();
        true
    }

    /// Moves an app from one group's app list to another group's app list (active page).
    pub fn move_group_app_to_group(
        &mut self,
        from_group_id: &str,
        launch_path: &str,
        to_group_id: &str,
    ) -> bool {
        let path = sanitize_start_menu_launch_path(launch_path);
        if path.is_empty() || from_group_id == to_group_id {
            return false;
        }
        let page = self.active_page_mut();
        let Some(from_idx) = page.groups.iter().position(|g| g.id == from_group_id) else {
            return false;
        };
        let Some(to_idx) = page.groups.iter().position(|g| g.id == to_group_id) else {
            return false;
        };
        let Some(app_idx) = page.groups[from_idx]
            .apps
            .iter()
            .position(|a| a.launch_path.eq_ignore_ascii_case(&path))
        else {
            return false;
        };
        if page.groups[to_idx].apps.len() >= MAX_START_MENU_GROUP_APPS
            || page.groups[to_idx]
                .apps
                .iter()
                .any(|a| a.launch_path.eq_ignore_ascii_case(&path))
        {
            return false;
        }
        let app = page.groups[from_idx].apps.remove(app_idx);
        page.groups[to_idx].apps.push(app);
        page.active_group = to_group_id.to_string();
        self.validate_and_clamp();
        true
    }

    /// Moves an app from one page (pinned or a group) to another page's pinned apps.
    pub fn move_app_to_page_pinned(
        &mut self,
        from_page: &str,
        from_group: Option<&str>,
        launch_path: &str,
        to_page: &str,
        target_index: usize,
    ) -> bool {
        let path = sanitize_start_menu_launch_path(launch_path);
        if path.is_empty() || from_page == to_page {
            return false;
        }
        let Some(from_idx) = self.pages.iter().position(|p| p.id == from_page) else {
            return false;
        };
        let Some(to_idx) = self.pages.iter().position(|p| p.id == to_page) else {
            return false;
        };
        let app = match from_group {
            Some(gid) => {
                let Some(group) = self.pages[from_idx].groups.iter().find(|g| g.id == gid) else {
                    return false;
                };
                let Some(app) = group
                    .apps
                    .iter()
                    .find(|a| a.launch_path.eq_ignore_ascii_case(&path))
                else {
                    return false;
                };
                app.clone()
            }
            None => {
                let Some(app) = self.pages[from_idx]
                    .pinned
                    .iter()
                    .find(|a| a.launch_path.eq_ignore_ascii_case(&path))
                else {
                    return false;
                };
                app.clone()
            }
        };
        let dest = &self.pages[to_idx];
        if dest.pinned.len() >= MAX_START_MENU_PINNED
            || dest
                .pinned
                .iter()
                .any(|a| a.launch_path.eq_ignore_ascii_case(&path))
        {
            return false;
        }
        match from_group {
            Some(gid) => {
                if let Some(group) = self.pages[from_idx].groups.iter_mut().find(|g| g.id == gid) {
                    if let Some(pos) = group
                        .apps
                        .iter()
                        .position(|a| a.launch_path.eq_ignore_ascii_case(&path))
                    {
                        group.apps.remove(pos);
                    }
                }
            }
            None => {
                if let Some(pos) = self.pages[from_idx]
                    .pinned
                    .iter()
                    .position(|a| a.launch_path.eq_ignore_ascii_case(&path))
                {
                    self.pages[from_idx].pinned.remove(pos);
                }
            }
        }
        let target = target_index.min(self.pages[to_idx].pinned.len());
        self.pages[to_idx].pinned.insert(target, app);
        self.validate_and_clamp();
        true
    }

    /// Moves an app from one page (pinned or a group) into another page's group.
    pub fn move_app_to_page_group(
        &mut self,
        from_page: &str,
        from_group: Option<&str>,
        launch_path: &str,
        to_page: &str,
        to_group: &str,
    ) -> bool {
        let path = sanitize_start_menu_launch_path(launch_path);
        if path.is_empty() || from_page == to_page {
            return false;
        }
        let Some(from_idx) = self.pages.iter().position(|p| p.id == from_page) else {
            return false;
        };
        let Some(to_idx) = self.pages.iter().position(|p| p.id == to_page) else {
            return false;
        };
        let app = match from_group {
            Some(gid) => {
                let Some(group) = self.pages[from_idx].groups.iter().find(|g| g.id == gid) else {
                    return false;
                };
                let Some(app) = group
                    .apps
                    .iter()
                    .find(|a| a.launch_path.eq_ignore_ascii_case(&path))
                else {
                    return false;
                };
                app.clone()
            }
            None => {
                let Some(app) = self.pages[from_idx]
                    .pinned
                    .iter()
                    .find(|a| a.launch_path.eq_ignore_ascii_case(&path))
                else {
                    return false;
                };
                app.clone()
            }
        };
        let Some(dest_group) = self.pages[to_idx].groups.iter().find(|g| g.id == to_group) else {
            return false;
        };
        if dest_group.apps.len() >= MAX_START_MENU_GROUP_APPS
            || dest_group
                .apps
                .iter()
                .any(|a| a.launch_path.eq_ignore_ascii_case(&path))
        {
            return false;
        }
        match from_group {
            Some(gid) => {
                if let Some(group) = self.pages[from_idx].groups.iter_mut().find(|g| g.id == gid) {
                    if let Some(pos) = group
                        .apps
                        .iter()
                        .position(|a| a.launch_path.eq_ignore_ascii_case(&path))
                    {
                        group.apps.remove(pos);
                    }
                }
            }
            None => {
                if let Some(pos) = self.pages[from_idx]
                    .pinned
                    .iter()
                    .position(|a| a.launch_path.eq_ignore_ascii_case(&path))
                {
                    self.pages[from_idx].pinned.remove(pos);
                }
            }
        }
        if let Some(group) = self.pages[to_idx]
            .groups
            .iter_mut()
            .find(|g| g.id == to_group)
        {
            group.apps.push(app);
        }
        self.pages[to_idx].active_group = to_group.to_string();
        self.validate_and_clamp();
        true
    }

    /// Adds a clean unnamed group with no apps (a single blank initial tab) to the active page.
    pub fn add_empty_group(&mut self) -> Option<String> {
        let page = self.active_page_mut();
        if page.groups.len() >= MAX_START_MENU_GROUPS {
            return None;
        }
        let id = page.fresh_group_id();
        page.groups.push(StartMenuGroup {
            id: id.clone(),
            name: String::new(),
            apps: Vec::new(),
        });
        page.active_group = id.clone();
        self.validate_and_clamp();
        Some(id)
    }

    /// Adds a tab group to the active page with sanitized apps.
    pub fn add_group(&mut self, name: &str, apps: Vec<StartMenuGroupApp>) -> Option<String> {
        let page = self.active_page_mut();
        if page.groups.len() >= MAX_START_MENU_GROUPS {
            return None;
        }
        let name = sanitize_start_menu_name(name, MAX_START_MENU_GROUP_NAME_CHARS);
        if name.is_empty() {
            return None;
        }
        let apps = clean_apps(apps, MAX_START_MENU_GROUP_APPS);
        let id = page.fresh_group_id();
        page.groups.push(StartMenuGroup {
            id: id.clone(),
            name,
            apps,
        });
        page.active_group = id.clone();
        self.validate_and_clamp();
        Some(id)
    }

    /// Renames a page (empty allowed: shows the localized default).
    pub fn set_page_name(&mut self, id: &str, name: &str) -> bool {
        let Some(page) = self.pages.iter_mut().find(|p| p.id == id) else {
            return false;
        };
        page.name = sanitize_start_menu_name(name, MAX_START_MENU_PAGE_NAME_CHARS);
        true
    }

    /// Renames the group with `id` (empty allowed) on the active page.
    pub fn set_group_name(&mut self, id: &str, name: &str) -> bool {
        let Some(group) = self
            .active_page_mut()
            .groups
            .iter_mut()
            .find(|g| g.id == id)
        else {
            return false;
        };
        group.name = sanitize_start_menu_name(name, MAX_START_MENU_GROUP_NAME_CHARS);
        self.validate_and_clamp();
        true
    }

    /// Pins an app on the active page, or unpins it from the page it is on. Returns `Ok(true)` when
    /// pinned, `Ok(false)` when unpinned, `Err` at the pin limit or for invalid apps.
    pub fn toggle_pin(&mut self, app: &StartMenuGroupApp) -> Result<bool, String> {
        let name = sanitize_start_menu_name(&app.name, MAX_START_MENU_APP_NAME_CHARS);
        let launch_path = sanitize_start_menu_launch_path(&app.launch_path);
        if name.is_empty() || launch_path.is_empty() {
            return Err("invalid app".to_string());
        }
        if let Some(index) = self.pinned_page_index(&launch_path) {
            self.pages[index]
                .pinned
                .retain(|p| !p.launch_path.eq_ignore_ascii_case(&launch_path));
            self.validate_and_clamp();
            return Ok(false);
        }
        let page = self.active_page_mut();
        if page.pinned.len() >= MAX_START_MENU_PINNED {
            Err("pin limit reached".to_string())
        } else {
            page.pinned.push(StartMenuGroupApp { name, launch_path });
            self.validate_and_clamp();
            Ok(true)
        }
    }

    pub fn is_pinned(&self, launch_path: &str) -> bool {
        self.pinned_page_index(launch_path).is_some()
    }

    /// The page an app is pinned on, the active one first.
    pub fn pinned_page_index(&self, launch_path: &str) -> Option<usize> {
        let clean = sanitize_start_menu_launch_path(launch_path);
        let has = |i: &usize| {
            self.pages[*i]
                .pinned
                .iter()
                .any(|p| p.launch_path.eq_ignore_ascii_case(&clean))
        };
        std::iter::once(self.active_page_index())
            .chain(0..self.pages.len())
            .find(has)
    }

    /// Moves the pinned apps that do not fit on the active page to the next pages with room, and
    /// adds a page when there is none. At the page limit the rest stays where it is.
    pub fn spill_pinned(&mut self, fits: impl Fn(&StartMenuPage) -> usize) {
        let from = self.active_page_index();
        let keep = fits(&self.pages[from]).max(1);
        while self.pages[from].pinned.len() > keep {
            let room = (from + 1..self.pages.len())
                .find(|&i| self.pages[i].pinned.len() < fits(&self.pages[i]).max(1));
            let to = match room {
                Some(i) => i,
                None if self.pages.len() < MAX_START_MENU_PAGES => {
                    let id = self.fresh_page_id();
                    self.pages.push(StartMenuPage::empty(id));
                    self.pages.len() - 1
                }
                None => return,
            };
            let app = self.pages[from].pinned.remove(keep);
            self.pages[to].pinned.push(app);
        }
        self.validate_and_clamp();
    }

    /// Seeds the base page's pinned apps from legacy `general.start_pinned_apps` paths.
    pub fn seed_pinned_paths(&mut self, paths: &[String]) {
        let page = &mut self.pages[0];
        for path in paths {
            let launch_path = sanitize_start_menu_launch_path(path);
            if launch_path.is_empty() {
                continue;
            }
            let name = fallback_app_name(&launch_path);
            if name.is_empty() {
                continue;
            }
            page.pinned.push(StartMenuGroupApp { name, launch_path });
        }
        self.validate_and_clamp();
    }

    pub fn parse_and_validate(raw: &str) -> Result<Self, String> {
        let root = parse_json(raw)?;
        let obj = root
            .as_object()
            .ok_or_else(|| "Start Menu preferences root must be a JSON object".to_string())?;

        let parse_groups = |groups_val: Option<&JsonValue>| -> Vec<StartMenuGroup> {
            let mut groups = Vec::new();
            if let Some(arr) = groups_val.and_then(|v| v.as_array()) {
                for gobj in arr.iter().take(MAX_START_MENU_GROUPS.saturating_mul(4)) {
                    let Some(gobj) = gobj.as_object() else {
                        continue;
                    };
                    let id = gobj
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let name = gobj
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let apps = parse_apps(gobj.get("apps"), MAX_START_MENU_GROUP_APPS);
                    groups.push(StartMenuGroup { id, name, apps });
                }
            }
            groups
        };

        let mut prefs = Self {
            schema_version: START_MENU_SCHEMA_VERSION,
            active_page: String::new(),
            pages: Vec::new(),
        };

        if let Some(pages_arr) = obj.get("pages").and_then(|v| v.as_array()) {
            prefs.active_page = obj
                .get("active_page")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            for item in pages_arr
                .iter()
                .take(MAX_START_MENU_PAGES.saturating_mul(2))
            {
                let Some(page_obj) = item.as_object() else {
                    continue;
                };
                let id = page_obj
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let name = page_obj
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let active_group = page_obj
                    .get("active_group")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let groups = parse_groups(page_obj.get("groups"));
                let pinned = parse_apps(page_obj.get("pinned"), MAX_START_MENU_PINNED);
                let tabs_row = page_obj
                    .get("tabs_row")
                    .and_then(|v| v.as_u64())
                    .map(|v| v as usize);
                prefs.pages.push(StartMenuPage {
                    id,
                    name,
                    active_group,
                    groups,
                    pinned,
                    tabs_row,
                });
            }
        }

        prefs.validate_and_clamp();
        Ok(prefs)
    }

    /// Paths are written with portable tokens, so a moved folder or drive keeps them working.
    fn apps_to_json(apps: &[StartMenuGroupApp]) -> JsonValue {
        let exe_dir = paths::current_paths().exe_dir;
        let arr: Vec<JsonValue> = apps
            .iter()
            .map(|a| {
                let mut app_obj = HashMap::new();
                app_obj.insert("name".to_string(), JsonValue::String(a.name.clone()));
                app_obj.insert(
                    "launch_path".to_string(),
                    JsonValue::String(paths::normalize_portable_path(
                        &a.launch_path,
                        Some(&exe_dir),
                    )),
                );
                JsonValue::Object(app_obj)
            })
            .collect();
        JsonValue::Array(arr)
    }

    pub fn to_json_pretty(&self) -> String {
        let pages_arr: Vec<JsonValue> = self
            .pages
            .iter()
            .map(|page| {
                let mut page_obj = HashMap::new();
                page_obj.insert("id".to_string(), JsonValue::String(page.id.clone()));
                page_obj.insert("name".to_string(), JsonValue::String(page.name.clone()));
                page_obj.insert(
                    "active_group".to_string(),
                    JsonValue::String(page.active_group.clone()),
                );
                let groups_arr: Vec<JsonValue> = page
                    .groups
                    .iter()
                    .map(|g| {
                        let mut g_obj = HashMap::new();
                        g_obj.insert("id".to_string(), JsonValue::String(g.id.clone()));
                        g_obj.insert("name".to_string(), JsonValue::String(g.name.clone()));
                        g_obj.insert("apps".to_string(), Self::apps_to_json(&g.apps));
                        JsonValue::Object(g_obj)
                    })
                    .collect();
                page_obj.insert("groups".to_string(), JsonValue::Array(groups_arr));
                page_obj.insert("pinned".to_string(), Self::apps_to_json(&page.pinned));
                if let Some(row) = page.tabs_row {
                    page_obj.insert("tabs_row".to_string(), JsonValue::Number(row as f64));
                }
                JsonValue::Object(page_obj)
            })
            .collect();
        let mut root = HashMap::new();
        root.insert(
            "schema_version".to_string(),
            JsonValue::Number(self.schema_version as f64),
        );
        root.insert(
            "active_page".to_string(),
            JsonValue::String(self.active_page.clone()),
        );
        root.insert("pages".to_string(), JsonValue::Array(pages_arr));
        to_json_string_pretty(&JsonValue::Object(root))
    }

    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
        Self::parse_and_validate(&raw)
    }

    pub fn save_to_path_atomic(&self, path: &Path, backup: Option<&Path>) -> Result<(), String> {
        if AppConfig::is_uninstalling() {
            return Ok(());
        }
        let json = self.to_json_pretty();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        if let Some(bak) = backup {
            if path.exists() {
                if let Err(e) = fs::copy(path, bak) {
                    log_msg(
                        LogLevel::Warn,
                        "start",
                        &format!("Cannot back up layout: {e}"),
                    );
                }
            }
        }
        crate::atomic_file::replace_file(path, json.as_bytes()).map_err(|e| e.to_string())
    }

    pub fn save_atomic(&self) -> Result<(), String> {
        let p = paths::current_paths();
        self.save_to_path_atomic(&p.startmenu_path(), Some(&p.startmenu_backup_path()))
    }

    /// Loads saved preferences without creating a file on disk. A damaged file is copied aside
    /// (`startmenu.corrupt.json`) and replaced with the backup, else with defaults in memory.
    pub fn load_or_create() -> Self {
        Self::load_or_create_with_pins(&[])
    }

    /// Like [`Self::load_or_create`], seeding the base page from legacy pin paths when there is
    /// nothing to load.
    pub fn load_or_create_with_pins(pins: &[String]) -> Self {
        let p = paths::current_paths();
        Self::load_with_backup(&p.startmenu_path(), &p.startmenu_backup_path(), pins)
    }

    fn load_with_backup(path: &Path, bak: &Path, pins: &[String]) -> Self {
        if path.exists() {
            match Self::load_from_path(path) {
                Ok(prefs) => return prefs,
                Err(e) => {
                    log_msg(LogLevel::Warn, "start", &format!("Cannot read layout: {e}"));
                    let _ = fs::copy(path, path.with_extension("corrupt.json"));
                    if let Ok(prefs) = Self::load_from_path(bak) {
                        // `None`: the damaged file must not replace the good backup.
                        if let Err(e) = prefs.save_to_path_atomic(path, None) {
                            log_msg(LogLevel::Warn, "start", &format!("Cannot repair: {e}"));
                        }
                        return prefs;
                    }
                }
            }
        }
        let mut prefs = Self::default();
        prefs.seed_pinned_paths(pins);
        prefs
    }
}

fn parse_apps(value: Option<&JsonValue>, cap: usize) -> Vec<StartMenuGroupApp> {
    let mut out = Vec::new();
    let exe_dir = paths::current_paths().exe_dir;
    if let Some(arr) = value.and_then(|v| v.as_array()) {
        for item in arr.iter().take(cap.saturating_mul(4)) {
            let Some(aobj) = item.as_object() else {
                continue;
            };
            let name = aobj
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let launch_path = aobj
                .get("launch_path")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let launch_path = paths::expand_portable_path(launch_path, Some(&exe_dir));
            out.push(StartMenuGroupApp { name, launch_path });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_file_falls_back_to_backup_and_paths_stay_portable() {
        let dir = std::env::temp_dir().join(format!("glass_startmenu_bak_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (path, bak) = (dir.join("startmenu.json"), dir.join("startmenu.bak.json"));
        let app = paths::current_paths().exe_dir.join("tool.exe");
        let mut prefs = StartMenuPrefs::default();
        prefs.seed_pinned_paths(&[app.to_string_lossy().into_owned()]);
        prefs.save_to_path_atomic(&path, Some(&bak)).unwrap();
        prefs.save_to_path_atomic(&path, Some(&bak)).unwrap();
        assert!(fs::read_to_string(&path)
            .unwrap()
            .contains("%GLASSSHELL_DIR%"));

        fs::write(&path, "{ broken").unwrap();
        assert_eq!(StartMenuPrefs::load_with_backup(&path, &bak, &[]), prefs);
        assert_eq!(StartMenuPrefs::load_from_path(&path).unwrap(), prefs);
        let _ = fs::remove_dir_all(&dir);
    }

    fn app(name: &str, path: &str) -> StartMenuGroupApp {
        StartMenuGroupApp {
            name: name.to_string(),
            launch_path: path.to_string(),
        }
    }

    #[test]
    fn default_preferences_have_one_empty_base_page() {
        let prefs = StartMenuPrefs::default();
        assert_eq!(prefs.schema_version, START_MENU_SCHEMA_VERSION);
        assert_eq!(prefs.active_page, BASE_START_MENU_PAGE_ID);
        assert_eq!(prefs.pages.len(), 1);
        let page = prefs.active_page();
        assert_eq!(page.id, BASE_START_MENU_PAGE_ID);
        assert!(page.pinned.is_empty());
        assert!(page.groups.is_empty());
        assert!(page.active_group.is_empty());
    }

    #[test]
    fn remove_active_page_selects_neighbor_and_keeps_last() {
        let mut prefs = StartMenuPrefs::default();
        assert_eq!(prefs.pages.len(), 1);
        assert!(!prefs.remove_active_page());

        let second = prefs.add_page().expect("second page");
        let third = prefs.add_page().expect("third page");
        assert_eq!(prefs.pages.len(), 3);
        assert_eq!(prefs.active_page, third);

        assert!(prefs.remove_active_page());
        assert_eq!(prefs.pages.len(), 2);
        assert_eq!(prefs.active_page, second);

        let fourth = prefs.add_page().expect("fourth page");
        prefs.active_page = BASE_START_MENU_PAGE_ID.to_string();
        assert!(prefs.remove_active_page());
        assert_eq!(prefs.active_page, second);
        assert_eq!(prefs.pages.len(), 2);
        assert!(prefs.pages.iter().all(|p| p.id != BASE_START_MENU_PAGE_ID));
        prefs.active_page = fourth;
        assert!(prefs.remove_active_page());
        assert_eq!(prefs.pages.len(), 1);
        assert_eq!(prefs.active_page, second);
        assert!(!prefs.remove_active_page());
        assert_eq!(prefs.pages.len(), 1);
    }

    #[test]
    fn pages_roundtrip_and_clamp_limits() {
        let mut prefs = StartMenuPrefs::default();
        let p1 = prefs.add_page().unwrap();
        assert_eq!(p1, "page-2");
        assert_eq!(prefs.active_page, "page-2");
        assert!(prefs.add_empty_group().is_some());
        assert_eq!(prefs.active_page().groups.len(), 1);
        assert!(prefs.set_active_page(BASE_START_MENU_PAGE_ID));
        assert_eq!(prefs.active_page().groups.len(), 0);
        assert_eq!(prefs.active_page().id, "page-1");
        prefs.active_page_mut().pinned.push(app("P", "C:\\p.exe"));
        assert_eq!(prefs.active_page().pinned.len(), 1);
        let json = prefs.to_json_pretty();
        let parsed = StartMenuPrefs::parse_and_validate(&json).unwrap();
        assert_eq!(parsed, prefs);

        while prefs.pages.len() < MAX_START_MENU_PAGES {
            assert!(prefs.add_page().is_some());
        }
        assert!(prefs.add_page().is_none());
        assert_eq!(prefs.pages.len(), MAX_START_MENU_PAGES);
        prefs.active_page = "missing".to_string();
        let parsed = StartMenuPrefs::parse_and_validate(&prefs.to_json_pretty()).unwrap();
        assert_eq!(parsed.active_page, "page-1");
    }

    #[test]
    fn tabs_are_manual_capped_and_delete_only_active_page() {
        let mut prefs = StartMenuPrefs::default();
        prefs.add_page().unwrap();
        let id1 = prefs.add_empty_group().unwrap();
        prefs.set_active_page("page-1");
        let base_id = prefs.add_empty_group().unwrap();
        assert_eq!(prefs.active_page().groups.len(), 1);
        assert_eq!(prefs.active_page().groups[0].id, base_id);
        assert!(prefs.set_active_page("page-2"));
        assert!(prefs.remove_group(&id1));
        assert!(prefs.active_page().groups.is_empty());
        assert!(prefs.active_page().active_group.is_empty());
        assert!(!prefs.remove_group("missing"));
    }

    #[test]
    fn caps_at_four_tabs_and_removes_tabs_or_whole_group() {
        let mut prefs = StartMenuPrefs::default();
        let mut ids = Vec::new();
        for _ in 0..MAX_START_MENU_GROUPS {
            ids.push(prefs.add_empty_group().expect("within cap"));
        }
        assert_eq!(MAX_START_MENU_GROUPS, 4);
        assert!(prefs.add_empty_group().is_none());
        assert_eq!(prefs.active_page().groups.len(), 4);
        let last = ids[3].clone();
        assert!(prefs.remove_group(&last));
        assert_eq!(prefs.active_page().groups.len(), 3);
        assert_eq!(prefs.active_page().active_group, ids[2]);
        assert!(prefs.remove_group(&ids[1]));
        assert_eq!(prefs.active_page().active_group, ids[2]);
        assert!(!prefs.remove_group("missing"));
        assert!(prefs.clear_groups());
        assert!(prefs.active_page().groups.is_empty());
        assert!(prefs.active_page().active_group.is_empty());
        assert!(!prefs.clear_groups());
    }

    #[test]
    fn tabs_row_defaults_none_roundtrips_and_clamps() {
        let mut prefs = StartMenuPrefs::default();
        assert_eq!(prefs.active_page().tabs_row, None);
        let page = prefs.active_page_mut();
        page.pinned = vec![
            app("A", "C:\\a.exe"),
            app("B", "C:\\b.exe"),
            app("C", "C:\\c.exe"),
        ];
        assert!(prefs.set_tabs_row(Some(2)));
        let round = StartMenuPrefs::parse_and_validate(&prefs.to_json_pretty()).unwrap();
        assert_eq!(round.active_page().tabs_row, Some(2));
        assert!(prefs.set_tabs_row(Some(99)));
        assert_eq!(prefs.active_page().tabs_row, Some(3));
        assert!(prefs.set_tabs_row(None));
        assert_eq!(prefs.active_page().tabs_row, None);
        let huge = prefs
            .to_json_pretty()
            .replace("\"pinned\": [", "\"tabs_row\": 999, \"pinned\": [");
        assert_eq!(
            StartMenuPrefs::parse_and_validate(&huge)
                .unwrap()
                .active_page()
                .tabs_row,
            Some(3)
        );
    }
    #[test]
    fn reorder_group_moves_to_target_and_ignores_invalid() {
        let mut prefs = StartMenuPrefs::default();
        let a = prefs.add_group("A", vec![]).unwrap();
        let b = prefs.add_group("B", vec![]).unwrap();
        let c = prefs.add_group("C", vec![]).unwrap();
        assert!(prefs.reorder_group(&c, 0));
        let ids: Vec<String> = prefs
            .active_page()
            .groups
            .iter()
            .map(|g| g.id.clone())
            .collect();
        assert_eq!(ids, vec![c.clone(), a.clone(), b.clone()]);
        assert!(prefs.reorder_group(&c, 99));
        let ids: Vec<String> = prefs
            .active_page()
            .groups
            .iter()
            .map(|g| g.id.clone())
            .collect();
        assert_eq!(ids, vec![a.clone(), b.clone(), c.clone()]);
        assert!(!prefs.reorder_group("missing", 0));
        assert!(!prefs.reorder_group(&a, 0));
    }

    #[test]
    fn reorder_pinned_and_group_apps_preserves_others() {
        let mut prefs = StartMenuPrefs::default();
        let page = prefs.active_page_mut();
        page.pinned = vec![
            app("A", "C:\\a.exe"),
            app("B", "C:\\b.exe"),
            app("C", "C:\\c.exe"),
        ];
        assert!(prefs.reorder_pinned("C:\\c.exe", 0));
        let names: Vec<&str> = prefs
            .active_page()
            .pinned
            .iter()
            .map(|a| a.name.as_str())
            .collect();
        assert_eq!(names, vec!["C", "A", "B"]);
        assert!(prefs.reorder_pinned("C:\\c.exe", 99));
        let names: Vec<&str> = prefs
            .active_page()
            .pinned
            .iter()
            .map(|a| a.name.as_str())
            .collect();
        assert_eq!(names, vec!["A", "B", "C"]);
        assert!(!prefs.reorder_pinned("C:\\c.exe", 2));
        assert!(!prefs.reorder_pinned("C:\\missing.exe", 0));

        let g = prefs
            .add_group(
                "G",
                vec![
                    app("A", "C:\\a.exe"),
                    app("B", "C:\\b.exe"),
                    app("C", "C:\\c.exe"),
                ],
            )
            .unwrap();
        assert!(prefs.reorder_group_app(&g, "C:\\a.exe", 2));
        let names: Vec<&str> = prefs.active_page().groups[0]
            .apps
            .iter()
            .map(|a| a.name.as_str())
            .collect();
        assert_eq!(names, vec!["B", "C", "A"]);
        assert!(prefs.reorder_group_app(&g, "C:\\b.exe", 99));
        let names: Vec<&str> = prefs.active_page().groups[0]
            .apps
            .iter()
            .map(|a| a.name.as_str())
            .collect();
        assert_eq!(names, vec!["C", "A", "B"]);
        assert!(!prefs.reorder_group_app(&g, "C:\\b.exe", 2));
        assert!(!prefs.reorder_group_app("missing", "C:\\b.exe", 0));
        assert!(!prefs.reorder_group_app(&g, "C:\\missing.exe", 0));
    }

    #[test]
    fn add_group_rejects_empty_name_and_empty_untitled_roundtrips() {
        let mut prefs = StartMenuPrefs::default();
        let id = prefs
            .add_group("Media", vec![app("Blender", "C:\\b.exe")])
            .unwrap();
        assert_eq!(prefs.active_page().active_group, id);
        assert_eq!(prefs.active_page().groups[0].apps.len(), 1);
        assert!(prefs.add_group("   ", vec![]).is_none());

        let mut prefs = StartMenuPrefs::default();
        let id = prefs.add_empty_group().unwrap();
        assert_eq!(prefs.active_page().groups[0].name, "");
        let json = prefs.to_json_pretty();
        let parsed = StartMenuPrefs::parse_and_validate(&json).unwrap();
        assert_eq!(parsed, prefs);

        assert!(prefs.set_group_name(&id, "  Mis apps  "));
        assert_eq!(prefs.active_page().groups[0].name, "Mis apps");
        let long = "a".repeat(MAX_START_MENU_GROUP_NAME_CHARS + 10);
        assert!(prefs.set_group_name(&id, &long));
        assert_eq!(
            prefs.active_page().groups[0].name.chars().count(),
            MAX_START_MENU_GROUP_NAME_CHARS
        );
        assert!(!prefs.set_group_name("missing", "x"));
    }

    #[test]
    fn move_pinned_and_group_apps_between_tabs() {
        let mut prefs = StartMenuPrefs::default();
        let g1 = prefs
            .add_group("G1", vec![app("Notepad", "C:\\Windows\\notepad.exe")])
            .unwrap();
        let g2 = prefs.add_group("G2", vec![]).unwrap();
        prefs
            .active_page_mut()
            .pinned
            .push(app("Calc", "C:\\Windows\\calc.exe"));

        assert!(prefs.move_pinned_to_group("C:\\Windows\\calc.exe", &g1));
        assert!(!prefs.is_pinned("C:\\Windows\\calc.exe"));
        assert_eq!(prefs.active_page().groups[0].apps.len(), 2);
        assert_eq!(prefs.active_page().active_group, g1);

        assert!(prefs.move_group_app_to_group(&g1, "C:\\Windows\\notepad.exe", &g2));
        assert_eq!(prefs.active_page().groups[0].apps.len(), 1);
        assert_eq!(prefs.active_page().groups[1].apps.len(), 1);
        assert!(!prefs.move_group_app_to_group(&g2, "C:\\Windows\\notepad.exe", &g2));
        assert!(!prefs.move_group_app_to_group("missing", "C:\\Windows\\notepad.exe", &g1));
    }
    #[test]
    fn move_group_app_to_pinned_inserts_at_index_and_validates() {
        let mut prefs = StartMenuPrefs::default();
        let g = prefs
            .add_group(
                "G",
                vec![
                    app("A", "C:\\a.exe"),
                    app("B", "C:\\b.exe"),
                    app("C", "C:\\c.exe"),
                ],
            )
            .unwrap();
        prefs
            .active_page_mut()
            .pinned
            .push(app("Pinned", "C:\\p.exe"));
        assert!(prefs.move_group_app_to_pinned(&g, "C:\\b.exe", 0));
        let paths = |prefs: &StartMenuPrefs| -> Vec<String> {
            prefs
                .active_page()
                .pinned
                .iter()
                .map(|a| a.launch_path.clone())
                .collect()
        };
        assert_eq!(paths(&prefs), vec!["C:\\b.exe", "C:\\p.exe"]);
        assert_eq!(prefs.active_page().groups[0].apps.len(), 2);
        assert!(prefs.move_group_app_to_pinned(&g, "C:\\a.exe", 99));
        assert_eq!(paths(&prefs), vec!["C:\\b.exe", "C:\\p.exe", "C:\\a.exe"]);
        assert!(!prefs.move_group_app_to_pinned(&g, "C:\\missing.exe", 0));
        assert!(!prefs.move_group_app_to_pinned("missing", "C:\\c.exe", 0));
        prefs.active_page_mut().pinned.push(app("Dup", "C:\\c.exe"));
        assert!(!prefs.move_group_app_to_pinned(&g, "C:\\c.exe", 0));
        assert_eq!(prefs.active_page().groups[0].apps.len(), 1);
    }
    #[test]
    fn remove_group_app_removes_only_matching_app() {
        let mut prefs = StartMenuPrefs::default();
        let g = prefs
            .add_group(
                "G",
                vec![
                    app("A", "C:\\a.exe"),
                    app("B", "C:\\b.exe"),
                    app("C", "C:\\c.exe"),
                ],
            )
            .unwrap();
        assert!(prefs.remove_group_app(&g, "c:\\B.EXE"));
        let names: Vec<String> = prefs.active_page().groups[0]
            .apps
            .iter()
            .map(|a| a.name.clone())
            .collect();
        assert_eq!(names, vec!["A", "C"]);
        assert!(!prefs.remove_group_app(&g, "C:\\missing.exe"));
        assert!(!prefs.remove_group_app("missing", "C:\\a.exe"));
        assert_eq!(prefs.active_page().groups[0].apps.len(), 2);
    }
    #[test]
    fn move_group_app_to_pinned_rejects_when_pinned_is_full() {
        let mut prefs = StartMenuPrefs::default();
        let g = prefs.add_group("G", vec![app("A", "C:\\a.exe")]).unwrap();
        prefs.active_page_mut().pinned = (0..MAX_START_MENU_PINNED)
            .map(|i| app(&format!("P{i}"), &format!("C:\\p{i}.exe")))
            .collect();
        assert!(!prefs.move_group_app_to_pinned(&g, "C:\\a.exe", 0));
        assert_eq!(prefs.active_page().groups[0].apps.len(), 1);
        assert_eq!(prefs.active_page().pinned.len(), MAX_START_MENU_PINNED);
    }

    #[test]
    fn move_app_between_pages_pinned_and_group_variants() {
        let mut prefs = StartMenuPrefs::default();
        let p1 = BASE_START_MENU_PAGE_ID.to_string();
        let p2 = prefs.add_page().unwrap();
        prefs.set_active_page(&p1);
        prefs.active_page_mut().pinned = vec![
            app("A", "C:\\a.exe"),
            app("B", "C:\\b.exe"),
            app("G", "C:\\g.exe"),
        ];
        let g1 = prefs.add_group("G1", vec![app("T", "C:\\t.exe")]).unwrap();
        prefs.set_active_page(&p2);
        prefs.active_page_mut().pinned = vec![app("P", "C:\\p.exe")];
        let g2 = prefs.add_empty_group().unwrap();

        // pinned -> pinned inserts at index
        assert!(prefs.move_app_to_page_pinned(&p1, None, "C:\\a.exe", &p2, 0));
        let p2_paths: Vec<String> = prefs.pages[1]
            .pinned
            .iter()
            .map(|a| a.launch_path.clone())
            .collect();
        assert_eq!(p2_paths, vec!["C:\\a.exe", "C:\\p.exe"]);
        assert_eq!(prefs.pages[0].pinned.len(), 2);

        // pinned -> group appends and activates the group
        assert!(prefs.move_app_to_page_group(&p1, None, "C:\\g.exe", &p2, &g2));
        assert_eq!(prefs.pages[1].active_group, g2);
        let g2_apps: Vec<String> = prefs.pages[1]
            .groups
            .iter()
            .find(|g| g.id == g2)
            .unwrap()
            .apps
            .iter()
            .map(|a| a.launch_path.clone())
            .collect();
        assert_eq!(g2_apps, vec!["C:\\g.exe"]);
        assert_eq!(prefs.pages[0].pinned.len(), 1);

        // group -> pinned clamps index to the end
        assert!(prefs.move_app_to_page_pinned(&p1, Some(&g1), "C:\\t.exe", &p2, 99));
        let p2_paths: Vec<String> = prefs.pages[1]
            .pinned
            .iter()
            .map(|a| a.launch_path.clone())
            .collect();
        assert_eq!(p2_paths, vec!["C:\\a.exe", "C:\\p.exe", "C:\\t.exe"]);
        assert!(prefs.pages[0].groups[0].apps.is_empty());

        // group -> group
        prefs.pages[0].groups[0].apps.push(app("T2", "C:\\t2.exe"));
        let g3 = {
            prefs.set_active_page(&p2);
            let g3 = prefs.add_empty_group().unwrap();
            prefs.set_active_page(&p1);
            g3
        };
        assert!(prefs.move_app_to_page_group(&p1, Some(&g1), "C:\\t2.exe", &p2, &g3));
        assert_eq!(prefs.pages[1].active_group, g3);
        assert_eq!(
            prefs.pages[1]
                .groups
                .iter()
                .find(|g| g.id == g3)
                .unwrap()
                .apps
                .len(),
            1
        );
        assert!(prefs.pages[0].groups[0].apps.is_empty());
    }

    #[test]
    fn move_app_between_pages_rejects_invalid_and_duplicates() {
        let mut prefs = StartMenuPrefs::default();
        let p1 = BASE_START_MENU_PAGE_ID.to_string();
        let p2 = prefs.add_page().unwrap();
        prefs.set_active_page(&p1);
        prefs.active_page_mut().pinned = vec![app("A", "C:\\a.exe")];
        let g1 = prefs.add_group("G1", vec![app("B", "C:\\b.exe")]).unwrap();
        prefs.set_active_page(&p2);
        prefs.active_page_mut().pinned = vec![app("Dup", "c:\\a.exe")];
        let g2 = prefs.add_empty_group().unwrap();

        // Same page, missing page, missing group, missing app.
        assert!(!prefs.move_app_to_page_pinned(&p1, None, "C:\\a.exe", &p1, 0));
        assert!(!prefs.move_app_to_page_pinned("missing", None, "C:\\a.exe", &p2, 0));
        assert!(!prefs.move_app_to_page_group(&p1, None, "C:\\a.exe", &p2, "missing"));
        assert!(!prefs.move_app_to_page_pinned(&p1, Some("missing"), "C:\\b.exe", &p2, 0));
        assert!(!prefs.move_app_to_page_pinned(&p1, None, "C:\\missing.exe", &p2, 0));

        // Duplicate in destination pinned/group keeps both pages intact.
        assert!(!prefs.move_app_to_page_pinned(&p1, None, "C:\\a.exe", &p2, 0));
        assert_eq!(prefs.pages[0].pinned.len(), 1);
        assert_eq!(prefs.pages[1].pinned.len(), 1);
        prefs.pages[1]
            .groups
            .iter_mut()
            .find(|g| g.id == g2)
            .unwrap()
            .apps
            .push(app("Dup", "C:\\B.EXE"));
        assert!(!prefs.move_app_to_page_group(&p1, Some(&g1), "C:\\b.exe", &p2, &g2));
        assert_eq!(prefs.pages[0].groups[0].apps.len(), 1);
        assert_eq!(prefs.pages[1].groups[0].apps.len(), 1);

        // Destination pinned full.
        prefs.pages[1].pinned = (0..MAX_START_MENU_PINNED)
            .map(|i| app(&format!("P{i}"), &format!("C:\\p{i}.exe")))
            .collect();
        assert!(!prefs.move_app_to_page_pinned(&p1, None, "C:\\a.exe", &p2, 0));
        assert_eq!(prefs.pages[0].pinned.len(), 1);

        // Destination group full.
        prefs.pages[1].groups[0].apps = (0..MAX_START_MENU_GROUP_APPS)
            .map(|i| app(&format!("Q{i}"), &format!("C:\\q{i}.exe")))
            .collect();
        assert!(!prefs.move_app_to_page_group(&p1, None, "C:\\a.exe", &p2, &g2));
        assert_eq!(prefs.pages[0].pinned.len(), 1);
        assert_eq!(
            prefs.pages[1].groups[0].apps.len(),
            MAX_START_MENU_GROUP_APPS
        );
    }

    #[test]
    fn an_app_pinned_on_another_page_is_unpinned_there() {
        let mut prefs = StartMenuPrefs::default();
        assert_eq!(prefs.toggle_pin(&app("Note", "C:\\n.exe")), Ok(true));
        prefs.add_page().unwrap();
        assert!(prefs.is_pinned("C:\\n.exe"));
        assert_eq!(prefs.toggle_pin(&app("Note", "C:\\n.exe")), Ok(false));
        assert!(!prefs.is_pinned("C:\\n.exe"));
        assert!(prefs.pages.iter().all(|p| p.pinned.is_empty()));
        assert_eq!(
            prefs.toggle_pin(&app("", "C:\\n.exe")),
            Err("invalid app".to_string())
        );
    }

    #[test]
    fn pins_that_do_not_fit_go_to_the_next_pages() {
        let mut prefs = StartMenuPrefs::default();
        for i in 0..5 {
            let path = format!("C:\\{i}.exe");
            assert_eq!(prefs.toggle_pin(&app(&i.to_string(), &path)), Ok(true));
        }
        prefs.spill_pinned(|_| 2);
        let names = |p: &StartMenuPrefs| -> Vec<String> {
            p.pages
                .iter()
                .map(|p| p.pinned.iter().map(|a| a.name.as_str()).collect())
                .collect()
        };
        assert_eq!(names(&prefs), ["01", "23", "4"]);
        assert_eq!(prefs.active_page, "page-1");
        assert_eq!(prefs.pinned_page_index("C:\\4.exe"), Some(2));

        // Full pages are passed over; at the page limit nothing is lost.
        prefs.toggle_pin(&app("5", "C:\\5.exe")).unwrap();
        prefs.spill_pinned(|_| 2);
        assert_eq!(names(&prefs), ["01", "23", "45"]);
        while prefs.add_page().is_some() {}
        prefs.set_active_page("page-1");
        prefs.spill_pinned(|_| 0);
        let left: usize = prefs.pages.iter().map(|p| p.pinned.len()).sum();
        assert_eq!(left, 6);
    }

    #[test]
    fn parse_clamps_untrusted_pages_and_groups() {
        let raw = r#"{
            "schema_version": 1,
            "active_page": "page-1",
            "pages": [
                { "id": "page-1", "active_group": "g", "groups": [
                    { "id": "g", "name": "  Tab\u0007  ", "apps": [] },
                    { "id": "g", "name": "Dup", "apps": [] }
                ], "pinned": [] },
                { "id": "page-1", "active_group": "", "groups": [], "pinned": [] }
            ]
        }"#;
        let prefs = StartMenuPrefs::parse_and_validate(raw).unwrap();
        assert_eq!(prefs.pages.len(), 2);
        assert_eq!(prefs.pages[0].groups.len(), 2);
        assert_eq!(prefs.pages[0].groups[0].name, "Tab");
        assert_ne!(prefs.pages[0].groups[0].id, prefs.pages[0].groups[1].id);
        assert_ne!(prefs.pages[0].id, prefs.pages[1].id);
    }

    #[test]
    fn page_names_default_round_trip_and_sanitize() {
        let legacy = r#"{
            "schema_version": 1,
            "active_page": "page-1",
            "pages": [{ "id": "page-1", "active_group": "", "groups": [], "pinned": [] }]
        }"#;
        let mut prefs = StartMenuPrefs::parse_and_validate(legacy).unwrap();
        assert_eq!(prefs.pages[0].name, "");
        prefs.pages[0].name = "  Trabajo\u{0007}  ".to_string();
        prefs.validate_and_clamp();
        assert_eq!(prefs.pages[0].name, "Trabajo");
        let round = StartMenuPrefs::parse_and_validate(&prefs.to_json_pretty()).unwrap();
        assert_eq!(round.pages[0].name, "Trabajo");
        assert!(prefs.set_page_name("page-1", "  Nuevo   nombre  "));
        assert_eq!(prefs.pages[0].name, "Nuevo nombre");
        assert!(prefs.set_page_name("page-1", ""));
        assert_eq!(prefs.pages[0].name, "");
        prefs.set_page_name("page-1", "Trabajo");
        let long = "x".repeat(MAX_START_MENU_PAGE_NAME_CHARS + 10);
        let json = prefs
            .to_json_pretty()
            .replace("\"Trabajo\"", &format!("\"{long}\""));
        let clamped = StartMenuPrefs::parse_and_validate(&json).unwrap();
        assert_eq!(
            clamped.pages[0].name.chars().count(),
            MAX_START_MENU_PAGE_NAME_CHARS
        );
    }

    #[test]
    fn seed_pinned_paths_accepts_drive_and_packaged_apps() {
        let mut prefs = StartMenuPrefs::default();
        prefs.seed_pinned_paths(&[
            "C:\\Windows\\notepad.exe".to_string(),
            "shell:AppsFolder\\Contoso.App_123!App".to_string(),
            "relative\\bad.exe".to_string(),
        ]);
        let pinned = &prefs.active_page().pinned;
        assert_eq!(pinned.len(), 2);
        assert_eq!(pinned[0].launch_path, "C:\\Windows\\notepad.exe");
        assert_eq!(
            pinned[1].launch_path,
            "shell:AppsFolder\\Contoso.App_123!App"
        );
    }
}
