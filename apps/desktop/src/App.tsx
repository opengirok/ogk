import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import {
  attachmentLabel,
  Badge,
  BillDetail,
  date,
  FileList,
  Icon,
  Logo,
  Modal,
  NoticeSummary,
  PlanReview,
  Status,
} from "./components";
import {
  CONTRACT_VERSION,
  type Account,
  type Accepted,
  type Detail,
  type Event,
  type Finished,
  type Group,
  type Job,
  type JobRef,
  type List,
  type ListRequest,
  type OgkApi,
  type Plan,
  type Row,
  type Scope,
} from "./api/types";

import type { Bootstrap, Mode } from "./api/integrations";
import {
  DbSync,
  GitPublish,
  SettingsPanel,
  type Section,
} from "./Integrations";
import { errorCode, errorText, requestKey } from "./errors";

const filters = [
  ["all", "전체 상태"],
  ["received", "접수"],
  ["in_progress", "처리 중"],
  ["open", "공개"],
  ["partial", "부분 공개"],
  ["closed", "비공개"],
] as const;
const workStatus: Record<Job["status"], string> = {
  running: "진행 중",
  succeeded: "완료",
  cancelled: "중지됨",
  interrupted: "중단됨",
  failed: "실패",
  partial: "일부 완료",
  needsReview: "원격 확인 필요",
};
const pageSize = 10;
const firstDay = (today: string) =>
  new Date(Date.parse(today) - 6 * 86_400_000).toISOString().slice(0, 10);

type Range = { from: string; to: string };
type Terminal = Finished | Extract<Event, { kind: "error" }>;

type Route =
  | { kind: "bills" }
  | { kind: "group"; id: string }
  | { kind: "jobs" };
function readRoute(): Route {
  const hash = location.hash.slice(1);
  if (hash === "jobs") return { kind: "jobs" };
  if (hash.startsWith("group/")) {
    try {
      return { kind: "group", id: decodeURIComponent(hash.slice(6)) };
    } catch {
      return { kind: "bills" };
    }
  }
  return { kind: "bills" };
}

function Check({
  count,
  total,
  label,
  change,
}: {
  count: number;
  total: number;
  label: string;
  change: (v: boolean) => void;
}) {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (ref.current) ref.current.indeterminate = count > 0 && count < total;
  }, [count, total]);
  return (
    <input
      ref={ref}
      type="checkbox"
      aria-label={label}
      checked={total > 0 && count === total}
      onChange={(e) => change(e.target.checked)}
    />
  );
}

