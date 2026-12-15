import type { Accepted, Account, JobRef, Owner, PlanRef } from "./types";

export type Mode = "fixture" | "live";
export type Bootstrap = {
  contractVersion: number;
  mode: string;
  today: string;
  accounts: Account[];
  features?: string[];
  activeAccountId?: string | null;
  defaultAccountId?: string | null;
};
export type AccountRef = { accountId: string };
export type Folder = { folderRef: string; displayPath: string };
export type DbStatus = {
  state: "disconnected" | "saved" | "needsAuth" | "connected";
  host?: string;
  email?: string;
  ownerId?: string;
  checkedAt?: string;
  warning?: string;
};
export type GitSettings = {
  remote: string;
  branch: string;
  authorName: string;
  authorEmail: string;
  auth: "https" | "ssh";
  checkedAt?: string;
};
export type GitTools = { version: string; https: boolean; ssh: boolean };
export type GitCheck = {
  checkId: string;
  git: GitTools;
  remote: string;
  branch: string;
  baseOid: string | null;
  empty: boolean;
  remoteRead: boolean;
  checkedAt: string;
};
export type Settings = {
  accounts: Account[];
  account:
    | (Account & {
        authenticated: boolean;
        portalCheckedAt?: string;
        remembered: boolean;
        folder: Folder | null;
        db: DbStatus;
        git: GitSettings | null;
      })
    | null;
  defaultAccountId: string | null;
  vaultCleanupPending: boolean;
  warning?: string;
};
export type Challenge = { challengeId: string; mime: string; bytes: number[] };
type Login = { login: string; password: string; remember: boolean };
type ChallengeAnswer = {
  challengeId: string;
  captcha: string;
  idempotencyKey: string;
};
type Start = PlanRef & { idempotencyKey: string };
export type DbPlan = {
  planId: string;
  host: string;
  ownerId: string;
  email: string;
  table: string;
  columns: string[];
  count: number;
  excluded: { agency: string; registrationNumber: string; reason: string }[];
  asOf: string;
  scope: "period" | "pending";
  from?: string | null;
  to?: string | null;
};
export type GitPlan = {
  planId: string;
  remote: string;
  branch: string;
  baseOid: string | null;
  authorName: string;
  authorEmail: string;
  changes: {
    fileId: string;
    path: string;
    state: "add" | "same" | "conflict";
    bytes: number;
  }[];
  bytes: number;
};
export type DbResult = {
  kind: "db_sync";
  host: string;
  scope: DbPlan["scope"];
  confirmed: number;
  total: number;
};
export type GitResult = {
  kind: "git_publish";
  remote: string;
  branch: string;
  baseOid: string | null;
  commitOid: string | null;
  remoteConfirmed: boolean;
  changes: number;
};
export interface IntegrationsApi {
  settings(request: { accountId?: string }): Promise<Settings>;
  activate(request: { mode: Mode; accountId?: string }): Promise<Bootstrap>;
  challenge(request: {
    accountId?: string;
    challengeId?: string;
    action: "new" | "refresh" | "audio" | "cancel";
  }): Promise<Challenge | null>;
  connect(
    request: ChallengeAnswer & Login & { name: string },
  ): Promise<Account>;
  reauth(
    request: AccountRef &
      ChallengeAnswer &
      ({ useSaved: true } | ({ useSaved: false } & Login)),
  ): Promise<Account>;
  updateAccount(
    request: AccountRef & { name?: string; makeDefault?: boolean },
  ): Promise<Settings>;
  logout(request: AccountRef): Promise<Settings>;
  disconnect(request: AccountRef & { confirmed: true }): Promise<Settings>;
  cleanVault(): Promise<void>;
  pickFolder(request: AccountRef): Promise<Folder | null>;
  dbConnect(
    request: AccountRef & {
      projectUrl: string;
      publishableKey: string;
      email: string;
      password: string;
      remember: boolean;
    },
  ): Promise<DbStatus>;
  dbCheck(request: AccountRef): Promise<DbStatus>;
  dbDisconnect(request: AccountRef): Promise<DbStatus>;
  dbPlan(
    request: (
      | ({ kind: "period" } & Owner)
      | ({ kind: "pending" } & AccountRef)
    ) & { retryJobId?: string },
  ): Promise<DbPlan>;
  dbStart(request: Start): Promise<Accepted>;
  cancelReview(request: AccountRef): Promise<void>;
  gitTools(request: AccountRef): Promise<GitTools>;
  gitCheck(
    request: AccountRef & GitSettings & { interactive: boolean },
  ): Promise<GitCheck>;
  gitSave(
    request: AccountRef & { checkId: string; allowEmpty: boolean },
  ): Promise<GitSettings>;
  gitDisconnect(request: AccountRef): Promise<void>;
  gitPlan(request: JobRef & { fileIds: string[] }): Promise<GitPlan>;
  gitStart(request: Start & { confirmed: true }): Promise<Accepted>;
  gitResume(request: JobRef & { push: boolean }): Promise<Accepted>;
}
