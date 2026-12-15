import { Channel, invoke } from "@tauri-apps/api/core";
import type { Event, OgkApi } from "./types";

export const desktop: OgkApi = {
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
