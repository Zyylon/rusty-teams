//! The keyboard among the meetings of the calendar.

use app_calendar::views::calendar_agenda::AGENDA_TAG;
use app_calendar::views::calendar_view::{CALENDAR_PANELS_TAG, CALENDAR_SPAN_BUTTON_TAG};
use app_calendar::views::meeting_keys::MEETING_CURSOR_TAG;
use app_calendar_state::CalendarState;
use chatsvc::CalendarEvent;
use chrono::{Local, NaiveDate, NaiveTime, TimeDelta, TimeZone};
use gpui_kit::{
    Bounds, Context, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext, point, px, size,
};

use super::calendar_speech_tests::{
    OPEN_CARD, calendar_page, change_calendar, click, november, running_side_by_side, show,
};
use super::calls_page_key_tests::{focused_name, names, press_key, tab_to};
use super::chat_list_speech_tests::{nodes, row_with_the_keyboard, rows_until_the_end};
use crate::app_state::AppState;
use crate::call::calendar_prefs::TimeScale;
use crate::call::week_grid::CalendarSpan;
use crate::i18n::locale_test_lock;
use crate::layout_guard::frames::collect;

const ALL_DAY_LINES_TAG: &str = "calendar-all-day-lines";
/// Narrower than the hours beside the days.
const HOURS: Pixels = px(40.);
const PINNED_DAY: Pixels = px(40.);

fn meetings(cx: &mut TestAppContext, span: CalendarSpan) -> (VisualTestContext, Entity<AppState>) {
    let (mut visual, app) = calendar_page(cx);
    visual.update(|window, _| window.activate_window());
    change_calendar(&mut visual, &app, |calendar, cx| {
        calendar.show_calendar_day(november(16), cx);
    });
    show(&mut visual, &app, span);
    tab_to(&mut visual, MEETING_CURSOR_TAG);
    (visual, app)
}

fn on(visual: &mut VisualTestContext) -> String {
    row_with_the_keyboard(visual).1
}

/// Presses the key until the keyboard is on the meeting with this start of its name.
fn go_to(visual: &mut VisualTestContext, key: &str, name: &str) {
    for _ in 0..60 {
        if on(visual).starts_with(name) {
            return;
        }
        visual.simulate_keystrokes(key);
    }
    panic!("{key} doesn't reach {name}");
}

const VIEWS: [CalendarSpan; 4] = [
    CalendarSpan::Day,
    CalendarSpan::Week,
    CalendarSpan::Month,
    CalendarSpan::Agenda,
];

fn go_to_standup(visual: &mut VisualTestContext) {
    for _ in 0..60 {
        let name = on(visual);
        if name.starts_with("Team standup") {
            return;
        }
        // The month begins with a Sunday without meetings.
        let has_none = name.starts_with("Sunday");
        visual.simulate_keystrokes(if has_none { "right" } else { "down" });
    }
    panic!("no standup");
}

fn ring(visual: &mut VisualTestContext) -> Bounds<Pixels> {
    visual.run_until_parked();
    visual.update(|window, cx| window.draw(cx).clear(cx));
    visual.debug_bounds(MEETING_CURSOR_TAG).expect("a ring")
}

/// The part of the name before the time.
fn subjects(walk: &[(String, String)]) -> Vec<String> {
    let first_words = |name: String| name.split(", ").next().unwrap_or_default().to_owned();
    names(walk).into_iter().map(first_words).collect()
}

#[gpui_kit::test]
fn the_arrow_keys_go_through_the_week_in_the_order_of_time(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, _) = meetings(cx, CalendarSpan::WorkWeek);
    let walk = rows_until_the_end(&mut visual, "down");
    assert_eq!(
        subjects(&walk),
        [
            "Jonas Ortega: vacation",
            "Team standup",
            "Release review",
            "Customer sync",
            "Lena Brandt away",
            "Team standup",
            "Winter holiday",
            "Canceled: Vendor check-in",
            "Architecture deep dive",
            "Team offsite",
            "Q4 all-hands",
            "Following: Design office hours",
            "Lena Brandt's birthday",
            "Sprint retro",
        ]
    );
    let mut back = rows_until_the_end(&mut visual, "up");
    back.reverse();
    assert_eq!(walk, back);
    visual.simulate_keystrokes("end");
    assert!(on(&mut visual).starts_with("Sprint retro"));
    visual.simulate_keystrokes("home");
    assert!(on(&mut visual).starts_with("Jonas Ortega: vacation"));
}

