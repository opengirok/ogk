const COMMANDS: &[&str] = &[
    "app_bootstrap",
    "jobs_subscribe",
    "bills_query_start",
    "bills_list",
    "bills_group",
    "bills_detail",
    "bills_selection_update",
    "download_plan_start",
    "download_plan_get",
    "download_start",
    "jobs_list",
    "jobs_get",
    "jobs_cancel",
    "jobs_retry",
    "settings_get",
    "account_activate",
    "portal_challenge",
    "accounts_connect",
    "accounts_reauth",
    "accounts_update",
    "accounts_logout",
    "accounts_disconnect",
    "vault_retry_cleanup",
    "folders_pick",
    "db_connect",
    "db_check",
    "db_disconnect",
    "db_plan",
    "db_start",
    "review_cancel",
    "git_tools",
    "git_check",
    "git_save",
    "git_disconnect",
    "git_plan",
    "git_start",
    "git_resume",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("register desktop command permissions");
}
