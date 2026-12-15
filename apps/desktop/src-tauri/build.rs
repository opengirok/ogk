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
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("register desktop command permissions");
}
