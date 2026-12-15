#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod live;

use live::*;
use ogk_core::preview::*;
use std::sync::{Arc, Mutex};
use tauri::{ipc::Channel, Manager, State};

// Values use the versioned camelCase contract shared with the browser adapter.
use serde_json::{json, Value};

struct App {
    core: Mutex<Preview>,
    live: Mutex<Live>,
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
    fn live<T>(&self, f: impl FnOnce(&mut Live) -> Result<T>) -> Result<T> {
        f(&mut *self
            .live
            .lock()
            .map_err(|_| Error::new("LOCAL_DATA_ERROR"))?)
    }

    fn is_live(&self) -> Result<bool> {
        self.live(|live| Ok(live.mode == "live"))
    }

    fn fixture<T>(&self, f: impl FnOnce(&mut Preview) -> Result<T>) -> Result<T> {
        self.live(|live| {
            if live.mode != "fixture" {
                return Err(Error::reference());
            }
            self.run(f)
        })
    }

    fn check_preview_idle(&self) -> Result<()> {
        self.run(|preview| preview.ensure_available())
            .map_err(|_| Error::new("JOB_BUSY"))
    }

    fn reset_fixture(&self) -> Result<()> {
        self.run(|preview| {
            preview
                .ensure_available()
                .map_err(|_| Error::new("JOB_BUSY"))?;
            preview.invalidate_view();
            Ok(())
        })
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
        let result = job.result.clone().unwrap_or_else(|| {
            json!({
                "kind":job.kind.as_deref().unwrap_or("download"),
                "counts":{"saved":job.saved,"skipped":job.skipped,"failed":job.failed}
            })
        });
        self.emit(if job.status == "running" {
            json!({"kind":"progress","jobId":job.id,"accountId":job.account_id,"seq":job.seq,
                "phase":job.kind.as_deref().unwrap_or("save"),"unit":"file","done":job.saved,
                "total":job.result.as_ref().and_then(|r|r["total"].as_u64()).unwrap_or(job.files.len() as u64)})
        } else if let Some(error) = job.error.as_ref().filter(|_| {
            matches!(job.kind.as_deref(),Some("query" | "download_plan" | "db_plan" | "git_plan"))
        }) {
            json!({"kind":"error","jobId":job.id,"accountId":job.account_id,"seq":job.seq,"code":error.code,"retryAt":error.retry_at})
        } else {
            json!({"kind":"finished","jobId":job.id,"accountId":job.account_id,"seq":job.seq,
                "status":job.status,"result":result,"error":job.error})
        });
    }
}

async fn blocking<T: Send + 'static>(
    app: &Shared,
    f: impl FnOnce(&App) -> Result<T> + Send + 'static,
) -> Result<T> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || f(&app))
        .await
        .map_err(|_| Error::new("LOCAL_DATA_ERROR"))?
}