#[gpui_kit::test]
fn the_side_keys_go_to_about_the_same_time_of_another_day(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, _) = meetings(cx, CalendarSpan::Week);
    go_to(&mut visual, "down", "Customer sync");
    for (key, subject) in [
        ("right", "Team standup, Tue"),
        ("right", "Canceled: Vendor check-in"),
        ("right", "Q4 all-hands"),
        ("right", "Sprint retro"),
        ("right", "Sprint retro"),
        ("left", "Following: Design office hours"),
        ("left", "Architecture deep dive"),
        ("home", "Jonas Ortega: vacation"),
        ("right", "Lena Brandt away"),
    ] {
        visual.simulate_keystrokes(key);
        let name = on(&mut visual);
        assert!(name.starts_with(subject), "{key}: {name}");
    }
}

#[gpui_kit::test]
fn the_keys_reach_everything_in_the_month(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, app) = meetings(cx, CalendarSpan::Month);
    for (key, name) in [
        ("down", "Sunday, November 8, 2026"),
        ("up", "Sunday, November 1, 2026"),
        ("right", "Monday, November 2, 2026"),
        ("down", "Jonas Ortega: vacation"),
        ("down", "Team standup"),
        ("down", "+2 more, Monday, November 2, 2026"),
        ("down", "Monday, November 9, 2026"),
        ("up", "+2 more, Monday, November 2, 2026"),
    ] {
        visual.simulate_keystrokes(key);
        let now = on(&mut visual);
        assert!(now.starts_with(name), "{key}: {now}");
    }
    press_key(&mut visual, "enter");
    collect(&mut visual, None);
    let shown = visual.update(|_, cx| {
        let calendar = app_calendar_state::calendar(&app, cx).read(cx);
        (calendar.calendar_week.span, calendar.calendar_dates()[0])
    });
    assert_eq!(shown, (CalendarSpan::Day, november(2)));
    assert!(on(&mut visual).starts_with("Jonas Ortega: vacation"));
}

#[gpui_kit::test]
fn the_list_of_days_says_the_day_of_a_meeting_that_goes_on(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, _) = meetings(cx, CalendarSpan::Agenda);
    let walk = names(&rows_until_the_end(&mut visual, "down"));
    let offsite: Vec<&String> = walk.iter().filter(|one| one.contains("offsite")).collect();
    assert!(offsite[0].starts_with("Team offsite, All day"));
    assert!(offsite[1].starts_with("Friday, November 20, 2026, Team offsite, All day"));
    let mut once = walk.clone();
    once.dedup();
    assert_eq!(walk, once);
}

#[gpui_kit::test]
fn enter_opens_the_meeting_and_escape_goes_back_to_it(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, app) = meetings(cx, CalendarSpan::Day);
    for span in VIEWS {
        show(&mut visual, &app, span);
        for key in ["enter", "space"] {
            go_to_standup(&mut visual);
            let meeting = on(&mut visual);
            press_key(&mut visual, key);
            collect(&mut visual, None);
            assert_eq!(nodes(&mut visual, "Button", OPEN_CARD).len(), 1, "{span:?}");
            press_key(&mut visual, "escape");
            collect(&mut visual, None);
            assert!(nodes(&mut visual, "Button", OPEN_CARD).is_empty());
            assert_eq!(on(&mut visual), meeting, "{span:?} {key}");
        }
    }
}

