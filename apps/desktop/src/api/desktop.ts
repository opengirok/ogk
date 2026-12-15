import { Channel, invoke } from "@tauri-apps/api/core";
import type { Event, OgkApi } from "./types";

const call = <T>(command: string, request: object) =>
  invoke<T>(command, { request });

export const desktop: OgkApi = {
  integrations: {
    settings: (request) => call("settings_get", request),
    activate: (request) => call("account_activate", request),
    challenge: (request) => call("portal_challenge", request),
    connect: (request) => call("accounts_connect", request),
    reauth: (request) => call("accounts_reauth", request),
    updateAccount: (request) => call("accounts_update", request),
    logout: (request) => call("accounts_logout", request),
    disconnect: (request) => call("accounts_disconnect", request),
    cleanVault: () => invoke("vault_retry_cleanup"),
    pickFolder: (request) => call("folders_pick", request),
    dbConnect: (request) => call("db_connect", request),
    dbCheck: (request) => call("db_check", request),
    dbDisconnect: (request) => call("db_disconnect", request),
    dbPlan: (request) => call("db_plan", request),
    dbStart: (request) => call("db_start", request),
    cancelReview: (request) => call("review_cancel", request),
    gitTools: (request) => call("git_tools", request),
    gitCheck: (request) => call("git_check", request),
    gitSave: (request) => call("git_save", request),
    gitDisconnect: (request) => call("git_disconnect", request),
    gitPlan: (request) => call("git_plan", request),
    gitStart: (request) => call("git_start", request),
    gitResume: (request) => call("git_resume", request),
  },
  bootstrap: () => invoke("app_bootstrap"),
  async subscribe(listener) {
    const onEvent = new Channel<Event>();
    onEvent.onmessage = listener;
    await invoke("jobs_subscribe", { onEvent });
    return () => {
      onEvent.onmessage = () => {};
    };
  },
  query: (request) => invoke("bills_query_start", { request }),
  list: (request) => invoke("bills_list", { request }),
  group: (request) => invoke("bills_group", { request }),
  detail: (request) => invoke("bills_detail", { request }),
  select: (request) => invoke("bills_selection_update", { request }),
  plan: (request) => invoke("download_plan_start", { request }),
  getPlan: (request) => invoke("download_plan_get", { request }),
  start: (request) => invoke("download_start", { request }),
  jobs: (accountId) => invoke("jobs_list", { accountId }),
  job: (request) => invoke("jobs_get", { request }),
  cancel: (request) => invoke("jobs_cancel", { request }),
  retry: (request) => invoke("jobs_retry", { request }),
};
