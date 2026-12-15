import type {
  Bootstrap,
  DbResult,
  GitResult,
  IntegrationsApi,
} from "./integrations";

export const CONTRACT_VERSION = 1;
export type Account = { id: string; name: string };
export type Owner = { accountId: string; snapshotId: string };
export type Notice = { completed: number; pending: number; unknown: number };
export type Attachment = { id: string; name: string; bytes: number };
export type Bill = {
  billId: string;
  registrationNumber: string;
  title: string;
  agency: string;
  receivedDate: string;
  status: string;
  statusLabel: string;
  noticeDate: string | null;
  noticeState: string;
  resultSummary: string | null;
  attachments: { state: string; count: number | null };
};
export type Detail = Bill & {
  body: string;
  deptName: string | null;
  files: Attachment[];
};
export type Row = {
  rowId: string;
  matchToken: string;
  matchCount: number;
  selectedCount: number;
} & (
  | ({ kind: "single" } & Bill)
  | {
      kind: "multi";
      title: string;
      receivedDate: string;
      billCount: number;
      agencyCount: number;
      notice: Notice;
    }
);
export type List = {
  rows: Row[];
  rowCount: number;
  matchedBillCount: number;
  pageToken: string;
  selectedBillCount: number;
};
export type Group = {
  rowId: string;
  title: string;
  billCount: number;
  agencyCount: number;
  notice: Notice;
  decisionCounts: Record<"open" | "partial" | "closed", number>;
  otherDecisions: number;
  commonBody: string | null;
  filteredBillCount: number;
  attachmentCount: number;
  rows: Bill[];
};
export type PlanFile = Attachment & {
  agency: string;
  registrationNumber: string;
};
export type Plan = {
  id: string;
  accountId: string;
  title: string;
  folder: string;
  billCount: number;
  files: PlanFile[];
  alreadySaved: number;
  excluded: { agency: string; registrationNumber: string; reason: string }[];
};
export type Job = {
  id: string;
  accountId: string;
  title: string;
  folder: string;
  files: PlanFile[];
  saved: number;
  skipped: number;
  status:
    | "running"
    | "succeeded"
    | "cancelled"
    | "interrupted"
    | "failed"
    | "partial"
    | "needsReview";
  kind?: "download" | "db_sync" | "git_publish";
  failed?: number;
  items?: {
    name: string;
    state: "saved" | "failed";
    fileId?: string;
    bytes?: number;
    code?: string;
  }[];
  result?: Finished["result"];
  error?: { code: string; retryAt?: string };
  seq: number;
  createdAt: string;
};
export type Scope =
  | { kind: "period" }
  | { kind: "selection"; selectionId: string }
  | { kind: "group"; rowId: string }
  | { kind: "bill"; billId: string }
  | { kind: "attachment"; attachmentId: string };
export type QueryResult = {
  kind: "query";
  snapshotId: string;
  generation: number;
  requestCount: number;
  asOf: string;
  from?: string;
  to?: string;
};
export type Finished = {
  kind: "finished";
  jobId: string;
  accountId: string;
  seq: number;
  status: string;
  error?: { code: string; retryAt?: string };
  result:
    | QueryResult
    | DbResult
    | GitResult
    | { kind: "db_plan" | "git_plan" }
    | { kind: "download_plan"; planId: string }
    | {
        kind: "download";
        counts: { saved: number; skipped: number; failed: number };
      };
};
export type Event =
  | Finished
  | {
      kind: "progress";
      jobId: string;
      accountId: string;
      seq: number;
      done: number;
      total: number;
    }
  | {
      kind: "error";
      jobId: string;
      accountId: string;
      code: string;
      seq?: number;
      retryAt?: string;
    };
export type QueryRequest = {
  accountId: string;
  from: string;
  to: string;
  generation: number;
  idempotencyKey: string;
};
export type ListRequest = Owner & {
  search: string;
  status: string;
  sort: "received_asc" | "received_desc";
  page: number;
  pageSize: number;
};
export type GroupRequest = Owner & {
  rowId: string;
  status: string;
  page: number;
  pageSize: number;
};
export type SelectionRequest = Owner & {
  operation: "select" | "deselect" | "clear";
  token?: string;
};
export type PlanRequest = Owner & {
  scope: Scope;
  folderRef: string;
  idempotencyKey: string;
};
export type JobRef = { accountId: string; jobId: string };
export type PlanRef = { accountId: string; planId: string };
export type Accepted = { jobId: string };

export interface OgkApi {
  integrations?: IntegrationsApi;
  bootstrap(): Promise<Bootstrap>;
  subscribe(listener: (event: Event) => void): Promise<() => void>;
  query(request: QueryRequest): Promise<Accepted>;
  list(request: ListRequest): Promise<List>;
  group(request: GroupRequest): Promise<Group>;
  detail(request: Owner & { billId: string }): Promise<Detail>;
  select(
    request: SelectionRequest,
  ): Promise<{ selectionId: string; selectedBillCount: number }>;
  plan(request: PlanRequest): Promise<Accepted>;
  getPlan(request: PlanRef): Promise<Plan>;
  start(request: PlanRef & { idempotencyKey: string }): Promise<Accepted>;
  jobs(accountId: string): Promise<Job[]>;
  job(request: JobRef): Promise<Job>;
  cancel(request: JobRef): Promise<Job>;
  retry(request: JobRef & { idempotencyKey: string }): Promise<Accepted>;
}