#[gpui_kit::test]
fn the_menu_key_opens_the_menu_of_the_meeting(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, app) = meetings(cx, CalendarSpan::Day);
    for span in VIEWS {
        show(&mut visual, &app, span);
        go_to_standup(&mut visual);
        let meeting = on(&mut visual);
        visual.simulate_keystrokes("shift-f10");
        visual.run_until_parked();
        collect(&mut visual, None);
        let entries = nodes(&mut visual, "MenuItem", "");
        assert!(!entries.is_empty(), "{span:?}");
        assert!(
            nodes(&mut visual, "MenuItem", "Copy join").len() == 1,
            "{entries:?}"
        );
        press_key(&mut visual, "escape");
        assert_eq!(on(&mut visual), meeting, "{span:?}");
    }
    // The number of a day has no menu.
    show(&mut visual, &app, CalendarSpan::Month);
    let day = on(&mut visual);
    visual.simulate_keystrokes("shift-f10");
    visual.run_until_parked();
    assert_eq!(on(&mut visual), day);
}

/// At these minutes of a day.
fn meeting_at(date: NaiveDate, minute: i64, subject: &str) -> CalendarEvent {
    let time = date.and_time(NaiveTime::MIN) + TimeDelta::minutes(minute);
    // The change to summer time leaves out an hour.
    let start = [time, time + TimeDelta::hours(1)]
        .iter()
        .find_map(|time| Local.from_local_datetime(time).earliest())
        .unwrap();
    CalendarEvent {
        object_id: subject.into(),
        subject: subject.into(),
        start: start.to_utc(),
        end: (start + TimeDelta::minutes(30)).to_utc(),
        ..CalendarEvent::default()
    }
}

/// The list of days asks for no more, which would bring the meetings of the demo back.
fn load_all_days(calendar: &mut CalendarState, cx: &mut Context<CalendarState>) {
    for _ in 0..20 {
        calendar.extend_agenda(cx);
    }
}

/// Today with these meetings. The keyboard was at none of them yet.
fn show_today_with(
    cx: &mut TestAppContext,
    span: CalendarSpan,
    events: Vec<CalendarEvent>,
) -> (VisualTestContext, Entity<AppState>) {
    let (mut visual, app) = calendar_page(cx);
    visual.simulate_resize(size(px(1400.), px(500.)));
    change_calendar(&mut visual, &app, |calendar, cx| {
        calendar.set_calendar_span(span, cx);
        calendar.show_calendar_date(Local::now().date_naive(), cx);
        load_all_days(calendar, cx);
        calendar.calendar_week.events = events;
    });
    (visual, app)
}

/// Shows today with these meetings, and goes to them with the Tab key.
fn today_with(
    cx: &mut TestAppContext,
    span: CalendarSpan,
    events: Vec<CalendarEvent>,
) -> (VisualTestContext, Entity<AppState>) {
    let (mut visual, app) = show_today_with(cx, span, events);
    tab_to(&mut visual, MEETING_CURSOR_TAG);
    (visual, app)
}

fn vacation() -> CalendarEvent {
    let mut vacation = meeting_at(Local::now().date_naive(), 0, "Vacation");
    vacation.end = vacation.start + TimeDelta::days(2);
    vacation
}

#[gpui_kit::test]
fn the_keyboard_starts_at_the_meeting_that_is_on(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let mut events = running_side_by_side(2);
    events.push(vacation());
    let (mut visual, _) = today_with(cx, CalendarSpan::Day, events);
    let start = on(&mut visual);
    assert!(start.starts_with("Huddle 1"), "{start}");
}

#[gpui_kit::test]
fn the_keyboard_starts_at_the_last_meeting_when_all_are_over(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let mut events = running_side_by_side(2);
    for event in &mut events {
        event.end = event.start + TimeDelta::seconds(1);
    }
    events.push(vacation());
    let (mut visual, _) = today_with(cx, CalendarSpan::Day, events);
    let start = on(&mut visual);
    assert!(start.starts_with("Huddle 2"), "{start}");
}

