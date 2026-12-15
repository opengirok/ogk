#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use ogk_core::preview::*;
use std::sync::{Arc, Mutex};
use tauri::{ipc::Channel, Manager, State};

// Values use the versioned camelCase contract shared with the browser adapter.
use serde_json::{json, Value};

struct App {
    core: Mutex<Preview>,
    events: Mutex<Option<Channel<Value>>>,
}
type Shared = Arc<App>;

impl App {
    fn run<T>(&self, f: impl FnOnce(&mut Preview) -> Result<T>) -> Result<T> {
        f(&mut *self
            .core
            .lock()
            .map_err(|_| Error::new("LOCAL_DATA_ERROR"))?)
    }
    fn emit(&self, value: Value) {
        if let Ok(mut events) = self.events.lock() {
            if events
                .as_ref()
                .is_some_and(|channel| channel.send(value).is_err())
            {
                *events = None;
            }
        }
    }
    fn emit_job(&self, job: &Job) {
        self.emit(if job.status == "running" {
            json!({"kind":"progress","jobId":job.id,"accountId":job.account_id,"seq":job.seq,"phase":"save","unit":"file","done":job.saved,"total":job.files.len()})
        } else {
            json!({"kind":"finished","jobId":job.id,"accountId":job.account_id,"seq":job.seq,"status":job.status,"result":{"kind":"download","counts":{"saved":job.saved,"skipped":job.skipped,"failed":0}}})
        });
    }
}

#[tauri::command]
fn app_bootstrap(app: State<'_, Shared>) -> Result<Value> {
    app.run(|db| Ok(db.bootstrap()))
}
#[tauri::command]
fn jobs_subscribe(app: State<'_, Shared>, on_event: Channel<Value>) -> Result<()> {
    *app.events
        .lock()
        .map_err(|_| Error::new("LOCAL_DATA_ERROR"))? = Some(on_event);
    Ok(())
}
#[tauri::command]
fn bills_query_start(app: State<'_, Shared>, request: QueryRequest) -> Result<Value> {
    let (id, events) = app.run(|db| db.query(request))?;
    for event in events {
        app.emit(event);
    }
    Ok(json!({"jobId":id}))
}
#[tauri::command]
fn bills_list(app: State<'_, Shared>, request: ListRequest) -> Result<Value> {
    app.run(|db| db.list(request))
}
#[tauri::command]
fn bills_group(app: State<'_, Shared>, request: GroupRequest) -> Result<Value> {
    app.run(|db| db.group(request))
}
#[tauri::command]
fn bills_detail(app: State<'_, Shared>, request: DetailRequest) -> Result<Value> {
    app.run(|db| db.detail(request))
}
#[tauri::command]
fn bills_selection_update(app: State<'_, Shared>, request: SelectRequest) -> Result<Value> {
    app.run(|db| db.select(request))
}
#[tauri::command]
fn download_plan_start(app: State<'_, Shared>, request: PlanRequest) -> Result<Value> {
    let (id, events) = app.run(|db| db.plan(request))?;
    for event in events {
        app.emit(event);
    }
    Ok(json!({"jobId":id}))
}
#[tauri::command]
fn download_plan_get(app: State<'_, Shared>, request: PlanRef) -> Result<Plan> {
    app.run(|db| db.get_plan(request))
}

fn run_preview_job(app: Shared, job: Job) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(370)).await;
            let tick_app = app.clone();
            let account = job.account_id.clone();
            let id = job.id.clone();
            match tauri::async_runtime::spawn_blocking(move || {
                tick_app.run(|db| db.tick(&account, &id))
            })
            .await
            {
                Ok(Ok(Some(update))) => {
                    app.emit_job(&update);
                    if update.status != "running" {
                        break;
                    }
                }
                Ok(Ok(None)) => break,
                _ => {
                    app.emit(json!({"kind":"error","jobId":job.id,"accountId":job.account_id,"code":"LOCAL_DATA_ERROR"}));
                    break;
                }
            }
        }
    });
}
#[tauri::command]
fn download_start(app: State<'_, Shared>, request: StartRequest) -> Result<Value> {
    let (job, new) = app.run(|db| db.start(request))?;
    let response = json!({"jobId":job.id});
    if new {
        run_preview_job(app.inner().clone(), job);
    }
    Ok(response)
}
#[tauri::command]
fn jobs_list(app: State<'_, Shared>, account_id: String) -> Result<Vec<Job>> {
    app.run(|db| db.jobs(&account_id))
}
#[tauri::command]
fn jobs_get(app: State<'_, Shared>, request: JobRef) -> Result<Job> {
    app.run(|db| db.get_job(&request.account_id, &request.job_id))
}
#[tauri::command]
fn jobs_cancel(app: State<'_, Shared>, request: JobRef) -> Result<Job> {
    let job = app.run(|db| db.cancel(request))?;
    app.emit_job(&job);
    Ok(job)
}
#[tauri::command]
fn jobs_retry(app: State<'_, Shared>, request: RetryRequest) -> Result<Value> {
    let (job, new) = app.run(|db| db.retry(request))?;
    let response = json!({"jobId":job.id});
    if new {
        run_preview_job(app.inner().clone(), job);
    }
    Ok(response)
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .setup(|app| {
            let dir = app.path().app_local_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let core = Preview::open(&dir.join("preview.sqlite3"))
                .map_err(|e| std::io::Error::other(e.code))?;
            app.manage(Arc::new(App {
                core: Mutex::new(core),
                events: Mutex::new(None),
            }));
            Ok(())
        })
        .on_page_load(|webview, page| {
            if matches!(page.event(), tauri::webview::PageLoadEvent::Started) {
                if let Some(app) = webview.try_state::<Shared>() {
                    if let Ok(mut events) = app.events.lock() {
                        *events = None;
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            app_bootstrap,
            jobs_subscribe,
            bills_query_start,
            bills_list,
            bills_group,
            bills_detail,
            bills_selection_update,
            download_plan_start,
            download_plan_get,
            download_start,
            jobs_list,
            jobs_get,
            jobs_cancel,
            jobs_retry
        ])
        .run(tauri::generate_context!())
        .expect("start OGK Desktop");
}
