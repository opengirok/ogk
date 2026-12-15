import data from "../../../../fixtures/desktop-bills.json" with { type: "json" };
import type {
  Bill,
  Detail,
  Event,
  Job,
  OgkApi,
  Owner,
  Plan,
  PlanFile,
  Row,
} from "./types.ts";

type Claim = {
  detail: Detail;
  source: (typeof data.claims)[number];
};
type Snapshot = {
  id: string;
  claims: Claim[];
  tokens: Map<string, string[]>;
  selected: Set<string>;
};
const statuses: Record<string, string> = {
  공개: "open",
  "부분 공개": "partial",
  비공개: "closed",
  "처리 중": "in_progress",
  접수: "received",
};
const notice = (claims: Claim[]) => ({
  completed: claims.filter((b) => b.detail.noticeState === "notified").length,
  pending: claims.filter((b) => b.detail.noticeState === "pending").length,
  unknown: claims.filter((b) => b.detail.noticeState === "unknown").length,
});
function mapClaim(source: (typeof data.claims)[number]): Claim {
  const b = source.row;
  const status = statuses[b.open_status] ?? "unknown";
  const noticeState = b.notice_date
    ? "notified"
    : ["received", "in_progress"].includes(status)
      ? "pending"
      : "unknown";
  const state =
    source.attachmentIssue === "접근 제한"
      ? "restricted"
      : source.attachmentIssue
        ? "unavailable"
        : source.attachments.length
          ? "available"
          : noticeState === "pending"
            ? "pending_notice"
            : "none";
  return {
    source,
    detail: {
      billId: b.registration_proc_number + ":" + b.dept_sn,
      registrationNumber: b.registration_number,
      title: b.request_subject,
      agency: b.proc_org_full_name,
      receivedDate: b.request_date,
      status,
      statusLabel: b.open_status,
      noticeState,
      noticeDate: b.notice_date,
      resultSummary: b.result_description,
      deptName: b.proc_org_dept_name,
      body: b.request_description,
      files: source.attachments,
      attachments: {
        state,
        count:
          state === "available" || state === "none"
            ? source.attachments.length
            : null,
      },
    },
  };
}
function groups(claims: Claim[]) {
  const titles = new Map<string, Claim[]>();
  for (const b of claims) {
    const title = b.detail.title.trim().normalize("NFC");
    const key = title ? "title:" + title : "id:" + b.detail.billId;
    const items = titles.get(key) ?? [];
    items.push(b);
    titles.set(key, items);
  }
  return new Map(
    [...titles.values()].map((items) => {
      items.sort((a, b) => a.detail.billId.localeCompare(b.detail.billId));
      return [
        items.length > 1
          ? "group:" + items[0].detail.billId
          : items[0].detail.billId,
        items,
      ];
    }),
  );
}
function summary(claim: Claim): Bill {
  const { body: _body, files: _files, deptName: _dept, ...bill } = claim.detail;
  return bill;
}
function fail(code = "REF_OUT_OF_SCOPE"): never {
  throw { code };
}
function page<T>(rows: T[], number: number, size: number) {
  return rows.slice((number - 1) * size, number * size);
}