#[tauri::command]
async fn app_bootstrap(app: State<'_, Shared>) -> Result<Value> {
    blocking(&app, |app| {
        let preview = app.run(|db| Ok(db.bootstrap()))?;
        app.live(|live| live.bootstrap(preview))
    })
    .await
}
#[tauri::command]
fn jobs_subscribe(app: State<'_, Shared>, on_event: Channel<Value>) -> Result<()> {
    *app.events
        .lock()
        .map_err(|_| Error::new("LOCAL_DATA_ERROR"))? = Some(on_event);
    Ok(())
}
#[tauri::command]
async fn bills_query_start(app: State<'_, Shared>, request: QueryRequest) -> Result<Value> {
    if app.is_live()? {
        return live::query(&app, request).await;
    }
    blocking(&app, move |app| {
        let (id, events) = app.fixture(|db| db.query(request))?;
        for event in events {
            app.emit(event);
        }
        Ok(json!({"jobId":id}))
    })
    .await
}
#[tauri::command]
async fn bills_list(app: State<'_, Shared>, request: ListRequest) -> Result<Value> {
    blocking(&app, move |app| {
        if app.is_live()? {
            app.live(|live| live.list(request))
        } else {
            app.fixture(|db| db.list(request))
        }
    })
    .await
}
#[tauri::command]
async fn bills_group(app: State<'_, Shared>, request: GroupRequest) -> Result<Value> {
    blocking(&app, move |app| {
        if app.is_live()? {
            app.live(|live| live.group(request))
        } else {
            app.fixture(|db| db.group(request))
        }
    })
    .await
}
#[tauri::command]
async fn bills_detail(app: State<'_, Shared>, request: DetailRequest) -> Result<Value> {
    if app.is_live()? {
        return live::bill_detail(&app, request).await;
    }
    blocking(&app, move |app| app.fixture(|db| db.detail(request))).await
}
#[tauri::command]
async fn bills_selection_update(app: State<'_, Shared>, request: SelectRequest) -> Result<Value> {
    blocking(&app, move |app| {
        if app.is_live()? {
            app.live(|live| live.select(request))
        } else {
            app.fixture(|db| db.select(request))
        }
    })
    .await
}
#[tauri::command]
async fn download_plan_start(app: State<'_, Shared>, request: PlanRequest) -> Result<Value> {
    if app.is_live()? {
        return live::download_plan(&app, request).await;
    }
    blocking(&app, move |app| {
        let (id, events) = app.fixture(|db| db.plan(request))?;
        for event in events {
            app.emit(event);
        }
        Ok(json!({"jobId":id}))
    })
    .await
}
#[tauri::command]
async fn download_plan_get(app: State<'_, Shared>, request: PlanRef) -> Result<Plan> {
    if app.is_live()? {
        return live::get_download_plan(&app, request).await;
    }
    blocking(&app, move |app| app.fixture(|db| db.get_plan(request))).await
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
async fn download_start(app: State<'_, Shared>, request: StartRequest) -> Result<Value> {
    if app.is_live()? {
        return live::start_download(&app, request).await;
    }
    let (job, new) = blocking(&app, move |app| app.fixture(|db| db.start(request))).await?;
    let response = json!({"jobId":job.id});
    if new {
        run_preview_job(app.inner().clone(), job);
    }
    Ok(response)
}
#[tauri::command]
async fn jobs_list(app: State<'_, Shared>, account_id: String) -> Result<Vec<Job>> {
    blocking(&app, move |app| {
        if app.is_live()? {
            app.live(|live| live.jobs(&account_id))
        } else {
            app.fixture(|db| db.jobs(&account_id))
        }
    })
    .await
}
#[tauri::command]
async fn jobs_get(app: State<'_, Shared>, request: JobRef) -> Result<Job> {
    blocking(&app, move |app| {
        if app.is_live()? {
            app.live(|live| live.job(&request))
        } else {
            app.fixture(|db| db.get_job(&request.account_id, &request.job_id))
        }
    })
    .await
}
#[tauri::command]
async fn jobs_cancel(app: State<'_, Shared>, request: JobRef) -> Result<Job> {
    blocking(&app, move |app| {
        if app.is_live()? {
            return app.live(|live| live.cancel(&request));
        }
        let job = app.fixture(|db| db.cancel(request))?;
        app.emit_job(&job);
        Ok(job)
    })
    .await
}
#[tauri::command]
async fn jobs_retry(app: State<'_, Shared>, request: RetryRequest) -> Result<Value> {
    if app.is_live()? {
        return live::retry_download(&app, request).await;
    }
    let (job, new) = blocking(&app, move |app| app.fixture(|db| db.retry(request))).await?;
    let response = json!({"jobId":job.id});
    if new {
        run_preview_job(app.inner().clone(), job);
    }
    Ok(response)
}

fn local_navigation(url: &tauri::Url) -> bool {
    let host = url.host_str();
    matches!(
        (url.scheme(), host),
        ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost"))
    ) || (cfg!(debug_assertions)
        && url.scheme() == "http"
        && host == Some("127.0.0.1")
        && url.port() == Some(1420))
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
                live: Mutex::new(Live::open(&dir).map_err(|e| std::io::Error::other(e.code))?),
                events: Mutex::new(None),
            }));
            tauri::WebviewWindowBuilder::from_config(app, &app.config().app.windows[0])?
                .on_navigation(local_navigation)
                .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
                .build()?;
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
            jobs_retry,
            settings_get,
            account_activate,
            portal_challenge,
            accounts_connect,
            accounts_reauth,
            accounts_update,
            accounts_logout,
            accounts_disconnect,
            vault_retry_cleanup,
            folders_pick,
            db_connect,
            db_check,
            db_disconnect,
            db_plan,
            db_start,
            review_cancel,
            git_tools,
            git_check,
            git_save,
            git_disconnect,
            git_plan,
            git_start,
            git_resume,
        ])
        .run(tauri::generate_context!())
        .expect("start OGK Desktop");
}
