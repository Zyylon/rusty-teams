//! The keyboard among the meetings of the calendar: one stop of the Tab key in every view.

use std::cell::RefCell;
use std::rc::Rc;

use app_ui_kit::key_stops::show_in;
use app_ui_kit::list_cursor::{ListCursor, ListKey, ListMarks};
use app_ui_kit::spoken::SpokenControl as _;
use chatsvc::CalendarEvent;
use chrono::{DateTime, Local, NaiveDate, TimeDelta, Utc};
use gpui_kit::component::v_flex;
use gpui_kit::*;

use super::calendar_event_dialog::open_calendar_event;
use crate::CalendarState;
use crate::call::week_grid::CalendarSpan;

pub const MEETING_CURSOR_TAG: &str = "shell/islands/calendar/meeting-cursor";

/// What Enter opens.
#[derive(Clone)]
pub(super) enum Target {
    Meeting(Rc<CalendarEvent>),
    Day(NaiveDate),
}

impl Target {
    pub fn open(self, calendar: &Entity<CalendarState>, window: &mut Window, cx: &mut App) {
        match self {
            Target::Meeting(event) => {
                let event = CalendarEvent::clone(&event);
                open_calendar_event(calendar.clone(), event, window, cx)
            }
            Target::Day(date) => {
                calendar.update(cx, |calendar, cx| calendar.show_calendar_day(date, cx))
            }
        }
    }

    /// What stays the same when the meeting is moved or renamed.
    fn meeting_id(&self) -> Option<(&Option<String>, &Option<String>, &str)> {
        match self {
            Target::Meeting(event) if !event.object_id.is_empty() => {
                Some((&event.account_id, &event.calendar_id, &event.object_id))
            }
            _ => None,
        }
    }
}

/// A place that the arrow keys go to.
#[derive(Clone)]
pub(super) struct Stop {
    /// The day as the view draws it, counted from the first one.
    pub column: usize,
    /// Where the day starts to have it, for the way to another day.
    pub minute: i64,
    pub target: Target,
}

pub(super) type Stops = Rc<Vec<(SharedString, Stop)>>;

/// What the page shows.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct ShownDays {
    pub span: CalendarSpan,
    pub first: NaiveDate,
}

impl ShownDays {
    /// The days between a day and the one below it.
    fn days_below(self) -> Option<usize> {
        (self.span == CalendarSpan::Month).then_some(7)
    }
}

pub(super) enum MeetingKey {
    Taken,
    Open(Target),
}

/// The mouse and the keyboard have a focus of their own: after a click no meeting has the
/// keyboard until an arrow key gives it to one.
pub(super) struct MeetingKeys {
    cursor: ListCursor,
    clicked: FocusHandle,
    pressed: Pressed,
    stops: Stops,
    /// Where the keys start.
    start: Option<SharedString>,
    shown: Option<ShownDays>,
}

impl MeetingKeys {
    pub fn new(cx: &App) -> Self {
        MeetingKeys {
            cursor: ListCursor::new(MEETING_CURSOR_TAG, cx),
            clicked: cx.focus_handle(),
            pressed: Pressed::default(),
            stops: Stops::default(),
            start: None,
            shown: None,
        }
    }

    /// Around all meetings of a view.
    pub fn hold(&self, area: Stateful<Div>, name: String) -> Stateful<Div> {
        let clicked = self.clicked.clone();
        let meetings = area
            .track_focus(&self.cursor.tab_stop(!self.stops.is_empty()))
            .group_named(name)
            .on_any_mouse_down(move |press, window, cx| {
                // The Menu key sends a click of the other button.
                if press.button == MouseButton::Left && !window.default_prevented() {
                    window.focus(&clicked, cx);
                }
                window.prevent_default();
            });
        v_flex()
            .id("calendar-meetings")
            .flex_1()
            .min_h_0()
            .w_full()
            .track_focus(&self.clicked)
            .child(meetings)
    }

    /// Whether the mouse was used last among the meetings.
    pub fn is_clicked(&self, window: &Window) -> bool {
        self.clicked.is_focused(window)
    }

    pub fn has_focus(&self, window: &Window) -> bool {
        self.cursor.has_focus(window)
    }

