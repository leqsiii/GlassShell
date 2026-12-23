//! Notifications of other apps through `UserNotificationListener`, the supported Windows API.
//!
//! It needs package identity and the notification access permission of Windows, so only the Microsoft Store build uses
//! it. The portable build has no identity and keeps `wpn_sqlite.rs`. Rows leave this module in the
//! same shape, so everything after the read is shared by both builds.

use crate::notification_bridge::{xml_escape, NotificationBridgeStatus};
use crate::state_watch::Event;
use crate::system_info::run_on_mta;
use crate::wpn_sqlite::WpnRawNotification;
use glass_core::config::LogLevel;
use glass_core::logging::log_msg;
use std::sync::Arc;
use windows::core::h;
use windows::Foundation::{
    AsyncOperationCompletedHandler, EventRegistrationToken, IAsyncOperation, TypedEventHandler,
};
use windows::Security::Authorization::AppCapabilityAccess::AppCapability;
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus as Access,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

fn log(level: LogLevel, message: &str) {
    log_msg(level, "toast", message);
}

/// The wake-up event of the worker and everything that signals it: the answer of the user, a
/// change of the permission and new notifications.
pub(crate) struct ListenerSource {
    signal: Arc<Event>,
    listener: Option<UserNotificationListener>,
    changed: Option<EventRegistrationToken>,
    capability: Option<(AppCapability, EventRegistrationToken)>,
    subscribe_failed: bool,
    /// Kept until the user answers; dropping it could cancel the question.
    _request: Option<IAsyncOperation<Access>>,
}

impl ListenerSource {
    /// Asks for access if the user was never asked. Windows wants this call on the UI thread. It
    /// does not wait: the answer signals the worker.
    pub(crate) fn request() -> Option<Self> {
        let signal = Arc::new(Event::new()?);
        let request = Self::ask(&signal)
            .map_err(|e| log(LogLevel::Warn, &format!("access request failed: {e}")))
            .ok();
        let capability = Self::watch_access(&signal)
            .map_err(|e| {
                log(
                    LogLevel::Warn,
                    &format!("access changes are not watched: {e}"),
                )
            })
            .ok();
        Some(Self {
            signal,
            listener: None,
            changed: None,
            capability,
            subscribe_failed: false,
            _request: request,
        })
    }

    fn ask(signal: &Arc<Event>) -> windows::core::Result<IAsyncOperation<Access>> {
        let request = UserNotificationListener::Current()?.RequestAccessAsync()?;
        let signal = Arc::clone(signal);
        request.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| {
            Event::set(signal.raw());
            Ok(())
        }))?;
        Ok(request)
    }

    fn watch_access(
        signal: &Arc<Event>,
    ) -> windows::core::Result<(AppCapability, EventRegistrationToken)> {
        let capability = AppCapability::Create(h!("userNotificationListener"))?;
        let signal = Arc::clone(signal);
        let token = capability.AccessChanged(&TypedEventHandler::new(move |_, _| {
            Event::set(signal.raw());
            Ok(())
        }))?;
        Ok((capability, token))
    }

    pub(crate) fn event(&self) -> &Event {
        &self.signal
    }

    /// Whether the worker has to look by itself for a while after a popup: only when Windows
    /// refused the event about new notifications.
    pub(crate) fn needs_follow_up(&self) -> bool {
        self.subscribe_failed
    }

    /// Current toasts of the Notification Center, or the reason there are none.
    pub(crate) fn read(&mut self) -> Result<Vec<WpnRawNotification>, NotificationBridgeStatus> {
        let error = |e: windows::core::Error| NotificationBridgeStatus::Error(e.message());
        let listener = UserNotificationListener::Current().map_err(error)?;
        if listener.GetAccessStatus().map_err(error)? != Access::Allowed {
            return Err(NotificationBridgeStatus::NeedsAccess);
        }
        if self.changed.is_none() && !self.subscribe_failed {
            self.subscribe(&listener);
        }
        run_on_mta(read_rows)
            .unwrap_or_else(|| Err(windows::Win32::Foundation::E_FAIL.into()))
            .map_err(error)
    }

    fn subscribe(&mut self, listener: &UserNotificationListener) {
        let signal = Arc::clone(&self.signal);
        match listener.NotificationChanged(&TypedEventHandler::new(move |_, _| {
            Event::set(signal.raw());
            Ok(())
        })) {
            Ok(token) => {
                self.changed = Some(token);
                self.listener = Some(listener.clone());
            }
            Err(e) => {
                self.subscribe_failed = true;
                log(
                    LogLevel::Warn,
                    &format!("no event for new notifications, popups are the signal: {e}"),
                );
            }
        }
    }
}