#[gpui_kit::test]
fn enter_after_a_click_beside_the_meetings_opens_none(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, _) = meetings(cx, CalendarSpan::WorkWeek);
    go_to(&mut visual, "down", "Customer sync");
    let customer = ring(&mut visual);
    let free = customer.center() + point(px(0.), customer.size.height * 2.);
    visual.simulate_click(free, Modifiers::default());
    for key in ["enter", "space", "shift-f10"] {
        press_key(&mut visual, key);
        collect(&mut visual, None);
        assert!(nodes(&mut visual, "Button", OPEN_CARD).is_empty());
        assert!(nodes(&mut visual, "MenuItem", "").is_empty());
        assert!(on(&mut visual).is_empty(), "{key}");
        assert!(visual.debug_bounds(MEETING_CURSOR_TAG).is_none());
    }
    // The first key only shows where the keyboard is.
    visual.simulate_keystrokes("down");
    assert!(on(&mut visual).starts_with("Customer sync"));
    for (key, name) in [("end", "Sprint retro"), ("home", "Jonas Ortega: vacation")] {
        visual.simulate_click(free, Modifiers::default());
        visual.simulate_keystrokes(key);
        assert!(on(&mut visual).starts_with(name));
    }
}

/// A long meeting whose start is above the hours in view.
#[gpui_kit::test]
fn a_click_on_a_meeting_moves_nothing_when_its_card_closes(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, app) = meetings(cx, CalendarSpan::WorkWeek);
    visual.simulate_resize(size(px(1400.), px(500.)));
    change_calendar(&mut visual, &app, |calendar, _| {
        let mut long = meeting_at(november(17), 300, "Long");
        long.end = long.start + TimeDelta::hours(12);
        calendar.calendar_week.events = vec![long, meeting_at(november(18), 1080, "Late")];
    });
    visual.simulate_keystrokes("end");
    ring(&mut visual);
    let tag = "calendar-event/Long";
    let before = visual.debug_bounds(tag).unwrap();
    let page = visual.debug_bounds(CALENDAR_PANELS_TAG).unwrap();
    assert!(before.top() < page.top());
    let seen = point(before.center().x, before.bottom() - px(40.));
    assert!(page.contains(&seen));
    visual.simulate_click(seen, Modifiers::default());
    collect(&mut visual, None);
    press_key(&mut visual, "escape");
    collect(&mut visual, None);
    assert_eq!(visual.debug_bounds(tag).unwrap(), before);
    visual.simulate_keystrokes("down");
    let now = on(&mut visual);
    assert!(now.starts_with("Long"), "{now}");
}

#[gpui_kit::test]
fn the_keyboard_stays_at_a_meeting_that_is_moved_or_renamed(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, app) = meetings(cx, CalendarSpan::WorkWeek);
    visual.simulate_resize(size(px(1400.), px(500.)));
    go_to(&mut visual, "down", "Release review");
    change_calendar(&mut visual, &app, |calendar, _| {
        let events = &mut calendar.calendar_week.events;
        let review = events
            .iter_mut()
            .find(|one| one.subject == "Release review");
        let review = review.unwrap();
        review.subject = "Release party".into();
        review.start += TimeDelta::days(3) + TimeDelta::hours(8);
        review.end += TimeDelta::days(3) + TimeDelta::hours(8);
    });
    let now = on(&mut visual);
    assert!(now.starts_with("Release party, Thu"), "{now}");
    let (ring, page) = (
        ring(&mut visual),
        visual.debug_bounds(CALENDAR_PANELS_TAG).unwrap(),
    );
    assert!(
        ring.top() >= page.top() && ring.bottom() <= page.bottom(),
        "{ring:?} {page:?}"
    );
}

#[gpui_kit::test]
fn the_keyboard_stays_at_the_day_of_a_renamed_meeting(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, app) = meetings(cx, CalendarSpan::Agenda);
    go_to(
        &mut visual,
        "down",
        "Friday, November 20, 2026, Team offsite",
    );
    change_calendar(&mut visual, &app, |calendar, _| {
        let mut events = calendar.calendar_week.events.iter_mut();
        events
            .find(|one| one.subject == "Team offsite")
            .unwrap()
            .subject = "Team days".into();
    });
    let now = on(&mut visual);
    assert!(
        now.starts_with("Friday, November 20, 2026, Team days"),
        "{now}"
    );
}