    /// Call it with the stops of each frame, in their order from day to day. `now` only if the
    /// page shows today.
    pub fn follow(
        &mut self,
        stops: Stops,
        shown: ShownDays,
        now: Option<DateTime<Utc>>,
        window: &Window,
    ) -> MeetingMarks {
        let has_other_days = self.shown.is_some_and(|before| before != shown);
        if has_other_days {
            self.cursor.reset();
        }
        self.shown = Some(shown);
        self.follow_changed_meeting(&stops);
        self.start = first_stop(&stops, now);
        self.stops = stops;
        self.go_on_from_press();
        if self.has_focus(window) {
            self.go_to_start();
            // Other days stay where they open, until the next key.
            if has_other_days {
                self.cursor.stay_in_place();
            }
        }
        MeetingMarks {
            has_to_scroll: self.cursor.follow_row(&self.stops, window).is_some(),
            marks: self.marks(window),
            clicked: self.clicked.clone(),
            pressed: self.pressed.clone(),
        }
    }

    /// Until the keys come, only the buttons of the meeting where they start are Tab stops.
    fn marks(&self, window: &Window) -> ListMarks {
        let marks = self.cursor.marks(&self.stops, window);
        match &self.start {
            Some(start) if !self.cursor.has_row() => marks.starting_at(start.clone()),
            _ => marks,
        }
    }

    /// A meeting that was moved or renamed has another id. The keys stay on it, and on its day if
    /// it has several.
    fn follow_changed_meeting(&mut self, stops: &Stops) {
        let Some(chosen) = self.cursor.chosen_row() else {
            return;
        };
        let is_chosen = |(id, _): &&(SharedString, Stop)| id == chosen;
        if stops.iter().any(|stop| is_chosen(&stop)) {
            return;
        }
        let Some((_, before)) = self.stops.iter().find(is_chosen) else {
            return;
        };
        let Some(meeting) = before.target.meeting_id() else {
            return;
        };
        let changed = (stops.iter()).filter(|(_, stop)| stop.target.meeting_id() == Some(meeting));
        let nearest = changed.min_by_key(|(_, stop)| stop.column != before.column);
        if let Some((id, _)) = nearest {
            self.cursor.go_to(id.clone());
            // It can lie out of view now.
            self.cursor.wait_for_rows();
        }
    }

    fn go_to_start(&mut self) {
        if let Some(start) = self.start.clone().filter(|_| !self.cursor.has_row()) {
            self.cursor.go_to(start);
        }
    }

    /// The row of the stop with the keyboard, for a list that scrolls to its rows by itself.
    pub fn place(&self) -> Option<usize> {
        let chosen = self.cursor.chosen_row()?;
        self.stops.iter().position(|(id, _)| id == chosen)
    }

    /// For a page that has the keyboard itself, or after a click: whether a meeting takes it.
    pub fn take_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
        if event.keystroke.modifiers.modified() || self.stops.is_empty() {
            return false;
        }
        self.go_on_from_press();
        self.go_to_start();
        let by = match event.keystroke.key.as_str() {
            "up" | "down" | "left" | "right" => 0,
            "home" => isize::MIN,
            "end" => isize::MAX,
            _ => return false,
        };
        self.cursor.move_by(&self.stops, by);
        self.cursor.focus(window, cx);
        true
    }

    /// For a press anywhere on the page, also on a button. Without it the next key would work on
    /// a meeting that has no ring.
    pub fn leave_to_mouse(&self, press: &MouseDownEvent, window: &mut Window, cx: &mut App) {
        if press.button == MouseButton::Left && self.has_focus(window) {
            self.take_click(window, cx);
        }
    }

    /// For a press with the mouse.
    pub fn take_click(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.clicked, cx);
    }

    fn go_on_from_press(&mut self) {
        if let Some(stop) = self.pressed.take() {
            self.cursor.go_to(stop);
        }
    }

    pub fn key(&mut self, event: &KeyDownEvent, window: &Window) -> Option<MeetingKey> {
        self.go_on_from_press();
        if self.has_focus(window)
            && !event.keystroke.modifiers.modified()
            && let Some(to) = self.stop_after(&event.keystroke.key)
        {
            self.cursor.move_by(&self.stops, to);
            return Some(MeetingKey::Taken);
        }
        Some(match self.cursor.key(event, &self.stops, window)? {
            ListKey::Taken => MeetingKey::Taken,
            ListKey::Press(pressed) => {
                let (_, stop) = self.stops.iter().find(|(id, _)| *id == pressed)?;
                MeetingKey::Open(stop.target.clone())
            }
        })
    }

    /// How many stops a key goes on that changes the day. The other keys go through the stops.
    fn stop_after(&self, key: &str) -> Option<isize> {
        let from = self.place()?;
        let column = self.stops[from].1.column as isize;
        let days_below = self.shown?.days_below().map(|days| days as isize);
        let to = match key {
            "left" | "right" => {
                let later = (key == "right") != mirrored();
                let to = self.beside(from, if later { 1 } else { -1 });
                to.unwrap_or(from)
            }
            "down" if self.column_of(from + 1) != Some(column) => {
                self.first_in(column + days_below?).unwrap_or(from)
            }
            "up" if from.checked_sub(1).and_then(|above| self.column_of(above)) != Some(column) => {
                self.last_in(column - days_below?).unwrap_or(from)
            }
            _ => return None,
        };
        Some(to as isize - from as isize)
    }

    fn column_of(&self, place: usize) -> Option<isize> {
        Some(self.stops.get(place)?.1.column as isize)
    }

    fn first_in(&self, column: isize) -> Option<usize> {
        (0..self.stops.len()).find(|place| self.column_of(*place) == Some(column))
    }

    fn last_in(&self, column: isize) -> Option<usize> {
        (0..self.stops.len()).rfind(|place| self.column_of(*place) == Some(column))
    }

    /// The stop at about the same time on the nearest day in this direction that has one.
    fn beside(&self, from: usize, by: isize) -> Option<usize> {
        let Stop { column, minute, .. } = self.stops[from].1;
        let days = self.stops.iter().map(|(_, stop)| stop.column);
        let day = match by > 0 {
            true => days.filter(|day| *day > column).min(),
            false => days.filter(|day| *day < column).max(),
        }?;
        let of_day = (self.stops.iter().enumerate()).filter(|(_, (_, stop))| stop.column == day);
        let nearest = of_day.min_by_key(|(_, (_, stop))| (stop.minute - minute).abs());
        nearest.map(|(place, _)| place)
    }
}

