//! Small rules of the backup settings and job.

/// Norms the text to `HH:MM`. Wrong text falls back to 02:00, as the old `_parse_hhmm`.
pub fn format_hhmm(text: &str) -> String {
    let Some((hour, minute)) = text.trim().split_once(':') else {
        return "02:00".to_owned();
    };
    let (Ok(hour), Ok(minute)) = (hour.trim().parse::<u32>(), minute.trim().parse::<u32>()) else {
        return "02:00".to_owned();
    };
    if hour <= 23 && minute <= 59 {
        format!("{hour:02}:{minute:02}")
    } else {
        "02:00".to_owned()
    }
}
