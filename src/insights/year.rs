//! Your year in words: a recap shown from 1 Dec to 31 Jan, built only from the daily rows kept.

use super::{minutes_saved, streak, top_apps, Store};
use crate::localtime::Day;
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Year {
    pub year: i32,
    pub words: Option<u64>,
    pub dictations: Option<u64>,
    pub active_days: Option<u64>,
    pub best_month: Option<String>,
    pub best_month_words: Option<u64>,
    pub best_day: Option<Day>,
    pub best_day_words: Option<u64>,
    pub longest_streak: Option<u32>,
    pub minutes_saved: Option<u64>,
    /// App counts carry no dates, so this is the all-time top app; null when off or empty.
    pub top_app: Option<String>,
    /// Words per month, January first; null for months Insights was not running.
    pub months: Vec<Option<u64>>,
}

/// The year that is ending (this one in December, last one in January); None otherwise or with no data.
pub(super) fn recap(store: &Store, today: Day, app_insights: bool) -> Option<Year> {
    let (this_year, month, _) = today.ymd();
    let year = match month {
        12 => this_year,
        1 => this_year - 1,
        _ => return None,
    };
    let jan1 = Day::from_ymd(year, 1, 1)?;
    let end = today.min(Day::from_ymd(year, 12, 31)?);
    let began = store.streak.first_day.filter(|b| *b <= end)?;
    let start = began.max(jan1);

    let mut words = 0;
    let mut ms = 0;
    let mut dictations = 0;
    let mut active_days = 0;
    let mut per_month = [0u64; 12];
    let mut best_day: Option<(Day, u64)> = None;
    for (day, row) in store.rows.range(start..=end) {
        words += row.words;
        ms += row.ms;
        dictations += row.dictations;
        if row.dictations > 0 {
            active_days += 1;
        }
        per_month[month_index(*day)] += row.words;
        if row.words > 0 && best_day.is_none_or(|(_, w)| row.words > w) {
            best_day = Some((*day, row.words));
        }
    }

    let tracked = month_index(start)..=month_index(end);
    let mut months = Vec::with_capacity(12);
    let mut best_month: Option<(usize, u64)> = None;
    for (i, total) in per_month.iter().enumerate() {
        if !tracked.contains(&i) {
            months.push(None);
            continue;
        }
        months.push(Some(*total));
        if *total > 0 && best_month.is_none_or(|(_, w)| *total > w) {
            best_month = Some((i, *total));
        }
    }

    // ponytail: the freeze balance on 1 Jan is not stored, so the replay starts from the default.
    let mut replay = streak::Streak {
        last_evaluated: Some(start.prev()),
        first_day: Some(start),
        ..Default::default()
    };
    let active = |d: Day| d >= start && d <= end && store.active(d);
    streak::advance(&mut replay, &active, end);
    let replay = streak::with_today(&replay, active(end), end);
    // The replay's fresh freezes can bridge a gap the real streak did not, so it never beats all-time.
    let all_time = streak::with_today(&store.streak, store.active(today), today).longest;

    let top_app = if app_insights {
        top_apps(store).into_iter().next().map(|a| a.name)
    } else {
        None
    };
    Some(Year {
        year,
        words: Some(words),
        dictations: Some(dictations),
        active_days: Some(active_days),
        best_month: best_month.map(|(i, _)| format!("{year:04}-{:02}", i + 1)),
        best_month_words: best_month.map(|(_, w)| w),
        best_day: best_day.map(|(d, _)| d),
        best_day_words: best_day.map(|(_, w)| w),
        longest_streak: Some(replay.longest.min(all_time)),
        minutes_saved: Some(minutes_saved(words, ms)),
        top_app,
        months,
    })
}

fn month_index(day: Day) -> usize {
    (day.ymd().1 as usize).saturating_sub(1).min(11)
}

#[cfg(test)]
mod tests {
    use super::super::Row;
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> Day {
        Day::from_ymd(y, m, d).unwrap()
    }

    fn store_with(rows: &[(Day, u64, u64)]) -> Store {
        let mut store = Store::default();
        for (d, words, ms) in rows {
            store.rows.insert(
                *d,
                Row {
                    words: *words,
                    ms: *ms,
                    dictations: 1,
                    hours: [0; 24],
                },
            );
        }
        store.streak.first_day = rows.iter().map(|r| r.0).min();
        store.streak.longest = u32::MAX;
        store
    }

    #[test]
    fn shows_only_from_1_december_to_31_january() {
        let store = store_with(&[(day(2026, 3, 2), 100, 60_000)]);
        assert!(recap(&store, day(2026, 11, 30), false).is_none());
        assert!(recap(&store, day(2027, 2, 1), false).is_none());
        assert_eq!(recap(&store, day(2026, 12, 1), false).unwrap().year, 2026);
        assert_eq!(recap(&store, day(2027, 1, 31), false).unwrap().year, 2026);
    }

