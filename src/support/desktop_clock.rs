use crate::support::time::Clock;

const SCHEMA: &str = "org.gnome.desktop.interface";
const KEY: &str = "clock-format";

pub(crate) fn read() {
    static READ: std::sync::Once = std::sync::Once::new();
    READ.call_once(|| {
        crate::support::desktop_setting::follow(SCHEMA, KEY, |value| {
            value.str().is_some_and(|format| {
                adopt(format);
                true
            })
        });
        watch_sleep();
    });
}

const SLEEP_CHECK_SECS: u32 = 60;
const SLEEP_GAP_US: i64 = 60_000_000;

// GLib timers count awake time only, so a wall clock ahead of the awake clock means a sleep.
fn woke_from_sleep(wall_delta_us: i64, awake_delta_us: i64) -> bool {
    wall_delta_us.saturating_sub(awake_delta_us) > SLEEP_GAP_US
}

fn watch_sleep() {
    let last = std::cell::Cell::new((glib::real_time(), glib::monotonic_time()));
    glib::timeout_add_seconds_local(SLEEP_CHECK_SECS, move || {
        let now = (glib::real_time(), glib::monotonic_time());
        let (wall, awake) = last.replace(now);
        if woke_from_sleep(now.0 - wall, now.1 - awake) {
            crate::application::emit(crate::application::Signal::Clock);
        }
        glib::ControlFlow::Continue
    });
}

fn adopt(value: &str) {
    let Some(clock) = clock_of(value) else {
        return;
    };
    if crate::support::time::clock() != clock {
        crate::support::time::set_clock(clock);
        crate::application::emit(crate::application::Signal::Clock);
    }
}

fn clock_of(value: &str) -> Option<Clock> {
    match value {
        "12h" => Some(Clock::Twelve),
        "24h" => Some(Clock::TwentyFour),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{clock_of, woke_from_sleep};
    use crate::support::time::Clock;

    const MINUTE_US: i64 = 60_000_000;

    #[test]
    fn wall_clock_ahead_means_sleep() {
        // One minute awake, but eight hours on the wall.
        assert!(woke_from_sleep(480 * MINUTE_US, MINUTE_US));
        assert!(!woke_from_sleep(MINUTE_US, MINUTE_US));
        assert!(!woke_from_sleep(MINUTE_US + 5_000_000, MINUTE_US));
        assert!(!woke_from_sleep(-480 * MINUTE_US, MINUTE_US));
    }

    #[test]
    fn gnome_value_names_its_clock() {
        assert_eq!(clock_of("12h"), Some(Clock::Twelve));
        assert_eq!(clock_of("24h"), Some(Clock::TwentyFour));
        assert_eq!(clock_of(""), None);
    }
}
