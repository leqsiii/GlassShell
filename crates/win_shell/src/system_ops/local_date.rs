//! Local date and time in the language of the user.

use super::*;

/// Local date/time parts using Win32 `GetLocalTime` (zero external time crate).
#[derive(Debug, Clone)]
pub struct LocalDateTime {
    pub year: u16,
    pub month: u16,
    pub month_short: &'static str,
    pub day: u16,
    pub weekday_idx: u16, // 0=Sun..6=Sat
    pub weekday_short: &'static str,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

impl LocalDateTime {
    pub fn now() -> Self {
        let st = unsafe { GetLocalTime() };
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        let month_short = MONTHS
            .get((st.wMonth as usize).saturating_sub(1))
            .copied()
            .unwrap_or("Jan");
        let weekday_short = DAYS.get(st.wDayOfWeek as usize).copied().unwrap_or("Mon");
        Self {
            year: st.wYear,
            month: st.wMonth,
            month_short,
            day: st.wDay,
            weekday_idx: st.wDayOfWeek,
            weekday_short,
            hour: st.wHour,
            minute: st.wMinute,
            second: st.wSecond,
        }
    }

    pub fn format_topbar(&self) -> String {
        format!(
            "{} {} {} {:02}:{:02}",
            self.month_short, self.day, self.weekday_short, self.hour, self.minute
        )
    }

    pub fn format_topbar_lang(&self, lang: glass_core::UiLang) -> String {
        self.format_topbar_configured(lang, true, false, Some(Default::default()))
    }