/// Of a meeting of one minute only the top line is free, the next one lies over the rest.
#[gpui_kit::test]
fn the_menu_key_opens_the_menu_of_a_very_short_meeting(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, app) = meetings(cx, CalendarSpan::WorkWeek);
    for scale in TimeScale::ALL {
        change_calendar(&mut visual, &app, |calendar, cx| {
            calendar.update_calendar_prefs(|prefs| prefs.time_scale = scale, cx);
            let mut first = meeting_at(november(17), 600, "First");
            first.end = first.start + TimeDelta::minutes(1);
            first.online = true;
            first.join_url = Some("https://example.com/first".into());
            calendar.calendar_week.events = vec![first, meeting_at(november(17), 601, "Second")];
        });
        visual.simulate_keystrokes("home");
        assert!(on(&mut visual).starts_with("First"));
        visual.simulate_keystrokes("shift-f10");
        visual.run_until_parked();
        collect(&mut visual, None);
        // Only the first meeting has a link.
        let of_first = nodes(&mut visual, "MenuItem", "Copy join");
        assert_eq!(of_first.len(), 1, "{scale:?}");
        press_key(&mut visual, "escape");
        assert!(on(&mut visual).starts_with("First"));
    }
}

#[gpui_kit::test]
fn the_list_of_days_loads_more_before_the_keys_are_at_its_end(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, app) = meetings(cx, CalendarSpan::Agenda);
    change_calendar(&mut visual, &app, |calendar, _| {
        let many = (0..30).map(|place| meeting_at(november(17), place * 40, &format!("M{place}")));
        calendar.calendar_week.events = many.collect();
    });
    let days = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| {
            let calendar = app_calendar_state::calendar(&app, cx).read(cx);
            calendar.calendar_dates().len()
        })
    };
    let before = days(&mut visual);
    visual.simulate_keystrokes("end");
    visual.run_until_parked();
    assert!(days(&mut visual) > before);
}

/// The line of the current time is lower than the day that is pinned at the top.
#[gpui_kit::test]
fn a_meeting_right_after_the_current_time_is_below_the_pinned_day(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let now = Local::now();
    let later = |place: i64| CalendarEvent {
        subject: format!("Later {place}"),
        object_id: format!("later-{place}"),
        start: now.to_utc() + TimeDelta::days(place) + TimeDelta::seconds(20),
        end: now.to_utc() + TimeDelta::days(place) + TimeDelta::seconds(40),
        ..CalendarEvent::default()
    };
    let (mut visual, _) = today_with(cx, CalendarSpan::Agenda, (0..25).map(later).collect());
    visual.simulate_keystrokes("end home");
    assert!(on(&mut visual).starts_with("Later 0"));
    let ring = ring(&mut visual);
    let page = visual.debug_bounds(AGENDA_TAG).unwrap();
    assert!(ring.top() >= page.top() + PINNED_DAY, "{ring:?} {page:?}");
}

/// While the page shows today, it would go back to the current time.
#[gpui_kit::test]
fn the_week_stays_at_the_meeting_with_the_keyboard(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let today = Local::now().date_naive();
    let events = vec![
        meeting_at(today, 30, "First"),
        meeting_at(today, 22 * 60, "Last"),
    ];
    let (mut visual, _) = today_with(cx, CalendarSpan::Day, events);
    for (key, subject) in [("home", "First"), ("end", "Last"), ("home", "First")] {
        visual.simulate_keystrokes(key);
        assert!(on(&mut visual).starts_with(subject));
        for _ in 0..3 {
            let ring = ring(&mut visual);
            let page = visual.debug_bounds(CALENDAR_PANELS_TAG).unwrap();
            let all_day = visual.debug_bounds(ALL_DAY_LINES_TAG).unwrap();
            assert!(ring.top() >= all_day.bottom(), "{subject}: {ring:?}");
            assert!(ring.bottom() <= page.bottom(), "{subject}: {ring:?}");
        }
    }
}