/// The meeting that is on or comes next, or the last one of a day that is over. Without today in
/// view the first stop.
fn first_stop(stops: &Stops, now: Option<DateTime<Utc>>) -> Option<SharedString> {
    let of_now = now.and_then(|now| {
        let today = now.with_timezone(&Local).date_naive();
        let is_over = |event: &CalendarEvent| event.end <= now;
        let is_next = |stop: &Stop| match &stop.target {
            Target::Meeting(event) => has_hours(event) && !is_over(event),
            Target::Day(day) => *day == today,
        };
        let is_past = |stop: &Stop| match &stop.target {
            Target::Meeting(event) => has_hours(event) && is_over(event),
            Target::Day(_) => false,
        };
        let next = stops.iter().find(|(_, stop)| is_next(stop));
        next.or_else(|| stops.iter().rfind(|(_, stop)| is_past(stop)))
    });
    of_now.or(stops.first()).map(|(id, _)| id.clone())
}

fn has_hours(event: &CalendarEvent) -> bool {
    !event.all_day && event.end - event.start < TimeDelta::days(1)
}

/// Shows a meeting beside the pinned hours, which cover the start of the area.
pub(super) fn show_beside_hours(
    area: &ScrollHandle,
    mut place: Bounds<Pixels>,
    hours: f32,
    window: &mut Window,
    cx: &mut App,
) {
    if !mirrored() {
        place.origin.x -= px(hours);
    }
    place.size.width += px(hours);
    show_in(area, place, Axis::Horizontal, window, cx);
}

/// The meeting that was pressed with the mouse since the last frame.
type Pressed = Rc<RefCell<Option<SharedString>>>;

/// What the drawn meetings of one frame have to know.
#[derive(Clone)]
pub(super) struct MeetingMarks {
    marks: ListMarks,
    clicked: FocusHandle,
    pressed: Pressed,
    pub has_to_scroll: bool,
}

impl MeetingMarks {
    pub fn is_on(&self, stop: &str) -> bool {
        self.marks.is_on(stop)
    }

    /// Only the buttons of this meeting are Tab stops.
    pub fn is_chosen(&self, stop: &str) -> bool {
        self.marks.is_chosen(stop)
    }

    /// For a drawn stop with all its content. A press with the mouse goes on from it. With the
    /// keyboard on it `show` scrolls to its place.
    pub fn mark(
        &self,
        drawn: Stateful<Div>,
        stop: SharedString,
        radius: f32,
        show: impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        let (marks, clicked) = (self.marks.clone(), self.clicked.clone());
        let clicked_itself = self.clicked.clone();
        let pressed = self.pressed.clone();
        let show = self.has_to_scroll.then_some(show);
        let ring = self.marks.ring_over(&stop, radius, show);
        drawn
            .capture_any_mouse_down(move |press, window, cx| {
                pressed.replace(Some(stop.clone()));
                if press.button == MouseButton::Left && marks.has_focus(window) {
                    window.focus(&clicked, cx);
                }
            })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                if !window.default_prevented() {
                    window.focus(&clicked_itself, cx);
                }
            })
            .children(ring)
    }
}