export function makeFixture(): OgkApi {
  const snapshots = new Map<string, Snapshot>();
  const plans = new Map<string, Plan & { snapshotId: string }>();
  const jobs: Job[] = [];
  const operations = new Map<string, { job: Job; target: string }>();
  const listeners = new Set<(event: Event) => void>();
  let sequence = 0;
  const id = (prefix: string) => prefix + "-" + ++sequence;
  const emit = (event: Event) => {
    for (const listener of listeners) listener(event);
  };
  const lookup = (o: Owner) => {
    const s = snapshots.get(o.accountId);
    if (!s || s.id !== o.snapshotId) {
      fail(
        [...snapshots.values()].some((x) => x.id === o.snapshotId)
          ? "REF_OUT_OF_SCOPE"
          : "SNAPSHOT_EXPIRED",
      );
    }
    return s;
  };
  const getJob = ({ accountId, jobId }: { accountId: string; jobId: string }) =>
    jobs.find((j) => j.id === jobId && j.accountId === accountId) ?? fail();
  const getPlan = ({
    accountId,
    planId,
  }: {
    accountId: string;
    planId: string;
  }) => {
    const plan = plans.get(planId);
    if (!plan || plan.accountId !== accountId) fail();
    return plan;
  };
  const finished = (j: Job) =>
    emit({
      kind: "finished",
      jobId: j.id,
      accountId: j.accountId,
      seq: j.seq,
      status: j.status,
      result: {
        kind: "download",
        counts: { saved: j.saved, skipped: j.skipped, failed: 0 },
      },
    });
  const ensureAvailable = () => {
    if (jobs.some((j) => j.status === "running")) fail("JOB_RUNNING");
  };
  const savedFiles = (accountId: string) =>
    new Set(
      jobs
        .filter((j) => j.accountId === accountId)
        .flatMap((j) => j.files.slice(0, j.saved).map((f) => f.id)),
    );
  function startJob(
    key: string,
    target: string,
    info: Pick<Job, "accountId" | "title" | "folder" | "files" | "skipped">,
  ) {
    ensureAvailable();
    if (!info.files.length) fail("NO_FILES");
    const job: Job = {
      ...info,
      id: id("save"),
      saved: 0,
      seq: 0,
      status: "running",
      createdAt: new Date().toISOString(),
    };
    jobs.unshift(job);
    operations.set(key, { job, target });
    const timer = setInterval(() => {
      if (job.status !== "running") {
        clearInterval(timer);
        return;
      }
      job.saved++;
      job.seq++;
      if (job.saved === job.files.length) {
        job.status = "succeeded";
        clearInterval(timer);
        finished(job);
      } else
        emit({
          kind: "progress",
          jobId: job.id,
          accountId: job.accountId,
          seq: job.seq,
          done: job.saved,
          total: job.files.length,
        });
    }, 370);
    return { jobId: job.id };
  }

  return {
    async bootstrap() {
      return {
        contractVersion: 1,
        mode: "fixture",
        today: data.today,
        accounts: data.accounts,
      };
    },
    async subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    async query(request) {
      if (!data.accounts.some((a) => a.id === request.accountId)) fail();
      if (
        !/^\d{4}-\d{2}-\d{2}$/.test(request.from) ||
        !/^\d{4}-\d{2}-\d{2}$/.test(request.to) ||
        [request.from, request.to].some(
          (date) =>
            Number.isNaN(Date.parse(date)) ||
            new Date(date).toISOString().slice(0, 10) !== date,
        ) ||
        request.from > request.to ||
        request.to > data.today
      )
        fail("INVALID_INPUT");
      const claims = data.claims
        .filter(
          ({ row }) =>
            row.user_id === request.accountId &&
            row.request_date >= request.from &&
            row.request_date <= request.to,
        )
        .map(mapClaim);
      const snapshotId = id("snapshot");
      const jobId = id("query");
      snapshots.set(request.accountId, {
        id: snapshotId,
        claims,
        tokens: new Map(),
        selected: new Set(),
      });
      for (const [key, plan] of plans)
        if (plan.accountId === request.accountId) plans.delete(key);
      emit({
        kind: "finished",
        jobId,
        accountId: request.accountId,
        seq: 1,
        status: "succeeded",
        result: {
          kind: "query",
          snapshotId,
          requestCount: claims.length,
          generation: request.generation,
          asOf: new Date().toISOString(),
        },
      });
      return { jobId };
    },
    async list(request) {
      const s = lookup(request);
      const term = request.search.trim().toLowerCase();
      const order = (a: Claim, b: Claim) =>
        (request.sort === "received_asc" ? 1 : -1) *
          a.detail.receivedDate.localeCompare(b.detail.receivedDate) ||
        b.detail.registrationNumber.localeCompare(a.detail.registrationNumber);
      const matching = [...groups(s.claims)]
        .map(([rowId, members]) => ({
          rowId,
          members,
          matches: members
            .filter(
              ({ detail }) =>
                (request.status === "all" ||
                  request.status === detail.status) &&
                [
                  detail.title,
                  detail.registrationNumber,
                  detail.agency,
                  detail.deptName ?? "",
                ].some((x) => x.toLowerCase().includes(term)),
            )
            .sort(order),
        }))
        .filter((row) => row.matches.length)
        .sort((a, b) => order(a.matches[0], b.matches[0]));
      const ids: string[] = [];
      const rows: Row[] = page(matching, request.page, request.pageSize).map(
        ({ rowId, members, matches }) => {
          const matched = matches.map((c) => c.detail.billId);
          const matchToken = id("row");
          ids.push(...matched);
          s.tokens.set(matchToken, matched);
          const common = {
            rowId,
            matchToken,
            matchCount: matched.length,
            selectedCount: matched.filter((id) => s.selected.has(id)).length,
          };
          const first = matches[0];
          return members.length === 1
            ? { kind: "single", ...summary(first), ...common }
            : {
                kind: "multi",
                ...common,
                title: first.detail.title,
                receivedDate: first.detail.receivedDate,
                billCount: members.length,
                agencyCount: new Set(members.map((b) => b.detail.agency)).size,
                notice: notice(members),
              };
        },
      );
      const pageToken = id("page");
      s.tokens.set(pageToken, ids);
      return {
        rows,
        pageToken,
        selectedBillCount: s.selected.size,
        rowCount: matching.length,
        matchedBillCount: matching.reduce(
          (sum, r) => sum + r.matches.length,
          0,
        ),
      };
    },
    async select(request) {
      const s = lookup(request);
      if (request.operation === "clear") s.selected.clear();
      else
        for (const v of s.tokens.get(request.token ?? "") ?? fail()) {
          if (request.operation === "select") s.selected.add(v);
          else s.selected.delete(v);
        }
      return { selectionId: s.id, selectedBillCount: s.selected.size };
    },
    async group(request) {
      const members =
        groups(lookup(request).claims).get(request.rowId) ?? fail();
      if (members.length < 2) fail();
      const first = members[0].detail;
      const matches = members.filter(
        ({ detail: d }) =>
          request.status === "all" ||
          d.status === request.status ||
          d.noticeState === request.status,
      );
      const notified = members.filter(
        (b) => b.detail.noticeState === "notified",
      );
      const count = (status: string) =>
        notified.filter((b) => b.detail.status === status).length;
      const decisionCounts = {
        open: count("open"),
        partial: count("partial"),
        closed: count("closed"),
      };
      return {
        rowId: request.rowId,
        title: first.title,
        billCount: members.length,
        agencyCount: new Set(members.map((b) => b.detail.agency)).size,
        notice: notice(members),
        decisionCounts,
        otherDecisions:
          notified.length -
          Object.values(decisionCounts).reduce((a, b) => a + b, 0),
        commonBody:
          first.body && members.every((b) => b.detail.body === first.body)
            ? first.body
            : null,
        attachmentCount: members.reduce(
          (sum, b) => sum + (b.detail.attachments.count ?? 0),
          0,
        ),
        filteredBillCount: matches.length,
        rows: page(matches, request.page, request.pageSize).map(summary),
      };
    },
    async detail(request) {
      return (
        lookup(request).claims.find((b) => b.detail.billId === request.billId)
          ?.detail ?? fail()
      );
    },
    async plan(request) {
      const s = lookup(request);
      const scope = request.scope;
      if (request.folderRef !== "preview") fail();
      let picked: Claim[];
      switch (scope.kind) {
        case "period":
          picked = s.claims;
          break;
        case "selection":
          if (scope.selectionId !== s.id) fail();
          picked = s.claims.filter((b) => s.selected.has(b.detail.billId));
          break;
        case "group":
          picked = groups(s.claims).get(scope.rowId) ?? fail();
          break;
        case "bill":
          picked = [
            s.claims.find((b) => b.detail.billId === scope.billId) ?? fail(),
          ];
          break;
        case "attachment":
          picked = [
            s.claims.find((b) =>
              b.detail.files.some((f) => f.id === scope.attachmentId),
            ) ?? fail(),
          ];
          break;
      }
      const saved = savedFiles(request.accountId);
      const files: PlanFile[] = [];
      const excluded: Plan["excluded"] = [];
      let alreadySaved = 0;
      for (const { detail: b, source } of picked) {
        if (b.attachments.state !== "available") {
          excluded.push({
            agency: b.agency,
            registrationNumber: b.registrationNumber,
            reason:
              source.attachmentIssue ??
              (b.noticeState === "pending" ? "미통지" : "첨부 없음"),
          });
          continue;
        }
        for (const f of b.files) {
          if (scope.kind === "attachment" && scope.attachmentId !== f.id)
            continue;
          if (saved.has(f.id)) alreadySaved++;
          else
            files.push({
              ...f,
              agency: b.agency,
              registrationNumber: b.registrationNumber,
            });
        }
      }
      const plan = {
        id: id("plan"),
        accountId: request.accountId,
        snapshotId: s.id,
        title:
          scope.kind === "period"
            ? "조회 기간 전체"
            : scope.kind === "selection"
              ? "선택한 청구"
              : picked[0].detail.title,
        folder: "미리보기 폴더",
        billCount: picked.length,
        files,
        alreadySaved,
        excluded,
      };
      plans.set(plan.id, plan);
      const jobId = id("review");
      emit({
        kind: "finished",
        jobId,
        accountId: request.accountId,
        seq: 1,
        status: "succeeded",
        result: { kind: "download_plan", planId: plan.id },
      });
      return { jobId };
    },
    async getPlan(request) {
      return getPlan(request);
    },
    async start(request) {
      const key = request.accountId + ":start:" + request.idempotencyKey;
      const prior = operations.get(key);
      if (prior) {
        if (prior.target !== request.planId) fail("INVALID_INPUT");
        return { jobId: prior.job.id };
      }
      const p = getPlan(request);
      lookup(p);
      const saved = savedFiles(p.accountId);
      if (p.files.some((file) => saved.has(file.id))) fail("PLAN_CHANGED");
      const result = startJob(key, request.planId, {
        accountId: p.accountId,
        title: p.title,
        folder: p.folder,
        files: p.files,
        skipped: p.alreadySaved,
      });
      plans.delete(p.id);
      return result;
    },
    async jobs(accountId) {
      return structuredClone(jobs.filter((j) => j.accountId === accountId));
    },
    async job(request) {
      return structuredClone(getJob(request));
    },
    async cancel(request) {
      const job = getJob(request);
      if (job.status === "running") {
        job.status = "cancelled";
        job.seq++;
        finished(job);
      }
      return structuredClone(job);
    },
    async retry(request) {
      const key = request.accountId + ":retry:" + request.idempotencyKey;
      const prior = operations.get(key);
      if (prior) {
        if (prior.target !== request.jobId) fail("INVALID_INPUT");
        return { jobId: prior.job.id };
      }
      const j = getJob(request);
      if (j.status !== "cancelled" && j.status !== "interrupted")
        fail("INVALID_INPUT");
      const saved = savedFiles(request.accountId);
      return startJob(key, request.jobId, {
        accountId: j.accountId,
        title: j.title,
        folder: j.folder,
        files: j.files.slice(j.saved).filter((f) => !saved.has(f.id)),
        skipped: j.saved,
      });
    },
  };
}