#[gpui_kit::test]
fn a_meeting_of_a_colleague_far_to_the_side_is_in_view(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, _) = meetings(cx, CalendarSpan::WorkWeek);
    for person in ["Priya Nair", "Mara Lindqvist"] {
        click(&mut visual, person);
    }
    visual.simulate_resize(size(px(900.), px(600.)));
    visual.simulate_keystrokes("home");
    for key in ["right", "left"] {
        let mut people = Vec::new();
        loop {
            let name = on(&mut visual);
            let ring = ring(&mut visual);
            let page = visual.debug_bounds(CALENDAR_PANELS_TAG).unwrap();
            assert!(ring.left() >= page.left() + HOURS, "{name}: {ring:?}");
            assert!(ring.right() <= page.right(), "{name}: {ring:?}");
            people.push(name.clone());
            visual.simulate_keystrokes(key);
            if on(&mut visual) == name {
                break;
            }
        }
        for person in ["Priya Nair, ", "Mara Lindqvist, "] {
            assert!(people.iter().any(|name| name.starts_with(person)));
        }
    }
}

#[gpui_kit::test]
fn a_meeting_in_a_low_list_of_days_is_in_view(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, _) = meetings(cx, CalendarSpan::Agenda);
    visual.simulate_resize(size(px(1400.), px(420.)));
    for key in ["down", "up", "end", "home"] {
        for _ in 0..20 {
            visual.simulate_keystrokes(key);
            let ring = ring(&mut visual);
            let page = visual.debug_bounds(AGENDA_TAG).unwrap();
            let name = on(&mut visual);
            assert!(
                ring.top() >= page.top() + PINNED_DAY,
                "{key} {name}: {ring:?}"
            );
            assert!(ring.bottom() <= page.bottom(), "{key} {name}: {ring:?}");
        }
    }
}

/// Without a ring the next key only shows it.
fn assert_no_meeting_has_the_keyboard(visual: &mut VisualTestContext, start: &str) {
    assert!(on(visual).is_empty());
    press_key(visual, "enter");
    collect(visual, None);
    assert!(nodes(visual, "Button", OPEN_CARD).is_empty());
    visual.simulate_keystrokes("down");
    assert!(on(visual).starts_with(start), "{}", on(visual));
}

#[gpui_kit::test]
fn a_clicked_meeting_has_no_keyboard_after_its_card(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, app) = meetings(cx, CalendarSpan::Day);
    for span in VIEWS {
        show(&mut visual, &app, span);
        go_to_standup(&mut visual);
        let place = ring(&mut visual).center();
        visual.simulate_click(place, Modifiers::default());
        collect(&mut visual, None);
        assert_eq!(nodes(&mut visual, "Button", OPEN_CARD).len(), 1, "{span:?}");
        press_key(&mut visual, "escape");
        collect(&mut visual, None);
        assert_no_meeting_has_the_keyboard(&mut visual, "Team standup");
    }
}

#[gpui_kit::test]
fn a_click_on_a_button_of_the_page_takes_the_keyboard_from_the_meetings(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, _) = meetings(cx, CalendarSpan::WorkWeek);
    visual.simulate_keystrokes("end");
    let button = visual.debug_bounds(CALENDAR_SPAN_BUTTON_TAG).unwrap();
    visual.simulate_click(button.center(), Modifiers::default());
    press_key(&mut visual, "escape");
    collect(&mut visual, None);
    assert_no_meeting_has_the_keyboard(&mut visual, "Sprint retro");
}