export function App({ api }: { api: OgkApi }) {
  const [mode, setMode] = useState<Mode>("fixture");
  const [enabled, setEnabled] = useState(false);
  const integrations = enabled ? api.integrations : undefined;
  const live = mode === "live";
  const [realAccounts, setRealAccounts] = useState<Account[]>([]);
  const [portalReady, setPortalReady] = useState(false);
  const [settings, setSettings] = useState<Section | null>(null);
  const [dbSync, setDbSync] = useState<Job | true | null>(null);
  const [gitPublish, setGitPublish] = useState<Job | null>(null);
  const afterSettings = useRef<(() => void) | null>(null);
  const [confirmedRange, setConfirmedRange] = useState<Range | null>(null);
  const [requestedRange, setRequestedRange] = useState<Range | null>(null);
  const [queryJob, setQueryJob] = useState<JobRef | null>(null);
  const [preparing, setPreparing] = useState(false);
  const [detailLoading, setDetailLoading] = useState(false);
  const detailSequence = useRef(0);
  const currentSnapshot = useRef("");
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [accountId, setAccountId] = useState("");
  const [today, setToday] = useState("");
  const [range, setRange] = useState({ from: "", to: "" });
  const [snapshot, setSnapshot] = useState("");
  const [route, setRoute] = useState<Route>(readRoute);
  const [search, setSearch] = useState("");
  const [status, setStatus] = useState("all");
  const [sort, setSort] = useState<ListRequest["sort"]>("received_desc");
  const [page, setPage] = useState(1);
  const [list, setList] = useState<List | null>(null);
  const [detail, setDetail] = useState<Detail | null>(null);
  const [detailVisible, setDetailVisible] = useState(false);
  const [detailDismissed, setDetailDismissed] = useState(false);
  const [agencyDetail, setAgencyDetail] = useState<Detail | null>(null);
  const [group, setGroup] = useState<Group | null>(null);
  const [groupStatus, setGroupStatus] = useState("all");
  const [groupPage, setGroupPage] = useState(1);
  const [scopeModal, setScopeModal] = useState(false);
  const [draftScope, setDraftScope] = useState<"selection" | "period">(
    "period",
  );
  const [plan, setPlan] = useState<Plan | null>(null);
  const [jobs, setJobs] = useState<Job[]>([]);
  const [selectedJob, setSelectedJob] = useState("");
  const [refresh, setRefresh] = useState(0);
  const [revision, setRevision] = useState(0);
  const [lastEvent, setLastEvent] = useState<Event | null>(null);
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [compact, setCompact] = useState(() => window.innerWidth < 960);
  const [keys, setKeys] = useState(false);
  const generation = useRef(0);
  const activation = useRef(0);
  const currentAccount = useRef("");
  const completed = useRef(new Map<string, Terminal>());
  const pending = useRef(new Map<string, (event: Terminal) => void>());
  const sequence = useRef(new Map<string, number>());
  const searchInput = useRef<HTMLInputElement>(null);
  const viewTitle = useRef<HTMLHeadingElement>(null);
  const listScroll = useRef<HTMLDivElement>(null);
  const scrollTop = useRef(0);
  const returnRow = useRef("");
  const startedPlan = useRef<{ id: string; key: string } | null>(null);

  function go(next: Route) {
    const hash =
      next.kind === "group"
        ? "group/" + encodeURIComponent(next.id)
        : next.kind;
    setRoute(next);
    if (location.hash !== "#" + hash) location.hash = hash;
  }
  useEffect(() => {
    const handler = () => setRoute(readRoute());
    addEventListener("hashchange", handler);
    return () => removeEventListener("hashchange", handler);
  }, []);
  useEffect(() => {
    if (route.kind !== "bills")
      viewTitle.current?.focus({ preventScroll: true });
  }, [route]);
  function applyBootstrap(
    info: Bootstrap,
    startQuery = false,
    initial = false,
  ) {
    if (info.contractVersion !== CONTRACT_VERSION)
      throw { code: "CONTRACT_MISMATCH" };
    const mode = info.mode === "live" ? "live" : "fixture";
    const active =
      mode === "live"
        ? (info.activeAccountId ?? "")
        : (info.accounts[0]?.id ?? "");
    const activated = ++activation.current;
    ++generation.current;
    ++detailSequence.current;
    for (const [jobId, finish] of pending.current)
      finish({
        kind: "error",
        jobId,
        accountId: currentAccount.current,
        code: "CANCELLED",
      });
    completed.current.clear();
    sequence.current.clear();
    if (currentAccount.current && currentAccount.current !== active)
      afterSettings.current = null;
    currentAccount.current = active;
    currentSnapshot.current = "";
    setEnabled(info.features?.includes("integrations") ?? false);
    setMode(mode);
    setAccounts(info.accounts);
    setAccountId(active);
    setToday(info.today);
    const range = { from: firstDay(info.today), to: info.today };
    setRange(range);
    setRequestedRange(null);
    setConfirmedRange(null);
    setSnapshot("");
    setList(null);
    setDetail(null);
    setDetailLoading(false);
    setDetailVisible(false);
    setDetailDismissed(false);
    setAgencyDetail(null);
    setGroup(null);
    setPlan(null);
    setJobs([]);
    setSelectedJob("");
    setQueryJob(null);
    setSearch("");
    setStatus("all");
    setPage(1);
    setError("");
    setLoading(mode === "fixture" && !!active);
    scrollTop.current = 0;
    setPortalReady(false);
    if (!initial || (mode === "live" && readRoute().kind === "group"))
      go({ kind: "bills" });
    if (info.features?.includes("integrations") && api.integrations) {
      return api.integrations
        .settings(active && mode === "live" ? { accountId: active } : {})
        .then((result) => {
          if (activated !== activation.current) return;
          const authenticated =
            mode === "live" &&
            result.account?.id === active &&
            result.account.authenticated;
          setRealAccounts(result.accounts);
          setPortalReady(authenticated);
          if (authenticated && startQuery) setRequestedRange(range);
        });
    }
    return Promise.resolve();
  }

  useEffect(() => {
    let active = true;
    let clean: (() => void) | undefined;
    void (async () => {
      clean = await api.subscribe((event) => {
        if (!active || event.accountId !== currentAccount.current) return;
        if (event.seq !== undefined) {
          const last = sequence.current.get(event.jobId) ?? -1;
          if (event.seq <= last) return;
          if (sequence.current.size > 1000) sequence.current.clear();
          sequence.current.set(event.jobId, event.seq);
        }
        if (event.kind === "finished" && event.error?.code === "AUTH_EXPIRED") {
          setPortalReady(false);
        }
        const waiting =
          event.kind === "finished" &&
          (event.result.kind === "query" ||
            event.result.kind === "download_plan");
        if (waiting || event.kind === "error") {
          const callback = pending.current.get(event.jobId);
          if (callback) callback(event);
          else {
            if (completed.current.size > 100) completed.current.clear();
            completed.current.set(event.jobId, event);
          }
        } else if (
          event.kind !== "finished" ||
          !["db_plan", "git_plan"].includes(event.result.kind)
        ) {
          setLastEvent(event);
        }
      });
      if (!active) {
        clean();
        return;
      }
      const info = await api.bootstrap();
      if (active) await applyBootstrap(info, false, true);
    })().catch((error) => {
      if (active) {
        setLoading(false);
        setError(errorText(error));
      }
    });
    return () => {
      active = false;
      clean?.();
    };
  }, [api]);

  async function finish(
    promise: Promise<Accepted>,
    onAccepted?: (jobId: string) => void,
  ): Promise<Finished> {
    const account = accountId;
    const { jobId } = await promise;
    if (account !== currentAccount.current) throw { code: "CANCELLED" };
    onAccepted?.(jobId);
    const event = completed.current.get(jobId);
    if (event) {
      completed.current.delete(jobId);
      if (event.kind === "error") throw event;
      return event;
    }
    return new Promise((resolve, reject) => {
      let timer: number | undefined;
      let checking = false;
      const settle = (result: Terminal) => {
        window.clearTimeout(timer);
        window.clearInterval(timer);
        pending.current.delete(jobId);
        if (result.kind === "error") reject(result);
        else resolve(result);
      };
      pending.current.set(jobId, settle);
      if (live) {
        timer = window.setInterval(() => {
          if (checking) return;
          checking = true;
          void api
            .job({ accountId: account, jobId })
            .then((job) => {
              if (job.status === "running") return;
              if (job.error || !job.result) {
                settle({
                  kind: "error",
                  jobId,
                  accountId: account,
                  code: job.error?.code ?? "LOCAL_DATA_ERROR",
                  retryAt: job.error?.retryAt,
                });
              } else {
                settle({
                  kind: "finished",
                  jobId,
                  accountId: account,
                  seq: job.seq,
                  status: job.status,
                  result: job.result,
                });
              }
            })
            .catch((error) => {
              if (errorCode(error) === "REF_OUT_OF_SCOPE")
                settle({
                  kind: "error",
                  jobId,
                  accountId: account,
                  code: "CANCELLED",
                });
            })
            .finally(() => {
              checking = false;
            });
        }, 1500);
      } else {
        timer = window.setTimeout(
          () =>
            settle({
              kind: "error",
              jobId,
              accountId: account,
              code: "NETWORK_TIMEOUT",
            }),
          10000,
        );
      }
    });
  }

  const queryFrom = live ? requestedRange?.from : range.from;
  const queryTo = live ? requestedRange?.to : range.to;
  useEffect(() => {
    currentAccount.current = accountId;
    if (!accountId || !queryFrom || !queryTo) return;
    const requestGeneration = ++generation.current;
    let active = true;
    setError("");
    setLoading(true);
    if (!live) {
      setDetail(null);
      setDetailVisible(false);
      setDetailDismissed(false);
      setList(null);
      setSnapshot("");
      setGroup(null);
      setPage(1);
      scrollTop.current = 0;
    }
    void finish(
      api.query({
        accountId,
        from: queryFrom,
        to: queryTo,
        generation: requestGeneration,
        idempotencyKey: requestKey(),
      }),
      (jobId) => {
        if (active && live) setQueryJob({ accountId, jobId });
      },
    )
      .then((event) => {
        if (!active || requestGeneration !== generation.current) return;
        if (event.status !== "succeeded" || event.result.kind !== "query")
          throw { code: "LOCAL_DATA_ERROR" };
        currentSnapshot.current = event.result.snapshotId;
        ++detailSequence.current;
        setDetail(null);
        setDetailVisible(false);
        setDetailDismissed(false);
        setSnapshot(event.result.snapshotId);
        setConfirmedRange({ from: queryFrom, to: queryTo });
        setPage(1);
        scrollTop.current = 0;
      })
      .catch((error) => {
        if (!active) return;
        if (errorCode(error) === "AUTH_EXPIRED") setPortalReady(false);
        if (errorCode(error) !== "CANCELLED") setError(errorText(error));
      })
      .finally(() => {
        if (active) {
          setLoading(false);
          setQueryJob(null);
        }
      });
    return () => {
      active = false;
    };
  }, [api, accountId, live, queryFrom, queryTo, refresh]);

  async function integrationChanged(
    info: Bootstrap | "reload" | "rename",
    startQuery = false,
  ) {
    if (info === "rename") {
      const next = await api.bootstrap();
      setAccounts(next.accounts);
      if (integrations)
        setRealAccounts(
          (await integrations.settings(accountId ? { accountId } : {}))
            .accounts,
        );
      return;
    }
    await applyBootstrap(
      info === "reload" ? await api.bootstrap() : info,
      startQuery,
    );
  }

  async function changeOrganization(value: string) {
    if (busy) return;
    setBusy(true);
    try {
      if (
        integrations &&
        (!value ||
          value === "fixture" ||
          realAccounts.some((account) => account.id === value))
      ) {
        if (!value) {
          setSettings("portal");
          return;
        }
        const info = await integrations.activate(
          value === "fixture"
            ? { mode: "fixture" }
            : { mode: "live", accountId: value },
        );
        await applyBootstrap(info, info.mode === "live");
      } else {
        currentAccount.current = value;
        setAccountId(value);
        setJobs([]);
        setSearch("");
        setStatus("all");
        setPlan(null);
        setAgencyDetail(null);
        go({ kind: "bills" });
      }
    } catch (error) {
      setError(errorText(error));
    } finally {
      setBusy(false);
    }
  }

  function showSettings(section: Section, next?: () => void) {
    afterSettings.current = next ?? null;
    setSettings(section);
  }

  function closeSettings() {
    setSettings(null);
    const next = afterSettings.current;
    afterSettings.current = null;
    next?.();
  }

  function lookup(next: Range) {
    setRequestedRange(next);
    setRefresh((n) => n + 1);
  }

  async function cancelQuery() {
    if (!queryJob) return;
    try {
      await api.cancel(queryJob);
    } catch (error) {
      setError(errorText(error));
    }
  }

  useEffect(() => {
    if (!snapshot) return;
    let active = true;
    void api
      .list({
        accountId,
        snapshotId: snapshot,
        search,
        status,
        sort,
        page,
        pageSize,
      })
      .then((result) => {
        if (!active) return;
        setList(result);
        if (page > 1 && !result.rows.length) setPage(1);
        const first = result.rows[0];
        if (first?.kind === "single")
          setDetail((current) =>
            current &&
            result.rows.some(
              (row) => row.kind === "single" && row.billId === current.billId,
            )
              ? current
              : null,
          );
        else setDetail(null);
      })
      .catch((e) => {
        if (active) setError(errorText(e));
      });
    return () => {
      active = false;
    };
  }, [api, accountId, snapshot, search, status, sort, page, revision]);

  useEffect(() => {
    const first = list?.rows[0];
    if (
      live ||
      detail ||
      detailDismissed ||
      loading ||
      !snapshot ||
      route.kind !== "bills" ||
      first?.kind !== "single"
    )
      return;
    let active = true;
    void api
      .detail({ accountId, snapshotId: snapshot, billId: first.billId })
      .then((result) => {
        if (active) setDetail((current) => current ?? result);
      })
      .catch((e) => {
        if (active) setError(errorText(e));
      });
    return () => {
      active = false;
    };
  }, [
    api,
    accountId,
    snapshot,
    list,
    detail,
    detailDismissed,
    loading,
    route,
    live,
  ]);

  useEffect(() => {
    if (!snapshot || route.kind !== "group") return;
    let active = true;
    void api
      .group({
        accountId,
        snapshotId: snapshot,
        rowId: route.id,
        status: groupStatus,
        page: groupPage,
        pageSize,
      })
      .then((result) => {
        if (active) setGroup(result);
      })
      .catch((e) => {
        if (active) setError(errorText(e));
      });
    return () => {
      active = false;
    };
  }, [api, accountId, snapshot, route, groupStatus, groupPage]);

  useEffect(() => {
    if (!accountId) return;
    let active = true;
    let checking = false;
    function loadJobs() {
      if (checking) return;
      checking = true;
      void api
        .jobs(accountId)
        .then((values) => {
          if (!active) return;
          setJobs((previous) =>
            values.map((job) => {
              const old = previous.find((entry) => entry.id === job.id);
              return old && old.seq > job.seq ? old : job;
            }),
          );
          setSelectedJob((old) =>
            values.some((j) => j.id === old) ? old : (values[0]?.id ?? ""),
          );
        })
        .catch((error) => {
          if (active) setError(errorText(error));
        })
        .finally(() => {
          checking = false;
        });
    }
    loadJobs();
    const timer =
      live && route.kind === "jobs"
        ? window.setInterval(loadJobs, 1500)
        : undefined;
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, [api, accountId, route, lastEvent, live]);

  useEffect(() => {
    if (route.kind !== "bills" || !list || !listScroll.current) return;
    const element = listScroll.current;
    element.scrollTop = scrollTop.current;
    if (returnRow.current) {
      const row = Array.from(
        element.querySelectorAll<HTMLButtonElement>("[data-row-id]"),
      ).find((node) => node.dataset.rowId === returnRow.current);
      row?.focus({ preventScroll: true });
      returnRow.current = "";
    }
  }, [route, list]);

  useEffect(() => {
    const handler = (event: globalThis.KeyboardEvent) => {
      if (
        event.isComposing ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey ||
        document.querySelector("dialog[open]")
      )
        return;
      const target = event.target as HTMLElement | null;
      if (target?.matches("input, select, textarea")) return;
      if (event.key === "/" && route.kind === "bills") {
        event.preventDefault();
        searchInput.current?.focus();
      }
      if (event.key === "?") setKeys(true);
      if (event.key === "Escape" && route.kind === "group") back();
    };
    addEventListener("keydown", handler);
    return () => removeEventListener("keydown", handler);
  }, [route]);

  const owner = { accountId, snapshotId: snapshot };
  const job = jobs.find((j) => j.id === selectedJob);
  const selectedCount = list?.selectedBillCount ?? 0;
  const pages = Math.max(1, Math.ceil((list?.rowCount ?? 0) / pageSize));
  const account = accounts.find((a) => a.id === accountId);
  const hasRunning = jobs.some((j) => j.status === "running");
  const firstRow = list?.rows[0];
  const jobFiles = job?.items
    ?.filter((item) => item.state === "saved" && item.fileId)
    .map((item) => ({
      id: item.fileId!,
      name: item.name,
      bytes: item.bytes ?? 0,
    }));
  const jobFailed = job?.items?.filter((item) => item.state === "failed") ?? [];
  const downloadJob = !job?.kind || job.kind === "download";

  function operationError(error: unknown) {
    if (errorCode(error) === "AUTH_EXPIRED") setPortalReady(false);
    if (errorCode(error) !== "CANCELLED") setError(errorText(error));
  }

  async function showStarted(jobId: string) {
    setPlan(null);
    setDbSync(null);
    setGitPublish(null);
    setSelectedJob(jobId);
    go({ kind: "jobs" });
    try {
      setJobs(await api.jobs(accountId));
    } catch (error) {
      operationError(error);
    }
  }

  async function resumeGit(job: Job, push: boolean) {
    if (!integrations || busy) return;
    setBusy(true);
    try {
      await showStarted(
        (await integrations.gitResume({ accountId, jobId: job.id, push }))
          .jobId,
      );
    } catch (error) {
      operationError(error);
    } finally {
      setBusy(false);
    }
  }

  async function select(
    operation: "select" | "deselect" | "clear",
    token?: string,
  ) {
    if (!snapshot) return;
    try {
      await api.select({ ...owner, operation, token });
      if (currentAccount.current === accountId) setRevision((n) => n + 1);
    } catch (e) {
      setError(errorText(e));
    }
  }
  function filter(action: () => void) {
    void select("clear");
    action();
    setPage(1);
    scrollTop.current = 0;
  }
  function remember() {
    if (listScroll.current) scrollTop.current = listScroll.current.scrollTop;
  }
  function back() {
    ++detailSequence.current;
    setDetailLoading(false);
    setGroup(null);
    go({ kind: "bills" });
  }
  async function openRow(row: Row) {
    remember();
    if (row.kind === "multi") {
      ++detailSequence.current;
      setDetailLoading(false);
      returnRow.current = row.rowId;
      setGroupStatus("all");
      setGroupPage(1);
      setGroup(null);
      go({ kind: "group", id: row.rowId });
    } else {
      const operation = ++detailSequence.current;
      setDetailLoading(true);
      try {
        const result = await api.detail({ ...owner, billId: row.billId });
        if (
          accountId === currentAccount.current &&
          operation === detailSequence.current
        ) {
          setDetail(result);
          setDetailVisible(true);
          setDetailDismissed(false);
        }
      } catch (error) {
        if (operation === detailSequence.current) operationError(error);
      } finally {
        if (operation === detailSequence.current) setDetailLoading(false);
      }
    }
  }
  function rowKey(event: KeyboardEvent<HTMLButtonElement>) {
    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
    event.preventDefault();
    const controls = Array.from(
      listScroll.current?.querySelectorAll<HTMLButtonElement>(
        "[data-row-id]",
      ) ?? [],
    );
    controls[
      controls.indexOf(event.currentTarget) + (event.key === "ArrowUp" ? -1 : 1)
    ]?.focus();
  }
  async function openAgency(billId: string) {
    const operation = ++detailSequence.current;
    setDetailLoading(true);
    try {
      const result = await api.detail({ ...owner, billId });
      if (
        accountId === currentAccount.current &&
        operation === detailSequence.current
      )
        setAgencyDetail(result);
    } catch (error) {
      if (operation === detailSequence.current) operationError(error);
    } finally {
      if (operation === detailSequence.current) setDetailLoading(false);
    }
  }
  async function prepare(scope: Scope) {
    if (!snapshot || busy) return;
    setBusy(true);
    setScopeModal(false);
    setAgencyDetail(null);
    setError("");
    try {
      let folderRef = "preview";
      if (live && integrations) {
        const info = await integrations.settings({ accountId });
        const folder =
          info.account?.folder ??
          (await integrations.pickFolder({ accountId }));
        if (!folder) return;
        folderRef = folder.folderRef;
        setPreparing(true);
      }
      const event = await finish(
        api.plan({ ...owner, folderRef, scope, idempotencyKey: requestKey() }),
      );
      if (event.status !== "succeeded" || event.result.kind !== "download_plan")
        throw { code: "LOCAL_DATA_ERROR" };
      const response = await api.getPlan({
        accountId,
        planId: event.result.planId,
      });
      if (
        accountId === currentAccount.current &&
        snapshot === currentSnapshot.current
      )
        setPlan(response);
    } catch (error) {
      operationError(error);
    } finally {
      setPreparing(false);
      setBusy(false);
    }
  }
  async function start() {
    if (!plan || busy) return;
    if (startedPlan.current?.id !== plan.id)
      startedPlan.current = { id: plan.id, key: requestKey() };
    setBusy(true);
    try {
      const { jobId } = await api.start({
        accountId,
        planId: plan.id,
        idempotencyKey: startedPlan.current.key,
      });
      await showStarted(jobId);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }
  async function jobAction(downloading: Job, retry: boolean) {
    if (busy) return;
    setBusy(true);
    try {
      if (retry) {
        const { jobId } = await api.retry({
          accountId,
          jobId: downloading.id,
          idempotencyKey: requestKey(),
        });
        setJobs(await api.jobs(accountId));
        setSelectedJob(jobId);
      } else {
        await api.cancel({ accountId, jobId: downloading.id });
        setJobs(await api.jobs(accountId));
      }
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className={"app" + (compact ? " compact" : "")}>
      <aside aria-label="탐색">
        <div className="between">
          <Logo />
          <button
            className="icon sidebar-toggle"
            aria-label={compact ? "탐색 펼치기" : "탐색 접기"}
            onClick={() => setCompact(!compact)}
          >
            <Icon name={compact ? "right" : "left"} />
          </button>
        </div>
        <label className="org">
          <span className="avatar">
            <Icon name="building" />
          </span>
          <span className="fill org-label">
            <span className="sr">조직</span>
            <select
              aria-label="조직"
              value={live ? accountId : accountId || "fixture"}
              disabled={
                busy || hasRunning || (!integrations && !accounts.length)
              }
              onChange={(event) => void changeOrganization(event.target.value)}
            >
              {live && <option value="">조직 선택</option>}
              {!live &&
                accounts.map((account) => (
                  <option key={account.id} value={account.id}>
                    {account.name}
                  </option>
                ))}
              {integrations &&
                realAccounts.map((account) => (
                  <option key={account.id} value={account.id}>
                    {account.name}
                  </option>
                ))}
              {live && <option value="fixture">예시로 돌아가기</option>}
            </select>
            <small>
              <i className="dot" /> {live ? "실제 데이터" : "예시 데이터"}
            </small>
          </span>
        </label>
        {integrations && !live && !compact && (
          <button
            className="btn connect-shortcut"
            onClick={() => showSettings("portal")}
          >
            내 계정 연결
          </button>
        )}
        <nav aria-label="업무">
          <button
            aria-label="청구 내역"
            className={route.kind !== "jobs" ? "current" : ""}
            aria-current={route.kind !== "jobs" ? "page" : undefined}
            onClick={back}
          >
            <Icon name="bills" />
            <span>청구 내역</span>
          </button>
          <button
            aria-label="작업 기록"
            className={route.kind === "jobs" ? "current" : ""}
            aria-current={route.kind === "jobs" ? "page" : undefined}
            onClick={() => {
              remember();
              go({ kind: "jobs" });
            }}
          >
            <Icon name="jobs" />
            <span>작업 기록</span>
          </button>
          {integrations && (
            <button
              aria-label="계정 및 연동"
              title="계정 및 연동"
              onClick={() => showSettings("portal")}
            >
              <Icon name="settings" />
              <span>계정 및 연동</span>
            </button>
          )}
        </nav>
        <div className="side-foot">
          <button
            className="link"
            onClick={() => setKeys(true)}
            aria-label="키보드 단축키"
            title="키보드 단축키"
          >
            <span>키보드 단축키</span>
            <kbd>?</kbd>
          </button>
          <small>
            {live
              ? "실제 데이터"
              : integrations
                ? "예시 데이터"
                : "설치 앱에서 연결할 수 있습니다"}
          </small>
        </div>
      </aside>
      <main>
        <header className="between head">
          <h1 ref={viewTitle} tabIndex={-1}>
            {route.kind === "jobs"
              ? "작업 기록"
              : route.kind === "group"
                ? "복수청구 상세"
                : "청구 내역"}
            {route.kind === "bills" && list && (
              <span className="total">{list.rowCount}</span>
            )}
          </h1>
          <div className="actions wrap">
            {hasRunning && route.kind !== "jobs" && (
              <button
                className="btn running"
                onClick={() => go({ kind: "jobs" })}
              >
                <Icon name="jobs" />
                작업 중
              </button>
            )}
            {route.kind === "group" && (
              <button className="btn" onClick={back}>
                <Icon name="left" />
                청구 내역으로
              </button>
            )}
            {route.kind === "bills" && (
              <>
                <button
                  className="icon"
                  aria-label="새로고침"
                  disabled={
                    loading ||
                    busy ||
                    (live && (!portalReady || !confirmedRange))
                  }
                  onClick={() =>
                    live && confirmedRange
                      ? lookup(confirmedRange)
                      : setRefresh((n) => n + 1)
                  }
                >
                  <Icon name="refresh" />
                </button>
                {live && integrations && (
                  <button
                    className="btn"
                    disabled={busy || hasRunning || !accountId}
                    onClick={() => setDbSync(true)}
                  >
                    DB 동기화
                  </button>
                )}
                <button
                  className="btn primary"
                  disabled={loading || busy || hasRunning || !list?.rowCount}
                  onClick={() => {
                    setDraftScope(selectedCount ? "selection" : "period");
                    setScopeModal(true);
                  }}
                >
                  <Icon name="download" />
                  파일 저장
                </button>
              </>
            )}
          </div>
        </header>
        {error && (
          <div className="alert between" role="alert">
            <span>{error}</span>
            <button
              className="icon"
              aria-label="알림 닫기"
              onClick={() => setError("")}
            >
              <Icon name="close" />
            </button>
          </div>
        )}
        {route.kind === "bills" && (
          <>
            {live && (
              <div className="live-context between wrap" aria-live="polite">
                <span>
                  <strong>
                    실제 데이터{account ? " · " + account.name : ""}
                  </strong>
                  {confirmedRange && (
                    <small>
                      {" "}
                      · 완료된 조회 {confirmedRange.from} ~ {confirmedRange.to}
                    </small>
                  )}
                  {loading && <small> · 조회 중</small>}
                </span>
                {queryJob && (
                  <button className="btn" onClick={() => void cancelQuery()}>
                    조회 중지
                  </button>
                )}
                {!portalReady && !loading && (
                  <div className="actions wrap">
                    <button
                      className="btn"
                      onClick={() => showSettings("portal")}
                    >
                      {accountId ? "포털 로그인" : "계정 연결"}
                    </button>
                    {!accountId && (
                      <button
                        className="btn"
                        onClick={() => void changeOrganization("fixture")}
                      >
                        예시 보기
                      </button>
                    )}
                  </div>
                )}
              </div>
            )}
            <div className="filters">
              <div className="period row">
                <input
                  aria-label="조회 시작일"
                  type="date"
                  max={range.to || today}
                  value={range.from}
                  onChange={(e) => {
                    if (e.target.value)
                      setRange((current) => ({
                        ...current,
                        from: e.target.value,
                      }));
                  }}
                />
                <span>–</span>
                <input
                  aria-label="조회 종료일"
                  type="date"
                  min={range.from}
                  max={today}
                  value={range.to}
                  onChange={(e) => {
                    if (e.target.value)
                      setRange((current) => ({
                        ...current,
                        to: e.target.value,
                      }));
                  }}
                />
                {live && (
                  <button
                    className="btn primary"
                    disabled={
                      loading || busy || !portalReady || range.from > range.to
                    }
                    onClick={() => lookup(range)}
                  >
                    조회
                  </button>
                )}
              </div>
              <select
                aria-label="처리 상태"
                value={status}
                onChange={(e) => filter(() => setStatus(e.target.value))}
              >
                {filters.map(([value, label]) => (
                  <option key={value} value={value}>
                    {label}
                  </option>
                ))}
              </select>
              <label className="search">
                <Icon name="search" />
                <input
                  ref={searchInput}
                  type="search"
                  aria-label="청구 검색"
                  placeholder="제목, 기관, 접수번호 검색"
                  value={search}
                  onChange={(e) => filter(() => setSearch(e.target.value))}
                />
                <kbd>/</kbd>
              </label>
            </div>
            <div
              className={
                "panel" + (detailVisible && detail ? " detail-open" : "")
              }
            >
              <section className="list" aria-label="청구 내역">
                <div className="gridrow tablehead">
                  <Check
                    label="이 페이지 전체 선택"
                    count={
                      list?.rows.reduce(
                        (sum, row) => sum + row.selectedCount,
                        0,
                      ) ?? 0
                    }
                    total={
                      list?.rows.reduce(
                        (sum, row) => sum + row.matchCount,
                        0,
                      ) ?? 0
                    }
                    change={(checked) =>
                      list &&
                      void select(
                        checked ? "select" : "deselect",
                        list.pageToken,
                      )
                    }
                  />
                  <span>청구 제목</span>
                  <button
                    className="sort"
                    onClick={() => {
                      setSort(
                        sort === "received_desc"
                          ? "received_asc"
                          : "received_desc",
                      );
                      setPage(1);
                      scrollTop.current = 0;
                    }}
                  >
                    접수일 {sort === "received_desc" ? "↓" : "↑"}
                  </button>
                  <span>처리 상태</span>
                </div>
                <div className="bill-list scroller" ref={listScroll}>
                  {loading && !list ? (
                    <p className="empty" role="status">
                      청구 내역을 조회하는 중…
                    </p>
                  ) : !list?.rows.length ? (
                    <div className="empty">
                      <strong>
                        {live && !snapshot
                          ? "아직 조회한 청구가 없습니다"
                          : "조건에 맞는 청구가 없습니다"}
                      </strong>
                      <p>
                        {live && !snapshot
                          ? portalReady
                            ? "기간을 선택하고 조회를 눌러 주세요."
                            : "조직 계정으로 로그인해 주세요."
                          : "조회 기간이나 검색어를 바꿔 보세요."}
                      </p>
                    </div>
                  ) : (
                    list.rows.map((row) => (
                      <div
                        key={row.rowId}
                        className={
                          "gridrow bill" +
                          (row.selectedCount ? " selected" : "") +
                          (row.kind === "single" &&
                          row.billId === detail?.billId
                            ? " active"
                            : "")
                        }
                      >
                        <Check
                          label={
                            row.title +
                            (row.kind === "multi"
                              ? " · 일치한 " + row.matchCount + "건"
                              : "") +
                            " 선택"
                          }
                          count={row.selectedCount}
                          total={row.matchCount}
                          change={(checked) =>
                            void select(
                              checked ? "select" : "deselect",
                              row.matchToken,
                            )
                          }
                        />
                        <button
                          className="bill-title"
                          data-row-id={row.rowId}
                          onKeyDown={rowKey}
                          onClick={() => void openRow(row)}
                        >
                          <strong>{row.title}</strong>
                          <small>
                            {row.kind === "multi" ? (
                              <>
                                <span className="multi-tag">
                                  <Icon name="groups" size={12} />
                                  복수청구
                                </span>
                                {row.billCount}건 · {row.agencyCount}개 기관
                                {row.matchCount < row.billCount &&
                                  " · " + row.matchCount + "건 일치"}
                              </>
                            ) : (
                              `${row.agency} · ${row.registrationNumber}`
                            )}
                          </small>
                        </button>
                        <span className="date-cell">
                          {date(row.receivedDate.slice(5))}
                        </span>
                        {row.kind === "multi" ? (
                          <Badge
                            tone={
                              row.notice.completed === row.billCount
                                ? "open"
                                : "partial"
                            }
                          >
                            통지 {row.notice.completed}/{row.billCount}
                          </Badge>
                        ) : (
                          <Status bill={row} />
                        )}
                      </div>
                    ))
                  )}
                </div>
                <div className="between pager">
                  <div>
                    {selectedCount > 0 && (
                      <button
                        className="link"
                        onClick={() => void select("clear")}
                      >
                        {selectedCount}건 선택 <Icon name="close" size={12} />
                      </button>
                    )}{" "}
                    <small>{list?.rowCount ?? 0}개 항목</small>
                  </div>
                  <div className="row">
                    <button
                      className="icon"
                      aria-label="이전 페이지"
                      disabled={page <= 1}
                      onClick={() => {
                        scrollTop.current = 0;
                        setPage(page - 1);
                      }}
                    >
                      <Icon name="left" />
                    </button>
                    <span>
                      {page} / {pages}
                    </span>
                    <button
                      className="icon"
                      aria-label="다음 페이지"
                      disabled={page >= pages}
                      onClick={() => {
                        scrollTop.current = 0;
                        setPage(page + 1);
                      }}
                    >
                      <Icon name="right" />
                    </button>
                  </div>
                </div>
              </section>
              {live &&
                !detail &&
                firstRow?.kind === "single" &&
                !detailDismissed && (
                  <article
                    className="detail scroller"
                    aria-label="첫 청구 요약"
                  >
                    <Status bill={firstRow} />
                    <h2>{firstRow.title}</h2>
                    <p>
                      {firstRow.agency} · 접수 {firstRow.registrationNumber}
                    </p>
                    <p className="muted">{date(firstRow.receivedDate)}</p>
                    <button
                      className="btn"
                      disabled={detailLoading}
                      onClick={() => void openRow(firstRow)}
                    >
                      청구 상세 열기
                    </button>
                  </article>
                )}
              {detail && (
                <BillDetail
                  bill={detail}
                  close={() => {
                    setDetailVisible(false);
                    setDetail(null);
                    setDetailDismissed(true);
                  }}
                  save={() =>
                    void prepare({ kind: "bill", billId: detail.billId })
                  }
                  saveFile={(attachmentId) =>
                    void prepare({ kind: "attachment", attachmentId })
                  }
                />
              )}
            </div>
          </>
        )}
        {route.kind === "group" &&
          (group ? (
            <div className="content scroller">
              <section className="card comparison" aria-label="복수청구 상세">
                <div className="comparison-intro">
                  <h2>{group.title}</h2>
                  <p className="muted">
                    동일 제목 {group.billCount}건 · {group.agencyCount}개 기관
                  </p>
                  {group.commonBody && (
                    <details className="request">
                      <summary>공통 청구 내용</summary>
                      <p>{group.commonBody}</p>
                    </details>
                  )}
                  <NoticeSummary group={group} live={live} />
                </div>
                <div className="between comparison-head wrap">
                  <h3>청구별 결과</h3>
                  <div className="actions">
                    <select
                      aria-label="청구별 결과 필터"
                      value={groupStatus}
                      onChange={(e) => {
                        setGroupStatus(e.target.value);
                        setGroupPage(1);
                      }}
                    >
                      <option value="all">전체 청구</option>
                      <option value="notified">통지 완료</option>
                      <option value="pending">미통지</option>
                      {filters.slice(3).map(([value, label]) => (
                        <option key={value} value={value}>
                          {label}
                        </option>
                      ))}
                    </select>
                    <button
                      className="btn"
                      disabled={
                        busy || hasRunning || (!live && !group.attachmentCount)
                      }
                      onClick={() =>
                        void prepare({ kind: "group", rowId: group.rowId })
                      }
                    >
                      <Icon name="download" />
                      전체 첨부 저장
                    </button>
                  </div>
                </div>
                <table className="comparison-table">
                  <caption className="sr">{group.title} 청구별 결과</caption>
                  <thead>
                    <tr>
                      <th scope="col">기관</th>
                      <th scope="col">처리 결과</th>
                      <th scope="col" className="notice-col">
                        통지일
                      </th>
                      <th scope="col">첨부</th>
                    </tr>
                  </thead>
                  <tbody>
                    {group.rows.length ? (
                      group.rows.map((b) => (
                        <tr key={b.billId}>
                          <th scope="row">
                            <button
                              className="link"
                              onClick={() => void openAgency(b.billId)}
                            >
                              <Icon name="right" size={13} />
                              {b.agency}
                            </button>
                            <small>접수 {b.registrationNumber}</small>
                          </th>
                          <td>
                            <Status bill={b} />
                            {b.resultSummary && (
                              <small>{b.resultSummary}</small>
                            )}
                            <small className="notice-compact">
                              통지 {date(b.noticeDate)}
                            </small>
                          </td>
                          <td className="notice-col">{date(b.noticeDate)}</td>
                          <td>
                            {b.attachments.state === "available" ||
                            b.attachments.state === "unqueried" ? (
                              <button
                                className="link"
                                aria-label={
                                  b.agency + " 첨부 " + attachmentLabel(b)
                                }
                                onClick={() => void openAgency(b.billId)}
                              >
                                <Icon name="clip" size={14} />
                                {attachmentLabel(b)}
                              </button>
                            ) : (
                              attachmentLabel(b)
                            )}
                          </td>
                        </tr>
                      ))
                    ) : (
                      <tr>
                        <td colSpan={4}>해당 상태의 청구가 없습니다.</td>
                      </tr>
                    )}
                  </tbody>
                </table>
                {group.filteredBillCount > pageSize && (
                  <div className="pager actions">
                    <button
                      className="btn"
                      disabled={groupPage === 1}
                      onClick={() => setGroupPage(groupPage - 1)}
                    >
                      이전
                    </button>
                    <button
                      className="btn"
                      disabled={groupPage * pageSize >= group.filteredBillCount}
                      onClick={() => setGroupPage(groupPage + 1)}
                    >
                      다음
                    </button>
                  </div>
                )}
              </section>
            </div>
          ) : (
            <p className="empty" role="status">
              복수청구 결과를 조회하는 중…
            </p>
          ))}
        {route.kind === "jobs" && (
          <div className="panel jobs-panel">
            <section className="list scroller" aria-label="작업 기록">
              {jobs.length ? (
                jobs.map((item) => (
                  <button
                    key={item.id}
                    className={"job " + (item.id === job?.id ? "active" : "")}
                    aria-current={item.id === job?.id ? "true" : undefined}
                    onClick={() => setSelectedJob(item.id)}
                  >
                    <span className="avatar">
                      <Icon name="download" />
                    </span>
                    <span className="fill">
                      <strong>{item.title}</strong>
                      <small>
                        {account?.name} ·{" "}
                        {new Date(item.createdAt).toLocaleString("ko-KR")}
                      </small>
                      <small>
                        {item.result?.kind === "db_sync"
                          ? "확정 " + item.result.confirmed + "건"
                          : item.result?.kind === "git_publish"
                            ? item.result.branch
                            : "저장 " +
                              item.saved +
                              "개 · 건너뜀 " +
                              item.skipped +
                              "개"}
                      </small>
                    </span>
                    <Badge
                      tone={item.status === "succeeded" ? "open" : "partial"}
                    >
                      {workStatus[item.status]}
                    </Badge>
                  </button>
                ))
              ) : (
                <p className="empty">작업 기록이 없습니다.</p>
              )}
            </section>
            {job && (
              <article className="job-detail scroller">
                <Badge tone={job.status === "succeeded" ? "open" : "partial"}>
                  {workStatus[job.status]}
                </Badge>
                <h2>{job.title}</h2>
                <p className="row muted">
                  <Icon name="folder" />
                  {job.folder}
                </p>
                {downloadJob && (
                  <div className="note">
                    <strong>
                      저장 {job.saved} / {job.files.length}개
                    </strong>
                    <progress
                      aria-label="저장 진행"
                      max={job.files.length || 1}
                      value={job.saved}
                    />
                    <small>
                      건너뜀 {job.skipped}개
                      {live ? " · 실패 " + (job.failed ?? 0) + "개" : ""}
                    </small>
                  </div>
                )}
                {job.result?.kind === "db_sync" && (
                  <div className="note">
                    <strong>
                      반영 확인 {job.result.confirmed} / {job.result.total}건
                    </strong>
                    <progress
                      aria-label="DB 동기화 진행"
                      max={job.result.total || 1}
                      value={job.result.confirmed}
                    />
                  </div>
                )}
                {job.result?.kind === "git_publish" && (
                  <div className="note stack">
                    <strong>
                      {job.result.branch} ·{" "}
                      {job.result.remoteConfirmed
                        ? "원격 반영 확인"
                        : "원격 반영 미확인"}
                    </strong>
                    {job.result.commitOid && (
                      <code className="selectable">{job.result.commitOid}</code>
                    )}
                  </div>
                )}
                {job.error && (
                  <p className="alert" role="status">
                    {errorText(job.error)}
                  </p>
                )}
                <div className="actions wrap">
                  {job.status === "running" && (
                    <button
                      className="btn"
                      disabled={busy}
                      onClick={() => void jobAction(job, false)}
                    >
                      작업 중지
                    </button>
                  )}
                  {downloadJob &&
                    ["cancelled", "interrupted", "partial", "failed"].includes(
                      job.status,
                    ) && (
                      <button
                        className="btn primary"
                        disabled={busy || hasRunning}
                        onClick={() => void jobAction(job, true)}
                      >
                        남은 파일 다시 받기
                      </button>
                    )}
                  {live &&
                    downloadJob &&
                    !!jobFiles?.length &&
                    job.status !== "running" && (
                      <button
                        className="btn"
                        disabled={busy || hasRunning}
                        onClick={() => setGitPublish(job)}
                      >
                        Git 게시
                      </button>
                    )}
                  {live &&
                    job.result?.kind === "db_sync" &&
                    ["cancelled", "partial", "failed", "needsReview"].includes(
                      job.status,
                    ) && (
                      <button
                        className="btn"
                        disabled={busy || hasRunning}
                        onClick={() => setDbSync(job)}
                      >
                        미확정 반영 다시 검토
                      </button>
                    )}
                  {live &&
                    job.result?.kind === "git_publish" &&
                    job.result.commitOid &&
                    ["cancelled", "failed", "needsReview"].includes(
                      job.status,
                    ) && (
                      <>
                        <button
                          className="btn"
                          disabled={busy || hasRunning}
                          onClick={() => void resumeGit(job, false)}
                        >
                          원격 다시 확인
                        </button>
                        <button
                          className="btn"
                          disabled={busy || hasRunning}
                          onClick={() => void resumeGit(job, true)}
                        >
                          같은 커밋 다시 게시
                        </button>
                      </>
                    )}
                </div>
                {job.saved > 0 && downloadJob && (
                  <FileList
                    files={
                      live ? (jobFiles ?? []) : job.files.slice(0, job.saved)
                    }
                  />
                )}
                {!!jobFailed.length && (
                  <details>
                    <summary>실패한 파일 {jobFailed.length}개</summary>
                    <ul className="exclusions">
                      {jobFailed.map((item) => (
                        <li key={item.name}>
                          {item.name} <span>{errorText(item)}</span>
                        </li>
                      ))}
                    </ul>
                  </details>
                )}
              </article>
            )}
          </div>
        )}
        {detailLoading && (
          <p className="live-context" role="status">
            포털에서 청구 상세를 확인하는 중…
          </p>
        )}
      </main>
      {integrations && settings && (
        <SettingsPanel
          api={integrations}
          accountId={accountId}
          mode={mode}
          section={settings}
          close={closeSettings}
          changed={integrationChanged}
        />
      )}
      {integrations && live && dbSync && (
        <DbSync
          api={integrations}
          owner={owner}
          organization={account?.name ?? ""}
          job={dbSync === true ? undefined : dbSync}
          close={() => setDbSync(null)}
          started={(id) => void showStarted(id)}
          settings={() => {
            const review = dbSync;
            setDbSync(null);
            showSettings("db", () => setDbSync(review));
          }}
        />
      )}
      {integrations && live && gitPublish && (
        <GitPublish
          api={integrations}
          job={gitPublish}
          close={() => setGitPublish(null)}
          started={(id) => void showStarted(id)}
          settings={() => {
            const review = gitPublish;
            setGitPublish(null);
            showSettings("git", () => setGitPublish(review));
          }}
        />
      )}
      {integrations && preparing && (
        <Modal
          title="저장할 첨부 확인"
          close={() => {
            void integrations.cancelReview({ accountId }).catch(operationError);
          }}
        >
          <div className="stack">
            <p role="status">원본 청구의 첨부와 저장 경로를 확인하는 중…</p>
            <button
              className="btn"
              onClick={() =>
                void integrations
                  .cancelReview({ accountId })
                  .catch(operationError)
              }
            >
              검토 중지
            </button>
          </div>
        </Modal>
      )}
      {scopeModal && (
        <Modal title="첨부 파일 저장" close={() => setScopeModal(false)}>
          <div className="stack">
            <p className="muted">저장 범위를 선택하세요.</p>
            <label className="option">
              <input
                type="radio"
                name="scope"
                disabled={!selectedCount}
                checked={draftScope === "selection"}
                onChange={() => setDraftScope("selection")}
              />
              선택한 청구 {selectedCount}건
            </label>
            <label className="option">
              <input
                type="radio"
                name="scope"
                checked={draftScope === "period"}
                onChange={() => setDraftScope("period")}
              />
              조회 기간 전체
            </label>
            <div className="actions">
              <button className="btn" onClick={() => setScopeModal(false)}>
                취소
              </button>
              <button
                className="btn primary"
                onClick={() =>
                  void prepare(
                    draftScope === "selection"
                      ? { kind: "selection", selectionId: snapshot }
                      : { kind: "period" },
                  )
                }
              >
                저장 전 검토
              </button>
            </div>
          </div>
        </Modal>
      )}
      {agencyDetail && (
        <Modal title={agencyDetail.agency} close={() => setAgencyDetail(null)}>
          <BillDetail
            bill={agencyDetail}
            dialog
            save={() =>
              void prepare({ kind: "bill", billId: agencyDetail.billId })
            }
            saveFile={(attachmentId) =>
              void prepare({ kind: "attachment", attachmentId })
            }
          />
        </Modal>
      )}
      {plan && (
        <Modal
          title="저장 전 검토"
          close={() => {
            if (!busy) setPlan(null);
          }}
        >
          <PlanReview
            plan={plan}
            organization={live ? account?.name : undefined}
            live={live}
            busy={busy}
            close={() => {
              if (!busy) setPlan(null);
            }}
            start={() => void start()}
          />
          {error && (
            <p className="alert" role="alert">
              {error}
            </p>
          )}
        </Modal>
      )}
      {keys && (
        <Modal title="키보드 단축키" close={() => setKeys(false)}>
          <dl className="tally">
            <div>
              <dt>청구 검색</dt>
              <dd>
                <kbd>/</kbd>
              </dd>
            </div>
            <div>
              <dt>목록 이동</dt>
              <dd>
                <kbd>↑</kbd> <kbd>↓</kbd>
              </dd>
            </div>
            <div>
              <dt>상세 열기</dt>
              <dd>
                <kbd>Enter</kbd>
              </dd>
            </div>
            <div>
              <dt>상세 또는 대화상자 닫기</dt>
              <dd>
                <kbd>Esc</kbd>
              </dd>
            </div>
          </dl>
        </Modal>
      )}
    </div>
  );
}
