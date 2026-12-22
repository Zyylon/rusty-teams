#[cfg(target_os = "linux")]
use gpui_kit::component::{h_flex, v_flex};
#[cfg(target_os = "linux")]
use gpui_kit::prelude::FluentBuilder as _;
#[cfg(target_os = "linux")]
use gpui_kit::*;

#[cfg(target_os = "linux")]
use crate::notify::NotificationCenter;
#[cfg(target_os = "linux")]
use crate::notify::text::describe;
#[cfg(target_os = "linux")]
use crate::theme;
#[cfg(target_os = "linux")]
use crate::views::avatar::{person_avatar, with_presence};
#[cfg(target_os = "linux")]
use crate::views::widgets::icon;
#[cfg(target_os = "linux")]
use gpui_kit::assets::IconName;

#[cfg(target_os = "linux")]
const STACK_WIDTH: f32 = 360.;
#[cfg(target_os = "linux")]
const CARD_AVATAR: f32 = 38.;
#[cfg(target_os = "linux")]
const CARD_RADIUS: f32 = 12.;

/// Floating stacked in-app notifications shown while the main window is focused on Linux.
/// Handles multiple concurrent conversations from multiple users with avatars, presence badges,
/// message count pills, quick mark-read, dismiss, and clear-all controls.
#[cfg(target_os = "linux")]
pub fn render_in_app_toasts(
    center: &Entity<NotificationCenter>,
    window: &Window,
    cx: &App,
) -> Option<AnyElement> {
    if !window.is_window_active() {
        return None;
    }
    let read = center.read(cx);
    let toasts = read.visible_toasts();
    if toasts.is_empty() {
        return None;
    }
    let preview_on = read.preview_enabled();
    let queued = read.queued_count();
    let total = toasts.len() + queued;
    let directory = read.directory(cx);

    let mut stack = v_flex()
        .id("in-app-toast-stack")
        .debug_selector(|| "shell/in-app-toasts".into())
        .absolute()
        .right(px(16.))
        .bottom(px(16.))
        .w(px(STACK_WIDTH))
        .gap(px(8.));

    if total > 1 {
        let clear_center = center.clone();
        stack = stack.child(
            h_flex()
                .px(px(10.))
                .py(px(4.))
                .rounded(px(999.))
                .bg(theme::surface_raised().opacity(0.95))
                .border_1()
                .border_color(theme::border())
                .items_center()
                .justify_between()
                .text_size(px(11.5))
                .child(
                    div()
                        .text_color(theme::text_muted())
                        .font_weight(FontWeight::MEDIUM)
                        .child(if queued > 0 {
                            format!("{total} notifications · +{queued} queued")
                        } else {
                            format!("{total} notifications")
                        }),
                )
                .child(
                    div()
                        .id("in-app-toast-clear-all")
                        .cursor_pointer()
                        .px(px(6.))
                        .py(px(1.))
                        .rounded(px(6.))
                        .text_color(theme::accent_text())
                        .font_weight(FontWeight::SEMIBOLD)
                        .hover(|s| s.bg(theme::row_hover()))
                        .on_click(move |_, _, cx| {
                            clear_center.update(cx, |c, cx| c.hide_all(cx));
                        })
                        .child("Clear all"),
                ),
        );
    }

    for toast in toasts.iter().rev() {
        let id = toast.id;
        let text = describe(toast, preview_on);
        let accent_bar = if toast.urgent {
            Some(theme::red())
        } else if toast.mentions_me {
            Some(theme::accent())
        } else {
            None
        };
        let avatar_raw = person_avatar(
            directory,
            toast.sender_id.as_deref(),
            &toast.sender_name,
            CARD_AVATAR,
        );
        let avatar = match toast.sender_id.as_deref() {
            Some(uid) => with_presence(
                avatar_raw,
                directory.badge_presence_of(uid),
                CARD_AVATAR,
                theme::surface_raised(),
            )
            .into_any_element(),
            None => avatar_raw,
        };

        let open_center = center.clone();
        let hover_center = center.clone();
        let dismiss_center = center.clone();
        let read_center = center.clone();
        let can_mark_read = !toast.watched() && !toast.conversation_id.is_empty();

        let card = h_flex()
            .id(ElementId::Name(format!("in-app-toast-{id}").into()))
            .relative()
            .overflow_hidden()
            .w_full()
            .px(px(12.))
            .py(px(10.))
            .gap(px(10.))
            .items_start()
            .rounded(px(CARD_RADIUS))
            .bg(theme::surface_raised())
            .border_1()
            .border_color(if toast.urgent {
                theme::red().opacity(0.6)
            } else if toast.mentions_me {
                theme::accent().opacity(0.55)
            } else {
                theme::border()
            })
            .shadow_lg()
            .cursor_pointer()
            .hover(|s| s.bg(theme::popup_hover()))
            .on_hover(move |hovered, _, cx| {
                hover_center.update(cx, |c, cx| c.set_hover(id, *hovered, cx));
            })
            .on_click(move |_, _, cx| {
                open_center.update(cx, |c, cx| c.activate(id, cx));
            })
            .when_some(accent_bar, |card, color| {
                card.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(3.))
                        .bg(color),
                )
            })
            .child(avatar)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        h_flex()
                            .min_w_0()
                            .gap(px(6.))
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme::text())
                                    .child(text.title),
                            )
                            .when(toast.count > 1, |row| {
                                row.child(
                                    div()
                                        .flex_none()
                                        .px(px(5.))
                                        .py(px(1.))
                                        .rounded(px(999.))
                                        .bg(theme::accent())
                                        .text_color(theme::white())
                                        .text_size(px(10.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(toast.count.to_string()),
                                )
                            })
                            .child(
                                div()
                                    .id(ElementId::Name(format!("in-app-toast-close-{id}").into()))
                                    .flex_none()
                                    .size(px(20.))
                                    .rounded(px(6.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme::row_hover()))
                                    .on_click(move |_, _, cx| {
                                        cx.stop_propagation();
                                        dismiss_center.update(cx, |c, cx| c.dismiss(id, cx));
                                    })
                                    .child(icon(IconName::Close, 12., theme::text_muted())),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme::text_faint())
                            .truncate()
                            .child(text.subtitle),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(theme::text_soft())
                            .line_clamp(2)
                            .child(text.preview),
                    )
                    .when(can_mark_read, |col| {
                        col.child(
                            h_flex().mt(px(4.)).gap(px(6.)).child(
                                div()
                                    .id(ElementId::Name(format!("in-app-toast-read-{id}").into()))
                                    .px(px(7.))
                                    .py(px(2.))
                                    .rounded(px(6.))
                                    .bg(theme::surface())
                                    .text_size(px(11.))
                                    .text_color(theme::text_muted())
                                    .font_weight(FontWeight::MEDIUM)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme::row_hover()).text_color(theme::text()))
                                    .on_click(move |_, _, cx| {
                                        cx.stop_propagation();
                                        read_center.update(cx, |c, cx| c.mark_read(id, cx));
                                    })
                                    .child("Mark read"),
                            ),
                        )
                    }),
            );

        stack = stack.child(card);
    }

    Some(stack.into_any_element())
}