    /// Formats the TopBar clock according to 12/24h mode, seconds visibility, date visibility, and localization.
    pub fn format_topbar_configured(
        &self,
        lang: glass_core::UiLang,
        use_24h: bool,
        show_seconds: bool,
        date: Option<glass_core::ClockDateStyle>,
    ) -> String {
        let time_str = if use_24h {
            if show_seconds {
                format!("{:02}:{:02}:{:02}", self.hour, self.minute, self.second)
            } else {
                format!("{:02}:{:02}", self.hour, self.minute)
            }
        } else {
            let am_pm = if self.hour < 12 { "AM" } else { "PM" };
            let h12 = match self.hour % 12 {
                0 => 12,
                h => h,
            };
            if show_seconds {
                format!("{h12}:{:02}:{:02} {am_pm}", self.minute, self.second)
            } else {
                format!("{h12}:{:02} {am_pm}", self.minute)
            }
        };

        let Some(style) = date else {
            return time_str;
        };

        let m = (self.month as usize).saturating_sub(1).min(11);
        let d = (self.weekday_idx as usize).min(6);
        let (mon, wd) = match lang {
            glass_core::UiLang::Ru => {
                const M: [&str; 12] = [
                    "янв", "фев", "мар", "апр", "май", "июн", "июл", "авг", "сен", "окт", "ноя",
                    "дек",
                ];
                const D: [&str; 7] = ["Вс", "Пн", "Вт", "Ср", "Чт", "Пт", "Сб"];
                (M[m], D[d])
            }
            glass_core::UiLang::Uk => {
                const M: [&str; 12] = [
                    "січ", "лют", "бер", "кві", "тра", "чер", "лип", "сер", "вер", "жов", "лис",
                    "гру",
                ];
                const D: [&str; 7] = ["Нд", "Пн", "Вт", "Ср", "Чт", "Пт", "Сб"];
                (M[m], D[d])
            }
            _ => (self.month_short, self.weekday_short),
        };
        let en = lang == glass_core::UiLang::En;
        let day_month = if en {
            format!("{mon} {}", self.day)
        } else {
            format!("{} {mon}", self.day)
        };
        let date = match style {
            glass_core::ClockDateStyle::Full if en => format!("{day_month} {wd}"),
            glass_core::ClockDateStyle::Full => format!("{day_month}, {wd}"),
            glass_core::ClockDateStyle::DayMonth => day_month,
            glass_core::ClockDateStyle::Weekday => wd.to_string(),
            glass_core::ClockDateStyle::Numeric if en => {
                format!("{}/{}", self.month, self.day)
            }
            glass_core::ClockDateStyle::Numeric => format!("{:02}.{:02}", self.day, self.month),
        };
        format!("{date} {time_str}")
    }
}

/// Weekday and date in the interface language, e.g. "Tuesday, December 22" or "Вторник, 22 декабря".
/// Windows supplies the word order and the grammatical case. `None` if it lacks the locale.
pub fn localized_weekday_date(
    year: u16,
    month: u16,
    day: u16,
    lang: glass_core::UiLang,
) -> Option<String> {
    use windows::Win32::Globalization::{
        GetDateFormatEx, GetLocaleInfoEx, ENUM_DATE_FORMATS_FLAGS, LOCALE_SMONTHDAY,
    };
    let locale: Vec<u16> = lang.code().encode_utf16().chain(Some(0)).collect();
    let st = windows::Win32::Foundation::SYSTEMTIME {
        wYear: year,
        wMonth: month,
        wDay: day,
        ..Default::default()
    };
    let fetch = |fmt: windows::core::PCWSTR| {
        let mut buf = [0u16; 96];
        let n = unsafe {
            GetDateFormatEx(
                windows::core::PCWSTR(locale.as_ptr()),
                ENUM_DATE_FORMATS_FLAGS(0),
                Some(&st),
                fmt,
                Some(&mut buf),
                windows::core::PCWSTR::null(),
            )
        };
        (n > 1).then(|| String::from_utf16_lossy(&buf[..n as usize - 1]))
    };
    let weekday = fetch(windows::core::w!("dddd"))?;
    // The locale's own "month day" pattern: right order and grammatical case. (`DATE_MONTHDAY`
    // would do the same, but Windows rejects that flag with ERROR_INVALID_FLAGS.)
    let mut pattern = [0u16; 80];
    let n = unsafe {
        GetLocaleInfoEx(
            windows::core::PCWSTR(locale.as_ptr()),
            LOCALE_SMONTHDAY,
            Some(&mut pattern),
        )
    };
    if n <= 1 {
        return None;
    }
    let date = fetch(windows::core::PCWSTR(pattern.as_ptr()))?;
    let mut chars = weekday.chars();
    let first: String = chars.next()?.to_uppercase().collect();
    Some(format!("{first}{}, {date}", chars.as_str()))
}

/// One value of a locale (`None`: the user's regional format).
pub(super) fn locale_info(locale: Option<&str>, what: u32) -> Option<String> {
    let name: Option<Vec<u16>> = locale.map(|l| l.encode_utf16().chain(Some(0)).collect());
    let ptr = name.as_ref().map_or(windows::core::PCWSTR::null(), |n| {
        windows::core::PCWSTR(n.as_ptr())
    });
    let mut buf = [0u16; 80];
    // SAFETY: `ptr` is null or a NUL-terminated string that outlives the call.
    let n = unsafe { windows::Win32::Globalization::GetLocaleInfoEx(ptr, what, Some(&mut buf)) };
    (n > 1).then(|| String::from_utf16_lossy(&buf[..n as usize - 1]))
}

/// First day of the week from the Windows regional format: 0 = Monday … 6 = Sunday.
pub fn region_first_weekday() -> u32 {
    locale_info(None, windows::Win32::Globalization::LOCALE_IFIRSTDAYOFWEEK)
        .and_then(|v| v.parse().ok())
        .filter(|d| *d < 7)
        .unwrap_or(0)
}

/// Whether the Windows regional format uses the 24-hour clock.
pub fn region_uses_24h() -> bool {
    locale_info(None, windows::Win32::Globalization::LOCALE_ITIME).as_deref() != Some("0")
}

/// Shortest weekday names of the interface language, Monday first.
pub fn localized_short_weekdays(lang: glass_core::UiLang) -> [String; 7] {
    const FALLBACK: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
    std::array::from_fn(|i| {
        let day = windows::Win32::Globalization::LOCALE_SSHORTESTDAYNAME1 + i as u32;
        let name = locale_info(Some(lang.code()), day).unwrap_or_else(|| FALLBACK[i].into());
        let mut ch = name.chars();
        ch.next()
            .map(|c| c.to_uppercase().chain(ch).collect())
            .unwrap_or_default()
    })
}

pub fn localized_month_name(month: u16, lang: glass_core::UiLang) -> &'static str {
    let idx = (month as usize).saturating_sub(1).min(11);
    match lang {
        glass_core::UiLang::Ru => [
            "Январь",
            "Февраль",
            "Март",
            "Апрель",
            "Май",
            "Июнь",
            "Июль",
            "Август",
            "Сентябрь",
            "Октябрь",
            "Ноябрь",
            "Декабрь",
        ][idx],
        glass_core::UiLang::Uk => [
            "Січень",
            "Лютий",
            "Березень",
            "Квітень",
            "Травень",
            "Червень",
            "Липень",
            "Серпень",
            "Вересень",
            "Жовтень",
            "Листопад",
            "Грудень",
        ][idx],
        _ => [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ][idx],
    }
}