    #[test]
    fn an_empty_store_or_a_later_start_has_no_recap() {
        assert!(recap(&Store::default(), day(2026, 12, 15), true).is_none());
        let store = store_with(&[(day(2027, 1, 5), 100, 60_000)]);
        assert!(recap(&store, day(2027, 1, 20), true).is_none());
    }

    #[test]
    fn january_recaps_last_year_and_leaves_this_january_out() {
        let store = store_with(&[
            (day(2025, 12, 31), 999, 60_000),
            (day(2026, 1, 5), 100, 60_000),
            (day(2026, 3, 2), 400, 120_000),
            (day(2026, 3, 3), 200, 60_000),
            (day(2026, 12, 31), 50, 30_000),
            (day(2027, 1, 4), 777, 60_000),
        ]);
        let y = recap(&store, day(2027, 1, 10), false).unwrap();
        assert_eq!(y.year, 2026);
        assert_eq!(
            (y.words, y.dictations, y.active_days),
            (Some(750), Some(4), Some(4))
        );
        assert_eq!(y.best_month.as_deref(), Some("2026-03"));
        assert_eq!(y.best_month_words, Some(600));
        assert_eq!(
            (y.best_day, y.best_day_words),
            (Some(day(2026, 3, 2)), Some(400))
        );
        assert_eq!(y.minutes_saved, Some(minutes_saved(750, 270_000)));
        assert_eq!(y.months.len(), 12);
        assert!(y.months.iter().all(Option::is_some));
        assert_eq!(y.months[0], Some(100));
        assert_eq!(y.months[1], Some(0));
        assert_eq!(y.months[11], Some(50));
    }

    #[test]
    fn a_partial_year_has_no_numbers_for_months_before_it_began() {
        let store = store_with(&[(day(2026, 8, 17), 300, 60_000)]);
        let y = recap(&store, day(2026, 12, 2), false).unwrap();
        assert!(y.months[..7].iter().all(Option::is_none));
        assert_eq!(y.months[7], Some(300));
        assert_eq!(y.months[8..], [Some(0), Some(0), Some(0), Some(0)]);
        assert_eq!(y.best_month.as_deref(), Some("2026-08"));
    }

    #[test]
    fn a_year_with_no_words_has_no_best_month_or_day() {
        let mut store = store_with(&[(day(2026, 6, 1), 0, 0)]);
        store.rows.get_mut(&day(2026, 6, 1)).unwrap().dictations = 0;
        let y = recap(&store, day(2026, 12, 20), false).unwrap();
        assert_eq!((y.words, y.active_days), (Some(0), Some(0)));
        assert_eq!((y.best_month, y.best_day), (None, None));
        assert_eq!(y.longest_streak, Some(0));
    }

    #[test]
    fn longest_streak_counts_workdays_inside_the_year_only() {
        // 2026-12-28 is a Monday; the run goes on into January 2027, which is left out.
        let mut rows = Vec::new();
        for d in 28..=31 {
            rows.push((day(2026, 12, d), 10, 6_000));
        }
        rows.push((day(2027, 1, 1), 10, 6_000));
        rows.push((day(2027, 1, 4), 10, 6_000));
        // An earlier run of two workdays.
        rows.push((day(2026, 6, 1), 10, 6_000));
        rows.push((day(2026, 6, 2), 10, 6_000));
        let store = store_with(&rows);
        assert_eq!(
            recap(&store, day(2027, 1, 15), false)
                .unwrap()
                .longest_streak,
            Some(4)
        );
    }

    #[test]
    fn the_year_streak_never_beats_the_all_time_longest() {
        // 2026-06-01 to 03 and 06-09 to 10 are workdays; fresh freezes would bridge the gap to 5.
        let mut store = store_with(&[
            (day(2025, 11, 3), 10, 6_000),
            (day(2026, 6, 1), 10, 6_000),
            (day(2026, 6, 2), 10, 6_000),
            (day(2026, 6, 3), 10, 6_000),
            (day(2026, 6, 9), 10, 6_000),
            (day(2026, 6, 10), 10, 6_000),
        ]);
        store.streak.longest = 3;
        let y = recap(&store, day(2026, 12, 14), false).unwrap();
        assert_eq!(y.longest_streak, Some(3));
    }

    #[test]
    fn december_counts_today_toward_the_streak() {
        // 2026-12-01 and 02 are Tuesday and Wednesday.
        let store = store_with(&[(day(2026, 12, 1), 10, 6_000), (day(2026, 12, 2), 10, 6_000)]);
        assert_eq!(
            recap(&store, day(2026, 12, 2), false)
                .unwrap()
                .longest_streak,
            Some(2)
        );
    }

    #[test]
    fn top_app_shows_only_with_app_insights_on() {
        let mut store = store_with(&[(day(2026, 5, 4), 10, 6_000)]);
        store.apps.insert("Mail".into(), 5);
        store.apps.insert("Notes".into(), 9);
        assert_eq!(
            recap(&store, day(2026, 12, 9), false).unwrap().top_app,
            None
        );
        assert_eq!(
            recap(&store, day(2026, 12, 9), true)
                .unwrap()
                .top_app
                .as_deref(),
            Some("Notes")
        );
    }
}