#[gpui_kit::test]
fn the_keys_go_on_from_a_clicked_meeting(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, _) = meetings(cx, CalendarSpan::WorkWeek);
    for meeting in ["Release review", "Customer sync"] {
        visual.simulate_keystrokes("home");
        go_to(&mut visual, "down", meeting);
        let place = ring(&mut visual).center();
        visual.simulate_keystrokes("home");
        visual.run_until_parked();
        visual.simulate_click(place, Modifiers::default());
        collect(&mut visual, None);
        press_key(&mut visual, "escape");
        collect(&mut visual, None);
        for _ in 0..2 {
            visual.simulate_keystrokes("down");
        }
        visual.simulate_keystrokes("up");
        assert!(on(&mut visual).starts_with(meeting), "{meeting}");
        visual.simulate_keystrokes("up");
        assert!(!on(&mut visual).starts_with(meeting));
    }
}

#[gpui_kit::test]
fn an_arrow_key_on_the_page_goes_to_the_meetings(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, _) = calendar_page(cx);
    assert!(on(&mut visual).is_empty());
    visual.simulate_keystrokes("down");
    assert!(on(&mut visual).starts_with("Jonas Ortega: vacation"));
}

#[gpui_kit::test]
fn the_keyboard_stays_among_the_meetings_in_another_week(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, app) = meetings(cx, CalendarSpan::WorkWeek);
    visual.simulate_keystrokes("end ctrl-alt-right");
    visual.run_until_parked();
    collect(&mut visual, None);
    let next_monday = NaiveDate::from_ymd_opt(2026, 11, 23).unwrap();
    change_calendar(&mut visual, &app, |calendar, _| {
        assert_eq!(calendar.calendar_dates()[0], next_monday);
        calendar.calendar_week.events = vec![
            meeting_at(next_monday, 600, "Early"),
            meeting_at(next_monday, 900, "Late"),
        ];
    });
    assert!(on(&mut visual).starts_with("Early"));
    visual.simulate_keystrokes("down");
    assert!(on(&mut visual).starts_with("Late"));
}

#[gpui_kit::test]
fn tab_goes_to_the_buttons_of_one_meeting_only(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let (mut visual, app) = meetings(cx, CalendarSpan::Agenda);
    change_calendar(&mut visual, &app, |calendar, cx| {
        load_all_days(calendar, cx);
        calendar.calendar_week.events = ["Early", "Middle", "Late"]
            .into_iter()
            .zip([600, 700, 800])
            .map(|(subject, minute)| CalendarEvent {
                thread_id: Some(format!("19:meeting_{subject}@thread.v2")),
                ..meeting_at(november(17), minute, subject)
            })
            .collect();
    });
    go_to(&mut visual, "down", "Middle");
    press_key(&mut visual, "tab");
    let chat = focused_name(&mut visual);
    assert!(chat.ends_with(", Middle"), "{chat}");
    press_key(&mut visual, "tab");
    let next = focused_name(&mut visual);
    assert!(!next.contains("Late"), "{next}");
    press_key(&mut visual, "shift-tab");
    press_key(&mut visual, "shift-tab");
    assert!(on(&mut visual).starts_with("Middle"));
}

#[gpui_kit::test]
fn shift_tab_comes_to_the_buttons_of_the_meeting_where_the_keys_start(cx: &mut TestAppContext) {
    let _english = locale_test_lock();
    let now = Local::now();
    let mut over = meeting_at(now.date_naive(), 0, "Over");
    over.end = over.start + TimeDelta::seconds(1);
    let mut next = meeting_at(now.date_naive(), 0, "Next");
    next.start = now.to_utc();
    next.end = next.start + TimeDelta::hours(1);
    for event in [&mut over, &mut next] {
        event.thread_id = Some(format!("19:meeting_{}@thread.v2", event.subject));
    }
    let (mut visual, _) = show_today_with(cx, CalendarSpan::Agenda, vec![over, next]);
    let is_of_a_meeting = |name: &str| name.ends_with(", Over") || name.ends_with(", Next");
    let mut name = String::new();
    for _ in 0..60 {
        press_key(&mut visual, "shift-tab");
        name = focused_name(&mut visual);
        if is_of_a_meeting(&name) {
            break;
        }
    }
    assert!(name.ends_with(", Next"), "{name}");
    press_key(&mut visual, "shift-tab");
    assert!(on(&mut visual).starts_with("Next"));
}
