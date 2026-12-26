//! The shared frame: the notices, the editor pictures, each person's shortcut keys and menu switches.

pub mod api;
pub mod notify;
pub mod shortcuts;

use twb_core::{Area, Job, Need};

pub fn area() -> Area {
    Area::new("frame")
        .routes(|r| {
            r.get(
                "/api/v1/notifications",
                Need::signed_in(),
                api::notifications,
            )
            .post(
                "/api/v1/notifications/dismiss",
                Need::signed_in(),
                api::dismiss_notification,
            )
            .post(
                "/api/v1/uploads/images",
                Need::signed_in(),
                api::upload_image,
            )
            .post(
                "/api/v1/uploads/images/bulk",
                Need::signed_in(),
                api::upload_images_bulk,
            )
            .get(
                "/uploads/editor/{name}",
                Need::signed_in(),
                api::editor_image,
            )
            .get(
                "/api/v1/settings/keyboard-shortcuts",
                Need::signed_in(),
                api::shortcuts_get,
            )
            .post(
                "/api/v1/settings/keyboard-shortcuts",
                Need::signed_in(),
                api::shortcuts_save,
            )
            .post(
                "/api/v1/settings/keyboard-shortcuts/reset",
                Need::signed_in(),
                api::shortcuts_reset,
            )
            .get(
                "/api/v1/settings/menu",
                Need::signed_in(),
                api::menu_switches,
            )
            .put(
                "/api/v1/settings/menu",
                Need::signed_in(),
                api::save_menu_switches,
            )
        })
        .job(Job::every(
            "smart_reminder_push",
            900,
            notify::send_reminder_push,
        ))
}

twb_core::export_types!(
    "frame",
    notify::Notice,
    notify::NoticeAction,
    notify::NoticeMeta,
    notify::Notifications,
    shortcuts::Shortcut,
    shortcuts::ShortcutConfig,
    api::MenuSwitch,
    api::MenuSwitches,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "frame");
    }
}
