//! Area `users`: people, roles and permissions, own profile and settings, and the doors of sign-in
//! that belong to a person (forgot password, reset, invitation, second step with recovery codes).

pub mod api;
pub mod external;
pub mod rules;
pub mod store;
pub mod totp;

use twb_core::{Area, Need, Setting};

pub fn area() -> Area {
    Area::new("users")
        .routes(|r| {
            r.post(
                "/api/v1/auth/forgot",
                Need::public("forgotten password"),
                api::forgot,
            )
            .get(
                "/api/v1/auth/reset/{token}",
                Need::public("a reset link opens this"),
                api::reset_token,
            )
            .post(
                "/api/v1/auth/reset/{token}",
                Need::public("a reset link sets the new password"),
                api::reset_password,
            )
            .post(
                "/api/v1/auth/2fa/verify",
                Need::public("second step of an app sign-in"),
                api::api_two_factor_verify,
            )
            .post(
                "/api/v1/auth/change-password",
                Need::signed_in(),
                api::change_password,
            )
            // people
            .get(
                "/api/v1/users/me",
                Need::signed_in().token("read:users"),
                api::users_me,
            )
            .post(
                "/api/v1/users/me/erase",
                Need::signed_in().token("read:users"),
                api::erase_self,
            )
            .get(
                "/api/v1/users",
                Need::admin_or("view_users").token("admin:all"),
                api::list_users,
            )
            .post(
                "/api/v1/users",
                Need::admin_or("create_users").token("admin:all"),
                api::create_user,
            )
            .get(
                "/api/v1/users/stats",
                Need::admin_or("view_users").token("admin:all"),
                api::user_stats,
            )
            .get(
                "/api/v1/users/choices",
                Need::signed_in(),
                api::user_choices,
            )
            .get(
                "/api/v1/users/export",
                Need::admin_or("view_users").token("read:users"),
                api::export_users,
            )
            .get(
                "/api/v1/users/clients",
                Need::admin_or("view_users").token("admin:all"),
                api::client_options,
            )
            .get(
                "/api/v1/users/{id}",
                Need::admin_or("view_users").token("admin:all"),
                api::get_user,
            )
            .put(
                "/api/v1/users/{id}",
                Need::admin_or("edit_users").token("admin:all"),
                api::edit_user,
            )
            .delete(
                "/api/v1/users/{id}",
                Need::admin_or("delete_users").token("admin:all"),
                api::delete_user,
            )
            .post(
                "/api/v1/users/{id}/archive",
                Need::admin_or("edit_users").token("admin:all"),
                api::archive_user,
            )
            .post(
                "/api/v1/users/{id}/restore",
                Need::admin_or("edit_users").token("admin:all"),
                api::restore_user,
            )
            .post(
                "/api/v1/users/{id}/erase",
                Need::admin_or("delete_users").token("admin:all"),
                api::erase_user,
            )
            .post(
                "/api/v1/users/{id}/invite",
                Need::admin_or("create_users").token("admin:all"),
                api::invite_user,
            )
            .get(
                "/api/v1/users/{id}/permissions",
                Need::signed_in(),
                api::user_permissions,
            )
            .get("/api/v1/users/{id}/see-as", Need::signed_in(), api::see_as)
            .get(
                "/api/v1/users/{id}/roles",
                Need::admin_or("manage_user_roles").token("admin:all"),
                api::manage_roles_get,
            )
            .put(
                "/api/v1/users/{id}/roles",
                Need::admin_or("manage_user_roles").token("admin:all"),
                api::manage_roles_put,
            )
            // roles and permissions
            .get(
                "/api/v1/roles",
                Need::admin_or("view_permissions").token("admin:all"),
                api::list_roles,
            )
            .post(
                "/api/v1/roles",
                Need::admin_or("manage_roles").token("admin:all"),
                api::create_role,
            )
            .get(
                "/api/v1/roles/options",
                Need::signed_in().token("read:users"),
                api::role_options,
            )
            .get(
                "/api/v1/modules/options",
                Need::signed_in(),
                api::module_options,
            )
            .get(
                "/api/v1/roles/{id}",
                Need::admin_or("view_permissions").token("admin:all"),
                api::role_detail,
            )
            .put(
                "/api/v1/roles/{id}",
                Need::admin_or("manage_roles").token("admin:all"),
                api::update_role,
            )
            .delete(
                "/api/v1/roles/{id}",
                Need::admin_or("manage_roles").token("admin:all"),
                api::delete_role,
            )
            .get(
                "/api/v1/roles/{id}/permissions",
                Need::admin_or("manage_roles").token("admin:all"),
                api::role_permissions,
            )
            .get(
                "/api/v1/permissions",
                Need::admin_or("view_permissions").token("admin:all"),
                api::permissions_list,
            )
            // own profile and settings
            .get("/api/v1/profile", Need::signed_in(), api::profile_get)
            .put("/api/v1/profile", Need::signed_in(), api::profile_put)
            .patch("/api/v1/profile", Need::signed_in(), api::profile_put)
            .get(
                "/api/v1/settings/profile",
                Need::signed_in(),
                api::settings_profile_get,
            )
            .put(
                "/api/v1/settings/profile",
                Need::signed_in(),
                api::settings_profile_put,
            )
            .patch(
                "/api/v1/preferences",
                Need::signed_in(),
                api::preferences_patch,
            )
            .post(
                "/api/v1/profile/theme",
                Need::signed_in(),
                api::profile_theme,
            )
            .get("/api/v1/theme", Need::signed_in(), api::theme_get)
            .post("/api/v1/theme", Need::signed_in(), api::theme_save)
            .post("/api/v1/timezone", Need::signed_in(), api::timezone_auto)
            .post(
                "/api/v1/profile/avatar",
                Need::signed_in(),
                api::avatar_upload,
            )
            .delete(
                "/api/v1/profile/avatar",
                Need::signed_in(),
                api::avatar_remove,
            )
            .get(
                "/api/v1/avatars/{filename}",
                Need::signed_in(),
                api::avatar_get,
            )
            .get(
                "/api/v1/profile/2fa",
                Need::signed_in(),
                api::two_factor_get,
            )
            .post(
                "/api/v1/profile/2fa",
                Need::signed_in(),
                api::two_factor_post,
            )
        })
        .settings(&[
            Setting::bool(
                "allow_self_register",
                false,
                "Allow people to create an account when they sign in",
            )
            .public(),
            Setting::text("admin_usernames", "", "User names of administrators"),
            Setting::int(
                "password_reset_token_max_age_seconds",
                "3600",
                "Seconds a password reset link stays valid",
            ),
            Setting::bool(
                "require_2fa_for_admins",
                false,
                "Administrators must set up two-factor sign-in",
            ),
        ])
        .settings_page(
            "users",
            &[
                "allow_self_register",
                "admin_usernames",
                "password_reset_token_max_age_seconds",
                "require_2fa_for_admins",
            ],
        )
        .second_step(store::check_second_step)
        .events(&["user.created", "user.updated", "user.deleted"])
        .cost_keys(&["cost_rate"])
}

twb_core::export_types!(
    "users",
    store::PermissionRow,
    store::RoleBrief,
    store::RoleRow,
    store::UserRow,
    store::UserStats,
    store::CostRateRow,
    store::UserDetail,
    store::ClientOption,
    store::UserChoice,
    store::ProfileView,
    store::ProfileSettings,
    store::TwoFactorStatus,
    store::SeeAs,
    store::UserPermissionsView,
    store::RolePermissionsView,
    store::RoleDetailView,
    store::RoleUser,
    store::RoleStats,
    store::ManageRolesView,
    store::RoleOption,
    store::ModuleOption,
    store::AnonymizeResult,
    store::ThemeView,
    store::CurrentTheme,
    store::ThemeInfo,
    twb_core::Page<store::UserRow>,
    twb_core::Page<store::RoleRow>,
    twb_core::ListQuery,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "users");
    }
}