impl Drop for ListenerSource {
    fn drop(&mut self) {
        if let (Some(listener), Some(token)) = (&self.listener, self.changed.take()) {
            if let Err(e) = listener.RemoveNotificationChanged(token) {
                log(LogLevel::Debug, &format!("listener not removed: {e}"));
            }
        }
        if let Some((capability, token)) = self.capability.take() {
            if let Err(e) = capability.RemoveAccessChanged(token) {
                log(LogLevel::Debug, &format!("access watch not removed: {e}"));
            }
        }
    }
}

fn read_rows() -> windows::core::Result<Vec<WpnRawNotification>> {
    let list = UserNotificationListener::Current()?
        .GetNotificationsAsync(NotificationKinds::Toast)?
        .get()?;
    let mut rows = Vec::new();
    let mut skipped = 0usize;
    for item in list {
        match read_row(&item) {
            Ok(row) => rows.push(row),
            // An app can be removed while its notification is still listed.
            Err(_) => skipped += 1,
        }
    }
    if skipped > 0 {
        log(
            LogLevel::Debug,
            &format!("{skipped} notifications could not be read"),
        );
    }
    Ok(rows)
}

fn read_row(item: &UserNotification) -> windows::core::Result<WpnRawNotification> {
    let binding = item
        .Notification()?
        .Visual()?
        .GetBinding(&KnownNotificationBindings::ToastGeneric()?)?;
    let mut texts = Vec::new();
    for text in binding.GetTextElements()? {
        texts.push(text.Text()?.to_string());
    }
    // Classic desktop apps may come without app details; the text is still worth showing.
    let (aumid, name) = item
        .AppInfo()
        .map(|app| {
            let aumid = app.AppUserModelId().map(|s| s.to_string());
            let name = app.DisplayInfo().and_then(|info| info.DisplayName());
            (
                aumid.unwrap_or_default(),
                name.map(|s| s.to_string()).unwrap_or_default(),
            )
        })
        .unwrap_or_default();
    Ok(to_row(
        item.Id()?,
        &aumid,
        &name,
        &texts,
        item.CreationTime()?.UniversalTime,
    ))
}

/// The shared code reads toast XML, so the texts are wrapped in the smallest valid toast.
fn to_row(
    id: u32,
    aumid: &str,
    app_name: &str,
    texts: &[String],
    created: i64,
) -> WpnRawNotification {
    let mut xml = String::from("<toast>");
    if !app_name.is_empty() {
        xml.push_str(&format!("<header title=\"{}\"/>", xml_escape(app_name)));
    }
    xml.push_str("<visual><binding template=\"ToastGeneric\">");
    for text in texts {
        xml.push_str(&format!("<text>{}</text>", xml_escape(text)));
    }
    xml.push_str("</binding></visual></toast>");
    WpnRawNotification {
        id,
        order: i64::from(id),
        handler_id: 0,
        aumid: aumid.to_string(),
        handler_type: String::new(),
        notif_type: "toast".to_string(),
        payload_xml: xml,
        tag: String::new(),
        group: String::new(),
        arrival_filetime: created,
        expiry_filetime: 0,
    }
}

/// Empties the Windows Notification Center with one supported call.
pub(crate) fn clear_all() -> Result<(), String> {
    run_on_mta(|| UserNotificationListener::Current()?.ClearNotifications())
        .unwrap_or_else(|| Err(windows::Win32::Foundation::E_FAIL.into()))
        .map_err(|e| e.message())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wpn_sqlite::parse_toast_xml;

    #[test]
    fn a_row_keeps_the_texts_and_the_app_name() {
        let texts = ["Tom & <Ann>".to_string(), "\"Hi\"".to_string()];
        let row = to_row(7, "App!Main", "R&D 'Chat'", &texts, 133_000_000_000_000_000);
        let parsed = parse_toast_xml(&row.payload_xml).expect("valid toast");
        assert_eq!(parsed.title, "Tom & <Ann>");
        assert_eq!(parsed.body, "\"Hi\"");
        assert_eq!(parsed.header_title.as_deref(), Some("R&D 'Chat'"));
        assert!(!parsed.interactive);
        assert_eq!((row.id, row.aumid.as_str()), (7, "App!Main"));
    }

    #[test]
    fn the_manifest_declares_the_capability() {
        let manifest = include_str!("../../../packaging/msix/AppxManifest.xml");
        assert!(manifest.contains("<uap3:Capability Name=\"userNotificationListener\" />"));
    }

    #[test]
    fn a_row_without_an_app_name_has_no_header() {
        let row = to_row(1, "", "", &["Text".to_string()], 0);
        let parsed = parse_toast_xml(&row.payload_xml).expect("valid toast");
        assert_eq!(parsed.header_title, None);
        assert_eq!(parsed.title, "Text");
    }
}
