//! Laptop panel brightness through WMI (`root\\WMI`). Called only from the brightness worker thread.
use glass_core::logging::log_msg;
use glass_core::LogLevel;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{w, Interface, BSTR, PCWSTR, VARIANT};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_CONNECT_USE_MAX_WAIT,
    WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_GENERIC_FLAG_TYPE,
};

const QUERY_TIMEOUT_MS: i32 = 5_000;

thread_local! {
    /// One connection per thread; the worker thread lives as long as the process.
    static SERVICES: RefCell<Option<IWbemServices>> = const { RefCell::new(None) };
}

/// Brightness of the built-in panel (0..1), `None` when the panel does not support it.
pub(crate) fn read_wmi_brightness() -> Option<f32> {
    // Desktops have no such panel, so a failure here is normal and not logged.
    let pct = with_services(|services| {
        let panel = first_instance(
            services,
            "SELECT CurrentBrightness FROM WmiMonitorBrightness",
        )?;
        i32::try_from(&property(&panel, w!("CurrentBrightness"))?)
    })
    .ok()?;
    Some(pct.clamp(0, 100) as f32 / 100.0)
}

pub(crate) fn write_wmi_brightness(level: f32) -> bool {
    static FAILURE_LOGGED: AtomicBool = AtomicBool::new(false);
    if !level.is_finite() {
        return false;
    }
    let pct = (level.clamp(0.0, 1.0) * 100.0).round() as u8;
    let result = with_services(|services| set_brightness(services, pct));
    if let Err(e) = &result {
        // Dragging the slider repeats the call many times.
        if !FAILURE_LOGGED.swap(true, Ordering::Relaxed) {
            log_msg(
                LogLevel::Warn,
                "brightness",
                &format!("Panel brightness could not be set through WMI: {e}"),
            );
        }
    }
    result.is_ok()
}

fn set_brightness(services: &IWbemServices, pct: u8) -> windows::core::Result<()> {
    const CLASS: &str = "WmiMonitorBrightnessMethods";
    let panel = first_instance(services, &format!("SELECT * FROM {CLASS}"))?;
    let path = BSTR::try_from(&property(&panel, w!("__PATH"))?)?;
    // SAFETY: plain COM calls; every out-pointer refers to a live local.
    unsafe {
        let mut class = None;
        services.GetObject(
            &BSTR::from(CLASS),
            WBEM_GENERIC_FLAG_TYPE(0),
            None,
            Some(&mut class),
            None,
        )?;
        let mut signature = None;
        class.ok_or(E_FAIL)?.GetMethod(
            w!("WmiSetBrightness"),
            0,
            &mut signature,
            std::ptr::null_mut(),
        )?;
        let args = signature.ok_or(E_FAIL)?.SpawnInstance(0)?;
        // WMI takes `uint32` as VT_I4 and `uint8` as VT_UI1.
        args.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0)?;
        args.Put(w!("Brightness"), 0, &VARIANT::from(pct), 0)?;
        services.ExecMethod(
            &path,
            &BSTR::from("WmiSetBrightness"),
            WBEM_GENERIC_FLAG_TYPE(0),
            None,
            &args,
            None,
            None,
        )
    }
}

/// Runs `f` on the cached connection. If it fails on a connection made earlier (the WMI service
/// may have restarted), reconnects and tries once more.
fn with_services<T>(
    f: impl Fn(&IWbemServices) -> windows::core::Result<T>,
) -> windows::core::Result<T> {
    if let Some(services) = SERVICES.with(|cell| cell.borrow().clone()) {
        if let Ok(value) = f(&services) {
            return Ok(value);
        }
    }
    let services = connect()?;
    SERVICES.with(|cell| *cell.borrow_mut() = Some(services.clone()));
    f(&services)
}

fn connect() -> windows::core::Result<IWbemServices> {
    // SAFETY: COM stays initialized for the life of the thread, so the cached proxy remains valid.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let empty = BSTR::new();
        let services = locator.ConnectServer(
            &BSTR::from("ROOT\\WMI"),
            &empty,
            &empty,
            &empty,
            WBEM_FLAG_CONNECT_USE_MAX_WAIT.0,
            &empty,
            None,
        )?;
        allow_impersonation(&services)?;
        Ok(services)
    }
}

/// WMI providers act as the caller, which the default proxy settings do not permit.
fn allow_impersonation<T: Interface>(proxy: &T) -> windows::core::Result<()> {
    // SAFETY: `proxy` is a live COM proxy.
    unsafe {
        CoSetProxyBlanket(
            &proxy.cast::<windows::core::IUnknown>()?,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
    }
}

fn first_instance(services: &IWbemServices, wql: &str) -> windows::core::Result<IWbemClassObject> {
    let mut row = [None];
    let mut returned = 0u32;
    // SAFETY: `row` and `returned` outlive the call.
    unsafe {
        let rows = services.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from(wql),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )?;
        allow_impersonation(&rows)?;
        rows.Next(QUERY_TIMEOUT_MS, &mut row, &mut returned).ok()?;
    }
    let [first] = row;
    first.ok_or_else(|| E_FAIL.into())
}

fn property(object: &IWbemClassObject, name: PCWSTR) -> windows::core::Result<VARIANT> {
    let mut value = VARIANT::default();
    // SAFETY: `name` is a static null-terminated string and `value` outlives the call.
    unsafe { object.Get(name, 0, &mut value, None, None)? };
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads real hardware state without changing it. Run by hand:
    /// `cargo test -p glass_powertools wmi_ -- --ignored --nocapture`
    #[test]
    #[ignore = "depends on the machine"]
    fn wmi_connection_and_method_signature_work() {
        with_services(|services| {
            let mut class = None;
            // SAFETY: `class` outlives the call.
            unsafe {
                services.GetObject(
                    &BSTR::from("WmiMonitorBrightnessMethods"),
                    WBEM_GENERIC_FLAG_TYPE(0),
                    None,
                    Some(&mut class),
                    None,
                )?;
            }
            class.map(drop).ok_or_else(|| E_FAIL.into())
        })
        .unwrap();
        println!("panel brightness: {:?}", read_wmi_brightness());
    }
}
